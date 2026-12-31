//! 타일셋과 맵 파일. 타일셋은 종류가 "타일"이고 칸이 고르게 놓인 시트다.

use studio_core::{Category, ErrorCode, Finding, MapInfo, Result, SheetMeta};
use studio_processing::{
    RgbaImage, links, tilemap,
    tiles::{self, Grid},
};
use studio_storage::{Library, asset, preset, revision};

use crate::pipeline;

/// 이 에셋의 시트가 타일셋이면 칸이 놓인 규칙. 다른 종류의 시트는 움직임으로 본다.
pub fn grid(lib: &Library, asset_id: &str, meta: Option<&SheetMeta>) -> Result<Option<Grid>> {
    let category = lib.read(|c| asset::label(c, asset_id))?.1;
    let meta = meta.filter(|_| category == Category::Tile);
    Ok(meta.and_then(tiles::grid))
}

/// 타일마다 색과 투명한 곳만 본다. 크기는 규격과 다른 것이 보통이고, 빈 칸도 있을 수 있다.
pub fn check(
    lib: &Library,
    images: &[&RgbaImage],
    preset_revision_id: &str,
    name: &str,
) -> Result<Vec<Finding>> {
    let mut spec = lib.read(|c| preset::get(c, preset_revision_id))?.spec;
    let Some(first) = images.first() else {
        return Ok(vec![]);
    };
    (spec.canvas.width, spec.canvas.height) = first.dimensions();
    spec.pixel_size = 1;
    pipeline::check_spec(lib, images, &spec, Some(name))
}

/// 맵이나 타일셋 파일에 든 것. 그런 파일이 아니면 없다.
pub fn map_info(lib: &Library, revision_id: &str) -> Result<Option<MapInfo>> {
    let file = lib.read(|c| revision::get(c, revision_id))?;
    if !tilemap::reads(&file.format) {
        return Ok(None);
    }
    let size = lib.blob_path(&file.hash)?.metadata()?.len();
    if links::bytes_to_read(&file.format).is_none_or(|max| size > max) {
        return Err(ErrorCode::LimitExceeded.into());
    }
    tilemap::read(&file.format, &lib.read_blob(&file.hash)?).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export, review, sheet, testing::Env};
    use std::{fs, path::Path, path::PathBuf, process::Command};
    use studio_core::{
        Decision, DecisionRequest, ExportEngine, ExportPlan, ExportRequest, ExportUsage, MapEditor,
        Recipe, Rect, SheetSplit, SourceInfo, SourceOrigin,
        recipe::{Despeckle, Op},
    };
    use studio_processing::{Limits, Rgba, atlas::Frame, decode, encode_png, pixel};

    const SPLIT: SheetSplit = SheetSplit {
        width: 16,
        height: 16,
        margin: 1,
        spacing: 2,
        duration_ms: 0,
        rows: vec![],
        tiles: true,
    };

    /// 여백 1, 간격 2인 타일 4×3칸. 칸마다 색과 무늬가 다르고 마지막 칸은 비었다. 오른쪽에 5픽셀이 남는다.
    fn town() -> RgbaImage {
        RgbaImage::from_fn(77, 54, |x, y| {
            let cell = |v: u32| v.checked_sub(1).map(|v| (v / 18, v % 18));
            match (cell(x), cell(y)) {
                (Some((c, x)), Some((r, y))) if x < 16 && y < 16 && c < 4 && (c, r) != (3, 2) => {
                    Rgba([
                        (c * 60) as u8,
                        (r * 80) as u8,
                        (x * 9 + y * 5) as u8 + 20,
                        255,
                    ])
                }
                _ => Rgba([0; 4]),
            }
        })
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

    /// 타일로 나눈 그림 하나. 원본과 나눈 결과의 ID를 준다.
    fn split(env: &Env, image: &RgbaImage) -> (String, String) {
        let mine = SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        };
        let (asset, original) = env.import("마을.png", &encode_png(image).unwrap(), mine);
        env.lib
            .write(|tx| asset::set_category(tx, &asset, Category::Tile))
            .unwrap();
        let id = sheet::split(&env.lib, &env.project, &original, &SPLIT, &env.item()).unwrap();
        (original, id)
    }

    struct Out {
        env: Env,
        dir: PathBuf,
        request: ExportRequest,
        frames: Vec<Frame>,
    }

    impl Out {
        fn run(&self, overwrite: bool) -> ExportPlan {
            let plan = export::plan(&self.env.lib, &self.request).unwrap();
            let (lib, item) = (&self.env.lib, self.env.item());
            export::run(lib, &self.request, &plan.plan_hash, overwrite, &item).unwrap();
            plan
        }

        /// 엔진이 타일 4×3칸을 빈틈없이 놓아 그린 그림이 원래 타일과 점마다 같은지 본다.
        fn same_as_drawn(&self, file: &Path) {
            let drawn = decode::decode(&fs::read(file).unwrap(), &Limits::default()).unwrap();
            assert_eq!(drawn.image.dimensions(), (64, 48));
            for (i, f) in self.frames.iter().enumerate() {
                let (x, y) = (i as u32 % 4 * 16, i as u32 / 4 * 16);
                let own = pixel::crop(&drawn.image, Rect { x, y, w: 16, h: 16 }).unwrap();
                let same = |(a, b): (&Rgba<u8>, &Rgba<u8>)| a == b || (a.0[3], b.0[3]) == (0, 0);
                assert!(own.pixels().zip(f.image.pixels()).all(same), "{i}번 타일");
            }
        }
    }

    fn exported(engine: ExportEngine, maps: MapEditor) -> Out {
        let env = Env::new();
        let (_, id) = split(&env, &town());
        approve(&env, &id);
        let dir = env.dir.path().join("게임");
        fs::create_dir(&dir).unwrap();
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: dir.to_string_lossy().into_owned(),
            engine,
            maps,
            ui_scale: 1,
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        let frames = sheet::load(&env.lib, &id).unwrap().0;
        let out = Out {
            env,
            dir,
            request,
            frames,
        };
        out.run(false);
        out
    }

    #[test]
    fn tc_m13_01_splitting_tells_what_is_wrong_and_ignores_the_size_of_the_project() {
        let env = Env::new();
        env.use_preset();
        let (_, id) = split(&env, &town());
        let found = env.lib.read(|c| revision::findings(c, &id)).unwrap();
        let rules: Vec<_> = found.iter().map(|f| f.rule_id.as_str()).collect();
        assert!(rules.contains(&"tile.cut") && rules.contains(&"tile.empty"));
        assert!(
            !rules.contains(&"size.canvas") && !rules.contains(&"image.empty"),
            "{rules:?}"
        );
    }

    /// 맵은 타일을 번호로 가리킨다. 색을 바꿔도 번호가 그대로여야 한다.
    #[test]
    fn tc_m13_01_converting_keeps_the_place_of_every_tile() {
        let env = Env::new();
        // 여덟 칸짜리 시트는 보통 세 칸씩 놓는다. 타일셋은 네 칸 그대로여야 한다.
        let two = Rect {
            x: 0,
            y: 0,
            w: 77,
            h: 36,
        };
        let (_, id) = split(&env, &pixel::crop(&town(), two).unwrap());
        let recipe = Recipe::chain(None, vec![("despeckle", Op::Despeckle(Despeckle {}))]);
        let made = env.convert(&id, &recipe);
        let r = env.lib.read(|c| revision::get(c, &made)).unwrap();
        let meta = sheet::meta(&env.lib, &made).unwrap();
        let grid = grid(&env.lib, &r.asset_id, meta.as_ref()).unwrap().unwrap();
        assert_eq!((grid.columns, grid.rows, grid.tile), (4, 2, (16, 16)));
    }

    #[test]
    fn tc_m13_03_files_for_the_chosen_editor_go_out_and_are_never_overwritten() {
        let names = |engine, maps| {
            let out = exported(engine, maps);
            let mut names: Vec<_> = fs::read_dir(out.dir.join("tile"))
                .unwrap()
                .map(|f| f.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            (out, names)
        };
        let (_, unity) = names(ExportEngine::Unity, MapEditor::Tiled);
        assert_eq!(
            unity,
            ["마을.json", "마을.png", "마을.png.meta", "마을.tsx"]
        );
        let (out, godot) = names(ExportEngine::Godot, MapEditor::Ldtk);
        assert_eq!(
            godot,
            [
                "마을.json",
                "마을.ldtk",
                "마을.png",
                "마을.tres",
                "마을.tscn"
            ]
        );
        let manifest = fs::read(out.dir.join(export::MANIFEST)).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(
            manifest["items"][0]["tileset"],
            serde_json::json!({ "tile": [16, 16], "columns": 4, "rows": 3, "margin": 1, "spacing": 2, "empty": [11] })
        );

        // LDtk에서 그린 맵은 다시 내보내도 남고, 지운 파일은 다시 생긴다.
        fs::write(out.dir.join("tile/마을.ldtk"), "사람이 그린 맵").unwrap();
        fs::remove_file(out.dir.join("tile/마을.tres")).unwrap();
        let plan = out.run(true);
        assert_eq!(plan.items[0].tile, Some((16, 16)));
        assert_eq!(
            plan.items[0].kept_paths,
            ["tile/마을.tscn", "tile/마을.ldtk"]
        );
        assert_eq!(plan.items[0].engine_paths, ["tile/마을.tres"]);
        assert!(!plan.conflicts.iter().any(|p| p.ends_with(".ldtk")));
        let map = fs::read_to_string(out.dir.join("tile/마을.ldtk")).unwrap();
        assert_eq!(map, "사람이 그린 맵");
        assert!(out.dir.join("tile/마을.tres").is_file());
    }

    #[test]
    fn tc_m13_02_map_files_are_summed_up_and_kept_as_they_are() {
        let env = Env::new();
        let bytes = b"<map version='1.10' width='3' height='2' tilewidth='16' tileheight='16' mood='1'><layer name='a'/></map>";
        let (_, id) = env.import("마을.tmx", bytes, Env::source(SourceOrigin::Unknown));
        let info = map_info(&env.lib, &id).unwrap().unwrap();
        assert_eq!(
            (info.size, info.unknown),
            (Some((3, 2)), vec!["map의 mood".into()])
        );
        let hash = env.lib.read(|c| revision::get(c, &id)).unwrap().hash;
        assert_eq!(env.lib.read_blob(&hash).unwrap(), bytes);
        let (_, picture) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Unknown),
        );
        assert_eq!(map_info(&env.lib, &picture).unwrap(), None);
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
    }

    /// 실제 Godot로 타일을 칠해 본다. 실행: `STUDIO_GODOT`에 godot 콘솔 실행 파일의 경로를 넣고 `--ignored`.
    #[test]
    #[ignore = "Godot가 깔린 PC에서만 실행한다"]
    fn tc_m23_04_real_godot_paints_with_the_tileset() {
        let exe = std::env::var_os("STUDIO_GODOT").expect("STUDIO_GODOT가 필요합니다");
        let out = exported(ExportEngine::Godot, MapEditor::Engine);
        fs::write(out.dir.join("project.godot"), "config_version=5\n").unwrap();
        fs::copy(fixture("godot/tiles.gd"), out.dir.join("tiles.gd")).unwrap();
        for args in [
            &["--headless", "--import"][..],
            &[
                "--rendering-method",
                "gl_compatibility",
                "--script",
                "res://tiles.gd",
            ],
        ] {
            let mut godot = Command::new(&exe);
            let made = godot
                .arg("--path")
                .arg(&out.dir)
                .args(args)
                .output()
                .unwrap();
            let said = [made.stdout, made.stderr].concat();
            let said = String::from_utf8_lossy(&said);
            let quiet = !said.contains("ERROR") && !said.contains("WARNING");
            assert!(quiet, "{said}");
        }
        assert_eq!(
            fs::read_to_string(out.dir.join("read.txt")).unwrap(),
            "TileMapLayer 마을 11 (16, 16) 1"
        );
        out.same_as_drawn(&out.dir.join("drawn.png"));
    }

    /// 실제 Unity로 타일을 칠해 본다. 실행: `STUDIO_UNITY`에 Unity.exe의 경로를 넣고 `--ignored`.
    #[test]
    #[ignore = "Unity가 깔린 PC에서만 실행한다"]
    fn tc_m23_05_real_unity_paints_with_the_tiles() {
        let exe = std::env::var_os("STUDIO_UNITY").expect("STUDIO_UNITY가 필요합니다");
        let out = exported(ExportEngine::Unity, MapEditor::Engine);
        let game = out.env.dir.path().join("game");
        fs::create_dir_all(game.join("Assets/Editor")).unwrap();
        fs::rename(out.dir.join("tile"), game.join("Assets/tile")).unwrap();
        fs::copy(
            fixture("unity/Tiles.cs"),
            game.join("Assets/Editor/Tiles.cs"),
        )
        .unwrap();
        let ran = Command::new(exe)
            .args(["-batchmode", "-quit", "-executeMethod", "Tiles.Run"])
            .args(["-logFile", "-", "-projectPath"])
            .arg(&game)
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stdout)
        );
        assert_eq!(
            fs::read_to_string(game.join("read.txt")).unwrap(),
            "11 Point (1.00, 1.00, 0.20)"
        );
        out.same_as_drawn(&game.join("drawn.png"));
    }

    /// 실제 Tiled로 맵을 그려 본다. 실행: `STUDIO_TILED`에 Tiled가 깔린 폴더를 넣고 `--ignored`.
    #[test]
    #[ignore = "Tiled가 깔린 PC에서만 실행한다"]
    fn tc_m13_03_real_tiled_draws_with_the_tileset() {
        let tiled =
            PathBuf::from(std::env::var_os("STUDIO_TILED").expect("STUDIO_TILED가 필요합니다"));
        let out = exported(ExportEngine::Generic, MapEditor::Tiled);
        let map = out.dir.join("tile/맵.tmx");
        let tmx = "<map version=\"1.10\" orientation=\"orthogonal\" width=\"4\" height=\"3\" tilewidth=\"16\" tileheight=\"16\">
<tileset firstgid=\"1\" source=\"마을.tsx\"/>
<layer id=\"1\" name=\"바닥\" width=\"4\" height=\"3\"><data encoding=\"csv\">1,2,3,4,5,6,7,8,9,10,11,12</data></layer></map>";
        fs::write(&map, tmx).unwrap();
        let drawn = out.dir.join("drawn.png");
        let mut draw = Command::new(tiled.join("tmxrasterizer.exe"));
        let ran = draw
            .arg("--no-smoothing")
            .arg(&map)
            .arg(&drawn)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        assert!(ran.status.success() && said.trim().is_empty(), "{said}");
        out.same_as_drawn(&drawn);
        // 우리가 읽은 것이 Tiled가 다시 저장한 것과 같다.
        let again = out.dir.join("again.tsx");
        let mut save = Command::new(tiled.join("tiled.exe"));
        let ran = save
            .args(["--export-tileset", "tsx"])
            .arg(out.dir.join("tile/마을.tsx"))
            .arg(&again)
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let info = tilemap::read("tsx", &fs::read(&again).unwrap()).unwrap();
        let set = &info.tilesets[0];
        assert_eq!((set.tile, set.count), (Some((16, 16)), Some(12)));
        assert_eq!(info.unknown, Vec::<String>::new());
    }
}
