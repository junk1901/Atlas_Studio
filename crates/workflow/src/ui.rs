//! 게임 화면에 쓰는 버튼, 창, 아이콘. 늘려 쓸 때 지킬 테두리를 정하고 여러 크기로 만든다.

use studio_core::{AppError, Category, ErrorCode, NineSlice, Result, Revision, recipe::Op};
use studio_processing::{Limits, RgbaImage, engine::PIXEL_ART, nine, pixel, svg};
use studio_storage::{Library, asset, revision, rusqlite::Connection};

use crate::{
    Item,
    pipeline::load_image,
    sheet::{self, attach},
};

/// 한 번에 내보내는 가장 큰 배율.
pub const MAX_SCALE: u32 = 4;
/// 키운 그림의 긴 변은 이보다 길지 않다.
const MAX_SIDE: u32 = 4096;

/// 정해 둔 테두리. 정하지 않은 그림이면 없다.
pub fn borders(r: &Revision) -> Option<NineSlice> {
    match &r.recipe.as_ref()?.nodes.first()?.op {
        Op::NineSlice(s) => Some(s.clone()),
        _ => None,
    }
}

/// 처음에 보여 줄 테두리. 정해 둔 것이 있으면 그것이고, 없으면 그림을 보고 짐작한다.
pub fn suggest(lib: &Library, revision_id: &str) -> Result<NineSlice> {
    match borders(&lib.read(|c| revision::get(c, revision_id))?) {
        Some(set) => Ok(set),
        None => Ok(nine::guess(&load_image(lib, revision_id)?)),
    }
}

/// 테두리를 붙인 새 리비전을 만든다. 그림은 바뀌지 않는다.
pub fn set(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    slice: &NineSlice,
    item: &Item,
) -> Result<String> {
    let r = lib.read(|c| revision::get(c, revision_id))?;
    if sheet::meta(lib, revision_id)?.is_some() {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("움직이는 그림에는 테두리를 정할 수 없습니다"));
    }
    // 다시 정할 때는 앞에서 정한 것이 아니라 그 바탕에 잇는다.
    let from = match (borders(&r), &r.parent_id) {
        (Some(_), Some(parent)) => parent,
        _ => revision_id,
    };
    let image = load_image(lib, from)?;
    nine::check(image.dimensions(), slice)?;
    let made = (&image, None, &[&image][..]);
    attach(
        lib,
        project_id,
        from,
        Op::NineSlice(slice.clone()),
        made,
        item,
    )
}

/// 여러 크기로 내보낼 수 있는 화면용 그림 한 장.
pub struct Scaler {
    size: (u32, u32),
    /// 선으로 그린 그림이면 원본의 해시. 크기마다 새로 그려 흐려지지 않는다.
    pub svg: Option<String>,
}

impl Scaler {
    /// 화면용 그림이 아니면 없다.
    pub fn of(lib: &Library, r: &Revision) -> Result<Option<Self>> {
        let ui = lib.read(|c| asset::label(c, &r.asset_id))?.1 == Category::Ui;
        let size = r.width.zip(r.height);
        let Some(size) = size.filter(|_| ui) else {
            return Ok(None);
        };
        if sheet::meta(lib, &r.id)?.is_some() {
            return Ok(None);
        }
        let svg = lib.read(|c| drawn_from(c, &r.id))?;
        Ok(Some(Self { size, svg }))
    }

    /// `asked` 안에서 깨끗하게 키울 수 있는 가장 큰 배율. 크고 부드러운 그림은 키우면 흐려지므로 1이다.
    pub fn up_to(&self, asked: u32) -> u32 {
        let side = self.size.0.max(self.size.1);
        let clean = self.svg.is_some() || side <= PIXEL_ART;
        let fits = |n: &u32| clean && side * n <= MAX_SIDE;
        (2..=asked.min(MAX_SCALE)).rev().find(fits).unwrap_or(1)
    }

    /// `n`배로 키운 그림. `image`는 원래 크기의 그림이다.
    pub fn draw(&self, lib: &Library, image: &RgbaImage, n: u32) -> Result<RgbaImage> {
        let (w, h) = (self.size.0 * n, self.size.1 * n);
        let Some(hash) = &self.svg else {
            return pixel::resize_nearest(image, w, h);
        };
        let made = svg::rasterize(&lib.read_blob(hash)?, w.max(h), &Limits::default())?;
        // 짧은 변은 반올림 때문에 한두 줄 다를 수 있다. 테두리가 꼭 맞도록 정확한 배수로 맞춘다.
        Ok(RgbaImage::from_fn(w, h, |x, y| {
            let (x, y) = (x.min(made.width() - 1), y.min(made.height() - 1));
            *made.get_pixel(x, y)
        }))
    }
}

/// SVG를 그리기만 한 그림이면 그 SVG의 해시. 색이나 크기를 바꾼 그림은 다시 그리면 달라진다.
fn drawn_from(db: &Connection, id: &str) -> Result<Option<String>> {
    let r = revision::get(db, id)?;
    if r.format == "svg" {
        return Ok(Some(r.hash));
    }
    let nodes = r.recipe.as_ref().map(|r| &r.nodes[..]);
    let from = match nodes {
        Some([n]) if matches!(n.op, Op::SvgRaster(_) | Op::NineSlice(_)) => r.parent_id,
        Some(_) => None,
        None => revision::shared(db, id)?,
    };
    from.map_or(Ok(None), |from| drawn_from(db, &from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export, license, review, testing::Env};
    use std::{fs, path::Path, path::PathBuf, process::Command};
    use studio_core::{
        Decision, DecisionRequest, ExportEngine, ExportPlan, ExportRequest, ExportUsage,
        LicenseTerms, Permission, SourceInfo, SourceOrigin,
    };
    use studio_processing::{Rgba, decode, encode_png};

    const EDGE: NineSlice = NineSlice {
        left: 3,
        top: 2,
        right: 5,
        bottom: 4,
    };

    /// 테두리가 왼쪽 3, 위 2, 오른쪽 5, 아래 4인 24×16 단추. 테두리는 칸마다 색이 다르고 가운데는 한 색이다.
    fn button() -> RgbaImage {
        let edge = |v: u32, size: u32, a: u32, b: u32| match v {
            v if v < a => 40 + v * 30,
            v if v >= size - b => 250 - (size - v) * 15,
            _ => 150,
        };
        RgbaImage::from_fn(24, 16, |x, y| {
            let (r, g) = (edge(x, 24, 3, 5) as u8, edge(y, 16, 2, 4) as u8);
            Rgba([r, g, 60, 255])
        })
    }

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

    fn ui(env: &Env, name: &str, bytes: &[u8]) -> String {
        let (asset, id) = env.import(name, bytes, mine());
        let to_ui = |tx: &_| asset::set_category(tx, &asset, Category::Ui);
        env.lib.write(|tx| to_ui(tx)).unwrap();
        id
    }

    fn request(env: &Env, engine: ExportEngine, ui_scale: u32) -> (ExportRequest, PathBuf) {
        let dir = env.dir.path().join("게임");
        fs::create_dir_all(&dir).unwrap();
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: dir.to_string_lossy().into_owned(),
            engine,
            maps: Default::default(),
            ui_scale,
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        (request, dir)
    }

    fn send(env: &Env, r: &ExportRequest) -> (ExportPlan, serde_json::Value) {
        let plan = export::plan(&env.lib, r).unwrap();
        export::run(&env.lib, r, &plan.plan_hash, false, &env.item()).unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/verify_export.py"
        );
        let mut python = Command::new("python");
        let said = python.args(["-I", script]).arg(&r.target_dir).output();
        let said = said.unwrap();
        let text = String::from_utf8_lossy(&said.stdout).into_owned();
        assert!(said.status.success(), "{text}");
        let manifest = fs::read(Path::new(&r.target_dir).join(export::MANIFEST)).unwrap();
        (plan, serde_json::from_slice(&manifest).unwrap())
    }

    /// 테두리를 정한 단추 하나를 내보낸다.
    fn sliced(engine: ExportEngine) -> (Env, PathBuf) {
        let env = Env::new();
        let id = ui(&env, "단추.png", &encode_png(&button()).unwrap());
        let id = set(&env.lib, &env.project, &id, &EDGE, &env.item()).unwrap();
        approve(&env, &id);
        let (r, dir) = request(&env, engine, 3);
        let (plan, manifest) = send(&env, &r);
        assert_eq!(plan.items[0].ui_scale, Some(3));
        let one = &manifest["items"][0];
        assert_eq!(
            one["nine_slice"],
            serde_json::json!({ "left": 3, "top": 2, "right": 5, "bottom": 4 })
        );
        let sizes: Vec<_> = one["scales"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["path"].as_str().unwrap(), &s["width"], &s["height"]))
            .map(|(p, w, h)| (p, w.as_u64().unwrap(), h.as_u64().unwrap()))
            .collect();
        assert_eq!(
            sizes,
            [("ui/단추@2x.png", 48, 32), ("ui/단추@3x.png", 72, 48)]
        );
        (env, dir)
    }

    fn names(dir: &Path) -> Vec<String> {
        let all = fs::read_dir(dir).unwrap();
        let mut all: Vec<_> = all
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[test]
    fn tc_m14_01_borders_are_kept_as_a_result_of_their_own() {
        let env = Env::new();
        env.use_preset();
        let id = ui(&env, "단추.png", &encode_png(&button()).unwrap());
        assert_eq!(suggest(&env.lib, &id).unwrap(), EDGE);
        let wider = NineSlice { left: 6, ..EDGE };
        let first = set(&env.lib, &env.project, &id, &wider, &env.item()).unwrap();
        assert_eq!(suggest(&env.lib, &first).unwrap(), wider);
        // 다시 정하면 원본에 잇는다. 그림은 한 점도 바뀌지 않는다.
        let again = set(&env.lib, &env.project, &first, &EDGE, &env.item()).unwrap();
        let r = env.lib.read(|c| revision::get(c, &again)).unwrap();
        assert_eq!(r.parent_id.as_deref(), Some(&*id));
        assert_eq!(borders(&r), Some(EDGE));
        assert_eq!(load_image(&env.lib, &again).unwrap(), button());
        // 단추는 캐릭터의 칸과 크기가 다른 것이 보통이다.
        for id in [&again, &id] {
            let found = env.lib.read(|c| revision::findings(c, id)).unwrap();
            assert!(
                found.iter().all(|f| f.rule_id != "size.canvas"),
                "{found:?}"
            );
        }
        let none = NineSlice { left: 24, ..EDGE };
        let e = set(&env.lib, &env.project, &id, &none, &env.item()).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    #[test]
    fn tc_m14_01_each_engine_gets_the_borders_at_every_size() {
        let (_env, dir) = sliced(ExportEngine::Godot);
        assert_eq!(
            names(&dir.join("ui")),
            [
                "단추.png",
                "단추.tres",
                "단추.tscn",
                "단추@2x.png",
                "단추@2x.tres",
                "단추@2x.tscn",
                "단추@3x.png",
                "단추@3x.tres",
                "단추@3x.tscn"
            ]
        );
        let text = fs::read_to_string(dir.join("ui/단추@2x.tres")).unwrap();
        assert!(text.contains("path=\"단추@2x.png\""), "{text}");
        assert!(text.contains("texture_margin_right = 10.0"), "{text}");

        let (_env, dir) = sliced(ExportEngine::Unity);
        assert_eq!(names(&dir.join("ui")).len(), 6);
        let text = fs::read_to_string(dir.join("ui/단추@3x.png.meta")).unwrap();
        assert!(
            text.contains("spriteBorder: {x: 9, y: 12, z: 15, w: 6}"),
            "{text}"
        );
        // 세 배로 키운 그림도 게임에서는 같은 크기다.
        assert!(text.contains("spritePixelsToUnits: 300"), "{text}");
    }

    #[test]
    fn tc_m14_01_icons_grow_only_as_far_as_they_stay_clean() {
        let env = Env::new();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><circle cx="15" cy="10" r="9" fill="#08f"/></svg>"##;
        let icon = ui(&env, "아이콘.svg", svg);
        let drawn = sheet::rasterize(&env.lib, &env.project, &icon, 300, &env.item()).unwrap();
        let photo = RgbaImage::from_fn(300, 200, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let photo = ui(&env, "큰 창.png", &encode_png(&photo).unwrap());
        for id in [&drawn, &photo] {
            approve(&env, id);
        }
        let (r, dir) = request(&env, ExportEngine::Godot, 4);
        let (plan, _) = send(&env, &r);
        let most: Vec<_> = plan.items.iter().map(|i| i.ui_scale).collect();
        assert_eq!(most, [Some(4), Some(1)], "크고 부드러운 그림은 그대로 둔다");
        // 테두리가 없는 화면용 그림은 그림만 있으면 된다.
        assert!(names(&dir.join("ui")).iter().all(|n| n.ends_with(".png")));
        let big = fs::read(dir.join("ui/아이콘@4x.png")).unwrap();
        let big = decode::decode(&big, &Limits::default()).unwrap().image;
        assert_eq!(big.dimensions(), (1200, 800));
        // 점을 늘린 것이 아니라 새로 그린 것이다.
        let one = load_image(&env.lib, &drawn).unwrap();
        assert_ne!(big, pixel::resize_nearest(&one, 1200, 800).unwrap());
        // 바뀐 배율은 다시 확인받는다.
        let less = ExportRequest {
            ui_scale: 1,
            ..r.clone()
        };
        let less = export::plan(&env.lib, &less).unwrap();
        assert_ne!(less.plan_hash, plan.plan_hash);
        assert!(less.items.iter().all(|i| i.scale_paths.is_empty()));
    }

    #[test]
    fn tc_m14_02_fonts_go_out_untouched_and_only_when_their_rights_are_known() {
        let env = Env::new();
        let bytes = fs::read("../../tests/fixtures/font/tiny.ttf").unwrap();
        let (asset, id) = env.import("글꼴.ttf", &bytes, Env::source(SourceOrigin::Unknown));
        assert_eq!(
            env.lib.read(|c| asset::label(c, &asset)).unwrap().1,
            Category::Font
        );
        let font = env.lib.read(|c| revision::get(c, &id)).unwrap().font;
        assert_eq!(font.unwrap().hangul, 3);
        approve(&env, &id);
        let (r, dir) = request(&env, ExportEngine::Generic, 1);
        // 폰트는 취미로 만드는 게임에도 허락을 확인해야 넣을 수 있다.
        for usage in [ExportUsage::Commercial, ExportUsage::NonCommercial] {
            let r = ExportRequest { usage, ..r.clone() };
            let plan = export::plan(&env.lib, &r).unwrap();
            assert!(plan.blocked);
            let e = export::run(&env.lib, &r, &plan.plan_hash, false, &env.item());
            assert_eq!(e.unwrap_err().code, ErrorCode::RightsBlocked);
        }
        // 고치지 못하게 하는 폰트도 그대로 넣는 것은 괜찮다.
        let terms = LicenseTerms {
            name: "무료 글꼴".into(),
            spdx: None,
            source_url: Some("https://example.com".into()),
            creator: Some("글꼴 회사".into()),
            commercial_use: Permission::Yes,
            modification: Permission::No,
            attribution_text: None,
            share_alike: false,
            terms_captured_at: None,
        };
        license::add(&env.lib, &terms, None, &[asset]).unwrap();
        let (plan, manifest) = send(&env, &r);
        assert!(!plan.blocked);
        assert_eq!(plan.items[0].path, "font/글꼴.ttf");
        assert_eq!(fs::read(dir.join("font/글꼴.ttf")).unwrap(), bytes);
        let one = &manifest["items"][0];
        assert_eq!(one["font"]["fs_type"], 0);
        assert_eq!(one["font"]["family"], "Tiny Test");
        // 화면은 파일을 받아 글자를 직접 그린다.
        let served = crate::serve::model(&env.lib, &format!("/{id}/")).unwrap();
        assert_eq!(served.bytes, bytes);
    }

    /// 단추와 폰트를 함께 내보낸다.
    fn screen(engine: ExportEngine) -> (Env, PathBuf) {
        let (env, dir) = sliced(engine);
        let bytes = fs::read("../../tests/fixtures/font/tiny.ttf").unwrap();
        let (_, id) = env.import("글꼴.ttf", &bytes, mine());
        approve(&env, &id);
        fs::remove_dir_all(&dir).unwrap();
        send(&env, &request(&env, engine, 3).0);
        (env, dir)
    }

    /// 60×40으로 늘린 단추가 테두리는 그대로이고 가운데만 늘어났는지 점마다 본다. `n`은 그림의 배율이다.
    fn stretched(file: &Path, n: u32) {
        let drawn = decode::decode(&fs::read(file).unwrap(), &Limits::default()).unwrap();
        let own = button();
        let from = |v: u32, size: u32, big: u32, a: u32, b: u32| match v {
            v if v < a => v,
            v if v >= big - b => size - (big - v),
            _ => a,
        };
        let want = RgbaImage::from_fn(60 * n, 40 * n, |x, y| {
            let x = from(x / n, 24, 60, EDGE.left, EDGE.right);
            *own.get_pixel(x, from(y / n, 16, 40, EDGE.top, EDGE.bottom))
        });
        assert!(drawn.image == want, "{}", file.display());
    }

    /// 실제 Godot로 단추를 늘려 본다. 실행: `STUDIO_GODOT`에 godot 콘솔 실행 파일의 경로를 넣고 `--ignored`.
    #[test]
    #[ignore = "Godot가 깔린 PC에서만 실행한다"]
    fn tc_m14_01_real_godot_stretches_only_the_middle() {
        let exe = std::env::var_os("STUDIO_GODOT").expect("STUDIO_GODOT가 필요합니다");
        let (_env, dir) = screen(ExportEngine::Godot);
        fs::write(dir.join("project.godot"), "config_version=5\n").unwrap();
        fs::copy("../../tests/fixtures/godot/ui.gd", dir.join("ui.gd")).unwrap();
        for args in [
            &["--headless", "--import"][..],
            &[
                "--rendering-method",
                "gl_compatibility",
                "--script",
                "res://ui.gd",
            ],
        ] {
            let mut godot = Command::new(&exe);
            let ran = godot.arg("--path").arg(&dir).args(args).output().unwrap();
            let said = [ran.stdout, ran.stderr].concat();
            let said = String::from_utf8_lossy(&said);
            let quiet = !said.contains("ERROR") && !said.contains("WARNING");
            assert!(quiet, "{said}");
        }
        let said = fs::read_to_string(dir.join("read.txt")).unwrap();
        assert_eq!(said, "Tiny Test true false");
        for (what, n) in [("scene", 1), ("style", 1), ("scene", 2), ("style", 2)] {
            stretched(&dir.join(format!("{what}-{n}.png")), n);
        }
    }

    /// 실제 Unity로 단추를 늘려 본다. 실행: `STUDIO_UNITY`에 Unity.exe의 경로를 넣고 `--ignored`.
    #[test]
    #[ignore = "Unity가 깔린 PC에서만 실행한다"]
    fn tc_m14_01_real_unity_stretches_only_the_middle() {
        let exe = std::env::var_os("STUDIO_UNITY").expect("STUDIO_UNITY가 필요합니다");
        let (env, dir) = screen(ExportEngine::Unity);
        let game = env.dir.path().join("game");
        fs::create_dir_all(game.join("Assets/Editor")).unwrap();
        for part in ["ui", "font"] {
            fs::rename(dir.join(part), game.join("Assets").join(part)).unwrap();
        }
        fs::copy(
            "../../tests/fixtures/unity/Ui.cs",
            game.join("Assets/Editor/Ui.cs"),
        )
        .unwrap();
        let ran = Command::new(exe)
            .args(["-batchmode", "-quit", "-executeMethod", "Ui.Run"])
            .args(["-logFile", "-", "-projectPath"])
            .arg(&game)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "{said}");
        assert_eq!(
            fs::read_to_string(game.join("read.txt")).unwrap(),
            "(3.00, 4.00, 5.00, 2.00) (9.00, 12.00, 15.00, 6.00) True Tiny Test True"
        );
        stretched(&game.join("drawn-1.png"), 1);
        stretched(&game.join("drawn-3.png"), 3);
    }
}
