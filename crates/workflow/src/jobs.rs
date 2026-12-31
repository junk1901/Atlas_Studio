//! 작업 실행기. 상태는 DB에 남기므로 앱이 꺼져도 이어서 실행할 수 있다.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use studio_adapters::{blender::Blender, model, provider::Services};
use studio_core::{
    AppError, BodyShape, Cancel, Canvas, Category, Clip, ErrorCode, ExportRequest, GenerateRequest,
    ImportOptions, Job, JobEvent, JobItem, JobKind, JobOutput, JobState, ModelAttach,
    ModelNormalize, NineSlice, NodeState, Projection, Recipe, RenderChoice, RenderClip, RenderLook,
    Result, Revision, SheetEffect, SheetLayers, SheetPack, SheetSplit, SoundEdit, ToolInfo,
    TurnPick, new_id,
};
use studio_processing::{Limits, RgbaImage, image_memory};
use studio_storage::{Library, asset, job, paid, preset, project, revision};

use crate::{
    Item, Report, body,
    bundle::Unit,
    character::Character,
    depth, export, generate,
    graph::{self, Graph, PixelNodes},
    import::{self, import_file},
    matte::{self, ModelFiles},
    parts, pipeline, reference,
    scheduler::{Amounts, Context, Ended, Scheduler, Turn, Turns},
    sheet, sound,
    template::Template,
    turntable, ui, vfx,
};

/// 다시 실행하는 데 필요한 모든 입력. `job.graph_json`에 저장한다.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobSpec {
    Import {
        #[serde(alias = "paths")]
        units: Vec<Unit>,
        options: ImportOptions,
        /// 소리의 길이를 읽을 프로그램. 설정에서 찾고, 화면에서 받지 않는다.
        #[serde(default)]
        ffmpeg: Option<PathBuf>,
    },
    Pipeline {
        project_id: String,
        inputs: Vec<PipelineInput>,
        recipe: Recipe,
        /// 배경을 지우는 단계가 못 지우는 그림에 쓴다. 이 PC에서 찾은 파일이고, 화면에서 받지 않는다.
        #[serde(default)]
        files: Option<ModelFiles>,
    },
    Export {
        request: ExportRequest,
        /// 사용자가 확인한 계획. 실행할 때 내용이 달라졌으면 거부한다.
        plan_hash: String,
        overwrite: bool,
    },
    SheetPack {
        project_id: String,
        name: String,
        inputs: Vec<PipelineInput>,
        options: SheetPack,
    },
    SheetSplit {
        project_id: String,
        input: PipelineInput,
        options: SheetSplit,
    },
    /// 몸에 파츠를 겹친다. `inputs`는 몸과 파츠다.
    Layers {
        project_id: String,
        name: String,
        /// 전에 겹쳐 만든 에셋을 고치는 것이면 그 에셋.
        asset_id: Option<String>,
        inputs: Vec<PipelineInput>,
        op: SheetLayers,
    },
    NineSlice {
        project_id: String,
        input: PipelineInput,
        slice: NineSlice,
    },
    Effect {
        project_id: String,
        input: PipelineInput,
        op: SheetEffect,
    },
    SheetUnfold {
        project_id: String,
        input: PipelineInput,
    },
    SheetAseprite {
        project_id: String,
        input: PipelineInput,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        exe: PathBuf,
    },
    SvgRaster {
        project_id: String,
        input: PipelineInput,
        side: u32,
    },
    Ogg {
        project_id: String,
        inputs: Vec<PipelineInput>,
        quality: u8,
        #[serde(default)]
        edit: SoundEdit,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        exe: PathBuf,
    },
    Model {
        project_id: String,
        input: PipelineInput,
        options: ModelNormalize,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        blender: Option<Blender>,
    },
    /// 같은 모델을 면의 수가 다른 여럿으로 줄인다. 항목 하나가 결과 하나다.
    Reduce {
        project_id: String,
        input: PipelineInput,
        triangles: Vec<u32>,
    },
    /// 모델의 면을 새로 짠다.
    Retopo {
        project_id: String,
        input: PipelineInput,
        triangles: u32,
        blender: Blender,
    },
    /// 모델의 겉면을 텍스처 한 장에 펼친다.
    Unwrap {
        project_id: String,
        input: PipelineInput,
    },
    /// 원래 모델의 색과 굴곡을 가로세로 `side`인 텍스처 한 벌로 굽는다.
    Texture {
        project_id: String,
        input: PipelineInput,
        side: u32,
    },
    /// `motion`에 든 `clip`번째 동작을 모델에 입힌다.
    Motion {
        project_id: String,
        input: PipelineInput,
        motion: PipelineInput,
        clip: u32,
    },
    /// `to.item`의 물건을 몸에 붙인다.
    Attach {
        project_id: String,
        input: PipelineInput,
        to: ModelAttach,
    },
    /// 체형 값으로 몸을 만든다.
    Body {
        project_id: String,
        shape: BodyShape,
        blender: Blender,
    },
    Render {
        project_id: String,
        input: PipelineInput,
        recipe: Recipe,
        blender: Blender,
        /// 그리기 전에 이렇게 맞춘다. 이미 맞춘 GLB면 없다.
        #[serde(default)]
        fit: Option<ModelNormalize>,
    },
    RemoveBackground {
        project_id: String,
        inputs: Vec<PipelineInput>,
        /// 이 PC에서 찾은 파일. 화면에서 받지 않는다.
        files: ModelFiles,
    },
    /// 그림에서 깊이나 면의 방향을 짐작한다.
    Estimate {
        project_id: String,
        input: PipelineInput,
        look: RenderLook,
        files: ModelFiles,
    },
    /// 묶음의 그림을 모두 같은 키와 발 위치로 맞춘다.
    Align {
        project_id: String,
        set_id: String,
        name: String,
        views: Vec<reference::View>,
    },
    /// 빙 돌려 찍은 영상에서 고른 그림을 꺼내 방향별로 묶는다.
    Turntable {
        project_id: String,
        input: PipelineInput,
        picks: Vec<TurnPick>,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        exe: PathBuf,
    },
    /// 3D로 만들 그림을 준비하는 여러 단계. 항목이 단계다.
    Template(Template),
    /// 모델 하나에 이어서 하는 여러 단계. 항목이 단계다.
    Character(Character),
    /// 유료 서비스로 그림 한 장을 만든다.
    Generate {
        /// 승인할 때 쓰던 키의 계정. 키가 바뀌면 승인도 쓸 수 없다.
        #[serde(default)]
        account: String,
        project_id: String,
        category: Category,
        request: GenerateRequest,
        /// 사용자가 보고 승인한 금액. 이보다 비싸면 보내지 않는다.
        approved_micros: u64,
    },
    /// 배경 제거나 깊이에 필요한 파일을 받는다. 승인한 해시가 아니면 요청하지 않는다.
    Download {
        folder: PathBuf,
        approved: BTreeSet<String>,
        /// 배경 제거가 아니라 깊이에 쓸 파일.
        #[serde(default)]
        depth: bool,
    },
    Graph {
        project_id: String,
        graph: Graph,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineInput {
    pub revision_id: String,
    pub label: String,
}

/// 설정에서 찾은 Blender와 앱의 스크립트. 쓸 수 없으면 그 까닭을 알린다.
pub(crate) fn blender(tool: ToolInfo, script: &Path) -> Result<Blender> {
    match tool.problem {
        Some(problem) => Err(problem),
        None => Ok(Blender {
            exe: tool.path.unwrap_or_default().into(),
            script: script.into(),
        }),
    }
}

const NOT_GLB: &str = "몸과 붙일 물건을 모두 GLB로 바꾼 뒤에 붙일 수 있습니다";

/// 만들 수 있는 텍스처의 크기인가.
pub(crate) fn texture_side(side: u32) -> Result<()> {
    if studio_processing::mesh::SIDES.contains(&side) {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::InvalidInput)
        .with_detail("텍스처는 1024, 2048, 4096 가운데 하나로 만듭니다"))
}

/// `body`에 붙일 물건. 이름은 물건의 에셋에서 가져온다.
pub(crate) fn thing(lib: &Library, body: &Revision, to: ModelAttach) -> Result<ModelAttach> {
    to.validate()?;
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    let item = lib.read(|c| revision::get(c, &to.item))?;
    if item.format != "glb" {
        return bad(NOT_GLB);
    }
    crate::model::reviewed(&item)?;
    if body.asset_id == item.asset_id {
        return bad("자신에게는 붙일 수 없습니다");
    }
    Ok(ModelAttach {
        name: lib.read(|c| asset::label(c, &item.asset_id))?.0,
        made: None,
        ..to
    })
}

/// 모델에 든 `index`번째 동작.
pub(crate) fn clip_of(file: &Revision, index: u32) -> Result<Clip> {
    let clips = file.model.as_ref().map(|m| &m.clips);
    let found = clips.and_then(|c| c.get(index as usize)).cloned();
    found.ok_or_else(|| ErrorCode::NoAnimation.into())
}

/// 모델을 지금 프로젝트 규격의 방향마다 그리는 처리. `clip`은 동작의 차례, 동작, 이어지는지다.
pub(crate) fn picture(
    lib: &Library,
    project_id: &str,
    clip: Option<(u32, Clip, bool)>,
    look: RenderLook,
) -> Result<Recipe> {
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    let preset = lib.read(|c| {
        let id = project::get(c, project_id)?.preset_revision_id;
        id.map(|id| preset::get(c, &id)).transpose()
    })?;
    let Some(preset) = preset else {
        return bad("프로젝트 규격을 먼저 정해야 합니다");
    };
    if preset.spec.camera.projection != Projection::Orthographic {
        return bad("원근 투영은 방향마다 크기가 달라져 그리지 않습니다");
    }
    if look != RenderLook::Color && clip.is_some() {
        return bad("참고 그림은 멈춘 자세만 그립니다");
    }
    // 네 배로 그린 그림이 그래픽카드가 한 번에 그릴 수 있는 크기를 넘지 않게 한다.
    let Canvas { width, height } = preset.spec.canvas;
    if width.max(height) / preset.spec.pixel_size > 2048 {
        return bad("한 변이 도트 2048개를 넘는 그림은 그리지 않습니다");
    }
    let fps = preset.spec.animation.fps;
    let clip = clip.map(|(index, clip, looped)| RenderClip::new(index, &clip, looped, fps));
    // 다 그린 뒤에 시트가 너무 크다고 하면 기다린 것이 헛일이 된다.
    let count = clip.as_ref().map_or(1, |c| c.frames);
    let across = u64::from(count) * u64::from(width);
    let down = preset.spec.directions.len() as u64 * u64::from(height);
    let limits = Limits::default();
    if across.max(down) > u64::from(limits.max_side) || across * down > limits.max_pixels {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
            "{count}장씩 그리면 시트가 {across}×{down}입니다. 규격에서 초당 프레임 수나 그림의 크기를 줄여 주세요"
        )));
    }
    Ok(match look {
        RenderLook::Color => Recipe::from_model(&preset.id, &preset.spec, clip),
        _ => Recipe::from_model_as(look, &preset.id, &preset.spec),
    })
}

impl JobSpec {
    /// 여러 리비전에 같은 레시피를 적용하는 작업. 레시피와 ID를 미리 확인한다.
    pub fn pipeline(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        recipe: Recipe,
        cutter: Option<ModelFiles>,
    ) -> Result<Self> {
        recipe.validate()?;
        Ok(Self::Pipeline {
            project_id: project_id.to_owned(),
            inputs: named(lib, revision_ids)?,
            files: cutter.filter(|_| recipe.cuts_background()),
            recipe,
        })
    }

    pub fn sheet_pack(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        name: &str,
        options: SheetPack,
    ) -> Result<Self> {
        if revision_ids.is_empty() || name.trim().is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("시트의 이름과 묶을 그림이 필요합니다"));
        }
        Ok(Self::SheetPack {
            project_id: project_id.to_owned(),
            name: name.trim().to_owned(),
            inputs: named(lib, revision_ids)?,
            options,
        })
    }

    /// 몸에 파츠를 겹치는 작업. `asset_id`를 주면 그 에셋을 고치고 이름은 그대로 둔다.
    pub fn layers(
        lib: &Library,
        project_id: &str,
        (name, asset_id): (&str, Option<String>),
        op: SheetLayers,
    ) -> Result<Self> {
        let name = match &asset_id {
            Some(id) => parts::name_of(lib, project_id, id)?,
            None => name.trim().to_owned(),
        };
        if op.layers.is_empty() || name.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("캐릭터의 이름과 겹칠 파츠가 필요합니다"));
        }
        let mut ids = vec![op.body.clone()];
        ids.extend(op.layers.iter().map(|l| l.item.clone()));
        Ok(Self::Layers {
            project_id: project_id.to_owned(),
            name,
            asset_id,
            inputs: named(lib, &ids)?,
            op,
        })
    }

    pub fn sheet_split(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        options: SheetSplit,
    ) -> Result<Self> {
        Ok(Self::SheetSplit {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            options,
        })
    }

    /// 늘려 쓸 때 그대로 둘 테두리를 정하는 작업.
    pub fn nine_slice(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        slice: NineSlice,
    ) -> Result<Self> {
        Ok(Self::NineSlice {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            slice,
        })
    }

    /// 이펙트를 보여 주는 방법을 정하는 작업.
    pub fn effect(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        op: SheetEffect,
    ) -> Result<Self> {
        Ok(Self::Effect {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            op,
        })
    }

    /// 움직이는 그림을 프레임으로 펼치는 작업.
    pub fn sheet_unfold(lib: &Library, project_id: &str, revision_id: &str) -> Result<Self> {
        Ok(Self::SheetUnfold {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
        })
    }

    /// ASE 파일을 Aseprite로 펼치는 작업.
    pub fn sheet_aseprite(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        tool: &ToolInfo,
    ) -> Result<Self> {
        if let Some(problem) = &tool.problem {
            return Err(problem.clone());
        }
        Ok(Self::SheetAseprite {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            exe: tool.path.clone().unwrap_or_default().into(),
        })
    }

    /// 소리마다 OGG로 바꾸는 작업.
    pub fn ogg(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        (quality, edit): (u8, SoundEdit),
        tool: &ToolInfo,
    ) -> Result<Self> {
        if let Some(problem) = &tool.problem {
            return Err(problem.clone());
        }
        if quality > sound::MAX_QUALITY {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail(format!("품질은 0부터 {}까지입니다", sound::MAX_QUALITY)));
        }
        for id in revision_ids {
            sound::check(&lib.read(|c| revision::get(c, id))?, &edit)?;
        }
        Ok(Self::Ogg {
            project_id: project_id.to_owned(),
            inputs: named(lib, revision_ids)?,
            quality,
            edit,
            exe: tool.path.clone().unwrap_or_default().into(),
        })
    }

    /// 영상에서 고른 그림을 꺼내 묶는 작업.
    pub fn turntable(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        picks: Vec<TurnPick>,
        tool: &ToolInfo,
    ) -> Result<Self> {
        if let Some(problem) = &tool.problem {
            return Err(problem.clone());
        }
        turntable::check(&lib.read(|c| revision::get(c, revision_id))?)?;
        Ok(Self::Turntable {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            picks,
            exe: tool.path.clone().unwrap_or_default().into(),
        })
    }

    /// 모델을 표준 좌표의 GLB로 맞추는 작업. GLB가 아닐 때만 Blender를 찾는다.
    pub fn model(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        options: ModelNormalize,
        tool: impl FnOnce() -> ToolInfo,
        script: &Path,
    ) -> Result<Self> {
        let file = lib.read(|c| revision::get(c, revision_id))?;
        if file.model.is_none() && file.format != "blend" {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
                "{}: 읽을 수 있는 3D 모델이 아닙니다",
                file.file_name
            )));
        }
        let blender = match file.format.as_str() {
            "glb" => None,
            _ => Some(blender(tool(), script)?),
        };
        Ok(Self::Model {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            options: ModelNormalize {
                blender: None,
                lost: vec![],
                skipped: vec![],
                ..options
            },
            blender,
        })
    }

    /// GLB의 삼각형을 `triangles`에 적은 수마다 하나씩 줄이는 작업.
    pub fn reduce(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        triangles: Vec<u32>,
    ) -> Result<Self> {
        let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
        let file = lib.read(|c| revision::get(c, revision_id))?;
        let Some(now) = file.model.filter(|_| file.format == "glb") else {
            return bad("GLB로 바꾼 뒤에 면을 줄일 수 있습니다");
        };
        let fits = |n: &u32| (1..now.triangles).contains(n);
        if triangles.is_empty() || triangles.len() > 8 || !triangles.iter().all(fits) {
            return bad("지금보다 적은 면 수를 골라 주세요");
        }
        Ok(Self::Reduce {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            triangles,
        })
    }

    /// GLB의 면을 새로 짜서 `triangles`개쯤으로 만드는 작업.
    pub fn retopo(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        triangles: u32,
        tool: ToolInfo,
        script: &Path,
    ) -> Result<Self> {
        use studio_processing::mesh::{FEWEST, MOST};
        let bad = |why: String| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
        if lib.read(|c| revision::get(c, revision_id))?.format != "glb" {
            return bad("GLB로 바꾼 뒤에 면을 다시 짤 수 있습니다".into());
        }
        if !(FEWEST..=MOST).contains(&triangles) {
            return bad(format!(
                "면의 수는 {FEWEST}부터 {MOST}까지 고를 수 있습니다"
            ));
        }
        Ok(Self::Retopo {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            triangles,
            blender: blender(tool, script)?,
        })
    }

    /// GLB의 겉면을 텍스처 한 장에 펼치는 작업.
    pub fn unwrap(lib: &Library, project_id: &str, revision_id: &str) -> Result<Self> {
        if lib.read(|c| revision::get(c, revision_id))?.format != "glb" {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("GLB로 바꾼 뒤에 UV를 펼칠 수 있습니다"));
        }
        Ok(Self::Unwrap {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
        })
    }

    /// GLB의 색과 굴곡을 텍스처 한 벌로 굽는 작업.
    pub fn texture(lib: &Library, project_id: &str, revision_id: &str, side: u32) -> Result<Self> {
        texture_side(side)?;
        if lib.read(|c| revision::get(c, revision_id))?.format != "glb" {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("GLB로 바꾼 뒤에 텍스처를 만들 수 있습니다"));
        }
        Ok(Self::Texture {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            side,
        })
    }

    /// 다른 파일의 동작을 GLB에 입히는 작업.
    pub fn motion(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        motion_id: &str,
        clip: u32,
    ) -> Result<Self> {
        let get = |id: &str| lib.read(|c| revision::get(c, id));
        if get(revision_id)?.format != "glb" {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("GLB로 바꾼 뒤에 동작을 입힐 수 있습니다"));
        }
        clip_of(&get(motion_id)?, clip)?;
        let mut both = named(lib, &[revision_id.to_owned(), motion_id.to_owned()])?;
        Ok(Self::Motion {
            project_id: project_id.to_owned(),
            input: both.remove(0),
            motion: both.remove(0),
            clip,
        })
    }

    /// 물건을 몸에 붙이는 작업. 이름은 물건의 에셋에서 가져온다.
    pub fn attach(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        to: ModelAttach,
    ) -> Result<Self> {
        let body = lib.read(|c| revision::get(c, revision_id))?;
        if body.format != "glb" {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(NOT_GLB));
        }
        Ok(Self::Attach {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            to: thing(lib, &body, to)?,
        })
    }

    /// 체형 값으로 몸을 만드는 작업.
    pub fn body(project_id: &str, shape: BodyShape, tool: ToolInfo, script: &Path) -> Result<Self> {
        shape.validate()?;
        Ok(Self::Body {
            project_id: project_id.to_owned(),
            shape,
            blender: blender(tool, script)?,
        })
    }

    /// 모델을 지금 프로젝트 규격의 방향마다 그리는 작업.
    pub fn render(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        RenderChoice { clip, fit, look }: RenderChoice,
        tool: ToolInfo,
        script: &Path,
    ) -> Result<Self> {
        let file = lib.read(|c| revision::get(c, revision_id))?;
        // 앞이 어디이고 1이 몇 m인지는 표준 좌표로 맞춘 GLB에서만 믿을 수 있다.
        if file.model.is_none() || (fit.is_none() && file.format != "glb") {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail("표준 좌표로 맞춘 GLB에서만 그릴 수 있습니다"));
        }
        let clip = clip
            .map(|c| Ok::<_, AppError>((c.clip, clip_of(&file, c.clip)?, c.looped)))
            .transpose()?;
        Ok(Self::Render {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            recipe: picture(lib, project_id, clip, look)?,
            blender: blender(tool, script)?,
            fit: fit.map(|to| ModelNormalize {
                blender: None,
                lost: vec![],
                skipped: vec![],
                ..to
            }),
        })
    }

    /// 그림마다 배경을 지우는 작업.
    pub fn remove_background(
        lib: &Library,
        project_id: &str,
        revision_ids: &[String],
        files: ModelFiles,
    ) -> Result<Self> {
        Ok(Self::RemoveBackground {
            project_id: project_id.to_owned(),
            inputs: named(lib, revision_ids)?,
            files,
        })
    }

    /// 그림 한 장에서 깊이나 면의 방향을 짐작하는 작업.
    pub fn estimate(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        look: RenderLook,
        files: ModelFiles,
    ) -> Result<Self> {
        Ok(Self::Estimate {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            look,
            files,
        })
    }

    /// 묶음의 그림을 맞추는 작업. 전에 맞춘 그림이 아니라 그 바탕에서 다시 시작한다.
    pub fn align(lib: &Library, set_id: &str) -> Result<Self> {
        lib.read(|c| {
            let set = studio_storage::reference::get(c, set_id)?;
            let views = set.views.iter().map(|v| {
                Ok(reference::View {
                    azimuth_deg: v.azimuth_deg,
                    revision_id: asset::detail(c, &v.asset_id)?.row.base_id,
                    label: v.name.clone(),
                })
            });
            let views: Vec<_> = views.collect::<Result<_>>()?;
            if views.is_empty() {
                return Err(
                    AppError::new(ErrorCode::InvalidInput).with_detail("묶음에 그림이 없습니다")
                );
            }
            Ok(Self::Align {
                project_id: set.project_id,
                set_id: set.id,
                name: set.name,
                views,
            })
        })
    }

    /// SVG를 긴 변이 `side`픽셀인 그림으로 그리는 작업.
    pub fn svg_raster(
        lib: &Library,
        project_id: &str,
        revision_id: &str,
        side: u32,
    ) -> Result<Self> {
        let max = Limits::default().max_side;
        if side == 0 || side > max {
            return Err(AppError::new(ErrorCode::InvalidInput)
                .with_detail(format!("긴 변은 1부터 {max}픽셀까지입니다")));
        }
        Ok(Self::SvgRaster {
            project_id: project_id.to_owned(),
            input: named(lib, &[revision_id.to_owned()])?.remove(0),
            side,
        })
    }

    fn kind(&self) -> JobKind {
        match self {
            Self::Import { .. } => JobKind::Import,
            Self::Pipeline { .. }
            | Self::Graph { .. }
            | Self::SheetPack { .. }
            | Self::SheetSplit { .. }
            | Self::Layers { .. }
            | Self::NineSlice { .. }
            | Self::Effect { .. }
            | Self::SheetUnfold { .. }
            | Self::SheetAseprite { .. }
            | Self::SvgRaster { .. }
            | Self::Ogg { .. }
            | Self::Model { .. }
            | Self::Reduce { .. }
            | Self::Retopo { .. }
            | Self::Unwrap { .. }
            | Self::Texture { .. }
            | Self::Motion { .. }
            | Self::Attach { .. }
            | Self::Body { .. }
            | Self::Render { .. }
            | Self::Align { .. }
            | Self::Turntable { .. }
            | Self::Estimate { .. }
            | Self::Template(_)
            | Self::Character(_)
            | Self::RemoveBackground { .. } => JobKind::Pipeline,
            Self::Download { .. } => JobKind::Maintenance,
            Self::Generate { .. } => JobKind::Generate,
            Self::Export { .. } => JobKind::Export,
        }
    }

    fn project_id(&self) -> Option<&str> {
        Some(match self {
            Self::Download { .. } => return None,
            Self::Import { options, .. } => &options.project_id,
            Self::Pipeline { project_id, .. }
            | Self::Graph { project_id, .. }
            | Self::SheetPack { project_id, .. }
            | Self::SheetSplit { project_id, .. }
            | Self::Layers { project_id, .. }
            | Self::NineSlice { project_id, .. }
            | Self::Effect { project_id, .. }
            | Self::SheetUnfold { project_id, .. }
            | Self::SheetAseprite { project_id, .. }
            | Self::SvgRaster { project_id, .. }
            | Self::Generate { project_id, .. }
            | Self::Ogg { project_id, .. }
            | Self::Model { project_id, .. }
            | Self::Reduce { project_id, .. }
            | Self::Retopo { project_id, .. }
            | Self::Unwrap { project_id, .. }
            | Self::Texture { project_id, .. }
            | Self::Motion { project_id, .. }
            | Self::Attach { project_id, .. }
            | Self::Body { project_id, .. }
            | Self::Render { project_id, .. }
            | Self::Align { project_id, .. }
            | Self::Turntable { project_id, .. }
            | Self::Estimate { project_id, .. }
            | Self::RemoveBackground { project_id, .. } => project_id,
            Self::Template(t) => &t.project_id,
            Self::Character(c) => &c.project_id,
            Self::Export { request, .. } => &request.project_id,
        })
    }

    fn labels(&self) -> Vec<String> {
        match self {
            Self::Import { units, .. } => units.iter().map(|u| u.label.clone()).collect(),
            Self::Pipeline { inputs, .. }
            | Self::Ogg { inputs, .. }
            | Self::RemoveBackground { inputs, .. } => {
                inputs.iter().map(|i| i.label.clone()).collect()
            }
            Self::Download { depth, .. } => remote(*depth).map(|f| f.name.to_owned()).into(),
            Self::Export { request, .. } => vec![request.target_dir.clone()],
            Self::Generate { request, .. } => vec![generate::title(&request.prompt, "생성한 그림")],
            Self::SheetPack { name, .. } | Self::Layers { name, .. } | Self::Align { name, .. } => {
                vec![name.clone()]
            }
            Self::SheetSplit { input, .. }
            | Self::NineSlice { input, .. }
            | Self::Effect { input, .. }
            | Self::SheetUnfold { input, .. }
            | Self::SheetAseprite { input, .. }
            | Self::SvgRaster { input, .. }
            | Self::Model { input, .. }
            | Self::Retopo { input, .. }
            | Self::Unwrap { input, .. }
            | Self::Texture { input, .. }
            | Self::Motion { input, .. }
            | Self::Attach { input, .. }
            | Self::Render { input, .. }
            | Self::Turntable { input, .. }
            | Self::Estimate { input, .. } => {
                vec![input.label.clone()]
            }
            Self::Reduce {
                input, triangles, ..
            } => {
                let label = |n| format!("{} 면 {n}개", input.label);
                triangles.iter().map(label).collect()
            }
            Self::Body { shape, .. } => vec![body::name(shape)],
            Self::Template(t) => t.labels(),
            Self::Character(c) => c.labels(),
            Self::Graph { graph, .. } => graph.nodes.iter().map(|n| n.key.clone()).collect(),
        }
    }

    /// 항목 하나를 실행하는 데 필요한 자원. 그래프는 노드마다 따로 정한다.
    fn need(&self, lib: &Library, index: usize) -> Amounts {
        match self {
            Self::Import { units, .. } => import::need(&units[index]),
            Self::Pipeline { files: Some(_), .. } => matte::need(),
            Self::Pipeline { inputs, recipe, .. } => lib
                .read(|c| revision::get(c, &inputs[index % inputs.len()].revision_id))
                .map_or(Amounts::memory(0), |r| {
                    let mut need = pipeline::need(lib, &r.hash, recipe.nodes.iter().map(|n| &n.op));
                    need.memory += sheet::unpack_need(lib, &r.id);
                    need
                }),
            Self::SheetPack { inputs, .. } | Self::Layers { inputs, .. } => {
                sheet::need(lib, inputs)
            }
            Self::SheetSplit { input, .. }
            | Self::NineSlice { input, .. }
            | Self::Effect { input, .. } => sheet::need(lib, std::slice::from_ref(input)),
            Self::SheetUnfold { .. } | Self::SheetAseprite { .. } => sheet::unfold_need(),
            Self::SvgRaster { side, .. } => Amounts::memory(image_memory((*side, *side))),
            Self::Ogg { inputs, .. } => sound::need(lib, &inputs[index].revision_id),
            Self::Model { input, .. } => crate::model::need(lib, &input.revision_id),
            Self::Retopo {
                input, triangles, ..
            } => crate::model::retopo_need(lib, &input.revision_id, *triangles),
            Self::Reduce { input, .. } => crate::model::edit_need(lib, &input.revision_id),
            Self::Unwrap { input, .. } => crate::model::unwrap_need(lib, &input.revision_id),
            Self::Texture { input, side, .. } => {
                crate::model::texture_need(lib, &input.revision_id, *side)
            }
            Self::Motion { input, motion, .. } => {
                let mut need = crate::model::edit_need(lib, &input.revision_id);
                need.memory += crate::model::edit_need(lib, &motion.revision_id).memory;
                need
            }
            Self::Attach { input, to, .. } => {
                let mut need = crate::model::edit_need(lib, &input.revision_id);
                need.memory += crate::model::edit_need(lib, &to.item).memory;
                need
            }
            Self::Body { .. } => body::need(),
            Self::Render { input, recipe, .. } => {
                let mut need = crate::model::need(lib, &input.revision_id);
                need.memory += crate::model::picture_need(recipe);
                need
            }
            Self::RemoveBackground { .. } => matte::need(),
            Self::Estimate { input, .. } => lib
                .read(|c| revision::get(c, &input.revision_id))
                .map_or(Amounts::memory(0), |r| depth::need(lib, &r.hash)),
            Self::Align { views, .. } => reference::need(lib, views),
            Self::Template(t) => t.need(lib, index),
            Self::Character(c) => c.need(lib, index),
            Self::Turntable { input, picks, .. } => {
                turntable::need(lib, &input.revision_id, picks.len())
            }
            Self::Download { .. } | Self::Generate { .. } => Amounts {
                network: 1,
                ..Amounts::memory(0)
            },
            // 파일을 하나씩 쓰고, 작업에 항목이 하나뿐이라 혼자 실행한다.
            Self::Export { .. } | Self::Graph { .. } => Amounts::memory(0),
        }
    }

    /// 사람이 확인한 뒤에 할 항목이 시작하는 번호. 그 앞에 같은 수의 확인할 항목이 있다.
    fn after_review(&self) -> Option<usize> {
        match self {
            Self::Pipeline { inputs, recipe, .. } => {
                recipe.before_review().is_some().then_some(inputs.len())
            }
            _ => None,
        }
    }

    /// 같은 일이면 같은 키가 나온다. 전에 한 것을 다시 쓸 수 있는 항목에만 있다.
    fn cache_key(&self, index: usize) -> Option<String> {
        let work = match self {
            Self::Character(c) => c.work(index)?,
            Self::Pipeline {
                inputs,
                recipe,
                files,
                ..
            } if index < inputs.len() => {
                let before = recipe.before_review()?;
                let model = files.as_ref().map(|f| &f.sha256);
                let from = &inputs[index].revision_id;
                serde_json::to_string(&(from, &before.nodes, model)).ok()?
            }
            _ => return None,
        };
        // 앱이 바뀌면 같은 설정에서도 결과가 달라질 수 있다.
        let all = format!("step-cache/1 {} {work}", env!("CARGO_PKG_VERSION"));
        Some(blake3::hash(all.as_bytes()).to_hex().to_string())
    }

    /// 항목 하나를 실행한다. 결과를 등록할 때 `item.succeed`를 같은 트랜잭션에서 부른다.
    fn run(&self, lib: &Library, services: &Services, index: usize, item: &Item) -> Result<()> {
        match self {
            Self::Import {
                units,
                options,
                ffmpeg,
            } => import_file(lib, &units[index], options, ffmpeg.as_deref(), item)?
                .error_if_rejected(),
            Self::Pipeline {
                project_id,
                inputs,
                recipe,
                files,
            } => {
                let id = &inputs[index % inputs.len()].revision_id;
                let files = files.as_ref();
                match recipe.before_review() {
                    Some(before) if index < inputs.len() => {
                        pipeline::until_review(lib, project_id, id, &before, files, item)
                    }
                    _ => {
                        let whole = recipe.without_review();
                        pipeline::run_order(lib, project_id, id, &whole, files, item)
                    }
                }
                .map(drop)
            }
            Self::Export {
                request,
                plan_hash,
                overwrite,
            } => export::run(lib, request, plan_hash, *overwrite, item).map(drop),
            Self::SheetPack {
                project_id,
                name,
                inputs,
                options,
            } => sheet::pack(lib, project_id, inputs, name, options, item).map(drop),
            Self::SheetSplit {
                project_id,
                input,
                options,
            } => sheet::split(lib, project_id, &input.revision_id, options, item).map(drop),
            Self::Layers {
                project_id,
                name,
                asset_id,
                op,
                ..
            } => parts::run(lib, project_id, (name, asset_id.as_deref()), op, item).map(drop),
            Self::NineSlice {
                project_id,
                input,
                slice,
            } => ui::set(lib, project_id, &input.revision_id, slice, item).map(drop),
            Self::Effect {
                project_id,
                input,
                op,
            } => vfx::set(lib, project_id, &input.revision_id, op, item).map(drop),
            Self::SheetUnfold { project_id, input } => {
                sheet::unfold(lib, project_id, &input.revision_id, item).map(drop)
            }
            Self::SheetAseprite {
                project_id,
                input,
                exe,
            } => sheet::aseprite(lib, project_id, &input.revision_id, exe, item).map(drop),
            Self::SvgRaster {
                project_id,
                input,
                side,
            } => sheet::rasterize(lib, project_id, &input.revision_id, *side, item).map(drop),
            Self::Ogg {
                inputs,
                quality,
                edit,
                exe,
                ..
            } => {
                let id = &inputs[index].revision_id;
                sound::to_ogg(lib, id, (*quality, edit), exe, item).map(drop)
            }
            Self::Model {
                input,
                options,
                blender,
                ..
            } => crate::model::normalize(lib, &input.revision_id, options, blender.as_ref(), item)
                .map(drop),
            Self::Reduce {
                input, triangles, ..
            } => crate::model::reduce(lib, &input.revision_id, triangles[index], item).map(drop),
            Self::Retopo {
                input,
                triangles,
                blender,
                ..
            } => crate::model::retopo(lib, &input.revision_id, *triangles, blender, item).map(drop),
            Self::Unwrap { input, .. } => {
                crate::model::unwrap(lib, &input.revision_id, item).map(drop)
            }
            Self::Texture { input, side, .. } => {
                crate::model::texture(lib, &input.revision_id, *side, item).map(drop)
            }
            Self::Motion {
                input,
                motion,
                clip,
                ..
            } => crate::model::dress(lib, &input.revision_id, &motion.revision_id, *clip, item)
                .map(drop),
            Self::Attach { input, to, .. } => {
                crate::model::attach(lib, &input.revision_id, to, item).map(drop)
            }
            Self::Body {
                project_id,
                shape,
                blender,
            } => body::make(lib, project_id, shape, blender, item).map(drop),
            Self::Render {
                project_id,
                input,
                recipe,
                blender,
                fit,
            } => {
                let id = &input.revision_id;
                match fit {
                    Some(fit) => crate::model::fit_and_render(
                        lib, project_id, id, fit, recipe, blender, item,
                    ),
                    None => crate::model::render(lib, project_id, id, recipe, blender, item),
                }
                .map(drop)
            }
            Self::RemoveBackground {
                project_id,
                inputs,
                files,
            } => matte::remove(lib, project_id, &inputs[index].revision_id, files, item).map(drop),
            Self::Turntable {
                project_id,
                input,
                picks,
                exe,
            } => {
                let from = (&**project_id, &*input.revision_id);
                turntable::split(lib, from, &new_id(), picks, exe, item).map(drop)
            }
            Self::Template(t) => t.run(lib, index, item),
            Self::Character(c) => c.run(lib, index, item),
            Self::Estimate {
                project_id,
                input,
                look,
                files,
            } => depth::estimate(lib, project_id, &input.revision_id, *look, files, item).map(drop),
            Self::Align { set_id, views, .. } => {
                reference::align(lib, set_id, views, item).map(drop)
            }
            Self::Generate {
                account,
                project_id,
                category,
                request,
                ..
            } => {
                let provider = services.connect(request.service)?;
                let at = (&**project_id, *category);
                generate::run(lib, &*provider, at, (request, account), item).map(drop)
            }
            Self::Download {
                folder,
                approved,
                depth,
            } => {
                let file = &remote(*depth)[index];
                file.approved(approved)?.fetch(folder, &item.cancel)?;
                let output = JobOutput::Model {
                    name: file.name.to_owned(),
                };
                lib.write(|tx| item.succeed(tx, &output))
            }
            Self::Graph { .. } => Err(AppError::new(ErrorCode::Internal)
                .with_detail("그래프는 항목으로 나눠 실행하지 않습니다")),
        }
    }
}

/// 받을 파일. 깊이 모델이거나 배경 제거 모델이다.
fn remote(depth: bool) -> [model::Remote; 2] {
    if depth {
        model::depth()
    } else {
        model::background()
    }
}

/// 작업 화면에 보여 줄 파일 이름을 함께 적는다. 사람이 먼저 보아야 하는 것이면 까닭을 알린다.
fn named(lib: &Library, revision_ids: &[String]) -> Result<Vec<PipelineInput>> {
    lib.read(|c| {
        let one = |id: &String| {
            let from = revision::get(c, id)?;
            crate::model::reviewed(&from)?;
            Ok(PipelineInput {
                revision_id: id.clone(),
                label: from.file_name,
            })
        };
        revision_ids.iter().map(one).collect()
    })
}

type Sink = Box<dyn Fn(JobEvent) + Send + Sync>;

struct Shared {
    lib: Arc<Library>,
    services: Arc<Services>,
    scheduler: Scheduler,
    cancels: Mutex<HashMap<String, Cancel>>,
    closing: AtomicBool,
    sink: Sink,
}

/// 작업은 차례로 하나씩, 작업 안의 항목은 동시에 실행한다. 버리면 실행 중인 작업을 멈추고, 그 작업은 다음 시작 때
/// `interrupted`로 나타난다.
pub struct Jobs {
    shared: Arc<Shared>,
    queue: Option<mpsc::Sender<String>>,
    worker: Option<JoinHandle<()>>,
}

impl Jobs {
    /// 유료 서비스에 연결하지 않는다.
    pub fn start(
        lib: Arc<Library>,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        let offline = Services::testing("");
        Self::start_with(lib, offline.into(), Amounts::limits(), sink)
    }

    pub fn start_with(
        lib: Arc<Library>,
        services: Arc<Services>,
        limits: Amounts,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        lib.write(|tx| job::recover(tx))?;
        // 지난번에 갑자기 꺼졌으면 외부 프로그램에 준 사본이 남아 있다.
        let work = lib.root().join("work");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work)?;
        // 그림 하나를 나눠 계산하는 스레드도 같은 수로 줄인다. 이미 정해져 있으면 그대로 쓴다.
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(limits.threads as usize)
            .build_global();
        let shared = Arc::new(Shared {
            lib,
            services,
            scheduler: Scheduler::new(limits),
            cancels: Mutex::default(),
            closing: AtomicBool::new(false),
            sink: Box::new(sink),
        });
        let (queue, waiting) = mpsc::channel::<String>();
        let worker = std::thread::Builder::new().name("jobs".into()).spawn({
            let shared = shared.clone();
            move || {
                for id in waiting {
                    if shared.closing.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Err(e) = shared.run(&id) {
                        shared.abandon(&id, &e);
                    }
                    shared.cancels().remove(&id);
                }
            }
        })?;
        Ok(Self {
            shared,
            queue: Some(queue),
            worker: Some(worker),
        })
    }

    pub fn submit(&self, spec: &JobSpec) -> Result<String> {
        let labels = spec.labels();
        if labels.is_empty() {
            return Err(
                AppError::new(ErrorCode::InvalidInput).with_detail("처리할 항목이 없습니다")
            );
        }
        let json = serde_json::to_string(spec)?;
        let id = if let JobSpec::Graph {
            project_id,
            graph: g,
        } = spec
        {
            graph::check(g, &PixelNodes(&self.shared.lib))?;
            self.shared
                .lib
                .write(|tx| job::create_graph(tx, project_id, &json, g.rows()))?
        } else if let (Some(first), Some(project)) = (spec.after_review(), spec.project_id()) {
            let keys: Vec<_> = (0..first * 2).map(|i| i.to_string()).collect();
            let nodes = keys.iter().enumerate().map(|(i, key)| {
                let rest = spec.kind().as_str();
                let kind = if i < first { job::UNTIL_REVIEW } else { rest };
                (key.as_str(), kind, 1)
            });
            self.shared
                .lib
                .write(|tx| job::create_graph(tx, project, &json, nodes))?
        } else {
            self.shared.lib.write(|tx| {
                let id = job::create(tx, spec.kind(), spec.project_id(), &json, labels.len())?;
                if let JobSpec::Generate {
                    request,
                    approved_micros,
                    ..
                } = spec
                {
                    paid::approve(tx, &job::nodes(tx, &id)?[0].id, request, *approved_micros)?;
                }
                Ok(id)
            })?
        };
        self.enqueue(&id)?;
        Ok(id)
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        if self.shared.lib.write(|tx| job::cancel_queued(tx, id))? {
            let job = self.get(id)?;
            self.shared.emit(
                id,
                JobState::Cancelled,
                None,
                job.succeeded + job.failed,
                job.total,
            );
        } else if let Some(cancel) = self.shared.cancels().get(id) {
            cancel.cancel();
        }
        Ok(())
    }

    /// 성공하지 못한 항목만 다시 실행한다.
    pub fn retry(&self, id: &str) -> Result<()> {
        self.shared.lib.write(|tx| job::requeue(tx, id))?;
        self.enqueue(id)
    }

    /// 기다리던 항목을 `rejected`만 빼고 이어서 한다.
    pub fn decide(&self, id: &str, rejected: &[String]) -> Result<()> {
        self.shared.lib.write(|tx| job::decide(tx, id, rejected))?;
        self.enqueue(id)
    }

    /// 확인을 기다리는 항목이 멈춘 곳까지 한 그림. 그림이 아니라 모델이면 없다.
    pub fn picture(&self, id: &str, key: &str) -> Result<Option<RgbaImage>> {
        let lib = &self.shared.lib;
        let (graph, nodes) = lib.read(|c| Ok((job::graph(c, id)?, job::nodes(c, id)?)))?;
        let waits = |n: &job::Node| n.key == key && n.state == NodeState::AwaitingReview;
        let made = nodes.into_iter().find(waits).and_then(|n| n.output);
        let Some(JobOutput::Revision { revision_id, .. }) = made else {
            return Err(ErrorCode::InvalidState.into());
        };
        let before = match serde_json::from_str(&graph)? {
            JobSpec::Pipeline { recipe, .. } => recipe.before_review(),
            _ => None,
        };
        let shown = |before| pipeline::paused(lib, &revision_id, &before);
        before.map(shown).transpose()
    }

    pub fn get(&self, id: &str) -> Result<Job> {
        self.shared.lib.read(|c| job::get(c, id))
    }

    pub fn list(&self, limit: u32) -> Result<Vec<Job>> {
        self.shared.lib.read(|c| job::list(c, limit))
    }

    pub fn items(&self, id: &str) -> Result<Vec<JobItem>> {
        let (graph, mut nodes) = self
            .shared
            .lib
            .read(|c| Ok((job::graph(c, id)?, job::nodes(c, id)?)))?;
        let spec: JobSpec = serde_json::from_str(&graph)?;
        if let Some(first) = spec.after_review() {
            // 확인한 것은 이어서 하는 쪽의 상태를 보여 준다. 이름은 확인할 때 쓰는 앞의 것이다.
            let rest = nodes.split_off(first);
            for (node, rest) in nodes.iter_mut().zip(rest) {
                if node.state == NodeState::Succeeded {
                    let key = std::mem::take(&mut node.key);
                    *node = job::Node { key, ..rest };
                }
            }
        }
        Ok(nodes
            .into_iter()
            .zip(spec.labels())
            .map(|(n, label)| JobItem {
                key: n.key,
                label,
                state: n.state,
                attempts: n.attempts,
                error: n.error,
                output: n.output,
                reused: n.reused_from.is_some(),
            })
            .collect())
    }

    fn enqueue(&self, id: &str) -> Result<()> {
        self.shared
            .cancels()
            .insert(id.to_owned(), Cancel::default());
        self.queue
            .as_ref()
            .and_then(|q| q.send(id.to_owned()).ok())
            .ok_or_else(|| {
                AppError::new(ErrorCode::Internal).with_detail("작업 실행기가 멈췄습니다")
            })
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Relaxed);
        self.shared.cancels().values().for_each(Cancel::cancel);
        self.queue = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Shared {
    fn cancels(&self) -> MutexGuard<'_, HashMap<String, Cancel>> {
        self.cancels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, id: &str, state: JobState, step: Option<String>, done: u32, total: u32) {
        (self.sink)(JobEvent {
            job_id: id.to_owned(),
            state,
            done,
            total,
            step,
        });
    }

    fn run(self: &Arc<Self>, id: &str) -> Result<()> {
        if !self.lib.write(|tx| job::claim(tx, id))? {
            return Ok(()); // 기다리는 동안 취소되었다.
        }
        let cancel = self.cancels().get(id).cloned().unwrap_or_default();
        let (graph, mut nodes) = self
            .lib
            .read(|c| Ok((job::graph(c, id)?, job::nodes(c, id)?)))?;
        let spec: JobSpec = serde_json::from_str(&graph)?;
        // 끝난 수를 알리면서 센다. 확인하는 작업은 앞과 뒤를 따로 센다.
        let count = |nodes: &[job::Node]| {
            let ended = |n: &&job::Node| n.state == NodeState::Succeeded;
            let total = nodes.len() as u32;
            let mut done = nodes.iter().filter(ended).count() as u32;
            let mut throttle = Throttle::default();
            self.emit(id, JobState::Running, None, done, total);
            move || {
                done += 1;
                if throttle.allow(Instant::now()) {
                    self.emit(id, JobState::Running, None, done, total);
                }
            }
        };
        let context = Context {
            lib: &self.lib,
            scheduler: &self.scheduler,
            cancel: &cancel,
            closing: &self.closing,
        };
        let total = nodes.len() as u32;
        let state = if let JobSpec::Graph { graph, .. } = &spec {
            // ponytail: 지금은 AI 노드가 없어 고를 것이 없다. T2-13에서 사용자의 선택을 넘긴다.
            let choices = BTreeMap::new();
            graph::run(
                context,
                id,
                graph,
                &PixelNodes(&self.lib),
                &choices,
                &mut count(&nodes),
            )?
            .state
        } else if let JobSpec::Template(_) | JobSpec::Character(_) = spec {
            // 앞 단계의 결과로 다음 단계를 한다. 안 되면 거기서 멈추고, 다시 하면 거기서 잇는다.
            let mut tick = count(&nodes);
            let mut state = JobState::Succeeded;
            for (at, (node, label)) in (0..).zip(nodes.into_iter().zip(spec.labels())) {
                if node.state == NodeState::Skipped {
                    state = JobState::Cancelled;
                }
                if node.state != NodeState::Pending {
                    continue;
                }
                // 확인하고 그만두기로 했다.
                if state == JobState::Cancelled {
                    self.lib.write(|tx| job::skip(tx, &node.id))?;
                    continue;
                }
                let report = self.step(id, label, at, total);
                report(None, 0, 1);
                let step = vec![node];
                state = run_items(
                    context,
                    &self.services,
                    id,
                    &spec,
                    step,
                    Some(report),
                    &mut tick,
                )?;
                let waits = |n: &job::Node| n.state == NodeState::AwaitingReview;
                if self.lib.read(|c| job::nodes(c, id))?.iter().any(waits) {
                    state = JobState::AwaitingReview;
                }
                if state != JobState::Succeeded {
                    break;
                }
            }
            state
        } else if let Some(first) = spec.after_review() {
            let rest = nodes.split_off(first);
            let go = |nodes, tick: &mut dyn FnMut()| {
                run_items(context, &self.services, id, &spec, nodes, None, tick)
            };
            let mut state = JobState::Succeeded;
            if nodes.iter().any(|n| n.state == NodeState::Pending) {
                let mut tick = count(&nodes);
                state = go(nodes, &mut tick)?;
            }
            let mut tick = count(&rest);
            let seen = self.lib.read(|c| job::nodes(c, id))?;
            let mut ready = vec![];
            for (seen, node) in seen.iter().zip(rest) {
                match seen.state {
                    NodeState::Succeeded => ready.push(node),
                    NodeState::Skipped | NodeState::Failed => {
                        self.lib.write(|tx| job::skip(tx, &node.id))?;
                    }
                    _ => {}
                }
            }
            if state != JobState::Cancelled {
                state = go(ready, &mut tick)?;
            }
            // 여러 번에 나눠 하므로 이번에 한 것만 보지 않고 모두 본다.
            let now = self.lib.read(|c| job::nodes(c, id))?;
            let any = |want| now.iter().any(|n| n.state == want);
            match state {
                JobState::Cancelled => state,
                _ if any(NodeState::AwaitingReview) => JobState::AwaitingReview,
                _ if any(NodeState::Failed) => JobState::Failed,
                _ if any(NodeState::Succeeded) => JobState::Succeeded,
                _ => JobState::Cancelled,
            }
        } else {
            let report = (total == 1).then(|| self.report(id));
            let mut tick = count(&nodes);
            run_items(context, &self.services, id, &spec, nodes, report, &mut tick)?
        };
        // 앱을 닫는 중이면 기록을 그대로 두고 다음 시작 때 복구한다.
        if state == JobState::Cancelled && self.closing.load(Ordering::Relaxed) {
            return Ok(());
        }
        let job = self.lib.write(|tx| {
            job::finish(tx, id, state)?;
            job::get(tx, id)
        })?;
        self.emit(id, state, None, job.succeeded + job.failed, job.total);
        Ok(())
    }

    /// 하나뿐인 항목이 어디까지 했는지 알린다. 마지막은 줄이지 않고 꼭 알린다.
    fn report(self: &Arc<Self>, id: &str) -> Report {
        let (shared, id) = (self.clone(), id.to_owned());
        let throttle = Mutex::new(Throttle::default());
        Arc::new(move |step, done, total| {
            let mut throttle = throttle.lock().unwrap_or_else(PoisonError::into_inner);
            if throttle.allow(Instant::now()) || done == total {
                shared.emit(&id, JobState::Running, step, done, total);
            }
        })
    }

    /// 여러 단계 가운데 `at`번째에서 무엇을 얼마나 했는지 알린다.
    fn step(self: &Arc<Self>, id: &str, label: String, at: u32, steps: u32) -> Report {
        let (shared, id) = (self.clone(), id.to_owned());
        let throttle = Mutex::new(Throttle::default());
        Arc::new(move |_, done, total| {
            let mut throttle = throttle.lock().unwrap_or_else(PoisonError::into_inner);
            if throttle.allow(Instant::now()) || done == total {
                let part = match total > 1 {
                    true => format!("{label} ({done}/{total})"),
                    false => label.clone(),
                };
                shared.emit(&id, JobState::Running, Some(part), at, steps);
            }
        })
    }

    /// 항목이 아니라 실행기 자체가 실패했다. 라이브러리에 쓸 수 없을 때라 기록도 실패할 수 있다.
    fn abandon(&self, id: &str, error: &AppError) {
        tracing::error!(job = id, %error, "작업을 중단했습니다");
        let _ = self.lib.write(|tx| job::finish(tx, id, JobState::Failed));
        self.emit(id, JobState::Failed, None, 0, 0);
    }
}

/// 전에 같은 일을 해서 만든 것이 남아 있으면 그것으로 끝낸다.
fn reuse(lib: &Library, spec: &JobSpec, node: &job::Node) -> Result<bool> {
    let Some(key) = spec.cache_key(node.index) else {
        return Ok(false);
    };
    let kept = |made: &job::Cached| {
        let JobOutput::Revision { revision_id, .. } = &made.output else {
            return false;
        };
        let file = lib.read(|c| {
            let r = revision::get(c, revision_id)?;
            Ok((!asset::detail(c, &r.asset_id)?.deleted).then_some(r.hash))
        });
        matches!(file, Ok(Some(hash)) if lib.read_blob(&hash).is_ok())
    };
    let found = lib.read(|c| job::cached(c, &key))?.filter(kept);
    lib.write(|tx| match &found {
        Some(made) => job::reuse(tx, &node.id, made),
        None => job::set_cache_key(tx, &node.id, &key),
    })?;
    Ok(found.is_some())
}

/// 서로 상관없는 항목을 상한 안에서 동시에 실행한다.
fn run_items(
    context: Context<'_>,
    services: &Services,
    job_id: &str,
    spec: &JobSpec,
    nodes: Vec<job::Node>,
    report: Option<Report>,
    tick: &mut dyn FnMut(),
) -> Result<JobState> {
    let mut left = VecDeque::new();
    for n in nodes {
        if n.state != NodeState::Pending {
            continue;
        }
        if reuse(context.lib, spec, &n)? {
            tick();
        } else {
            left.push_back((left.len(), n));
        }
    }
    let turns = Arc::<Turns>::default();
    let (mut failed, mut stopped) = (false, false);
    context.scheduler.run(
        left,
        |(_, node): &(usize, job::Node)| spec.need(context.lib, node.index),
        |(at, node)| {
            let turn = Arc::new(Turn::new(turns.clone(), at));
            context.attempt(&node.id, true, |attempt| {
                let item = Item {
                    job_id: Some(job_id.to_owned()),
                    attempt: Some(attempt.clone()),
                    cancel: context.cancel.clone(),
                    turn: Some(turn.clone()),
                    report: report.clone(),
                    more: false,
                };
                spec.run(context.lib, services, node.index, &item)
            })
        },
        |ended, queue| {
            match ended {
                Ended::Stopped => {
                    stopped = true;
                    queue.clear();
                    return Ok(());
                }
                Ended::Failed => failed = true,
                Ended::Done(()) => {}
            }
            tick();
            Ok(())
        },
    )?;
    Ok(match (stopped, failed) {
        (true, _) => JobState::Cancelled,
        (false, true) => JobState::Failed,
        (false, false) => JobState::Succeeded,
    })
}

/// 진행 이벤트를 초당 10회 이하로 줄인다. 상태가 바뀌는 이벤트에는 쓰지 않는다.
#[derive(Default)]
struct Throttle(Option<Instant>);

impl Throttle {
    fn allow(&mut self, now: Instant) -> bool {
        let ok = self
            .0
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(100));
        if ok {
            self.0 = Some(now);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    use studio_adapters::{mock::Server, provider::Secret};
    use studio_core::{
        AlphaMode, Service,
        recipe::{AlphaClean, BackgroundCut, CropTrim, Despeckle, Op, Review},
    };
    use studio_core::{Category, ImportOutcome, JobOutput, SourceInfo, SourceOrigin};
    use studio_processing::{Rgba, RgbaImage, encode_png};
    use studio_storage::project;

    struct Env {
        dir: tempfile::TempDir,
        project: String,
    }

    impl Env {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let lib = Library::create(&dir.path().join("lib")).unwrap();
            let project = lib.write(|tx| project::create(tx, "시험", "")).unwrap().id;
            Self { dir, project }
        }
        fn open(&self) -> Arc<Library> {
            Arc::new(Library::open(&self.dir.path().join("lib")).unwrap())
        }
        /// 서로 다른 그림 `n`장.
        fn pictures(&self, n: u32) -> Vec<PathBuf> {
            (0..n)
                .map(|i| {
                    let im = RgbaImage::from_pixel(4, 4, Rgba([i as u8, (i >> 8) as u8, 1, 255]));
                    let path = self.dir.path().join(format!("{i}.png"));
                    fs::write(&path, encode_png(&im).unwrap()).unwrap();
                    path
                })
                .collect()
        }
        fn spec(&self, paths: Vec<PathBuf>) -> JobSpec {
            JobSpec::Import {
                units: paths.into_iter().map(Unit::from).collect(),
                options: ImportOptions {
                    project_id: self.project.clone(),
                    category: Category::Prop,
                    source: SourceInfo {
                        origin: SourceOrigin::Unknown,
                        url: None,
                        creator: None,
                        tool: None,
                        tool_version: None,
                    },
                    keep_unreadable: false,
                    handoff: None,
                },
                ffmpeg: None,
            }
        }
    }

    fn count(lib: &Library, table: &str) -> u32 {
        lib.read(|c| Ok(c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?))
            .unwrap()
    }

    fn start(lib: &Arc<Library>) -> (Jobs, mpsc::Receiver<JobEvent>) {
        let (tx, rx) = mpsc::channel();
        (
            Jobs::start(lib.clone(), move |e| drop(tx.send(e))).unwrap(),
            rx,
        )
    }

    fn wait(rx: &mpsc::Receiver<JobEvent>) -> JobEvent {
        loop {
            let e = rx
                .recv_timeout(Duration::from_secs(30))
                .expect("작업이 끝나지 않았다");
            if !matches!(e.state, JobState::Queued | JobState::Running) {
                return e;
            }
        }
    }

    fn folder_is_empty(lib: &Library, name: &str) -> bool {
        fs::read_dir(lib.root().join(name))
            .unwrap()
            .next()
            .is_none()
    }

    #[test]
    fn failed_items_do_not_stop_others_and_retry_runs_only_them() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let mut paths = env.pictures(3);
        let late = env.dir.path().join("나중에.png");
        paths.insert(1, late.clone());
        let id = jobs.submit(&env.spec(paths)).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Failed, 4, 4));
        let items = jobs.items(&id).unwrap();
        assert_eq!(items[1].label, "나중에.png");
        assert_eq!(items[1].state, NodeState::Failed);
        assert_eq!(items[1].error.as_ref().unwrap().code, ErrorCode::Io);
        assert_eq!(items[1].output, None);
        let Some(JobOutput::Import(report)) = &items[0].output else {
            panic!("파일별 보고서가 남아야 한다: {:?}", items[0]);
        };
        assert_eq!(report.outcome, studio_core::ImportOutcome::Imported);
        assert!(report.asset_id.is_some());
        assert_eq!(count(&lib, "asset"), 3);

        fs::copy(env.dir.path().join("0.png"), &late).unwrap();
        fs::write(&late, encode_png(&RgbaImage::new(9, 9)).unwrap()).unwrap();
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        let items = jobs.items(&id).unwrap();
        assert_eq!(
            items.iter().map(|i| i.attempts).collect::<Vec<_>>(),
            [1, 2, 1, 1]
        );
        assert_eq!(count(&lib, "asset"), 4);
        assert_eq!(jobs.retry(&id).unwrap_err().code, ErrorCode::InvalidState);
    }

    #[test]
    fn tc_m18_09_unapproved_download_job_fails_before_any_request() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let folder = env.dir.path().join("models");
        let spec = JobSpec::Download {
            folder: folder.clone(),
            approved: BTreeSet::new(),
            depth: true,
        };
        let id = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        for item in jobs.items(&id).unwrap() {
            assert_eq!(item.error.unwrap().code, ErrorCode::ApprovalNeeded);
        }
        assert!(!folder.exists());
    }

    #[test]
    fn tc_m19_02_cancel_leaves_no_output_or_temporary_files() {
        let env = Env::new();
        let lib = env.open();
        // 첫 진행 이벤트가 온 순간, 즉 첫 항목을 시작하기 전에 취소한다.
        let (tx, rx) = mpsc::channel();
        let slot: Arc<Mutex<Option<Arc<Jobs>>>> = Arc::default();
        let seen = slot.clone();
        let jobs = Arc::new(
            Jobs::start(lib.clone(), move |e: JobEvent| {
                if e.state == JobState::Running
                    && let Some(jobs) = seen.lock().unwrap().as_ref()
                {
                    jobs.cancel(&e.job_id).unwrap();
                }
                drop(tx.send(e));
            })
            .unwrap(),
        );
        *slot.lock().unwrap() = Some(jobs.clone());
        let id = jobs.submit(&env.spec(env.pictures(5))).unwrap();
        assert_eq!(wait(&rx).state, JobState::Cancelled);
        assert_eq!(
            (
                count(&lib, "asset"),
                count(&lib, "blob"),
                count(&lib, "import_journal")
            ),
            (0, 0, 0)
        );
        assert!(folder_is_empty(&lib, "staging") && folder_is_empty(&lib, "work"));
        assert_eq!(jobs.get(&id).unwrap().state, JobState::Cancelled);

        // 취소한 작업도 다시 실행할 수 있다.
        *slot.lock().unwrap() = None;
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(count(&lib, "asset"), 5);
    }

    #[test]
    fn closing_the_app_marks_running_and_waiting_jobs_interrupted() {
        let env = Env::new();
        let lib = env.open();
        let (first, second) = {
            let (jobs, rx) = start(&lib);
            let first = jobs.submit(&env.spec(env.pictures(300))).unwrap();
            let second = jobs.submit(&env.spec(env.pictures(2))).unwrap();
            rx.recv().unwrap();
            (first, second)
        };
        let done = count(&lib, "asset");
        assert!(done < 300);
        let (jobs, rx) = start(&lib);
        for id in [&first, &second] {
            assert_eq!(jobs.get(id).unwrap().state, JobState::Interrupted);
        }
        jobs.retry(&first).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(
            count(&lib, "asset"),
            300,
            "이미 끝난 항목을 다시 등록하지 않는다"
        );
    }

    #[test]
    fn pipeline_job_converts_each_input_once() {
        use crate::testing::Env;
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let source = || Env::source(SourceOrigin::SelfMade);
        let ids: Vec<_> = (0..3)
            .map(|i| {
                env.import(&format!("{i}.png"), &Env::picture(i), source())
                    .1
            })
            .collect();
        let (jobs, rx) = start(&env.lib);
        let before = env.count("revision");
        let spec = JobSpec::pipeline(&env.lib, &env.project, &ids, recipe.clone(), None).unwrap();
        let id = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(env.count("revision"), before + 3);
        let item = jobs.items(&id).unwrap().remove(2);
        assert_eq!(item.label, "2.png");
        let Some(JobOutput::Revision {
            revision_id,
            asset_id,
        }) = item.output
        else {
            panic!("만든 리비전을 알 수 있어야 한다");
        };
        let made = env.lib.read(|c| revision::get(c, &revision_id)).unwrap();
        assert_eq!(asset_id.as_ref(), Some(&made.asset_id));
        assert_eq!(made.parent_id.as_ref(), Some(&ids[2]));
        let e =
            JobSpec::pipeline(&env.lib, &env.project, &["없음".into()], recipe, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }

    /// 배경을 지운 뒤에 멈추고, 이어서 둘레를 자르는 순서.
    fn pausing(more: Vec<(&str, Op)>) -> Recipe {
        let mut steps = vec![
            ("cut", Op::BackgroundCut(BackgroundCut {})),
            ("review", Op::Review(Review {})),
        ];
        steps.extend(more);
        Recipe::chain(None, steps)
    }
    fn trim() -> (&'static str, Op) {
        ("trim", Op::CropTrim(CropTrim {}))
    }
    fn states(jobs: &Jobs, id: &str) -> Vec<NodeState> {
        let items = jobs.items(id).unwrap();
        items.into_iter().map(|i| i.state).collect()
    }

    #[test]
    fn tc_m17_05_a_paused_job_waits_through_a_restart_and_goes_on_when_approved() {
        use crate::testing::Env;
        use NodeState::{AwaitingReview, Skipped, Succeeded};
        let mut env = Env::new();
        let ids: Vec<_> = (0..3)
            .map(|i| {
                let source = Env::source(SourceOrigin::SelfMade);
                env.import(&format!("{i}.png"), &Env::picture(i), source).1
            })
            .collect();
        let before = env.count("revision");
        let recipe = pausing(vec![trim()]);
        let spec = JobSpec::pipeline(&env.lib, &env.project, &ids, recipe, None).unwrap();
        let (jobs, rx) = start(&env.lib);
        let id = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::AwaitingReview);
        assert_eq!(env.count("revision"), before, "아직 결과를 만들지 않는다");
        let waiting = [AwaitingReview; 3];
        assert_eq!(states(&jobs, &id), waiting, "그림 하나가 항목 하나다");
        let count = |jobs: &Jobs| {
            let job = jobs.get(&id).unwrap();
            (job.succeeded, job.failed, job.total)
        };
        assert_eq!(count(&jobs), (0, 0, 3), "아직 끝난 그림이 없다");

        // 앱을 껐다 켜도 그대로 기다린다.
        drop(jobs);
        env.reopen();
        let (jobs, rx) = start(&env.lib);
        assert_eq!(jobs.get(&id).unwrap().state, JobState::AwaitingReview);
        assert_eq!(states(&jobs, &id), waiting);
        let shown = jobs.picture(&id, "1").unwrap().unwrap();
        assert_eq!(shown.dimensions(), (100, 160), "멈춘 곳까지 한 그림을 본다");
        assert!(jobs.picture(&id, "4").is_err());

        // 1번만 빼고 이어서 한다.
        jobs.decide(&id, &["1".into()]).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Succeeded, 2, 3));
        assert_eq!(states(&jobs, &id), [Succeeded, Skipped, Succeeded]);
        assert_eq!(count(&jobs), (2, 0, 3));
        assert_eq!(env.count("revision"), before + 2);
        let Some(JobOutput::Revision { revision_id, .. }) = &jobs.items(&id).unwrap()[2].output
        else {
            panic!("만든 것이 없다")
        };
        let made = env.lib.read(|c| revision::get(c, revision_id)).unwrap();
        assert_eq!(made.parent_id.as_ref(), Some(&ids[2]));
        let whole = Recipe::chain(
            None,
            vec![("cut", Op::BackgroundCut(BackgroundCut {})), trim()],
        );
        assert_eq!(made.recipe, Some(whole), "멈추지 않고 만든 것과 같다");
        let e = jobs.decide(&id, &[]).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidState, "이미 끝났다");
    }

    #[test]
    fn a_job_stops_when_nothing_is_approved_and_can_ask_again() {
        use crate::testing::Env;
        let env = Env::new();
        let source = Env::source(SourceOrigin::SelfMade);
        let from = env.import("a.png", &Env::picture(1), source).1;
        let recipe = pausing(vec![trim()]);
        let spec = JobSpec::pipeline(&env.lib, &env.project, &[from], recipe, None).unwrap();
        let (jobs, rx) = start(&env.lib);
        let id = jobs.submit(&spec).unwrap();
        wait(&rx);
        jobs.decide(&id, &["0".into()]).unwrap();
        assert_eq!(wait(&rx).state, JobState::Cancelled);
        assert_eq!(states(&jobs, &id), [NodeState::Skipped]);
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::AwaitingReview);
    }

    /// 멈춘 곳 앞이 그대로면 이미 확인한 그림이다. 뒤의 단계만 고쳐 다시 할 때 또 묻지 않는다.
    #[test]
    fn what_was_already_approved_is_not_asked_again() {
        use crate::testing::Env;
        let env = Env::new();
        let [a, b] = [1, 2].map(|i| {
            let source = Env::source(SourceOrigin::SelfMade);
            env.import(&format!("{i}.png"), &Env::picture(i), source).1
        });
        let (jobs, rx) = start(&env.lib);
        let go = |ids: &[&String], recipe: Recipe| {
            let ids: Vec<_> = ids.iter().map(|id| (*id).clone()).collect();
            let spec = JobSpec::pipeline(&env.lib, &env.project, &ids, recipe, None).unwrap();
            let id = jobs.submit(&spec).unwrap();
            (wait(&rx).state, id)
        };
        let (_, id) = go(&[&a], pausing(vec![trim()]));
        // 아직 정하지 않은 것은 다시 묻는다.
        assert_eq!(go(&[&a], pausing(vec![])).0, JobState::AwaitingReview);
        jobs.decide(&id, &[]).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);

        let dots = ("despeckle", Op::Despeckle(Despeckle {}));
        let (state, id) = go(&[&a, &b], pausing(vec![trim(), dots]));
        assert_eq!(state, JobState::AwaitingReview, "새 그림만 묻는다");
        use NodeState::{AwaitingReview, Succeeded};
        let now = [Succeeded, AwaitingReview];
        assert_eq!(states(&jobs, &id), now, "확인한 그림은 먼저 끝까지 한다");
        let made = jobs.items(&id).unwrap().remove(0).output;
        let Some(JobOutput::Revision { revision_id, .. }) = made else {
            panic!("만든 것이 없다")
        };
        assert_ne!(revision_id, a, "넣은 그림이 아니라 만든 그림을 연다");

        // 앞의 단계를 바꾸면 다른 그림이라 다시 묻는다.
        let clean = |threshold| {
            let mode = AlphaMode::Binary;
            ("alpha", Op::AlphaClean(AlphaClean { threshold, mode }))
        };
        let look = ("review", Op::Review(Review {}));
        let changed = Recipe::chain(None, vec![clean(9), look, trim()]);
        assert_eq!(go(&[&a], changed).0, JobState::AwaitingReview);
    }

    #[test]
    fn a_picture_that_fails_before_the_pause_does_not_hold_the_others() {
        use crate::testing::Env;
        let env = Env::new();
        let source = || Env::source(SourceOrigin::SelfMade);
        let good = env.import("a.png", &Env::picture(1), source()).1;
        let empty = encode_png(&RgbaImage::new(8, 8)).unwrap();
        let bad = env.import("빈 그림.png", &empty, source()).1;
        let look = ("review", Op::Review(Review {}));
        let recipe = Recipe::chain(None, vec![trim(), look]);
        let ids = [good, bad];
        let spec = JobSpec::pipeline(&env.lib, &env.project, &ids, recipe, None).unwrap();
        let (jobs, rx) = start(&env.lib);
        let id = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::AwaitingReview);
        jobs.decide(&id, &[]).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        use NodeState::{Failed, Succeeded};
        assert_eq!(states(&jobs, &id), [Succeeded, Failed]);
        let job = jobs.get(&id).unwrap();
        assert_eq!((job.succeeded, job.failed, job.total), (1, 1, 2));
    }

    #[test]
    fn tc_m19_04_only_failed_items_run_again() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let mut paths = env.pictures(97);
        let late: Vec<_> = (0..3)
            .map(|i| env.dir.path().join(format!("나중에 {i}.png")))
            .collect();
        for (path, at) in late.iter().zip([5, 50, 99]) {
            paths.insert(at, path.clone());
        }
        let id = jobs.submit(&env.spec(paths)).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Failed, 100, 100));
        let job = jobs.get(&id).unwrap();
        assert_eq!((job.succeeded, job.failed), (97, 3));
        assert_eq!(count(&lib, "asset"), 97);

        for (i, path) in late.iter().enumerate() {
            let side = 200 + i as u32;
            fs::write(path, encode_png(&RgbaImage::new(side, side)).unwrap()).unwrap();
        }
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        let again: Vec<_> = jobs
            .items(&id)
            .unwrap()
            .into_iter()
            .filter(|i| i.attempts > 1)
            .map(|i| (i.label, i.attempts))
            .collect();
        let want = [0, 1, 2].map(|i| (format!("나중에 {i}.png"), 2));
        assert_eq!(again, want);
        assert_eq!(count(&lib, "job_attempt"), 103);
        assert_eq!((count(&lib, "asset"), count(&lib, "revision")), (100, 100));
    }

    #[test]
    fn the_same_picture_twice_in_one_job_makes_one_asset() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let picture = env.pictures(1).remove(0);
        let id = jobs.submit(&env.spec(vec![picture; 40])).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!((count(&lib, "asset"), count(&lib, "blob")), (1, 1));
        let outcomes: Vec<_> = jobs
            .items(&id)
            .unwrap()
            .into_iter()
            .map(|i| match i.output {
                Some(JobOutput::Import(r)) => r.outcome,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(outcomes[0], ImportOutcome::Imported, "첫 파일이 등록된다");
        assert!(outcomes[1..].iter().all(|o| *o == ImportOutcome::Duplicate));
    }

    #[test]
    fn results_are_registered_in_the_order_of_the_list() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let mut paths = env.pictures(12);
        // 큰 그림이 늦게 끝나고, 없는 파일이 끼어도 순서는 그대로다.
        for at in [0, 5] {
            let path = env.dir.path().join(format!("큰 그림 {at}.png"));
            let picture = RgbaImage::from_pixel(1500, 1500 + at as u32, Rgba([9, 9, 9, 255]));
            fs::write(&path, encode_png(&picture).unwrap()).unwrap();
            paths.insert(at, path);
        }
        paths.insert(3, env.dir.path().join("없음.png"));
        let id = jobs.submit(&env.spec(paths)).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        let listed: Vec<_> = jobs
            .items(&id)
            .unwrap()
            .into_iter()
            .filter_map(|i| match i.output {
                Some(JobOutput::Import(r)) => r.asset_id,
                _ => None,
            })
            .collect();
        assert_eq!(listed.len(), 14);
        assert!(listed.is_sorted(), "ID는 만든 순서대로 커진다");
    }

    #[test]
    fn tc_m19_03_work_over_the_memory_budget_still_finishes() {
        let env = Env::new();
        let lib = env.open();
        let (tx, rx) = mpsc::channel();
        let limits = Amounts {
            memory: 1,
            ..Amounts::limits()
        };
        let jobs = Jobs::start_with(
            lib.clone(),
            Services::testing("").into(),
            limits,
            move |e| drop(tx.send(e)),
        )
        .unwrap();
        jobs.submit(&env.spec(env.pictures(10))).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(count(&lib, "asset"), 10);
    }

    #[test]
    fn a_file_in_use_is_tried_again_a_few_times() {
        use std::os::windows::fs::OpenOptionsExt;
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        let picture = env.pictures(1).remove(0);
        let lock = || fs::File::options().read(true).share_mode(0).open(&picture);
        let held = lock().unwrap();
        let id = jobs.submit(&env.spec(vec![picture.clone()])).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        let item = jobs.items(&id).unwrap().remove(0);
        assert_eq!(item.attempts, 4, "처음 한 번과 자동 재시도 세 번");
        assert_eq!(item.error.unwrap().code, ErrorCode::FileBusy);

        jobs.retry(&id).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        drop(held);
        assert_eq!(wait(&rx).state, JobState::Succeeded);
    }

    #[test]
    fn graph_job_runs_and_says_what_was_reused() {
        use crate::testing::Env;
        let env = Env::new();
        let preset = env.use_preset();
        let recipe = Recipe::from_preset(&preset.id, &preset.spec);
        let source = Env::source(SourceOrigin::SelfMade);
        let (_, original) = env.import("원화.png", &Env::picture(1), source);
        let hash = env.lib.read(|c| revision::get(c, &original)).unwrap().hash;
        let graph: Graph = serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "inputs": { "$input": { "type": "image", "hash": hash } },
            "nodes": recipe.nodes,
        }))
        .unwrap();
        let spec = |graph| JobSpec::Graph {
            project_id: env.project.clone(),
            graph,
        };
        let (jobs, rx) = start(&env.lib);
        for reused in [false, true] {
            let id = jobs.submit(&spec(graph.clone())).unwrap();
            let e = wait(&rx);
            assert_eq!(e.state, JobState::Succeeded);
            assert_eq!((e.done, e.total), (e.total, recipe.nodes.len() as u32));
            let items = jobs.items(&id).unwrap();
            let names = |list: Vec<&str>| list.into_iter().map(str::to_owned).collect::<Vec<_>>();
            assert_eq!(
                items.iter().map(|i| i.label.clone()).collect::<Vec<_>>(),
                names(recipe.nodes.iter().map(|n| n.key.as_str()).collect())
            );
            assert!(items.iter().all(|i| i.key == i.label && i.reused == reused));
        }

        let before = env.count("job");
        let mut wrong = graph;
        wrong.nodes[0].inputs.clear();
        let e = jobs.submit(&spec(wrong)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert_eq!(env.count("job"), before, "거부한 그래프는 저장하지 않는다");
    }

    #[test]
    fn export_job_reports_why_it_was_refused() {
        use crate::testing::Env;
        use studio_core::ExportUsage;
        let env = Env::new();
        let (_, id) = env.import(
            "a.png",
            &Env::picture(1),
            Env::source(SourceOrigin::SelfMade),
        );
        let (jobs, rx) = start(&env.lib);
        let request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: env.dir.path().to_string_lossy().into_owned(),
            engine: studio_core::ExportEngine::Generic,
            maps: Default::default(),
            ui_scale: 1,
            usage: ExportUsage::Commercial,
            items: vec![studio_core::ExportItemRequest {
                revision_id: id,
                path: None,
            }],
        };
        let spec = JobSpec::Export {
            request,
            plan_hash: String::new(),
            overwrite: false,
        };
        let job = jobs.submit(&spec).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        let error = jobs.items(&job).unwrap().remove(0).error.unwrap();
        assert_eq!(error.code, ErrorCode::NotApproved);
    }

    /// 자식 프로세스를 실제로 강제 종료한다. 정리 코드가 전혀 실행되지 않는 경우를 확인한다.
    #[test]
    fn tc_m19_01_killed_process_can_be_resumed() {
        const ROOT: &str = "STUDIO_TEST_KILL_ROOT";
        if let Ok(root) = std::env::var(ROOT) {
            let spec: JobSpec =
                serde_json::from_str(&fs::read_to_string(format!("{root}/spec.json")).unwrap())
                    .unwrap();
            let lib = Arc::new(Library::open(&Path::new(&root).join("lib")).unwrap());
            let jobs = Jobs::start(lib, |_| {}).unwrap();
            jobs.submit(&spec).unwrap();
            std::thread::sleep(Duration::from_secs(60));
            return;
        }
        let env = Env::new();
        let spec = env.spec(env.pictures(1500));
        fs::write(
            env.dir.path().join("spec.json"),
            serde_json::to_string(&spec).unwrap(),
        )
        .unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "jobs::tests::tc_m19_01_killed_process_can_be_resumed",
                "--exact",
            ])
            .env(ROOT, env.dir.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let blobs = env.dir.path().join("lib/blobs");
        let begin = Instant::now();
        while fs::read_dir(&blobs).unwrap().count() < 3 {
            assert!(
                begin.elapsed() < Duration::from_secs(30),
                "자식이 시작하지 않았다"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        child.kill().unwrap();
        child.wait().unwrap();

        let lib = env.open();
        assert_eq!(count(&lib, "import_journal"), 0);
        assert!(folder_is_empty(&lib, "staging"));
        let before = count(&lib, "asset");
        assert!(before < 1500, "종료 전에 작업이 끝나 버렸다");
        let (jobs, _rx) = start(&lib);
        let job = jobs.list(10).unwrap().remove(0);
        assert_eq!(job.state, JobState::Interrupted);
        assert_eq!(
            job.succeeded, before,
            "등록한 에셋과 성공 기록이 같아야 한다"
        );
        // 남은 항목을 모두 돌리면 오래 걸리므로 다시 실행되는 것까지만 본다.
        jobs.retry(&job.id).unwrap();
        while count(&lib, "asset") <= before {
            assert!(begin.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
        let twice: u32 = lib
            .read(|c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM (SELECT blob_hash FROM revision_file GROUP BY blob_hash HAVING count(*) > 1)",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(twice, 0);
    }

    #[test]
    fn tc_m19_05_progress_is_limited_to_ten_per_second() {
        let begin = Instant::now();
        let mut throttle = Throttle::default();
        let sent = (0..1000)
            .filter(|i| throttle.allow(begin + Duration::from_millis(*i)))
            .count();
        assert!((5..=10).contains(&sent), "{sent}");
    }

    #[test]
    fn tc_m19_05_last_state_always_arrives() {
        let env = Env::new();
        let lib = env.open();
        let (jobs, rx) = start(&lib);
        jobs.submit(&env.spec(env.pictures(30))).unwrap();
        let e = wait(&rx);
        assert_eq!((e.state, e.done, e.total), (JobState::Succeeded, 30, 30));
    }

    /// 응답은 공식 문서의 예시를 옮긴 것이다. 진짜 서비스에서 받은 것이 아니다.
    #[test]
    fn tc_m18_11_retro_diffusion_from_approval_to_asset() {
        let env = Env::new();
        let picture = base64::prelude::BASE64_STANDARD.encode(crate::testing::Env::picture(9));
        let service = Server::start(move |r| {
            let text = match r.line.as_str() {
                "POST /inferences" if r.body.contains("check_cost") => {
                    r#"{"balance_cost":0.05,"model":"check_cost","base64_images":[],"remaining_balance":9.5}"#.into()
                }
                "POST /inferences" if r.body.contains("나쁜") => {
                    r#"{"status":"accepted","task_id":"bad"}"#.into()
                }
                "POST /inferences" => r#"{"status":"accepted","task_id":"good"}"#.into(),
                "GET /inferences/tasks/bad" => {
                    r#"{"status":"failed","error":{"code":"generation_failed","message":"no"}}"#.into()
                }
                _ => format!(
                    r#"{{"status":"succeeded","result":{{"balance_cost":0.05,"base64_images":["{picture}"],"model":"rd_lite","remaining_balance":9.45}}}}"#
                ),
            };
            Some((200, text.into_bytes()))
        });
        let services = Arc::new(Services::testing(&service.url));
        let key = Secret::new("rdpk-test-0123").unwrap();
        services.keys.set(Service::RetroDiffusion, key).unwrap();
        let lib = env.open();
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs::start_with(lib.clone(), services.clone(), Amounts::limits(), move |e| {
            drop(tx.send(e))
        })
        .unwrap();
        let spec = |prompt: &str, approved_micros| JobSpec::Generate {
            project_id: env.project.clone(),
            category: Category::Character,
            request: GenerateRequest {
                service: Service::RetroDiffusion,
                style: "rd_lite__default".into(),
                prompt: prompt.into(),
                width: 32,
                height: 32,
                transparent: true,
                seed: None,
            },
            approved_micros,
            account: services.account(Service::RetroDiffusion).unwrap(),
        };
        let paid = || {
            let all = service.seen();
            all.iter()
                .filter(|r| r.line == "POST /inferences" && !r.body.contains("check_cost"))
                .count()
        };
        // 승인한 금액이 견적보다 적으면 보내지 않는다.
        jobs.submit(&spec("기사", 49_999)).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        assert_eq!(paid(), 0);

        // 승인한 뒤에 다른 계정의 키로 바꿨으면 보내지 않는다.
        let approved = spec("기사", 50_000);
        let other = Secret::new("rdpk-test-9999").unwrap();
        services.keys.set(Service::RetroDiffusion, other).unwrap();
        jobs.submit(&approved).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        assert_eq!(paid(), 0);
        let key = Secret::new("rdpk-test-0123").unwrap();
        services.keys.set(Service::RetroDiffusion, key).unwrap();

        let id = jobs.submit(&approved).unwrap();
        assert_eq!(wait(&rx).state, JobState::Succeeded);
        assert_eq!(paid(), 1);
        let item = jobs.items(&id).unwrap().remove(0);
        let Some(JobOutput::Import(report)) = item.output else {
            panic!("{item:?}")
        };
        let asset = report.asset_id.unwrap();
        let made = lib
            .read(|c| studio_storage::asset::detail(c, &asset))
            .unwrap();
        let made = made.generated.unwrap();
        assert_eq!(
            (made.request.prompt.as_str(), made.model.as_str()),
            ("기사", "rd_lite")
        );
        assert_eq!(
            (made.approved_micros, made.spent_micros),
            (50_000, Some(50_000))
        );

        // 서비스가 실패를 알리면 다시 눌러도 새 승인 없이 보내지 않는다.
        let id = jobs.submit(&spec("나쁜 기사", 50_000)).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        jobs.retry(&id).unwrap();
        assert_eq!(wait(&rx).state, JobState::Failed);
        assert_eq!(paid(), 2);
        assert_eq!(count(&lib, "asset"), 1);
    }
}
