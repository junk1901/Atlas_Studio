//! 사본을 외부 프로그램으로 열어 고치고, 저장한 것을 새 리비전으로 가져온다.
//!
//! `edits/<에셋 ID>/files`에 사본이, 그 옆의 `base`에 바탕이 되는 리비전의 ID가 있다.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

use studio_adapters::effekseer;
use studio_core::{AppError, Cancel, ErrorCode, ExternalEdit, Finding, Result, Revision, Severity};
use studio_processing::{Limits, links};
use studio_storage::{Library, Source, asset, revision};

use crate::{
    bundle::{Part, in_folder, linked},
    import::probe_file,
    model::lay_out,
};

/// 저장이 끝났는지 알아볼 때 기다리는 시간.
const SETTLE: Duration = Duration::from_secs(1);

struct Open {
    dir: PathBuf,
    base: Revision,
}

impl Open {
    fn at(lib: &Library, asset_id: &str) -> Result<Option<Self>> {
        // 폴더 이름으로 쓰므로, 실제로 있는 에셋인지부터 본다.
        lib.read(|c| asset::label(c, asset_id))?;
        let dir = lib.root().join("edits").join(asset_id);
        let Ok(base) = fs::read_to_string(dir.join("base")) else {
            return Ok(None);
        };
        let base = lib.read(|c| revision::get(c, &base))?;
        Ok(Some(Self { dir, base }))
    }

    fn files(&self) -> PathBuf {
        self.dir.join("files")
    }

    fn main(&self) -> PathBuf {
        self.files().join(&self.base.file_name)
    }

    /// 고친 파일이 먼저고, 폴더의 나머지 파일이 뒤따른다.
    fn parts(&self) -> Result<Vec<Part>> {
        let mut parts = in_folder(&self.files())?;
        let main = parts.iter().position(|p| p.name == self.base.file_name);
        let main = main.ok_or_else(|| {
            AppError::new(ErrorCode::InvalidState)
                .with_detail(format!("고치던 파일이 없습니다: {}", self.main().display()))
        })?;
        let main = parts.remove(main);
        parts.insert(0, main);
        Ok(parts)
    }

    fn changed(&self, lib: &Library, parts: &[Part]) -> Result<bool> {
        let mut before: BTreeSet<_> = lib
            .read(|c| revision::sidecars(c, &self.base.id))?
            .into_iter()
            .collect();
        before.insert((self.base.file_name.clone(), self.base.hash.clone()));
        // ponytail: 물을 때마다 모두 읽는다. 큰 이펙트에서 느려지면 크기와 시각이 바뀐 것만 읽는다.
        let mut now = BTreeSet::new();
        for part in parts {
            let hash = blake3::hash(&fs::read(&part.path)?).to_hex().to_string();
            now.insert((part.name.clone(), hash));
        }
        Ok(before != now)
    }

    fn state(&self, lib: &Library) -> Result<ExternalEdit> {
        let parts = self.parts()?;
        Ok(ExternalEdit {
            folder: self.files().display().to_string(),
            revision_id: self.base.id.clone(),
            changed: self.changed(lib, &parts)?,
            missing: missing(&parts)?,
        })
    }
}

/// 고친 파일이 쓰지만 폴더에 없는 파일.
fn missing(parts: &[Part]) -> Result<Vec<String>> {
    let bytes = fs::read(&parts[0].path)?;
    let mut names = links::links(&parts[0].ext(), &bytes);
    names.retain(|link| {
        let all = parts.iter().map(|p| p.name.as_str());
        linked(&parts[0].name, link, all).is_none()
    });
    Ok(names)
}

/// 사본을 만들어 연다. 고치던 것이 있으면 그것을 다시 연다.
pub fn start(lib: &Library, revision_id: &str, exe: &Path) -> Result<ExternalEdit> {
    let from = lib.read(|c| revision::get(c, revision_id))?;
    if from.format != "efkefc" {
        return Err(AppError::new(ErrorCode::InvalidInput)
            .with_detail("Effekseer 파일(.efkefc)만 열 수 있습니다"));
    }
    effekseer::version(exe)?;
    let edit = match Open::at(lib, &from.asset_id)? {
        Some(edit) => edit,
        None => copy(lib, from)?,
    };
    let bytes = fs::read(edit.main())?;
    if let Some(away) = links::on_network("efkefc", &bytes) {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail(format!(
            "다른 컴퓨터의 파일을 가리켜 열지 않았습니다: {away}"
        )));
    }
    effekseer::open(exe, &edit.main())?;
    edit.state(lib)
}

fn copy(lib: &Library, base: Revision) -> Result<Open> {
    let dir = lib.root().join("edits").join(&base.asset_id);
    let mut files = vec![(base.file_name.clone(), lib.read_blob(&base.hash)?)];
    for (name, hash) in lib.read(|c| revision::sidecars(c, &base.id))? {
        files.push((name, lib.read_blob(&hash)?));
    }
    // `base`가 없는 폴더는 만들다가 끊긴 것이라 사람이 고친 것이 없다.
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    lay_out(&dir.join("files"), &files)?;
    fs::write(dir.join("base"), &base.id)?;
    Ok(Open { dir, base })
}

/// 고치고 있는 것. 없으면 `None`이다.
pub fn state(lib: &Library, asset_id: &str) -> Result<Option<ExternalEdit>> {
    Open::at(lib, asset_id)?.map(|e| e.state(lib)).transpose()
}

/// 저장한 내용을 새 리비전으로 가져오고 그 ID를 돌려준다. 사본은 남아 있어 이어서 고칠 수 있다.
pub fn take(lib: &Library, asset_id: &str) -> Result<String> {
    let busy = |why: &str| AppError::new(ErrorCode::InvalidState).with_detail(why);
    let edit = Open::at(lib, asset_id)?.ok_or_else(|| busy("고치고 있는 것이 없습니다"))?;
    let look = || -> Result<_> {
        let parts = edit.parts()?;
        let seen = parts.iter().map(|p| {
            let meta = fs::metadata(&p.path)?;
            Ok((p.name.clone(), meta.len(), meta.modified()?))
        });
        let seen = seen.collect::<Result<Vec<_>>>()?;
        Ok((parts, seen))
    };
    let (_, before) = look()?;
    sleep(SETTLE);
    let (parts, now) = look()?;
    let saving = || busy("파일을 저장하는 중입니다. 잠시 뒤에 다시 눌러 주세요");
    if before != now {
        return Err(saving());
    }
    if !edit.changed(lib, &parts)? {
        return Err(busy(
            "저장한 내용이 바탕과 같습니다. Effekseer에서 저장했는지 확인해 주세요",
        ));
    }
    let limits = Limits::default();
    for part in &parts {
        part.check(&limits)?;
    }
    let sources: Vec<_> = parts.iter().map(|p| Source::Open(p)).collect();
    let staged = lib.stage(None, &sources, &Cancel::default())?;
    if links::effekseer(&fs::read(staged.path(0))?).is_none() {
        return Err(saving());
    }
    let main = probe_file(&staged.path(0), parts[0].file_name(), &limits)?;
    let mut formats = vec![main.format];
    for (i, part) in parts.iter().enumerate().skip(1) {
        formats.push(probe_file(&staged.path(i), part.file_name(), &limits)?.format);
    }
    let lost = missing(&parts)?;
    let formats: Vec<_> = formats.iter().map(String::as_str).collect();
    let id = staged.commit(&formats, |tx, files| {
        let with: Vec<_> = parts[1..]
            .iter()
            .zip(&files[1..])
            .map(|(part, file)| (part.name.as_str(), file.hash.as_str()))
            .collect();
        let media = asset::MediaMeta {
            kind: main.kind,
            width: None,
            height: None,
            meta: main.meta,
        };
        asset::insert_media(tx, &files[0].hash, &media)?;
        let id = revision::insert_edit(tx, &edit.base, &files[0].hash, &with)?;
        if !lost.is_empty() {
            let finding = Finding {
                rule_id: "file.missing".into(),
                rule_version: 1,
                severity: Severity::Warn,
                message: format!("함께 보관하지 못한 파일이 있습니다: {}", lost.join(", ")),
                evidence: serde_json::json!({ "files": lost }),
            };
            revision::set_findings(tx, &id, &[finding])?;
        }
        Ok(id)
    })?;
    fs::write(edit.dir.join("base"), &id)?;
    Ok(id)
}

/// 고치기를 끝내고 사본을 지운다. 가져오지 않은 내용이 있으면 `discard`일 때만 지운다.
pub fn end(lib: &Library, asset_id: &str, discard: bool) -> Result<()> {
    let Some(edit) = Open::at(lib, asset_id)? else {
        return Ok(());
    };
    // 고치던 파일까지 사라졌으면 잃을 것이 없다.
    if !discard
        && edit
            .parts()
            .is_ok_and(|p| edit.changed(lib, &p).unwrap_or(true))
    {
        return Err(
            AppError::new(ErrorCode::InvalidState).with_detail("가져오지 않은 내용이 있습니다")
        );
    }
    Ok(fs::remove_dir_all(&edit.dir)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Item, bundle,
        import::import_file,
        testing::{Env, effect_file, fake_tool},
    };
    use studio_core::{Category, ImportOptions, RevisionOrigin, SourceOrigin};

    /// 그림 하나를 함께 쓰는 이펙트를 폴더째 가져와 에셋과 리비전의 ID를 돌려준다.
    fn effect(env: &Env, link: &str) -> (String, String) {
        let dir = env.dir.path().join("불꽃");
        fs::create_dir_all(dir.join("그림")).unwrap();
        fs::write(dir.join("불.efkefc"), effect_file(&[link])).unwrap();
        fs::write(dir.join("그림/불.png"), Env::picture(1)).unwrap();
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Character,
            source: Env::source(SourceOrigin::SelfMade),
            keep_unreadable: false,
            handoff: None,
        };
        let units = bundle::scan(vec![dir]);
        let unit = units.iter().find(|u| u.main.ext() == "efkefc").unwrap();
        let r = import_file(&env.lib, unit, &options, None, &Item::default()).unwrap();
        assert!(r.error.is_none(), "{:?}", r.error);
        let id = r.asset_id.unwrap();
        let detail = env.lib.read(|c| asset::detail(c, &id)).unwrap();
        assert_eq!(detail.row.category, Category::Vfx);
        (id, detail.revisions[0].id.clone())
    }

    fn wait(env: &Env, id: &str) -> ExternalEdit {
        for _ in 0..100 {
            let now = state(&env.lib, id).unwrap().unwrap();
            if now.changed {
                return now;
            }
            sleep(Duration::from_millis(50));
        }
        panic!("저장한 것을 알아보지 못했다");
    }

    #[test]
    fn tc_m15_02_a_saved_effect_becomes_a_new_revision() {
        let mut env = Env::new();
        let (id, first) = effect(&env, "그림/불.png");
        let exe = effekseer::fake(&fake_tool(), &env.dir.path().join("Tool"));
        assert_eq!(state(&env.lib, &id).unwrap(), None);
        start(&env.lib, &first, &exe).unwrap();
        // 앱을 껐다 켜도 고치던 것은 남아 있다.
        env.reopen();
        let now = wait(&env, &id);
        assert_eq!(
            (now.revision_id.as_str(), now.missing.len()),
            (first.as_str(), 0)
        );
        let e = end(&env.lib, &id, false).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidState);

        // 함께 쓰는 그림도 바꾼다.
        let dir = PathBuf::from(&now.folder);
        let picture = in_folder(&dir).unwrap();
        let picture = picture.iter().find(|p| p.ext() == "png").unwrap();
        fs::write(&picture.path, Env::picture(2)).unwrap();
        let made = take(&env.lib, &id).unwrap();
        let get = |id: &str| env.lib.read(|c| revision::get(c, id)).unwrap();
        let (a, b) = (get(&first), get(&made));
        assert_eq!((b.origin, b.seq), (RevisionOrigin::ExternalEdit, 2));
        assert_eq!(b.parent_id.as_deref(), Some(first.as_str()));
        assert!(a.hash != b.hash && a.file_name == b.file_name);
        // 원본과 원본의 그림은 그대로다.
        let with = |id: &str| env.lib.read(|c| revision::sidecars(c, id)).unwrap();
        assert_eq!(
            env.lib.read_blob(&with(&first)[0].1).unwrap(),
            Env::picture(1)
        );
        assert_eq!(
            env.lib.read_blob(&with(&made)[0].1).unwrap(),
            Env::picture(2)
        );

        // 바뀐 것이 없으면 또 만들지 않는다. 끝내면 사본만 사라진다.
        assert!(!state(&env.lib, &id).unwrap().unwrap().changed);
        assert_eq!(
            take(&env.lib, &id).unwrap_err().code,
            ErrorCode::InvalidState
        );
        end(&env.lib, &id, false).unwrap();
        assert!(!dir.exists() && state(&env.lib, &id).unwrap().is_none());
        assert!(env.lib.read_blob(&b.hash).is_ok());
    }

    #[test]
    fn tc_m15_02_half_saved_or_lost_files_are_told() {
        let env = Env::new();
        let (id, first) = effect(&env, "그림/불.png");
        let exe = effekseer::fake(&fake_tool(), &env.dir.path().join("Tool"));
        start(&env.lib, &first, &exe).unwrap();
        wait(&env, &id);
        let main = Open::at(&env.lib, &id).unwrap().unwrap().main();
        let whole = effect_file(&["그림/불.png", "C:/다른 곳/별.png"]);
        fs::write(&main, &whole[..whole.len() - 3]).unwrap();
        let e = take(&env.lib, &id).unwrap_err();
        assert!(e.detail.unwrap().contains("저장하는 중"));

        fs::write(&main, &whole).unwrap();
        assert_eq!(wait(&env, &id).missing, ["C:/다른 곳/별.png"]);
        let made = take(&env.lib, &id).unwrap();
        let found = env.lib.read(|c| revision::findings(c, &made)).unwrap();
        assert!(found[0].message.contains("별.png"));

        fs::remove_file(&main).unwrap();
        assert!(state(&env.lib, &id).is_err());
        end(&env.lib, &id, false).unwrap();
    }

    /// `STUDIO_EFFEKSEER`는 내려받아 푼 폴더. 함께 든 예제를 모두 가져와, 하나를 창 없이 다시 저장한다.
    #[test]
    #[ignore = "Effekseer가 있어야 한다"]
    fn tc_m15_02_real_effekseer_saves_what_we_take_back() {
        let root = PathBuf::from(std::env::var_os("STUDIO_EFFEKSEER").expect("STUDIO_EFFEKSEER"));
        let exe = root.join(r"Tool\Effekseer.exe");
        println!("{}", effekseer::version(&exe).unwrap());
        let env = Env::new();
        let options = ImportOptions {
            project_id: env.project.clone(),
            category: Category::Character,
            source: Env::source(SourceOrigin::Unknown),
            keep_unreadable: false,
            handoff: None,
        };
        let units = bundle::scan(vec![root.join("Sample")]);
        let units: Vec<_> = units.iter().filter(|u| u.main.ext() == "efkefc").collect();
        assert_eq!(units.len(), 38);
        for unit in &units {
            assert_eq!(unit.missing, [""; 0], "{}", unit.label);
        }
        // 그림이 한 단계 위 폴더에 있는 것.
        let unit = units.iter().find(|u| u.label.contains("Hanmado")).unwrap();
        let r = import_file(&env.lib, unit, &options, None, &Item::default()).unwrap();
        let id = r.asset_id.unwrap();
        let base = env.lib.read(|c| revision::list(c, &id)).unwrap().remove(0);
        let main = copy(&env.lib, base).unwrap().main();
        let done = std::process::Command::new(root.join(r"Tool\bin\Effekseer.exe"))
            .current_dir(root.join("Tool"))
            .arg("-cui")
            .arg("-in")
            .arg(&main)
            .arg("-o")
            .arg(&main)
            .status()
            .unwrap();
        assert!(done.success());
        let now = state(&env.lib, &id).unwrap().unwrap();
        assert!(now.changed);
        assert_eq!(now.missing, [""; 0]);
        let made = take(&env.lib, &id).unwrap();
        let with = env.lib.read(|c| revision::sidecars(c, &made)).unwrap();
        assert_eq!(with.len(), unit.with.len());
    }

    #[test]
    fn effects_that_reach_another_computer_are_not_opened() {
        let env = Env::new();
        let (_, first) = effect(&env, r"\\srv\a.png");
        let exe = effekseer::fake(&fake_tool(), &env.dir.path().join("Tool"));
        let e = start(&env.lib, &first, &exe).unwrap_err();
        assert!(e.detail.unwrap().contains("다른 컴퓨터"));
    }
}
