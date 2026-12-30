//! 작업 순서와 그림 규격을 파일 하나로 내보내고, 다른 라이브러리에서 읽는다.
//!
//! 쓰는 팔레트를 함께 담으므로 파일만 있으면 같은 결과가 나온다. 남이 준 파일일 수 있어, 모두 확인한 뒤
//! 한꺼번에 등록한다.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    iter,
};

use serde::{Deserialize, Serialize};
use studio_core::{
    AppError, Cancel, Category, ErrorCode, Recipe, Result, SourceInfo, SourceOrigin, StylePreset,
    Unpacked, palette, path::safe_file_name, recipe::Op,
};
use studio_processing::{Limits, probe::probe};
use studio_storage::{
    Library, Source, asset, order, preset, project, revision, rusqlite::Transaction,
};

/// 이보다 큰 파일은 읽지 않는다. 팔레트가 여럿이어도 넉넉하다.
pub const MAX_BYTES: u64 = 8 << 20;

const FORMAT: &str = "atlas-studio";
const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    version: u32,
    #[serde(default)]
    orders: Vec<Named<Recipe>>,
    #[serde(default)]
    presets: Vec<Named<StylePreset>>,
    /// 순서와 규격이 가리키는 팔레트. 열쇠는 보낸 라이브러리의 리비전이다.
    #[serde(default)]
    palettes: BTreeMap<String, Palette>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Named<T> {
    name: String,
    value: T,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Palette {
    file: String,
    text: String,
}

fn refuse<T>(why: impl ToString) -> Result<T> {
    Err(AppError::new(ErrorCode::InvalidInput).with_detail(why))
}

/// 순서와 규격이 팔레트를 가리키는 자리.
fn palettes_in<'a>(
    orders: impl IntoIterator<Item = &'a mut Recipe>,
    presets: impl IntoIterator<Item = &'a mut StylePreset>,
) -> impl Iterator<Item = &'a mut String> {
    let nodes = orders.into_iter().flat_map(|r| &mut r.nodes);
    let steps = nodes.filter_map(|n| match &mut n.op {
        Op::PaletteMap(p) => Some(&mut p.palette_revision_id),
        _ => None,
    });
    let presets = presets.into_iter();
    steps.chain(presets.filter_map(|p| p.palette_revision_id.as_mut()))
}

/// 순서나 규격, 또는 둘 다를 담은 파일의 내용.
pub fn pack(
    lib: &Library,
    order_id: Option<&str>,
    preset_revision_id: Option<&str>,
) -> Result<Vec<u8>> {
    let mut file = File {
        format: FORMAT.into(),
        version: VERSION,
        orders: vec![],
        presets: vec![],
        palettes: BTreeMap::new(),
    };
    if let Some(id) = order_id {
        let order = lib.read(|c| order::get(c, id))?;
        file.orders.push(Named {
            name: order.name,
            value: order.recipe,
        });
    }
    if let Some(id) = preset_revision_id {
        let preset = lib.read(|c| preset::get(c, id))?;
        file.presets.push(Named {
            name: preset.name,
            value: preset.spec,
        });
    }
    if file.orders.is_empty() && file.presets.is_empty() {
        return refuse("보낼 순서나 규격이 없습니다");
    }
    let orders = file.orders.iter_mut().map(|o| &mut o.value);
    for id in palettes_in(orders, file.presets.iter_mut().map(|p| &mut p.value)) {
        let (made, name) = lib.read(|c| {
            let made = revision::get(c, id)?;
            let name = asset::detail(c, &made.asset_id)?.row.name;
            Ok((made, name))
        })?;
        let text = String::from_utf8(lib.read_blob(&made.hash)?)
            .map_err(|e| AppError::new(ErrorCode::PaletteInvalid).with_detail(e))?;
        let palette = Palette {
            file: format!("{name}.{}", made.format),
            text,
        };
        file.palettes.insert(id.clone(), palette);
    }
    Ok(serde_json::to_vec_pretty(&file)?)
}

fn read(bytes: &[u8]) -> Result<File> {
    #[derive(Deserialize)]
    struct Head {
        format: String,
        version: u32,
    }
    if bytes.len() as u64 > MAX_BYTES {
        return refuse("파일이 너무 큽니다");
    }
    match serde_json::from_slice::<Head>(bytes) {
        Ok(head) if head.format == FORMAT && head.version == VERSION => {}
        Ok(head) if head.format == FORMAT => {
            return refuse(
                "이 앱보다 새 버전에서 만든 파일입니다. 앱을 새 버전으로 바꾼 뒤 여세요",
            );
        }
        _ => return refuse("ATLAS STUDIO에서 보낸 파일이 아닙니다"),
    }
    let file: File = serde_json::from_slice(bytes).map_err(|e| {
        AppError::new(ErrorCode::InvalidInput)
            .with_detail(format!("파일에 읽을 수 없는 내용이 있습니다: {e}"))
    })?;
    if file.orders.is_empty() && file.presets.is_empty() {
        return refuse("순서나 규격이 들어 있지 않습니다");
    }
    Ok(file)
}

/// 이름이 같고 내용이 다른 것이 있으면 번호를 붙인다.
fn free_name(name: &str, differs: impl Fn(&str) -> bool) -> String {
    let name = name.trim();
    let numbered = (2..).map(|n| format!("{name} {n}"));
    let mut names = iter::once(name.to_owned()).chain(numbered);
    names.find(|n| !differs(n)).unwrap_or_default()
}

/// 파일에 든 것을 모두 등록한다. 하나라도 잘못되었으면 아무것도 등록하지 않는다.
pub fn unpack(lib: &Library, project_id: &str, bytes: &[u8]) -> Result<Unpacked> {
    let mut file = read(bytes)?;
    // 쓰는 팔레트만 가져온다.
    let mut used = BTreeSet::new();
    let orders = file.orders.iter_mut().map(|o| &mut o.value);
    for id in palettes_in(orders, file.presets.iter_mut().map(|p| &mut p.value)) {
        used.insert(id.clone());
    }
    let mut palettes = vec![];
    for id in used {
        let Some(palette) = file.palettes.remove(&id) else {
            return refuse("순서나 규격이 쓰는 팔레트가 빠져 있습니다");
        };
        let name = safe_file_name(&palette.file);
        let format = name.rsplit('.').next().unwrap_or_default().to_lowercase();
        let Some(kind) = palette::Format::from_name(&format) else {
            return refuse(format!("팔레트 파일이 아닙니다: {name}"));
        };
        palette::parse(palette.text.as_bytes(), kind)?;
        palettes.push((id, name, format, palette.text));
    }
    let sources: Vec<_> = palettes
        .iter()
        .map(|p| Source::Bytes(p.3.as_bytes()))
        .collect();
    let staged = lib.stage(None, &sources, &Cancel::default())?;
    let formats: Vec<_> = palettes.iter().map(|p| &*p.2).collect();
    staged.commit(&formats, |tx, files| {
        project::get(tx, project_id)?;
        let mut out = Unpacked::default();
        let mut here = HashMap::new();
        for ((id, name, _, text), stored) in palettes.iter().zip(files) {
            let found = match asset::find_palette(tx, project_id, &stored.hash)? {
                Some(found) => found,
                None => {
                    out.palettes += 1;
                    add_palette(tx, project_id, name, text, &stored.hash)?
                }
            };
            here.insert(id.clone(), found);
        }
        let orders = file.orders.iter_mut().map(|o| &mut o.value);
        for id in palettes_in(orders, file.presets.iter_mut().map(|p| &mut p.value)) {
            id.clone_from(&here[id]);
        }
        for Named { name, value } in &file.orders {
            let have = order::list(tx)?;
            let name = free_name(name, |n| {
                have.iter().any(|o| o.name == n && o.recipe != *value)
            });
            out.orders
                .push(match have.into_iter().find(|o| o.name == name) {
                    Some(same) => same,
                    None => order::save(tx, None, &name, value)?,
                });
        }
        for Named { name, value } in &file.presets {
            let have = preset::list(tx)?;
            let name = free_name(name, |n| {
                have.iter().any(|p| p.name == n && p.spec != *value)
            });
            // 이름과 내용이 같으면 있던 것을 돌려준다.
            out.presets.push(preset::save(tx, &name, value)?);
        }
        Ok(out)
    })
}

/// 팔레트를 에셋으로 등록하고 그 리비전을 준다. 누가 만들었는지는 파일만으로 알 수 없다.
fn add_palette(
    tx: &Transaction<'_>,
    project_id: &str,
    name: &str,
    text: &str,
    hash: &str,
) -> Result<String> {
    let found = probe(text.as_bytes(), name, &Limits::default());
    let media = asset::MediaMeta {
        kind: found.kind,
        width: None,
        height: None,
        meta: found.meta,
    };
    asset::insert_media(tx, hash, &media)?;
    let id = asset::insert_original(
        tx,
        &asset::NewOriginal {
            project_id,
            category: Category::Palette,
            file_name: name,
            hash,
            with: &[],
            sheet: None,
            source: &SourceInfo {
                origin: SourceOrigin::Unknown,
                url: None,
                creator: None,
                tool: None,
                tool_version: None,
            },
            original_path: name,
            detail: serde_json::json!({ "issues": [], "missing": [] }),
        },
    )?;
    Ok(revision::list(tx, &id)?.remove(0).id)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::testing::Env;

    /// 팔레트가 있는 규격과, 그 규격에서 만든 순서.
    fn sender() -> (Env, String, String) {
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let made = env
            .lib
            .write(|tx| order::save(tx, None, "기사 도트", &recipe));
        (env, made.unwrap().id, preset.id)
    }

    fn all(env: &Env) -> (Vec<String>, Vec<String>, u32) {
        let orders = env.lib.read(order::list).unwrap();
        let presets = env.lib.read(preset::list).unwrap();
        (
            orders.into_iter().map(|o| o.name).collect(),
            presets.into_iter().map(|p| p.name).collect(),
            env.count("asset"),
        )
    }

    #[test]
    fn tc_m04_04_the_same_input_gives_the_same_result_elsewhere() {
        let (from, order_id, preset_id) = sender();
        let file = pack(&from.lib, Some(&order_id), Some(&preset_id)).unwrap();
        let to = Env::new();
        let got = unpack(&to.lib, &to.project, &file).unwrap();
        assert_eq!(
            (got.orders.len(), got.presets.len(), got.palettes),
            (1, 1, 1)
        );
        assert_eq!(
            all(&to),
            (vec!["기사 도트".into()], vec!["128px".into()], 1)
        );

        // 순서로 만든 것과 규격으로 만든 것이 모두 같다.
        let made = |env: &Env, order: &Recipe, preset_id: &str| {
            let source = Env::source(SourceOrigin::SelfMade);
            let (_, original) = env.import("기사.png", &Env::picture(7), source);
            let spec = env.lib.read(|c| preset::get(c, preset_id)).unwrap().spec;
            let order = Recipe {
                preset_revision_id: Some(preset_id.into()),
                ..order.clone()
            };
            [order, Recipe::from_preset(preset_id, &spec)].map(|recipe| {
                let id = env.convert(&original, &recipe);
                env.lib.read(|c| revision::get(c, &id)).unwrap().hash
            })
        };
        let sent = from.lib.read(order::list).unwrap().remove(0);
        assert_eq!(
            made(&from, &sent.recipe, &preset_id),
            made(&to, &got.orders[0].recipe, &got.presets[0].id)
        );
    }

    #[test]
    fn receiving_again_adds_nothing_and_never_changes_what_is_there() {
        let (from, order_id, preset_id) = sender();
        let file = pack(&from.lib, Some(&order_id), Some(&preset_id)).unwrap();
        // 같은 라이브러리의 다른 프로젝트에서 열면 있던 것을 그대로 쓴다.
        let other = from.lib.write(|tx| project::create(tx, "다음 게임", ""));
        let before = all(&from);
        let got = unpack(&from.lib, &other.unwrap().id, &file).unwrap();
        assert_eq!(
            (&got.orders[0].id, &got.presets[0].id),
            (&order_id, &preset_id)
        );
        assert_eq!((got.palettes, all(&from)), (0, before));

        // 이름은 같은데 내용이 다르면 번호를 붙여 따로 둔다.
        let to = Env::new();
        let mine = StylePreset::default();
        let recipe = Recipe::from_preset("규격", &mine);
        let kept = to.lib.write(|tx| {
            Ok((
                order::save(tx, None, "기사 도트", &recipe)?,
                preset::save(tx, "128px", &mine)?,
            ))
        });
        let kept = kept.unwrap();
        for _ in 0..2 {
            let got = unpack(&to.lib, &to.project, &file).unwrap();
            assert_eq!(
                (&*got.orders[0].name, &*got.presets[0].name),
                ("기사 도트 2", "128px 2")
            );
        }
        let names = |a: &str, b: &str| vec![a.to_owned(), b.to_owned()];
        assert_eq!(
            all(&to),
            (
                names("기사 도트", "기사 도트 2"),
                names("128px", "128px 2"),
                1
            )
        );
        assert_eq!(to.lib.read(order::list).unwrap()[0], kept.0);
        assert_eq!(to.lib.read(preset::list).unwrap()[0], kept.1);
    }

    #[test]
    fn an_order_without_a_palette_can_be_sent_alone() {
        let from = Env::new();
        let recipe = Recipe::from_preset("규격", &StylePreset::default());
        let made = from
            .lib
            .write(|tx| order::save(tx, None, "줄이기", &recipe));
        let file = pack(&from.lib, Some(&made.unwrap().id), None).unwrap();
        let to = Env::new();
        let got = unpack(&to.lib, &to.project, &file).unwrap();
        assert_eq!(got.orders[0].recipe.nodes, recipe.nodes);
        assert!(got.presets.is_empty() && got.palettes == 0);
        // 보낼 것이 없는 파일은 만들지 않는다.
        assert!(pack(&from.lib, None, None).is_err());
    }

    #[test]
    fn a_bad_file_says_why_and_leaves_nothing() {
        let (from, order_id, preset_id) = sender();
        let good = pack(&from.lib, Some(&order_id), Some(&preset_id)).unwrap();
        let good: Value = serde_json::from_slice(&good).unwrap();
        let to = Env::new();
        let refuse = |bytes: &[u8], why: &str| {
            let e = unpack(&to.lib, &to.project, bytes).unwrap_err();
            let said = e.detail.unwrap_or_default();
            assert!(said.contains(why), "{why}: {said}");
            assert_eq!(all(&to), (vec![], vec![], 0), "{why}");
        };
        refuse("그림".as_bytes(), "ATLAS STUDIO에서 보낸 파일이 아닙니다");
        refuse(br#"{"frames":{}}"#, "ATLAS STUDIO에서 보낸 파일이 아닙니다");
        refuse(&vec![b' '; MAX_BYTES as usize + 1], "너무 큽니다");

        let with = |change: &dyn Fn(&mut Value)| {
            let mut v = good.clone();
            change(&mut v);
            serde_json::to_vec(&v).unwrap()
        };
        let step = |v: &mut Value, kind: &str| {
            v["orders"][0]["value"]["nodes"][0]["type"] = json!(kind);
        };
        refuse(&with(&|v| v["version"] = json!(2)), "새 버전");
        refuse(&with(&|v| step(v, "teleport")), "읽을 수 없는 내용");
        refuse(&with(&|v| v["orders"][0]["name"] = json!(" ")), "이름은");
        refuse(&with(&|v| v["palettes"] = json!({})), "팔레트가 빠져");
        refuse(
            &with(&|v| v["presets"][0]["value"]["canvas"]["width"] = json!(0)),
            "너비와 높이",
        );
        refuse(
            &with(&|v| (v["orders"], v["presets"]) = (json!([]), json!([]))),
            "들어 있지 않습니다",
        );
        refuse(
            &with(&|v| {
                for p in v["palettes"].as_object_mut().unwrap().values_mut() {
                    p["text"] = json!("빨강");
                }
            }),
            "1번째 줄",
        );
        // 그림을 고치는 일이 아닌 단계를 끼워 넣을 수 없다.
        let mut cut =
            json!({ "type": "background_remove", "params": { "model": "x", "sha256": "x" } });
        let cut = std::mem::take(cut.as_object_mut().unwrap());
        refuse(
            &with(&|v| {
                let node = v["orders"][0]["value"]["nodes"][0].as_object_mut().unwrap();
                node.extend(cut.clone());
            }),
            "그림을 고치는 순서만",
        );
    }

    #[test]
    fn a_name_from_the_file_cannot_become_a_path() {
        let (from, order_id, _) = sender();
        let file = pack(&from.lib, Some(&order_id), None).unwrap();
        let mut v: Value = serde_json::from_slice(&file).unwrap();
        for p in v["palettes"].as_object_mut().unwrap().values_mut() {
            p["file"] = json!("../../색.hex");
        }
        let to = Env::new();
        unpack(&to.lib, &to.project, &serde_json::to_vec(&v).unwrap()).unwrap();
        let path: String = to
            .lib
            .read(|c| Ok(c.query_row("SELECT rel_path FROM revision_file", [], |r| r.get(0))?))
            .unwrap();
        assert!(!path.contains('/') && !path.contains('\\'), "{path}");
    }
}
