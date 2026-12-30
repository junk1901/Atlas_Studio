//! 모델이 생긴 뒤에 이어서 하는 순서. 기본 모델에서 시작하든(파이프라인 E) 그림으로 받은 모델에서 시작하든(C) 같다.

use std::path::Path;

use serde::{Deserialize, Serialize};
use studio_adapters::blender::Blender;
use studio_core::{
    AppError, CharacterPlan, Clip, ErrorCode, JobOutput, ModelAttach, ModelNormalize, ModelRender,
    Recipe, RenderLook, Result, Severity, ToolInfo, recipe::Op,
};
use studio_storage::{Library, asset, job, revision};

use crate::{
    Item,
    jobs::{self, JobSpec, PipelineInput},
    model::{self, motion_name},
    scheduler::Amounts,
};

/// 앞 단계가 만든 모델로 다음 단계를 한다.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Character {
    pub project_id: String,
    pub input: PipelineInput,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    Fit {
        options: ModelNormalize,
        /// 설정에서 찾은 프로그램. 화면에서 받지 않는다.
        blender: Option<Blender>,
    },
    Attach {
        to: ModelAttach,
    },
    Motion {
        motion_id: String,
        clip: u32,
        name: String,
    },
    Reduce {
        part: u32,
    },
    Unwrap,
    Texture {
        side: u32,
    },
    /// 여기까지 만든 모델을 사람이 보고 이어서 할지 정한다.
    Look,
    /// 잘못된 모델을 오래 그리지 않게 먼저 본다.
    Check,
    Draw {
        recipe: Recipe,
        blender: Blender,
        /// 입힌 동작이면 뒤에서 몇 번째인지.
        back: Option<usize>,
    },
}

/// `plan`의 단계를 이어서 하는 작업. 할 수 없는 것이 있으면 시작하기 전에 알린다.
pub fn from_model(
    lib: &Library,
    project_id: &str,
    revision_id: &str,
    plan: CharacterPlan,
    tool: impl Fn() -> ToolInfo,
    script: &Path,
) -> Result<JobSpec> {
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    let get = |id: &str| lib.read(|c| revision::get(c, id));
    let file = get(revision_id)?;
    let Some(model) = &file.model else {
        return bad("읽을 수 있는 3D 모델이 아닙니다");
    };
    if file.format != "glb" && plan.fit.is_none() {
        return bad("GLB로 바꾼 뒤에 이어서 할 수 있습니다");
    }
    if model.bones == 0 && !(plan.items.is_empty() && plan.motions.is_empty()) {
        return bad("뼈대가 든 모델에만 물건을 붙이고 동작을 입힐 수 있습니다");
    }
    model::reviewed(&file)?;
    let mut steps = vec![];
    if let Some(fit) = plan.fit {
        let fitted = JobSpec::model(lib, project_id, revision_id, fit, &tool, script)?;
        let JobSpec::Model {
            options, blender, ..
        } = fitted
        else {
            return Err(ErrorCode::Internal.into());
        };
        steps.push(Step::Fit { options, blender });
    }
    for to in plan.items {
        steps.push(Step::Attach {
            to: jobs::thing(lib, &file, to)?,
        });
    }
    // 입힐 동작과 그 이름
    let mut worn = vec![];
    for m in plan.motions {
        let motion = get(&m.motion_id)?;
        let clip = jobs::clip_of(&motion, m.clip)?;
        let title = lib.read(|c| asset::label(c, &motion.asset_id))?.0;
        let name = motion_name(&clip.name, &title).to_owned();
        steps.push(Step::Motion {
            motion_id: m.motion_id,
            clip: m.clip,
            name: name.clone(),
        });
        worn.push(Clip { name, ..clip });
    }
    if let Some(part) = plan.part {
        if !(2..=100).contains(&part) {
            return bad("면은 2분의 1부터 100분의 1까지 줄일 수 있습니다");
        }
        steps.push(Step::Reduce { part });
    }
    if let Some(side) = plan.texture {
        jobs::texture_side(side)?;
        steps.extend([Step::Unwrap, Step::Texture { side }]);
    }
    if let Some(draw) = plan.draw {
        // 앞에서 한 일이 없으면 이미 보고 있는 모델이다.
        if plan.look && !steps.is_empty() {
            steps.push(Step::Look);
        }
        steps.push(Step::Check);
        let picture = |clip| jobs::picture(lib, project_id, clip, RenderLook::Color);
        let blender = jobs::blender(tool(), script);
        let count = worn.len();
        for (at, clip) in worn.into_iter().enumerate() {
            steps.push(Step::Draw {
                // 차례는 그릴 때 다시 찾는다.
                recipe: picture(Some((0, clip, draw.looped)))?,
                blender: blender.clone()?,
                back: Some(count - 1 - at),
            });
        }
        if count == 0 {
            let own = |i| Ok::<_, AppError>((i, jobs::clip_of(&file, i)?, draw.looped));
            steps.push(Step::Draw {
                recipe: picture(draw.clip.map(own).transpose()?)?,
                blender: blender?,
                back: None,
            });
        }
    }
    if steps.is_empty() {
        return bad("이어서 할 일을 하나는 골라 주세요");
    }
    Ok(JobSpec::Character(Character {
        project_id: project_id.to_owned(),
        input: PipelineInput {
            revision_id: file.id,
            label: file.file_name,
        },
        steps,
    }))
}

impl Character {
    /// 작업 화면에 보이는 단계의 이름.
    pub fn labels(&self) -> Vec<String> {
        let name = |s: &Step| match s {
            Step::Fit { .. } => "표준 좌표의 GLB로 맞추기".to_owned(),
            Step::Attach { to } => format!("{} 붙이기", to.name),
            Step::Motion { name, .. } => format!("{name} 동작 입히기"),
            Step::Reduce { part } => format!("면을 {part}분의 1로 줄이기"),
            Step::Unwrap => "UV 펼치기".to_owned(),
            Step::Texture { .. } => "텍스처 만들기".to_owned(),
            Step::Look => "모델 확인하기".to_owned(),
            Step::Check => "모델 검사하기".to_owned(),
            Step::Draw { recipe, .. } => match recipe.nodes.first().map(|n| &n.op) {
                Some(Op::ModelRender(ModelRender { clip: Some(c), .. })) => {
                    format!("{} 그리기", c.name)
                }
                _ => "그림 그리기".to_owned(),
            },
        };
        self.steps.iter().map(name).collect()
    }

    /// 이 단계의 결과를 정하는 모든 것. 앞의 단계 가운데 모델을 바꾸는 것만 넣는다. 검사는 지금의 규격으로
    /// 하므로 늘 다시 한다.
    pub fn work(&self, index: usize) -> Option<String> {
        let last = &self.steps[index];
        if matches!(last, Step::Check) {
            return None;
        }
        let steps: Vec<_> = self.steps[..index]
            .iter()
            .filter(|s| !matches!(s, Step::Look | Step::Check | Step::Draw { .. }))
            .chain([last])
            .collect();
        // Blender나 스크립트가 바뀌면 결과도 달라질 수 있다.
        let tools: Vec<_> = steps
            .iter()
            .filter_map(|s| match s {
                Step::Fit { blender, .. } => blender.as_ref(),
                Step::Draw { blender, .. } => Some(blender),
                _ => None,
            })
            .flat_map(|b| [&b.exe, &b.script])
            .map(|path| {
                let file = std::fs::metadata(path).ok()?;
                Some((file.len(), file.modified().ok()?))
            })
            .collect();
        serde_json::to_string(&(&self.project_id, &self.input.revision_id, steps, tools)).ok()
    }

    pub fn need(&self, lib: &Library, index: usize) -> Amounts {
        let edit = |id: &str| model::edit_need(lib, id).memory;
        // 앞에서 붙이고 입힌 것까지 든 모델을 다룬다.
        let more: u64 = self.steps[..=index]
            .iter()
            .map(|s| match s {
                Step::Attach { to } => edit(&to.item),
                Step::Motion { motion_id, .. } => edit(motion_id),
                _ => 0,
            })
            .sum();
        let input = &self.input.revision_id;
        let mut need = match &self.steps[index] {
            Step::Fit {
                blender: Some(_), ..
            } => model::need(lib, input),
            Step::Draw { recipe, .. } => {
                let mut need = model::need(lib, input);
                need.memory += model::picture_need(recipe);
                need
            }
            Step::Texture { side } => model::texture_need(lib, input, *side),
            Step::Unwrap => model::unwrap_need(lib, input),
            _ => model::edit_need(lib, input),
        };
        need.memory += more;
        need
    }

    pub fn run(&self, lib: &Library, index: usize, item: &Item) -> Result<()> {
        let now = self.model(lib, index, item)?;
        match &self.steps[index] {
            Step::Fit { options, blender } => {
                model::normalize(lib, &now, options, blender.as_ref(), item).map(drop)
            }
            Step::Attach { to } => model::attach(lib, &now, to, item).map(drop),
            Step::Motion {
                motion_id, clip, ..
            } => model::dress(lib, &now, motion_id, *clip, item).map(drop),
            Step::Reduce { part } => {
                let model = lib.read(|c| revision::get(c, &now))?.model;
                let goal = model.map_or(0, |m| m.triangles) / part;
                model::reduce(lib, &now, goal.max(1), item).map(drop)
            }
            Step::Unwrap => model::unwrap(lib, &now, item).map(drop),
            Step::Texture { side } => model::texture(lib, &now, *side, item).map(drop),
            Step::Look => lib.write(|tx| {
                let asset_id = Some(revision::get(tx, &now)?.asset_id);
                let output = JobOutput::Revision {
                    revision_id: now,
                    asset_id,
                };
                item.wait(tx, &output)
            }),
            Step::Check => self.check(lib, now, item),
            Step::Draw {
                recipe,
                blender,
                back,
            } => {
                let recipe = model::aim(lib, &now, recipe, *back)?;
                model::render(lib, &self.project_id, &now, &recipe, blender, item).map(drop)
            }
        }
    }

    /// 앞 단계까지 만든 모델. 그림은 모델이 아니라 건너뛴다.
    fn model(&self, lib: &Library, index: usize, item: &Item) -> Result<String> {
        let last = self.steps[..index]
            .iter()
            .rposition(|s| !matches!(s, Step::Draw { .. }));
        let Some(last) = last else {
            return Ok(self.input.revision_id.clone());
        };
        let job = item.job_id.as_deref().ok_or(ErrorCode::Internal)?;
        match lib.read(|c| job::nodes(c, job))?.remove(last).output {
            Some(JobOutput::Revision { revision_id, .. }) => Ok(revision_id),
            _ => Err(ErrorCode::Internal.into()),
        }
    }

    fn check(&self, lib: &Library, revision_id: String, item: &Item) -> Result<()> {
        let wrong: Vec<_> = model::check(lib, &revision_id, &self.project_id)?
            .into_iter()
            // 면이 규격보다 많아도 그림은 제대로 나온다.
            .filter(|f| f.severity == Severity::Error && f.rule_id != "mesh.poly_limit")
            .map(|f| f.message)
            .collect();
        if !wrong.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
                "모델에 고칠 곳이 있어 그리기 전에 멈췄습니다. {}",
                wrong.join(", ")
            )));
        }
        lib.write(|tx| {
            let asset_id = Some(revision::get(tx, &revision_id)?.asset_id);
            let output = JobOutput::Revision {
                revision_id,
                asset_id,
            };
            item.succeed(tx, &output)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use studio_core::{
        BaseKind, DrawChoice, HandoffResult, JobEvent, JobOutput, JobState, MotionChoice,
        NodeState, Revision, ServicePlan, SourceOrigin, ToolKind,
        recipe::{AttachSlot, Op, UpAxis},
    };
    use studio_storage::{asset, project, reference, revision};

    use super::*;
    use crate::{
        base, handoff,
        jobs::Jobs,
        model::tests::{blender, get, model_of, robot, small},
        reference::tests::{bundle, figure},
        template::{
            self,
            tests::{End, finish, run},
        },
        testing::{Env, export_one},
    };

    fn put(item: &str, slot: AttachSlot) -> ModelAttach {
        ModelAttach {
            item: item.into(),
            name: String::new(),
            slot,
            nudge_m: [0.0; 3],
            turn_deg: [0.0; 3],
            size: 1.0,
            hide: false,
            made: None,
        }
    }

    fn fit(scale: f64) -> ModelNormalize {
        ModelNormalize {
            scale,
            up: UpAxis::Y,
            turn: 0,
            center: false,
            blender: None,
            lost: vec![],
            skipped: vec![],
            without: vec![],
        }
    }

    fn plan(env: &Env, from: &str, plan: CharacterPlan) -> Result<JobSpec> {
        let blender = blender(env);
        let tool = || ToolInfo {
            kind: ToolKind::Blender,
            path: Some(blender.exe.to_string_lossy().into_owned()),
            version: None,
            problem: None,
        };
        from_model(&env.lib, &env.project, from, plan, tool, &blender.script)
    }

    fn mine(env: &Env, name: &str) -> String {
        env.import(name, &robot(name), Env::source(SourceOrigin::SelfMade))
            .1
    }

    fn op(r: &Revision) -> &Op {
        &r.recipe.as_ref().unwrap().nodes[0].op
    }

    /// 가장 새 작업의 단계마다 만든 것.
    fn made(env: &Env) -> Vec<Revision> {
        let nodes = env.lib.read(|c| {
            let sql = "SELECT id FROM job ORDER BY id DESC";
            let id: String = c.query_row(sql, [], |r| r.get(0))?;
            studio_storage::job::nodes(c, &id)
        });
        let outputs = nodes.unwrap().into_iter().filter_map(|n| n.output);
        let revision = |o| match o {
            JobOutput::Revision { revision_id, .. } => get(env, &revision_id),
            other => panic!("{other:?}"),
        };
        outputs.map(revision).collect()
    }

    /// 그림을 올리고 사람 모양의 모델을 받은 것처럼 만든다.
    fn received(env: &Env) -> String {
        let pictures = [
            ("앞.png", figure(400, 700, 600), 0.0),
            ("왼쪽.png", figure(400, 700, 598), 90.0),
        ];
        let set = bundle(env, &pictures).0.id;
        let ready = finish(env, &template::from_set(&env.lib, &set, None).unwrap());
        assert_eq!(ready.0, JobState::Succeeded, "{:?}", ready.2);
        let out = env.dir.path().join("받는 곳");
        fs::create_dir(&out).unwrap();
        handoff::export(&env.lib, &set, out.to_str().unwrap()).unwrap();
        let set = || env.lib.read(|c| reference::get(c, &set)).unwrap();
        let result = HandoffResult {
            handoff_id: set().handoffs[0].id.clone(),
            plan: ServicePlan::PaidPrivate,
            model: None,
            made_on: "2026-12-30".into(),
            license_id: None,
        };
        let units = vec![env.file("tripo.glb", &robot("person.glb")).into()];
        let receive = handoff::receive(&env.lib, units, result).unwrap();
        assert_eq!(finish(env, &receive).0, JobState::Succeeded);
        let made = set().made.remove(0);
        let model = env.lib.read(|c| asset::detail(c, &made)).unwrap();
        model.revisions[0].id.clone()
    }

    #[test]
    fn tc_m07_11_a_base_or_a_received_model_goes_on_to_the_pictures() {
        for start in ["기본 모델", "받은 모델"] {
            let env = Env::new();
            small(&env);
            let from = match start {
                "기본 모델" => {
                    let id = mine(&env, "person.glb");
                    let asset = get(&env, &id).asset_id;
                    base::set(&env.lib, &asset, Some(BaseKind::Body)).unwrap();
                    id
                }
                _ => received(&env),
            };
            let (shirt, hat) = (mine(&env, "shirt.glb"), mine(&env, "hat.glb"));
            let motion = mine(&env, "motion.fbx");
            let wear = |clip| MotionChoice {
                motion_id: motion.clone(),
                clip,
            };
            let spec = plan(
                &env,
                &from,
                CharacterPlan {
                    fit: None,
                    items: vec![put(&shirt, AttachSlot::Body), put(&hat, AttachSlot::Head)],
                    motions: vec![wear(0), wear(1)],
                    look: false,
                    part: Some(2),
                    texture: Some(1024),
                    draw: Some(DrawChoice {
                        clip: None,
                        looped: true,
                    }),
                },
            )
            .unwrap();
            let JobSpec::Character(chain) = &spec else {
                panic!("다른 작업이다")
            };
            assert_eq!(
                chain.labels(),
                [
                    "shirt 붙이기",
                    "hat 붙이기",
                    "motion 동작 입히기",
                    "jump 동작 입히기",
                    "면을 2분의 1로 줄이기",
                    "UV 펼치기",
                    "텍스처 만들기",
                    "모델 검사하기",
                    "motion 그리기",
                    "jump 그리기",
                ],
                "{start}"
            );
            let (state, steps, error) = finish(&env, &spec);
            assert_eq!(state, JobState::Succeeded, "{start} {error:?}");
            assert_eq!(steps, [NodeState::Succeeded; 10]);

            // 단계마다 앞의 결과에서 새 리비전이 나온다. 검사는 새로 만들지 않는다.
            let done = made(&env);
            let mut parent = &from;
            for r in &done[..7] {
                assert_eq!(r.parent_id.as_ref(), Some(parent), "{start}");
                parent = &r.id;
            }
            assert!(matches!(op(&done[1]), Op::ModelAttach(a) if a.name == "hat"));
            assert!(matches!(op(&done[4]), Op::ModelReduce(_)));
            let model = |i: usize| done[i].model.clone().unwrap();
            assert!(model(4).triangles < model(3).triangles);
            assert!(matches!(op(&done[5]), Op::ModelUnwrap(_)));
            // 텍스처는 면을 줄이기 전의 모델에서 가져온다.
            let Op::ModelTexture(t) = op(&done[6]) else {
                panic!("다른 처리다")
            };
            assert_eq!(t.made.as_ref().unwrap().from, model(3).triangles);
            assert!(model(6).textures > 0);
            assert_eq!(done[7].id, done[6].id);

            // 시트는 동작마다 하나이고, 모두 마지막 모델로 그린다.
            for (sheet, name, index) in [(&done[8], "motion", 0), (&done[9], "jump", 1)] {
                assert_eq!(&model_of(&env, sheet), parent);
                let Op::ModelRender(r) = op(sheet) else {
                    panic!("다른 처리다")
                };
                let clip = r.clip.as_ref().unwrap();
                assert_eq!((&*clip.name, clip.index), (name, index), "{start}");
                assert!(sheet.file_name.contains(name), "{}", sheet.file_name);
            }
            let line = env.lib.read(|c| revision::lineage(c, &done[9].id)).unwrap();
            for id in [&from, &shirt, &hat, &motion] {
                assert!(line.contains(id), "{start}: 쓴 것이 모두 이어진다");
            }
            // 받은 모델은 약관 사본을 넣어야 내보낼 수 있다(TC-M22-04).
            let rights = crate::license::rights(&env.lib, &done[9].id).unwrap();
            let blocked = rights.problems.iter().any(|p| p.asset_name == "tripo");
            assert_eq!(blocked, start == "받은 모델");
        }
    }

    /// GLB가 아니면 먼저 바꾸고, 동작을 고르지 않으면 모델에 든 동작을 그린다.
    #[test]
    fn a_model_of_another_format_is_fitted_first_and_keeps_its_own_motion() {
        let env = Env::new();
        small(&env);
        let from = mine(&env, "robot.fbx");
        let spec = |fit| {
            let draw = DrawChoice {
                clip: Some(1),
                looped: true,
            };
            let all = CharacterPlan {
                fit,
                draw: Some(draw),
                ..Default::default()
            };
            plan(&env, &from, all)
        };
        let e = spec(None).unwrap_err();
        assert!(e.detail.unwrap().contains("GLB로 바꾼 뒤"));
        let (state, _, error) = finish(&env, &spec(Some(fit(0.5))).unwrap());
        assert_eq!(state, JobState::Succeeded, "{error:?}");
        let done = made(&env);
        assert_eq!(done[0].format, "glb");
        assert_eq!(model_of(&env, &done[2]), done[0].id);
        assert_eq!(done[2].file_name, "robot walk 2방향.png");
    }

    /// 사람이 아닌 뼈대에는 옷이 붙어도 동작은 입힐 수 없다. 앞에서 한 것은 남고, 다시 하면 거기서 잇는다.
    #[test]
    fn a_step_that_fails_keeps_what_was_done_and_goes_on_from_there() {
        let env = Env::new();
        let from = mine(&env, "person.glb");
        let hat = mine(&env, "hat.glb");
        let motion = mine(&env, "motion.fbx");
        let hash = get(&env, &motion).hash;
        let bytes = env.lib.read_blob(&hash).unwrap();
        let spec = plan(
            &env,
            &from,
            CharacterPlan {
                items: vec![put(&hat, AttachSlot::Head)],
                motions: vec![MotionChoice {
                    motion_id: motion,
                    clip: 0,
                }],
                part: Some(2),
                texture: None,
                ..Default::default()
            },
        )
        .unwrap();
        env.damage(&hash);
        let (state, steps, _): End = finish(&env, &spec);
        assert_eq!(state, JobState::Failed);
        assert_eq!(
            steps,
            [NodeState::Succeeded, NodeState::Failed, NodeState::Pending]
        );
        let worn = made(&env);
        assert_eq!(worn.len(), 1);

        fs::write(env.lib.blob_path(&hash).unwrap(), bytes).unwrap();
        let again = |jobs: &Jobs| {
            let sql = "SELECT id FROM job ORDER BY id DESC";
            let id = env.lib.read(|c| Ok(c.query_row(sql, [], |r| r.get(0))?));
            let id: String = id.unwrap();
            jobs.retry(&id).unwrap();
            id
        };
        let (state, _, error) = run(&env, again);
        assert_eq!(state, JobState::Succeeded, "{error:?}");
        let done = made(&env);
        assert_eq!(done[0].id, worn[0].id, "붙이기는 다시 하지 않는다");
        assert_eq!(done[1].parent_id.as_ref(), Some(&worn[0].id));
    }

    /// 누운 모델처럼 그림이 잘못 나올 모델은 그리기 전에 멈춘다. 면이 규격보다 많은 것은 그림과 상관없다.
    #[test]
    fn a_wrong_model_is_not_drawn() {
        let env = Env::new();
        small(&env);
        let from = mine(&env, "person.glb");
        let asset = get(&env, &from).asset_id;
        base::set(&env.lib, &asset, Some(BaseKind::Body)).unwrap();
        let spec = |scale| {
            let all = CharacterPlan {
                fit: Some(fit(scale)),
                draw: Some(DrawChoice {
                    clip: None,
                    looped: true,
                }),
                ..Default::default()
            };
            plan(&env, &from, all).unwrap()
        };
        let (state, steps, error) = finish(&env, &spec(10.0));
        assert_eq!(state, JobState::Failed);
        assert_eq!(
            steps,
            [NodeState::Succeeded, NodeState::Failed, NodeState::Pending]
        );
        let detail = error.unwrap().detail.unwrap();
        assert!(detail.contains("그리기 전에 멈췄습니다"), "{detail}");

        env.lib
            .write(|tx| {
                let id = project::get(tx, &env.project)?.preset_revision_id.unwrap();
                let mut p = studio_storage::preset::get(tx, &id)?.spec;
                p.max_triangles = Some(1);
                let p = studio_storage::preset::save(tx, "가벼운 규격", &p)?;
                project::set_preset(tx, &env.project, Some(&p.id))
            })
            .unwrap();
        let (state, _, error) = finish(&env, &spec(0.99));
        assert_eq!(state, JobState::Succeeded, "{error:?}");
    }

    #[test]
    fn what_cannot_be_done_is_told_before_starting() {
        let env = Env::new();
        let from = mine(&env, "person.glb");
        let motion = mine(&env, "motion.fbx");
        let ball = mine(&env, "ball.glb");
        let why = |from: &str, p: CharacterPlan| {
            let e = plan(&env, from, p).unwrap_err();
            (e.code, e.detail.unwrap_or_default())
        };
        let empty = why(&from, CharacterPlan::default());
        assert!(empty.1.contains("이어서 할 일"), "{empty:?}");
        let wear = |clip| CharacterPlan {
            motions: vec![MotionChoice {
                motion_id: motion.clone(),
                clip,
            }],
            ..Default::default()
        };
        assert_eq!(why(&from, wear(2)).0, ErrorCode::NoAnimation);
        assert!(why(&ball, wear(0)).1.contains("뼈대"));
        let part = |n| CharacterPlan {
            part: Some(n),
            ..Default::default()
        };
        for n in [0, 1, 101] {
            assert_eq!(why(&from, part(n)).0, ErrorCode::InvalidInput);
        }
        let item = |id: &str| CharacterPlan {
            items: vec![put(id, AttachSlot::Head)],
            ..Default::default()
        };
        assert!(why(&from, item(&motion)).1.contains("GLB"));
        assert!(why(&from, item(&from)).1.contains("자신"));
        let draw = CharacterPlan {
            draw: Some(DrawChoice {
                clip: None,
                looped: true,
            }),
            ..Default::default()
        };
        assert!(why(&from, draw).1.contains("규격"));
    }

    /// 화면은 지금 몇 번째 단계이고 무엇을 하는지 안다.
    #[test]
    fn the_screen_hears_which_step_is_running() {
        let env = Env::new();
        small(&env);
        let from = mine(&env, "person.glb");
        let hat = mine(&env, "hat.glb");
        let all = CharacterPlan {
            items: vec![put(&hat, AttachSlot::Head)],
            draw: Some(DrawChoice {
                clip: None,
                looped: true,
            }),
            ..Default::default()
        };
        let spec = plan(&env, &from, all).unwrap();
        let heard = Arc::new(Mutex::new(vec![]));
        let (tx, rx) = std::sync::mpsc::channel();
        let jobs = Jobs::start(env.lib.clone(), {
            let heard = heard.clone();
            move |e: JobEvent| {
                if let Some(step) = &e.step {
                    heard.lock().unwrap().push((step.clone(), e.done, e.total));
                }
                let _ = tx.send(e.state);
            }
        })
        .unwrap();
        jobs.submit(&spec).unwrap();
        while rx.recv_timeout(Duration::from_secs(60)).unwrap() == JobState::Running {}
        let heard = heard.lock().unwrap();
        assert_eq!(heard[0], ("hat 붙이기".into(), 0, 3));
        assert!(heard.contains(&("모델 검사하기".into(), 1, 3)), "{heard:?}");
        assert!(heard.contains(&("그림 그리기".into(), 2, 3)), "{heard:?}");
        assert!(
            heard.contains(&("그림 그리기 (2/2)".into(), 2, 3)),
            "{heard:?}"
        );
    }

    /// 모자를 쓰고 `looped`대로 그리는 순서. `look`이면 그리기 전에 멈춘다.
    fn hat_and_draw(env: &Env, from: &str, hat: &str, look: bool) -> JobSpec {
        let all = CharacterPlan {
            items: vec![put(hat, AttachSlot::Head)],
            look,
            draw: Some(DrawChoice {
                clip: None,
                looped: true,
            }),
            ..Default::default()
        };
        plan(env, from, all).unwrap()
    }

    #[test]
    fn tc_m17_05_a_model_is_looked_at_before_it_is_drawn() {
        let env = Env::new();
        small(&env);
        let (from, hat) = (mine(&env, "person.glb"), mine(&env, "hat.glb"));
        let spec = hat_and_draw(&env, &from, &hat, true);
        let (state, steps, _) = finish(&env, &spec);
        assert_eq!(state, JobState::AwaitingReview);
        use NodeState::{AwaitingReview, Pending, Skipped, Succeeded};
        assert_eq!(steps, [Succeeded, AwaitingReview, Pending, Pending]);
        let seen = made(&env);
        assert_eq!(seen[0].id, seen[1].id, "모자를 쓴 모델을 본다");

        let latest = || {
            let sql = "SELECT id FROM job ORDER BY id DESC";
            let id = env.lib.read(|c| Ok(c.query_row(sql, [], |r| r.get(0))?));
            id.unwrap()
        };
        let decide = |rejected: Vec<String>| {
            run(&env, |jobs: &Jobs| {
                let id: String = latest();
                jobs.decide(&id, &rejected).unwrap();
                id
            })
        };
        let (state, steps, error) = decide(vec![]);
        assert_eq!(state, JobState::Succeeded, "{error:?}");
        assert_eq!(steps, [Succeeded; 4]);
        assert_eq!(model_of(&env, &made(&env)[3]), seen[0].id);

        // 다른 모델은 다시 묻고, 그만두면 그리지 않는다. 만든 모델은 남는다.
        let other = mine(&env, "robot.glb");
        assert_eq!(
            finish(&env, &hat_and_draw(&env, &from, &other, true)).0,
            JobState::AwaitingReview
        );
        let (state, steps, _) = decide(vec!["1".into()]);
        assert_eq!(state, JobState::Cancelled);
        assert_eq!(steps, [Succeeded, Skipped, Skipped, Skipped]);
    }

    /// 앞이 같으면 만들어 둔 것을 쓰고, 바뀐 단계부터 한다.
    #[test]
    fn only_what_changed_is_made_again() {
        let env = Env::new();
        small(&env);
        let (from, hat) = (mine(&env, "person.glb"), mine(&env, "hat.glb"));
        let first = hat_and_draw(&env, &from, &hat, false);
        assert_eq!(finish(&env, &first).0, JobState::Succeeded);
        let old = made(&env);

        let mut second = first.clone();
        let JobSpec::Character(chain) = &mut second else {
            panic!("다른 작업이다")
        };
        chain.steps.insert(1, Step::Reduce { part: 2 });
        assert_eq!(finish(&env, &second).0, JobState::Succeeded);
        let new = made(&env);
        assert_eq!(new[0].id, old[0].id, "모자는 다시 붙이지 않는다");
        assert_eq!(new[1].parent_id.as_ref(), Some(&old[0].id));
        assert_ne!(new[3].id, old[2].id, "모델이 달라져 다시 그린다");

        // 똑같이 하면 그림도 전의 것이다. 지운 그림이면 새로 그린다.
        assert_eq!(finish(&env, &first).0, JobState::Succeeded);
        assert_eq!(made(&env)[2].id, old[2].id);
        let sheet = [old[2].asset_id.clone()];
        env.lib
            .write(|tx| asset::set_deleted(tx, &sheet, true))
            .unwrap();
        assert_eq!(finish(&env, &first).0, JobState::Succeeded);
        let redrawn = made(&env)[2].clone();
        assert_ne!(redrawn.id, old[2].id);

        // 결과의 파일이 없어졌으면 기록만 믿지 않고 다시 만든다.
        std::fs::remove_file(env.lib.blob_path(&redrawn.hash).unwrap()).unwrap();
        assert_eq!(finish(&env, &first).0, JobState::Succeeded);
        let again = made(&env)[2].clone();
        assert_ne!(again.id, redrawn.id);
        assert!(env.lib.read_blob(&again.hash).is_ok());
    }

    #[test]
    fn the_sheet_of_a_long_order_can_be_exported() {
        let env = Env::new();
        small(&env);
        let from = mine(&env, "person.glb");
        let hat = mine(&env, "hat.glb");
        let all = CharacterPlan {
            items: vec![put(&hat, AttachSlot::Head)],
            draw: Some(DrawChoice {
                clip: None,
                looped: true,
            }),
            ..Default::default()
        };
        let (state, _, error) = finish(&env, &plan(&env, &from, all).unwrap());
        assert_eq!(state, JobState::Succeeded, "{error:?}");
        let sheet = made(&env).pop().unwrap();
        for id in env.lib.read(|c| revision::lineage(c, &sheet.id)).unwrap() {
            let source = studio_core::SourceInfo {
                creator: Some("나".into()),
                ..Env::source(SourceOrigin::SelfMade)
            };
            crate::license::set_source(&env.lib, &get(&env, &id).asset_id, &source).unwrap();
        }
        let (item, out) = export_one(&env, &sheet);
        assert!(out.join(item["path"].as_str().unwrap()).is_file());
    }
}
