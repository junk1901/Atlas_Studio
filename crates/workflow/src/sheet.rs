//! 스프라이트 시트를 만들고 나눈다.

use std::{fs, path::Path};

use studio_adapters::tool;
use studio_core::{
    AppError, Category, Direction, ErrorCode, JobOutput, MediaKind, Recipe, Result, SheetAseprite,
    SheetMeta, SheetPack, SheetSplit, SheetTag, SheetUnfold, SvgRaster, TagDirection, ToolKind,
    new_id, recipe::Op,
};
use studio_processing::{
    Limits, RgbaImage, anim,
    atlas::{self, Frame},
    decode, encode_png, svg,
};
use studio_storage::{Library, Source, Stored, asset, project, revision, rusqlite::Transaction};

use crate::{Item, jobs::PipelineInput, pipeline, scheduler::Amounts, tiles};

/// 시트의 프레임 정보. 시트가 아니면 없다.
pub fn meta(lib: &Library, revision_id: &str) -> Result<Option<SheetMeta>> {
    let Some(hash) = lib.read(|c| revision::sheet(c, revision_id))? else {
        return Ok(None);
    };
    Ok(Some(serde_json::from_slice(&lib.read_blob(&hash)?)?))
}

/// 리비전에 든 프레임. 시트가 아니면 그림 전체가 한 프레임이고 이름과 시간은 비어 있다.
pub fn load(lib: &Library, revision_id: &str) -> Result<(Vec<Frame>, Option<SheetMeta>)> {
    let image = pipeline::load_image(lib, revision_id)?;
    let meta = meta(lib, revision_id)?;
    let frames = match &meta {
        Some(meta) => atlas::unpack(&image, meta)?,
        None => vec![Frame {
            name: String::new(),
            image,
            duration_ms: 0,
        }],
    };
    Ok((frames, meta))
}

/// 저장할 그림과, 시트라면 프레임 정보.
pub(crate) struct Made<'a> {
    pub image: &'a RgbaImage,
    /// 8비트로 담을 수 없는 그림의 PNG. 있으면 `image` 대신 저장한다.
    pub exact: Option<Vec<u8>>,
    pub sheet: Option<&'a SheetMeta>,
    /// 배경을 지웠다면 그때 쓴 마스크.
    pub mask: Option<&'a RgbaImage>,
    pub file_name: &'a str,
}

/// 저장된 파일의 해시로 새 리비전에 넣을 값을 만든다.
pub(crate) struct Saved<'a> {
    pub hash: &'a str,
    pub sheet: Option<&'a str>,
    pub mask: Option<&'a str>,
    pub node_run_id: &'a str,
    pub file_name: &'a str,
}

/// 앱이 만든 그림의 정보.
pub(crate) fn media(image: &RgbaImage, sheet: bool, exact: bool) -> asset::MediaMeta {
    asset::MediaMeta {
        kind: if sheet {
            MediaKind::Sheet
        } else {
            MediaKind::Image
        },
        width: Some(image.width()),
        height: Some(image.height()),
        meta: serde_json::json!({
            "schema_version": 1, "icc_profile": false,
            "source_color": if exact { "Rgba16" } else { "Rgba8" },
            "has_transparency": image.pixels().any(|p| p.0[3] < 255)
        }),
    }
}

/// 그림을 파일 저장소에 넣고, `record`가 만든 리비전에 검사 결과와 작업의 성공을 함께 기록한다.
pub(crate) fn save(
    lib: &Library,
    made: &Made<'_>,
    findings: &[studio_core::Finding],
    item: &Item,
    record: impl FnOnce(&Transaction<'_>, &Saved<'_>) -> Result<String>,
) -> Result<String> {
    let image = made.image;
    let png = match &made.exact {
        Some(png) => png.clone(),
        None => encode_png(image)?,
    };
    let json = made.sheet.map(serde_json::to_vec).transpose()?;
    let mask = made.mask.map(encode_png).transpose()?;
    let mut sources = vec![Source::Bytes(&png)];
    let mut formats = vec!["png"];
    for (bytes, format) in [(&json, "json"), (&mask, "png")] {
        if let Some(bytes) = bytes {
            sources.push(Source::Bytes(bytes));
            formats.push(format);
        }
    }
    store(
        lib,
        (&sources, &formats),
        &media(image, json.is_some(), made.exact.is_some()),
        findings,
        item,
        |tx, files, node_run_id| {
            let saved = Saved {
                hash: &files[0].hash,
                sheet: json.as_ref().map(|_| files[1].hash.as_str()),
                mask: mask.as_ref().and(files.last()).map(|f| f.hash.as_str()),
                node_run_id,
                file_name: made.file_name,
            };
            record(tx, &saved)
        },
    )
}

/// 결과 파일을 저장소에 넣고, `record`가 만든 리비전에 검사 결과와 작업의 성공을 함께 기록한다.
/// `media`는 첫 파일의 정보다. `record`는 넣은 파일과 작업 기록의 ID를 받는다.
pub(crate) fn store(
    lib: &Library,
    (sources, formats): (&[Source<'_>], &[&str]),
    media: &asset::MediaMeta,
    findings: &[studio_core::Finding],
    item: &Item,
    record: impl FnOnce(&Transaction<'_>, &[Stored], &str) -> Result<String>,
) -> Result<String> {
    let attempt = item
        .attempt
        .as_ref()
        .ok_or_else(|| AppError::new(ErrorCode::Internal).with_detail("작업 기록이 없습니다"))?;
    let staged = lib.stage(item.job_id.as_deref(), sources, &item.cancel)?;
    item.wait_turn()?;
    staged.commit(formats, |tx, files| {
        asset::insert_media(tx, &files[0].hash, media)?;
        let id = record(tx, files, &attempt.node_id)?;
        revision::set_findings(tx, &id, findings)?;
        let output = JobOutput::Revision {
            revision_id: id.clone(),
            asset_id: Some(revision::get(tx, &id)?.asset_id),
        };
        item.succeed(tx, &output)?;
        Ok(id)
    })
}

pub(crate) fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// `걷기_NE`처럼 끝이 방향인 이름.
fn has_direction(name: &str) -> bool {
    name.rsplit_once('_')
        .is_some_and(|(_, d)| d.parse::<Direction>().is_ok())
}

/// 묶는 데 필요한 메모리. 모든 그림과 시트를 함께 펴 놓는다.
pub fn need(lib: &Library, inputs: &[PipelineInput]) -> Amounts {
    let one = |i: &PipelineInput| {
        let hash = lib
            .read(|c| revision::get(c, &i.revision_id))
            .map(|r| r.hash);
        hash.map_or(0, |h| pipeline::need(lib, &h, []).memory) + unpack_need(lib, &i.revision_id)
    };
    Amounts::memory(inputs.iter().map(one).sum::<u64>() * 2)
}

/// 시트를 프레임으로 펼치면서 더 드는 메모리. 여백을 잘라 낸 시트는 그림보다 훨씬 커질 수 있다.
pub fn unpack_need(lib: &Library, revision_id: &str) -> u64 {
    let meta = meta(lib, revision_id).ok().flatten();
    meta.and_then(|m| atlas::unpacked(&m).ok())
        .map_or(0, |pixels| pixels * 4 * 2)
}

/// 여러 그림을 시트 한 장으로 묶어 새 에셋으로 만든다. 시트를 넣으면 그 안의 프레임을 모두 넣는다.
pub fn pack(
    lib: &Library,
    project_id: &str,
    inputs: &[PipelineInput],
    name: &str,
    options: &SheetPack,
    item: &Item,
) -> Result<String> {
    let (mut frames, mut tags, mut effects) = (vec![], vec![], vec![]);
    for input in inputs {
        item.cancel.check()?;
        let (mut more, meta) = load(lib, &input.revision_id)?;
        let label = stem(&input.label);
        let from = frames.len() as u32;
        effects.push(meta.as_ref().and_then(|m| m.effect));
        match meta {
            Some(meta) if meta.tags.is_empty() => tags.push(SheetTag {
                name: label.into(),
                from,
                to: from + more.len() as u32 - 1,
                direction: TagDirection::Forward,
            }),
            // 방향만 다른 시트를 묶을 때 어느 동작인지 알 수 있게 한다.
            Some(meta) => tags.extend(meta.tags.into_iter().map(|t| SheetTag {
                name: if has_direction(&t.name) || inputs.len() == 1 {
                    t.name
                } else {
                    format!("{label}_{}", t.name)
                },
                from: t.from + from,
                to: t.to + from,
                direction: t.direction,
            })),
            None => {
                more[0].name = label.into();
                more[0].duration_ms = options.duration_ms;
            }
        }
        frames.append(&mut more);
    }
    let preset = lib
        .read(|c| project::get(c, project_id))?
        .preset_revision_id;
    let images: Vec<_> = frames.iter().map(|f| &f.image).collect();
    // 새 에셋은 첫 재료의 종류를 따른다. 타일은 규격의 크기와 다른 것이 보통이다.
    let first = &inputs[0].revision_id;
    let tile = lib
        .read(|c| asset::label(c, &revision::get(c, first)?.asset_id))?
        .1
        == Category::Tile;
    let findings = match &preset {
        Some(id) if tile => tiles::check(lib, &images, id, "타일")?,
        Some(id) => pipeline::check_frames(lib, &images, id)?,
        None => vec![],
    };
    item.cancel.check()?;
    let (image, mut meta) = atlas::pack(&frames, &tags, options)?;
    // 보여 주는 방법은 시트 전체에 하나다. 재료마다 다르면 다시 정하게 한다.
    meta.effect = effects[0].filter(|e| effects.iter().all(|other| *other == Some(*e)));
    let recipe = Recipe::single("sheet", Op::SheetPack(options.clone()), preset);
    let ids: Vec<_> = inputs.iter().map(|i| i.revision_id.as_str()).collect();
    let made = Made {
        image: &image,
        exact: None,
        sheet: Some(&meta),
        mask: None,
        file_name: &format!("{name}.png"),
    };
    save_as_asset(
        lib,
        project_id,
        None,
        (&ids, &recipe),
        &made,
        &findings,
        item,
    )
}

/// 새 에셋으로 저장한다. 분류를 주지 않으면 첫 재료를 따른다.
pub(crate) fn save_as_asset(
    lib: &Library,
    project_id: &str,
    category: Option<Category>,
    (ids, recipe): (&[&str], &Recipe),
    made: &Made<'_>,
    findings: &[studio_core::Finding],
    item: &Item,
) -> Result<String> {
    save(lib, made, findings, item, |tx, saved| {
        let first = revision::get(tx, ids[0])?;
        let category = match category {
            Some(c) => c,
            None => asset::label(tx, &first.asset_id)?.1,
        };
        asset::insert_derived(tx, project_id, category, saved.file_name, |asset_id| {
            let new = revision::NewDerived {
                asset_id,
                parent_id: None,
                inputs: ids,
                recipe,
                node_run_id: saved.node_run_id,
                file_name: saved.file_name,
                hash: saved.hash,
                sheet: saved.sheet,
                mask: saved.mask,
            };
            revision::insert_derived(tx, &new)
        })
    })
}

/// 격자형 시트에 프레임의 자리를 붙인 새 리비전을 만든다. 그림은 바뀌지 않는다.
pub fn split(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    options: &SheetSplit,
    item: &Item,
) -> Result<String> {
    let image = pipeline::load_image(lib, revision_id)?;
    let meta = atlas::split(image.dimensions(), options)?;
    let frames = atlas::unpack(&image, &meta)?;
    let op = Op::SheetSplit(options.clone());
    attach(
        lib,
        project_id,
        revision_id,
        op,
        (&image, Some(&meta), &images(&frames)),
        item,
    )
}

/// 펼치는 데 필요한 메모리.
// ponytail: 프레임 수는 다 읽어야 알 수 있어 상한만큼 잡는다. 한 번에 하나씩 펼치게 된다.
pub fn unfold_need() -> Amounts {
    Amounts::memory(Limits::default().max_pixels * 4 * 2)
}

/// 움직이는 그림의 모든 프레임을 시트로 펼친 새 리비전을 만든다.
pub fn unfold(lib: &Library, project_id: &str, revision_id: &str, item: &Item) -> Result<String> {
    let file = lib.read(|c| revision::get(c, revision_id))?;
    let (mut frames, tags) = anim::frames(&lib.read_blob(&file.hash)?, &Limits::default())?;
    let name = stem(&file.file_name);
    for (i, frame) in frames.iter_mut().enumerate() {
        frame.name = format!("{name}_{i:03}");
    }
    item.cancel.check()?;
    let (image, meta) = atlas::pack(&frames, &tags, &regular(frames.len() as u32, &tags))?;
    let op = Op::SheetUnfold(SheetUnfold {});
    attach(
        lib,
        project_id,
        revision_id,
        op,
        (&image, Some(&meta), &images(&frames)),
        item,
    )
}

/// ASE 파일을 Aseprite로 펼친 새 리비전을 만든다.
pub fn aseprite(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    exe: &Path,
    item: &Item,
) -> Result<String> {
    let version = tool::probe(ToolKind::Aseprite, exe)?;
    let file = lib.read(|c| revision::get(c, revision_id))?;
    let limits = Limits::default();
    let dir = lib.root().join("work").join(new_id());
    fs::create_dir_all(&dir)?;
    let bytes = lib.read_blob(&file.hash)?;
    let made =
        studio_adapters::aseprite::sheet(exe, &bytes, &dir, limits.max_file_bytes, &item.cancel);
    let _ = fs::remove_dir_all(&dir);
    let made = made?;
    let image = decode(&made.image, &limits)?.image;
    let mut meta = atlas::read_sheet(&made.data, image.dimensions()).unwrap_or_else(|| {
        Err(AppError::new(ErrorCode::ToolFailed).with_detail("프레임 정보가 없습니다"))
    })?;
    let name = stem(&file.file_name);
    for (i, frame) in meta.frames.iter_mut().enumerate() {
        frame.name = format!("{name}_{i:03}");
    }
    let frames = atlas::unpack(&image, &meta)?;
    attach(
        lib,
        project_id,
        revision_id,
        Op::SheetAseprite(SheetAseprite { version }),
        (&image, Some(&meta), &images(&frames)),
        item,
    )
}

/// SVG를 긴 변이 `side`픽셀인 그림으로 그려 새 리비전을 만든다.
pub fn rasterize(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    side: u32,
    item: &Item,
) -> Result<String> {
    let file = lib.read(|c| revision::get(c, revision_id))?;
    let image = svg::rasterize(&lib.read_blob(&file.hash)?, side, &Limits::default())?;
    let op = Op::SvgRaster(SvgRaster { side });
    attach(
        lib,
        project_id,
        revision_id,
        op,
        (&image, None, &[&image]),
        item,
    )
}

fn images(frames: &[Frame]) -> Vec<&RgbaImage> {
    frames.iter().map(|f| &f.image).collect()
}

/// 원본에서 바로 만든 그림을 같은 에셋의 새 리비전으로 저장한다.
pub(crate) fn attach(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    op: Op,
    (image, meta, frames): (&RgbaImage, Option<&SheetMeta>, &[&RgbaImage]),
    item: &Item,
) -> Result<String> {
    attach_masked(
        lib,
        project_id,
        revision_id,
        op,
        (image, meta, frames),
        None,
        item,
    )
}

pub(crate) fn attach_masked(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    op: Op,
    (image, meta, frames): (&RgbaImage, Option<&SheetMeta>, &[&RgbaImage]),
    mask: Option<&RgbaImage>,
    item: &Item,
) -> Result<String> {
    let parent = lib.read(|c| revision::get(c, revision_id))?;
    let preset = lib
        .read(|c| project::get(c, project_id))?
        .preset_revision_id;
    let tile = match &op {
        Op::SheetSplit(split) if split.tiles => Some(split),
        _ => None,
    };
    let mut findings = match &preset {
        // 타일과 화면용 그림은 규격의 칸과 크기가 다른 것이 보통이다.
        Some(id) if tile.is_some() || matches!(op, Op::NineSlice(_)) => {
            tiles::check(lib, frames, id, "타일")?
        }
        // 이펙트는 캐릭터의 칸보다 크거나 작고, 번지는 빛은 반투명하고, 끝에는 빈 장이 있다.
        Some(id) if matches!(op, Op::SheetEffect(_)) => {
            let mut found = tiles::check(lib, frames, id, "프레임")?;
            found.retain(|f| f.rule_id != "alpha.partial");
            found
        }
        Some(id) => pipeline::check_frames(lib, frames, id)?,
        None => vec![],
    };
    if let (Some(split), Some(meta)) = (tile, meta) {
        findings.extend(studio_processing::tiles::check(image, meta, split));
    }
    let recipe = Recipe::single("sheet", op, preset);
    let made = Made {
        image,
        exact: None,
        sheet: meta,
        mask,
        file_name: &format!("{}.png", stem(&parent.file_name)),
    };
    save(lib, &made, &findings, item, |tx, saved| {
        let new = revision::NewDerived {
            asset_id: &parent.asset_id,
            parent_id: Some(&parent.id),
            inputs: &[&parent.id],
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

/// 변환한 프레임을 다시 시트로 묶는 방법. 길이가 같은 구간으로 빠짐없이 나뉘면 한 줄에 한 구간씩 놓는다.
pub(crate) fn regular(count: u32, tags: &[SheetTag]) -> SheetPack {
    let mut lengths = tags.iter().map(|t| t.to - t.from + 1);
    let rows = tags.len() as u32;
    let first = lengths
        .next()
        .filter(|n| lengths.all(|m| m == *n) && n * rows == count);
    let square = (1..).find(|n| n * n >= count).unwrap_or(1);
    SheetPack {
        columns: Some(first.unwrap_or(square)),
        margin: 0,
        spacing: 0,
        extrude: 0,
        max_side: Limits::default().max_side,
        duration_ms: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export, jobs::JobSpec, license, review::decide, testing::Env};
    use studio_core::{
        Decision, DecisionRequest, ExportEngine, ExportRequest, ExportUsage, Rect, RevisionOrigin,
        RightsState, SheetRow, SourceInfo, SourceOrigin,
    };
    use studio_processing::{Rgba, pixel};

    const TIGHT: SheetPack = SheetPack {
        columns: None,
        margin: 0,
        spacing: 1,
        extrude: 0,
        max_side: 2048,
        duration_ms: 120,
    };

    fn item(env: &Env) -> Item {
        env.item()
    }

    fn inputs(env: &Env, ids: &[&String]) -> Vec<PipelineInput> {
        let name = |id: &str| env.lib.read(|c| revision::get(c, id)).unwrap().file_name;
        ids.iter()
            .map(|id| PipelineInput {
                revision_id: (*id).clone(),
                label: name(id),
            })
            .collect()
    }

    fn mine() -> SourceInfo {
        SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        }
    }

    /// 32×32 칸 4개가 두 줄인 시트. 칸마다 점이 오른쪽으로 옮겨 간다.
    fn walking(color: u8) -> Vec<u8> {
        let im = RgbaImage::from_fn(128, 64, |x, y| {
            let (frame, dx, dy) = (x / 32, x % 32, y % 32);
            if (frame * 4..frame * 4 + 8).contains(&dx) && (8..28).contains(&dy) {
                Rgba([200, (y / 32 * 90) as u8, color, 255])
            } else {
                Rgba([0; 4])
            }
        });
        encode_png(&im).unwrap()
    }

    fn cells(rows: Vec<SheetRow>) -> SheetSplit {
        SheetSplit {
            width: 32,
            height: 32,
            margin: 0,
            spacing: 0,
            duration_ms: 80,
            rows,
            tiles: false,
        }
    }

    fn walk(direction: Direction) -> SheetRow {
        SheetRow {
            action: "walk".into(),
            direction: Some(direction),
            frames: None,
        }
    }

    #[test]
    fn packed_sheet_is_a_new_asset_with_its_inputs_and_their_rights() {
        let env = Env::new();
        let (asset, a) = env.import("검.png", &Env::picture(1), mine());
        let unknown = Env::source(SourceOrigin::Unknown);
        let (shield, b) = env.import("방패.png", &Env::picture(9), unknown);
        let made = pack(
            &env.lib,
            &env.project,
            &inputs(&env, &[&a, &b]),
            "장비",
            &TIGHT,
            &item(&env),
        )
        .unwrap();

        let r = env.lib.read(|c| revision::get(c, &made)).unwrap();
        assert_ne!(r.asset_id, asset);
        assert_eq!(
            (r.origin, r.seq, r.parent_id),
            (RevisionOrigin::Derived, 1, None)
        );
        assert_eq!(r.recipe.unwrap().nodes[0].op, Op::SheetPack(TIGHT));
        let row = env.lib.read(|c| asset::detail(c, &r.asset_id)).unwrap().row;
        assert_eq!(
            (row.name.as_str(), row.rights),
            ("장비", RightsState::Unknown)
        );
        let line = env.lib.read(|c| revision::lineage(c, &made)).unwrap();
        assert!(line.contains(&a) && line.contains(&b));

        let (frames, meta) = load(&env.lib, &made).unwrap();
        let names: Vec<_> = frames.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["검", "방패"]);
        assert_eq!(frames[0].duration_ms, 120);
        assert_eq!(frames[1].image, pipeline::load_image(&env.lib, &b).unwrap());
        assert!(meta.unwrap().tags.is_empty());

        // 바탕이 된 에셋의 권리를 확인하면 목록의 값도 함께 바뀐다.
        license::set_source(&env.lib, &shield, &mine()).unwrap();
        let state = || {
            env.lib
                .read(|c| asset::detail(c, &r.asset_id))
                .unwrap()
                .row
                .rights
        };
        assert_eq!(state(), RightsState::Cleared);
        assert_eq!(
            license::rights(&env.lib, &made).unwrap().state,
            RightsState::Cleared
        );
        license::set_source(&env.lib, &shield, &Env::source(SourceOrigin::Store)).unwrap();
        assert_eq!(state(), RightsState::Unknown);
        // 만든 방법은 바꿀 수 없고, 가져온 에셋을 만든 것으로 속일 수도 없다.
        license::set_source(&env.lib, &r.asset_id, &mine()).unwrap();
        assert_eq!(state(), RightsState::Unknown);
        assert!(
            license::set_source(&env.lib, &shield, &Env::source(SourceOrigin::Derived)).is_err()
        );
    }

    #[test]
    fn split_sheet_is_converted_frame_by_frame() {
        let env = Env::new();
        let (_, original) = env.import("걷기.png", &walking(40), mine());
        let rows = vec![walk(Direction::S), walk(Direction::NE)];
        let made = split(&env.lib, &env.project, &original, &cells(rows), &item(&env)).unwrap();
        let (frames, meta) = load(&env.lib, &made).unwrap();
        let tags: Vec<_> = meta
            .unwrap()
            .tags
            .into_iter()
            .map(|t| (t.name, t.from, t.to))
            .collect();
        assert_eq!(tags, [("walk_S".into(), 0, 3), ("walk_NE".into(), 4, 7)]);
        assert_eq!((frames.len(), frames[5].name.as_str()), (8, "walk_NE_01"));
        assert_eq!(
            pipeline::load_image(&env.lib, &made).unwrap(),
            pipeline::load_image(&env.lib, &original).unwrap()
        );

        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let small = env.convert(&made, &recipe);
        let (frames, meta) = load(&env.lib, &small).unwrap();
        assert_eq!(meta.unwrap().tags.len(), 2);
        assert!(
            frames
                .iter()
                .all(|f| f.image.dimensions() == (128, 128) && f.duration_ms == 80)
        );
        let left: Vec<_> = frames[..4]
            .iter()
            .map(|f| pixel::trim(&f.image).unwrap().1.x)
            .collect();
        assert!(
            left.windows(2).all(|w| w[0] < w[1]),
            "움직임이 남아야 한다: {left:?}"
        );
        let r = env.lib.read(|c| revision::get(c, &small)).unwrap();
        assert_eq!(
            (r.width, r.height),
            (Some(512), Some(256)),
            "한 줄에 한 방향"
        );
        assert_eq!(env.lib.read(|c| revision::findings(c, &small)).unwrap(), []);
        // 원래 시트의 프레임은 규격과 크기가 다르다. 프레임마다 되풀이해 알리지 않는다.
        let made = split(
            &env.lib,
            &env.project,
            &original,
            &cells(vec![]),
            &item(&env),
        )
        .unwrap();
        let found = env.lib.read(|c| revision::findings(c, &made)).unwrap();
        assert_eq!(
            found.iter().filter(|f| f.rule_id == "size.canvas").count(),
            1
        );
        assert_eq!(found[0].evidence["frame"], 0);
    }

    #[test]
    fn tc_m02_08_aseprite_file_keeps_its_frames_times_and_tags() {
        let env = Env::new();
        let bytes = include_bytes!("../../../tests/fixtures/layered/slime.aseprite");
        let (_, original) = env.import("슬라임.aseprite", bytes, mine());
        let file = env.lib.read(|c| revision::get(c, &original)).unwrap();
        assert!(file.animated);
        let made = unfold(&env.lib, &env.project, &original, &item(&env)).unwrap();
        let (frames, meta) = load(&env.lib, &made).unwrap();
        let times: Vec<_> = frames.iter().map(|f| f.duration_ms).collect();
        assert_eq!(times, [200, 200, 120, 80]);
        let meta = meta.unwrap();
        let tags: Vec<_> = meta
            .tags
            .iter()
            .map(|t| (t.name.as_str(), t.from, t.to))
            .collect();
        assert_eq!(tags, [("idle", 0, 1), ("walk", 2, 3)]);
        let r = env.lib.read(|c| revision::get(c, &made)).unwrap();
        assert_eq!((r.width, r.height), (Some(128), Some(128)));
    }

    #[test]
    fn tags_that_leave_frames_out_do_not_shape_the_sheet() {
        let tag = |from, to| SheetTag {
            name: String::new(),
            from,
            to,
            direction: TagDirection::Forward,
        };
        assert_eq!(regular(100, &[tag(3, 3)]).columns, Some(10));
        assert_eq!(regular(6, &[tag(0, 2), tag(3, 5)]).columns, Some(3));
    }

    #[test]
    fn tc_m05_05_svg_is_drawn_at_the_chosen_size() {
        let env = Env::new();
        let bytes = include_bytes!("../../../tests/fixtures/layered/badge.svg");
        let (asset_id, original) = env.import("방패.svg", bytes, mine());
        let made = rasterize(&env.lib, &env.project, &original, 200, &item(&env)).unwrap();
        let r = env.lib.read(|c| revision::get(c, &made)).unwrap();
        assert_eq!(
            (r.format.as_str(), r.width, r.height),
            ("png", Some(200), Some(200))
        );
        let d = env.lib.read(|c| asset::detail(c, &asset_id)).unwrap();
        assert_eq!(d.row.base_id, made, "이 그림에서 변환을 시작한다");
        let spec = |side| JobSpec::svg_raster(&env.lib, &env.project, &original, side);
        assert!(spec(0).is_err() && spec(40_000).is_err() && spec(64).is_ok());
    }

    #[test]
    fn aseprite_draws_files_the_app_cannot_read() {
        let env = Env::new();
        let (asset_id, original) = env.import("타일.aseprite", b"broken", mine());
        let exe = crate::testing::fake_tool();
        let made = aseprite(&env.lib, &env.project, &original, &exe, &item(&env)).unwrap();
        let (frames, meta) = load(&env.lib, &made).unwrap();
        assert_eq!(frames.len(), meta.unwrap().frames.len());
        assert_eq!(frames[0].name, "타일_000");
        assert_eq!(frames[0].duration_ms, 120);
        let d = env.lib.read(|c| asset::detail(c, &asset_id)).unwrap();
        assert_eq!(d.row.base_id, made, "이 시트에서 변환을 시작한다");
        let op = &d.revisions[0].recipe.as_ref().unwrap().nodes[0].op;
        let version = "1.3.0-시험".into();
        assert_eq!(*op, Op::SheetAseprite(SheetAseprite { version }));
        let left = fs::read_dir(env.lib.root().join("work")).unwrap().count();
        assert_eq!(left, 0, "외부 프로그램에 준 사본을 지운다");
    }

    #[test]
    fn tc_m18_01_only_the_tool_itself_stops_working_without_it() {
        let env = Env::new();
        let (_, original) = env.import("타일.aseprite", b"broken", mine());
        let gone = Path::new(r"C:\없음\Aseprite.exe");
        let e = aseprite(&env.lib, &env.project, &original, gone, &item(&env)).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolMissing);
        let (_, picture) = env.import("검.png", &Env::picture(1), mine());
        let input = inputs(&env, &[&picture]);
        pack(&env.lib, &env.project, &input, "장비", &TIGHT, &item(&env)).unwrap();
    }

    #[test]
    fn animated_picture_becomes_a_sheet_with_its_own_timing() {
        let env = Env::new();
        let bytes = include_bytes!("../../../tests/fixtures/anim/blink.gif");
        let (_, original) = env.import("깜빡임.gif", bytes, mine());
        let file = env.lib.read(|c| revision::get(c, &original)).unwrap();
        assert!(file.animated);
        let made = unfold(&env.lib, &env.project, &original, &item(&env)).unwrap();
        let (frames, meta) = load(&env.lib, &made).unwrap();
        let found: Vec<_> = frames
            .iter()
            .map(|f| (f.name.as_str(), f.duration_ms))
            .collect();
        assert_eq!(
            found,
            [("깜빡임_000", 200), ("깜빡임_001", 100), ("깜빡임_002", 50)]
        );
        assert!(meta.unwrap().tags.is_empty());
        let r = env.lib.read(|c| revision::get(c, &made)).unwrap();
        assert_eq!(
            (r.asset_id, r.parent_id, r.animated),
            (file.asset_id, Some(original), false)
        );

        // 움직이지 않는 그림은 이유를 알린다.
        let (_, still) = env.import("정지.png", &Env::picture(3), mine());
        let e = unfold(&env.lib, &env.project, &still, &item(&env)).unwrap_err();
        assert!(e.detail.unwrap().contains("프레임이 하나뿐"));
    }

    #[test]
    fn sheets_can_be_joined_into_one() {
        let env = Env::new();
        let sheet = |name: &str, row| {
            let (_, id) = env.import(name, &walking(name.as_bytes()[0]), mine());
            split(
                &env.lib,
                &env.project,
                &id,
                &cells(vec![row, walk(Direction::E)]),
                &item(&env),
            )
            .unwrap()
        };
        let idle = SheetRow {
            action: "idle".into(),
            direction: None,
            frames: Some(2),
        };
        let (a, b) = (sheet("a.png", walk(Direction::S)), sheet("b.png", idle));
        let made = pack(
            &env.lib,
            &env.project,
            &inputs(&env, &[&a, &b]),
            "모음",
            &TIGHT,
            &item(&env),
        )
        .unwrap();
        let meta = meta(&env.lib, &made).unwrap().unwrap();
        let tags: Vec<_> = meta
            .tags
            .iter()
            .map(|t| (t.name.as_str(), t.from, t.to))
            .collect();
        assert_eq!(
            tags,
            [
                ("walk_S", 0, 3),
                ("walk_E", 4, 7),
                ("b_idle", 8, 9),
                ("walk_E", 10, 13)
            ]
        );
        assert_eq!(meta.frames.len(), 14);
    }

    fn approve(env: &Env, id: &str, waived: &[&str]) {
        let approve = DecisionRequest {
            revision_id: id.into(),
            project_id: env.project.clone(),
            decision: Decision::Approved,
            note: waived.join(", "),
            waived_rules: waived.iter().map(|&r| r.into()).collect(),
        };
        decide(&env.lib, &approve).unwrap();
    }

    /// 두 방향으로 걷는 시트를 프리셋대로 바꿔 내보낸다.
    fn export_walking(engine: ExportEngine) -> (Env, ExportRequest) {
        let env = Env::new();
        let preset = env.use_preset();
        let palette = preset.spec.palette_revision_id.clone().unwrap();
        let palette = env
            .lib
            .read(|c| revision::get(c, &palette))
            .unwrap()
            .asset_id;
        license::set_source(&env.lib, &palette, &mine()).unwrap();
        let (_, original) = env.import("걷기.png", &walking(40), mine());
        let rows = vec![walk(Direction::S), walk(Direction::N)];
        let sheet = split(&env.lib, &env.project, &original, &cells(rows), &item(&env)).unwrap();
        let id = env.convert(&sheet, &Recipe::from_preset(&preset.id, &preset.spec));
        approve(&env, &id, &[]);
        let out = env.dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            engine,
            maps: Default::default(),
            ui_scale: 1,
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        let plan = export::plan(&env.lib, &request).unwrap();
        assert_eq!(
            plan.items[0].sheet_path.as_deref(),
            Some("character/걷기.json")
        );
        export::run(&env.lib, &request, &plan.plan_hash, false, &item(&env)).unwrap();
        (env, request)
    }

    /// 프레임의 크기가 서로 다르면 기준점이 없고, 큰 프레임이 있으면 도트로 보지 않는다.
    #[test]
    fn tc_m23_04_frames_of_other_sizes_have_no_feet_and_stay_smooth() {
        let (env, mut request) = export_walking(ExportEngine::Godot);
        let import = |name: &str, side| {
            let im = RgbaImage::from_pixel(side, side, Rgba([9, 9, 9, 255]));
            env.import(name, &encode_png(&im).unwrap(), mine()).1
        };
        let (small, big) = (import("작은.png", 32), import("큰.png", 300));
        let both = inputs(&env, &[&small, &big]);
        let made = pack(&env.lib, &env.project, &both, "모음", &TIGHT, &item(&env)).unwrap();
        approve(&env, &made, &["palette.outside", "size.canvas"]);
        let one = studio_core::ExportItemRequest {
            revision_id: made,
            path: Some("모음.png".into()),
        };
        request.items = vec![one];
        let plan = export::plan(&env.lib, &request).unwrap();
        export::run(&env.lib, &request, &plan.plan_hash, true, &item(&env)).unwrap();
        let scene = std::path::Path::new(&request.target_dir).join("모음.tscn");
        let scene = std::fs::read_to_string(scene).unwrap();
        assert!(scene.contains("AnimatedSprite2D"), "{scene}");
        assert!(
            !scene.contains("offset") && !scene.contains("texture_filter"),
            "{scene}"
        );
    }

    /// 걷는 시트와, 여백을 잘라 다시 모은 시트를 함께 내보낸다. 프레임의 자리와 크기는 엔진의 파일이 되살려야 한다.
    fn export_two(engine: ExportEngine) -> (Env, ExportRequest, Vec<Frame>) {
        let (env, request) = export_walking(engine);
        let plan = export::plan(&env.lib, &request).unwrap();
        let id = &plan.items[0].revision_id;
        let tight = inputs(&env, &[id]);
        let tight = pack(
            &env.lib,
            &env.project,
            &tight,
            "잘라 낸 걷기",
            &TIGHT,
            &item(&env),
        );
        approve(&env, &tight.unwrap(), &[]);
        let plan = export::plan(&env.lib, &request).unwrap();
        assert_eq!(plan.items.len(), 2);
        export::run(&env.lib, &request, &plan.plan_hash, true, &item(&env)).unwrap();
        let frames = load(&env.lib, id).unwrap().0;
        (env, request, frames)
    }

    /// 엔진이 두 줄로 그린 그림이 원래 프레임과 점마다 같은지 본다. 투명한 점은 색을 따지지 않는다.
    fn same_as_drawn(frames: &[Frame], drawn: &[u8], name: &str) {
        let drawn = decode::decode(drawn, &Limits::default()).unwrap().image;
        for (i, f) in frames.iter().enumerate() {
            let (x, y) = (i as u32 % 4 * 128, i as u32 / 4 * 128);
            let at = Rect {
                x,
                y,
                w: 128,
                h: 128,
            };
            let own = pixel::crop(&drawn, at).unwrap();
            let same = |(a, b): (&Rgba<u8>, &Rgba<u8>)| a == b || (a.0[3], b.0[3]) == (0, 0);
            let same = own.pixels().zip(f.image.pixels()).all(same);
            assert!(same, "{name} {i}번째 프레임");
        }
    }

    /// 실제 Unity로 열어 본다. 실행: `STUDIO_UNITY`에 Unity.exe의 경로를 넣고 `--ignored`. 라이선스가 있어야 하고
    /// 처음에는 몇 분 걸린다.
    #[test]
    #[ignore = "Unity가 깔린 PC에서만 실행한다"]
    fn tc_m23_05_real_unity_reads_slices_clips_and_feet() {
        let exe = std::env::var_os("STUDIO_UNITY").expect("STUDIO_UNITY가 필요합니다");
        let (env, request, frames) = export_two(ExportEngine::Unity);
        let game = env.dir.path().join("game");
        std::fs::create_dir_all(game.join("Assets/Editor")).unwrap();
        std::fs::rename(
            std::path::Path::new(&request.target_dir).join("character"),
            game.join("Assets/character"),
        )
        .unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/unity/Check.cs"
        );
        std::fs::copy(script, game.join("Assets/Editor/Check.cs")).unwrap();
        let ran = std::process::Command::new(exe)
            .args(["-batchmode", "-quit", "-executeMethod", "Check.Run"])
            .args(["-logFile", "-", "-projectPath"])
            .arg(&game)
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "{log}");
        let bad = |l: &&str| {
            let l = l.to_lowercase();
            l.contains("character/")
                && ["error", "warning", "fail", "unable"]
                    .iter()
                    .any(|w| l.contains(w))
        };
        assert_eq!(log.lines().find(bad), None);

        let read = std::fs::read_to_string(game.join("read.txt")).unwrap();
        let mut want = String::new();
        for name in ["걷기", "잘라 낸 걷기"] {
            want += &format!(
                "{name} sprites 8 Point RGBA32\n{name} first walk_S {name}_0\n\
                 {name} clip walk_S 0.320 True 12.5\n{name} clip walk_N 0.320 True 12.5\n"
            );
        }
        assert_eq!(read.replace("\r\n", "\n"), want);
        for name in ["걷기", "잘라 낸 걷기"] {
            let drawn = std::fs::read(game.join(format!("{name}.png"))).unwrap();
            same_as_drawn(&frames, &drawn, name);
        }
    }

    /// 실제 Godot로 열어 본다. 실행: `STUDIO_GODOT`에 godot 콘솔 실행 파일의 경로를 넣고 `--ignored`.
    #[test]
    #[ignore = "Godot가 깔린 PC에서만 실행한다"]
    fn tc_m23_04_real_godot_reads_directions_animations_and_feet() {
        let exe = std::env::var_os("STUDIO_GODOT").expect("STUDIO_GODOT가 필요합니다");
        let (_env, request, frames) = export_two(ExportEngine::Godot);
        let game = std::path::Path::new(&request.target_dir);
        std::fs::write(game.join("project.godot"), "config_version=5\n").unwrap();
        let scripts = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/godot");
        for name in ["check.gd", "draw.gd"] {
            std::fs::copy(std::path::Path::new(scripts).join(name), game.join(name)).unwrap();
        }
        let godot = |args: &[&str]| {
            let mut godot = std::process::Command::new(&exe);
            let made = godot.arg("--path").arg(game).args(args).output().unwrap();
            let said = [made.stdout, made.stderr].concat();
            let said = String::from_utf8_lossy(&said).into_owned();
            assert!(
                !said.contains("ERROR") && !said.contains("WARNING"),
                "{said}"
            );
            said
        };
        godot(&["--headless", "--import"]);
        let said = godot(&["--headless", "--script", "res://check.gd"]);
        // 그리는 것은 창이 있어야 한다. 1초쯤 떴다가 닫힌다.
        let gl = ["--rendering-method", "gl_compatibility"];
        godot(&[&gl[..], &["--script", "res://draw.gd"]].concat());
        for name in ["걷기", "잘라 낸 걷기"] {
            let drawn = game.join(format!("{name}-그린 것.png"));
            same_as_drawn(&frames, &std::fs::read(drawn).unwrap(), name);
        }
        let read = said.lines().find_map(|l| l.strip_prefix("STUDIO "));
        let read: serde_json::Value = serde_json::from_str(read.expect(&said)).unwrap();
        assert_eq!(read["type"], "AnimatedSprite2D");
        assert_eq!(read["name"], "걷기");
        assert_eq!(read["offset"], serde_json::json!([-64.0, -116.0]));
        assert_eq!(
            (&read["centered"], &read["nearest"]),
            (&false.into(), &true.into())
        );
        assert_eq!(read["autoplay"], "walk_S");
        let all = read["animations"].as_object().unwrap();
        assert_eq!(all.keys().collect::<Vec<_>>(), ["walk_N", "walk_S"]);
        for (name, row) in [("walk_S", 0.0), ("walk_N", 128.0)] {
            assert_eq!(all[name]["loop"], 1);
            let frames = all[name]["frames"].as_array().unwrap();
            assert_eq!(frames.len(), 4);
            for (i, f) in frames.iter().enumerate() {
                assert_eq!(f["size"], serde_json::json!([128, 128]));
                assert_eq!(f["region"], serde_json::json!([128.0 * i as f64, row]));
                assert_eq!(f["empty"], false);
                assert!(f["seconds"].as_f64().unwrap() > 0.0);
            }
        }
    }

    #[test]
    fn tc_m12_03_exported_json_and_manifest_describe_the_frames() {
        let (env, request) = export_walking(ExportEngine::Generic);
        let out = std::path::Path::new(&request.target_dir);
        let read = |path: &str| -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(out.join(path)).unwrap()).unwrap()
        };
        let (ase, manifest) = (read("character/걷기.json"), read(export::MANIFEST));
        assert_eq!(ase["meta"]["image"], "걷기.png");
        assert_eq!(
            ase["frames"][5]["frame"],
            serde_json::json!({"x": 128, "y": 128, "w": 128, "h": 128})
        );
        let item = &manifest["items"][0];
        assert_eq!(item["sheet"]["data"], "character/걷기.json");
        assert_eq!(
            item["sheet"]["frames"][5]["rect"],
            ase["frames"][5]["frame"]
        );
        assert_eq!(item["sheet"]["tags"][1]["name"], "walk_N");
        assert_eq!(
            item["anchor"],
            serde_json::json!({"x": 64, "y": 116}),
            "프레임 안의 기준점"
        );
        assert_eq!(env.count("export_item"), 2, "그림과 프레임 정보");
        // 다시 내보내면 JSON도 바뀌는 파일로 알린다.
        assert_eq!(export::plan(&env.lib, &request).unwrap().conflicts.len(), 3);
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/verify_export.py"
        );
        let checked = std::process::Command::new("python")
            .arg(script)
            .arg(out)
            .output()
            .unwrap();
        assert!(
            checked.status.success(),
            "{}",
            String::from_utf8_lossy(&checked.stdout)
        );
    }
}
