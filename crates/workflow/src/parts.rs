//! 몸 그림에 머리카락, 옷, 장비 같은 파츠를 겹쳐 캐릭터 한 벌을 만든다.

use std::collections::BTreeMap;

use studio_core::{
    AppError, ErrorCode, Finding, PartProblem, Recipe, Result, Severity, SheetLayers, recipe::Op,
};
use studio_processing::{
    RgbaImage, atlas,
    parts::{self, Sheet},
};
use studio_storage::{Library, asset, project, revision};

use crate::{
    Item,
    pipeline::{self, Preview},
    sheet::{self, Made, regular, save, save_as_asset, stem},
};

fn invalid(detail: impl ToString) -> AppError {
    AppError::new(ErrorCode::InvalidInput).with_detail(detail)
}

/// 겹칠 그림을 프레임으로 펼친다.
fn open(lib: &Library, revision_id: &str) -> Result<Sheet> {
    let r = lib.read(|c| revision::get(c, revision_id))?;
    if r.animated {
        return Err(invalid(
            "움직이는 그림입니다. 먼저 모든 프레임을 펼쳐 주세요",
        ));
    }
    let (frames, meta) = sheet::load(lib, revision_id)?;
    let tags = meta.map(|m| m.tags).unwrap_or_default();
    Ok(Sheet { frames, tags })
}

/// 파츠 하나. 나누지 않은 시트라도 몸의 시트와 크기가 같으면 몸과 똑같이 나눈다. 겹쳐 쓰는 시트는 대개 그렇게 나온다.
fn open_part(lib: &Library, body_id: &str, body: &Sheet, item: &str) -> Result<Sheet> {
    let part = open(lib, item)?;
    let whole = part.tags.is_empty() && part.frames.len() == 1 && body.frames.len() > 1;
    let Some(meta) = sheet::meta(lib, body_id)?.filter(|_| whole) else {
        return Ok(part);
    };
    let of_body = lib.read(|c| revision::get(c, body_id))?;
    let image = &part.frames[0].image;
    // 여백을 잘라 놓은 시트의 자리는 그 그림에만 맞는다.
    let untouched = meta
        .frames
        .iter()
        .all(|f| (f.rect.w, f.rect.h) == (f.width, f.height));
    if !untouched || (of_body.width, of_body.height) != (Some(image.width()), Some(image.height()))
    {
        return Ok(part);
    }
    Ok(Sheet {
        frames: atlas::unpack(image, &meta)?,
        tags: meta.tags,
    })
}

/// 겹친 모습과 맞지 않는 파츠. 맞지 않는 것은 빼고 겹친다.
pub fn preview(
    lib: &Library,
    project_id: &str,
    op: &SheetLayers,
) -> Result<(Preview, Vec<PartProblem>)> {
    let mut body = open(lib, &op.body)?;
    let (mut opened, mut problems) = (vec![], vec![]);
    for (i, layer) in (0..).zip(&op.layers) {
        let part = open_part(lib, &op.body, &body, &layer.item)
            .map_err(|e| PartProblem {
                layer: i,
                message: e.detail.unwrap_or(e.message),
                missing: vec![],
            })
            .and_then(|part| parts::fit(&body, &part, i).map(|map| (layer, part, map)));
        match part {
            Ok(part) => opened.push(part),
            Err(problem) => problems.push(problem),
        }
    }
    let mut findings = vec![];
    for (layer, part, map) in &opened {
        if parts::cut(layer, part, map) {
            let name = lib.read(|c| revision::get(c, &layer.item))?.file_name;
            findings.push(Finding {
                rule_id: "parts.cut".into(),
                rule_version: 1,
                severity: Severity::Warn,
                message: format!("“{}”이(가) 그림 밖으로 나가 잘렸습니다", stem(&name)),
                evidence: serde_json::json!({ "x": layer.x, "y": layer.y }),
            });
        }
    }
    let layers: Vec<_> = opened
        .iter()
        .map(|(layer, part, map)| (*layer, part, map.clone()))
        .collect();
    let made = parts::stack(&body, &layers);
    let preset = lib
        .read(|c| project::get(c, project_id))?
        .preset_revision_id;
    if let Some(id) = &preset {
        let images: Vec<&RgbaImage> = made.iter().collect();
        findings.extend(pipeline::check_frames(lib, &images, id)?);
    }
    let single = sheet::meta(lib, &op.body)?.is_none();
    for (frame, image) in body.frames.iter_mut().zip(made) {
        frame.image = image;
    }
    let (image, meta) = if single {
        (body.frames.remove(0).image, None)
    } else {
        let layout = regular(body.frames.len() as u32, &body.tags);
        let (image, meta) = atlas::pack(&body.frames, &body.tags, &layout)?;
        (image, Some(meta))
    };
    let shown = Preview {
        image,
        sheet: meta,
        findings,
    };
    Ok((shown, problems))
}

/// 몸과 파츠의 리비전마다 그 에셋의 이름.
pub fn names(lib: &Library, op: &SheetLayers) -> Result<BTreeMap<String, String>> {
    let ids = std::iter::once(&op.body).chain(op.layers.iter().map(|l| &l.item));
    lib.read(|c| {
        let one = |id: &String| {
            let of = revision::get(c, id)?.asset_id;
            Ok((id.clone(), asset::detail(c, &of)?.row.name))
        };
        ids.map(one).collect()
    })
}

/// 겹친 그림을 새 에셋으로 저장한다. `asset_id`를 주면 그 에셋의 새 결과로 저장한다.
pub fn run(
    lib: &Library,
    project_id: &str,
    (name, asset_id): (&str, Option<&str>),
    op: &SheetLayers,
    item: &Item,
) -> Result<String> {
    let (shown, problems) = preview(lib, project_id, op)?;
    if !problems.is_empty() {
        let line = |p: &PartProblem| {
            let id = &op.layers[p.layer as usize].item;
            let name = lib.read(|c| revision::get(c, id))?.file_name;
            let missing = if p.missing.is_empty() {
                String::new()
            } else {
                format!(" ({})", p.missing.join(", "))
            };
            Ok(format!("{}: {}{missing}", stem(&name), p.message))
        };
        let lines: Vec<_> = problems.iter().map(line).collect::<Result<_>>()?;
        return Err(invalid(lines.join("\n")));
    }
    item.cancel.check()?;
    let preset = lib
        .read(|c| project::get(c, project_id))?
        .preset_revision_id;
    let recipe = Recipe::single("layers", Op::SheetLayers(op.clone()), preset);
    let mut ids = vec![op.body.as_str()];
    ids.extend(op.layers.iter().map(|l| l.item.as_str()));
    let made = Made {
        image: &shown.image,
        exact: None,
        sheet: shown.sheet.as_ref(),
        mask: None,
        file_name: &format!("{name}.png"),
    };
    let Some(asset_id) = asset_id else {
        let what = (&ids[..], &recipe);
        return save_as_asset(lib, project_id, None, what, &made, &shown.findings, item);
    };
    save(lib, &made, &shown.findings, item, |tx, saved| {
        let new = revision::NewDerived {
            asset_id,
            // 앞의 결과가 아니라 파츠에서 다시 만든 것이다.
            parent_id: None,
            inputs: &ids,
            recipe: &recipe,
            node_run_id: saved.node_run_id,
            file_name: saved.file_name,
            hash: saved.hash,
            sheet: saved.sheet,
            mask: saved.mask,
        };
        revision::insert_derived(tx, &new)
    })
}

/// 파츠를 겹쳐 만든 에셋의 이름. 다른 에셋에는 겹친 결과를 넣지 않는다.
pub(crate) fn name_of(lib: &Library, project_id: &str, asset_id: &str) -> Result<String> {
    let found = lib.read(|c| asset::detail(c, asset_id))?;
    let ours = |r: &studio_core::Revision| {
        let first = r.recipe.as_ref().and_then(|r| r.nodes.first());
        first.is_some_and(|n| matches!(n.op, Op::SheetLayers(_)))
    };
    if found.project_id != project_id || !found.revisions.iter().any(ours) {
        return Err(invalid("파츠를 겹쳐 만든 에셋이 아닙니다"));
    }
    Ok(found.row.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{jobs::JobSpec, license, sheet::split, testing::Env};
    use studio_core::{
        Direction, PartDepth, PartLayer, PartSlot, RightsState, SheetRow, SheetSplit, SourceInfo,
        SourceOrigin,
    };
    use studio_processing::{Rgba, encode_png};

    fn mine() -> SourceInfo {
        SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        }
    }

    /// 한 칸이 16×16이고 두 칸이 두 줄인 시트. 칸마다 `(x, y)`에서 시작하는 6×6 사각형이 있다.
    fn drawn(color: [u8; 3], (x0, y0): (u32, u32), lines: u32) -> Vec<u8> {
        let [r, g, b] = color;
        let image = RgbaImage::from_fn(32, 16 * lines, |x, y| {
            let inside = (x0..x0 + 6).contains(&(x % 16)) && (y0..y0 + 6).contains(&(y % 16));
            Rgba(if inside { [r, g, b, 255] } else { [0; 4] })
        });
        encode_png(&image).unwrap()
    }

    fn cut(env: &Env, id: &str, action: &str, ways: &[Direction]) -> String {
        let rows = ways.iter().map(|d| SheetRow {
            action: action.into(),
            direction: Some(*d),
            frames: None,
        });
        let options = SheetSplit {
            width: 16,
            height: 16,
            margin: 0,
            spacing: 0,
            duration_ms: 90,
            rows: rows.collect(),
            tiles: false,
        };
        split(&env.lib, &env.project, id, &options, &env.item()).unwrap()
    }

    fn part(item: &str, slot: PartSlot) -> PartLayer {
        PartLayer {
            item: item.into(),
            slot,
            depth: PartDepth::Auto,
            x: 0,
            y: 0,
        }
    }

    const WAYS: [Direction; 2] = [Direction::S, Direction::N];

    struct Set {
        env: Env,
        body: String,
        cape: String,
        cape_asset: String,
    }

    fn set() -> Set {
        let env = Env::new();
        let (_, body) = env.import("몸.png", &drawn([200, 0, 0], (5, 5), 2), mine());
        let unknown = Env::source(SourceOrigin::Unknown);
        let (cape_asset, cape) = env.import("망토.png", &drawn([0, 200, 0], (5, 7), 2), unknown);
        let body = cut(&env, &body, "walk", &WAYS);
        Set {
            env,
            body,
            cape,
            cape_asset,
        }
    }

    #[test]
    fn tc_m11_01_layers_become_a_new_asset_that_can_be_changed_later() {
        let Set {
            env,
            body,
            cape,
            cape_asset,
        } = set();
        let mut op = SheetLayers {
            body: body.clone(),
            // 나누지 않은 시트지만 몸과 크기가 같아 똑같이 나뉜다.
            layers: vec![part(&cape, PartSlot::Back)],
        };
        let made = run(&env.lib, &env.project, ("기사", None), &op, &env.item()).unwrap();
        let first = env.lib.read(|c| revision::get(c, &made)).unwrap();
        assert_eq!((first.file_name.as_str(), first.seq), ("기사.png", 1));
        assert_eq!(
            first.recipe.unwrap().nodes[0].op,
            Op::SheetLayers(op.clone())
        );
        let (frames, meta) = sheet::load(&env.lib, &made).unwrap();
        let meta = meta.unwrap();
        assert_eq!(
            meta,
            sheet::meta(&env.lib, &body).unwrap().unwrap(),
            "몸의 구간과 시간을 그대로 쓴다"
        );
        // 앞을 보면 몸이 망토를 가리고, 뒤를 보면 망토가 몸을 가린다.
        let at = |i: usize| *frames[i].image.get_pixel(6, 8);
        assert_eq!(at(0), Rgba([200, 0, 0, 255]));
        assert_eq!(at(2), Rgba([0, 200, 0, 255]));

        // 파츠의 권리를 이어받는다.
        let rights = || license::rights(&env.lib, &made).unwrap().state;
        assert_eq!(rights(), RightsState::Unknown);
        license::set_source(&env.lib, &cape_asset, &mine()).unwrap();
        assert_eq!(rights(), RightsState::Cleared);

        // 고치면 같은 에셋의 다음 결과가 되고 앞의 것도 남는다.
        op.layers[0].depth = PartDepth::Front;
        let name = name_of(&env.lib, &env.project, &first.asset_id).unwrap();
        assert_eq!(name, "기사");
        let to = (&*name, Some(&*first.asset_id));
        let again = run(&env.lib, &env.project, to, &op, &env.item()).unwrap();
        let second = env.lib.read(|c| revision::get(c, &again)).unwrap();
        assert_eq!((second.asset_id, second.seq), (first.asset_id, 2));
        let (frames, _) = sheet::load(&env.lib, &again).unwrap();
        assert_eq!(*frames[0].image.get_pixel(6, 8), Rgba([0, 200, 0, 255]));
        // 겹쳐 만든 것이 아닌 에셋에는 넣지 않는다.
        assert!(name_of(&env.lib, &env.project, &cape_asset).is_err());
    }

    #[test]
    fn tc_m11_02_missing_directions_stop_it_before_anything_is_saved() {
        let Set {
            env, body, cape, ..
        } = set();
        let (_, hair) = env.import("머리.png", &drawn([0, 0, 200], (5, 2), 1), mine());
        let hair = cut(&env, &hair, "hair", &[Direction::S]);
        let (_, big) = env.import("칼.png", &Env::picture(3), mine());
        let op = SheetLayers {
            body,
            layers: vec![
                part(&hair, PartSlot::Hair),
                part(&cape, PartSlot::Back),
                part(&big, PartSlot::RightHand),
            ],
        };
        let (shown, problems) = preview(&env.lib, &env.project, &op).unwrap();
        assert_eq!(problems.len(), 2);
        assert_eq!((problems[0].layer, problems[1].layer), (0, 2));
        assert_eq!(problems[0].missing, ["walk_N"]);
        let names = names(&env.lib, &op).unwrap();
        assert_eq!((names.len(), names[&big].as_str()), (4, "칼"));
        // 맞는 것만 겹쳐 보여 준다.
        assert_eq!(*shown.image.get_pixel(6, 24), Rgba([0, 200, 0, 255]));

        let before = env.count("revision");
        let failed = run(&env.lib, &env.project, ("기사", None), &op, &env.item()).unwrap_err();
        let detail = failed.detail.unwrap();
        assert!(detail.contains("머리") && detail.contains("walk_N") && detail.contains("칼"));
        assert_eq!(env.count("revision"), before);
    }

    #[test]
    fn still_pictures_can_be_layered_and_moved() {
        let env = Env::new();
        let (_, body) = env.import("몸.png", &drawn([200, 0, 0], (5, 5), 1), mine());
        let (_, hat) = env.import("모자.png", &drawn([0, 0, 200], (5, 0), 1), mine());
        let mut op = SheetLayers {
            body,
            layers: vec![part(&hat, PartSlot::Hat)],
        };
        op.layers[0].y = 1;
        let (shown, problems) = preview(&env.lib, &env.project, &op).unwrap();
        assert!(problems.is_empty() && shown.sheet.is_none() && shown.findings.is_empty());
        assert_eq!(*shown.image.get_pixel(6, 6), Rgba([0, 0, 200, 255]));
        assert_eq!(*shown.image.get_pixel(6, 0), Rgba([0; 4]));
        op.layers[0].y = -1;
        let (shown, _) = preview(&env.lib, &env.project, &op).unwrap();
        assert_eq!(shown.findings[0].rule_id, "parts.cut");

        let none = SheetLayers {
            layers: vec![],
            ..op.clone()
        };
        let spec = |name: &str, op| JobSpec::layers(&env.lib, &env.project, (name, None), op);
        assert!(spec("기사", none).is_err());
        assert!(spec(" ", op.clone()).is_err());
        assert!(spec("기사", op).is_ok());
    }
}
