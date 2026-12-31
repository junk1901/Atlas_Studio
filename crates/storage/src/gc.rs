//! 아무 데서도 쓰지 않는 파일을 찾아 사람이 승인하면 치운다.
//!
//! 살아 있는 에셋에서 시작해 바탕, 재료, 팔레트까지 따라가며 쓰는 파일을 모으고, 남은 것만 후보로 삼는다. 행은
//! 지우지 않고 `blob.removed_at`에 표시한다.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::PoisonError,
};

use rusqlite::{Connection, params};
use studio_core::{
    AppError, Cancel, Cleaned, Cleanup, ErrorCode, Pile, Result, now_ms, path::safe_file_name,
};

use crate::{
    Library,
    blob::{hash_file, place},
};

/// 치운 파일을 휴지통으로 보내기 전에 모으는 폴더.
pub const FOLDER: &str = "정리한 파일";

struct Found {
    hash: String,
    size: u64,
    /// 지운 에셋이나 결과의 파일이면 그 에셋의 이름.
    asset: Option<String>,
    /// 휴지통에서 알아볼 수 있는 이름.
    name: PathBuf,
}

#[derive(Default)]
struct Rev {
    asset: String,
    parent: Option<String>,
    recipe: String,
    deleted: bool,
    inputs: Vec<String>,
    files: Vec<String>,
}

/// JSON에 적힌 ID(36자)와 파일 해시(64자)로 보이는 것. 형식마다 읽는 대신 글자로 찾으므로 새 형식이 생겨도 빠뜨리지
/// 않는다.
fn names_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|w| matches!(w.len(), 36 | 64))
}

fn column(db: &Connection, sql: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare(sql)?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// 두 칸을 읽어 앞의 것으로 묶는다.
fn pairs(db: &Connection, sql: &str) -> Result<Vec<(String, String)>> {
    Ok(db
        .prepare(sql)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// 지우면 안 되는 파일의 해시.
fn kept(db: &Connection) -> Result<HashSet<String>> {
    let mut revisions: HashMap<String, Rev> = db
        .prepare(
            "SELECT r.id, r.asset_id, r.parent_id, coalesce(r.recipe_json, ''),
                    r.deleted_at IS NOT NULL OR a.deleted_at IS NOT NULL
             FROM revision r JOIN asset a ON a.id = r.asset_id",
        )?
        .query_map([], |r| {
            let rev = Rev {
                asset: r.get(1)?,
                parent: r.get(2)?,
                recipe: r.get(3)?,
                deleted: r.get(4)?,
                ..Rev::default()
            };
            Ok((r.get(0)?, rev))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (id, input) in pairs(
        db,
        "SELECT revision_id, input_revision_id FROM revision_input",
    )? {
        revisions.entry(id).or_default().inputs.push(input);
    }
    for (id, hash) in pairs(db, "SELECT revision_id, blob_hash FROM revision_file")? {
        revisions.entry(id).or_default().files.push(hash);
    }
    let mut of_asset: HashMap<&str, Vec<&str>> = HashMap::new();
    for (id, r) in &revisions {
        of_asset.entry(&r.asset).or_default().push(id);
    }

    let texts = column(
        db,
        "SELECT spec_json FROM style_preset_revision
         UNION ALL SELECT graph_json FROM workflow
         UNION ALL SELECT views_json FROM handoff
         UNION ALL SELECT files_json FROM import_journal
         UNION ALL SELECT graph_json FROM job WHERE state <> 'succeeded'
         UNION ALL SELECT n.output_json FROM node_run n JOIN job j ON j.id = n.job_id
                   WHERE j.state <> 'succeeded' AND n.output_json IS NOT NULL
         UNION ALL SELECT revision_id FROM reference_view
         UNION ALL SELECT pinned_revision_id FROM project_asset WHERE pinned_revision_id IS NOT NULL
         UNION ALL SELECT proof_blob FROM license_record WHERE proof_blob IS NOT NULL
         UNION ALL SELECT manifest_blob FROM export_run WHERE manifest_blob IS NOT NULL",
    )?;
    let alive = revisions.iter().filter(|(_, r)| !r.deleted);
    let mut left: Vec<&str> = alive.map(|(id, _)| id.as_str()).collect();
    left.extend(texts.iter().flat_map(|t| names_in(t)));

    let (mut seen, mut hashes) = (HashSet::new(), HashSet::new());
    while let Some(name) = left.pop() {
        if !seen.insert(name) {
            continue;
        }
        if let Some(r) = revisions.get(name) {
            left.extend(r.parent.as_deref());
            left.extend(r.inputs.iter().map(String::as_str));
            left.extend(names_in(&r.recipe));
            hashes.extend(r.files.iter().cloned());
        } else if let Some(of) = of_asset.get(name) {
            left.extend(of);
        } else if name.len() == 64 {
            hashes.insert(name.to_owned());
        }
    }
    Ok(hashes)
}

/// 정리해도 되는 파일을 모두 찾는다. 해시 순서다.
fn find(db: &Connection, root: &Path) -> Result<Vec<Found>> {
    let kept = kept(db)?;
    let mut q = db.prepare(
        "SELECT b.hash, b.size, b.format, a.display_name, r.seq, f.rel_path FROM blob b
         LEFT JOIN revision_file f ON f.blob_hash = b.hash
         LEFT JOIN revision r ON r.id = f.revision_id
         LEFT JOIN asset a ON a.id = r.asset_id
         WHERE b.removed_at IS NULL GROUP BY b.hash ORDER BY b.hash",
    )?;
    let mut rows = q.query([])?;
    let (mut found, mut known) = (vec![], HashSet::new());
    while let Some(r) = rows.next()? {
        let hash: String = r.get(0)?;
        known.insert(hash.clone());
        if kept.contains(&hash) {
            continue;
        }
        let asset: Option<String> = r.get(3)?;
        let name = match &asset {
            Some(asset) => {
                let folder = format!("{} {}번", safe_file_name(asset), r.get::<_, i64>(4)?);
                let path: String = r.get(5)?;
                [&*folder].into_iter().chain(path.split('/')).collect()
            }
            None => spare(&hash, &r.get::<_, String>(2)?),
        };
        let size = r.get::<_, i64>(1)? as u64;
        found.push(Found {
            hash,
            size,
            asset,
            name,
        });
    }
    // 기록되지 않은 파일은 옮기다가 끊긴 것이다. 이름이 내용의 해시와 같은 것만 이 앱이 만든 것으로 본다.
    for path in files_in(&root.join("blobs"), 3)? {
        let hash = path.file_name().unwrap_or_default().to_string_lossy();
        if place(root, &hash).is_ok_and(|p| p == path)
            && !known.contains(&*hash)
            && !kept.contains(&*hash)
            && hash_file(&path, &Cancel::default())? == hash
        {
            found.push(Found {
                size: fs::metadata(&path)?.len(),
                asset: None,
                name: spare(&hash, "bin"),
                hash: hash.into_owned(),
            });
        }
    }
    found.sort_by(|a, b| a.hash.cmp(&b.hash));
    Ok(found)
}

fn spare(hash: &str, format: &str) -> PathBuf {
    Path::new("중간 파일").join(format!("{}.{format}", &hash[..16]))
}

/// `depth`단계 아래에 있는 파일.
fn files_in(folder: &Path, depth: usize) -> Result<Vec<PathBuf>> {
    let mut paths = vec![folder.to_owned()];
    for _ in 0..depth {
        let mut next = vec![];
        for path in paths.iter().filter(|p| p.is_dir()) {
            for entry in fs::read_dir(path)? {
                next.push(entry?.path());
            }
        }
        paths = next;
    }
    paths.retain(|p| p.is_file());
    Ok(paths)
}

fn pile<'a>(files: impl Iterator<Item = &'a Found>) -> Pile {
    files.fold(Pile::default(), |sum, f| Pile {
        files: sum.files + 1,
        size: sum.size + f.size,
    })
}

fn token(found: &[Found]) -> String {
    let mut all = blake3::Hasher::new();
    for f in found {
        all.update(f.hash.as_bytes());
        all.update(&[u8::from(f.asset.is_some())]);
    }
    all.finalize().to_hex().to_string()
}

/// 정리할 수 있는 것을 보여 준다. 아무것도 바꾸지 않는다.
pub fn plan(lib: &Library) -> Result<Cleanup> {
    let found = lib.read(|c| find(c, lib.root()))?;
    let mut names: Vec<_> = found.iter().filter_map(|f| f.asset.clone()).collect();
    names.sort();
    names.dedup();
    Ok(Cleanup {
        token: token(&found),
        spare: pile(found.iter().filter(|f| f.asset.is_none())),
        deleted: pile(found.iter().filter(|f| f.asset.is_some())),
        names,
    })
}

/// 승인한 것을 폴더 하나에 모아 `recycle`에 넘긴다. `deleted`가 아니면 지운 에셋의 파일은 남긴다. 휴지통으로 보내지
/// 못하면 모아 둔 폴더를 그대로 두고 알려 준다.
pub fn clean(
    lib: &Library,
    approved: &str,
    deleted: bool,
    recycle: impl FnOnce(&Path) -> Result<()>,
) -> Result<Cleaned> {
    let (folder, pile) = {
        // 가져오는 중인 파일이 같은 자리로 옮겨 오는 것과 겹치지 않게 한다.
        let _one = lib.moving.lock().unwrap_or_else(PoisonError::into_inner);
        let (found, at) = lib.write(|tx| {
            // 하는 중인 작업은 방금 찾은 중간 결과를 아직 적지 않았을 수 있다.
            let busy = "SELECT EXISTS (SELECT 1 FROM job WHERE state IN ('queued', 'running'))";
            if tx.query_row(busy, [], |r| r.get(0))? {
                return Err(AppError::new(ErrorCode::InvalidInput)
                    .with_detail("하는 중인 작업이 끝난 뒤에 정리해 주세요"));
            }
            let mut found = find(tx, lib.root())?;
            if token(&found) != approved {
                return Err(ErrorCode::PlanChanged.into());
            }
            found.retain(|f| deleted || f.asset.is_none());
            let mut mark = tx.prepare("UPDATE blob SET removed_at = ?2 WHERE hash = ?1")?;
            for f in &found {
                mark.execute(params![f.hash, now_ms()])?;
            }
            let now = "SELECT strftime('%Y-%m-%d %H%M%S', 'now', 'localtime')";
            Ok((found, tx.query_row(now, [], |r| r.get::<_, String>(0))?))
        })?;
        if found.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail("정리할 것이 없습니다"));
        }
        let folder = lib.root().join(format!("{FOLDER} {at}"));
        let mut moved = vec![];
        for f in found {
            // 옮기지 못한 파일은 기록되지 않은 파일이 되어 다음에 다시 후보가 된다.
            if gather(lib, &f, &folder).is_ok() {
                moved.push(f);
            }
        }
        (folder, pile(moved.iter()))
    };
    let sent = !folder.exists() || (recycle(&folder).is_ok() && !folder.exists());
    Ok(Cleaned {
        pile,
        folder: (!sent).then(|| folder.display().to_string()),
    })
}

fn gather(lib: &Library, f: &Found, folder: &Path) -> Result<()> {
    let mut to = folder.join(&f.name);
    if to.exists() {
        to = folder.join(&f.hash[..16]).join(&f.name);
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(fs::rename(place(lib.root(), &f.hash)?, to)?)
}
