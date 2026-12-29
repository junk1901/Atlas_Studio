//! 다른 모델의 출발점으로 쓸 모델을 등록한다.

use studio_core::{AppError, BaseKind, ErrorCode, Result};
use studio_storage::{Library, base, revision};

use crate::model;

/// 등록하거나 종류를 바꾼다. `None`이면 등록을 푼다. 고칠 곳이 있는 모델도 등록은 되고, 쓰기로 할 때 막힌다.
pub fn set(lib: &Library, asset_id: &str, kind: Option<BaseKind>) -> Result<()> {
    let made = lib.read(|c| revision::list(c, asset_id))?;
    let first = made
        .last()
        .ok_or_else(|| AppError::new(ErrorCode::NotFound).with_detail(asset_id))?;
    if kind.is_some() && first.model.is_none() && first.format != "blend" {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail("3D 모델이 아닙니다"));
    }
    for r in made.iter().filter(|_| kind.is_some()) {
        // 뼈대와 위상을 적지 않던 때에 가져온 파일이다.
        if r.model.as_ref().is_some_and(|m| m.topology.is_none()) {
            model::read_again(lib, r)?;
        }
    }
    lib.write(|tx| base::set(tx, asset_id, kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        jobs::JobSpec,
        model::{check, normalize},
        review,
        testing::Env,
    };
    use std::{fs, path::Path};
    use studio_adapters::blender::{self, Blender};
    use studio_core::{
        BaseMesh, Decision, DecisionRequest, ModelNormalize, RevisionState, RightsState, Skeleton,
        SourceOrigin, ToolInfo, ToolKind, recipe::UpAxis,
    };
    use studio_storage::asset;

    const KEEP: ModelNormalize = ModelNormalize {
        scale: 1.0,
        up: UpAxis::Y,
        turn: 0,
        center: false,
        blender: None,
        lost: vec![],
        skipped: vec![],
        without: vec![],
    };

    fn robot(name: &str) -> Vec<u8> {
        fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn bases(env: &Env) -> Vec<BaseMesh> {
        env.lib.read(|c| base::list(c, &env.project)).unwrap()
    }

    fn approve(env: &Env, id: &str) -> Result<()> {
        let request = DecisionRequest {
            revision_id: id.into(),
            project_id: env.project.clone(),
            decision: Decision::Approved,
            note: String::new(),
            waived_rules: vec![],
        };
        review::decide(&env.lib, &request).map(drop)
    }

    fn fake(env: &Env) -> Blender {
        blender::fake(&crate::testing::fake_tool(), &env.dir.path().join("bin"))
    }

    #[test]
    fn tc_m07_06_glb_and_blend_are_registered_with_kind_skeleton_rights_and_version() {
        let env = Env::new();
        let mut mine = Env::source(SourceOrigin::SelfMade);
        mine.creator = Some("나".into());
        let (glb, first) = env.import("로봇.glb", &robot("robot.glb"), mine);
        let unknown = Env::source(SourceOrigin::Unknown);
        let (blend, file) = env.import("몸.blend", b"BLENDER-v502", unknown);
        assert_eq!(bases(&env), []);
        set(&env.lib, &glb, Some(BaseKind::Object)).unwrap();
        set(&env.lib, &blend, Some(BaseKind::Body)).unwrap();

        // 승인하기 전에는 쓸 버전이 없다.
        let [robot, body] = &bases(&env)[..] else {
            panic!("둘이 아니다");
        };
        assert_eq!((&*robot.name, robot.kind), ("로봇", BaseKind::Object));
        assert_eq!(robot.rights, RightsState::Cleared);
        assert_eq!((&robot.latest.id, &robot.ready), (&first, &None));
        let info = robot.latest.model.as_ref().unwrap();
        assert_eq!(info.skeleton, Some(Skeleton::Other));
        assert!(info.topology.is_some());
        assert_eq!((&*body.name, body.kind), ("몸", BaseKind::Body));
        assert_eq!(body.rights, RightsState::Unknown);
        assert_eq!((&*body.latest.format, &body.latest.model), ("blend", &None));

        // BLEND는 Blender로 GLB를 만들고, 그것을 쓰기로 해야 쓸 수 있다.
        assert_eq!(approve(&env, &file).err().map(|e| e.code), None);
        assert_eq!(bases(&env)[1].ready, None, "BLEND 자체는 쓸 수 없다");
        let made = normalize(&env.lib, &file, &KEEP, Some(&fake(&env)), &env.item()).unwrap();
        assert_eq!(bases(&env)[1].latest.id, made);
        approve(&env, &made).unwrap();
        let body = bases(&env).remove(1);
        let ready = body.ready.unwrap();
        assert_eq!(
            (ready.id, ready.seq, &*ready.format),
            (made.clone(), 2, "glb")
        );

        // 새 버전을 만들어도 쓰기로 할 때까지는 앞의 버전을 쓴다.
        let half = ModelNormalize { scale: 0.5, ..KEEP };
        let next = normalize(&env.lib, &made, &half, None, &env.item()).unwrap();
        let body = bases(&env).remove(1);
        assert_eq!((&body.latest.id, &body.ready.unwrap().id), (&next, &made));
        approve(&env, &next).unwrap();
        let body = bases(&env).remove(1);
        assert_eq!(body.ready.unwrap().seq, 3);
        let old = env.lib.read(|c| revision::get(c, &made)).unwrap();
        assert_eq!(old.state, RevisionState::Superseded, "앞의 버전도 남는다");
    }

    #[test]
    fn a_base_can_change_its_kind_and_be_taken_back() {
        let env = Env::new();
        let mine = || Env::source(SourceOrigin::SelfMade);
        let (id, _) = env.import("robot.glb", &robot("robot.glb"), mine());
        let kind = || env.lib.read(|c| asset::detail(c, &id)).unwrap().base;
        assert_eq!(kind(), None);
        for to in [Some(BaseKind::Body), Some(BaseKind::Equipment), None, None] {
            set(&env.lib, &id, to).unwrap();
            assert_eq!(kind(), to);
        }
        // 지운 에셋은 목록에서 빠졌다가 되살리면 돌아온다.
        set(&env.lib, &id, Some(BaseKind::Body)).unwrap();
        let delete = |gone| {
            env.lib
                .write(|tx| asset::set_deleted(tx, std::slice::from_ref(&id), gone))
                .unwrap()
        };
        delete(true);
        assert_eq!(bases(&env), []);
        delete(false);
        assert_eq!(bases(&env).len(), 1);

        let (picture, _) = env.import("검.png", &Env::picture(1), mine());
        let e = set(&env.lib, &picture, Some(BaseKind::Object)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        let e = set(&env.lib, "없음", Some(BaseKind::Object)).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }

    #[test]
    fn only_a_body_must_be_as_tall_as_a_person() {
        let env = Env::new();
        let (id, first) = env.import(
            "손.glb",
            &robot("robot.glb"),
            Env::source(SourceOrigin::SelfMade),
        );
        let small = ModelNormalize { scale: 0.1, ..KEEP };
        let small = normalize(&env.lib, &first, &small, None, &env.item()).unwrap();
        let wrong = || {
            let found = check(&env.lib, &small, &env.project).unwrap();
            found.iter().any(|f| f.rule_id == "mesh.scale")
        };
        assert!(wrong(), "캐릭터로 가져온 17cm짜리다");
        for kind in BaseKind::ALL {
            set(&env.lib, &id, Some(*kind)).unwrap();
            assert_eq!(wrong(), *kind == BaseKind::Body, "{kind:?}");
        }
        // 오류가 있으면 쓰기로 할 수 없어 쓸 버전도 없다.
        set(&env.lib, &id, Some(BaseKind::Body)).unwrap();
        assert_eq!(
            approve(&env, &small).unwrap_err().code,
            ErrorCode::ApprovalBlocked
        );
        assert_eq!(bases(&env)[0].ready, None);
    }

    #[test]
    fn a_model_read_by_an_older_version_is_read_again() {
        let env = Env::new();
        let mine = Env::source(SourceOrigin::SelfMade);
        let (id, _) = env.import("robot.glb", &robot("robot.glb"), mine);
        env.lib
            .write(|tx| {
                tx.execute(
                    "UPDATE media_meta SET probe_version = 6,
                     meta_json = json_remove(meta_json, '$.model.topology', '$.model.skeleton')",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        set(&env.lib, &id, Some(BaseKind::Body)).unwrap();
        let info = bases(&env).remove(0).latest.model.unwrap();
        assert_eq!(info.skeleton, Some(Skeleton::Other));
        assert!(info.topology.is_some());
    }

    /// 실제 Blender로 만든 BLEND를 바꾼다. 실행법은 `model.rs`의 `real_blender` 시험과 같다.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m07_06_real_blender_turns_a_blend_into_a_base() {
        let env = Env::new();
        let blender = crate::model::tests::real();
        let make =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/model/blend.py");
        let made = std::process::Command::new(&blender.exe)
            .args(["-b", "--factory-startup", "--python-exit-code", "1", "-P"])
            .arg(make)
            .arg("--")
            .arg(env.dir.path())
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );

        let names = [
            "body", "plain", "outside", "network", "linked", "face", "merged", "posed", "controls",
        ];
        let files = names.map(|name| {
            let name = format!("{name}.blend");
            let bytes = fs::read(env.dir.path().join(&name)).unwrap();
            let (id, file) = env.import(&name, &bytes, Env::source(SourceOrigin::SelfMade));
            // 뼈가 둘뿐이라 몸으로는 쓸 수 없지만 옷으로는 멀쩡하다.
            set(&env.lib, &id, Some(BaseKind::Garment)).unwrap();
            file
        });
        let (tx, heard) = std::sync::mpsc::channel();
        let tell = move |step, done, total| tx.send((step, done, total)).unwrap();
        let item = crate::Item {
            report: Some(std::sync::Arc::new(tell)),
            ..env.item()
        };
        let (lib, blender) = (&env.lib, &blender);
        let run = |f: &String| normalize(lib, f, &KEEP, Some(blender), &item);
        let run = &run;
        // Blender를 한꺼번에 너무 많이 켜면 느려져 제한 시간을 넘긴다.
        let all = files.chunks(5).flat_map(|some| {
            std::thread::scope(|s| {
                let all: Vec<_> = some.iter().map(|f| s.spawn(move || run(f))).collect();
                let all = all.into_iter().map(|t| t.join().unwrap());
                all.collect::<Vec<_>>()
            })
        });
        let mut made: std::collections::HashMap<_, _> = names.into_iter().zip(all).collect();
        // 무엇을 하는지는 0.2초마다 보므로 마지막 소식만 꼭 들린다.
        let last = (Some("동작을 옮기고 있습니다".into()), 1, 1);
        assert!(heard.try_iter().any(|h| h == last));
        let mut to_glb = |name: &str| made.remove(name).unwrap();
        let lost = |id: &str| {
            let found = check(&env.lib, id, &env.project).unwrap();
            found.into_iter().map(|f| f.message).collect::<Vec<_>>()
        };
        for name in ["body", "plain"] {
            let id = to_glb(name).unwrap();
            let made = env
                .lib
                .read(|c| revision::get(c, &id))
                .unwrap()
                .model
                .unwrap();
            // 대칭은 적용되고, 숨긴 모양은 빠지고, 숨긴 뼈대는 남는다.
            let size = made.size.unwrap().map(|v| (v * 1e3).round() / 1e3);
            assert_eq!((made.meshes, size), (1, [1.0, 1.7, 0.4]), "{name}");
            assert_eq!((made.bones, made.skeleton), (2, Some(Skeleton::Mixamo)));
            assert_eq!((made.clips.len(), &*made.clips[0].name), (1, "숙이기"));
            assert_eq!(made.clips[0].duration_ms, 2000);
            assert_eq!((made.textures, &*made.materials[0]), (1, "살"));
            assert_eq!(lost(&id), Vec::<String>::new(), "{name}");
            approve(&env, &id).unwrap();
        }
        let ready = bases(&env).iter().filter(|b| b.ready.is_some()).count();
        assert_eq!(ready, 2);
        assert!(
            !env.dir.path().join("ran.txt").exists(),
            "스크립트가 돌았다"
        );

        // 모디파이어를 적용해도 표정과 표정을 움직이는 드라이버가 남는다.
        let gltf = |id: &str| {
            let hash = env.lib.read(|c| revision::get(c, id)).unwrap().hash;
            let bytes = env.lib.read_blob(&hash).unwrap();
            let size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
            let json: serde_json::Value = serde_json::from_slice(&bytes[20..20 + size]).unwrap();
            json
        };
        let range = |v: &serde_json::Value, at: &serde_json::Value| {
            let a = &v["accessors"][at.as_u64().unwrap() as usize];
            ["min", "max"].map(|end| {
                let end = a[end].as_array().unwrap();
                let end = end
                    .iter()
                    .map(|n| (n.as_f64().unwrap() * 1e3).round() / 1e3);
                end.collect::<Vec<_>>()
            })
        };
        let v = gltf(&to_glb("face").unwrap());
        let mesh = &v["meshes"][0];
        assert_eq!(mesh["extras"]["targetNames"][0], "웃음");
        let part = &mesh["primitives"][0];
        let whole = [vec![-0.5, 0.0, -0.2], vec![0.5, 1.7, 0.2]];
        assert_eq!(range(&v, &part["attributes"]["POSITION"]), whole);
        let smile = range(&v, &part["targets"][0]["POSITION"]);
        assert_eq!(smile, [vec![-0.3, 0.0, 0.0], vec![0.3, 0.0, 0.0]]);
        let moved = v["animations"][0]["channels"].as_array().unwrap();
        assert!(moved.iter().any(|c| c["target"]["path"] == "weights"));

        // 숨긴 도우미로 다듬은 모양도 남고, 자세를 취한 채 저장했어도 기본 자세에서 뽑는다.
        let v = gltf(&to_glb("posed").unwrap());
        let part = &v["meshes"][0]["primitives"][0];
        let wide = [vec![-1.0, 0.0, -0.2], vec![1.0, 1.7, 0.2]];
        assert_eq!(range(&v, &part["attributes"]["POSITION"]), wide);

        // 조종용 뼈가 더 많으면 몸을 움직이는 뼈만 남기고, 한 프레임뿐인 포즈는 빼고, 줄어든 것을 알린다.
        let id = to_glb("controls").unwrap();
        let made = env.lib.read(|c| revision::get(c, &id)).unwrap().model;
        assert_eq!(made.unwrap().bones, 2);
        let said = lost(&id);
        let what = "조종용 뼈 3개, 한 프레임뿐인 포즈 1개, 계산으로 내는 색 1개, 높이 그림 1개";
        assert!(said.iter().any(|m| m.contains(what)), "{said:?}");

        // 계산으로 내는 색은 대표 색으로 바꾸고, 그림이 있는 재질은 건드리지 않는다.
        let v = gltf(&id);
        let nodes = v["nodes"].as_array().unwrap();
        let teeth = nodes.iter().find(|n| n["name"] == "이").unwrap();
        assert!(teeth["skin"].is_u64(), "뼈를 따라가지 않는다: {teeth}");
        let material = |name: &str| {
            let all = v["materials"].as_array().unwrap();
            all.iter().find(|m| m["name"] == name).unwrap().clone()
        };
        let paint = |name: &str| material(name)["pbrMetallicRoughness"].clone();
        assert!(material("계산")["normalTexture"].is_null());
        assert!(material("방향")["normalTexture"].is_object());
        let color = paint("계산")["baseColorFactor"].as_array().unwrap().clone();
        let color = color
            .iter()
            .map(|c| (c.as_f64().unwrap() * 1e3).round() / 1e3);
        assert_eq!(color.collect::<Vec<_>>(), [0.1, 0.2, 0.3, 1.0]);
        let skin = paint("살");
        assert!(skin["baseColorTexture"].is_object() && skin["baseColorFactor"].is_null());

        // 이 PC에 있는 그림도 끌어오지 않고, 무엇이 빠졌는지 알린다.
        let id = to_glb("outside").unwrap();
        let made = env
            .lib
            .read(|c| revision::get(c, &id))
            .unwrap()
            .model
            .unwrap();
        assert_eq!(made.textures, 1);
        let said = lost(&id);
        assert!(said[0].contains("비밀.png, 옷.png"), "{said:?}");

        for (name, why) in [
            ("network", "다른 컴퓨터"),
            ("linked", "다른 BLEND"),
            ("merged", "웃음"),
        ] {
            let e = to_glb(name).unwrap_err();
            assert!(
                e.detail.as_ref().is_some_and(|d| d.contains(why)),
                "{name}: {e:?}"
            );
        }
    }

    #[test]
    fn a_blend_needs_blender() {
        let env = Env::new();
        let mine = Env::source(SourceOrigin::SelfMade);
        let (_, file) = env.import("몸.blend", b"BLENDER-v502", mine);
        let tool = |problem: Option<ErrorCode>| ToolInfo {
            kind: ToolKind::Blender,
            path: Some("blender.exe".into()),
            version: None,
            problem: problem.map(Into::into),
        };
        let spec = |problem| {
            let script = Path::new("run.py");
            JobSpec::model(
                &env.lib,
                &env.project,
                &file,
                KEEP,
                || tool(problem),
                script,
            )
        };
        assert!(spec(None).is_ok());
        let e = spec(Some(ErrorCode::ToolMissing)).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolMissing);
    }
}
