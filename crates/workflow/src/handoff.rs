//! 웹 서비스에 올릴 그림과 안내 글을 폴더로 내보내고, 받은 모델을 그 그림에 잇는다.

use std::{fs, io::ErrorKind, path::PathBuf};

use studio_core::{
    AppError, ErrorCode, HandoffFolder, HandoffResult, ImportOptions, ReferencePlace, Result,
    SourceInfo, SourceOrigin, path::safe_file_name,
};
use studio_processing::{mesh, probe::canonical};
use studio_storage::{Library, asset, handoff, reference, revision};

use crate::{bundle::Unit, export::target_root, jobs::JobSpec, reference::check, turntable::side};

/// 고른 그림을 올리는 순서대로 이름 붙여 새 폴더에 넣고, 무엇을 내보냈는지 남긴다.
pub fn export(lib: &Library, set_id: &str, target: &str) -> Result<HandoffFolder> {
    target_root(lib, target)?;
    let upload = check(lib, set_id)?.upload;
    let set = lib.read(|c| reference::get(c, set_id))?;
    let views = set.views.iter();
    // 네 방향의 순서가 곧 방위각의 순서라 묶음의 순서와 같다.
    let views: Vec<_> = views
        .filter(|v| upload.contains(&v.azimuth_deg))
        .map(|v| ReferencePlace {
            azimuth_deg: v.azimuth_deg,
            revision_id: v.revision_id.clone(),
        })
        .collect();
    if views.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail("올릴 그림이 없습니다"));
    }
    let folder = new_folder(
        PathBuf::from(target).join(format!("{} Tripo에 올리기", safe_file_name(&set.name))),
    )?;
    let fill = || {
        let mut files = vec![];
        for (i, v) in views.iter().enumerate() {
            // 맞춘 그림은 언제나 PNG다.
            let name = format!("{} {}.png", i + 1, side(v.azimuth_deg)?);
            let hash = lib.read(|c| revision::get(c, &v.revision_id))?.hash;
            // 보관소의 파일은 읽기 전용이라, 복사하면 그 속성까지 따라간다.
            fs::write(folder.join(&name), fs::read(lib.blob_path(&hash)?)?)?;
            files.push((name, v.azimuth_deg));
        }
        fs::write(folder.join("읽어 주세요.txt"), guide(&set.name, &files))?;
        lib.write(|tx| handoff::create(tx, set_id, &views))
    };
    if let Err(e) = fill() {
        // 방금 만든 폴더라 다른 파일은 없다.
        let _ = fs::remove_dir_all(&folder);
        return Err(e);
    }
    Ok(HandoffFolder {
        path: folder.to_string_lossy().into_owned(),
        pictures: views.len() as u32,
    })
}

/// 있는 폴더는 건드리지 않고 이름 뒤에 번호를 붙여 새로 만든다.
fn new_folder(path: PathBuf) -> Result<PathBuf> {
    let mut at = path.clone();
    for n in 2.. {
        match fs::create_dir(&at) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                at = PathBuf::from(format!("{} {n}", path.display()));
            }
            made => {
                made?;
                break;
            }
        }
    }
    Ok(at)
}

/// 서비스의 네 칸 이름.
fn slot(azimuth_deg: f64) -> &'static str {
    match azimuth_deg as u32 {
        0 => "Front",
        90 => "Left",
        180 => "Back",
        _ => "Right",
    }
}

fn guide(name: &str, files: &[(String, f64)]) -> String {
    let list: String = files
        .iter()
        .map(|(file, at)| format!("  {file}  ->  {} 칸\n", slot(*at)))
        .collect();
    let put = match files.len() {
        1 => "그림 한 장으로 만드는 칸에 그림을 넣습니다. 무료 요금제에서도 됩니다.",
        _ => {
            "그림 여러 장을 넣는 Multi-view를 고르고, 위에 적힌 칸에 하나씩 넣습니다. 남는 칸은 비워 둡니다. Pro 요금제부터 됩니다."
        }
    };
    let swap = match files.iter().any(|(_, at)| at % 180.0 != 0.0) {
        true => "\n   옆모습이 반대로 만들어지면 Left와 Right를 바꿔 넣고 다시 만드세요.",
        false => "",
    };
    format!(
        "\"{name}\"을(를) Tripo에서 3D 모델로 만드는 방법

올릴 그림
{list}
순서
1. https://www.tripo3d.ai 에 로그인하고 3D Workspace를 엽니다.
2. {put}{swap}
3. 상업용으로 쓸 모델이면 유료 요금제에서 비공개(Private)로 만드세요.
   무료로 만든 것은 상업용으로 쓸 수 없고, 나중에 구독해도 바뀌지 않습니다.
4. 다 만들어지면 GLB로 내려받습니다. 뼈대를 넣었으면 FBX로 받습니다.
5. https://www.tripo3d.ai/terms 를 열어 그날의 약관을 PDF로 저장합니다.
   상업용으로 내보낼 때 필요합니다.
6. ATLAS STUDIO의 방향별 묶음에서 \"받은 모델 넣기\"를 누릅니다.

Tripo의 화면과 요금은 바뀔 수 있습니다. 만들기 전에 드는 크레딧을 화면에서 확인하세요.
"
    )
    .replace('\n', "\r\n")
}

/// 서비스에서 받은 모델을 올린 그림에 이어 등록하는 작업.
pub fn receive(lib: &Library, units: Vec<Unit>, result: HandoffResult) -> Result<JobSpec> {
    // ZIP에는 그림이 따로 들어 있을 수 있다. 모델만 넣는다.
    let model = |u: &Unit| mesh::readable(canonical(&u.main.ext()));
    let units: Vec<_> = units
        .into_iter()
        .filter(|u| u.problem.is_some() || model(u))
        .collect();
    if units.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("3D 모델 파일이 없습니다. GLB나 FBX로 내려받은 파일을 골라 주세요"));
    }
    let (project_id, category) = lib.read(|c| {
        let sent = handoff::get(c, &result.handoff_id)?;
        let first = revision::get(c, &sent.views[0].revision_id)?;
        Ok((
            reference::get(c, &sent.set_id)?.project_id,
            asset::detail(c, &first.asset_id)?.row.category,
        ))
    })?;
    Ok(JobSpec::Import {
        units,
        options: ImportOptions {
            project_id,
            category,
            source: SourceInfo {
                origin: SourceOrigin::AiGenerated,
                url: Some("https://www.tripo3d.ai".into()),
                creator: None,
                tool: Some("Tripo".into()),
                tool_version: result.model.clone(),
            },
            keep_unreadable: false,
            handoff: Some(result),
        },
        ffmpeg: None,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::{
        license,
        reference::tests::{bundle, figure, run},
        testing::Env,
    };
    use studio_core::{LicenseTerms, Permission, RightsState, ServicePlan};

    /// 앞과 비스듬한 그림을 맞춘 묶음. 비스듬한 그림은 Tripo가 받지 않는다.
    fn ready(env: &Env) -> (String, Vec<String>) {
        let (set, assets) = bundle(
            env,
            &[
                ("앞.png", figure(400, 700, 600), 0.0),
                ("왼쪽.png", figure(400, 700, 598), 90.0),
                ("비스듬.png", figure(400, 700, 596), 45.0),
            ],
        );
        run(env, &set).unwrap();
        (set.id, assets)
    }

    fn target(env: &Env) -> String {
        let dir = env.dir.path().join("받는 곳");
        fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    }

    fn glb() -> Vec<u8> {
        fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/model/robot.glb"
        ))
        .unwrap()
    }

    fn result(handoff_id: &str, license_id: Option<String>) -> HandoffResult {
        HandoffResult {
            handoff_id: handoff_id.into(),
            plan: ServicePlan::PaidPrivate,
            model: Some("P2.0".into()),
            made_on: "2026-12-27".into(),
            license_id,
        }
    }

    /// 받은 파일을 화면에서 고른 것처럼 등록한다.
    fn receive(env: &Env, name: &str, bytes: &[u8], result: HandoffResult) -> Result<String> {
        let units = vec![env.file(name, bytes).into()];
        let JobSpec::Import { units, options, .. } = super::receive(&env.lib, units, result)?
        else {
            unreachable!()
        };
        let made = crate::import::import_file(&env.lib, &units[0], &options, None, &env.item())?;
        Ok(made.asset_id.unwrap())
    }

    fn terms(env: &Env, proof: bool) -> String {
        let terms = LicenseTerms {
            name: "Tripo 약관".into(),
            spdx: None,
            source_url: Some("https://www.tripo3d.ai/terms".into()),
            creator: None,
            commercial_use: Permission::Yes,
            modification: Permission::Yes,
            attribution_text: None,
            share_alike: false,
            terms_captured_at: None,
        };
        let copy = env.file("약관.pdf", b"%PDF-1.7");
        license::add(&env.lib, &terms, proof.then_some(&*copy), &[])
            .unwrap()
            .id
    }

    fn state(env: &Env, asset_id: &str) -> RightsState {
        let asset = env.lib.read(|c| asset::detail(c, asset_id)).unwrap();
        license::rights(&env.lib, &asset.revisions[0].id)
            .unwrap()
            .state
    }

    #[test]
    fn the_folder_holds_the_chosen_pictures_in_order_and_a_guide() {
        let env = Env::new();
        let (set, _) = ready(&env);
        let first = export(&env.lib, &set, &target(&env)).unwrap();
        assert_eq!(first.pictures, 2);
        let mut names: Vec<_> = fs::read_dir(&first.path)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["1 앞.png", "2 왼쪽.png", "읽어 주세요.txt"]);
        let guide = fs::read_to_string(format!("{}/읽어 주세요.txt", first.path)).unwrap();
        assert!(
            guide.contains("1 앞.png") && guide.contains("Left"),
            "{guide}"
        );

        let now = env.lib.read(|c| reference::get(c, &set)).unwrap();
        let sent: Vec<_> = now.handoffs[0]
            .views
            .iter()
            .map(|v| v.azimuth_deg)
            .collect();
        assert_eq!(sent, [0.0, 90.0]);
        assert_eq!(
            now.handoffs[0].views[0].revision_id,
            now.views[0].revision_id
        );

        // 다시 내보내도 앞의 폴더를 덮어쓰지 않는다.
        let again = export(&env.lib, &set, &target(&env)).unwrap();
        assert_ne!(again.path, first.path);
        assert_eq!(fs::read_dir(&first.path).unwrap().count(), 3);
    }

    #[test]
    fn nothing_is_left_behind_when_there_is_nothing_to_upload() {
        let env = Env::new();
        let (set, _) = bundle(&env, &[("왼쪽.png", figure(400, 700, 600), 90.0)]);
        run(&env, &set).unwrap();
        let e = export(&env.lib, &set.id, &target(&env)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert_eq!(fs::read_dir(target(&env)).unwrap().count(), 0);
        assert_eq!(env.count("handoff"), 0);
    }

    #[test]
    fn tc_m18_10_a_received_model_remembers_what_was_uploaded() {
        let env = Env::new();
        let (set, _) = ready(&env);
        export(&env.lib, &set, &target(&env)).unwrap();
        let now = env.lib.read(|c| reference::get(c, &set)).unwrap();
        let sent = now.handoffs[0].clone();
        // 내보낸 다음 묶음을 다시 맞춰도 올린 그림은 그대로다.
        run(&env, &now).unwrap();
        let id = receive(&env, "tripo.glb", &glb(), result(&sent.id, None)).unwrap();

        let made = env.lib.read(|c| asset::detail(c, &id)).unwrap();
        assert_eq!(made.source.origin, SourceOrigin::AiGenerated);
        assert_eq!(made.source.tool.as_deref(), Some("Tripo"));
        assert_eq!(made.source.tool_version.as_deref(), Some("P2.0"));
        let received = made.received.unwrap();
        assert_eq!(received.handoff, sent);
        assert_eq!(received.plan, ServicePlan::PaidPrivate);
        assert_eq!(
            (&*received.made_on, &*received.set_name),
            ("2026-12-27", "소녀")
        );
        let line = env
            .lib
            .read(|c| studio_storage::revision::lineage(c, &made.revisions[0].id))
            .unwrap();
        assert!(sent.views.iter().all(|v| line.contains(&v.revision_id)));
    }

    /// 먼저 그냥 가져온 파일도 나중에 이을 수 있다.
    #[test]
    fn a_model_already_in_the_library_is_linked() {
        let env = Env::new();
        let (set, _) = ready(&env);
        export(&env.lib, &set, &target(&env)).unwrap();
        let sent = env.lib.read(|c| reference::get(c, &set)).unwrap().handoffs[0].clone();
        let unknown = Env::source(SourceOrigin::Unknown);
        let (before, _) = env.import("tripo.glb", &glb(), unknown);
        let id = receive(&env, "tripo.glb", &glb(), result(&sent.id, None)).unwrap();
        assert_eq!(id, before);
        let made = env.lib.read(|c| asset::detail(c, &id)).unwrap();
        assert_eq!(made.source.tool.as_deref(), Some("Tripo"));
        // 두 번 넣어도 한 번만 잇는다.
        receive(&env, "tripo.glb", &glb(), result(&sent.id, None)).unwrap();
        assert_eq!(env.count("handoff_result"), 1);
    }

    /// 앱의 모델을 그린 그림을 올렸는데 그 모델을 다시 고르면, 자기 자신에서 나온 것이 된다.
    #[test]
    fn the_model_behind_the_uploaded_pictures_is_not_a_result() {
        let env = Env::new();
        let (set, _) = ready(&env);
        export(&env.lib, &set, &target(&env)).unwrap();
        let sent = env.lib.read(|c| reference::get(c, &set)).unwrap().handoffs[0].clone();
        let (_, model) = env.import("tripo.glb", &glb(), Env::source(SourceOrigin::Unknown));
        env.lib
            .write(|tx| {
                tx.execute(
                    "INSERT INTO revision_input(revision_id, input_revision_id, port)
                     VALUES (?1, ?2, 'model')",
                    [&sent.views[0].revision_id, &model],
                )?;
                Ok(())
            })
            .unwrap();
        let e = receive(&env, "tripo.glb", &glb(), result(&sent.id, None)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
        assert_eq!(env.count("handoff_result"), 0);
    }

    #[test]
    fn only_a_model_can_be_received() {
        let env = Env::new();
        let (set, _) = ready(&env);
        export(&env.lib, &set, &target(&env)).unwrap();
        let sent = env.lib.read(|c| reference::get(c, &set)).unwrap().handoffs[0].clone();
        let e = receive(&env, "그림.png", &Env::picture(1), result(&sent.id, None)).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    #[test]
    fn tc_m22_04_a_model_without_the_terms_of_that_day_is_not_for_sale() {
        for (license, want) in [
            (None, RightsState::Unknown),
            (Some(false), RightsState::ReviewRequired),
            (Some(true), RightsState::Cleared),
        ] {
            let env = Env::new();
            let (set, assets) = ready(&env);
            for id in &assets {
                let mut mine = Env::source(SourceOrigin::SelfMade);
                mine.creator = Some("나".into());
                license::set_source(&env.lib, id, &mine).unwrap();
            }
            export(&env.lib, &set, &target(&env)).unwrap();
            let sent = env.lib.read(|c| reference::get(c, &set)).unwrap().handoffs[0].clone();
            let record = license.map(|proof| terms(&env, proof));
            let id = receive(&env, "tripo.glb", &glb(), result(&sent.id, record.clone())).unwrap();
            assert_eq!(state(&env, &id), want);
            if let (Some(record), Some(false)) = (record, license) {
                // 나중에 사본을 넣으면 풀린다.
                let copy = env.file("약관.pdf", b"%PDF-1.7");
                license::prove(&env.lib, &record, &copy).unwrap();
                assert_eq!(state(&env, &id), RightsState::Cleared);
                assert!(license::prove(&env.lib, &record, &copy).is_err());
            }
            // 올린 그림의 권리가 불분명하면 모델도 그렇다.
            let unknown = Env::source(SourceOrigin::Unknown);
            license::set_source(&env.lib, &assets[0], &unknown).unwrap();
            assert_eq!(state(&env, &id), RightsState::Unknown);
        }
    }
}
