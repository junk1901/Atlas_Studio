//! 3D 모델을 만드는 순서. 무엇으로 시작하든 올릴 그림이 준비될 때까지 이어서 한다. 서비스에 올리고 받는 일은
//! 사람이 하므로 여기서 멈추고, 그다음은 `handoff`가 맡는다.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use studio_core::{AppError, ErrorCode, JobOutput, Result, ToolInfo, TurnPick, new_id};
use studio_processing::reference::find;
use studio_storage::{Library, revision};

use crate::{
    Item,
    jobs::{JobSpec, PipelineInput},
    matte::{self, ModelFiles},
    pipeline,
    reference::align,
    scheduler::Amounts,
    turntable,
};

/// 묶음 하나를 준비하는 단계들. 앞 단계가 끝나야 다음 단계를 한다.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Template {
    pub project_id: String,
    pub set_id: String,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    /// 빙 돌려 찍은 영상에서 고른 그림을 꺼내 묶는다.
    Frames {
        input: PipelineInput,
        picks: Vec<TurnPick>,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        exe: PathBuf,
    },
    /// 배경이 단색이 아닌 그림만 AI로 지운다.
    Cut {
        /// 이 PC에서 찾은 파일. 화면에서 받지 않는다.
        files: Option<ModelFiles>,
    },
    /// 키와 발 위치를 맞춘다.
    Align,
}

/// 그림 한 장이나 여러 방향의 그림을 묶어 놓은 것에서 시작한다.
pub fn from_set(lib: &Library, set_id: &str, files: Option<ModelFiles>) -> Result<JobSpec> {
    let JobSpec::Align { project_id, .. } = JobSpec::align(lib, set_id)? else {
        return Err(ErrorCode::Internal.into());
    };
    Ok(JobSpec::Template(Template {
        project_id,
        set_id: set_id.to_owned(),
        steps: vec![Step::Cut { files }, Step::Align],
    }))
}

/// 빙 돌려 찍은 영상에서 시작한다.
pub fn from_video(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    picks: Vec<TurnPick>,
    tool: &ToolInfo,
    files: Option<ModelFiles>,
) -> Result<JobSpec> {
    let JobSpec::Turntable {
        project_id,
        input,
        picks,
        exe,
    } = JobSpec::turntable(lib, project_id, revision_id, picks, tool)?
    else {
        return Err(ErrorCode::Internal.into());
    };
    Ok(JobSpec::Template(Template {
        project_id,
        set_id: new_id(),
        steps: vec![
            Step::Frames { input, picks, exe },
            Step::Cut { files },
            Step::Align,
        ],
    }))
}

impl Template {
    /// 작업 화면에 보이는 단계의 이름.
    pub fn labels(&self) -> Vec<String> {
        let name = |s: &Step| match s {
            Step::Frames { .. } => "영상에서 그림 꺼내기",
            Step::Cut { .. } => "복잡한 배경 지우기",
            Step::Align => "키와 발 위치 맞추기",
        };
        self.steps.iter().map(|s| name(s).to_owned()).collect()
    }

    pub fn need(&self, lib: &Library, index: usize) -> Amounts {
        match &self.steps[index] {
            Step::Frames { input, picks, .. } => {
                turntable::need(lib, &input.revision_id, picks.len())
            }
            Step::Cut { files: Some(_) } => matte::need(),
            Step::Cut { files: None } | Step::Align => match self.views(lib) {
                Ok(views) => crate::reference::need(lib, &views),
                Err(_) => Amounts::memory(0),
            },
        }
    }

    pub fn run(&self, lib: &Library, index: usize, item: &Item) -> Result<()> {
        match &self.steps[index] {
            Step::Frames { input, picks, exe } => {
                let from = (&*self.project_id, &*input.revision_id);
                turntable::split(lib, from, &self.set_id, picks, exe, item).map(drop)
            }
            Step::Cut { files } => self.cut(lib, files.as_ref(), item),
            Step::Align => align(lib, &self.set_id, &self.views(lib)?, item).map(drop),
        }
    }

    /// 묶음의 그림마다 지금 시작할 그림. 앞 단계가 배경을 지웠으면 그 결과다.
    fn views(&self, lib: &Library) -> Result<Vec<crate::reference::View>> {
        match JobSpec::align(lib, &self.set_id)? {
            JobSpec::Align { views, .. } => Ok(views),
            _ => Err(ErrorCode::Internal.into()),
        }
    }

    fn cut(&self, lib: &Library, files: Option<&ModelFiles>, item: &Item) -> Result<()> {
        let each = Item {
            more: true,
            ..item.clone()
        };
        let mut last = None;
        for v in self.views(lib)? {
            item.cancel.check()?;
            let mut id = v.revision_id;
            // 단색 배경은 다음 단계가 지운다. 다시 실행하면 이미 지운 그림은 지나간다.
            if find(pipeline::load_image(lib, &id)?).is_err() {
                let Some(files) = files else {
                    return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
                        "{}: 배경이 복잡해 저절로 지우지 못했습니다. 설정에서 배경 제거에 쓸 AI 모델을 받은 뒤 다시 하거나, 배경이 한 가지 색인 그림을 쓰세요",
                        v.label
                    )));
                };
                id = matte::remove(lib, &self.project_id, &id, files, &each)?;
            }
            last = Some(id);
        }
        let revision_id = last.ok_or(ErrorCode::Internal)?;
        lib.write(|tx| {
            let output = JobOutput::Revision {
                asset_id: Some(revision::get(tx, &revision_id)?.asset_id),
                revision_id,
            };
            item.succeed(tx, &output)
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{fs, sync::mpsc, time::Duration};

    use studio_adapters::ffmpeg;
    use studio_core::{
        HandoffResult, JobEvent, JobState, NodeState, ReferencePlace, ReferenceSet, ServicePlan,
        SourceOrigin, ToolKind, recipe::Op,
    };
    use studio_processing::{Rgba, RgbaImage, encode_png};
    use studio_storage::{asset, reference};

    use super::*;
    use crate::{
        handoff,
        jobs::Jobs,
        reference::tests::{bundle, figure},
        testing::{Env, fake_tool, tiny},
    };

    /// 밝은 사람 뒤에 어두운 얼룩이 있다. 단색이 아니라 AI로 지워야 한다.
    fn busy() -> Vec<u8> {
        encode_png(&RgbaImage::from_fn(400, 700, |x, y| {
            let on = x.abs_diff(200) < 90 && (50..650).contains(&y);
            let dark = ((x / 9 * 37 + y / 7 * 91) % 60) as u8;
            Rgba(match on {
                true => [250, 240, 230, 255],
                false => [dark, dark / 2, 60 - dark, 255],
            })
        }))
        .unwrap()
    }

    pub(crate) type End = (JobState, Vec<NodeState>, Option<AppError>);

    /// 작업을 끝까지 돌리고 상태와 단계마다의 상태를 돌려준다.
    pub(crate) fn finish(env: &Env, spec: &JobSpec) -> End {
        run(env, |jobs| jobs.submit(spec).unwrap())
    }

    pub(crate) fn run(env: &Env, start: impl FnOnce(&Jobs) -> String) -> End {
        let (tx, rx) = mpsc::channel::<JobEvent>();
        let jobs = Jobs::start(env.lib.clone(), move |e| drop(tx.send(e))).unwrap();
        let id = start(&jobs);
        loop {
            let e = rx.recv_timeout(Duration::from_secs(60)).unwrap();
            if !matches!(e.state, JobState::Queued | JobState::Running) {
                let items = jobs.items(&id).unwrap();
                let states = items.iter().map(|i| i.state).collect();
                return (e.state, states, items.into_iter().find_map(|i| i.error));
            }
        }
    }

    fn set(env: &Env, id: &str) -> ReferenceSet {
        env.lib.read(|c| reference::get(c, id)).unwrap()
    }

    #[test]
    fn tc_m17_07_every_start_ends_with_a_model_from_the_service() {
        for start in ["그림 한 장", "여러 방향", "영상"] {
            let env = Env::new();
            let spec = match start {
                "영상" => {
                    let video = include_bytes!("../../../tests/fixtures/video/turn.mp4");
                    let mine = Env::source(SourceOrigin::SelfMade);
                    let (_, id) = env.import("회전.mp4", video, mine);
                    let exe = ffmpeg::fake(&fake_tool(), &env.dir.path().join("bin"));
                    let tool = ToolInfo {
                        kind: ToolKind::Ffmpeg,
                        path: Some(exe.to_string_lossy().into_owned()),
                        version: None,
                        problem: None,
                    };
                    let picks = [(0, 0.0), (12, 90.0)]
                        .map(|(frame, azimuth_deg)| TurnPick { frame, azimuth_deg });
                    from_video(&env.lib, &env.project, &id, picks.into(), &tool, None).unwrap()
                }
                _ => {
                    let mut pictures = vec![("앞.png", figure(400, 700, 600), 0.0)];
                    if start == "여러 방향" {
                        pictures.push(("왼쪽.png", figure(400, 700, 598), 90.0));
                    }
                    from_set(&env.lib, &bundle(&env, &pictures).0.id, None).unwrap()
                }
            };
            let JobSpec::Template(Template { set_id, steps, .. }) = &spec else {
                unreachable!()
            };
            let (state, done, error) = finish(&env, &spec);
            assert_eq!(state, JobState::Succeeded, "{start} {error:?}");
            assert_eq!(done, vec![NodeState::Succeeded; steps.len()], "{start}");
            let ready = set(&env, set_id);
            assert!(ready.views.iter().all(|v| v.aligned), "{start}");

            // 사람이 올리고 받는다. 서비스 대신 시험용 모델을 쓴다.
            let out = env.dir.path().join("받는 곳");
            fs::create_dir(&out).unwrap();
            handoff::export(&env.lib, set_id, out.to_str().unwrap()).unwrap();
            let glb = include_bytes!("../../../tests/fixtures/model/robot.glb");
            let result = HandoffResult {
                handoff_id: set(&env, set_id).handoffs[0].id.clone(),
                plan: ServicePlan::Free,
                model: None,
                made_on: "2026-12-27".into(),
                license_id: None,
            };
            let units = vec![env.file("tripo.glb", glb).into()];
            let receive = handoff::receive(&env.lib, units, result).unwrap();
            assert_eq!(finish(&env, &receive).0, JobState::Succeeded, "{start}");
            let made = set(&env, set_id).made;
            assert_eq!(made.len(), 1, "{start}");
            let model = env.lib.read(|c| asset::detail(c, &made[0])).unwrap();
            assert_eq!(model.received.unwrap().handoff.set_id, *set_id);
            crate::model::check(&env.lib, &model.revisions[0].id, &env.project).unwrap();
        }
    }

    #[test]
    fn only_a_busy_background_is_cut_by_the_model() {
        let Some(files) = tiny() else {
            eprintln!("onnxruntime.dll이 없어 건너뜁니다");
            return;
        };
        let env = Env::new();
        let pictures = [
            ("앞.png", figure(400, 700, 600), 0.0),
            ("왼쪽.png", busy(), 90.0),
        ];
        let (made, assets) = bundle(&env, &pictures);
        let (state, _, error) = finish(&env, &from_set(&env.lib, &made.id, Some(files)).unwrap());
        assert_eq!(state, JobState::Succeeded, "{error:?}");
        let cut = |id: &str| {
            let list = env.lib.read(|c| revision::list(c, id)).unwrap();
            let ops = list.iter().filter_map(|r| r.recipe.as_ref());
            ops.filter(|r| matches!(r.nodes[0].op, Op::BackgroundRemove(_)))
                .count()
        };
        assert_eq!([cut(&assets[0]), cut(&assets[1])], [0, 1]);
        assert!(set(&env, &made.id).views.iter().all(|v| v.aligned));
    }

    /// 앞 단계가 안 되면 다음 단계를 하지 않고, 왜 안 됐는지 어느 그림인지 알린다.
    #[test]
    fn a_failed_step_stops_the_rest() {
        let env = Env::new();
        let (made, _) = bundle(&env, &[("왼쪽.png", busy(), 90.0)]);
        let (state, steps, error) = finish(&env, &from_set(&env.lib, &made.id, None).unwrap());
        assert_eq!(state, JobState::Failed);
        assert_eq!(steps, [NodeState::Failed, NodeState::Pending]);
        assert!(error.unwrap().detail.unwrap().starts_with("왼쪽: 배경이"));
        assert!(!set(&env, &made.id).views[0].aligned);

        // 그림을 바꾸고 다시 하면 멈춘 단계부터 끝까지 간다.
        let (plain, _) = bundle(&env, &[("새 왼쪽.png", figure(400, 700, 600), 90.0)]);
        let place = ReferencePlace {
            azimuth_deg: 90.0,
            revision_id: plain.views[0].revision_id.clone(),
        };
        env.lib
            .write(|tx| reference::save(tx, Some(&made.id), &env.project, "묶음", &[place]))
            .unwrap();
        let again = |jobs: &Jobs| {
            let id = env.lib.read(|c| {
                Ok(c.query_row("SELECT id FROM job ORDER BY id DESC", [], |r| r.get(0))?)
            });
            let id: String = id.unwrap();
            jobs.retry(&id).unwrap();
            id
        };
        let (state, steps, error) = run(&env, again);
        assert_eq!(state, JobState::Succeeded, "{error:?}");
        assert_eq!(steps, [NodeState::Succeeded; 2]);
        assert!(set(&env, &made.id).views[0].aligned);
    }

    #[test]
    fn a_set_without_pictures_cannot_start() {
        let env = Env::new();
        let none: [ReferencePlace; 0] = [];
        let empty = env
            .lib
            .write(|tx| reference::save(tx, None, &env.project, "빈 묶음", &none))
            .unwrap();
        let e = from_set(&env.lib, &empty.id, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }
}
