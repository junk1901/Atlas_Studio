//! 다른 모델의 출발점으로 쓰려고 등록한 모델.

use rusqlite::{Connection, OptionalExtension, params};
use studio_core::{BaseKind, BaseMesh, Result, RevisionState, now_ms};

use crate::{job::text, revision};

/// 등록하거나 종류를 바꾼다. `None`이면 등록을 푼다. 에셋과 결과는 그대로 남는다.
pub fn set(db: &Connection, asset_id: &str, kind: Option<BaseKind>) -> Result<()> {
    match kind {
        Some(kind) => db.execute(
            "INSERT INTO base_mesh(asset_id, kind, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(asset_id) DO UPDATE SET kind = excluded.kind",
            params![asset_id, kind.as_str(), now_ms()],
        )?,
        None => db.execute("DELETE FROM base_mesh WHERE asset_id = ?1", [asset_id])?,
    };
    Ok(())
}

/// 등록한 종류. 등록하지 않았으면 없다.
pub fn kind(db: &Connection, asset_id: &str) -> Result<Option<BaseKind>> {
    let mut q = db.prepare("SELECT kind FROM base_mesh WHERE asset_id = ?1")?;
    Ok(q.query_row([asset_id], |r| text(r, 0)).optional()?)
}

/// 프로젝트의 기본 모델. 이름순이고, 지운 에셋은 빠졌다가 되살리면 돌아온다.
pub fn list(db: &Connection, project_id: &str) -> Result<Vec<BaseMesh>> {
    let mut q = db.prepare(
        "SELECT a.id, a.display_name, b.kind, a.rights_state FROM base_mesh b
         JOIN asset a ON a.id = b.asset_id AND a.deleted_at IS NULL
         JOIN project_asset p ON p.asset_id = a.id AND p.project_id = ?1
         ORDER BY a.display_name, a.id",
    )?;
    let rows: Vec<_> = q
        .query_map([project_id], |r| {
            Ok((r.get(0)?, r.get(1)?, text(r, 2)?, text(r, 3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let one = |(asset_id, name, kind, rights): (String, _, _, _)| {
        let all = revision::list(db, &asset_id)?;
        let usable = |r: &&studio_core::Revision| {
            r.state == RevisionState::Approved && r.format == "glb" && r.model.is_some()
        };
        Ok(BaseMesh {
            asset_id,
            name,
            kind,
            rights,
            ready: all.iter().find(usable).cloned(),
            // 원본은 지울 수 없으므로 하나는 늘 있다.
            latest: all
                .into_iter()
                .next()
                .ok_or(studio_core::ErrorCode::Internal)?,
        })
    };
    rows.into_iter().map(one).collect()
}
