use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{
    AppError, AssetDetail, AssetFilter, AssetPage, AssetRow, Category, ErrorCode, MediaKind,
    Motion, Result, RevisionState, RightsState, SharedFrom, SourceInfo, SourceOrigin, new_id,
    now_ms,
};

use crate::{base, handoff, job::text, license, paid, revision, tag};

/// 파일 내용에서 다시 계산할 수 있는 정보.
#[derive(Debug, Clone)]
pub struct MediaMeta {
    pub kind: MediaKind,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub meta: serde_json::Value,
}

/// 판정 규칙을 바꾸면 올린다. 값이 낮은 행은 다시 계산할 대상이다.
const PROBE_VERSION: u32 = 8;

/// 이미 있으면 그대로 두되, 판정 규칙이 새로워졌거나 이제 더 알게 되었으면 바꾼다. 소리와 영상은 FFmpeg가,
/// 3D 모델은 함께 쓰는 파일이 있어야 다 알 수 있다.
pub fn insert_media(db: &Connection, hash: &str, m: &MediaMeta) -> Result<()> {
    db.execute(
        "INSERT INTO media_meta(blob_hash, kind, width, height, meta_json, probe_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(blob_hash) DO UPDATE SET
            kind = excluded.kind, width = excluded.width, height = excluded.height,
            meta_json = excluded.meta_json, probe_version = excluded.probe_version
         WHERE excluded.probe_version > probe_version
            OR excluded.meta_json -> '$.audio' IS NOT NULL AND meta_json -> '$.audio' IS NULL
            OR excluded.meta_json -> '$.video' IS NOT NULL AND meta_json -> '$.video' IS NULL
            OR excluded.meta_json ->> '$.model.size' IS NOT NULL
               AND meta_json ->> '$.model.size' IS NULL
            OR excluded.meta_json ->> '$.model.textures' > meta_json ->> '$.model.textures'",
        params![
            hash,
            m.kind.as_str(),
            m.width,
            m.height,
            m.meta.to_string(),
            PROBE_VERSION
        ],
    )?;
    Ok(())
}

pub struct NewOriginal<'a> {
    pub project_id: &'a str,
    pub category: Category,
    pub file_name: &'a str,
    pub hash: &'a str,
    /// 함께 보관할 파일의 상대 경로와 해시.
    pub with: &'a [(&'a str, &'a str)],
    /// 시트라면 프레임 정보(`SheetMeta`)를 담은 파일.
    pub sheet: Option<&'a str>,
    pub source: &'a SourceInfo,
    pub original_path: &'a str,
    pub detail: serde_json::Value,
}

/// 같은 프로젝트에 이미 있는, 원본 내용이 같은 에셋. 함께 쓰는 파일도 모두 들어 있어야 한다.
pub fn find_original(
    db: &Connection,
    project_id: &str,
    hash: &str,
    with: &[(&str, &str)],
) -> Result<Option<String>> {
    let with: Vec<_> = with.iter().map(|(path, hash)| [path, hash]).collect();
    Ok(db
        .query_row(
            "SELECT a.id FROM asset a
             JOIN project_asset pa ON pa.asset_id = a.id AND pa.project_id = ?1
             JOIN revision r ON r.asset_id = a.id AND r.origin = 'original'
             JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
             WHERE f.blob_hash = ?2 AND a.deleted_at IS NULL
               AND NOT EXISTS (
                 SELECT 1 FROM json_each(?3) w WHERE NOT EXISTS (
                   SELECT 1 FROM revision_file s
                   WHERE s.revision_id = r.id AND s.role = 'sidecar'
                     AND s.rel_path = w.value ->> 0 AND s.blob_hash = w.value ->> 1))
             LIMIT 1",
            params![project_id, hash, serde_json::to_string(&with)?],
            |r| r.get(0),
        )
        .optional()?)
}

/// 내용이 같은 팔레트의 리비전. 규격과 순서는 다른 프로젝트의 팔레트도 쓰므로 모두에서 찾되, 이
/// 프로젝트의 것이 먼저다.
pub fn find_palette(db: &Connection, project_id: &str, hash: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT r.id FROM revision r
             JOIN asset a ON a.id = r.asset_id AND a.deleted_at IS NULL
             JOIN project_asset pa ON pa.asset_id = a.id
             JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
             JOIN media_meta m ON m.blob_hash = f.blob_hash AND m.kind = 'palette'
             WHERE f.blob_hash = ?2 AND r.deleted_at IS NULL
             ORDER BY pa.project_id = ?1 DESC, r.created_at LIMIT 1",
            params![project_id, hash],
            |r| r.get(0),
        )
        .optional()?)
}

/// 에셋, 출처, 첫 리비전을 함께 만들고 에셋 ID를 돌려준다. 권리 상태는 출처로 정한다.
pub fn insert_original(db: &Connection, n: &NewOriginal<'_>) -> Result<String> {
    let (asset_id, revision_id) = (insert(db, n)?, new_id());
    db.execute(
        "INSERT INTO revision(id, asset_id, seq, origin, created_at) VALUES (?1, ?2, 1, 'original', ?3)",
        params![revision_id, asset_id, now_ms()],
    )?;
    let mut file = db.prepare(
        "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash) VALUES (?1, ?2, ?3, ?4)",
    )?;
    file.execute(params![revision_id, "primary", n.file_name, n.hash])?;
    for (path, hash) in n.with {
        file.execute(params![revision_id, "sidecar", path, hash])?;
    }
    if let Some(hash) = n.sheet {
        file.execute(params![
            revision_id,
            "sheet_json",
            revision::SHEET_FILE,
            hash
        ])?;
    }
    license::refresh(db, &asset_id)?;
    Ok(asset_id)
}

/// 다른 에셋으로 만든 새 에셋. 리비전은 `add`가 돌려받은 에셋 ID로 추가한다.
pub fn insert_derived(
    db: &Connection,
    project_id: &str,
    category: Category,
    name: &str,
    add: impl FnOnce(&str) -> Result<String>,
) -> Result<String> {
    let source = SourceInfo {
        origin: SourceOrigin::Derived,
        url: None,
        creator: None,
        tool: None,
        tool_version: None,
    };
    insert_made(db, project_id, category, name, &source, add)
}

/// 앱이 만든 새 에셋. 다른 에셋이 아니라 외부 도구로 만들었으면 그 출처를 적는다.
pub fn insert_made(
    db: &Connection,
    project_id: &str,
    category: Category,
    name: &str,
    source: &SourceInfo,
    add: impl FnOnce(&str) -> Result<String>,
) -> Result<String> {
    let asset_id = insert(
        db,
        &NewOriginal {
            project_id,
            category,
            file_name: name,
            hash: "",
            with: &[],
            sheet: None,
            source,
            original_path: "",
            detail: serde_json::json!({}),
        },
    )?;
    let revision_id = add(&asset_id)?;
    license::refresh(db, &asset_id)?;
    Ok(revision_id)
}

/// 다른 프로젝트의 에셋에서 쓰기로 한 리비전을 가져와 새 에셋으로 만들고 그 ID를 돌려준다. 저장된 파일을
/// 함께 가리키므로 용량이 늘지 않고, 그 뒤로 어느 쪽을 고치거나 지워도 다른 쪽은 그대로다. 이미 가져온
/// 것은 건너뛴다. 권리는 원래 에셋을 따른다.
pub fn share(db: &Connection, project_id: &str, assets: &[String]) -> Result<Vec<String>> {
    let mut made = vec![];
    for id in assets {
        let (name, category) = label(db, id)?;
        let from: String = db
            .query_row(
                "SELECT r.id FROM revision r JOIN asset a ON a.id = r.asset_id
                 WHERE a.id = ?1 AND a.deleted_at IS NULL AND r.state = 'approved' AND r.deleted_at IS NULL",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::new(ErrorCode::NotApproved).with_detail(&name))?;
        // 가져온 것을 원래 프로젝트로 되가져오는 때도 이미 있는 것이다.
        let had: bool = db.query_row(
            "SELECT EXISTS (
               SELECT 1 FROM revision_input i
               JOIN revision r ON r.id IN (i.revision_id, i.input_revision_id)
               JOIN asset a ON a.id = r.asset_id AND a.deleted_at IS NULL
               JOIN project_asset p ON p.asset_id = a.id AND p.project_id = ?2
               WHERE i.port = 'shared' AND ?1 IN (i.revision_id, i.input_revision_id))",
            [&from, project_id],
            |r| r.get(0),
        )?;
        if had || in_project(db, id, project_id)? {
            continue;
        }
        insert_derived(db, project_id, category, &name, |new| {
            rename(db, new, &name)?;
            db.execute(
                "INSERT INTO asset_tag SELECT ?2, tag_id FROM asset_tag WHERE asset_id = ?1",
                [id, new],
            )?;
            base::set(db, new, base::kind(db, id)?)?;
            made.push(new.to_owned());
            revision::share(db, &from, new)
        })?;
    }
    Ok(made)
}

/// 다른 프로젝트에서 가져온 에셋이면 어디서 왔는지.
fn shared(db: &Connection, id: &str) -> Result<Option<SharedFrom>> {
    let mut q = db.prepare(
        "SELECT a.id, p.name, a.display_name FROM revision r
         JOIN revision_input i ON i.revision_id = r.id AND i.port = 'shared'
         JOIN revision f ON f.id = i.input_revision_id
         JOIN asset a ON a.id = f.asset_id
         JOIN project_asset pa ON pa.asset_id = a.id
         JOIN project p ON p.id = pa.project_id
         WHERE r.asset_id = ?1",
    )?;
    let one = |r: &Row<'_>| {
        Ok(SharedFrom {
            asset_id: r.get(0)?,
            project: r.get(1)?,
            asset: r.get(2)?,
        })
    };
    Ok(q.query_row([id], one).optional()?)
}

fn insert(db: &Connection, n: &NewOriginal<'_>) -> Result<String> {
    let (asset_id, now) = (new_id(), now_ms());
    let file = n.file_name.rsplit('/').next().unwrap_or_default();
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem).trim();
    let name: String = if stem.is_empty() { file } else { stem }
        .chars()
        .take(100)
        .collect();
    db.execute(
        "INSERT INTO asset(id, category, display_name, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![asset_id, n.category.as_str(), name, now],
    )?;
    let s = n.source;
    db.execute(
        "INSERT INTO asset_source(asset_id, origin, original_path, url, creator, tool, tool_version,
                                  detail_json, imported_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            asset_id,
            s.origin.as_str(),
            n.original_path,
            s.url,
            s.creator,
            s.tool,
            s.tool_version,
            n.detail.to_string(),
            now
        ],
    )?;
    db.execute(
        "INSERT INTO project_asset(project_id, asset_id, added_at) VALUES (?1, ?2, ?3)",
        params![n.project_id, asset_id, now],
    )?;
    Ok(asset_id)
}

pub fn rename(db: &Connection, id: &str, name: &str) -> Result<()> {
    let name = crate::project::clean_name(name)?;
    crate::project::expect_one(
        db.execute(
            "UPDATE asset SET display_name = ?2 WHERE id = ?1",
            [id, name],
        )?,
        id,
    )
}

pub fn set_category(db: &Connection, id: &str, category: Category) -> Result<()> {
    crate::project::expect_one(
        db.execute(
            "UPDATE asset SET category = ?2 WHERE id = ?1",
            [id, category.as_str()],
        )?,
        id,
    )
}

/// 목록에서 빼거나 되살린다. 파일은 정리하기 전까지 그대로 남는다.
pub fn set_deleted(db: &Connection, ids: &[String], deleted: bool) -> Result<()> {
    let at = deleted.then(now_ms);
    for id in ids {
        if !deleted {
            revision::expect_files(
                db,
                "SELECT id FROM revision WHERE asset_id = ?1 AND deleted_at IS NULL",
                id,
            )?;
        }
        crate::project::expect_one(
            db.execute(
                "UPDATE asset SET deleted_at = ?2 WHERE id = ?1",
                params![id, at],
            )?,
            id,
        )?;
    }
    Ok(())
}

/// 표시 이름과 분류.
pub fn label(db: &Connection, id: &str) -> Result<(String, Category)> {
    Ok(db.query_row(
        "SELECT display_name, category FROM asset WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, text(r, 1)?)),
    )?)
}

pub fn in_project(db: &Connection, id: &str, project_id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM project_asset WHERE asset_id = ?1 AND project_id = ?2)",
        [id, project_id],
        |r| r.get(0),
    )?)
}

/// 묶음에 쓰려고 키를 맞춘 그림은 게임에 쓸 결과가 아니라 최신으로 치지 않는다.
/// CROSS JOIN은 적은 순서대로 읽게 한다. 맡겨 두면 SQLite가 한 쪽을 읽을 때마다 파일 전부를 훑는다.
const ROW: &str = "SELECT a.id, a.display_name, a.category, a.rights_state, a.created_at,
       r.seq, r.id, r.state, b.format, b.size, m.width, m.height,
       (SELECT id FROM revision o WHERE o.asset_id = a.id AND o.deleted_at IS NULL
          AND (o.recipe_json IS NULL OR o.recipe_json ->> '$.nodes[0].type' LIKE 'sheet!_%' ESCAPE '!'
               OR o.recipe_json ->> '$.nodes[0].type' IN ('svg_raster', 'background_remove', 'model_render',
                                                            'depth_estimate', 'video_frame', 'body_make'))
        ORDER BY o.seq DESC LIMIT 1),
       (SELECT json_group_array(g.name ORDER BY g.name) FROM asset_tag t
          JOIN tag g ON g.id = t.tag_id WHERE t.asset_id = a.id)
     FROM asset a
     CROSS JOIN revision r ON r.asset_id = a.id
       AND r.seq = (SELECT max(seq) FROM revision x
                    WHERE x.asset_id = a.id AND x.deleted_at IS NULL
                      AND COALESCE(x.recipe_json ->> '$.nodes[0].type', '') <> 'reference_align')
     CROSS JOIN revision_file f ON f.revision_id = r.id AND f.role = 'primary'
     CROSS JOIN blob b ON b.hash = f.blob_hash
     LEFT JOIN media_meta m ON m.blob_hash = b.hash";

fn row(r: &Row<'_>) -> rusqlite::Result<AssetRow> {
    Ok(AssetRow {
        id: r.get(0)?,
        name: r.get(1)?,
        category: text(r, 2)?,
        rights: text(r, 3)?,
        created_at: r.get(4)?,
        revision_count: r.get(5)?,
        revision_id: r.get(6)?,
        state: text(r, 7)?,
        format: r.get(8)?,
        size: r.get::<_, i64>(9)? as u64,
        width: r.get(10)?,
        height: r.get(11)?,
        base_id: r.get(12)?,
        tags: serde_json::from_str(&r.get::<_, String>(13)?).unwrap_or_default(),
    })
}

/// 조건에 맞는 에셋. `?7`은 앞 쪽의 마지막 ID이고, 한 쪽을 읽을 때만 쓴다.
fn matching(approved: bool) -> String {
    let row_of = match approved {
        true => ROW.replace(
            "x.deleted_at IS NULL",
            "x.deleted_at IS NULL AND x.state = 'approved'",
        ),
        false => ROW.into(),
    };
    format!(
        "{row_of} WHERE (a.deleted_at IS NOT NULL) = ?6 AND b.removed_at IS NULL
           AND (?1 IS NULL OR EXISTS (SELECT 1 FROM project_asset p WHERE p.asset_id = a.id AND p.project_id = ?1))
           AND (?2 IS NULL OR a.category = ?2)
           AND (?3 IS NULL OR a.rights_state = ?3)
           AND (?4 IS NULL OR r.state = ?4)
           AND {}",
        tag::MATCH
    )
}

/// 시간순 ID라 ID만으로 순서와 위치가 정해진다. 빈 BLOB은 어떤 글자보다 뒤라서, 첫 쪽이면 맨 끝부터 읽는다.
fn page(matching: &str) -> String {
    format!("{matching} AND a.id < COALESCE(?7, x'') ORDER BY a.id DESC LIMIT ?8")
}

/// 조건에 맞는 에셋을 최신순으로 `limit`개까지 읽는다. `after`는 앞 쪽의 `next`다.
pub fn list(
    db: &Connection,
    f: &AssetFilter,
    after: Option<&str>,
    limit: u32,
) -> Result<AssetPage> {
    let matching = matching(f.approved);
    let words = tag::words(f.text.as_deref().unwrap_or_default());
    let filter = params![
        f.project_id,
        f.category.map(Category::as_str),
        f.rights.map(RightsState::as_str),
        f.state.map(RevisionState::as_str),
        words,
        f.deleted
    ];
    // 전체를 훑는 일이라 쪽마다 되풀이하지 않는다. 1만 건의 끝으로 갈 때 가장 오래 걸리던 일이다.
    let total = match after {
        Some(_) => None,
        None => Some(
            db.query_row(&format!("SELECT count(*) FROM ({matching})"), filter, |r| {
                r.get(0)
            })?,
        ),
    };
    // 하나 더 읽어 다음 쪽이 있는지 본다.
    let mut q = db.prepare(&page(&matching))?;
    let mut args = filter.to_vec();
    let more = limit.saturating_add(1);
    args.extend([&after as &dyn rusqlite::ToSql, &more]);
    let mut rows: Vec<_> = q
        .query_map(&args[..], row)?
        .collect::<rusqlite::Result<_>>()?;
    let next = (rows.len() > limit as usize).then(|| {
        rows.truncate(limit as usize);
        rows.last().map(|r| r.id.clone())
    });
    Ok(AssetPage {
        rows,
        total,
        next: next.flatten(),
    })
}

/// 고른 에셋의 지금 모습. 목록의 조건에서 벗어났거나 지운 것도 읽는다.
pub fn rows(db: &Connection, ids: &[String]) -> Result<Vec<AssetRow>> {
    let mut q = db.prepare(&format!(
        "{ROW} WHERE a.id IN (SELECT value FROM json_each(?1)) AND b.removed_at IS NULL
         ORDER BY a.id DESC"
    ))?;
    let rows = q.query_map([serde_json::to_string(ids)?], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// 프로젝트에 있는, 뼈대와 동작이 모두 든 3D 파일. 에셋마다 가장 새 결과를 보고, 새 에셋이 먼저다.
pub fn motions(db: &Connection, project_id: &str) -> Result<Vec<Motion>> {
    let mut q = db.prepare(&format!(
        "{ROW} JOIN project_asset p ON p.asset_id = a.id AND p.project_id = ?1
         WHERE a.deleted_at IS NULL AND b.format IN ('glb', 'fbx')
           AND m.meta_json ->> '$.model.skeleton' IS NOT NULL
           AND json_array_length(m.meta_json, '$.model.clips') > 0
         ORDER BY a.id DESC"
    ))?;
    let rows: Vec<_> = q
        .query_map([project_id], row)?
        .collect::<rusqlite::Result<_>>()?;
    let one = |r: AssetRow| {
        let model = revision::get(db, &r.revision_id)?.model;
        Ok(Motion {
            asset_id: r.id,
            revision_id: r.revision_id,
            name: r.name,
            clips: model.map(|m| m.clips).unwrap_or_default(),
        })
    };
    rows.into_iter().map(one).collect()
}

pub fn detail(db: &Connection, id: &str) -> Result<AssetDetail> {
    let row = db
        .query_row(&format!("{ROW} WHERE a.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))?;
    let (original_path, missing, deleted, project_id): (_, Option<String>, _, _) = db.query_row(
        "SELECT original_path, detail_json ->> '$.missing', deleted_at IS NOT NULL,
                (SELECT project_id FROM project_asset p WHERE p.asset_id = a.id)
         FROM asset_source s JOIN asset a ON a.id = s.asset_id WHERE a.id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let files = db
        .prepare(
            "SELECT f.rel_path FROM revision r JOIN revision_file f ON f.revision_id = r.id
             WHERE r.asset_id = ?1 AND r.origin = 'original' AND f.role = 'sidecar'
             ORDER BY f.rel_path",
        )?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(AssetDetail {
        row,
        project_id,
        deleted,
        source: license::source(db, id)?,
        original_path,
        files,
        missing_files: missing.map_or(Ok(vec![]), |m| serde_json::from_str(&m))?,
        licenses: license::for_asset(db, id)?,
        missing: license::state(db, id)?.1,
        revisions: revision::list(db, id)?,
        generated: paid::for_asset(db, id)?,
        received: handoff::for_asset(db, id)?,
        base: base::kind(db, id)?,
        shared: shared(db, id)?,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Library, project};
    use studio_core::SourceOrigin;

    pub(crate) fn add(lib: &Library, project_id: &str, n: u32, category: Category) -> String {
        let source = SourceInfo {
            origin: SourceOrigin::SelfMade,
            url: None,
            creator: n.is_multiple_of(2).then(|| "나".into()),
            tool: None,
            tool_version: None,
        };
        let hash = format!("{n:064x}");
        lib.write(|tx| {
            tx.execute(
                "INSERT INTO blob(hash, size, format, created_at) VALUES (?1, 1, 'png', 0)",
                [&hash],
            )?;
            let meta = serde_json::json!({});
            insert_media(
                tx,
                &hash,
                &MediaMeta {
                    kind: MediaKind::Image,
                    width: Some(n),
                    height: Some(1),
                    meta: meta.clone(),
                },
            )?;
            insert_original(
                tx,
                &NewOriginal {
                    project_id,
                    category,
                    file_name: &format!("그림 {n}.png"),
                    hash: &hash,
                    with: &[],
                    sheet: None,
                    source: &source,
                    original_path: "C:/원본",
                    detail: meta,
                },
            )
        })
        .unwrap()
    }

    #[test]
    fn a_wrong_category_can_be_changed_later() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let p = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let [one, other] = [1, 2].map(|n| add(&lib, &p, n, Category::Character));
        let set = |id: &str| lib.write(|tx| set_category(tx, id, Category::Prop));
        set(&one).unwrap();
        let of = |id: &str| lib.read(|c| label(c, id)).unwrap().1;
        assert_eq!(
            (of(&one), of(&other)),
            (Category::Prop, Category::Character)
        );
        assert!(set("없는 ID").is_err());
    }

    /// 줄을 다시 세우면 한 쪽을 읽으려고 전부를 읽은 것이다. 시간을 재지 않고도 느려진 것을 안다.
    #[test]
    fn a_page_reads_only_its_own_assets() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        for approved in [false, true] {
            let steps: Vec<String> = lib
                .read(|c| {
                    let sql = format!("EXPLAIN QUERY PLAN {}", page(&matching(approved)));
                    let mut q = c.prepare(&sql)?;
                    let steps = q.query_map([None::<&str>; 8], |r| r.get(3))?;
                    Ok(steps.collect::<rusqlite::Result<_>>()?)
                })
                .unwrap();
            assert!(steps[0].starts_with("SEARCH a USING"), "{steps:#?}");
            assert!(!steps.iter().any(|s| s.contains("B-TREE FOR ORDER BY")));
        }
    }

    #[test]
    fn chosen_assets_are_read_as_they_are_now() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let p = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let [one, _, gone] = [1, 2, 3].map(|n| add(&lib, &p, n, Category::Character));
        lib.write(|tx| set_deleted(tx, std::slice::from_ref(&gone), true))
            .unwrap();
        let made = lib
            .write(|tx| {
                let id = new_id();
                tx.execute(
                    "INSERT INTO revision(id, asset_id, seq, origin, created_at) VALUES (?1, ?2, 2, 'external_edit', 0)",
                    [&id, &one],
                )?;
                tx.execute(
                    "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash) VALUES (?1, 'primary', 'a.png', ?2)",
                    [&id, &format!("{:064x}", 2)],
                )?;
                Ok(id)
            })
            .unwrap();
        let ids = [one.clone(), gone.clone(), "없는 ID".into()];
        let rows = lib.read(|c| rows(c, &ids)).unwrap();
        let seen: Vec<_> = rows.iter().map(|r| (&r.id, r.revision_count)).collect();
        assert_eq!(seen, [(&gone, 1), (&one, 2)], "지운 것도 고를 수 있다");
        assert_eq!(rows[1].revision_id, made);
    }

    #[test]
    fn listing_filters_and_pages_without_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let [a, b] = ["가", "나"].map(|n| lib.write(|tx| project::create(tx, n, "")).unwrap().id);
        let ids: Vec<_> = (0..25)
            .map(|n| {
                add(
                    &lib,
                    &a,
                    n,
                    if n < 5 {
                        Category::Tile
                    } else {
                        Category::Prop
                    },
                )
            })
            .collect();
        add(&lib, &b, 99, Category::Tile);

        let all = AssetFilter {
            project_id: Some(a.clone()),
            ..Default::default()
        };
        let (mut seen, mut after) = (vec![], None);
        loop {
            let first = after.is_none();
            let page = lib.read(|c| list(c, &all, after.as_deref(), 10)).unwrap();
            assert_eq!(page.total, first.then_some(25), "개수는 첫 쪽에서만 센다");
            seen.extend(page.rows.into_iter().map(|r| r.id));
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        assert!(
            seen.iter().eq(ids.iter().rev()),
            "최신이 먼저이고 빠지거나 겹치지 않는다"
        );

        let total = |f: AssetFilter| lib.read(|c| list(c, &f, None, 1)).unwrap().total.unwrap();
        assert_eq!(
            total(AssetFilter {
                category: Some(Category::Tile),
                ..Default::default()
            }),
            6
        );
        assert_eq!(
            total(AssetFilter {
                category: Some(Category::Tile),
                ..all.clone()
            }),
            5
        );
        assert_eq!(
            total(AssetFilter {
                rights: Some(RightsState::Cleared),
                ..all.clone()
            }),
            13
        );
        assert_eq!(
            total(AssetFilter {
                state: Some(RevisionState::Approved),
                ..all
            }),
            0
        );
    }

    #[test]
    fn tc_m03_05_sharing_takes_the_approved_revision_with_all_it_needs() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let [a, b] = ["가", "나"].map(|n| lib.write(|tx| project::create(tx, n, "")).unwrap().id);
        // 만든 사람이 비어 있어 권리를 확인해야 하는 것.
        let id = add(&lib, &a, 1, Category::Prop);
        let share = |to: &str, id: &str| lib.write(|tx| share(tx, to, &[id.into()]));
        let read = |id: &str| lib.read(|c| detail(c, id)).unwrap();
        assert_eq!(share(&b, &id).unwrap_err().code, ErrorCode::NotApproved);

        let approved = read(&id).row.revision_id;
        add(&lib, &a, 2, Category::Prop);
        lib.write(|tx| {
            rename(tx, &id, "검 v1.2 / 불")?;
            tag::change(tx, std::slice::from_ref(&id), &["무기".into()], &[])?;
            base::set(tx, &id, Some(studio_core::BaseKind::Equipment))?;
            tx.execute(
                "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash)
                 VALUES (?1, 'sidecar', 'a/b.png', ?2)",
                [&approved, &format!("{:064x}", 2)],
            )?;
            let r = revision::get(tx, &approved)?;
            let waived = ["크기".to_owned()];
            let (yes, state) = (studio_core::Decision::Approved, RevisionState::Approved);
            revision::record_decision(tx, &r, yes, state, "일부러", &waived)?;
            // 그 뒤에 만들었지만 아직 쓰기로 하지 않은 결과.
            tx.execute(
                "INSERT INTO revision(id, asset_id, seq, origin, state, created_at)
                 VALUES ('새 결과', ?1, 2, 'original', 'in_review', 0)",
                [&id],
            )?;
            tx.execute(
                "INSERT INTO revision_file(revision_id, role, rel_path, blob_hash)
                 VALUES ('새 결과', 'primary', 'x.png', ?1)",
                [&format!("{:064x}", 2)],
            )?;
            Ok(())
        })
        .unwrap();

        // 고를 목록은 더 새 결과가 있어도 쓰기로 한 것을 보여 준다.
        let filter = AssetFilter {
            project_id: Some(a.clone()),
            approved: true,
            ..Default::default()
        };
        let page = lib.read(|c| list(c, &filter, None, 10)).unwrap();
        assert_eq!(page.total, Some(1));
        assert_eq!(page.rows[0].revision_id, approved);

        let taken = share(&b, &id).unwrap();
        let copy = read(&taken[0]);
        assert_eq!(copy.row.name, "검 v1.2 / 불");
        assert_eq!(copy.row.tags, ["무기"]);
        assert_eq!(copy.base, Some(studio_core::BaseKind::Equipment));
        assert_eq!(copy.files, ["a/b.png"]);
        assert_eq!(copy.row.width, Some(1));
        let waived = lib.read(|c| revision::waived_rules(c, &copy.row.revision_id));
        assert_eq!(waived.unwrap(), ["크기"]);
        let from = copy.shared.unwrap();
        assert_eq!((&*from.project, &*from.asset), ("가", "검 v1.2 / 불"));
        assert_eq!((&from.asset_id, &copy.project_id), (&id, &b));
        assert_eq!(read(&id).shared, None);

        // 원래 프로젝트로 되가져오거나 제 것을 가져오면 이미 있는 것이다. 지운 뒤에는 다시 가져올 수 있다.
        assert!(share(&a, &taken[0]).unwrap().is_empty());
        assert!(share(&a, &id).unwrap().is_empty());
        lib.write(|tx| set_deleted(tx, &taken, true)).unwrap();
        let taken = share(&b, &id).unwrap();

        // 권리는 원래 에셋을 따른다.
        assert_eq!(read(&taken[0]).row.rights, RightsState::Unknown);
        let mut source = read(&id).source;
        source.creator = Some("나".into());
        lib.write(|tx| license::set_source(tx, &id, &source))
            .unwrap();
        assert_eq!(read(&taken[0]).row.rights, RightsState::Cleared);
    }

    #[test]
    fn tc_m03_07_deleted_assets_leave_the_list_and_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let p = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let ids = [1, 2, 3].map(|n| add(&lib, &p, n, Category::Prop));
        let set = |ids: &[String], deleted| lib.write(|tx| set_deleted(tx, ids, deleted));
        let shown = |deleted| {
            let f = AssetFilter {
                project_id: Some(p.clone()),
                deleted,
                ..Default::default()
            };
            let page = lib.read(|c| list(c, &f, None, 10)).unwrap();
            assert_eq!(page.total, Some(page.rows.len() as u32));
            page.rows.into_iter().map(|r| r.id).collect::<Vec<_>>()
        };
        set(&ids[..2], true).unwrap();
        assert_eq!(shown(false), ids[2..]);
        assert_eq!(shown(true), [&*ids[1], &*ids[0]]);
        // 이것으로 만든 그림에서 출처를 고치러 올 수 있어야 한다.
        let detail = |id: &str| lib.read(|c| detail(c, id)).unwrap();
        assert!(detail(&ids[0]).deleted && !detail(&ids[2]).deleted);
        // 지운 파일을 다시 가져오면 새 에셋이 된다.
        let same = |n: u32| {
            let hash = format!("{n:064x}");
            lib.read(|c| find_original(c, &p, &hash, &[])).unwrap()
        };
        assert_eq!((same(1), same(3)), (None, Some(ids[2].clone())));

        let mixed = [ids[2].clone(), "없음".into()];
        assert_eq!(set(&mixed, true).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(
            shown(false),
            ids[2..],
            "하나라도 없으면 아무것도 지우지 않는다"
        );
        set(&ids[..1], false).unwrap();
        assert_eq!(shown(false), [&*ids[2], &*ids[0]]);
    }

    #[test]
    fn detail_collects_everything_about_one_asset() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(&dir.path().join("lib")).unwrap();
        let p = lib.write(|tx| project::create(tx, "가", "")).unwrap().id;
        let id = add(&lib, &p, 7, Category::Prop);
        let d = lib.read(|c| detail(c, &id)).unwrap();
        assert_eq!(
            (d.row.name.as_str(), d.row.width, d.row.revision_count),
            ("그림 7", Some(7), 1)
        );
        assert_eq!(
            (d.original_path.as_deref(), d.missing.as_slice()),
            (Some("C:/원본"), &["creator".to_owned()][..])
        );
        assert_eq!((d.revisions.len(), d.licenses.len()), (1, 0));
        assert_eq!(d.row.base_id, d.revisions[0].id);
        assert_eq!(d.source, lib.read(|c| license::source(c, &id)).unwrap());
        assert_eq!(
            lib.read(|c| detail(c, "없음")).unwrap_err().code,
            ErrorCode::NotFound
        );
    }
}
