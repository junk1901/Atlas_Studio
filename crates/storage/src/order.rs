//! 이름을 붙여 저장한 작업 순서.

use rusqlite::{Connection, params, params_from_iter};
use studio_core::{AppError, ErrorCode, Order, Recipe, Result, new_id, now_ms};

use crate::project::{clean_name, expect_one};

const SELECT: &str = "SELECT id, name, graph_json, updated_at FROM workflow";

fn read(db: &Connection, rest: &str, by: &[&str]) -> Result<Vec<Order>> {
    let mut q = db.prepare(&format!("{SELECT} {rest}"))?;
    let rows = q
        .query_map(params_from_iter(by), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(id, name, json, updated_at)| {
            Ok(Order {
                id,
                name,
                recipe: serde_json::from_str(&json)?,
                updated_at,
            })
        })
        .collect()
}

pub fn list(db: &Connection) -> Result<Vec<Order>> {
    read(db, "ORDER BY name", &[])
}

pub fn get(db: &Connection, id: &str) -> Result<Order> {
    read(db, "WHERE id = ?1", &[id])?
        .pop()
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(id))
}

/// `id`를 주면 그 순서를 고치고, 아니면 새로 만든다.
pub fn save(db: &Connection, id: Option<&str>, name: &str, recipe: &Recipe) -> Result<Order> {
    let name = clean_name(name)?;
    recipe.validate_order()?;
    let free = Recipe {
        preset_revision_id: None,
        ..recipe.clone()
    };
    if read(db, "WHERE name = ?1", &[name])?
        .iter()
        .any(|o| Some(&*o.id) != id)
    {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
            "같은 이름의 순서가 있습니다: {name}. 다른 이름을 적어 주세요"
        )));
    }
    let json = serde_json::to_string(&free)?;
    let id = match id {
        Some(id) => {
            let changed = db.execute(
                "UPDATE workflow SET name = ?2, graph_json = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, name, json, now_ms()],
            )?;
            expect_one(changed, id)?;
            id.to_owned()
        }
        None => {
            let id = new_id();
            db.execute(
                "INSERT INTO workflow(id, name, graph_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![id, name, json, now_ms()],
            )?;
            id
        }
    };
    get(db, &id)
}

pub fn delete(db: &Connection, id: &str) -> Result<()> {
    expect_one(db.execute("DELETE FROM workflow WHERE id = ?1", [id])?, id)
}

#[cfg(test)]
mod tests {
    use studio_core::StylePreset;

    use super::*;
    use crate::Library;

    #[test]
    fn tc_m17_06_an_order_is_read_back_as_it_was_saved() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::create(dir.path()).unwrap();
        let recipe = Recipe::from_preset("규격", &StylePreset::default());
        let save =
            |id: Option<&str>, name: &str, r: &Recipe| lib.write(|tx| super::save(tx, id, name, r));
        let made = save(None, " 기사 도트 ", &recipe).unwrap();
        // 어느 프로젝트에서나 쓰므로 규격은 할 때 정한다.
        let free = Recipe {
            preset_revision_id: None,
            ..recipe.clone()
        };
        assert_eq!((&*made.name, &made.recipe), ("기사 도트", &free));
        assert_eq!(lib.read(list).unwrap(), std::slice::from_ref(&made));

        // 고치면 그 자리에서 바뀐다.
        let mut shorter = free.clone();
        shorter.nodes.truncate(2);
        let changed = save(Some(&made.id), "기사", &shorter).unwrap();
        assert_eq!((&changed.id, &changed.recipe), (&made.id, &shorter));
        assert_eq!(lib.read(list).unwrap(), std::slice::from_ref(&changed));

        // 이름이 같으면 무엇을 고르는지 알 수 없다.
        let e = save(None, "기사", &recipe).unwrap_err();
        assert!(e.detail.unwrap().contains("같은 이름"));
        assert_eq!(
            save(Some("없음"), "새 이름", &recipe).unwrap_err().code,
            ErrorCode::NotFound
        );

        // 실행할 수 없는 순서와 그림을 고치는 일이 아닌 것은 저장하지 않는다.
        let mut broken = free.clone();
        broken.nodes.remove(0);
        save(None, "끊긴 순서", &broken).unwrap_err();
        let model = Recipe::from_model("규격", &StylePreset::default(), None);
        save(None, "3D", &model).unwrap_err();

        lib.write(|tx| delete(tx, &made.id)).unwrap();
        assert!(lib.read(list).unwrap().is_empty());
        lib.write(|tx| delete(tx, &made.id)).unwrap_err();
    }
}
