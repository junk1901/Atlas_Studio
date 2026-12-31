//! 이펙트로 쓸 시트. 겹치는 방법과 반복을 정하고, 반투명한 곳의 색을 바로잡는다.

use studio_core::{
    AppError, EffectMeta, ErrorCode, PictureAlpha, Result, Revision, SheetEffect, SheetMeta,
    recipe::Op,
};
use studio_processing::{RgbaImage, atlas, vfx};
use studio_storage::{Library, revision};

use crate::{
    Item,
    pipeline::load_image,
    sheet::{self, attach},
};

/// 한 장을 이보다 오래 보여 주는 이펙트는 없다.
const MAX_MS: u32 = 10_000;

fn invalid(detail: &str) -> AppError {
    AppError::new(ErrorCode::InvalidInput).with_detail(detail)
}

/// 보여 주는 방법을 정하기 전의 시트.
struct Before {
    id: String,
    image: RgbaImage,
    sheet: SheetMeta,
}

/// 다시 정할 때는 앞에서 정한 것이 아니라 그 바탕에서 시작한다. 색을 두 번 바로잡지 않는다.
fn before(lib: &Library, revision_id: &str) -> Result<Before> {
    let r = lib.read(|c| revision::get(c, revision_id))?;
    let id = match (settled(&r), r.parent_id) {
        (true, Some(parent)) => parent,
        _ => r.id,
    };
    let sheet = sheet::meta(lib, &id)?
        .ok_or_else(|| invalid("먼저 시트로 묶거나 프레임으로 나눠 주세요"))?;
    Ok(Before {
        image: load_image(lib, &id)?,
        sheet,
        id,
    })
}

fn settled(r: &Revision) -> bool {
    let first = r.recipe.as_ref().and_then(|r| r.nodes.first());
    first.is_some_and(|n| matches!(n.op, Op::SheetEffect(_)))
}

/// 정하기 전에 화면이 알아야 할 것.
pub struct Look {
    /// 바탕이 되는 리비전.
    pub from: String,
    pub sheet: SheetMeta,
    /// 색에 투명도를 미리 곱해 둔 그림이라면 되돌린 것. 있으면 어느 쪽이 맞는지 사람에게 묻는다.
    pub fixed: Option<RgbaImage>,
    /// 검은 바탕에 그린 그림이라 빛나게 겹쳐야 한다.
    pub on_black: bool,
}

pub fn look(lib: &Library, revision_id: &str) -> Result<Look> {
    let from = before(lib, revision_id)?;
    Ok(Look {
        fixed: vfx::doubtful(&from.image),
        on_black: vfx::on_black(&from.image),
        from: from.id,
        sheet: from.sheet,
    })
}

/// 보여 주는 방법을 붙인 새 리비전을 만든다.
pub fn set(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    op: &SheetEffect,
    item: &Item,
) -> Result<String> {
    if op.duration_ms.is_some_and(|ms| ms == 0 || ms > MAX_MS) {
        return Err(invalid("한 장을 보여 줄 시간은 1~10000밀리초입니다"));
    }
    let mut from = before(lib, revision_id)?;
    if op.alpha == PictureAlpha::Premultiplied {
        from.image = vfx::doubtful(&from.image)
            .ok_or_else(|| invalid("색이 이미 바르게 적힌 그림이라 고칠 것이 없습니다"))?;
    }
    for f in &mut from.sheet.frames {
        f.duration_ms = op.duration_ms.unwrap_or(f.duration_ms);
    }
    from.sheet.effect = Some(EffectMeta {
        blend: op.blend,
        looped: op.looped,
    });
    let frames = atlas::unpack(&from.image, &from.sheet)?;
    let frames: Vec<_> = frames.iter().map(|f| &f.image).collect();
    attach(
        lib,
        project_id,
        &from.id,
        Op::SheetEffect(op.clone()),
        (&from.image, Some(&from.sheet), &frames),
        item,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export, jobs::PipelineInput, review, sheet::pack, testing::Env};
    use serde_json::{Value, json};
    use std::{fs, path::PathBuf, process::Command};
    use studio_core::{
        BlendMode, Decision, DecisionRequest, ExportEngine, ExportRequest, ExportUsage, Recipe,
        SheetPack, SourceInfo, SourceOrigin, recipe::Despeckle,
    };
    use studio_processing::{Limits, Rgba, decode, encode_png};

    const HIT: SheetEffect = SheetEffect {
        alpha: PictureAlpha::Straight,
        blend: BlendMode::Add,
        looped: false,
        duration_ms: Some(40),
    };

    const GRID: SheetPack = SheetPack {
        columns: Some(3),
        margin: 0,
        spacing: 0,
        extrude: 0,
        max_side: 2048,
        duration_ms: 100,
    };

    fn mine() -> SourceInfo {
        SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        }
    }

    fn approve(env: &Env, id: &str) {
        let r = DecisionRequest {
            revision_id: id.into(),
            project_id: env.project.clone(),
            decision: Decision::Approved,
            note: String::new(),
            waived_rules: vec![],
        };
        review::decide(&env.lib, &r).unwrap();
    }

    /// 가운데 색이 `middle`이고 장마다 조금씩 커지는 네모 세 장을 묶은 시트.
    fn burst(env: &Env, name: &str, edge: [u8; 4], middle: [u8; 4]) -> String {
        let one = |i: u32| {
            let image = RgbaImage::from_fn(16, 16, |x, y| {
                let near = x.abs_diff(8).max(y.abs_diff(8)) <= 2 + i;
                Rgba(if near { middle } else { edge })
            });
            let label = format!("{name}_{i}.png");
            let (_, revision_id) = env.import(&label, &encode_png(&image).unwrap(), mine());
            PipelineInput { revision_id, label }
        };
        let inputs: Vec<_> = (0..3).map(one).collect();
        pack(&env.lib, &env.project, &inputs, name, &GRID, &env.item()).unwrap()
    }

    #[test]
    fn tc_m15_01_the_blend_and_the_speed_are_kept_with_the_sheet() {
        let env = Env::new();
        env.use_preset();
        let raw = burst(&env, "타격", [0; 4], [255, 120, 0, 128]);
        let seen = look(&env.lib, &raw).unwrap();
        assert!(seen.fixed.is_none() && !seen.on_black);
        let set = |id: &str, op: &SheetEffect| set(&env.lib, &env.project, id, op, &env.item());
        let made = set(&raw, &HIT).unwrap();
        let meta = |id: &str| sheet::meta(&env.lib, id).unwrap().unwrap();
        let of = |id: &str| meta(id).effect;
        let effect = |blend, looped| Some(EffectMeta { blend, looped });
        assert_eq!(of(&made), effect(BlendMode::Add, false));
        assert!(meta(&made).frames.iter().all(|f| f.duration_ms == 40));
        let findings = env.lib.read(|c| revision::findings(c, &made)).unwrap();
        let rules: Vec<_> = findings.iter().map(|f| f.rule_id.as_str()).collect();
        assert!(
            !rules.contains(&"alpha.partial") && !rules.contains(&"size.canvas"),
            "번지는 빛은 반투명한 것이 보통이다: {rules:?}"
        );

        // 다시 정하면 바탕에 잇는다. 시간을 적지 않으면 시트의 시간이다.
        let again = SheetEffect {
            looped: true,
            duration_ms: None,
            ..HIT
        };
        let again = set(&made, &again).unwrap();
        let r = env.lib.read(|c| revision::get(c, &again)).unwrap();
        assert_eq!(r.parent_id.as_deref(), Some(raw.as_str()));
        assert_eq!(of(&again), effect(BlendMode::Add, true));
        assert_eq!(meta(&again).frames[0].duration_ms, 100);

        // 그림을 더 고치거나 같은 것끼리 묶어도 남는다.
        let clean = Recipe::single("clean", Op::Despeckle(Despeckle {}), None);
        assert_eq!(of(&env.convert(&again, &clean)), of(&again));
        let both = |ids: [&String; 2]| {
            let inputs = ids.map(|id| PipelineInput {
                revision_id: id.clone(),
                label: "타격".into(),
            });
            let made = pack(&env.lib, &env.project, &inputs, "둘", &GRID, &env.item());
            of(&made.unwrap())
        };
        assert_eq!(both([&again, &again]), of(&again));
        assert_eq!(both([&again, &made]), None, "서로 다르면 다시 정하게 한다");

        for (bad, op) in [
            (
                &raw,
                SheetEffect {
                    duration_ms: Some(0),
                    ..HIT
                },
            ),
            // 투명도보다 밝은 색이 있으니 미리 곱해 둔 그림이 아니다.
            (
                &raw,
                SheetEffect {
                    alpha: PictureAlpha::Premultiplied,
                    ..HIT
                },
            ),
        ] {
            assert!(set(bad, &op).is_err());
        }
        let (_, one) = env.import("한 장.png", &Env::picture(1), mine());
        assert!(set(&one, &HIT).is_err() && look(&env.lib, &one).is_err());
    }

    #[test]
    fn tc_m15_01_colours_darkened_beforehand_are_restored_once() {
        let env = Env::new();
        let raw = burst(&env, "연기", [0; 4], [100, 50, 0, 100]);
        let seen = look(&env.lib, &raw).unwrap();
        let fixed = seen.fixed.expect("어느 쪽인지 물어야 한다");
        assert_eq!(fixed.get_pixel(8, 8).0, [255, 128, 0, 100]);
        let op = SheetEffect {
            alpha: PictureAlpha::Premultiplied,
            blend: BlendMode::Normal,
            ..HIT
        };
        let mut id = raw.clone();
        for _ in 0..2 {
            id = set(&env.lib, &env.project, &id, &op, &env.item()).unwrap();
            assert_eq!(load_image(&env.lib, &id).unwrap(), fixed);
            assert_eq!(look(&env.lib, &id).unwrap().from, raw, "바탕을 보고 묻는다");
        }
        let dark = burst(&env, "번개", [0, 0, 0, 255], [90, 90, 255, 255]);
        assert!(look(&env.lib, &dark).unwrap().on_black);
    }

    /// 빛나게 정한 타격과 보통으로 정한 횃불을 내보낸다. 폴더와 목록을 돌려준다.
    fn exported(engine: ExportEngine) -> (Env, PathBuf, Value) {
        let env = Env::new();
        let calm = SheetEffect {
            blend: BlendMode::Normal,
            looped: true,
            ..HIT
        };
        for (name, op) in [("타격", HIT), ("횃불", calm)] {
            let raw = burst(&env, name, [0; 4], [200, 120, 0, 128]);
            let id = set(&env.lib, &env.project, &raw, &op, &env.item()).unwrap();
            approve(&env, &id);
        }
        let out = env.dir.path().join("게임");
        fs::create_dir(&out).unwrap();
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            engine,
            maps: Default::default(),
            ui_scale: 1,
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        let hash = export::plan(&env.lib, &request).unwrap().plan_hash;
        export::run(&env.lib, &request, &hash, false, &env.item()).unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/verify_export.py"
        );
        let mut python = Command::new("python");
        let said = python.args(["-I", script]).arg(&out).output().unwrap();
        let text = [said.stdout, said.stderr].concat();
        assert!(said.status.success(), "{}", String::from_utf8_lossy(&text));
        let manifest = fs::read(out.join(export::MANIFEST)).unwrap();
        (env, out, serde_json::from_slice(&manifest).unwrap())
    }

    #[test]
    fn tc_m15_01_the_export_tells_how_to_show_it() {
        let (_env, _, manifest) = exported(ExportEngine::Generic);
        let effect = |i: usize| manifest["items"][i]["sheet"]["effect"].clone();
        assert_eq!(effect(0), json!({ "blend": "add", "loop": false }));
        assert_eq!(effect(1), json!({ "blend": "normal", "loop": true }));
    }

    #[test]
    fn tc_m15_01_each_engine_adds_the_light_and_plays_it_once() {
        let (_env, out, _) = exported(ExportEngine::Godot);
        let read = |path: &str| fs::read_to_string(out.join("character").join(path)).unwrap();
        let (hit, torch) = (read("타격.tscn"), read("횃불.tscn"));
        for want in [
            "[sub_resource type=\"CanvasItemMaterial\" id=\"glow\"]\nblend_mode = 1\n",
            "material = SubResource(\"glow\")\n",
            "\"loop\": false",
        ] {
            assert!(hit.contains(want), "{want}\n{hit}");
        }
        assert!(!torch.contains("glow") && torch.contains("\"loop\": true"));

        let (_env, out, _) = exported(ExportEngine::Unity);
        let read = |path: &str| fs::read_to_string(out.join("character").join(path)).unwrap();
        assert!(!out.join("character/횃불.mat").exists());
        let meta = read("타격.mat.meta");
        let guid = meta.lines().find_map(|l| l.strip_prefix("guid: ")).unwrap();
        let used = format!("{{fileID: 2100000, guid: {guid}, type: 2}}");
        assert!(read("타격.prefab").contains(&used));
        assert!(!read("횃불.prefab").contains("2100000"));
        assert!(read("타격.controller").contains("m_LoopTime: 0"));
        assert!(read("횃불.controller").contains("m_LoopTime: 1"));
    }

    /// 푸른 바탕 (40, 60, 80)에 왼쪽은 타격, 오른쪽은 횃불의 첫 장을 가운데에 맞춰 그린 32×16 그림을 본다.
    fn shows_the_light(drawn: &[u8]) {
        let drawn = decode::decode(drawn, &Limits::default()).unwrap().image;
        for (x, y, want) in [
            // 40 + 200 × 0.5, 60 + 120 × 0.5
            (8, 8, [140, 120, 80]),
            // 두 색의 가운데
            (24, 8, [120, 90, 40]),
            (1, 1, [40, 60, 80]),
            (30, 1, [40, 60, 80]),
        ] {
            let got = drawn.get_pixel(x, y).0;
            let near = (0..3).all(|i| got[i].abs_diff(want[i]) <= 2);
            assert!(near, "({x}, {y}): {got:?}, 바라는 색 {want:?}");
        }
    }

    /// 실행: `STUDIO_GODOT`에 godot 콘솔 실행 파일의 경로를 넣고 `--ignored`.
    #[test]
    #[ignore = "Godot가 깔린 PC에서만 실행한다"]
    fn tc_m15_01_real_godot_shows_the_light() {
        let exe = std::env::var_os("STUDIO_GODOT").expect("STUDIO_GODOT가 필요합니다");
        let (_env, game, _) = exported(ExportEngine::Godot);
        fs::write(game.join("project.godot"), "config_version=5\n").unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/godot/effect.gd"
        );
        fs::copy(script, game.join("effect.gd")).unwrap();
        for args in [
            &["--headless", "--import"][..],
            &[
                "--rendering-method",
                "gl_compatibility",
                "--script",
                "res://effect.gd",
            ],
        ] {
            let mut godot = Command::new(&exe);
            let made = godot.arg("--path").arg(&game).args(args).output().unwrap();
            let said = [made.stdout, made.stderr].concat();
            let said = String::from_utf8_lossy(&said);
            assert!(
                !said.contains("ERROR") && !said.contains("WARNING"),
                "{said}"
            );
        }
        shows_the_light(&fs::read(game.join("이펙트.png")).unwrap());
    }

    /// 실행: `STUDIO_UNITY`에 Unity.exe의 경로를 넣고 `--ignored`. 라이선스가 있어야 한다.
    #[test]
    #[ignore = "Unity가 깔린 PC에서만 실행한다"]
    fn tc_m15_01_real_unity_shows_the_light() {
        let exe = std::env::var_os("STUDIO_UNITY").expect("STUDIO_UNITY가 필요합니다");
        let (env, out, _) = exported(ExportEngine::Unity);
        let game = env.dir.path().join("game");
        fs::create_dir_all(game.join("Assets/Editor")).unwrap();
        fs::rename(out.join("character"), game.join("Assets/character")).unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/unity/Effect.cs"
        );
        fs::copy(script, game.join("Assets/Editor/Effect.cs")).unwrap();
        let ran = Command::new(exe)
            .args(["-batchmode", "-quit", "-executeMethod", "Effect.Run"])
            .args(["-logFile", "-", "-projectPath"])
            .arg(&game)
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "{log}");
        shows_the_light(&fs::read(game.join("이펙트.png")).unwrap());
    }
}
