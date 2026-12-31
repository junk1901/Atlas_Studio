//! 소리를 등록하고 OGG로 바꾼다.

use std::{fs, path::Path};

use studio_adapters::{ffmpeg, tool};
use studio_core::{
    AppError, AudioInfo, ErrorCode, Finding, MediaKind, OggEncode, Recipe, Result, Revision,
    Severity, SoundEdit, ToolKind, new_id, recipe::Op,
};
use studio_processing::Limits;
use studio_storage::{Library, Source, asset, revision};

use crate::{
    Item,
    scheduler::Amounts,
    sheet::{stem, store},
};

pub const MAX_QUALITY: u8 = 10;
/// 길이가 이보다 다르면 알린다.
const SLACK_MS: u32 = 100;

/// FFmpeg로 읽고 바꿀 수 있는 형식.
pub fn readable(format: &str) -> bool {
    ["wav", "mp3", "m4a", "ogg", "flac"].contains(&format)
}

/// 파일 저장소에 함께 적을 정보.
pub fn media(audio: &AudioInfo) -> asset::MediaMeta {
    asset::MediaMeta {
        kind: MediaKind::Audio,
        width: None,
        height: None,
        meta: serde_json::json!({ "schema_version": 1, "audio": audio }),
    }
}

/// 원본의 사본과 결과를 함께 들고 있는다.
pub fn need(lib: &Library, revision_id: &str) -> Amounts {
    let size = lib
        .read(|c| revision::get(c, revision_id))
        .map_or(0, |r| r.size);
    Amounts::memory(size * 2)
}

/// 소리를 OGG(Vorbis)로 바꾼 새 리비전을 만든다.
pub fn to_ogg(
    lib: &Library,
    revision_id: &str,
    (quality, edit): (u8, &SoundEdit),
    exe: &Path,
    item: &Item,
) -> Result<String> {
    let version = tool::probe(ToolKind::Ffmpeg, exe)?;
    let from = lib.read(|c| revision::get(c, revision_id))?;
    let bytes = lib.read_blob(&from.hash)?;
    let max = Limits::default().max_file_bytes;
    let dir = lib.root().join("work").join(new_id());
    fs::create_dir_all(&dir)?;
    let made = ffmpeg::to_ogg(
        exe,
        &bytes,
        &from.format,
        (quality, edit),
        &dir,
        max,
        &item.cancel,
    );
    let _ = fs::remove_dir_all(&dir);
    let made = made?;
    let done = OggEncode {
        quality,
        version,
        edit: Some(edit.clone()).filter(|e| *e != SoundEdit::default()),
    };
    let recipe = Recipe::single("ogg", Op::OggEncode(done), None);
    let findings: Vec<_> = other_length(made.length_ms, made.to.duration_ms)
        .into_iter()
        .chain(quieter(edit.loudness, made.loudness))
        .collect();
    let sources = [Source::Bytes(&made.bytes)];
    let file_name = format!("{}.ogg", stem(&from.file_name));
    store(
        lib,
        (&sources, &["ogg"]),
        &media(&made.to),
        &findings,
        item,
        |tx, files, node_run_id| {
            // FFmpeg 없이 가져온 원본은 이제야 길이를 안다.
            asset::insert_media(tx, &from.hash, &media(&made.from))?;
            let new = revision::NewDerived {
                asset_id: &from.asset_id,
                parent_id: Some(&from.id),
                inputs: &[&from.id],
                recipe: &recipe,
                node_run_id,
                file_name: &file_name,
                hash: &files[0].hash,
                sheet: None,
                mask: None,
            };
            revision::insert_derived(tx, &new)
        },
    )
}

/// 뒤가 끊긴 파일은 오류 없이 앞부분만 바뀐다.
fn other_length(want: u32, made: u32) -> Option<Finding> {
    let seconds = |ms: u32| f64::from(ms) / 1000.0;
    (want.abs_diff(made) > SLACK_MS).then(|| Finding {
        rule_id: "audio.duration".into(),
        rule_version: 1,
        severity: Severity::Warn,
        message: format!(
            "길이가 {:.2}초여야 하는데 결과는 {:.2}초입니다. 원본이 끊겼거나 길이가 잘못 적혀 있을 수 있으니 끝까지 들어 보세요",
            seconds(want),
            seconds(made)
        ),
        evidence: serde_json::json!({ "from_ms": want, "to_ms": made }),
    })
}

/// 찢어지지 않게 하느라 바란 크기에 못 미친 소리를 알린다.
fn quieter(want: Option<i32>, made: Option<f64>) -> Option<Finding> {
    let (want, made) = (f64::from(want?), made?);
    let message = match made {
        m if m < ffmpeg::SILENT => "들리는 소리가 없어 크기를 맞추지 않았습니다".into(),
        m if m < want - 0.5 => format!(
            "더 키우면 소리가 찢어져서 고른 크기보다 {:.0}dB 작게 만들었습니다. 다른 소리와 함께 들어 보세요",
            (want - m).max(1.0)
        ),
        _ => return None,
    };
    Some(Finding {
        rule_id: "audio.loudness".into(),
        rule_version: 1,
        severity: Severity::Warn,
        message,
        evidence: serde_json::json!({ "want_lufs": want, "made_lufs": made }),
    })
}

/// 반복해 쓰게 만든 소리인가.
pub fn looped(r: &Revision) -> bool {
    r.recipe.iter().flat_map(|r| &r.nodes).any(|n| {
        matches!(&n.op, Op::OggEncode(o) if o.edit.as_ref().is_some_and(|e| e.loop_ms.is_some()))
    })
}

/// 바꿀 수 있는 원본이고, 길이를 안다면 그렇게 고칠 수 있는지 확인한다.
pub fn check(file: &Revision, edit: &SoundEdit) -> Result<()> {
    if readable(&file.format) {
        return file
            .audio
            .as_ref()
            .map_or(Ok(()), |a| ffmpeg::check(edit, a));
    }
    Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
        "{}: WAV, MP3, M4A, FLAC, OGG만 OGG로 바꿀 수 있습니다",
        file.file_name
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export, import::import_file, jobs::JobSpec, review, serve, settings::Settings, testing::Env,
    };
    use std::{path::PathBuf, process::Command};
    use studio_core::{
        Category, Decision, DecisionRequest, ExportEngine, ExportItemRequest, ExportRequest,
        ExportUsage, ImportOptions, ImportOutcome, ImportReport, RevisionState, SourceInfo,
        SourceOrigin, SupportGrade, ToolInfo,
    };

    const TONE: AudioInfo = AudioInfo {
        duration_ms: 500,
        channels: 1,
        sample_rate: 22_050,
    };

    fn mine() -> SourceInfo {
        SourceInfo {
            creator: Some("나".into()),
            ..Env::source(SourceOrigin::SelfMade)
        }
    }

    fn wav(more: &str) -> Vec<u8> {
        [b"RIFF\0\0\0\0WAVEfmt ", more.as_bytes()].concat()
    }

    const KEEP: SoundEdit = SoundEdit {
        start_ms: 0,
        end_ms: None,
        fade_in_ms: 0,
        fade_out_ms: 0,
        loudness: None,
        loop_ms: None,
    };

    fn ffmpeg(env: &Env) -> PathBuf {
        studio_adapters::ffmpeg::fake(&crate::testing::fake_tool(), &env.dir.path().join("bin"))
    }

    fn bring(env: &Env, name: &str, bytes: &[u8], exe: Option<&Path>) -> ImportReport {
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Character,
            source: mine(),
            keep_unreadable: false,
            handoff: None,
        };
        let unit = env.file(name, bytes).into();
        import_file(&env.lib, &unit, &options, exe, &Item::default()).unwrap()
    }

    fn original(env: &Env, r: &ImportReport) -> Revision {
        let asset = r.asset_id.as_ref().unwrap();
        env.lib
            .read(|c| revision::list(c, asset))
            .unwrap()
            .pop()
            .unwrap()
    }

    fn get(env: &Env, id: &str) -> Revision {
        env.lib.read(|c| revision::get(c, id)).unwrap()
    }

    fn work_is_empty(env: &Env) -> bool {
        let work = env.lib.root().join("work");
        fs::read_dir(work).is_ok_and(|d| d.count() == 0)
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

    #[test]
    fn tc_m16_03_sounds_are_kept_with_what_ffprobe_says() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let bytes = wav("");
        let r = bring(&env, "종.wav", &bytes, Some(&exe));
        assert_eq!(
            (r.outcome, r.grade),
            (ImportOutcome::Imported, SupportGrade::Transform)
        );
        let kept = original(&env, &r);
        assert_eq!(kept.audio, Some(TONE));
        assert_eq!(env.lib.read_blob(&kept.hash).unwrap(), bytes);
        let (_, category) = env.lib.read(|c| asset::label(c, &kept.asset_id)).unwrap();
        assert_eq!(category, Category::Audio, "고른 분류와 상관없이 소리다");
    }

    #[test]
    fn tc_m16_03_sounds_are_kept_even_when_they_cannot_be_read() {
        let env = Env::new();
        let bytes = wav("");
        let r = bring(&env, "종.wav", &bytes, None);
        assert_eq!(r.outcome, ImportOutcome::StoredOnly);
        assert_eq!(r.error.as_ref().unwrap().code, ErrorCode::ToolMissing);
        let kept = original(&env, &r);
        assert_eq!((kept.audio, kept.format.as_str()), (None, "wav"));

        // FFmpeg를 깐 뒤 다시 가져오면 길이를 알게 된다.
        let exe = ffmpeg(&env);
        let again = bring(&env, "종.wav", &bytes, Some(&exe));
        assert_eq!(again.outcome, ImportOutcome::Duplicate);
        assert_eq!(get(&env, &kept.id).audio, Some(TONE));

        for (word, code) in [
            ("broken", ErrorCode::FileTruncated),
            ("drms", ErrorCode::FormatUnsupported),
        ] {
            let r = bring(&env, &format!("{word}.wav"), &wav(word), Some(&exe));
            assert_eq!(r.outcome, ImportOutcome::StoredOnly, "{word}");
            assert_eq!(r.error.unwrap().code, code, "{word}");
        }
    }

    #[test]
    fn tc_m16_04_ogg_is_a_new_result_and_the_original_stays() {
        let env = Env::new();
        // 가져올 때 FFmpeg가 없었어도 바꾸면서 길이를 읽는다.
        let first = original(&env, &bring(&env, "종소리.wav", &wav(""), None));
        let exe = ffmpeg(&env);
        let id = to_ogg(&env.lib, &first.id, (7, &KEEP), &exe, &env.item()).unwrap();
        let made = get(&env, &id);
        assert_eq!(
            (made.format.as_str(), made.file_name.as_str(), made.state),
            ("ogg", "종소리.ogg", RevisionState::InReview)
        );
        assert_eq!(
            (&made.asset_id, made.parent_id.as_ref()),
            (&first.asset_id, Some(&first.id))
        );
        assert_eq!(made.audio, Some(TONE));
        let op = &made.recipe.unwrap().nodes[0].op;
        let version = "9.1-시험 (GPLv3)".into();
        assert_eq!(
            *op,
            Op::OggEncode(OggEncode {
                quality: 7,
                version,
                edit: None
            })
        );
        let after = get(&env, &first.id);
        assert_eq!((after.hash, after.audio), (first.hash, Some(TONE)));
        assert!(work_is_empty(&env), "외부 프로그램에 준 사본을 지운다");
        let d = env.lib.read(|c| asset::detail(c, &first.asset_id)).unwrap();
        assert_eq!(d.row.base_id, first.id, "다시 바꿀 때도 원본에서 시작한다");
        assert!(
            env.lib
                .read(|c| revision::findings(c, &id))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_result_of_another_length_is_pointed_out() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "잘림.wav", &wav("cut"), Some(&exe)));
        let id = to_ogg(&env.lib, &first.id, (5, &KEEP), &exe, &env.item()).unwrap();
        let found = env.lib.read(|c| revision::findings(c, &id)).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].rule_id.as_str(), found[0].severity),
            ("audio.duration", Severity::Warn)
        );
        assert!(found[0].message.contains("0.50초"), "{}", found[0].message);
        assert!(found[0].message.contains("0.30초"), "{}", found[0].message);
    }

    #[test]
    fn tc_m16_04_cancel_leaves_neither_process_nor_result() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "김.wav", &wav("hang"), Some(&exe)));
        let item = env.item();
        let work = env.lib.root().join("work");
        let started = || {
            let mut dirs = fs::read_dir(&work).ok()?;
            let held = dirs.next()?.ok()?.path().join("held");
            // 자식이 잡고 있으면 열리지 않는다.
            (held.exists() && fs::File::open(held).is_err()).then_some(())
        };
        let e = std::thread::scope(|s| {
            let run = s.spawn(|| to_ogg(&env.lib, &first.id, (5, &KEEP), &exe, &item));
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while started().is_none() {
                assert!(!run.is_finished(), "취소하기 전에 끝났습니다");
                assert!(std::time::Instant::now() < until, "시작하지 않았습니다");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            item.cancel.cancel();
            run.join().unwrap().unwrap_err()
        });
        assert_eq!(e.code, ErrorCode::Cancelled);
        assert!(work_is_empty(&env), "남은 프로세스가 없어 폴더가 지워진다");
        let all = env
            .lib
            .read(|c| revision::list(c, &first.asset_id))
            .unwrap();
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn only_sounds_can_be_converted_and_only_with_ffmpeg() {
        let env = Env::new();
        let sound = original(&env, &bring(&env, "종.wav", &wav(""), None)).id;
        let (_, picture) = env.import("검.png", &Env::picture(1), mine());
        let mut all = Settings::default();
        all.choose_tool(ToolKind::Ffmpeg, ffmpeg(&env)).unwrap();
        let tool = all.tool(ToolKind::Ffmpeg);
        let spec = |id: &str, quality, tool: &ToolInfo| {
            JobSpec::ogg(&env.lib, &env.project, &[id.into()], (quality, KEEP), tool)
        };
        assert!(spec(&sound, 10, &tool).is_ok());
        assert_eq!(
            spec(&sound, 11, &tool).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            spec(&picture, 5, &tool).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        let gone = ToolInfo {
            problem: Some(ErrorCode::ToolMissing.into()),
            ..tool
        };
        assert_eq!(
            spec(&sound, 5, &gone).unwrap_err().code,
            ErrorCode::ToolMissing
        );
    }

    #[test]
    fn approved_ogg_is_exported_as_it_is() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "종.wav", &wav(""), Some(&exe)));
        let id = to_ogg(&env.lib, &first.id, (5, &KEEP), &exe, &env.item()).unwrap();
        approve(&env, &id);
        let out = env.dir.path().join("나가는 곳");
        fs::create_dir(&out).unwrap();
        let mut request = ExportRequest {
            project_id: env.project.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            engine: studio_core::ExportEngine::Generic,
            maps: Default::default(),
            ui_scale: 1,
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        let plan = export::plan(&env.lib, &request).unwrap();
        assert_eq!(plan.items[0].path, "audio/종.ogg");
        export::run(&env.lib, &request, &plan.plan_hash, false, &env.item()).unwrap();
        let made = fs::read(out.join("audio/종.ogg")).unwrap();
        assert_eq!(made, env.lib.read_blob(&get(&env, &id).hash).unwrap());
        let manifest = fs::read(out.join("asset-studio-manifest.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        let item = &manifest["items"][0];
        assert_eq!(item["audio"], serde_json::to_value(TONE).unwrap());
        assert!(item.get("image").is_none() && item["anchor"].is_null());
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/verify_export.py");
        let said = Command::new("python")
            .arg("-I")
            .arg(script)
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            said.status.success(),
            "{}",
            String::from_utf8_lossy(&said.stdout)
        );

        // 이름은 내용의 형식을 따라야 하고, 바꾸지 않은 원본은 내보내지 않는다.
        let mut code = |id: &str, path: Option<&str>| {
            request.items = vec![ExportItemRequest {
                revision_id: id.into(),
                path: path.map(Into::into),
            }];
            export::plan(&env.lib, &request).map_err(|e| e.code).err()
        };
        assert_eq!(code(&id, Some("a.png")), Some(ErrorCode::ExportPathInvalid));
        assert_eq!(code(&id, Some("a.ogg")), None);
        approve(&env, &first.id);
        assert_eq!(code(&first.id, None), Some(ErrorCode::InvalidInput));
    }

    #[test]
    fn tc_m16_02_edits_are_kept_and_the_original_stays() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "바람.wav", &wav(""), Some(&exe)));
        let edit = SoundEdit {
            start_ms: 100,
            loop_ms: Some(10),
            loudness: Some(-10),
            ..KEEP
        };
        let make = |edit: &SoundEdit| {
            let id = to_ogg(&env.lib, &first.id, (5, edit), &exe, &env.item()).unwrap();
            get(&env, &id)
        };
        let made = make(&edit);
        assert!(looped(&made) && !looped(&make(&KEEP)) && !looped(&first));
        let Op::OggEncode(done) = &made.recipe.as_ref().unwrap().nodes[0].op else {
            panic!("{:?}", made.recipe);
        };
        assert_eq!(done.edit.as_ref(), Some(&edit));
        assert_eq!(get(&env, &first.id).hash, first.hash);
        // 시험용 프로그램은 언제나 -20 LUFS라고 답하고, 5dB까지만 키울 수 있다.
        let found = env.lib.read(|c| revision::findings(c, &made.id)).unwrap();
        let rules: Vec<_> = found.iter().map(|f| f.rule_id.as_str()).collect();
        assert_eq!(rules, ["audio.duration", "audio.loudness"]);
        assert!(
            found[1].message.contains("5dB 작게"),
            "{}",
            found[1].message
        );

        // 할 수 없는 것은 시작하기 전에 알린다.
        let mut all = Settings::default();
        all.choose_tool(ToolKind::Ffmpeg, exe.clone()).unwrap();
        let spec = |end_ms| {
            let edit = SoundEdit { end_ms, ..KEEP };
            let ids = [first.id.clone()];
            let tool = all.tool(ToolKind::Ffmpeg);
            JobSpec::ogg(&env.lib, &env.project, &ids, (5, edit), &tool)
        };
        assert!(spec(Some(500)).is_ok());
        assert_eq!(spec(Some(501)).unwrap_err().code, ErrorCode::InvalidInput);
    }

    #[test]
    fn tc_m16_01_ogg_and_flac_are_read_and_ogg_can_go_as_it_is() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let ogg = include_bytes!("../../../tests/fixtures/audio/tone.ogg");
        for (name, bytes) in [("종.ogg", &ogg[..]), ("종.flac", b"fLaC....")] {
            let r = bring(&env, name, bytes, Some(&exe));
            assert_eq!(r.outcome, ImportOutcome::Imported, "{name}");
            let kept = original(&env, &r);
            assert_eq!(kept.audio, Some(TONE), "{name}");
            to_ogg(&env.lib, &kept.id, (5, &KEEP), &exe, &env.item()).unwrap();
            assert!(serve::sound(&env.lib, &format!("/{}", kept.id)).is_ok());
            // OGG는 다시 바꾸지 않고 받은 그대로 쓸 수 있다.
            approve(&env, &kept.id);
            let plan = export::plan(&env.lib, &order(&env, ExportEngine::Generic, &[&kept.id]));
            assert_eq!(plan.is_ok(), name == "종.ogg", "{plan:?}");
        }
    }

    fn order(env: &Env, engine: ExportEngine, ids: &[&str]) -> ExportRequest {
        let out = env.dir.path().join("게임");
        fs::create_dir_all(&out).unwrap();
        let item = |id: &&str| ExportItemRequest {
            revision_id: (*id).into(),
            path: None,
        };
        ExportRequest {
            project_id: env.project.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            engine,
            maps: Default::default(),
            ui_scale: 1,
            usage: ExportUsage::NonCommercial,
            items: ids.iter().map(item).collect(),
        }
    }

    #[test]
    fn a_looping_sound_loops_in_godot_without_being_told() {
        let env = Env::new();
        let exe = ffmpeg(&env);
        let first = original(&env, &bring(&env, "바람.wav", &wav(""), Some(&exe)));
        let edit = SoundEdit {
            loop_ms: Some(10),
            ..KEEP
        };
        let id = to_ogg(&env.lib, &first.id, (5, &edit), &exe, &env.item()).unwrap();
        approve(&env, &id);
        let send = |engine| {
            let request = order(&env, engine, &[&id]);
            let plan = export::plan(&env.lib, &request).unwrap();
            export::run(&env.lib, &request, &plan.plan_hash, true, &env.item()).unwrap();
            plan.items.into_iter().next().unwrap()
        };
        let out = env.dir.path().join("게임");
        let import = out.join("audio/바람.ogg.import");
        let plan = send(ExportEngine::Unity);
        assert!(plan.looped && plan.engine_paths.is_empty() && !import.exists());

        assert_eq!(
            send(ExportEngine::Godot).engine_paths,
            ["audio/바람.ogg.import"]
        );
        assert!(
            fs::read_to_string(&import)
                .unwrap()
                .ends_with("\nloop=true\n")
        );
        let manifest = fs::read(out.join("asset-studio-manifest.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(manifest["items"][0]["audio"]["loop"], true);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/verify_export.py");
        let said = Command::new("python")
            .arg("-I")
            .arg(script)
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            said.status.success(),
            "{}",
            String::from_utf8_lossy(&said.stdout)
        );

        // Godot이 이미 적어 둔 설정은 반복만 켜고 나머지를 지킨다. 벌써 켜져 있으면 건드리지 않는다.
        fs::write(&import, "uid=\"uid://a\"\nloop=false\nbpm=90\n").unwrap();
        assert_eq!(send(ExportEngine::Godot).engine_paths.len(), 1);
        let on = "uid=\"uid://a\"\nloop=true\nbpm=90\n";
        assert_eq!(fs::read_to_string(&import).unwrap(), on);
        let plan = send(ExportEngine::Godot);
        assert_eq!((plan.engine_paths.len(), plan.kept_paths.len()), (0, 1));
        assert_eq!(fs::read_to_string(&import).unwrap(), on);
    }

    /// 실제 FFmpeg로 만든 소리를 실제 Godot로 반복해 튼다. 실행: `STUDIO_FFMPEG`과 `STUDIO_GODOT`(콘솔 실행 파일)의
    /// 경로를 넣고 `--ignored`.
    #[test]
    #[ignore = "FFmpeg와 Godot가 깔린 PC에서만 실행한다"]
    fn tc_m16_02_real_godot_loops_without_a_click() {
        let tool = |name| PathBuf::from(std::env::var_os(name).expect("경로가 필요합니다"));
        let (exe, godot) = (tool("STUDIO_FFMPEG"), tool("STUDIO_GODOT"));
        let env = Env::new();
        // 진동수가 딱 떨어지지 않는 1초짜리 사인파.
        let wave = |i: u32| (f64::from(i) / 44_100.0 * 313.7 * std::f64::consts::TAU).sin();
        let data: Vec<u8> = (0..44_100)
            .flat_map(|i| ((wave(i) * 8000.0) as i16).to_le_bytes())
            .collect();
        let head = |v: &[u32]| v.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
        let format = head(&[16, 0x0001_0001, 44_100, 88_200, 0x0010_0002]);
        let len = data.len() as u32;
        let parts = [
            &b"RIFF"[..],
            &head(&[36 + len]),
            b"WAVEfmt ",
            &format,
            b"data",
        ];
        let bytes = [&parts.concat()[..], &head(&[len]), &data].concat();
        let mut ids = vec![];
        for (name, loop_ms) in [("바람", Some(100)), ("종", None)] {
            let first = original(
                &env,
                &bring(
                    &env,
                    &format!("{name}.wav"),
                    &[&bytes, name.as_bytes()].concat(),
                    Some(&exe),
                ),
            );
            let edit = SoundEdit {
                end_ms: Some(803),
                loop_ms,
                ..KEEP
            };
            let id = to_ogg(&env.lib, &first.id, (8, &edit), &exe, &env.item()).unwrap();
            approve(&env, &id);
            ids.push(id);
        }
        let ids: Vec<_> = ids.iter().map(String::as_str).collect();
        let request = order(&env, ExportEngine::Godot, &ids);
        let plan = export::plan(&env.lib, &request).unwrap();
        export::run(&env.lib, &request, &plan.plan_hash, false, &env.item()).unwrap();
        let dir = env.dir.path().join("게임");
        fs::write(dir.join("project.godot"), "config_version=5\n").unwrap();
        fs::copy("../../tests/fixtures/godot/sound.gd", dir.join("sound.gd")).unwrap();
        for args in [&["--import"][..], &["--script", "res://sound.gd"]] {
            let mut run = Command::new(&godot);
            let ran = run
                .arg("--headless")
                .arg("--path")
                .arg(&dir)
                .args(args)
                .output()
                .unwrap();
            let said = [ran.stdout, ran.stderr].concat();
            let said = String::from_utf8_lossy(&said);
            assert!(
                !said.contains("ERROR") && !said.contains("WARNING"),
                "{said}"
            );
        }
        let heard = fs::read_to_string(dir.join("heard.txt")).unwrap();
        let mut lines = heard.lines();
        let long = 703 * 44_100 / 1000;
        assert_eq!(lines.next(), Some(&format!("바람 true {long}")[..]));
        assert_eq!(lines.next(), Some("종 false 35412"));
        let s: Vec<f32> = lines.map(|l| l.parse().unwrap()).collect();
        let step = |at: usize| (s[at + 1] - s[at]).abs();
        let usual = (5000..6000).map(step).fold(0.0, f32::max);
        for seam in [long, long * 2] {
            let worst = (seam - 50..seam + 50).map(step).fold(0.0, f32::max);
            assert!(worst < usual * 1.5, "{seam}: {worst} > {usual}");
        }
        assert!(s.len() > long * 2 + 50 && usual > 0.005);
    }

    #[test]
    fn sounds_are_served_for_listening() {
        let env = Env::new();
        let (_, sound) = env.import("종.wav", &wav(""), mine());
        let served = serve::sound(&env.lib, &format!("/{sound}")).unwrap();
        assert_eq!((served.mime, served.bytes), ("audio/wav", wav("")));
        let (_, picture) = env.import("검.png", &Env::picture(1), mine());
        assert!(serve::sound(&env.lib, &format!("/{picture}")).is_err());
        assert!(serve::sound(&env.lib, "/없음").is_err());
    }
}
