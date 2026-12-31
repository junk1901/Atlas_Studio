//! 레시피를 실행해 새 리비전을 만든다.

use std::collections::HashMap;

use serde_json::json;
use studio_core::{
    AppError, Cancel, DiffStats, ErrorCode, Finding, JobOutput, Recipe, Result, ScaleMethod,
    Severity, SheetMeta, StylePreset,
    palette::{self, Color},
    recipe::Op,
};
use studio_processing::{
    Limits, RgbaImage, atlas, check_image, contrast_memory, decode, dimensions, guard,
    image_memory, pixel, pixel::shrink_to_fit, reference::cut_background, run_frames, run_steps,
    superpixel_memory,
};
use studio_storage::{Library, preset, revision};

use crate::{
    Item,
    matte::{self, ModelFiles},
    scheduler::Amounts,
    sheet, tiles,
};

/// 단계를 보여 주는 그림의 긴 변. 화면에서 반으로 나눈 자리에 놓는다.
const STEP_SIDE: u32 = 768;

/// 저장하지 않은 변환 결과.
#[derive(Debug)]
pub struct Preview {
    pub image: RgbaImage,
    /// 시트를 변환했으면 새로 놓은 프레임의 자리.
    pub sheet: Option<SheetMeta>,
    pub findings: Vec<Finding>,
}

/// 리비전을 작업용 이미지로 읽는다. 저장된 파일이 손상되었으면 실패한다.
pub fn load_image(lib: &Library, revision_id: &str) -> Result<RgbaImage> {
    let hash = lib.read(|c| revision::get(c, revision_id))?.hash;
    Ok(decode(&lib.read_blob(&hash)?, &Limits::default())?.image)
}

pub fn load_palette(lib: &Library, revision_id: &str) -> Result<Vec<Color>> {
    let file = lib.read(|c| revision::get(c, revision_id))?;
    let format = palette::Format::from_name(&file.format)
        .ok_or_else(|| AppError::new(ErrorCode::PaletteInvalid).with_detail(&file.format))?;
    palette::parse(&lib.read_blob(&file.hash)?, format)
}

/// 프리셋 규격으로 프레임을 모두 검사한다. 검사가 실패하면 통과로 보지 않고 오류로 남긴다. 프레임이
/// 여럿이면 같은 문제는 처음 나온 프레임의 번호와 함께 한 번만 알린다.
pub fn check_frames(
    lib: &Library,
    images: &[&RgbaImage],
    preset_revision_id: &str,
) -> Result<Vec<Finding>> {
    let spec = lib.read(|c| preset::get(c, preset_revision_id))?.spec;
    check_spec(lib, images, &spec, None)
}

/// `gaps`가 있으면 빈 프레임을 건너뛰고 모두 비었을 때만 알린다. 프레임을 부르는 이름이다.
pub(crate) fn check_spec(
    lib: &Library,
    images: &[&RgbaImage],
    spec: &StylePreset,
    gaps: Option<&str>,
) -> Result<Vec<Finding>> {
    let palette = spec
        .palette_revision_id
        .as_deref()
        .map(|id| load_palette(lib, id))
        .transpose()?;
    Ok(guard(ErrorCode::Internal, || {
        let mut found: Vec<Finding> = vec![];
        let empty = |im: &RgbaImage| im.pixels().all(|p| p.0[3] == 0);
        let skip = gaps.is_some() && !images.iter().all(|im| empty(im));
        for (frame, image) in images.iter().enumerate() {
            if skip && empty(image) {
                continue;
            }
            for mut f in check_image(image, spec, palette.as_deref()) {
                if found.iter().any(|old| old.rule_id == f.rule_id) {
                    continue;
                }
                if images.len() > 1 {
                    let what = gaps.unwrap_or("프레임");
                    f.message = format!("{}번 {what}: {}", frame + 1, f.message);
                    // 위치는 프레임 안의 자리라 시트에서 바로 찾아갈 수 없다.
                    f.evidence = json!({ "frame": frame, "in_frame": f.evidence });
                }
                found.push(f);
            }
        }
        Ok(found)
    })
    .unwrap_or_else(|e| vec![check_failed(&e)]))
}

pub(crate) fn check_failed(e: &AppError) -> Finding {
    let why = e
        .detail
        .as_deref()
        .map_or(String::new(), |d| format!(": {d}"));
    Finding {
        rule_id: "check.failed".into(),
        rule_version: 1,
        severity: Severity::Error,
        message: format!("검사를 끝내지 못했습니다{why}"),
        evidence: json!({ "error": e.to_string() }),
    }
}

/// 저장된 이미지를 `ops`로 처리하는 데 필요한 자원. 파일을 읽을 수 없으면 실행할 때 오류로 알린다.
pub fn need<'a>(lib: &Library, hash: &str, ops: impl IntoIterator<Item = &'a Op>) -> Amounts {
    let limits = Limits::default();
    let Some((path, input)) = lib
        .blob_path(hash)
        .ok()
        .and_then(|p| dimensions(&p, &limits).map(|size| (p, size)))
    else {
        return Amounts::memory(0);
    };
    // 자르기와 격자 맞추기는 크기를 줄이기만 하므로 가장 큰 결과만 찾는다.
    let mut size = input;
    let mut largest = 0;
    for op in ops {
        size = match op {
            Op::PixelResize(p) => {
                let to = (p.width, p.height);
                let more = match p.method {
                    ScaleMethod::Contrast => contrast_memory(size, to),
                    ScaleMethod::Superpixel => superpixel_memory(size),
                    ScaleMethod::Nearest | ScaleMethod::Mode => 0,
                };
                largest = largest.max(image_memory(size) + more);
                to
            }
            Op::Pad(p) => (
                size.0.saturating_add(p.left).saturating_add(p.right),
                size.1.saturating_add(p.top).saturating_add(p.bottom),
            ),
            Op::AlphaClean(_)
            | Op::PixelSnap(_)
            | Op::CropTrim(_)
            | Op::Stabilize(_)
            | Op::PaletteMap(_)
            | Op::Despeckle(_)
            | Op::Outline(_)
            | Op::SheetPack(_)
            | Op::SheetSplit(_)
            | Op::NineSlice(_)
            | Op::SheetEffect(_)
            | Op::SheetUnfold(_)
            | Op::SheetLayers(_)
            | Op::SheetAseprite(_)
            | Op::SvgRaster(_)
            | Op::BackgroundRemove(_)
            | Op::BackgroundCut(_)
            | Op::DepthEstimate(_)
            | Op::NormalFromDepth(_)
            | Op::ReferenceAlign(_)
            | Op::OggEncode(_)
            | Op::VideoFrame(_)
            | Op::ModelNormalize(_)
            | Op::ModelReduce(_)
            | Op::ModelRetopo(_)
            | Op::ModelUnwrap(_)
            | Op::ModelTexture(_)
            | Op::ModelMotion(_)
            | Op::ModelAttach(_)
            | Op::BodyMake(_)
            | Op::Review(_)
            | Op::ModelRender(_) => size,
        };
        largest = largest.max(image_memory(size));
    }
    let file = std::fs::metadata(path).map_or(0, |m| m.len());
    Amounts::memory(file + image_memory(input).max(largest))
}

/// 단계마다 거기까지 한 그림. 하다가 안 되면 그 앞까지의 그림과 까닭을 준다. 시트는 첫 프레임을 보여 준다.
pub fn steps(
    lib: &Library,
    revision_id: &str,
    recipe: &Recipe,
    cancel: &Cancel,
) -> Result<(Vec<RgbaImage>, Option<AppError>)> {
    let (frames, _) = sheet::load(lib, revision_id)?;
    let images = frames.into_iter().map(|f| f.image).collect();
    let palettes = load_palettes(lib, recipe)?;
    let mut shown = vec![];
    let made = run_steps(recipe, images, &palettes, cancel, |frames| {
        shown.push(shrink_to_fit(&frames[0], STEP_SIDE));
    });
    Ok((shown, made.err()))
}

fn load_palettes(lib: &Library, recipe: &Recipe) -> Result<HashMap<String, Vec<Color>>> {
    recipe
        .palettes()
        .map(|id| Ok((id.to_owned(), load_palette(lib, id)?)))
        .collect()
}

/// 결과를 계산만 한다. 설정을 바꾸며 미리 볼 때 쓴다.
pub fn preview(
    lib: &Library,
    revision_id: &str,
    recipe: &Recipe,
    cancel: &Cancel,
) -> Result<Preview> {
    let (mut frames, meta) = sheet::load(lib, revision_id)?;
    let palettes = load_palettes(lib, recipe)?;
    let images = frames
        .iter_mut()
        .map(|f| std::mem::take(&mut f.image))
        .collect();
    let mut made = run_frames(recipe, images, &palettes, cancel)?;
    let asset_id = lib.read(|c| revision::get(c, revision_id))?.asset_id;
    let grid = tiles::grid(lib, &asset_id, meta.as_ref())?;
    let findings = match &recipe.preset_revision_id {
        Some(id) => {
            let mut spec = lib.read(|c| preset::get(c, id))?.spec;
            // 배경처럼 원본 크기를 지키는 그림은 규격의 칸보다 클 수 있다. 색과 도트만 검사한다.
            if let Some(dot) = recipe.whole_dot() {
                (spec.canvas.width, spec.canvas.height) = made[0].dimensions();
                spec.pixel_size = dot;
            }
            check_spec(
                lib,
                &made.iter().collect::<Vec<_>>(),
                &spec,
                grid.map(|_| "타일"),
            )?
        }
        None => vec![],
    };
    let Some(meta) = meta else {
        return Ok(Preview {
            image: made.remove(0),
            sheet: None,
            findings,
        });
    };
    for (frame, image) in frames.iter_mut().zip(made) {
        frame.image = image;
    }
    let mut layout = sheet::regular(meta.frames.len() as u32, &meta.tags);
    if let Some(grid) = grid {
        // 타일의 번호는 맵이 가리키는 값이라 줄을 바꾸면 안 된다.
        layout.columns = Some(grid.columns);
    }
    let effect = meta.effect;
    let (image, mut meta) = atlas::pack(&frames, &meta.tags, &layout)?;
    meta.effect = effect;
    Ok(Preview {
        image,
        sheet: Some(meta),
        findings,
    })
}

/// 결과를 새 리비전으로 저장하고 그 ID를 돌려준다. 작업 기록 없이는 부를 수 없다.
pub fn run(lib: &Library, revision_id: &str, recipe: &Recipe, item: &Item) -> Result<String> {
    let parent = lib.read(|c| revision::get(c, revision_id))?;
    let shown = preview(lib, revision_id, recipe, &item.cancel)?;
    let stem = parent
        .file_name
        .rsplit_once('.')
        .map_or(parent.file_name.as_str(), |(stem, _)| stem);
    let made = sheet::Made {
        image: &shown.image,
        exact: None,
        sheet: shown.sheet.as_ref(),
        mask: None,
        file_name: &format!("{stem}.png"),
    };
    sheet::save(lib, &made, &shown.findings, item, |tx, saved| {
        let new = revision::NewDerived {
            asset_id: &parent.asset_id,
            parent_id: Some(&parent.id),
            inputs: &[&parent.id],
            recipe,
            node_run_id: saved.node_run_id,
            file_name: saved.file_name,
            hash: saved.hash,
            sheet: saved.sheet,
            mask: saved.mask,
        };
        revision::insert_derived(tx, &new)
    })
}

/// `run`과 같지만, 배경을 지우는 단계가 못 지우는 그림은 AI 모델로 먼저 지운다.
pub fn run_order(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    recipe: &Recipe,
    files: Option<&ModelFiles>,
    item: &Item,
) -> Result<String> {
    let from = cut_first(lib, project_id, revision_id, recipe, files, item)?;
    run(lib, &from, recipe, item)
}

/// 레시피를 시작할 그림. 배경을 지우는 단계가 못 지우는 그림이면 AI 모델로 지운 결과다.
fn cut_first(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    recipe: &Recipe,
    files: Option<&ModelFiles>,
    item: &Item,
) -> Result<String> {
    let cuts = |frames: Vec<atlas::Frame>| {
        let mut ok = frames.iter().map(|f| cut_background(&f.image).is_ok());
        ok.all(|ok| ok)
    };
    if !recipe.cuts_background() || cuts(sheet::load(lib, revision_id)?.0) {
        return Ok(revision_id.to_owned());
    }
    let files = files.ok_or_else(matte::no_model)?;
    match matte::removed(lib, revision_id, files)? {
        Some(done) => Ok(done),
        None => {
            let first = Item {
                more: true,
                ..item.clone()
            };
            matte::remove(lib, project_id, revision_id, files, &first)
        }
    }
}

/// 사람이 확인할 곳까지 해 보고 기다린다. 이어서 할 그림을 돌려준다.
pub fn until_review(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    before: &Recipe,
    files: Option<&ModelFiles>,
    item: &Item,
) -> Result<String> {
    let from = cut_first(lib, project_id, revision_id, before, files, item)?;
    paused(lib, &from, before)?;
    lib.write(|tx| {
        let output = JobOutput::Revision {
            asset_id: Some(revision::get(tx, &from)?.asset_id),
            revision_id: from.clone(),
        };
        item.wait(tx, &output)
    })?;
    Ok(from)
}

/// 확인할 곳까지 한 그림. 결정적이고 금방 되므로 저장하지 않고 볼 때마다 만든다.
pub fn paused(lib: &Library, from: &str, before: &Recipe) -> Result<RgbaImage> {
    if before.nodes.is_empty() {
        return Ok(shrink_to_fit(&load_image(lib, from)?, STEP_SIDE));
    }
    let (mut made, error) = steps(lib, from, before, &Cancel::default())?;
    match (error, made.pop()) {
        (None, Some(image)) => Ok(image),
        (error, _) => Err(error.unwrap_or(ErrorCode::Internal.into())),
    }
}

/// 두 리비전의 픽셀 차이와, 다른 픽셀만 표시한 그림.
pub fn compare(lib: &Library, a: &str, b: &str) -> Result<(DiffStats, RgbaImage)> {
    pixel::diff(&load_image(lib, a)?, &load_image(lib, b)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Env, tiny};
    use studio_core::{
        AppError, BackgroundCut, ErrorCode, RevisionOrigin, RevisionState, SourceOrigin,
        recipe::CropTrim,
    };
    use studio_processing::{Rgba, encode_png};
    use studio_storage::asset;

    #[test]
    fn tc_m19_03_memory_is_estimated_from_input_and_result_size() {
        let env = Env::new();
        let png = Env::picture(1); // 100×160
        let (_, id) = env.import("a.png", &png, Env::source(SourceOrigin::SelfMade));
        let hash = env.lib.read(|c| revision::get(c, &id)).unwrap().hash;
        let need = |side| {
            let mut preset = StylePreset::default();
            (preset.canvas.width, preset.canvas.height) = (side, side);
            let recipe = Recipe::from_preset("", &preset);
            super::need(&env.lib, &hash, recipe.nodes.iter().map(|n| &n.op)).memory
        };
        let file = png.len() as u64;
        assert_eq!(need(64), file + 100 * 160 * 16, "원본이 더 크다");
        assert!(need(1024) >= file + 1024 * 1024 * 16, "결과가 더 크다");
        // 이미지로 읽을 수 없으면 실행할 때 오류로 알린다.
        assert_eq!(super::need(&env.lib, "없음", []).memory, 0);
        let with = |method| {
            let mut preset = StylePreset::default();
            preset.scale.method = method;
            let recipe = Recipe::from_preset("", &preset);
            super::need(&env.lib, &hash, recipe.nodes.iter().map(|n| &n.op)).memory
        };
        assert!(
            with(ScaleMethod::Contrast) > 2 * need(128),
            "중간 그림이 크다"
        );
        assert_eq!(
            with(ScaleMethod::Superpixel),
            file + 100 * 160 * 32,
            "픽셀마다 색과 칸을 적어 둔다"
        );

        let path = env.file("b.png", &png);
        assert_eq!(
            crate::import::need(&path.clone().into()).memory,
            file + 100 * 160 * 16
        );
        let path = env.file("영상.mp4", &[0; 5000]);
        assert_eq!(
            crate::import::need(&path.clone().into()).memory,
            0,
            "복사만 한다"
        );
    }

    /// 한 가지 색 위의 밝은 사각형. `busy`면 배경이 얼룩덜룩하다.
    fn square(busy: bool) -> Vec<u8> {
        encode_png(&RgbaImage::from_fn(60, 40, |x, y| {
            let inside = (20..40).contains(&x) && (10..30).contains(&y);
            let dark = if busy {
                ((x * 37 + y * 91) % 120) as u8
            } else {
                5
            };
            Rgba(match inside {
                true => [250, 240, 230, 255],
                false => [dark, dark / 2, 120 - dark, 255],
            })
        }))
        .unwrap()
    }

    fn cut_and_trim() -> Recipe {
        let mut recipe = Recipe::single("cut", Op::BackgroundCut(BackgroundCut {}), None);
        let mut trim = recipe.nodes[0].clone();
        trim.key = "trim".into();
        trim.op = Op::CropTrim(CropTrim {});
        trim.inputs = [("image".into(), "cut.image".into())].into();
        recipe.nodes.push(trim);
        recipe
    }

    #[test]
    fn tc_m17_06_every_step_shows_what_it_did() {
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let look = |id: &str| steps(&env.lib, id, &cut_and_trim(), &Cancel::default()).unwrap();
        let (_, plain) = env.import("단색.png", &square(false), mine());
        let (made, error) = look(&plain);
        assert!(error.is_none(), "{error:?}");
        let sizes: Vec<_> = made.iter().map(RgbaImage::dimensions).collect();
        assert_eq!(sizes, [(60, 40), (20, 20)]);
        assert_eq!(made[0].get_pixel(0, 0).0[3], 0);
        assert_eq!(made[0].get_pixel(30, 20).0, [250, 240, 230, 255]);

        let (_, busy) = env.import("얼룩.png", &square(true), mine());
        let (made, error) = look(&busy);
        assert!(made.is_empty());
        assert!(error.unwrap().detail.unwrap().contains("한 가지 색이"));
    }

    #[test]
    fn a_background_that_is_not_plain_is_removed_by_the_model_first() {
        let Some(files) = tiny() else {
            eprintln!("onnxruntime.dll이 없어 건너뜁니다");
            return;
        };
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let recipe = cut_and_trim();
        let go = |id: &str, files: Option<&ModelFiles>| {
            run_order(&env.lib, &env.project, id, &recipe, files, &env.item())
        };
        let revisions = |asset: &str| {
            let list = env.lib.read(|c| revision::list(c, asset)).unwrap();
            list.len()
        };
        let (asset, plain) = env.import("단색.png", &square(false), mine());
        go(&plain, Some(&files)).unwrap();
        assert_eq!(revisions(&asset), 2, "단색은 모델 없이 지운다");

        let (asset, busy) = env.import("얼룩.png", &square(true), mine());
        let e = go(&busy, None).unwrap_err();
        assert!(e.detail.unwrap().contains("AI 모델을 받은 뒤"));
        let made = go(&busy, Some(&files)).unwrap();
        assert_eq!(revisions(&asset), 3, "지운 그림도 남는다");
        let made = env.lib.read(|c| revision::get(c, &made)).unwrap();
        assert_ne!(made.parent_id.as_deref(), Some(&*busy));
        assert_eq!(made.recipe.as_ref(), Some(&recipe));
        // 같은 그림을 또 하면 지워 둔 것을 쓴다.
        go(&busy, Some(&files)).unwrap();
        assert_eq!(revisions(&asset), 4);
    }

    /// 배경이 복잡한 그림은 AI 모델로 지운 것을 보고 정한다. 이어서 할 때 또 지우지 않는다.
    #[test]
    fn a_pause_shows_what_the_model_cut() {
        let Some(files) = tiny() else {
            eprintln!("onnxruntime.dll이 없어 건너뜁니다");
            return;
        };
        let env = Env::new();
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, busy) = env.import("얼룩.png", &square(true), mine);
        let first = Recipe::single("cut", Op::BackgroundCut(BackgroundCut {}), None);
        let files = Some(&files);
        let from = until_review(&env.lib, &env.project, &busy, &first, files, &env.item()).unwrap();
        assert_ne!(from, busy);
        let shown = paused(&env.lib, &from, &first).unwrap();
        assert_eq!(shown.dimensions(), (60, 40));
        let recipe = cut_and_trim();
        run_order(&env.lib, &env.project, &busy, &recipe, files, &env.item()).unwrap();
        let all = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        assert_eq!(all.len(), 3, "원본, 지운 그림, 결과");
    }

    #[test]
    fn a_whole_picture_is_not_checked_against_the_character_size() {
        use studio_core::{
            VerticalAlign,
            recipe::{Fit, PixelResize},
        };
        let env = Env::new();
        let preset = env.use_preset().id;
        let (_, original) = env.import(
            "마을.png",
            &Env::picture(1), // 100×160
            Env::source(SourceOrigin::SelfMade),
        );
        let resize = |width, height| {
            Op::PixelResize(PixelResize {
                method: ScaleMethod::Nearest,
                width,
                height,
                fit: Fit::Stretch,
                align: VerticalAlign::Center,
            })
        };
        let mut recipe = Recipe::single("scale", resize(50, 80), Some(preset));
        let mut dots = recipe.nodes[0].clone();
        dots.key = "dots".into();
        dots.op = resize(100, 160);
        dots.inputs = [("image".into(), "scale.image".into())].into();
        recipe.nodes.push(dots);
        let made = preview(&env.lib, &original, &recipe, &Cancel::default()).unwrap();
        assert_eq!(made.image.dimensions(), (100, 160));
        let rules = |p: &Preview| {
            p.findings
                .iter()
                .map(|f| f.rule_id.clone())
                .collect::<Vec<_>>()
        };
        assert!(
            !rules(&made).contains(&"size.canvas".to_owned()),
            "{:?}",
            rules(&made)
        );
        assert!(
            !rules(&made).contains(&"grid.pixel_size".to_owned()),
            "{:?}",
            rules(&made)
        );
    }

    #[test]
    fn tc_m21_01_results_never_replace_older_revisions() {
        let env = Env::new();
        let recipe = Recipe::from_preset("", &StylePreset::default());
        let recipe = Recipe {
            preset_revision_id: Some(env.use_preset().id),
            ..recipe
        };
        let (asset, original) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let before = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        let ids: Vec<_> = (0..3).map(|_| env.convert(&original, &recipe)).collect();

        let after = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        assert_eq!(after.len(), 4);
        assert_eq!(after.last(), before.first(), "원본 행이 그대로여야 한다");
        assert_eq!(
            after.iter().map(|r| r.seq).collect::<Vec<_>>(),
            [4, 3, 2, 1]
        );
        for r in &after[..3] {
            assert!(ids.contains(&r.id));
            assert_eq!(
                (r.origin, r.state),
                (RevisionOrigin::Derived, RevisionState::InReview)
            );
            assert_eq!(
                (r.width, r.height, r.parent_id.as_ref()),
                (Some(128), Some(128), Some(&original))
            );
            // REQ-M06-02: 같은 입력과 설정이면 파일까지 같다.
            assert_eq!(r.hash, after[0].hash);
        }
        env.lib.read_blob(&before[0].hash).unwrap();
        for sql in [
            "UPDATE revision SET seq = 9",
            "DELETE FROM revision",
            "DELETE FROM revision_file",
        ] {
            assert!(
                env.lib.write(|tx| Ok(tx.execute(sql, [])?)).is_err(),
                "{sql}"
            );
        }
    }

    #[test]
    fn tc_m21_06_a_deleted_result_disappears_and_can_be_brought_back() {
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (id, original) = env.import("원화.png", &Env::picture(1), mine);
        let first = env.convert(&original, &recipe);
        let second = env.convert(&first, &recipe);
        let delete = |id: &str, deleted| {
            let done = env.lib.write(|tx| revision::set_deleted(tx, id, deleted));
            done.map_err(|e| e.code)
        };
        let left = || {
            let detail = env.lib.read(|c| asset::detail(c, &id)).unwrap();
            assert_eq!(detail.row.revision_id, detail.revisions[0].id);
            detail.revisions.iter().map(|r| r.seq).collect::<Vec<_>>()
        };
        for kept in [&original, &first] {
            assert_eq!(
                delete(kept, true),
                Err(ErrorCode::InvalidInput),
                "원본과, 다른 결과를 만드는 데 쓴 결과"
            );
        }
        env.lib
            .write(|tx| {
                Ok(tx.execute(
                    "UPDATE revision SET state = 'approved' WHERE id = ?1",
                    [&second],
                )?)
            })
            .unwrap();
        let exported = || {
            env.lib
                .read(|c| revision::approved(c, &env.project))
                .unwrap()
        };
        assert_eq!(exported(), [&*second]);
        delete(&second, true).unwrap();
        assert_eq!((left(), exported()), (vec![2, 1], vec![]));
        delete(&first, true).unwrap();
        assert_eq!(left(), [1]);
        assert_eq!(delete("없음", true), Err(ErrorCode::NotFound));

        let third = env.convert(&original, &recipe);
        assert_eq!(left(), [4, 1], "지운 번호를 다시 쓰지 않는다");
        delete(&first, false).unwrap();
        assert_eq!(left(), [4, 2, 1]);
        delete(&third, true).unwrap();
        assert_eq!(left(), [2, 1]);
    }

    #[test]
    fn tc_m21_02_lineage_reaches_original_and_palette() {
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let (_, original) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let first = env.convert(&original, &recipe);
        let second = env.convert(&first, &recipe);
        let line = env.lib.read(|c| revision::lineage(c, &second)).unwrap();
        for id in [
            &second,
            &first,
            &original,
            preset.spec.palette_revision_id.as_ref().unwrap(),
        ] {
            assert!(line.contains(id));
        }
        assert_eq!(line.len(), 4);
    }

    #[test]
    fn tc_m21_04_a_reference_keeps_its_original_and_older_versions() {
        use studio_core::ReferencePlace;
        use studio_storage::reference;
        let env = Env::new();
        let recipe = Recipe {
            preset_revision_id: Some(env.use_preset().id),
            ..Recipe::from_preset("", &StylePreset::default())
        };
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, original) = env.import("앞.png", &Env::picture(1), mine);
        let front = |id: Option<&str>, revision: &str| {
            let place = ReferencePlace {
                azimuth_deg: 0.0,
                revision_id: revision.into(),
            };
            env.lib
                .write(|tx| reference::save(tx, id, &env.project, "소녀", &[place]))
                .unwrap()
        };
        let set = front(None, &original);
        let made: Vec<_> = (0..2).map(|_| env.convert(&original, &recipe)).collect();
        for id in &made {
            let now = front(Some(&set.id), id);
            assert_eq!(
                (&now.views[0].revision_id, &now.views[0].asset_id),
                (id, &asset)
            );
            let line = env.lib.read(|c| revision::lineage(c, id)).unwrap();
            assert!(line.contains(&original), "원본까지 이어진다");
        }
        let kept = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        assert_eq!(kept.len(), 3, "다시 만들어도 앞의 것이 남는다");
    }

    #[test]
    fn tc_m04_02_result_remembers_its_preset_revision() {
        let env = Env::new();
        let v1 = env.use_preset();
        let (_, original) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let id = env.convert(&original, &Recipe::from_preset(&v1.id, &v1.spec));
        let old = env.lib.read(|c| revision::get(c, &id)).unwrap();
        let mut spec = v1.spec.clone();
        spec.alpha.threshold = 200;
        env.lib
            .write(|tx| studio_storage::preset::save(tx, &v1.name, &spec))
            .unwrap();
        let now = env.lib.read(|c| revision::get(c, &id)).unwrap();
        assert_eq!(now, old);
        assert_eq!(now.recipe.unwrap().preset_revision_id, Some(v1.id));
    }

    #[test]
    fn preview_matches_run_and_stores_nothing() {
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let (_, original) = env.import(
            "원화.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let (revisions, blobs) = (env.count("revision"), env.count("blob"));
        let shown = preview(&env.lib, &original, &recipe, &Cancel::default()).unwrap();
        assert_eq!(shown.findings, []);
        assert_eq!(
            (env.count("revision"), env.count("blob")),
            (revisions, blobs)
        );
        let id = env.convert(&original, &recipe);
        assert_eq!(load_image(&env.lib, &id).unwrap(), shown.image);
    }

    #[test]
    fn unreadable_source_and_missing_preset_are_reported() {
        let env = Env::new();
        let (_, psd) = env.import("a.psd", b"8BPS\0\x01", Env::source(SourceOrigin::Unknown));
        let recipe = Recipe::from_preset("없음", &StylePreset::default());
        let code = |r: Result<Preview>| r.map(|_| ()).map_err(|e: AppError| e.code).unwrap_err();
        assert_eq!(
            code(preview(&env.lib, &psd, &recipe, &Cancel::default())),
            ErrorCode::FileTruncated
        );
        let (_, png) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Unknown),
        );
        assert_eq!(
            code(preview(&env.lib, &png, &recipe, &Cancel::default())),
            ErrorCode::NotFound
        );
    }

    #[test]
    fn compare_uses_the_pixel_engine() {
        let env = Env::new();
        let (_, a) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::Unknown),
        );
        let (_, b) = env.import(
            "b.png",
            &Env::picture(9),
            Env::source(SourceOrigin::Unknown),
        );
        let (d, mask) = compare(&env.lib, &a, &b).unwrap();
        let marked = mask.pixels().filter(|p| p.0[3] > 0).count();
        assert_eq!(marked as u64, d.changed);
        assert_eq!(
            (d.changed, d.total, d.max_channel_diff),
            (60 * 140, 16_000, 8)
        );
    }
}
