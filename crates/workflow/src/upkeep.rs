//! 백업, 되살리기, 정리를 실제 변환 결과가 든 라이브러리로 시험한다.

use std::{cell::RefCell, collections::BTreeMap, fs, path::Path};

use studio_core::{
    AssetFilter, Cancel, CopyProgress, ErrorCode, JobKind, JobOutput, JobState, PortType,
    PortValue, Recipe, SourceOrigin,
};
use studio_storage::{Library, Source, asset, backup, gc, job, revision};

use crate::testing::Env;

fn quiet(_: CopyProgress) {}

fn own() -> studio_core::SourceInfo {
    Env::source(SourceOrigin::SelfMade)
}

fn save(env: &Env, to: &Path) -> studio_core::CopyReport {
    fs::create_dir_all(to).unwrap();
    backup::save(&env.lib, to, &Cancel::default(), &quiet).unwrap()
}

/// 표마다 몇 줄인지와, 파일의 해시.
fn contents(lib: &Library) -> (BTreeMap<String, u32>, Vec<String>) {
    lib.read(|c| {
        let names = |sql: &str| -> studio_core::Result<Vec<String>> {
            let mut q = c.prepare(sql)?;
            Ok(q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        };
        let mut rows = BTreeMap::new();
        for table in names("SELECT name FROM sqlite_schema WHERE type = 'table'")? {
            let sql = format!("SELECT count(*) FROM \"{table}\"");
            rows.insert(table, c.query_row(&sql, [], |r| r.get(0))?);
        }
        Ok((rows, names("SELECT hash FROM blob ORDER BY hash")?))
    })
    .unwrap()
}

/// 결과 하나를 만든 라이브러리와 그 에셋.
fn made() -> (Env, String, String) {
    let env = Env::new();
    let preset = env.use_preset();
    let (asset, original) = env.import("투수.png", &Env::picture(1), own());
    let recipe = Recipe::from_preset(&preset.id, &preset.spec);
    let result = env.convert(&original, &recipe);
    (env, asset, result)
}

fn hash_of(env: &Env, revision: &str) -> String {
    env.lib.read(|c| revision::get(c, revision)).unwrap().hash
}

#[test]
fn tc_m24_06_a_restored_library_equals_the_original() {
    let (env, ..) = made();
    let to = env.dir.path().join("다른 드라이브");
    let first = save(&env, &to);
    assert_eq!((first.copied, first.damaged.len()), (first.size, 0));

    // 두 번째에는 새 그림 하나만 더한다.
    env.import("타자.png", &Env::picture(2), own());
    let second = save(&env, &to);
    assert_eq!(second.copied, second.size - first.size);

    let (folder, points) = backup::list(&to).unwrap();
    let assets: Vec<_> = points.iter().map(|p| p.assets).collect();
    assert_eq!(assets, [3, 2], "최신이 먼저다");
    assert_eq!(points[0].projects, ["시험"]);
    assert_eq!(points[0].size, second.size);
    // 백업 폴더 자체를 골라도 된다.
    assert_eq!(backup::list(&folder).unwrap().1, points);

    let seen = RefCell::new(vec![]);
    let place = env.dir.path().join("새 PC/라이브러리");
    let tick = |p: CopyProgress| seen.borrow_mut().push(p.done);
    backup::restore(&folder, &points[0].id, &place, &Cancel::default(), &tick).unwrap();
    let last = seen.borrow().last().copied();
    assert_eq!(last, Some(second.size));
    let lib = Library::open(&place).unwrap();
    let (rows, hashes) = contents(&lib);
    assert_eq!((rows, hashes.clone()), contents(&env.lib));
    for hash in hashes {
        // 읽을 때 해시를 다시 확인한다.
        assert_eq!(
            lib.read_blob(&hash).unwrap(),
            env.lib.read_blob(&hash).unwrap()
        );
        let file = fs::metadata(lib.blob_path(&hash).unwrap()).unwrap();
        assert!(file.permissions().readonly());
    }

    // 앞의 것으로도 되살린다.
    let before = env.dir.path().join("전");
    backup::restore(&to, &points[1].id, &before, &Cancel::default(), &quiet).unwrap();
    let lib = Library::open(&before).unwrap();
    assert_eq!(contents(&lib).0["asset"], 2);
}

#[test]
fn a_backup_that_stopped_halfway_is_not_listed() {
    let (env, ..) = made();
    let to = env.dir.path().join("백업");
    fs::create_dir(&to).unwrap();
    let cancel = Cancel::default();
    let stop = |p: CopyProgress| {
        if p.done > 0 {
            cancel.cancel();
        }
    };
    let e = backup::save(&env.lib, &to, &cancel, &stop).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled);
    assert!(backup::list(&to).is_err());
    let staging = env.lib.root().join("staging");
    assert_eq!(fs::read_dir(staging).unwrap().count(), 0);

    let whole = save(&env, &to);
    assert!(
        whole.copied < whole.size,
        "이미 복사한 것은 다시 쓰지 않는다"
    );
    let (_, points) = backup::list(&to).unwrap();
    assert_eq!(points.len(), 1);

    let place = env.dir.path().join("새것");
    let cancel = Cancel::default();
    let stop = |p: CopyProgress| {
        if p.done > 0 {
            cancel.cancel();
        }
    };
    let e = backup::restore(&to, &points[0].id, &place, &cancel, &stop).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled);
    assert!(!place.exists(), "멈추면 만들던 것을 남기지 않는다");
}

#[test]
fn a_damaged_file_is_named_and_the_rest_is_kept() {
    let (env, asset, result) = made();
    let hash = hash_of(&env, &result);
    let to = env.dir.path().join("백업");
    save(&env, &to);
    // 백업에 있던 것이 깨지면 되살릴 때 알려 준다.
    let (folder, points) = backup::list(&to).unwrap();
    let copy = folder
        .join("blobs")
        .join(&hash[..2])
        .join(&hash[2..4])
        .join(&hash);
    let size = fs::metadata(&copy).unwrap().len() as usize;
    let mut p = fs::metadata(&copy).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    p.set_readonly(false);
    fs::set_permissions(&copy, p).unwrap();
    fs::write(&copy, vec![0; size]).unwrap();
    let place = env.dir.path().join("새것");
    let r = backup::restore(&to, &points[0].id, &place, &Cancel::default(), &quiet).unwrap();
    assert_eq!(r.damaged, ["투수"]);
    let lib = Library::open(&place).unwrap();
    assert!(lib.read_blob(&hash).is_err());
    let original = lib.read(|c| revision::list(c, &asset)).unwrap();
    let original = &original.last().unwrap().id;
    let original = lib.read(|c| revision::get(c, original)).unwrap();
    assert!(lib.read_blob(&original.hash).is_ok());

    // 라이브러리의 파일이 깨졌으면 백업할 때 알려 주고, 깨진 것을 백업에 넣지 않는다.
    env.damage(&hash);
    let other = env.dir.path().join("다른 백업");
    assert_eq!(save(&env, &other).damaged, ["투수"]);
}

#[test]
fn backups_and_restores_never_overwrite_a_library() {
    let (env, ..) = made();
    let inside = env.lib.root().join("work");
    let e = backup::save(&env.lib, &inside, &Cancel::default(), &quiet).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidInput);
    let to = env.dir.path().join("백업");
    save(&env, &to);
    let (folder, points) = backup::list(&to).unwrap();
    let restore = |to: &Path| {
        backup::restore(&folder, &points[0].id, to, &Cancel::default(), &quiet).unwrap_err()
    };
    let before = contents(&env.lib);
    assert_eq!(restore(env.lib.root()).code, ErrorCode::InvalidInput);
    assert_eq!(contents(&env.lib), before);
    assert_eq!(restore(&folder.join("안")).code, ErrorCode::InvalidInput);
    assert!(!folder.join("안").exists());
    assert_eq!(
        backup::list(env.lib.root()).unwrap_err().code,
        ErrorCode::InvalidInput
    );
}

/// 끝난 작업이 남긴 중간 결과.
fn leftover(env: &Env, bytes: &[u8], state: JobState) -> String {
    let staged = env
        .lib
        .stage(None, &[Source::Bytes(bytes)], &Cancel::default())
        .unwrap();
    staged
        .commit(&["png"], |tx, files| {
            let hash = files[0].hash.clone();
            let id = job::create(tx, JobKind::Pipeline, Some(&env.project), "{}", 1)?;
            job::claim(tx, &id)?;
            let value = PortValue {
                kind: PortType::Image,
                hash: hash.clone(),
            };
            let outputs = [("image".to_owned(), value)].into();
            let attempt = job::begin(tx, &job::nodes(tx, &id)?[0].id)?;
            job::succeed(tx, &attempt, &JobOutput::Node { outputs })?;
            job::finish(tx, &id, state)?;
            Ok(hash)
        })
        .unwrap()
}

fn delete(env: &Env, asset: &str, deleted: bool) -> studio_core::Result<()> {
    env.lib
        .write(|tx| asset::set_deleted(tx, &[asset.to_owned()], deleted))
}

fn trashed(env: &Env) -> u32 {
    let deleted = AssetFilter {
        deleted: true,
        ..Default::default()
    };
    let page = env
        .lib
        .read(|c| asset::list(c, &deleted, None, 10))
        .unwrap();
    page.total.unwrap()
}

#[test]
fn tc_m21_05_only_unused_files_go_and_only_after_approval() {
    let (env, ..) = made();
    let spare = leftover(&env, &Env::picture(7), JobState::Succeeded);
    let unfinished = leftover(&env, &Env::picture(8), JobState::Failed);
    let (gone, _) = env.import("버릴 것.png", &Env::picture(9), own());
    delete(&env, &gone, true).unwrap();
    let before = contents(&env.lib);
    let all = |env: &Env| -> Vec<bool> {
        let of = |h: &String| env.lib.read_blob(h).is_ok();
        before.1.iter().map(of).collect()
    };

    let plan = gc::plan(&env.lib).unwrap();
    assert_eq!((plan.spare.files, plan.deleted.files), (1, 1));
    assert_eq!(plan.names, ["버릴 것"]);
    assert_eq!(contents(&env.lib), before, "보기만 해서는 바뀌지 않는다");
    assert!(
        all(&env).iter().all(|ok| *ok),
        "승인 전에는 하나도 지우지 않는다"
    );
    let never = |_: &Path| -> studio_core::Result<()> { panic!("보내면 안 된다") };
    let e = gc::clean(&env.lib, "다른 것", true, never).unwrap_err();
    assert_eq!(e.code, ErrorCode::PlanChanged);
    assert!(all(&env).iter().all(|ok| *ok));

    // 지운 에셋은 따로 고르지 않으면 남는다.
    let sent = RefCell::new(vec![]);
    let recycle = |folder: &Path| {
        sent.borrow_mut().push(folder.to_owned());
        Ok(fs::remove_dir_all(folder)?)
    };
    let done = gc::clean(&env.lib, &plan.token, false, recycle).unwrap();
    assert_eq!((done.pile, done.folder), (plan.spare, None));
    assert!(!env.lib.blob_path(&spare).unwrap().exists());
    assert_eq!(all(&env).iter().filter(|ok| !**ok).count(), 1);
    assert!(
        env.lib.read_blob(&unfinished).is_ok(),
        "이어 할 작업의 것은 남는다"
    );
    delete(&env, &gone, false).unwrap();
    delete(&env, &gone, true).unwrap();
    assert_eq!(sent.borrow().len(), 1);

    // 휴지통에 넣지 못하면 알아볼 수 있는 이름으로 폴더에 남긴다.
    let plan = gc::plan(&env.lib).unwrap();
    assert_eq!((plan.spare.files, plan.deleted.files), (0, 1));
    assert_eq!(trashed(&env), 1);
    let refuse = |_: &Path| Err(ErrorCode::Io.into());
    let done = gc::clean(&env.lib, &plan.token, true, refuse).unwrap();
    let kept = done.folder.expect("남긴 폴더를 알려 준다");
    let kept = Path::new(&kept).join("버릴 것 1번/버릴 것.png");
    assert_eq!(fs::read(kept).unwrap(), Env::picture(9));

    // 파일이 없는 에셋은 되살릴 수 없고 목록에서도 빠진다.
    assert_eq!(trashed(&env), 0);
    assert_eq!(
        delete(&env, &gone, false).unwrap_err().code,
        ErrorCode::InvalidInput
    );
    let none = gc::plan(&env.lib).unwrap();
    assert_eq!((none.spare.files, none.deleted.files), (0, 0));
    // 같은 그림을 다시 가져오면 파일이 돌아온다.
    let (_, again) = env.import("버릴 것.png", &Env::picture(9), own());
    assert!(env.lib.read_blob(&hash_of(&env, &again)).is_ok());
    let to = env.dir.path().join("백업");
    let saved = save(&env, &to);
    assert!(saved.damaged.is_empty());
    let left = env.count("blob WHERE removed_at IS NULL");
    assert_eq!(
        (saved.files, left + 1),
        (left, env.count("blob")),
        "정리한 파일은 찾지 않는다"
    );
}

#[test]
fn files_behind_a_living_result_are_never_candidates() {
    let env = Env::new();
    let preset = env.use_preset();
    let (_, original) = env.import("투수.png", &Env::picture(1), own());
    let recipe = Recipe::from_preset(&preset.id, &preset.spec);
    let result = env.convert(&original, &recipe);
    let none = |env: &Env| {
        let plan = gc::plan(&env.lib).unwrap();
        (plan.spare.files, plan.deleted.files)
    };
    // 팔레트를 지워도 살아 있는 결과가 그것으로 나왔다.
    let palette = preset.spec.palette_revision_id.unwrap();
    let palette = env.lib.read(|c| revision::get(c, &palette)).unwrap();
    delete(&env, &palette.asset_id, true).unwrap();
    assert_eq!(none(&env), (0, 0));

    // 결과까지 지우면 그 파일이 후보가 된다. 팔레트는 프리셋이 아직 쓴다.
    let set = |deleted| {
        env.lib
            .write(|tx| revision::set_deleted(tx, &result, deleted))
    };
    set(true).unwrap();
    assert_eq!(none(&env), (0, 1));
    let token = gc::plan(&env.lib).unwrap().token;
    gc::clean(&env.lib, &token, true, |f| Ok(fs::remove_dir_all(f)?)).unwrap();
    assert_eq!(none(&env), (0, 0));
    assert_eq!(set(false).unwrap_err().code, ErrorCode::InvalidInput);

    // 다른 에셋을 재료로 쓴 결과가 살아 있으면 재료를 지워도 남는다.
    let (part, part_revision) = env.import("모자.png", &Env::picture(3), own());
    let (_, whole) = env.import("모자 쓴 투수.png", &Env::picture(4), own());
    env.lib
        .write(|tx| {
            let sql = "INSERT INTO revision_input(revision_id, input_revision_id, port) VALUES (?1, ?2, 'part')";
            Ok(tx.execute(sql, [&whole, &part_revision])?)
        })
        .unwrap();
    delete(&env, &part, true).unwrap();
    assert_eq!(none(&env), (0, 0));

    // 가져오는 중인 파일도 후보가 아니다.
    let (gone, _) = env.import("다시.png", &Env::picture(5), own());
    delete(&env, &gone, true).unwrap();
    let before = none(&env);
    let bytes = Env::picture(5);
    let staged = env
        .lib
        .stage(None, &[Source::Bytes(&bytes)], &Cancel::default())
        .unwrap();
    assert_eq!(none(&env), (0, before.1 - 1));
    drop(staged);
    assert_eq!(none(&env), before);
}

#[test]
fn a_file_without_a_record_is_a_candidate_only_when_it_is_ours() {
    let (env, ..) = made();
    let hash = blake3::hash(b"left behind").to_hex().to_string();
    let place = env.lib.blob_path(&hash).unwrap();
    fs::create_dir_all(place.parent().unwrap()).unwrap();
    fs::write(&place, b"left behind").unwrap();
    fs::write(place.with_file_name("메모.txt"), "사용자의 파일").unwrap();
    let plan = gc::plan(&env.lib).unwrap();
    assert_eq!((plan.spare.files, plan.deleted.files), (1, 0));
    // 작업을 하는 중에는 정리하지 않는다.
    let busy = env
        .lib
        .write(|tx| job::create(tx, JobKind::Pipeline, None, "{}", 1))
        .unwrap();
    let run = || gc::clean(&env.lib, &plan.token, false, |f| Ok(fs::remove_dir_all(f)?));
    assert_eq!(run().unwrap_err().code, ErrorCode::InvalidInput);
    assert!(place.exists());
    env.lib.write(|tx| job::cancel_queued(tx, &busy)).unwrap();
    run().unwrap();
    assert!(!place.exists());
    assert!(place.with_file_name("메모.txt").exists());
}
