//! 3D 모델을 검사하고, 표준 좌표의 GLB로 맞추고, 방향마다 그린다.

use std::{
    collections::HashMap,
    fs,
    path::{Component, Path},
    sync::{Mutex, PoisonError},
};

use studio_adapters::{
    blender::{self, Blender, Drawn, Made, View},
    tool,
};
use studio_core::{
    AppError, BaseKind, Cancel, Category, Clip, ErrorCode, Finding, MediaKind, ModelAttach,
    ModelInfo, ModelMotion, ModelNormalize, ModelReduce, ModelReduced, ModelRender, ModelRetopo,
    ModelTexture, ModelUnwrap, Recipe, RenderLook, Result, Revision, RevisionState, Severity,
    SheetTag, Stance, TagDirection, ToolKind, new_id, recipe::Op,
};
use studio_processing::{
    Limits,
    atlas::{self, Frame},
    decode, links, mesh, run_recipe,
};
use studio_storage::{
    Library, Source, asset, base, preset, project, revision, rusqlite::Connection,
};

use crate::{
    Item,
    bundle::{inside, linked},
    generate::title,
    pipeline::{self, check_failed},
    scheduler::Amounts,
    sheet::{self, stem, store},
};

/// 동작의 길이가 이보다 다르면 알린다.
const SLACK_MS: u32 = 20;

/// 텍스처에서 색이 틀릴 수 있는 넓이가 이보다 많으면 알린다.
const MISSED: f64 = 0.01;
/// 면을 다시 짜서 모델 대각선의 이만큼보다 멀어진 곳이 있으면 알린다. 사람의 손가락 반 마디쯤이다.
const LOST: f64 = 0.02;

/// Blender가 쓰는 메모리. 삼각형 98만 개인 19MB FBX에서 약 600MB를 썼다. 한 번에 하나만 실행한다.
pub fn need(lib: &Library, revision_id: &str) -> Amounts {
    let size = lib
        .read(|c| revision::get(c, revision_id))
        .map_or(0, |r| r.size);
    Amounts {
        gpu: 1,
        ..Amounts::memory((512 << 20) + size * 32)
    }
}

/// 면을 다시 짜는 데 쓰는 메모리. 만들 면이 많을수록 잘게 쪼개서 짠다.
pub fn retopo_need(lib: &Library, revision_id: &str, triangles: u32) -> Amounts {
    let mut need = need(lib, revision_id);
    need.memory += u64::from(triangles) * (24 << 10);
    need
}

/// 앱 안에서 GLB를 고치는 데 쓰는 메모리.
pub fn edit_need(lib: &Library, revision_id: &str) -> Amounts {
    let size = lib
        .read(|c| revision::get(c, revision_id))
        .map_or(0, |r| r.size);
    Amounts::memory(size * 16)
}

/// 방향과 프레임마다 그리는 데 더 드는 메모리. 크게 그린 한 장과, 줄인 그림과 시트를 함께 펴 놓는다.
pub fn picture_need(recipe: &Recipe) -> u64 {
    let Some(Op::ModelRender(r)) = recipe.nodes.first().map(|n| &n.op) else {
        return 0;
    };
    let dots = u64::from(r.width) * u64::from(r.height);
    let big = dots * u64::from(r.supersample).pow(2);
    // 참고 그림은 줄이지 않고, 정확한 값을 담은 시트를 하나 더 만든다.
    let kept = match r.look {
        RenderLook::Color => dots * 8,
        _ => big * 16,
    };
    // Blender는 색을 소수로 다뤄 한 픽셀에 16바이트를 쓴다.
    big * 32 + kept * (r.directions.len() * r.times_s().len()) as u64
}

/// 모델을 표준 좌표로 맞춘 GLB를 새 리비전으로 만든다. GLB가 아니면 먼저 Blender로 바꾼다.
pub fn normalize(
    lib: &Library,
    revision_id: &str,
    options: &ModelNormalize,
    blender: Option<&Blender>,
    item: &Item,
) -> Result<String> {
    let mut options = options.clone();
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let bytes = lib.read_blob(&from.hash)?;
    let (glb, file_name) = match blender {
        // GLB는 다시 저장하지 않고 자리만 옮긴다. VRM처럼 Blender가 모르는 정보도 남는다.
        None => {
            let glb = mesh::normalize(&bytes, &options)?.ok_or_else(|| {
                AppError::new(ErrorCode::InvalidInput).with_detail("이미 표준 좌표에 맞습니다")
            })?;
            // 앞에서 빠진 것은 여기서도 빠져 있다.
            if let Some(before) = lib.read(|c| fit_of(c, &from))? {
                options.lost = before.lost;
                options.skipped = before.skipped;
            }
            (glb, from.file_name.clone())
        }
        Some(_) if !options.without.is_empty() => {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("GLB로 바꾼 뒤에 물체를 뺄 수 있습니다"));
        }
        Some(blender) => {
            options.blender = Some(tool::probe(ToolKind::Blender, &blender.exe)?);
            let Made { glb: made, seen } = through(lib, &from, &bytes, blender, item)?;
            options.lost = seen.lost;
            options.skipped = seen.skipped;
            let glb = mesh::normalize(&made, &options)?.unwrap_or(made);
            (glb, format!("{}.glb", stem(&from.file_name)))
        }
    };
    item.cancel.check()?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    // GLB도 그림을 밖에 둘 수 있다. Blender가 만든 GLB에는 모두 들어 있다.
    let beside = blender.is_none();
    let op = Op::ModelNormalize(options);
    keep(lib, &[&from], (&glb, &model, &file_name), op, beside, item)
}

/// GLB의 삼각형을 `triangles`개쯤으로 줄여 새 리비전으로 만들고, 줄이기 전과 얼마나 다른지 함께 적는다.
pub fn reduce(lib: &Library, revision_id: &str, triangles: u32, item: &Item) -> Result<String> {
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let before = lib.read_blob(&from.hash)?;
    let glb = mesh::reduce(&before, triangles, &item.cancel)?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    let made = ModelReduced {
        before: from.model.as_ref().map_or(0, |m| m.triangles),
        after: model.triangles,
        drift: mesh::compare(&before, &glb)?,
    };
    item.cancel.check()?;
    let op = ModelReduce {
        triangles,
        made: Some(made),
    };
    let op = Op::ModelReduce(op);
    let made = (&glb[..], &model, &*from.file_name);
    keep(lib, &[&from], made, op, true, item)
}

/// GLB의 면을 Blender로 새로 짜서 `triangles`개쯤인 새 리비전으로 만든다. 사람이 승인하기 전에는 다음 처리에 쓸 수 없다.
pub fn retopo(
    lib: &Library,
    revision_id: &str,
    triangles: u32,
    blender: &Blender,
    item: &Item,
) -> Result<String> {
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let before = lib.read_blob(&from.hash)?;
    let version = tool::probe(ToolKind::Blender, &blender.exe)?;
    let nets = mesh::nets(&before, triangles)?;
    let max = Limits::default().max_file_bytes;
    let dir = lib.root().join("work").join(new_id());
    let woven = blender::retopo(blender, &dir, &nets, max, &item.cancel, &tell(item));
    let _ = fs::remove_dir_all(&dir);
    let glb = mesh::retopo(&before, &woven?, &item.cancel)?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    let made = ModelReduced {
        before: from.model.as_ref().map_or(0, |m| m.triangles),
        after: model.triangles,
        drift: mesh::compare(&before, &glb)?,
    };
    item.cancel.check()?;
    let op = Op::ModelRetopo(ModelRetopo {
        triangles,
        version,
        made: Some(made),
    });
    let made = (&glb[..], &model, &*from.file_name);
    keep(lib, &[&from], made, op, true, item)
}

/// 면을 다시 짠 결과는 사람이 쓰기로 한 뒤에만 다음 처리에 쓴다.
pub(crate) fn reviewed(r: &Revision) -> Result<()> {
    use RevisionState::{Approved, Superseded};
    let waits = matches!(first_op(r), Some(Op::ModelRetopo(_)))
        && !matches!(r.state, Approved | Superseded);
    if !waits {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::InvalidInput)
        .with_detail("면을 다시 짠 모델은 모양을 살펴보고 쓰기로 한 뒤에 다음 일을 할 수 있습니다"))
}

/// GLB의 겉면을 텍스처 한 장에 펼쳐(UV) 새 리비전으로 만든다.
pub fn unwrap(lib: &Library, revision_id: &str, item: &Item) -> Result<String> {
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let (glb, made) = mesh::unwrap(&lib.read_blob(&from.hash)?, &item.cancel)?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    item.cancel.check()?;
    let op = Op::ModelUnwrap(ModelUnwrap { made: Some(made) });
    let made = (&glb[..], &model, &*from.file_name);
    keep(lib, &[&from], made, op, true, item)
}

/// 텍스처를 만들 때 쓰는 것.
struct Look {
    /// 색과 굴곡을 가져올 모델.
    from: Revision,
    /// 그 뒤에 붙인 물건. 붙인 차례대로다.
    worn: Vec<(Revision, ModelAttach)>,
    /// 구울 모델.
    to: Revision,
}

/// 면을 줄이거나 다시 짜거나 펼치거나 동작을 입혀도 메시의 차례는 그대로고, 붙인 물건은 맨 뒤에 놓인다. 그래서 그 앞의
/// 것에서 색을 가져온다.
fn look_of(c: &Connection, revision_id: &str) -> Result<Look> {
    let mut to = revision::get(c, revision_id)?;
    // 다시 구울 때는 굽기 전의 모델에서 한다. 그래서 모양은 같은 리비전으로 남는다.
    if let (Some(Op::ModelTexture(_)), Some(id)) = (first_op(&to), &to.parent_id) {
        to = revision::get(c, id)?;
    }
    let (mut from, mut worn) = (to.clone(), vec![]);
    while let (Some(op), Some(id)) = (first_op(&from), &from.parent_id) {
        match op {
            Op::ModelReduce(_) | Op::ModelRetopo(_) | Op::ModelUnwrap(_) | Op::ModelMotion(_) => {}
            Op::ModelAttach(op) => worn.push((revision::get(c, &op.item)?, op.clone())),
            _ => break,
        }
        from = revision::get(c, id)?;
    }
    worn.reverse();
    Ok(Look { from, worn, to })
}

/// 원래 모델의 색과 굴곡을 가로세로 `side`인 텍스처 한 벌로 구워 새 리비전으로 만든다. 펼치지 않았으면 먼저 펼친다.
pub fn texture(lib: &Library, revision_id: &str, side: u32, item: &Item) -> Result<String> {
    let Look { from, worn, mut to } = lib.read(|c| look_of(c, revision_id))?;
    if !lib.read(|c| laid(c, &to))? {
        let all = lib.read(|c| revision::list(c, &to.asset_id))?;
        let mut all = all.into_iter();
        let same = all.find(|r| {
            r.parent_id.as_ref() == Some(&to.id) && matches!(first_op(r), Some(Op::ModelUnwrap(_)))
        });
        to = match same {
            Some(r) => r,
            None => {
                let first = Item {
                    more: true,
                    ..item.clone()
                };
                let id = unwrap(lib, &to.id, &first)?;
                lib.read(|c| revision::get(c, &id))?
            }
        };
    }
    let (glb, mut source) = (lib.read_blob(&to.hash)?, lib.read_blob(&from.hash)?);
    for (thing, op) in &worn {
        item.cancel.check()?;
        source = mesh::attach(&source, &lib.read_blob(&thing.hash)?, op)?.0;
    }
    let (glb, made) = mesh::texture(&glb, &source, side, &item.cancel)?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    item.cancel.check()?;
    let op = Op::ModelTexture(ModelTexture {
        side,
        made: Some(made),
    });
    let made = (&glb[..], &model, &*to.file_name);
    keep(lib, &[&to, &from], made, op, true, item)
}

/// 물건을 붙이지 않았고 앱이 펼친 모델인가.
fn laid(c: &Connection, r: &Revision) -> Result<bool> {
    match (first_op(r), &r.parent_id) {
        (Some(Op::ModelUnwrap(_) | Op::ModelTexture(_)), _) => Ok(true),
        (Some(Op::ModelReduce(_) | Op::ModelMotion(_)), Some(id)) => {
            laid(c, &revision::get(c, id)?)
        }
        _ => Ok(false),
    }
}

/// 텍스처를 굽는 데 쓰는 메모리. 색을 가져올 모델까지 함께 펴 놓는다.
pub fn texture_need(lib: &Library, revision_id: &str, side: u32) -> Amounts {
    let look = lib.read(|c| look_of(c, revision_id));
    let size = look.map_or(0, |look| {
        let worn = look.worn.iter().map(|(thing, _)| thing.size).sum::<u64>();
        look.from.size + worn + look.to.size
    });
    Amounts::memory((128 << 20) + size * 16 + u64::from(side).pow(2) * 64)
}

/// 다른 파일의 `clip`번째 동작을 GLB의 뼈대에 입혀 새 리비전으로 만든다.
pub fn dress(
    lib: &Library,
    revision_id: &str,
    motion_id: &str,
    clip: u32,
    item: &Item,
) -> Result<String> {
    let (from, motion, title) = lib.read(|c| {
        let motion = revision::get(c, motion_id)?;
        let title = asset::label(c, &motion.asset_id)?.0;
        Ok((revision::get(c, revision_id)?, motion, title))
    })?;
    let clips = |r: &Revision| r.model.clone().map(|m| m.clips).unwrap_or_default();
    let own = clips(&motion)
        .get(clip as usize)
        .map(|c| c.name.clone())
        .ok_or(ErrorCode::NoAnimation)?;
    let name = free_name(&clips(&from), motion_name(&own, &title));
    let bytes = lib.read_blob(&motion.hash)?;
    let glb = lib.read_blob(&from.hash)?;
    let glb = mesh::wear(&glb, (&motion.format, &bytes), clip, &name, &item.cancel)?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    item.cancel.check()?;
    let op = Op::ModelMotion(ModelMotion { clip, name });
    let made = (&glb[..], &model, &*from.file_name);
    keep(lib, &[&from, &motion], made, op, true, item)
}

/// `to.item`의 물건을 GLB의 몸에 붙여 새 리비전으로 만든다.
pub fn attach(lib: &Library, revision_id: &str, to: &ModelAttach, item: &Item) -> Result<String> {
    let (from, thing) =
        lib.read(|c| Ok((revision::get(c, revision_id)?, revision::get(c, &to.item)?)))?;
    let (body, bytes) = (lib.read_blob(&from.hash)?, lib.read_blob(&thing.hash)?);
    let (glb, made) = mesh::attach(&body, &bytes, to)?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    item.cancel.check()?;
    let op = Op::ModelAttach(ModelAttach {
        made: Some(made),
        ..to.clone()
    });
    let made = (&glb[..], &model, &*from.file_name);
    keep(lib, &[&from, &thing], made, op, true, item)
}

/// 파일을 만든 프로그램이 늘 똑같이 붙이는 이름은 쓸모가 없어, 에셋의 이름을 쓴다.
pub(crate) fn motion_name<'a>(own: &'a str, title: &'a str) -> &'a str {
    let same = own.trim().is_empty() || own.contains("mixamo.com") || own.starts_with("Take 0");
    if same { title } else { own }
}

/// 이미 있는 이름이면 번호를 붙인다.
fn free_name(clips: &[Clip], name: &str) -> String {
    let numbered = (2..).map(|n| format!("{name} {n}"));
    let mut all = std::iter::once(name.to_owned()).chain(numbered);
    all.find(|n| clips.iter().all(|c| c.name != *n))
        .unwrap_or_default()
}

/// 만든 GLB를 `inputs` 첫째의 새 리비전으로 넣는다. `beside`면 함께 보관한 파일도 이어받는다.
fn keep(
    lib: &Library,
    inputs: &[&Revision],
    (glb, model, file_name): (&[u8], &ModelInfo, &str),
    op: Op,
    beside: bool,
    item: &Item,
) -> Result<String> {
    let name = match op {
        Op::ModelReduce(_) => "reduce",
        Op::ModelRetopo(_) => "retopo",
        Op::ModelUnwrap(_) => "unwrap",
        Op::ModelTexture(_) => "texture",
        Op::ModelMotion(_) => "motion",
        Op::ModelAttach(_) => "attach",
        _ => "normalize",
    };
    let recipe = Recipe::single(name, op, None);
    let (from, ids) = (inputs[0], inputs.iter().map(|r| &*r.id).collect::<Vec<_>>());
    // 모델은 화면을 열 때와 승인할 때 검사한다.
    let sources = [Source::Bytes(glb)];
    store(
        lib,
        (&sources, &["glb"]),
        &media(model),
        &[],
        item,
        |tx, files, node_run_id| {
            let new = revision::NewDerived {
                asset_id: &from.asset_id,
                parent_id: Some(&from.id),
                inputs: &ids,
                recipe: &recipe,
                node_run_id,
                file_name,
                hash: &files[0].hash,
                sheet: None,
                mask: None,
            };
            let id = revision::insert_derived(tx, &new)?;
            if beside {
                revision::share_sidecars(tx, &from.id, &id)?;
            }
            Ok(id)
        },
    )
}

/// 모델을 맞춘 처리. 맞춘 뒤에 면을 줄이거나, 다시 짜거나, UV를 펼치거나, 텍스처를 굽거나, 동작을 입히거나, 물건을 붙였으면 거슬러 올라가 찾는다.
fn fit_of(c: &Connection, r: &Revision) -> Result<Option<ModelNormalize>> {
    let mut at = r.clone();
    loop {
        match (first_op(&at), &at.parent_id) {
            (Some(Op::ModelNormalize(made)), _) => return Ok(Some(made.clone())),
            (
                Some(
                    Op::ModelReduce(_)
                    | Op::ModelRetopo(_)
                    | Op::ModelUnwrap(_)
                    | Op::ModelTexture(_)
                    | Op::ModelMotion(_)
                    | Op::ModelAttach(_),
                ),
                Some(id),
            ) => {
                at = revision::get(c, id)?;
            }
            _ => return Ok(None),
        }
    }
}

fn first_op(r: &Revision) -> Option<&Op> {
    Some(&r.recipe.as_ref()?.nodes.first()?.op)
}

/// 겉면을 펼치는 데 쓰는 메모리. 작은 파일도 조각을 나누고 칠해 보는 자리가 든다.
pub fn unwrap_need(lib: &Library, revision_id: &str) -> Amounts {
    let mut need = edit_need(lib, revision_id);
    need.memory += 128 << 20;
    need
}

/// 모델을 맞추고 이어서 그린다(파이프라인 F). 맞춘 GLB도 리비전으로 남는다. 같은 모델에서 다른 동작을
/// 그릴 때나 그리다 실패해 다시 할 때는 먼저 맞춰 둔 것을 쓴다.
pub fn fit_and_render(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    fit: &ModelNormalize,
    recipe: &Recipe,
    blender: &Blender,
    item: &Item,
) -> Result<String> {
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let same = |r: &Revision| {
        // 어느 버전의 Blender로 바꿨고 무엇이 빠졌는지는 따지지 않는다.
        let made = matches!(first_op(r), Some(Op::ModelNormalize(o))
            if ModelNormalize { blender: None, lost: vec![], skipped: vec![], ..o.clone() } == *fit);
        made && r.parent_id.as_ref() == Some(&from.id)
    };
    let made = lib.read(|c| revision::list(c, &from.asset_id))?;
    let model = match made.into_iter().find(same) {
        Some(r) => r.id,
        None => {
            let first = Item {
                more: true,
                // 이 작업은 그린 장수를 알린다.
                report: None,
                ..item.clone()
            };
            let blender = (from.format != "glb").then_some(blender);
            normalize(lib, revision_id, fit, blender, &first)?
        }
    };
    let recipe = aim(lib, &model, recipe, None)?;
    render(lib, project_id, &model, &recipe, blender, item)
}

/// 그릴 동작을 `model`에서 다시 찾아 적는다. 새로 입힌 동작이면 `back`이 뒤에서 몇 번째인지다.
pub(crate) fn aim(
    lib: &Library,
    model: &str,
    recipe: &Recipe,
    back: Option<usize>,
) -> Result<Recipe> {
    let mut recipe = recipe.clone();
    if let Some(Op::ModelRender(ModelRender {
        clip: Some(clip), ..
    })) = recipe.nodes.first_mut().map(|n| &mut n.op)
    {
        let info = lib.read(|c| revision::get(c, model))?.model;
        let clips = info.map(|m| m.clips).unwrap_or_default();
        let found = match back {
            Some(back) => clips
                .len()
                .checked_sub(back + 1)
                .and_then(|at| (0..).zip(&clips).nth(at)),
            None => same_clip(&clips, clip.index, &clip.name),
        };
        let (index, found) = found.ok_or_else(|| {
            AppError::new(ErrorCode::NoAnimation).with_detail(format!(
                "GLB로 맞춘 모델에서 동작 '{}'을 찾지 못했습니다. 맞춘 모델을 열어 동작을 골라 주세요",
                clip.name
            ))
        })?;
        clip.index = index;
        clip.name = found.name.clone();
        clip.seconds = f64::from(found.duration_ms) / 1000.0;
    }
    Ok(recipe)
}

/// 형식을 바꾸면 동작의 차례가 달라지기도 해서 이름으로 찾는다. 하나뿐이면 이름이 달라도 그것이다.
fn same_clip<'a>(clips: &'a [Clip], index: u32, name: &str) -> Option<(u32, &'a Clip)> {
    let all = || (0..).zip(clips);
    all()
        .find(|(i, c)| *i == index && c.name == name)
        .or_else(|| all().find(|(_, c)| c.name == name))
        .or_else(|| all().next().filter(|_| clips.len() == 1))
}

fn through(
    lib: &Library,
    from: &Revision,
    bytes: &[u8],
    blender: &Blender,
    item: &Item,
) -> Result<Made> {
    let model = (from.file_name.clone(), bytes.to_vec());
    let max = Limits::default().max_file_bytes;
    with_files(lib, from, model, item, |dir, input, cancel| {
        blender::to_glb(blender, dir, input, max, cancel, &tell(item))
    })
}

/// Blender가 지금 하는 일을 화면에 알린다.
pub(crate) fn tell(item: &Item) -> impl Fn(blender::Progress) {
    |p| {
        if let Some(report) = &item.report {
            report(Some(p.step), p.done, p.total);
        }
    }
}

/// 모델을 규격의 방향마다 그려, 한 줄에 한 방향씩 놓은 시트를 새 에셋으로 만든다. 동작이면 줄마다 프레임을
/// 차례로 놓는다. `recipe`의 첫 처리가 그리기이고, 나머지는 그린 그림을 도트로 줄이는 처리다.
pub fn render(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    recipe: &Recipe,
    blender: &Blender,
    item: &Item,
) -> Result<String> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    let mut recipe = recipe.clone();
    let mut rest = recipe.clone();
    rest.nodes.remove(0);
    if let Some(next) = rest.nodes.first_mut() {
        next.inputs = recipe.nodes[0].inputs.clone();
    }
    let Op::ModelRender(mut spec) = recipe.nodes[0].op.clone() else {
        return Err(bad("그리는 처리로 시작하지 않습니다"));
    };
    spec.blender = Some(tool::probe(ToolKind::Blender, &blender.exe)?);

    let from = lib.read(|c| revision::get(c, revision_id))?;
    let clip = spec.clip.as_ref().map(|c| c.index);
    let glb = mesh::only_clip(&lib.read_blob(&from.hash)?, clip)?;
    // VRM도 내용은 GLB다. Blender는 이름을 보고 형식을 정한다.
    let model = (format!("{}.glb", stem(&from.file_name)), glb);
    let limits = Limits::default();
    let count = (spec.directions.len() * spec.times_s().len()) as u32;
    let tell = |made| {
        if let Some(report) = &item.report {
            report(None, made, count);
        }
    };
    let Drawn {
        views,
        moved_m,
        depth_m,
    } = with_files(lib, &from, model, item, |dir, input, cancel| {
        let max = limits.max_file_bytes;
        blender::render(blender, dir, input, &spec, max, cancel, &tell)
    })?;

    if let Some(clip) = spec.clip.as_mut().filter(|c| c.looped) {
        clip.moved_m = Some(moved_m);
    }
    spec.depth_m = depth_m.filter(|_| spec.look == RenderLook::Depth);
    recipe.nodes[0].op = Op::ModelRender(spec.clone());
    let preset_id = recipe.preset_revision_id.as_deref();
    let preset_id = preset_id.ok_or_else(|| bad("규격이 없습니다"))?;
    let preset = lib.read(|c| preset::get(c, preset_id))?.spec;
    let mut palettes = HashMap::new();
    for id in recipe.palettes() {
        palettes.insert(id.to_owned(), pipeline::load_palette(lib, id)?);
    }
    let want = (
        spec.width * spec.supersample,
        spec.height * spec.supersample,
    );
    // `Armature|walk`처럼 뼈대의 이름이 앞에 붙은 동작이 많다.
    let action = spec.clip.as_ref().map(|c| {
        let name = c.name.rsplit('|').next().unwrap_or_default();
        title(name, "동작")
    });
    let times = spec.times_s();
    let duration_ms = match times.get(1) {
        Some(step) => (step * 1000.0).round() as u32,
        None => 1000 / preset.animation.fps,
    };
    let reference = spec.look != RenderLook::Color;
    let (still, what) = match spec.look {
        RenderLook::Color => ("still", None),
        RenderLook::Clay => ("clay", Some("점토")),
        RenderLook::Depth => ("depth", Some("깊이")),
        RenderLook::Normal => ("normal", Some("표면 방향")),
    };
    let still = action.as_deref().unwrap_or(still);
    let tags: Vec<_> = (0..)
        .step_by(times.len())
        .zip(&spec.directions)
        .map(|(from, direction)| SheetTag {
            name: format!("{still}_{}", direction.as_str()),
            from,
            to: from + times.len() as u32 - 1,
            direction: TagDirection::Forward,
        })
        .collect();
    let mut frames = vec![];
    for (i, view) in views.iter().enumerate() {
        item.cancel.check()?;
        let image = decode(&view.png, &limits)?.image;
        if image.dimensions() != want {
            return Err(AppError::new(ErrorCode::ToolFailed)
                .with_detail("Blender가 만든 그림의 크기가 다릅니다"));
        }
        let tag = &tags[i / times.len()].name;
        frames.push(Frame {
            image: match reference {
                true => image,
                false => run_recipe(&rest, &image, &palettes, &item.cancel)?,
            },
            name: match times.len() {
                1 => tag.clone(),
                n => format!("{tag}_{:02}", i % n),
            },
            duration_ms,
        });
    }
    let mut findings = vec![];
    if !reference {
        let images: Vec<_> = frames.iter().map(|f| &f.image).collect();
        findings = pipeline::check_frames(lib, &images, preset_id)?;
    }
    findings.extend(clipped(&spec, &views, preset.pixel_size));
    let layout = sheet::regular(frames.len() as u32, &tags);
    let (image, meta) = atlas::pack(&frames, &tags, &layout)?;
    // 깊이와 표면 방향은 8비트로 줄이면 층이 진다.
    let exact = matches!(spec.look, RenderLook::Depth | RenderLook::Normal).then(|| {
        let pictures: Vec<_> = views.iter().map(|v| v.png.as_slice()).collect();
        atlas::exact(&pictures, &meta)
    });
    let exact = exact.transpose()?;
    let what = action.as_deref().or(what);
    let what = what.map(|a| format!("{a} ")).unwrap_or_default();
    let made = sheet::Made {
        image: &image,
        exact,
        sheet: Some(&meta),
        mask: None,
        file_name: &format!("{} {what}{}방향.png", stem(&from.file_name), tags.len()),
    };
    let from = (&[revision_id][..], &recipe);
    let category = reference.then_some(Category::Reference);
    sheet::save_as_asset(lib, project_id, category, from, &made, &findings, item)
}

/// 그림 밖으로 나간 모양. 자동으로 줄이면 캐릭터끼리 크기가 달라지므로, 얼마나 모자라는지만 알린다.
fn clipped(spec: &ModelRender, views: &[View], dot: u32) -> Option<Finding> {
    let (w, h) = (f64::from(spec.width), f64::from(spec.height));
    let over = |b: &[f64; 4]| [-b[0], -b[1], b[2] - w, b[3] - h];
    let most = views
        .iter()
        .map(|v| over(&v.bounds))
        .fold([0.0; 4], |a, b| {
            std::array::from_fn(|i| f64::max(a[i], b[i]))
        });
    // 도트 반 개보다 작으면 잘려도 보이지 않는다.
    let short = most.map(|v| if v > 0.5 { v.ceil() as u32 * dot } else { 0 });
    let said: Vec<_> = ["왼쪽", "위", "오른쪽", "아래"]
        .iter()
        .zip(short)
        .filter(|(_, n)| *n > 0)
        .map(|(side, n)| format!("{side} {n}픽셀"))
        .collect();
    // 발 자리는 그대로 두고 줄이므로, 발 자리에서 그림 끝까지에 들어갈 만큼이면 된다.
    let [x, y] = spec.anchor;
    let fits = [x, y, w - x, h - y]
        .iter()
        .zip(most)
        .map(|(room, over)| room / (room + over))
        .fold(1.0, f64::min);
    let fits = (spec.pixels_per_meter * f64::from(dot) * fits).floor();
    (!said.is_empty()).then(|| Finding {
        rule_id: "render.clipped".into(),
        rule_version: 1,
        severity: Severity::Error,
        message: format!(
            "모델이 그림 밖으로 나갑니다: {}. 규격의 자세한 설정에서 1m의 픽셀 수를 {fits} 이하로 줄여 다시 그려 주세요",
            said.join(", ")
        ),
        evidence: serde_json::json!({ "short": short }),
    })
}

/// 함께 보관한 파일까지 작업 폴더에 펼쳐 놓고 `work`에 폴더와 모델의 이름을 준다. 끝나면 지운다.
fn with_files<T>(
    lib: &Library,
    from: &Revision,
    model: (String, Vec<u8>),
    item: &Item,
    work: impl FnOnce(&Path, &str, &Cancel) -> Result<T>,
) -> Result<T> {
    let mut files = vec![model];
    for (name, hash) in lib.read(|c| revision::sidecars(c, &from.id))? {
        files.push((name, lib.read_blob(&hash)?));
    }
    for (name, bytes) in &files {
        let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
        if let Some(away) = links::on_network(&ext.to_lowercase(), bytes) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
                "다른 컴퓨터의 파일을 가리켜 열지 않았습니다: {away}"
            )));
        }
        // FBX와 OBJ에는 만든 PC의 경로가 적혀 있는 일이 많다. 그 그림은 run.py가 뺀다.
        let links = match ext.to_lowercase().as_str() {
            "gltf" => links::links("gltf", bytes),
            "glb" | "vrm" => links::links("glb", bytes),
            _ => vec![],
        };
        if let Some(out) = links.iter().find(|link| !inside(name, link)) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
                "모델이 든 폴더 밖의 파일을 가리켜 열지 않았습니다: {out}. 그림을 모델과 같은 폴더에 모아 다시 가져와 주세요"
            )));
        }
    }
    let dir = lib.root().join("work").join(new_id());
    let made = lay_out(&dir.join("in"), &files)
        .and_then(|()| work(&dir, &format!("in/{}", files[0].0), &item.cancel));
    let _ = fs::remove_dir_all(&dir);
    made
}

pub(crate) fn lay_out(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<()> {
    for (name, bytes) in files {
        let inside = |c| matches!(c, Component::Normal(_));
        if !Path::new(name).components().all(inside) {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(name));
        }
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap_or(dir))?;
        fs::write(path, bytes)?;
    }
    Ok(())
}

/// 형식을 바꾸면서 달라진 것. 정점은 형식마다 세는 법이 달라 견주지 않는다.
fn changed(from: &ModelInfo, to: &ModelInfo) -> Option<Finding> {
    let mut said = vec![];
    let mut note = |what: &str, a: u32, b: u32| {
        if a != b {
            said.push(format!("{what} {a} → {b}"));
        }
    };
    note("삼각형", from.triangles, to.triangles);
    note(
        "재질",
        from.materials.len() as u32,
        to.materials.len() as u32,
    );
    note("뼈", from.bones, to.bones);
    note("동작", from.clips.len() as u32, to.clips.len() as u32);
    // 쓰지 않는 그림은 빠지기도 하므로 모두 사라졌을 때만 알린다.
    if to.textures == 0 {
        note("그림", from.textures, 0);
    }
    let long = |m: &ModelInfo| m.clips.iter().map(|c| c.duration_ms).max().unwrap_or(0);
    if long(from).abs_diff(long(to)) > SLACK_MS {
        note("가장 긴 동작(밀리초)", long(from), long(to));
    }
    (!said.is_empty()).then(|| Finding {
        rule_id: "model.changed".into(),
        rule_version: 1,
        severity: Severity::Warn,
        message: format!("원본과 수가 다릅니다: {}", said.join(", ")),
        evidence: serde_json::json!({ "changed": said }),
    })
}

/// 원본과 함께 보관한 파일로 모양을 검사하고, 프로젝트의 규격과 대조한다. 검사하지 못하면 통과로 보지
/// 않고 오류로 남긴다.
pub fn check(lib: &Library, revision_id: &str, project_id: &str) -> Result<Vec<Finding>> {
    // 큰 모델은 파일의 열 배쯤 되는 메모리를 쓴다. 화면을 빨리 넘겨도 한 번에 하나만 검사한다.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);

    let (model, from, category, limit, fit, first) = lib.read(|c| {
        let model = revision::get(c, revision_id)?;
        let from = model.parent_id.as_ref().map(|id| revision::get(c, id));
        let from = from.transpose()?.and_then(|r| r.model);
        let limit = match project::get(c, project_id)?.preset_revision_id {
            Some(id) => preset::get(c, &id)?.spec.max_triangles,
            None => None,
        };
        // 손이나 옷까지 사람의 키로 보면 멀쩡한 것도 쓸 수 없다.
        let category = match base::kind(c, &model.asset_id)? {
            Some(BaseKind::Body) => Category::BaseMesh,
            Some(_) => Category::Prop,
            None => asset::label(c, &model.asset_id)?.1,
        };
        let fit = fit_of(c, &model)?;
        let first = match first_op(&model) {
            Some(Op::ModelTexture(_) | Op::ModelRetopo(_)) => Some(look_of(c, &model.id)?.from),
            _ => None,
        };
        Ok((model, from, category, limit, fit, first))
    })?;
    let mut found = with_beside(lib, &model, |bytes, beside| {
        mesh::validate(&model.format, bytes, beside, category, limit)
    })?
    .unwrap_or_else(|e| vec![check_failed(&e)]);
    let mut chosen = false;
    if let Some(made) = fit {
        // 뺀 뒤에 또 고친 것은 뺀 것과 견준다.
        chosen =
            !made.without.is_empty() && matches!(first_op(&model), Some(Op::ModelNormalize(_)));
        found.extend(lost(&made.lost));
        if !made.skipped.is_empty() {
            found.push(Finding {
                rule_id: "model.skipped".into(),
                rule_version: 1,
                severity: Severity::Warn,
                message: format!("그대로 옮기지 않은 것: {}", made.skipped.join(", ")),
                evidence: serde_json::json!({ "skipped": made.skipped }),
            });
        }
    }
    // 일부러 물체를 빼거나 붙였으면 수가 다른 것이 당연하다.
    let attached = matches!(first_op(&model), Some(Op::ModelAttach(_)));
    let mut both = from
        .zip(model.model.clone())
        .filter(|_| !chosen && !attached);
    if let Some(Op::ModelReduce(op)) = first_op(&model) {
        let after = op.made.as_ref().map_or(0, |m| m.after);
        if f64::from(after) > f64::from(op.triangles) * (1.0 + mesh::NEAR) {
            found.push(Finding {
                rule_id: "model.reduce_goal".into(),
                rule_version: 1,
                severity: Severity::Warn,
                message: format!(
                    "목표는 {}개였지만 {after}개까지만 줄었습니다. 더 줄이면 모양이 깨집니다",
                    op.triangles
                ),
                evidence: serde_json::json!({ "goal": op.triangles, "made": after }),
            });
        }
        // 면은 일부러 줄였다.
        if let Some((from, to)) = &mut both {
            from.triangles = to.triangles;
        }
    }
    if let Some(Op::ModelTexture(ModelTexture { made: Some(m), .. })) = first_op(&model) {
        if m.missed > MISSED {
            found.push(Finding {
                rule_id: "model.texture_apart".into(),
                rule_version: 1,
                severity: Severity::Warn,
                message: format!(
                    "텍스처의 {:.1}%는 모양이 많이 달라진 곳이라 색이 틀릴 수 있습니다. 면을 덜 줄인 모델로 다시 만들어 보세요",
                    m.missed * 100.0
                ),
                evidence: serde_json::json!({ "missed": m.missed }),
            });
        }
        // 재질과 그림은 일부러 합쳤다.
        if let Some((from, to)) = &mut both {
            (from.materials, from.textures) = (to.materials.clone(), to.textures);
        }
    }
    if let Some(Op::ModelRetopo(ModelRetopo { made: Some(m), .. })) = first_op(&model)
        && let Some(d) = m.drift.as_ref().filter(|d| d.max > LOST)
    {
        found.push(Finding {
            rule_id: "model.retopo_apart".into(),
            rule_version: 1,
            severity: Severity::Warn,
            message: format!(
                "원래 모양에서 모델 크기의 {:.1}%만큼 벗어난 곳이 있습니다. 손가락처럼 가는 곳이 사라졌는지 보고, 그렇다면 면을 더 많이 해서 다시 짜 보세요",
                d.max * 100.0
            ),
            evidence: serde_json::json!({ "max": d.max }),
        });
    }
    if let Some(first) = first.filter(|r| r.format == "glb") {
        let names = mesh::special(&lib.read_blob(&first.hash)?)?;
        if !names.is_empty() {
            found.push(Finding {
                rule_id: "model.simpler".into(),
                rule_version: 1,
                severity: Severity::Warn,
                message: format!(
                    "특별한 재질이 단순해졌습니다: {}. 유리, 코팅, 만화풍 그늘이 원래와 다르게 보일 수 있으니 처음 모델과 견주어 보세요",
                    names.join(", ")
                ),
                evidence: serde_json::json!({ "materials": names }),
            });
        }
    }
    // 면은 새로 짰고, 맞지 않게 된 그림은 정점의 색으로 바꿨다.
    if let (Some(Op::ModelRetopo(_)), Some((from, to))) = (first_op(&model), &mut both) {
        from.triangles = to.triangles;
        (from.materials, from.textures) = (to.materials.clone(), to.textures);
    }
    // 동작은 일부러 더했다.
    if let (Some(Op::ModelMotion(_)), Some((from, to))) = (first_op(&model), &mut both) {
        from.clips = to.clips.clone();
    }
    found.extend(both.and_then(|(from, to)| changed(&from, &to)));
    Ok(found)
}

/// 잘 구부러지는지 볼 자세. GLB가 아니거나 사람 모양이 아니면 비어 있다.
pub fn stances(lib: &Library, revision_id: &str) -> Result<Vec<Stance>> {
    let r = lib.read(|c| revision::get(c, revision_id))?;
    if r.format != "glb" {
        return Ok(vec![]);
    }
    mesh::stances(&lib.read_blob(&r.hash)?)
}

/// 모델의 내용과, 함께 보관한 파일을 이름으로 찾아 주는 함수를 `work`에 준다.
fn with_beside<T>(
    lib: &Library,
    model: &Revision,
    work: impl FnOnce(&[u8], &dyn Fn(&str) -> Option<Vec<u8>>) -> T,
) -> Result<T> {
    let with = lib.read(|c| revision::sidecars(c, &model.id))?;
    let beside = |link: &str| {
        let names = with.iter().map(|(name, _)| name.as_str());
        let at = linked(&model.file_name, link, names)?;
        lib.read_blob(&with[at].1).ok()
    };
    Ok(work(&lib.read_blob(&model.hash)?, &beside))
}

/// 가져온 뒤에 앱이 더 알게 된 정보를 새로 적는다.
pub fn read_again(lib: &Library, r: &Revision) -> Result<()> {
    let info = with_beside(lib, r, |bytes, beside| {
        mesh::probe(&r.format, bytes, beside)
    })??;
    lib.write(|tx| asset::insert_media(tx, &r.hash, &media(&info)))
}

pub(crate) fn media(info: &ModelInfo) -> asset::MediaMeta {
    asset::MediaMeta {
        kind: MediaKind::Model,
        width: None,
        height: None,
        meta: serde_json::json!({ "schema_version": 1, "model": info }),
    }
}

/// BLEND 밖에 있어 뺀 그림.
fn lost(names: &[String]) -> Option<Finding> {
    let more = names.len().saturating_sub(5);
    let said = names[..names.len() - more].join(", ");
    let more = match more {
        0 => String::new(),
        n => format!(" 외 {n}개"),
    };
    (!names.is_empty()).then(|| Finding {
        rule_id: "model.pictures_lost".into(),
        rule_version: 1,
        severity: Severity::Warn,
        message: format!(
            "BLEND 파일 밖에 있어 빠진 그림: {said}{more}. Blender에서 파일 > 외부 데이터 > 팩 리소스(Pack Resources)를 누르고 저장한 뒤 다시 가져오면 함께 들어옵니다"
        ),
        evidence: serde_json::json!({ "names": names }),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::character;
    use crate::{
        bundle,
        import::import_file,
        jobs::{JobSpec, Jobs},
        license, review,
        template::tests::finish,
        testing::{Env, export_one},
    };
    use std::{path::PathBuf, sync::mpsc, time::Duration};
    use studio_core::CharacterPlan;
    use studio_core::recipe::AttachSlot;
    use studio_core::{
        Canvas, Category, ClipChoice, Decision, DecisionRequest, Direction, ImportOptions, JobItem,
        JobOutput, JobState, NodeState, Projection, RenderChoice, SourceInfo, SourceOrigin,
        StylePreset, ToolInfo, recipe::UpAxis,
    };

    use studio_storage::rusqlite::Connection;

    const KEEP: ModelNormalize = ModelNormalize {
        scale: 1.0,
        up: UpAxis::Y,
        turn: 0,
        center: true,
        blender: None,
        lost: vec![],
        skipped: vec![],
        without: vec![],
    };

    pub(crate) fn robot(name: &str) -> Vec<u8> {
        fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    pub(crate) fn blender(env: &Env) -> Blender {
        let bin = env.dir.path().join("bin");
        studio_adapters::blender::fake(&crate::testing::fake_tool(), &bin)
    }

    /// 여러 파일로 된 모델을 ZIP으로 묶어 가져온다.
    fn bring(env: &Env, files: &[(&str, &[u8])]) -> Revision {
        let zip = env.file("묶음.zip", &bundle::tests::zip(files));
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Character,
            source: Env::source(SourceOrigin::SelfMade),
            keep_unreadable: false,
            handoff: None,
        };
        let unit = bundle::scan(vec![zip]).remove(0);
        let done = import_file(&env.lib, &unit, &options, None, &Item::default()).unwrap();
        let id = done.asset_id.unwrap();
        env.lib.read(|c| revision::list(c, &id)).unwrap().remove(0)
    }

    pub(crate) fn get(env: &Env, id: &str) -> Revision {
        env.lib.read(|c| revision::get(c, id)).unwrap()
    }

    fn work_is_empty(env: &Env) -> bool {
        let work = env.lib.root().join("work");
        fs::read_dir(work).map_or(true, |d| d.count() == 0)
    }

    #[test]
    fn tc_m07_03_a_glb_is_fitted_without_blender_and_the_original_stays() {
        let env = Env::new();
        let (_, first) = env.import(
            "robot.glb",
            &robot("robot.glb"),
            Env::source(SourceOrigin::SelfMade),
        );
        let to = ModelNormalize { scale: 0.5, ..KEEP };
        let id = normalize(&env.lib, &first, &to, None, &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(
            (made.format.as_str(), made.file_name.as_str(), made.state),
            ("glb", "robot.glb", RevisionState::InReview)
        );
        assert_eq!(made.parent_id.as_ref(), Some(&first));
        assert_eq!(made.recipe.unwrap().nodes[0].op, Op::ModelNormalize(to));
        let size = made.model.unwrap().size.unwrap();
        assert!((size[1] - 0.85).abs() < 1e-3, "{size:?}");
        assert_eq!(get(&env, &first).state, RevisionState::Draft);

        // 이미 맞는 것은 똑같은 결과를 하나 더 만들지 않는다.
        let e = normalize(&env.lib, &first, &KEEP, None, &env.item()).unwrap_err();
        assert!(e.detail.unwrap().contains("이미"));

        let r = DecisionRequest {
            revision_id: id.clone(),
            project_id: env.project.clone(),
            decision: Decision::Approved,
            note: String::new(),
            waived_rules: vec![],
        };
        assert_eq!(
            review::decide(&env.lib, &r).unwrap().state,
            RevisionState::Approved
        );
    }

    #[test]
    fn tc_m10_01_other_formats_become_glb_through_blender() {
        let env = Env::new();
        let from = bring(
            &env,
            &[
                ("가/robot.fbx", &robot("robot.fbx")),
                ("가/robot.png", &robot("robot.png")),
            ],
        );
        let blender = blender(&env);
        let id = normalize(&env.lib, &from.id, &KEEP, Some(&blender), &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(
            (made.format.as_str(), &*made.file_name),
            ("glb", "robot.glb")
        );
        let Op::ModelNormalize(op) = &made.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        assert_eq!(op.blender.as_deref(), Some("5.2.6 LTS"));
        assert_eq!(check(&env.lib, &id, &env.project).unwrap(), []);
        assert!(work_is_empty(&env));
    }

    #[test]
    fn what_blender_lost_is_reported() {
        let env = Env::new();
        // 시험용 프로그램은 언제나 뼈와 동작이 있는 로봇을 준다.
        let from = bring(&env, &[("robot.obj", &robot("robot.obj"))]);
        let id = normalize(&env.lib, &from.id, &KEEP, Some(&blender(&env)), &env.item()).unwrap();
        let found = check(&env.lib, &id, &env.project).unwrap();
        let found = found.iter().find(|f| f.rule_id == "model.changed").unwrap();
        assert_eq!(found.severity, Severity::Warn);
        assert!(found.message.contains("뼈 0 → 2"), "{}", found.message);
        assert!(!found.message.contains("삼각형"), "{}", found.message);
    }

    #[test]
    fn an_object_nobody_needs_is_dropped() {
        let env = Env::new();
        let source = Env::source(SourceOrigin::SelfMade);
        let (_, first) = env.import("robot.glb", &robot("robot.glb"), source);
        // BLEND에서 옮길 때 빠진 것이 있던 모델이다.
        let to = ModelNormalize {
            scale: 0.5,
            lost: vec!["피부.png".into()],
            skipped: vec!["높이 그림 2개".into()],
            ..KEEP
        };
        let made = normalize(&env.lib, &first, &to, None, &env.item()).unwrap();
        let to = ModelNormalize {
            center: false,
            without: vec![4],
            ..KEEP
        };
        let id = normalize(&env.lib, &made, &to, None, &env.item()).unwrap();
        let now = get(&env, &id);
        assert_eq!(now.parent_id, Some(made.clone()));
        let info = now.model.unwrap();
        assert_eq!((info.meshes, info.bones, info.clips.len()), (1, 2, 2));
        assert_eq!(get(&env, &made).model.unwrap().meshes, 2);
        let Op::ModelNormalize(op) = &now.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        assert_eq!(op.without, [4]);
        // 일부러 뺀 것은 알리지 않지만, 앞에서 빠진 것은 여전히 빠져 있다.
        let found = check(&env.lib, &id, &env.project).unwrap();
        let mut rules: Vec<_> = found.iter().map(|f| f.rule_id.as_str()).collect();
        rules.sort_unstable();
        assert_eq!(rules, ["model.pictures_lost", "model.skipped"]);
    }

    #[test]
    fn objects_are_dropped_only_from_a_glb() {
        // 화면에서 고른 차례는 GLB의 것이라, 다른 형식에서 바꾸면 엉뚱한 것이 빠진다.
        let env = Env::new();
        let from = bring(&env, &[("robot.obj", &robot("robot.obj"))]);
        let to = ModelNormalize {
            without: vec![4],
            ..KEEP
        };
        let e = normalize(&env.lib, &from.id, &to, Some(&blender(&env)), &env.item());
        assert_eq!(e.unwrap_err().code, ErrorCode::InvalidInput);
    }

    fn ball(env: &Env) -> Revision {
        let source = Env::source(SourceOrigin::SelfMade);
        get(env, &env.import("ball.glb", &robot("ball.glb"), source).1)
    }

    #[test]
    fn tc_m07_10_a_lighter_model_is_kept_with_its_report() {
        let env = Env::new();
        let first = ball(&env);
        let before = first.model.as_ref().unwrap().triangles;
        let goal = before / 4;
        let id = reduce(&env.lib, &first.id, goal, &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(
            (made.format.as_str(), made.file_name.as_str(), made.state),
            ("glb", "ball.glb", RevisionState::InReview)
        );
        assert_eq!(made.parent_id.as_ref(), Some(&first.id));
        let after = made.model.as_ref().unwrap().triangles;
        assert!(f64::from(after.abs_diff(goal)) <= f64::from(goal) * 0.05);
        let Op::ModelReduce(op) = &made.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        let report = op.made.as_ref().unwrap();
        assert_eq!(
            (op.triangles, report.before, report.after),
            (goal, before, after)
        );
        let drift = report.drift.as_ref().unwrap();
        assert!(0.0 < drift.mean && drift.mean < drift.max && drift.max < 0.02);
        assert!((0.9..1.0).contains(&drift.outline), "{drift:?}");
        // 새 결함이 없고, 삼각형이 준 것은 일부러 한 일이라 알리지 않는다.
        let rules = |id| {
            let found = check(&env.lib, id, &env.project).unwrap();
            found.into_iter().map(|f| f.rule_id).collect::<Vec<_>>()
        };
        let old = rules(&first.id);
        assert!(rules(&id).iter().all(|r| old.contains(r)), "{old:?}");
        assert_eq!(get(&env, &first.id).state, RevisionState::Draft);
    }

    fn decide(env: &Env, id: &str, decision: Decision) {
        let request = DecisionRequest {
            revision_id: id.into(),
            project_id: env.project.clone(),
            decision,
            note: "공이라 떠 있습니다".into(),
            waived_rules: vec!["mesh.axis".into()],
        };
        review::decide(&env.lib, &request).unwrap();
    }

    #[test]
    fn tc_m07_05_a_rewoven_model_waits_for_a_person() {
        let env = Env::new();
        let first = ball(&env);
        let Blender { exe, script } = blender(&env);
        let tool = || ToolInfo {
            kind: ToolKind::Blender,
            path: Some(exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let spec = JobSpec::retopo(&env.lib, &env.project, &first.id, 600, tool(), &script);
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        jobs.submit(&spec.unwrap()).unwrap();
        while rx.recv_timeout(Duration::from_secs(30)).unwrap().state == JobState::Running {}
        let all = env
            .lib
            .read(|c| revision::list(c, &first.asset_id))
            .unwrap();
        let made = all.into_iter().find(|r| r.id != first.id).unwrap();
        assert_eq!(made.state, RevisionState::InReview);
        assert_eq!(made.parent_id.as_ref(), Some(&first.id));
        let Some(Op::ModelRetopo(op)) = first_op(&made) else {
            panic!("다른 처리다");
        };
        assert_eq!((op.triangles, &*op.version), (600, "5.2.6 LTS"));
        assert!(op.made.as_ref().unwrap().drift.is_some());
        let found = check(&env.lib, &made.id, &env.project).unwrap();
        assert!(
            found.iter().all(|f| f.rule_id != "model.changed"),
            "{found:?}"
        );
        assert!(work_is_empty(&env));

        // 살펴보고 쓰기로 하기 전에는 어떤 일도 이어서 하지 못한다.
        let (lib, project) = (&env.lib, &*env.project);
        let id = &*made.id;
        let to = |item: &str| ModelAttach {
            item: item.into(),
            name: String::new(),
            slot: AttachSlot::Head,
            nudge_m: [0.0; 3],
            turn_deg: [0.0; 3],
            size: 1.0,
            hide: false,
            made: None,
        };
        let source = Env::source(SourceOrigin::SelfMade);
        let other = env.import("robot.glb", &robot("robot.glb"), source).1;
        let next = || {
            let plan = CharacterPlan {
                part: Some(2),
                ..Default::default()
            };
            let choice = RenderChoice {
                clip: None,
                fit: Some(KEEP),
                look: RenderLook::Clay,
            };
            [
                (
                    "맞추기",
                    JobSpec::model(lib, project, id, KEEP, tool, &script),
                ),
                ("줄이기", JobSpec::reduce(lib, project, id, vec![100])),
                (
                    "다시 짜기",
                    JobSpec::retopo(lib, project, id, 600, tool(), &script),
                ),
                ("펼치기", JobSpec::unwrap(lib, project, id)),
                ("텍스처", JobSpec::texture(lib, project, id, 1024)),
                ("붙이기", JobSpec::attach(lib, project, &other, to(id))),
                (
                    "이어서",
                    character::from_model(lib, project, id, plan, tool, &script),
                ),
                (
                    "그리기",
                    JobSpec::render(lib, project, id, choice, tool(), &script),
                ),
            ]
        };
        let waiting = |when: &str| {
            for (what, spec) in next() {
                let why = spec.err().and_then(|e| e.detail).unwrap_or_default();
                assert!(why.contains("살펴보고"), "{when} {what}: {why}");
            }
        };
        waiting("확인 전");
        decide(&env, id, Decision::Rejected);
        waiting("쓰지 않기로 한 것");
        decide(&env, id, Decision::Approved);
        for (what, spec) in next() {
            let why = spec.err().and_then(|e| e.detail).unwrap_or_default();
            assert!(!why.contains("살펴보고"), "{what}: {why}");
        }
        // 색은 다시 짜기 전의 모델에서 가져온다.
        let made = texture(lib, id, 1024, &env.item()).unwrap();
        let Some(Op::ModelTexture(op)) = first_op(&get(&env, &made)).cloned() else {
            panic!("다른 처리다");
        };
        assert_eq!(op.made.unwrap().from, first.model.unwrap().triangles);
    }

    #[test]
    fn a_rewoven_model_tells_what_it_lost() {
        let env = Env::new();
        let first = ball(&env);
        let rule = |goal| {
            let id = retopo(&env.lib, &first.id, goal, &blender(&env), &env.item()).unwrap();
            let found = check(&env.lib, &id, &env.project).unwrap();
            let one = found
                .into_iter()
                .find(|f| f.rule_id == "model.retopo_apart");
            one.map(|f| f.severity)
        };
        assert_eq!(rule(600), None);
        // 시험용 도구는 이 수를 받으면 뒤쪽 반을 잃어버린다.
        assert_eq!(rule(501), Some(Severity::Warn));
    }

    #[test]
    fn a_special_material_that_became_simple_is_told() {
        let env = Env::new();
        let own = || Env::source(SourceOrigin::SelfMade);
        let said = |id: &str| {
            let found = check(&env.lib, id, &env.project).unwrap();
            let one = found.into_iter().find(|f| f.rule_id == "model.simpler");
            one.map(|f| (f.severity, f.message))
        };
        let bake = |id: &str| texture(&env.lib, id, 1024, &env.item()).unwrap();
        // 어디서나 똑같은 유리는 그대로 남는다.
        let glass = |more: serde_json::Value| {
            rewritten(&robot("robot.glb"), |json| {
                json["extensionsUsed"] = serde_json::json!(["KHR_materials_transmission"]);
                json["materials"][0]["name"] = "창문".into();
                json["materials"][0]["extensions"] =
                    serde_json::json!({ "KHR_materials_transmission": more });
            })
        };
        let even = glass(serde_json::json!({ "transmissionFactor": 1 }));
        let even = env.import("even.glb", &even, own()).1;
        assert_eq!(said(&bake(&even)), None);

        // 자리마다 다른 유리는 그림을 잃는다.
        let map =
            serde_json::json!({ "transmissionFactor": 1, "transmissionTexture": { "index": 0 } });
        let map = env.import("map.glb", &glass(map), own()).1;
        assert_eq!(said(&map), None);
        let light = reduce(&env.lib, &map, 12, &env.item()).unwrap();
        assert_eq!(said(&light), None);
        for id in [bake(&map), bake(&light)] {
            let (severity, message) = said(&id).unwrap();
            assert_eq!(severity, Severity::Warn);
            assert!(message.contains("창문"), "{message}");
        }
        let toon = rewritten(&robot("ball.glb"), |json| {
            json["materials"] = serde_json::json!([
                { "name": "피부", "extensions": { "VRMC_materials_mtoon": {} } }
            ]);
            json["meshes"][0]["primitives"][0]["material"] = 0.into();
        });
        let toon = env.import("toon.glb", &toon, own()).1;
        let woven = retopo(&env.lib, &toon, 600, &blender(&env), &env.item()).unwrap();
        assert!(said(&woven).is_some());
    }

    #[test]
    fn a_model_that_could_not_be_rewoven_leaves_nothing() {
        let env = Env::new();
        let first = ball(&env);
        let e = retopo(&env.lib, &first.id, 499, &blender(&env), &env.item()).unwrap_err();
        assert!(e.detail.unwrap().contains("다시 짜지 못했습니다"));
        let all = env
            .lib
            .read(|c| revision::list(c, &first.asset_id))
            .unwrap();
        assert_eq!(all.len(), 1);
        assert!(work_is_empty(&env));
    }

    #[test]
    fn tc_m08_03_a_model_is_laid_out_through_a_job() {
        let env = Env::new();
        let first = ball(&env);
        let spec = JobSpec::unwrap(&env.lib, &env.project, &first.id).unwrap();
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        jobs.submit(&spec).unwrap();
        while rx.recv_timeout(Duration::from_secs(30)).unwrap().state == JobState::Running {}
        let all = env
            .lib
            .read(|c| revision::list(c, &first.asset_id))
            .unwrap();
        let id = all
            .iter()
            .find(|r| r.parent_id.is_some())
            .unwrap()
            .id
            .clone();
        let made = get(&env, &id);
        assert_eq!(made.parent_id.as_ref(), Some(&first.id));
        let Some(Op::ModelUnwrap(op)) = first_op(&made) else {
            panic!("다른 처리다");
        };
        let laid = op.made.as_ref().unwrap();
        assert!(laid.pieces > 1 && laid.overlap <= 0.0005, "{laid:?}");
        // 새로 생긴 알림은 펼친 결과를 적은 것뿐이다.
        let rules = |id| {
            let found = check(&env.lib, id, &env.project).unwrap();
            found.into_iter().map(|f| f.rule_id).collect::<Vec<_>>()
        };
        let old = rules(&first.id);
        let new: Vec<_> = rules(&id)
            .into_iter()
            .filter(|r| !old.contains(r))
            .collect();
        assert_eq!(new, ["mesh.uv_layout"]);
        // 다시 맞출 때도 펼치기 전으로 돌아가지 않고, 맞춘 것이 무엇인지 거슬러 찾는다.
        let fitted = normalize(&env.lib, &first.id, &KEEP, None, &env.item()).unwrap();
        let laid = unwrap(&env.lib, &fitted, &env.item()).unwrap();
        let laid = get(&env, &laid);
        let fit = env.lib.read(|c| fit_of(c, &laid)).unwrap();
        assert_eq!(fit, Some(KEEP));

        let source = Env::source(SourceOrigin::SelfMade);
        let other = env.import("robot.fbx", &robot("robot.fbx"), source).1;
        let e = JobSpec::unwrap(&env.lib, &env.project, &other).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    /// 텍스처만 다시 만들어도 모양은 같은 리비전이고, 둘은 따로 남는다(AC-32).
    #[test]
    fn tc_m08_05_textures_are_made_again_without_touching_the_shape() {
        let env = Env::new();
        let source = Env::source(SourceOrigin::SelfMade);
        let first = env.import("person.glb", &robot("person.glb"), source).1;
        let half = get(&env, &first).model.unwrap().triangles / 2;
        let light = reduce(&env.lib, &first, half, &env.item()).unwrap();
        let before = env.count("revision");
        let make = |id: &str, side| {
            let spec = JobSpec::texture(&env.lib, &env.project, id, side).unwrap();
            let (state, _, error) = finish(&env, &spec);
            assert_eq!(state, JobState::Succeeded, "{error:?}");
            let all = env.lib.read(|c| {
                let asset = revision::get(c, &first)?.asset_id;
                revision::list(c, &asset)
            });
            let mut all = all.unwrap();
            all.sort_by(|a, b| a.id.cmp(&b.id));
            all.pop().unwrap()
        };
        let one = make(&light, 1024);
        // 펼친 모델과 텍스처를 입힌 모델이 남는다.
        assert_eq!(env.count("revision"), before + 2);
        let shape = one.parent_id.clone().unwrap();
        let laid = get(&env, &shape);
        assert_eq!(laid.parent_id.as_ref(), Some(&light));
        assert!(matches!(first_op(&laid), Some(Op::ModelUnwrap(_))));
        let Some(Op::ModelTexture(op)) = first_op(&one) else {
            panic!("다른 처리다");
        };
        let whole = get(&env, &first).model.unwrap().triangles;
        assert_eq!((op.side, op.made.as_ref().unwrap().from), (1024, whole));

        let two = make(&one.id, 2048);
        assert_eq!(two.parent_id.as_ref(), Some(&shape));
        assert_ne!(two.hash, one.hash);
        assert_eq!(get(&env, &shape), laid);
        // 처음 모델에서 다시 해도 펼쳐 둔 것을 쓴다.
        assert_eq!(make(&light, 1024).hash, one.hash);
        assert_eq!(env.count("revision"), before + 4);

        // 재질을 합친 것은 알리지 않는다.
        let found = check(&env.lib, &one.id, &env.project).unwrap();
        assert!(
            found.iter().all(|f| f.severity != Severity::Error),
            "{found:?}"
        );
        assert!(
            found.iter().all(|f| f.rule_id != "model.changed"),
            "{found:?}"
        );

        let bad = |id: &str, side| {
            let e = JobSpec::texture(&env.lib, &env.project, id, side);
            e.unwrap_err().code
        };
        assert_eq!(bad(&first, 999), ErrorCode::InvalidInput);
        let source = Env::source(SourceOrigin::SelfMade);
        let other = env.import("robot.fbx", &robot("robot.fbx"), source).1;
        assert_eq!(bad(&other, 1024), ErrorCode::InvalidInput);
    }

    #[test]
    fn what_was_lost_before_is_still_told_after_reducing() {
        let env = Env::new();
        let to = ModelNormalize {
            scale: 0.5,
            lost: vec!["피부.png".into()],
            skipped: vec!["높이 그림 2개".into()],
            ..KEEP
        };
        // 시험에서만 `lost`를 미리 적는다. 맞추면 앞의 것이 이어진다.
        let made = normalize(&env.lib, &ball(&env).id, &to, None, &env.item()).unwrap();
        let light = reduce(&env.lib, &made, 200, &env.item()).unwrap();
        let again = ModelNormalize { scale: 3.0, ..KEEP };
        let again = normalize(&env.lib, &light, &again, None, &env.item()).unwrap();
        for id in [light, again] {
            let found = check(&env.lib, &id, &env.project).unwrap();
            let rules: Vec<_> = found.iter().map(|f| f.rule_id.as_str()).collect();
            assert!(rules.contains(&"model.pictures_lost"), "{rules:?}");
            assert!(rules.contains(&"model.skipped"), "{rules:?}");
            assert!(!rules.contains(&"model.changed"), "{rules:?}");
        }
    }

    #[test]
    fn tc_m09_02_a_motion_is_put_on_a_body() {
        let env = Env::new();
        let own = || Env::source(SourceOrigin::SelfMade);
        let body = env.import("person.glb", &robot("person.glb"), own()).1;
        let unknown = Env::source(SourceOrigin::Unknown);
        let walk = env.import("Walking.fbx", &robot("motion.fbx"), unknown).1;
        let two = env.import("robot.glb", &robot("robot.glb"), own()).1;

        let id = dress(&env.lib, &body, &walk, 0, &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(made.parent_id.as_ref(), Some(&body));
        assert_eq!((&*made.format, &*made.file_name), ("glb", "person.glb"));
        let clips = |id: &str| -> Vec<_> {
            let clips = get(&env, id).model.unwrap().clips.into_iter();
            clips.map(|c| (c.name, c.duration_ms)).collect()
        };
        // Mixamo의 동작은 이름이 모두 mixamo.com이다.
        assert_eq!(clips(&id), [("Walking".to_owned(), 1000)]);
        assert_eq!(
            made.recipe.unwrap().nodes[0].op,
            Op::ModelMotion(ModelMotion {
                clip: 0,
                name: "Walking".into()
            })
        );
        // 동작의 출처도 따라온다. 몸만 직접 만들었다고 마음대로 쓸 수 있는 것이 아니다.
        let unclear = |id: &str| {
            let rights = crate::license::rights(&env.lib, id).unwrap();
            let names = rights.problems.into_iter().map(|p| p.asset_name);
            names.collect::<Vec<_>>()
        };
        assert!(!unclear(&body).contains(&"Walking".into()));
        assert!(unclear(&id).contains(&"Walking".into()));

        let again = dress(&env.lib, &id, &walk, 0, &env.item()).unwrap();
        let more = dress(&env.lib, &again, &walk, 1, &env.item()).unwrap();
        let names: Vec<_> = clips(&more).into_iter().map(|c| c.0).collect();
        assert_eq!(names, ["Walking", "Walking 2", "jump"]);
        // 일부러 더한 것이라 원본과 다르다고 알리지 않는다.
        let found = check(&env.lib, &more, &env.project).unwrap();
        assert!(
            found.iter().all(|f| f.rule_id != "model.changed"),
            "{found:?}"
        );

        // 고를 수 있는 동작은 뼈대와 동작이 모두 있는 것이다.
        let motions = env.lib.read(|c| asset::motions(c, &env.project)).unwrap();
        let mut all: Vec<_> = motions.iter().map(|m| (&*m.name, m.clips.len())).collect();
        all.sort_unstable();
        assert_eq!(all, [("Walking", 2), ("person", 3), ("robot", 2)]);
        assert!(motions.iter().any(|m| m.revision_id == more));

        let spec = |body: &str, motion: &str, clip| {
            JobSpec::motion(&env.lib, &env.project, body, motion, clip)
        };
        assert!(spec(&body, &walk, 1).is_ok());
        assert_eq!(
            spec(&body, &walk, 2).unwrap_err().code,
            ErrorCode::NoAnimation
        );
        let e = spec(&walk, &walk, 0).unwrap_err();
        assert!(e.detail.unwrap().contains("GLB로 바꾼 뒤"));
        // 사람이 아닌 뼈대에는 입힐 수 없다.
        let e = dress(&env.lib, &two, &walk, 0, &env.item()).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    #[test]
    fn tc_m07_08_a_thing_is_put_on_and_its_place_is_kept() {
        let env = Env::new();
        let own = || Env::source(SourceOrigin::SelfMade);
        let body = env.import("person.glb", &robot("person.glb"), own()).1;
        let unknown = Env::source(SourceOrigin::Unknown);
        let hat = env.import("hat.glb", &robot("hat.glb"), unknown).1;
        let to = |revision: &str, thing: &str| {
            let to = ModelAttach {
                item: thing.into(),
                name: "화면에서 온 이름".into(),
                slot: AttachSlot::Head,
                nudge_m: [0.0, 0.01, 0.0],
                turn_deg: [0.0; 3],
                size: 1.0,
                hide: false,
                made: None,
            };
            JobSpec::attach(&env.lib, &env.project, revision, to)
        };
        let JobSpec::Attach { to: op, .. } = to(&body, &hat).unwrap() else {
            panic!("붙이는 작업이 아님");
        };
        let id = attach(&env.lib, &body, &op, &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(made.parent_id.as_ref(), Some(&body));
        assert_eq!((&*made.format, &*made.file_name), ("glb", "person.glb"));
        let Op::ModelAttach(op) = &made.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리로 남음");
        };
        // 이름은 화면이 아니라 에셋의 것이다.
        assert_eq!((&*op.name, &op.item), ("hat", &hat));
        let place = op.made.as_ref().unwrap();
        assert_eq!(place.bone.as_deref(), Some("Head"));
        assert!((place.translation[1] - 0.14).abs() < 1e-3, "{place:?}");

        // 모자의 출처도 따라온다.
        let rights = crate::license::rights(&env.lib, &id).unwrap();
        assert!(rights.problems.iter().any(|p| p.asset_name == "hat"));
        // 여러 자세로 본 결과가 나오고, 일부러 더한 것이라 원본과 다르다고 하지 않는다.
        let found = check(&env.lib, &id, &env.project).unwrap();
        let rules: Vec<_> = found.iter().map(|f| &*f.rule_id).collect();
        assert!(rules.iter().any(|r| r.starts_with("attach.")), "{rules:?}");
        assert!(!rules.contains(&"model.changed"), "{rules:?}");

        let why = |e: AppError| e.detail.unwrap_or_default();
        let fbx = env.import("Walking.fbx", &robot("motion.fbx"), own()).1;
        assert!(why(to(&body, &fbx).unwrap_err()).contains("GLB"));
        assert!(why(to(&fbx, &hat).unwrap_err()).contains("GLB"));
        assert!(why(to(&body, &body).unwrap_err()).contains("자신"));
    }

    #[test]
    fn a_thing_put_on_later_does_not_hide_the_first_look() {
        let env = Env::new();
        let own = || Env::source(SourceOrigin::SelfMade);
        let body = env.import("person.glb", &robot("person.glb"), own()).1;
        let hat = env.import("hat.glb", &robot("hat.glb"), own()).1;
        let faces = |id: &str| get(&env, id).model.unwrap().triangles;
        let whole = faces(&body);
        let light = |id: &str| reduce(&env.lib, id, faces(id) / 2, &env.item()).unwrap();
        let wear = |id: &str| {
            let to = ModelAttach {
                item: hat.clone(),
                name: "hat".into(),
                slot: AttachSlot::Head,
                nudge_m: [0.0; 3],
                turn_deg: [0.0; 3],
                size: 1.0,
                hide: false,
                made: None,
            };
            attach(&env.lib, id, &to, &env.item()).unwrap()
        };
        // 줄이고, 붙이고, 또 줄이고, 하나 더 붙인다.
        let last = wear(&light(&wear(&light(&body))));
        let made = texture(&env.lib, &last, 1024, &env.item()).unwrap();
        let Some(Op::ModelTexture(op)) = first_op(&get(&env, &made)).cloned() else {
            panic!("다른 처리다");
        };
        // 색은 줄이기 전의 몸과 모자에서 온다.
        assert_eq!(op.made.unwrap().from, whole + faces(&hat) * 2);
        // 모양은 붙인 것 그대로다.
        assert_eq!(faces(&made), faces(&last));
    }

    #[test]
    fn a_goal_that_was_not_met_is_told() {
        let env = Env::new();
        let first = ball(&env);
        // 물체 하나에 네 개는 남긴다.
        let id = reduce(&env.lib, &first.id, 1, &env.item()).unwrap();
        let found = check(&env.lib, &id, &env.project).unwrap();
        let short = found.iter().find(|f| f.rule_id == "model.reduce_goal");
        assert_eq!(short.unwrap().severity, Severity::Warn);
        assert!(short.unwrap().message.contains("목표는 1개"));
    }

    #[test]
    fn several_weights_are_made_at_once() {
        let env = Env::new();
        let first = ball(&env);
        let all = first.model.as_ref().unwrap().triangles;
        let goals = vec![all / 2, all / 4, all / 10];
        let spec = |goals| JobSpec::reduce(&env.lib, &env.project, &first.id, goals);
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        jobs.submit(&spec(goals).unwrap()).unwrap();
        while rx.recv_timeout(Duration::from_secs(30)).unwrap().state == JobState::Running {}
        let made = env
            .lib
            .read(|c| revision::list(c, &first.asset_id))
            .unwrap();
        let mut left: Vec<_> = made
            .iter()
            .map(|r| r.model.as_ref().unwrap().triangles)
            .collect();
        left.sort_unstable();
        assert_eq!(left.len(), 4);
        for (now, part) in left.iter().zip([10, 4, 2, 1]) {
            assert!(now.abs_diff(all / part) * 20 <= all / part, "{left:?}");
        }

        for wrong in [vec![], vec![0], vec![all], vec![1; 9]] {
            assert_eq!(spec(wrong).unwrap_err().code, ErrorCode::InvalidInput);
        }
        let other = bring(&env, &[("robot.obj", &robot("robot.obj"))]);
        let e = JobSpec::reduce(&env.lib, &env.project, &other.id, vec![5]).unwrap_err();
        assert!(e.detail.unwrap().contains("GLB로 바꾼 뒤"));
    }

    #[test]
    fn a_model_pointing_at_another_computer_is_not_opened() {
        let env = Env::new();
        let mtl = b"newmtl a\nmap_Kd \\\\srv\\a.png\n";
        let obj = b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        let from = bring(&env, &[("a.obj", obj), ("a.mtl", mtl)]);
        let e = normalize(&env.lib, &from.id, &KEEP, Some(&blender(&env)), &env.item());
        let e = e.unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert!(e.detail.unwrap().contains(r"\\srv\a.png"));
        assert!(work_is_empty(&env));
    }

    #[test]
    fn a_model_pointing_out_of_its_folder_is_not_opened() {
        let env = Env::new();
        // 이 PC의 그림이 결과에 섞여 들어가면 결과를 나눌 때 함께 나간다.
        for link in [
            "C:/Users/me/a.png",
            "/a.png",
            "../../a.png",
            "%2e%2e/a.png",
            "file:///C:/a.png",
        ] {
            let text = String::from_utf8(robot("robot.gltf")).unwrap();
            let gltf = text.replace("robot.png", link);
            assert_ne!(gltf, text);
            let from = bring(
                &env,
                &[
                    ("a.gltf", gltf.as_bytes()),
                    ("robot.bin", &robot("robot.bin")),
                ],
            );
            let e = normalize(&env.lib, &from.id, &KEEP, Some(&blender(&env)), &env.item());
            let e = e.unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput, "{link}");
            assert!(e.detail.unwrap().contains("a.png"), "{link}");
        }
        assert!(work_is_empty(&env));
        // 폴더 안에 있어야 하는데 없는 그림은 새어 나갈 것이 없다.
        let from = bring(
            &env,
            &[
                ("a.gltf", &robot("robot.gltf")),
                ("robot.bin", &robot("robot.bin")),
            ],
        );
        normalize(&env.lib, &from.id, &KEEP, Some(&blender(&env)), &env.item()).unwrap();
    }

    #[test]
    fn a_fitted_glb_keeps_the_pictures_beside_it() {
        let env = Env::new();
        // 그림을 밖에 둔 GLB. 길이가 같아야 하므로 빈칸으로 채운다.
        let mut glb = robot("robot.glb");
        let end = 20 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let mut json: serde_json::Value = serde_json::from_slice(&glb[20..end]).unwrap();
        json["images"] = serde_json::json!([{ "uri": "색.png" }]);
        let mut text = json.to_string();
        text.push_str(&" ".repeat(end - 20 - text.len()));
        glb.splice(20..end, text.bytes());
        let from = bring(
            &env,
            &[("가/a.glb", &glb), ("가/색.png", &robot("robot.png"))],
        );
        let with = |id: &str| env.lib.read(|c| revision::sidecars(c, id)).unwrap();
        assert_eq!(with(&from.id).len(), 1);
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let id = normalize(&env.lib, &from.id, &half, None, &env.item()).unwrap();
        assert_eq!(with(&id), with(&from.id));
        let link = format!("/{id}/%EC%83%89.png");
        assert_eq!(
            crate::serve::model(&env.lib, &link).unwrap().mime,
            "image/png"
        );
    }

    #[test]
    fn blender_is_needed_only_for_what_is_not_glb() {
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, glb) = env.import("robot.glb", &robot("robot.glb"), mine());
        let (_, fbx) = env.import("robot.fbx", &robot("robot.fbx"), mine());
        let (_, picture) = env.import("검.png", &Env::picture(1), mine());
        let script = PathBuf::from("run.py");
        let gone = || ToolInfo {
            kind: ToolKind::Blender,
            path: None,
            version: None,
            problem: Some(ErrorCode::ToolMissing.into()),
        };
        let spec = |id: &str| JobSpec::model(&env.lib, &env.project, id, KEEP, gone, &script);
        assert!(spec(&glb).is_ok());
        assert_eq!(spec(&fbx).unwrap_err().code, ErrorCode::ToolMissing);
        assert_eq!(spec(&picture).unwrap_err().code, ErrorCode::InvalidInput);
    }

    /// 지금 프로젝트의 규격으로 그린 시트.
    fn draw(env: &Env, id: &str, blender: &Blender) -> Revision {
        draw_clip(env, id, None, blender)
    }

    fn draw_clip(env: &Env, id: &str, clip: Option<ClipChoice>, blender: &Blender) -> Revision {
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let spec = JobSpec::render(
            &env.lib,
            &env.project,
            id,
            RenderChoice {
                clip,
                ..Default::default()
            },
            tool,
            &blender.script,
        )
        .unwrap();
        let JobSpec::Render { recipe, .. } = spec else {
            panic!("다른 작업이다");
        };
        let made = render(&env.lib, &env.project, id, &recipe, blender, &env.item()).unwrap();
        get(env, &made)
    }

    fn found(env: &Env, r: &Revision) -> Vec<Finding> {
        env.lib.read(|c| revision::findings(c, &r.id)).unwrap()
    }

    fn change_preset(env: &Env, change: impl FnOnce(&mut StylePreset)) {
        let mut spec = env.use_preset().spec;
        change(&mut spec);
        env.lib
            .write(|tx| {
                let p = preset::save(tx, "바꾼 규격", &spec)?;
                project::set_preset(tx, &env.project, Some(&p.id))
            })
            .unwrap();
    }

    #[test]
    fn tc_m10_02_a_model_becomes_a_sheet_with_one_row_per_direction() {
        let env = Env::new();
        env.use_preset();
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        let made = draw(&env, &model, &blender(&env));
        assert_ne!(made.asset_id, asset, "모델과 따로 승인하고 내보낸다");
        assert_eq!(made.file_name, "로봇 8방향.png");
        let opened = env.lib.read(|c| asset::detail(c, &made.asset_id)).unwrap();
        assert_eq!(opened.row.name, "로봇 8방향");
        assert_eq!((made.width, made.height), (Some(128), Some(128 * 8)));
        let (frames, meta) = sheet::load(&env.lib, &made.id).unwrap();
        let names: Vec<_> = meta.unwrap().tags.into_iter().map(|t| t.name).collect();
        assert_eq!(
            (names[0].as_str(), names[2].as_str()),
            ("still_S", "still_E")
        );
        assert!(frames.iter().all(|f| f.duration_ms == 83));
        assert_eq!(found(&env, &made), []);
        assert!(work_is_empty(&env));

        // 무엇으로 어떻게 그렸는지 남는다. (TC-M10-03)
        let recipe = made.recipe.unwrap();
        let Op::ModelRender(r) = &recipe.nodes[0].op else {
            panic!("다른 처리다");
        };
        assert_eq!(r.blender.as_deref(), Some("5.2.6 LTS"));
        assert_eq!((r.elevation_deg, r.anchor), (35.264, [64.0, 116.0]));
        assert_eq!(
            (r.engine.as_str(), r.light.as_str()),
            ("eevee", "top_left_soft")
        );
    }

    #[test]
    fn a_motion_becomes_a_sheet_with_directions_down_and_frames_across() {
        let env = Env::new();
        env.use_preset();
        let mine = Env::source(SourceOrigin::SelfMade);
        // 다른 프로그램이 붙인 앞부분은 떼고, 파일 이름에 못 쓰는 글자는 뺀다.
        let model = renamed(&robot("robot.glb"), "Armature|wa/lk");
        let (_, model) = env.import("로봇.glb", &model, mine);
        let walk = |looped| Some(ClipChoice { clip: 1, looped });
        let made = draw_clip(&env, &model, walk(true), &blender(&env));
        assert_eq!(made.file_name, "로봇 wa lk 8방향.png");
        // 1.2초를 규격의 초당 12장으로 나누면 14장이다.
        assert_eq!((made.width, made.height), (Some(128 * 14), Some(128 * 8)));
        let (frames, meta) = sheet::load(&env.lib, &made.id).unwrap();
        let tags = meta.unwrap().tags;
        assert_eq!(
            (&*tags[2].name, tags[2].from, tags[2].to),
            ("wa lk_E", 28, 41)
        );
        assert_eq!(frames[29].name, "wa lk_E_01");
        assert!(frames.iter().all(|f| f.duration_ms == 86));

        // 옮겨 가는 만큼을 되돌린 거리가 남는다.
        let clip = |r: Revision| match r.recipe.unwrap().nodes.remove(0).op {
            Op::ModelRender(r) => r.clip.unwrap(),
            _ => panic!("다른 처리다"),
        };
        let kept = clip(made);
        assert_eq!((kept.index, &*kept.name), (1, "Armature|wa/lk"));
        assert_eq!((kept.frames, kept.moved_m), (14, Some([0.0, 1.3])));

        // 한 번만 하는 동작은 끝 자세까지 그리고, 옮겨 가도 그대로 둔다.
        let made = draw_clip(&env, &model, walk(false), &blender(&env));
        assert_eq!(made.width, Some(128 * 15));
        assert_eq!(clip(made).moved_m, None);
        assert!(work_is_empty(&env));
    }

    #[test]
    fn tc_m09_04_a_model_without_the_motion_stops_before_drawing() {
        let env = Env::new();
        env.use_preset();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, none) = env.import("표식.glb", &robot("marker.glb"), mine());
        let (_, two) = env.import("robot.glb", &robot("robot.glb"), mine());
        let tool = || ToolInfo {
            kind: ToolKind::Blender,
            path: Some("blender.exe".into()),
            version: None,
            problem: None,
        };
        let why = |id: &str, clip| {
            let how = RenderChoice {
                clip: Some(ClipChoice { clip, looped: true }),
                ..Default::default()
            };
            let script = Path::new("run.py");
            JobSpec::render(&env.lib, &env.project, id, how, tool(), script).unwrap_err()
        };
        assert_eq!(why(&none, 0).code, ErrorCode::NoAnimation);
        assert_eq!(why(&two, 2).code, ErrorCode::NoAnimation);
        // 다 그리고 나서 시트에 못 넣는 일이 없게 먼저 막는다.
        change_preset(&env, |p| {
            p.animation.fps = 120;
            p.canvas.width = 512;
        });
        assert_eq!(why(&two, 1).code, ErrorCode::LimitExceeded);
    }

    /// 빨리 끝나도록 작은 그림을 두 방향만 그리는 규격. 팔레트를 돌려준다.
    pub(crate) fn small(env: &Env) -> Option<String> {
        change_preset(env, |p| {
            p.canvas = Canvas {
                width: 32,
                height: 32,
            };
            (p.anchor.x, p.anchor.y) = (16, 29);
            p.directions.truncate(2);
        });
        env.lib
            .read(|c| {
                let id = project::get(c, &env.project)?.preset_revision_id;
                Ok(preset::get(c, &id.unwrap())?.spec.palette_revision_id)
            })
            .unwrap()
    }

    /// 화면에서 한 번 누른 것처럼, 모델을 맞추고 그리는 작업을 끝까지 돌린다.
    fn at_once(env: &Env, id: &str, fit: &ModelNormalize, clip: u32) -> JobItem {
        at_once_with(env, id, fit, clip, &blender(env))
    }

    fn at_once_with(
        env: &Env,
        id: &str,
        fit: &ModelNormalize,
        clip: u32,
        blender: &Blender,
    ) -> JobItem {
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let clip = Some(ClipChoice { clip, looped: true });
        let how = RenderChoice {
            clip,
            fit: Some(fit.clone()),
            ..Default::default()
        };
        let script = &blender.script;
        let spec = JobSpec::render(&env.lib, &env.project, id, how, tool, script);
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        let job = jobs.submit(&spec.unwrap()).unwrap();
        // 여러 Blender가 한꺼번에 켜지면 첫 소식까지 30초를 넘기도 한다.
        while rx.recv_timeout(Duration::from_secs(120)).unwrap().state == JobState::Running {}
        jobs.items(&job).unwrap().remove(0)
    }

    fn sheet_of(env: &Env, item: &JobItem) -> Revision {
        let Some(JobOutput::Revision { revision_id, .. }) = &item.output else {
            panic!("시트가 없다: {:?}", item.error);
        };
        get(env, revision_id)
    }

    /// 시트를 그리는 데 쓴 모델.
    pub(crate) fn model_of(env: &Env, sheet: &Revision) -> String {
        let sql = "SELECT input_revision_id FROM revision_input WHERE revision_id = ?1 LIMIT 1";
        let one = |c: &Connection| Ok(c.query_row(sql, [&sheet.id], |r| r.get(0))?);
        env.lib.read(one).unwrap()
    }

    #[test]
    fn tc_m10_05_one_job_goes_from_a_model_to_files_for_the_game() {
        // Blender로 바꾸는 FBX, 자리만 옮기는 GLB.
        for name in ["robot.fbx", "robot.glb"] {
            let env = Env::new();
            let palette = small(&env).unwrap();
            let palette = get(&env, &palette).asset_id;
            let mine = || SourceInfo {
                creator: Some("나".into()),
                ..Env::source(SourceOrigin::SelfMade)
            };
            license::set_source(&env.lib, &palette, &mine()).unwrap();
            let (asset, from) = env.import(name, &robot(name), mine());
            let half = ModelNormalize { scale: 0.5, ..KEEP };
            let made = sheet_of(&env, &at_once(&env, &from, &half, 1));
            assert_eq!(made.file_name, "robot walk 2방향.png", "{name}");
            assert_eq!((made.width, made.height), (Some(32 * 14), Some(32 * 2)));

            // 단계마다 리비전이 남고, 시트는 맞춘 GLB에서 나왔다.
            let steps = env.lib.read(|c| revision::list(c, &asset)).unwrap();
            assert_eq!(steps.len(), 2, "{name}: 원본과 맞춘 GLB");
            let fitted = &steps[0];
            assert_eq!((&*fitted.file_name, &*fitted.format), ("robot.glb", "glb"));
            assert_eq!(fitted.parent_id.as_deref(), Some(&*from));
            let tall = fitted.model.as_ref().unwrap().size.unwrap()[1];
            assert!((tall - 0.85).abs() < 1e-6, "{tall}");
            assert_eq!(model_of(&env, &made), fitted.id);

            // 확인하고 승인하면 시트와 JSON과 목록이 나온다.
            let (item, out) = export_one(&env, &made);
            let read = |f: &str| fs::read(out.join(f)).unwrap();
            assert_eq!(read(item["path"].as_str().unwrap())[1..4], *b"PNG");
            let data = read(item["sheet"]["data"].as_str().unwrap());
            let data: serde_json::Value = serde_json::from_slice(&data).unwrap();
            assert_eq!(data["frames"].as_array().unwrap().len(), 14 * 2);
            assert_eq!(data["meta"]["frameTags"][0]["name"], "walk_S");
        }
    }

    #[test]
    fn the_next_motion_reuses_the_fitted_model() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, from) = env.import("robot.fbx", &robot("robot.fbx"), mine);
        let steps = || env.lib.read(|c| revision::list(c, &asset)).unwrap();
        let first = sheet_of(&env, &at_once(&env, &from, &KEEP, 0));
        let next = sheet_of(&env, &at_once(&env, &from, &KEEP, 1));
        assert_eq!(model_of(&env, &first), model_of(&env, &next));
        assert_eq!(steps().len(), 2);

        // 크기를 바꾸거나 맞춘 것을 지웠으면 새로 만든다.
        let old = model_of(&env, &next);
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let other = sheet_of(&env, &at_once(&env, &from, &half, 1));
        assert_ne!(model_of(&env, &other), model_of(&env, &next));
        env.lib
            .write(|tx| revision::set_deleted(tx, &old, true))
            .unwrap();
        let again = sheet_of(&env, &at_once(&env, &from, &KEEP, 1));
        assert_ne!(model_of(&env, &again), model_of(&env, &next));
        assert_eq!(steps().len(), 3);
    }

    /// 모델을 참고 그림으로 그린 결과. `from`은 원본 리비전이다.
    fn look_at(env: &Env, id: &str, look: RenderLook, blender: &Blender) -> (Revision, Vec<u8>) {
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let how = RenderChoice {
            look,
            ..Default::default()
        };
        let spec = JobSpec::render(&env.lib, &env.project, id, how, tool, &blender.script);
        let JobSpec::Render { recipe, .. } = spec.unwrap() else {
            panic!("다른 작업이다");
        };
        let made = render(&env.lib, &env.project, id, &recipe, blender, &env.item()).unwrap();
        let made = get(env, &made);
        let bytes = env.lib.read_blob(&made.hash).unwrap();
        (made, bytes)
    }

    #[test]
    fn reference_pictures_are_large_exact_and_kept_apart_from_game_pictures() {
        let env = Env::new();
        small(&env);
        let mine = SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        };
        let (_, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        for (look, name, tag, bits) in [
            (RenderLook::Clay, "로봇 점토 2방향.png", "clay_S", 8),
            (RenderLook::Depth, "로봇 깊이 2방향.png", "depth_S", 16),
            (
                RenderLook::Normal,
                "로봇 표면 방향 2방향.png",
                "normal_S",
                16,
            ),
        ] {
            let (made, png) = look_at(&env, &model, look, &blender(&env));
            assert_eq!(made.file_name, name);
            // 규격의 32×32와 같은 자리를 긴 변이 1024픽셀이 되게 그린다.
            assert_eq!((made.width, made.height), (Some(1024), Some(2048)));
            assert_eq!(png[24], bits, "{name}: 한 색의 비트 수");
            assert_eq!(found(&env, &made), [], "도트의 규격으로 검사하지 않는다");
            let opened = env.lib.read(|c| asset::detail(c, &made.asset_id)).unwrap();
            assert_eq!(opened.row.category, Category::Reference);
            let meta = sheet::meta(&env.lib, &made.id).unwrap().unwrap();
            assert_eq!(meta.tags[0].name, tag);
            // 내보내도 값이 그대로이고, 실제 모델에서 잰 것임과 거리를 알 수 있다.
            let (item, out) = export_one(&env, &made);
            let file = item["path"].as_str().unwrap();
            assert_eq!(fs::read(out.join(file)).unwrap(), png, "{name}");
            let geometry = &item["geometry"];
            assert_eq!(geometry["provenance"], "rendered");
            assert_eq!(geometry["view"]["look"], look.as_str());
            let Op::ModelRender(r) = &made.recipe.unwrap().nodes[0].op else {
                panic!("다른 처리다");
            };
            assert_eq!((r.look, r.supersample), (look, 32));
            let depth = (look == RenderLook::Depth).then_some([-0.5, 0.5]);
            assert_eq!(r.depth_m, depth);
            assert_eq!(geometry["view"]["depth_m"], serde_json::json!(depth));
        }
    }

    #[test]
    fn reference_pictures_are_drawn_only_standing_still() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some("blender.exe".into()),
            version: None,
            problem: None,
        };
        let how = RenderChoice {
            clip: Some(ClipChoice {
                clip: 1,
                looped: true,
            }),
            look: RenderLook::Clay,
            fit: None,
        };
        let script = Path::new("run.py");
        let e = JobSpec::render(&env.lib, &env.project, &model, how, tool, script).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    /// 중심과 반지름을 아는 구를 그려, 계산한 깊이와 표면 방향과 견준다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_06_real_blender_measures_a_ball_as_calculated() {
        const CENTER: [f64; 3] = [0.2, 0.5, 0.1];
        const RADIUS: f64 = 0.4;
        let env = Env::new();
        change_preset(&env, |p| {
            p.canvas = Canvas {
                width: 64,
                height: 64,
            };
            (p.anchor.x, p.anchor.y) = (32, 56);
            p.camera.pixels_per_meter = 48.0;
            p.camera.elevation_deg = 30.0;
            p.directions = vec![Direction::S, Direction::E, Direction::NW];
        });
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, ball) = env.import("구.glb", &robot("ball.glb"), mine);
        let (depth, depth_png) = look_at(&env, &ball, RenderLook::Depth, &real());
        let (_, normal_png) = look_at(&env, &ball, RenderLook::Normal, &real());
        let Op::ModelRender(r) = &depth.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        let [away, near] = r.depth_m.unwrap();
        let [depth, normal] = [depth_png, normal_png].map(|b| atlas::values(&b).unwrap());
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let scale = 48.0 * 16.0;
        let (mut worst_mm, mut worst_deg) = (0.0f64, 0.0f64);
        for (row, d) in r.directions.iter().enumerate() {
            let (a, e) = (d.azimuth_deg().to_radians(), 30f64.to_radians());
            let front = [a.sin() * e.cos(), e.sin(), a.cos() * e.cos()];
            let right = [a.cos(), 0.0, -a.sin()];
            let up = [-a.sin() * e.sin(), e.cos(), -a.cos() * e.sin()];
            for y in 0..1024u32 {
                for x in 0..1024u32 {
                    let across = (f64::from(x) + 0.5) / scale - 32.0 / 48.0 - dot(CENTER, right);
                    let above = 56.0 / 48.0 - (f64::from(y) + 0.5) / scale - dot(CENTER, up);
                    let (x_, y_) = (across / RADIUS, above / RADIUS);
                    let flat = x_ * x_ + y_ * y_;
                    let at = (x, y + 1024 * row as u32);
                    if flat > 1.02 {
                        assert_eq!(depth.get_pixel(at.0, at.1).0[3], 0, "바깥은 투명하다");
                    }
                    // 가장자리는 면이 옆을 보아 한 픽셀 안에서도 크게 달라진다.
                    if flat > 0.9 {
                        continue;
                    }
                    let z = (1.0 - flat).sqrt();
                    let value = |v: u16| f64::from(v) / 65535.0;
                    let d = depth.get_pixel(at.0, at.1).0;
                    let seen = away + value(d[0]) * (near - away);
                    let real = dot(CENTER, front) + RADIUS * z;
                    worst_mm = worst_mm.max((seen - real).abs() * 1000.0);
                    let n = normal.get_pixel(at.0, at.1).0;
                    let n = [n[0], n[1], n[2]].map(|v| value(v) * 2.0 - 1.0);
                    let cos = dot(n, [x_, y_, z]) / dot(n, n).sqrt();
                    worst_deg = worst_deg.max(cos.min(1.0).acos().to_degrees());
                }
            }
        }
        // 구를 평평한 면으로 나눠 만들어 생기는 차이를 포함한다.
        assert!(
            worst_mm < 2.0 && worst_deg < 0.5,
            "{worst_mm}mm {worst_deg}도"
        );
    }

    #[test]
    fn a_failed_drawing_keeps_the_fitted_model() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let glb = renamed(&robot("robot.glb"), "missing");
        let (asset, from) = env.import("robot.glb", &glb, mine);
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let item = at_once(&env, &from, &half, 1);
        assert_eq!((item.state, item.output), (NodeState::Failed, None));
        let steps = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        assert_eq!(steps.len(), 2);
    }

    #[test]
    fn the_same_motion_is_found_after_the_order_changed() {
        let clips = |names: &[&str]| -> Vec<Clip> {
            let clip = |n: &&str| Clip {
                name: (*n).into(),
                duration_ms: 500,
            };
            names.iter().map(clip).collect()
        };
        let find = |all: &[&str], name| same_clip(&clips(all), 1, name).map(|(i, _)| i);
        assert_eq!(find(&["idle", "walk"], "walk"), Some(1));
        assert_eq!(find(&["walk", "idle"], "walk"), Some(0));
        assert_eq!(
            find(&["walk", "walk"], "walk"),
            Some(1),
            "이름이 같으면 차례로"
        );
        assert_eq!(find(&["Take 001"], "walk"), Some(0), "하나뿐이면 그것이다");
        assert_eq!(find(&["idle", "run"], "walk"), None);
    }

    #[test]
    fn the_screen_hears_how_many_pictures_are_drawn() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, id) = env.import("a.glb", &renamed(&robot("robot.glb"), "slow"), mine);
        let blender = blender(&env);
        let tool = ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let clip = ClipChoice {
            clip: 1,
            looped: false,
        };
        let spec = JobSpec::render(
            &env.lib,
            &env.project,
            &id,
            RenderChoice {
                clip: Some(clip),
                ..Default::default()
            },
            tool,
            &blender.script,
        );
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        jobs.submit(&spec.unwrap()).unwrap();
        let mut heard = vec![];
        loop {
            let e = rx.recv_timeout(Duration::from_secs(30)).unwrap();
            heard.push((e.done, e.total));
            if e.state != JobState::Running {
                break;
            }
        }
        let all = 2 * 15;
        assert_eq!(heard[..2], [(0, 1), (1, all)], "{heard:?}");
        assert_eq!(heard[heard.len() - 3..], [(all, all), (1, 1), (1, 1)]);
    }

    #[test]
    fn the_screen_hears_what_the_conversion_is_doing() {
        let env = Env::new();
        let mine = Env::source(SourceOrigin::SelfMade);
        let shape = b"# slow\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        let (_, id) = env.import("a.obj", shape, mine);
        let blender = blender(&env);
        let tool = || ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        let same = ModelNormalize {
            scale: 1.0,
            up: UpAxis::Y,
            turn: 0,
            center: false,
            blender: None,
            lost: vec![],
            skipped: vec![],
            without: vec![],
        };
        let spec = JobSpec::model(&env.lib, &env.project, &id, same, tool, &blender.script);
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        jobs.submit(&spec.unwrap()).unwrap();
        let mut heard = vec![];
        loop {
            let e = rx.recv_timeout(Duration::from_secs(30)).unwrap();
            heard.push((e.step, e.done, e.total));
            if e.state != JobState::Running {
                break;
            }
        }
        assert_eq!(heard[..2], [(None, 0, 1), (Some("모양 정리".into()), 1, 3)]);
        assert_eq!(heard.last(), Some(&(None, 1, 1)));
    }

    /// 두 번째 동작의 이름을 바꾼 GLB.
    fn renamed(glb: &[u8], name: &str) -> Vec<u8> {
        rewritten(glb, |json| json["animations"][1]["name"] = name.into())
    }

    fn rewritten(glb: &[u8], change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let len = u32::from_le_bytes(*glb[12..].first_chunk().unwrap()) as usize;
        let mut json: serde_json::Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        change(&mut json);
        let mut text = json.to_string();
        text.push_str(&" ".repeat(text.len().next_multiple_of(4) - text.len()));
        let rest = &glb[20 + len..];
        let size = |n: usize| (n as u32).to_le_bytes();
        let whole = size(20 + text.len() + rest.len());
        let parts = [
            &glb[..8],
            &whole,
            &size(text.len()),
            b"JSON",
            text.as_bytes(),
            rest,
        ];
        parts.concat()
    }

    #[test]
    fn a_model_that_does_not_fit_says_how_much_is_missing() {
        let env = Env::new();
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("로봇.glb", &robot("robot.glb"), mine);
        change_preset(&env, |p| {
            p.pixel_size = 2;
            p.camera.pixels_per_meter = 300.0;
            p.directions = vec![Direction::S];
        });
        let made = draw(&env, &model, &blender(&env));
        assert_eq!((made.width, made.height), (Some(128), Some(128)));
        let found = found(&env, &made);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            (&*found[0].rule_id, found[0].severity),
            ("render.clipped", Severity::Error)
        );
        // 도트 4.5개가 넘쳤고, 도트 하나는 2픽셀이다.
        assert!(
            found[0].message.contains("위 10픽셀.")
                // 발에서 위로 도트 58개가 있는데 62.5개가 필요하다. 300 × 58 / 62.5
                && found[0].message.contains("1m의 픽셀 수를 278 이하로"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn only_a_standard_glb_with_a_preset_is_drawn() {
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, glb) = env.import("robot.glb", &robot("robot.glb"), mine());
        let (_, fbx) = env.import("robot.fbx", &robot("robot.fbx"), mine());
        let tool = |problem| ToolInfo {
            kind: ToolKind::Blender,
            path: Some("blender.exe".into()),
            version: None,
            problem,
        };
        let why = |id: &str, problem| {
            let script = Path::new("run.py");
            JobSpec::render(
                &env.lib,
                &env.project,
                id,
                RenderChoice::default(),
                tool(problem),
                script,
            )
            .unwrap_err()
        };
        assert!(why(&glb, None).detail.unwrap().contains("규격을 먼저"));
        env.use_preset();
        assert!(why(&fbx, None).detail.unwrap().contains("GLB에서만"));
        let gone = why(&glb, Some(ErrorCode::ToolMissing.into()));
        assert_eq!(gone.code, ErrorCode::ToolMissing);
        change_preset(&env, |p| p.canvas.width = 2049);
        assert!(why(&glb, None).detail.unwrap().contains("2048"));
        change_preset(&env, |p| p.camera.projection = Projection::Perspective);
        assert!(why(&glb, None).detail.unwrap().contains("원근"));
    }

    /// 면마다 색이 다른 상자를 실제 Blender로 그린다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_02_real_blender_draws_the_right_side_in_every_direction() {
        let env = Env::new();
        change_preset(&env, |p| {
            p.palette_revision_id = None;
            p.camera.elevation_deg = 0.0;
            p.directions = Direction::ALL.to_vec();
        });
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("표식.glb", &robot("marker.glb"), mine());
        let made = draw(&env, &model, &real());
        assert_eq!(found(&env, &made), [], "반투명과 잘림이 없다");
        let (frames, _) = sheet::load(&env.lib, &made.id).unwrap();
        assert_eq!(frames.len(), 16);
        // 그림에서 왼쪽 끝과 오른쪽 끝에 보이는 면의 색.
        let sides = |i: usize| {
            let im = &frames[i].image;
            assert_eq!(im.get_pixel(64, 60).0[3], 255);
            let seen: Vec<_> = (0..128).filter(|x| im.get_pixel(*x, 60).0[3] > 0).collect();
            [seen[1], seen[seen.len() - 2]].map(|x| {
                let on = im.get_pixel(x, 60).0.map(|v| v > 120);
                match [on[0], on[1], on[2]] {
                    [true, false, false] => "앞",
                    [false, true, false] => "뒤",
                    [false, false, true] => "왼쪽",
                    [true, true, false] => "오른쪽",
                    _ => panic!("{i}번 방향에 모르는 색"),
                }
            })
        };
        let quarter = [
            ("앞", "앞"),
            ("오른쪽", "오른쪽"),
            ("뒤", "뒤"),
            ("왼쪽", "왼쪽"),
        ];
        for (i, (a, b)) in quarter.iter().enumerate() {
            assert_eq!(sides(i * 4), [*a, *b], "{i}");
            // 사이의 방향에서는 다음 면이 왼쪽에 보인다.
            for between in 1..4 {
                let next = quarter[(i + 1) % 4].0;
                assert_eq!(sides(i * 4 + between), [next, *a], "{i} {between}");
            }
        }
        // 바닥은 모든 방향에서 기준점의 높이에 있고, 가운데는 기준점의 가로 위치에 있다.
        for f in &frames {
            let filled = |x: u32, y: u32| f.image.get_pixel(x, y).0[3] > 0;
            assert!(filled(64, 115) && !filled(64, 116), "{}", f.name);
            let row: Vec<_> = (0..128).filter(|x| filled(*x, 60)).collect();
            assert!(
                (row[0] + row[row.len() - 1] + 1).abs_diff(128) <= 1,
                "{}",
                f.name
            );
        }

        // 기록한 그대로 다시 그리면 크기와 자리가 같다. (TC-M10-03)
        let recipe = made.recipe.clone().unwrap();
        let again = render(
            &env.lib,
            &env.project,
            &model,
            &recipe,
            &real(),
            &env.item(),
        )
        .unwrap();
        let again = get(&env, &again);
        assert_eq!(again.recipe, made.recipe);
        let old = sheet::meta(&env.lib, &made.id).unwrap();
        assert_eq!(sheet::meta(&env.lib, &again.id).unwrap(), old);

        // 동작이 든 모델도 기본 자세로 그린다.
        let mut bent = robot("robot.glb");
        let len = u32::from_le_bytes(*bent[12..].first_chunk().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&bent[20..20 + len]).unwrap();
        for clip in json["animations"].as_array().unwrap() {
            let keys = &json["accessors"][clip["samplers"][0]["output"].as_u64().unwrap() as usize];
            let view = &json["bufferViews"][keys["bufferView"].as_u64().unwrap() as usize];
            let at = 28 + len + view["byteOffset"].as_u64().unwrap() as usize;
            for (i, v) in [0.0f32, 0.0, 0.6, 0.8].iter().enumerate() {
                bent[at + i * 4..][..4].copy_from_slice(&v.to_le_bytes());
            }
        }
        let (_, straight) = env.import("곧은.glb", &robot("robot.glb"), mine());
        let (_, bent) = env.import("굽은.glb", &bent, mine());
        let [a, b] = [straight, bent].map(|id| draw(&env, &id, &real()).hash);
        assert_eq!(a, b);
    }

    /// 앞으로 걸어가는 모델을 실제 Blender로 그린다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_04_real_blender_keeps_the_foot_on_the_anchor_in_every_frame() {
        let env = Env::new();
        change_preset(&env, |p| {
            p.palette_revision_id = None;
            p.camera.elevation_deg = 30.0;
            p.directions = Direction::ALL[..].iter().step_by(4).copied().collect();
        });
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, model) = env.import("걷개.glb", &robot("walker.glb"), mine);
        let draw = |looped| {
            let made = draw_clip(&env, &model, Some(ClipChoice { clip: 0, looped }), &real());
            let (frames, _) = sheet::load(&env.lib, &made.id).unwrap();
            (made, frames)
        };
        // 발이 차지하는 픽셀. 팔은 이 줄까지 내려오지 않는다.
        let foot = |f: &Frame| -> Vec<_> {
            let filled = |(x, y): &(u32, u32)| f.image.get_pixel(*x, *y).0[3] > 0;
            let all = (104..128).flat_map(|y| (0..128).map(move |x| (x, y)));
            all.filter(filled).collect()
        };
        let (made, frames) = draw(true);
        assert_eq!((frames.len(), found(&env, &made)), (4 * 12, vec![]));
        for row in frames.chunks(12) {
            let first = foot(&row[0]);
            assert!(first.iter().any(|(x, _)| *x == 64), "{}", row[0].name);
            for f in row {
                assert_eq!(foot(f), first, "{}", f.name);
            }
            // 팔은 가장 멀리 간 6번째 프레임에서 다르다.
            assert_ne!(row[6].image, row[0].image);
        }
        let Op::ModelRender(r) = &made.recipe.unwrap().nodes[0].op else {
            panic!("다른 처리다");
        };
        let [left, front] = r.clip.as_ref().unwrap().moved_m.unwrap();
        assert!(
            left.abs() < 1e-4 && (front - 1.3).abs() < 1e-4,
            "{left} {front}"
        );

        // 이어지지 않는 동작은 옮겨 가는 그대로 그린다. 옆에서 보면 끝에서 1.3m 앞에 있다.
        let (_, frames) = draw(false);
        assert_eq!(frames.len(), 4 * 13);
        let left = |f: &Frame| foot(f).iter().map(|(x, _)| *x).min();
        let (first, last) = (left(&frames[13]), left(&frames[14]));
        assert!(last > first, "E에서 오른쪽으로 간다: {first:?} {last:?}");
    }

    /// FBX와 OBJ에는 만든 PC의 경로가 적혀 있다. 그 자리에 이 PC의 그림이 있어도 가져오지 않는다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn real_blender_takes_no_picture_from_outside() {
        let blender = real();
        let env = Env::new();
        let secret = env.file("비밀.png", &robot("robot.png"));
        let secret = secret.to_str().unwrap();
        let fbx = String::from_utf8(robot("robot-text.fbx")).unwrap();
        let fbx = fbx.replace(r"C:\work\robot.png", secret).replace(
            "RelativeFilename: \"robot.png\"",
            &format!("RelativeFilename: \"{secret}\""),
        );
        let mtl = String::from_utf8(robot("robot.mtl")).unwrap();
        let mtl = mtl.replace("robot.png", secret);
        assert!(fbx.contains(secret) && mtl.contains(secret));
        let cases = [
            bring(&env, &[("a.fbx", fbx.as_bytes())]),
            bring(
                &env,
                &[
                    ("robot.obj", &robot("robot.obj")),
                    ("robot.mtl", mtl.as_bytes()),
                ],
            ),
        ];
        for from in cases {
            let bytes = env.lib.read_blob(&from.hash).unwrap();
            let made = through(&env.lib, &from, &bytes, &blender, &Item::default()).unwrap();
            let info = mesh::probe("glb", &made.glb, &|_| None).unwrap();
            assert_eq!(info.textures, 0, "{}", from.file_name);
        }
    }

    /// FBX를 실제 Blender로 맞추고 이어서 그린다. 실행 방법은 아래 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_05_real_blender_goes_from_fbx_to_a_sheet() {
        let env = Env::new();
        small(&env);
        let mine = Env::source(SourceOrigin::SelfMade);
        let (asset, from) = env.import("robot.fbx", &robot("robot.fbx"), mine);
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let clips = get(&env, &from).model.unwrap().clips;
        let walk = clips.iter().position(|c| c.name.ends_with("walk")).unwrap();
        let item = at_once_with(&env, &from, &half, walk as u32, &real());
        let made = sheet_of(&env, &item);
        assert_eq!(made.file_name, "robot walk 2방향.png");
        assert_eq!((made.width, made.height), (Some(32 * 14), Some(32 * 2)));
        let steps = env.lib.read(|c| revision::list(c, &asset)).unwrap();
        let tall = steps[0].model.as_ref().unwrap().size.unwrap()[1];
        assert!((tall - 0.85).abs() < 1e-4, "{tall}");
        let (frames, _) = sheet::load(&env.lib, &made.id).unwrap();
        assert!(frames.iter().all(|f| f.image.pixels().any(|p| p.0[3] > 0)));
    }

    pub(crate) fn real() -> Blender {
        let exe = std::env::var_os("STUDIO_BLENDER").expect("STUDIO_BLENDER가 필요합니다");
        Blender {
            exe: exe.into(),
            script: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/blender/run.py"),
        }
    }

    /// 같은 로봇의 네 형식을 실제 Blender로 바꾼다. 실행: `STUDIO_BLENDER`에 blender.exe의 경로를 적고
    /// `cargo test -p studio-workflow real_blender -- --ignored`.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m07_01_real_blender_reads_and_writes_the_same_robot() {
        let blender = real();
        let with = [
            ("robot.gltf", &["robot.bin", "robot.png"][..]),
            ("robot.fbx", &["robot.png"]),
            ("robot-text.fbx", &["그림/robot.png"]),
            ("robot.obj", &["robot.mtl", "robot.png"]),
        ];
        for (name, with) in with {
            let env = Env::new();
            let names = std::iter::once(&name).chain(with);
            let files: Vec<_> = names
                .map(|n| {
                    let mut bytes = robot(n.trim_start_matches("그림/"));
                    if name == "robot-text.fbx" && *n == name {
                        let text = String::from_utf8(bytes).unwrap();
                        let link = "RelativeFilename: \"";
                        bytes = text.replace(link, &format!("{link}그림\\")).into();
                    }
                    (format!("한글 폴더/{n}"), bytes)
                })
                .collect();
            let files: Vec<_> = files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
            let from = bring(&env, &files);
            let was = from.model.clone().unwrap();

            // Blender가 센 것과 앱이 센 것.
            let bytes = env.lib.read_blob(&from.hash).unwrap();
            let seen = through(&env.lib, &from, &bytes, &blender, &Item::default())
                .unwrap()
                .seen;
            assert_eq!(
                (
                    seen.meshes,
                    seen.vertices,
                    seen.faces,
                    seen.triangles,
                    seen.bones
                ),
                (
                    was.meshes,
                    was.vertices,
                    was.faces,
                    was.triangles,
                    was.bones
                ),
                "{name}"
            );
            let sorted = |mut names: Vec<String>| {
                names.sort();
                names
            };
            assert_eq!(seen.materials, sorted(was.materials.clone()), "{name}");
            let clips = was.clips.iter().map(|c| c.name.clone()).collect();
            assert_eq!(seen.clips, sorted(clips), "{name}");

            // 바꾼 뒤에도 크기, 동작의 길이, 그림이 그대로다.
            let id = normalize(&env.lib, &from.id, &KEEP, Some(&blender), &env.item()).unwrap();
            let now = get(&env, &id).model.unwrap();
            let size = now.size.unwrap().map(|v| (v * 1e4).round() / 1e4);
            assert_eq!((size, now.textures), ([1.0, 1.7, 1.0], 1), "{name}");
            assert_eq!(check(&env.lib, &id, &env.project).unwrap(), [], "{name}");
        }
    }
}
