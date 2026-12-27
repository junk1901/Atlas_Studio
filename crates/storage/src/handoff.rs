//! 웹 서비스에 올리려고 내보낸 그림과, 그것으로 만들어 받은 에셋의 연결.

use rusqlite::{Connection, OptionalExtension, Row, params};
use studio_core::{
    AppError, ErrorCode, Handoff, HandoffResult, Received, ReferencePlace, Result, SourceInfo,
    new_id, now_ms,
};

use crate::{job::text, license, revision};

fn from_row(r: &Row<'_>) -> rusqlite::Result<(Handoff, String)> {
    let handoff = Handoff {
        id: r.get("id")?,
        set_id: r.get("set_id")?,
        created_at: r.get("created_at")?,
        views: vec![],
    };
    Ok((handoff, r.get("views_json")?))
}

fn read((mut handoff, views): (Handoff, String)) -> Result<Handoff> {
    handoff.views = serde_json::from_str(&views)?;
    Ok(handoff)
}

pub fn get(db: &Connection, id: &str) -> Result<Handoff> {
    db.query_row("SELECT * FROM handoff WHERE id = ?1", [id], from_row)
        .optional()?
        .map(read)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))?
}

/// 묶음에서 내보낸 기록. 최신이 먼저다.
pub fn for_set(db: &Connection, set_id: &str) -> Result<Vec<Handoff>> {
    let mut q = db.prepare("SELECT * FROM handoff WHERE set_id = ?1 ORDER BY id DESC")?;
    let rows: Vec<_> = q
        .query_map([set_id], from_row)?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter().map(read).collect()
}

pub fn create(db: &Connection, set_id: &str, views: &[ReferencePlace]) -> Result<Handoff> {
    let id = new_id();
    db.execute(
        "INSERT INTO handoff(id, set_id, views_json, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, set_id, serde_json::to_string(views)?, now_ms()],
    )?;
    get(db, &id)
}

/// 이 묶음의 그림으로 만들어 받은 에셋. 최신이 먼저고, 지운 것은 빠진다.
pub fn made(db: &Connection, set_id: &str) -> Result<Vec<String>> {
    let mut q = db.prepare(
        "SELECT a.id FROM handoff h JOIN handoff_result r ON r.handoff_id = h.id
         JOIN asset a ON a.id = r.asset_id AND a.deleted_at IS NULL
         WHERE h.set_id = ?1 ORDER BY a.id DESC",
    )?;
    Ok(q.query_map([set_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// 받은 모델을 올린 그림에 잇는다. 이미 이은 에셋은 그대로 둔다.
pub fn receive(
    db: &Connection,
    asset_id: &str,
    source: &SourceInfo,
    result: &HandoffResult,
) -> Result<()> {
    if for_asset(db, asset_id)?.is_some() {
        return Ok(());
    }
    let model: String = db.query_row(
        "SELECT id FROM revision WHERE asset_id = ?1 AND origin = 'original'",
        [asset_id],
        |r| r.get(0),
    )?;
    for v in get(db, &result.handoff_id)?.views {
        if revision::lineage(db, &v.revision_id)?.contains(&model) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(
                "올린 그림을 만들 때 쓴 모델입니다. 서비스에서 새로 받은 파일을 골라 주세요",
            ));
        }
        db.execute(
            "INSERT INTO revision_input(revision_id, input_revision_id, port) VALUES (?1, ?2, ?3)",
            params![model, v.revision_id, format!("view_{}", v.azimuth_deg)],
        )?;
    }
    db.execute(
        "INSERT INTO handoff_result(asset_id, handoff_id, plan, made_on) VALUES (?1, ?2, ?3, ?4)",
        params![
            asset_id,
            result.handoff_id,
            result.plan.as_str(),
            result.made_on
        ],
    )?;
    license::set_source(db, asset_id, source)?;
    match &result.license_id {
        Some(id) => license::attach(db, asset_id, id),
        None => Ok(()),
    }
}

/// 이 에셋을 만들 때 올린 그림과 요금제. 직접 가져온 에셋에는 없다.
pub fn for_asset(db: &Connection, asset_id: &str) -> Result<Option<Received>> {
    let found = db
        .query_row(
            "SELECT h.*, r.plan, r.made_on, s.name FROM handoff_result r
             JOIN handoff h ON h.id = r.handoff_id JOIN reference_set s ON s.id = h.set_id
             WHERE r.asset_id = ?1",
            [asset_id],
            |r| Ok((from_row(r)?, text(r, 4)?, r.get("made_on")?, r.get("name")?)),
        )
        .optional()?;
    found
        .map(|(row, plan, made_on, set_name)| {
            Ok(Received {
                handoff: read(row)?,
                set_name,
                plan,
                made_on,
            })
        })
        .transpose()
}
