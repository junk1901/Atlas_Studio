//! 화면이 부르는 명령. 입력을 받아 서비스에 넘기는 일만 한다.
//!
//! `async`로 표시한 명령은 화면을 멈추지 않도록 다른 스레드에서 실행된다.

use std::{cell::Cell, io::Read, time::Instant};

use studio_adapters::{provider::Secret, recycle};
use studio_core::*;
use studio_processing::{RgbaImage, encode_png};
use studio_storage::{
    asset, backup, base as bases, gc, license as licenses, order, preset, project, reference,
    revision, tag,
};
use studio_workflow::{
    base, character, edit, exchange, export, handoff, jobs::JobSpec, license, matte::ModelFiles,
    model, parts, pipeline, review, serve, settings, sheet, template, tiles, turntable, ui, vfx,
};
use tauri::{
    AppHandle, Manager, State,
    ipc::{Channel, InvokeBody, Request},
    path::BaseDirectory,
};

use crate::{dialog, state::App};

type S<'a> = State<'a, App>;

const PAGE: u32 = 200;

// ---- 라이브러리

fn library_info(app: &AppHandle, s: &App) -> LibraryInfo {
    let default_root = app
        .path()
        .home_dir()
        .unwrap_or_default()
        .join("AssetStudio");
    LibraryInfo {
        root: s.library().ok().map(|l| l.root().display().to_string()),
        default_root: default_root.display().to_string(),
        problem: s.problem(),
    }
}

#[tauri::command(async)]
pub fn library_status(app: AppHandle, s: S) -> LibraryInfo {
    library_info(&app, &s)
}

#[tauri::command(async)]
pub fn library_pick(app: AppHandle, s: S) -> Result<Option<Picked>> {
    pick_folder(&app, &s, "라이브러리 폴더 선택")
}

#[tauri::command(async)]
pub fn library_open(app: AppHandle, s: S, token: String) -> Result<LibraryInfo> {
    s.open_library(&s.path(&token)?)?;
    Ok(library_info(&app, &s))
}

/// 토큰이 없으면 기본 위치에 만든다.
#[tauri::command(async)]
pub fn library_create(app: AppHandle, s: S, token: Option<String>) -> Result<LibraryInfo> {
    let path = match token {
        Some(token) => s.path(&token)?,
        None => app.path().home_dir()?.join("AssetStudio"),
    };
    // 이미 있는 라이브러리는 어디에 있든 연다.
    if !path.join("catalog.db").is_file() {
        keep_safe(&app, &path)?;
    }
    s.create_library(&path)?;
    Ok(library_info(&app, &s))
}

/// 앱을 지울 때 함께 지워질 수 있는 곳에는 새로 두지 않는다.
fn keep_safe(app: &AppHandle, folder: &std::path::Path) -> Result<()> {
    let data = app.path().app_local_data_dir()?;
    if settings::lost_on_uninstall(folder, &data) {
        return Err(AppError::new(ErrorCode::InvalidInput).with_detail(
            "이 폴더는 앱을 지울 때 함께 지워질 수 있습니다. 다른 폴더를 골라 주세요",
        ));
    }
    Ok(())
}

// ---- 백업과 정리

#[tauri::command(async)]
pub fn backup_pick(app: AppHandle, s: S) -> Result<Option<Picked>> {
    pick_folder(&app, &s, "백업 폴더 선택")
}

/// 작은 파일이 많아도 화면에는 0.1초에 한 번만 알린다.
fn report(channel: &Channel<CopyProgress>) -> impl Fn(CopyProgress) + '_ {
    let last = Cell::new(None::<Instant>);
    move |p| {
        if last.get().is_none_or(|t| t.elapsed().as_millis() >= 100) {
            last.set(Some(Instant::now()));
            // 화면이 듣지 않아도 복사는 끝까지 한다.
            let _ = channel.send(p);
        }
    }
}

/// 토큰이 없으면 지난번에 백업한 곳에 한다.
#[tauri::command(async)]
pub fn backup_save(
    app: AppHandle,
    s: S,
    token: Option<String>,
    channel: Channel<CopyProgress>,
) -> Result<CopyReport> {
    let lib = s.library()?;
    let folder = match token {
        Some(token) => s.path(&token)?,
        None => match s.settings().backups.get(lib.root()) {
            Some(last) => last.folder.clone().into(),
            None => return Err(ErrorCode::NotFound.into()),
        },
    };
    keep_safe(&app, &folder)?;
    let made = s.copy(|cancel| backup::save(&lib, &folder, cancel, &report(&channel)))?;
    let last = LastBackup {
        folder: made.folder.clone(),
        at: now_ms(),
    };
    s.change_settings(|all| {
        all.backups.insert(lib.root().to_owned(), last);
        Ok(())
    })?;
    Ok(made)
}

/// 고른 폴더에 있는 백업. 되살릴 곳은 아직 없는 폴더로 정해 준다.
#[tauri::command(async)]
pub fn backup_list(app: AppHandle, s: S, token: String) -> Result<BackupList> {
    let (folder, points) = backup::list(&s.path(&token)?)?;
    Ok(BackupList {
        folder: folder.display().to_string(),
        points,
        to: restore_to(&app)?.display().to_string(),
    })
}

fn restore_to(app: &AppHandle) -> Result<std::path::PathBuf> {
    let home = app.path().home_dir()?;
    let name = |n: u32| match n {
        1 => "AssetStudio 되살린 것".to_owned(),
        n => format!("AssetStudio 되살린 것 {n}"),
    };
    let mut free = (1..).map(|n| home.join(name(n))).filter(|p| !p.exists());
    free.next().ok_or_else(|| ErrorCode::NotFound.into())
}

/// `to`가 없으면 정해 준 곳에 되살린다. 여는 것은 사용자가 결과를 본 뒤에 한다.
#[tauri::command(async)]
pub fn backup_restore(
    app: AppHandle,
    s: S,
    token: String,
    id: String,
    to: Option<String>,
    channel: Channel<CopyProgress>,
) -> Result<Restored> {
    let from = s.path(&token)?;
    let to = match to {
        Some(token) => s.path(&token)?,
        None => restore_to(&app)?,
    };
    keep_safe(&app, &to)?;
    let report = s.copy(|cancel| backup::restore(&from, &id, &to, cancel, &report(&channel)))?;
    let library = s.remember(vec![to]);
    Ok(Restored { report, library })
}

#[tauri::command]
pub fn backup_cancel(s: S) {
    s.stop_copy();
}

#[tauri::command(async)]
pub fn cleanup_plan(s: S) -> Result<Cleanup> {
    gc::plan(&*s.library()?)
}

/// 본 것과 달라졌으면 아무것도 하지 않는다.
#[tauri::command(async)]
pub fn cleanup_run(s: S, token: String, deleted: bool) -> Result<Cleaned> {
    gc::clean(&*s.library()?, &token, deleted, |folder| {
        // 화면 검사가 사용하는 사람의 휴지통을 채우지 않게 한다.
        match picked_by_test() {
            Some(_) => Err(ErrorCode::ToolMissing.into()),
            None => recycle::folder(folder),
        }
    })
}

/// 화면 검사(`scripts/smoke_ui.mjs`)는 파일 창을 누를 수 없다. 개발 빌드에서만 환경 변수가 가리키는
/// 파일에 적힌 경로를 사용자가 고른 것으로 본다. 배포 빌드에는 들어가지 않는다.
#[cfg(debug_assertions)]
fn picked_by_test() -> Option<Vec<std::path::PathBuf>> {
    let list = std::fs::read_to_string(std::env::var_os("STUDIO_TEST_PICK")?).ok()?;
    Some(list.lines().map(Into::into).collect())
}

#[cfg(not(debug_assertions))]
fn picked_by_test() -> Option<Vec<std::path::PathBuf>> {
    None
}

fn choose_folder(app: &AppHandle, title: &str) -> Result<Option<std::path::PathBuf>> {
    if let Some(paths) = picked_by_test() {
        return Ok(paths.into_iter().next());
    }
    let folder = dialog(app).set_title(title).blocking_pick_folder();
    Ok(folder.map(|f| f.into_path()).transpose()?)
}

fn pick_folder(app: &AppHandle, s: &App, title: &str) -> Result<Option<Picked>> {
    Ok(choose_folder(app, title)?.map(|folder| s.remember(vec![folder])))
}

// ---- 설정

#[tauri::command(async)]
pub fn settings_get(s: S) -> SettingsView {
    let library = s.library().ok();
    s.settings()
        .view(&s.models(), library.as_ref().map(|l| l.root()))
}

#[tauri::command(async)]
pub fn settings_limits(s: S, limits: ResourceLimits) -> Result<()> {
    s.change_settings(|all| {
        all.limits = limits;
        Ok(())
    })
}

/// 외부 프로그램의 실행 파일을 고른다. 실행 파일 경로는 화면에서 받지 않는다.
#[tauri::command(async)]
pub fn tool_pick(app: AppHandle, s: S, kind: ToolKind) -> Result<()> {
    match choose_files(&app)?.and_then(|p| p.into_iter().next()) {
        Some(exe) => s.change_settings(|all| all.choose_tool(kind, exe)),
        None => Ok(()),
    }
}

/// 고른 것을 잊고 흔히 깔리는 곳에서 다시 찾는다.
#[tauri::command(async)]
pub fn tool_reset(s: S, kind: ToolKind) -> Result<()> {
    s.change_settings(|all| {
        all.tools.remove(&kind);
        Ok(())
    })
}

/// 사용자가 목록을 보고 승인한 파일을 받는다.
#[tauri::command(async)]
pub fn model_download(s: S, approved: Vec<String>, depth: bool) -> Result<String> {
    let jobs = s.jobs()?;
    s.change_settings(|all| all.approve(approved))?;
    jobs.submit(&JobSpec::Download {
        folder: s.models(),
        approved: s.settings().approved,
        depth,
    })
}

#[tauri::command(async)]
pub fn service_list(s: S) -> Vec<ServiceInfo> {
    let one = |service: &Service| ServiceInfo {
        service: *service,
        has_key: s.services.keys.get(*service).is_ok(),
    };
    Service::ALL.iter().map(one).collect()
}

/// 키는 Windows 자격 증명에만 둔다. 화면으로 다시 보내지 않는다.
#[tauri::command(async)]
pub fn service_key_save(s: S, service: Service, key: String) -> Result<()> {
    s.services.keys.set(service, Secret::new(&key)?)
}

#[tauri::command(async)]
pub fn service_key_remove(s: S, service: Service) -> Result<()> {
    s.services.keys.remove(service)
}

/// 무료로 비용을 묻는다. 아무것도 만들지 않는다.
#[tauri::command(async)]
pub fn generate_price(s: S, request: GenerateRequest) -> Result<GeneratePrice> {
    s.services.connect(request.service)?.price(&request)
}

/// 사용자가 이 금액을 보고 승인했을 때만 부른다.
#[tauri::command(async)]
pub fn generate_start(
    s: S,
    project_id: String,
    category: Category,
    request: GenerateRequest,
    approved_micros: u64,
) -> Result<String> {
    let account = s.services.account(request.service)?;
    s.jobs()?.submit(&JobSpec::Generate {
        account,
        project_id,
        category,
        request,
        approved_micros,
    })
}

// ---- 프로젝트

#[tauri::command(async)]
pub fn project_list(s: S) -> Result<Vec<Project>> {
    s.library()?.read(project::list)
}

#[tauri::command(async)]
pub fn project_create(s: S, name: String, description: String) -> Result<Project> {
    s.library()?
        .write(|tx| project::create(tx, &name, &description))
}

#[tauri::command(async)]
pub fn project_update(s: S, id: String, change: ProjectChange) -> Result<Project> {
    s.library()?.write(|tx| {
        match &change {
            ProjectChange::Name(name) => project::rename(tx, &id, name)?,
            ProjectChange::Archived(archived) => project::set_archived(tx, &id, *archived)?,
            ProjectChange::Preset(preset) => project::set_preset(tx, &id, preset.as_deref())?,
        }
        project::get(tx, &id)
    })
}

// ---- 가져오기와 에셋

fn choose_files(app: &AppHandle) -> Result<Option<Vec<std::path::PathBuf>>> {
    if let Some(paths) = picked_by_test() {
        return Ok(Some(paths));
    }
    let Some(files) = dialog(app).set_title("파일 선택").blocking_pick_files() else {
        return Ok(None);
    };
    let paths = files.into_iter().map(|f| Ok(f.into_path()?));
    Ok(Some(paths.collect::<Result<_>>()?))
}

#[tauri::command(async)]
pub fn pick_files(app: AppHandle, s: S) -> Result<Option<Picked>> {
    Ok(choose_files(&app)?.map(|paths| s.remember(paths)))
}

/// 가져올 파일이나 폴더를 고른다. 폴더와 ZIP은 안을 훑어 가져올 것을 하나씩 보여 준다.
#[tauri::command(async)]
pub fn pick_import(app: AppHandle, s: S, folder: bool) -> Result<Option<Picked>> {
    let paths = if folder {
        choose_folder(&app, "가져올 폴더 선택")?.map(|p| vec![p])
    } else {
        choose_files(&app)?
    };
    Ok(paths.map(|paths| s.remember_units(paths)))
}

#[tauri::command(async)]
pub fn import_start(s: S, token: String, options: ImportOptions) -> Result<String> {
    s.library()?
        .read(|c| project::get(c, &options.project_id))?;
    let ffmpeg = s.settings().tool(ToolKind::Ffmpeg);
    s.jobs()?.submit(&JobSpec::Import {
        units: s.units(&token)?,
        options,
        ffmpeg: ffmpeg.problem.map_or(ffmpeg.path, |_| None).map(Into::into),
    })
}

#[tauri::command(async)]
pub fn asset_list(s: S, filter: AssetFilter, after: Option<String>) -> Result<AssetPage> {
    s.library()?
        .read(|c| asset::list(c, &filter, after.as_deref(), PAGE))
}

/// 고른 에셋의 지금 모습.
#[tauri::command(async)]
pub fn asset_rows(s: S, ids: Vec<String>) -> Result<Vec<AssetRow>> {
    s.library()?.read(|c| asset::rows(c, &ids))
}

#[tauri::command(async)]
pub fn asset_get(s: S, id: String) -> Result<AssetDetail> {
    s.library()?.read(|c| asset::detail(c, &id))
}

#[tauri::command(async)]
pub fn asset_rename(s: S, id: String, name: String) -> Result<()> {
    s.library()?.write(|tx| asset::rename(tx, &id, &name))
}

#[tauri::command(async)]
pub fn asset_category(s: S, id: String, category: Category) -> Result<()> {
    s.library()?
        .write(|tx| asset::set_category(tx, &id, category))
}

/// 다른 프로젝트에서 쓰기로 한 에셋을 가져와 새로 생긴 에셋을 돌려준다.
#[tauri::command(async)]
pub fn asset_share(s: S, project_id: String, ids: Vec<String>) -> Result<Vec<String>> {
    s.library()?.write(|tx| asset::share(tx, &project_id, &ids))
}

/// 라이브러리에서 빼거나 되살린다.
#[tauri::command(async)]
pub fn asset_delete(s: S, ids: Vec<String>, deleted: bool) -> Result<()> {
    s.library()?
        .write(|tx| asset::set_deleted(tx, &ids, deleted))
}

/// 에셋의 결과 하나를 빼거나 되살린다.
#[tauri::command(async)]
pub fn revision_delete(s: S, id: String, deleted: bool) -> Result<()> {
    s.library()?
        .write(|tx| revision::set_deleted(tx, &id, deleted))
}

#[tauri::command(async)]
pub fn reference_list(s: S, project_id: String) -> Result<Vec<ReferenceSet>> {
    s.library()?.read(|c| reference::list(c, &project_id))
}

/// 묶음을 새로 만들거나 통째로 고친다.
#[tauri::command(async)]
pub fn reference_save(
    s: S,
    id: Option<String>,
    project_id: String,
    name: String,
    places: Vec<ReferencePlace>,
) -> Result<ReferenceSet> {
    s.library()?
        .write(|tx| reference::save(tx, id.as_deref(), &project_id, &name, &places))
}

/// 묶음을 빼거나 되살린다. 그림은 그대로 남는다.
#[tauri::command(async)]
pub fn reference_delete(s: S, id: String, deleted: bool) -> Result<()> {
    s.library()?
        .write(|tx| reference::set_deleted(tx, &id, deleted))
}

/// 이 프로젝트에 등록한 기본 모델.
#[tauri::command(async)]
pub fn base_list(s: S, project_id: String) -> Result<Vec<BaseMesh>> {
    s.library()?.read(|c| bases::list(c, &project_id))
}

/// 기본 모델로 등록하거나 종류를 바꾼다. `kind`가 없으면 등록을 푼다.
#[tauri::command(async)]
pub fn base_set(s: S, asset_id: String, kind: Option<BaseKind>) -> Result<()> {
    base::set(&*s.library()?, &asset_id, kind)
}

/// 배경 제거에 쓸 파일. 받지 않았으면 없이 하고, 꼭 필요한 그림에서 알린다.
fn cutter(s: &App) -> Option<ModelFiles> {
    ModelFiles::find(&s.models(), studio_adapters::model::background()).ok()
}

/// 묶음의 그림에서 배경을 지우고 같은 키와 발 위치로 맞춘다.
#[tauri::command(async)]
pub fn reference_align(s: S, id: String) -> Result<String> {
    let spec = template::from_set(&*s.library()?, &id, cutter(&s))?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn reference_check(s: S, id: String) -> Result<ReferenceCheck> {
    studio_workflow::reference::check(&*s.library()?, &id)
}

/// 서비스에 올릴 그림과 안내 글을 사용자가 고른 폴더 안의 새 폴더에 넣는다.
#[tauri::command(async)]
pub fn handoff_export(app: AppHandle, s: S, set_id: String) -> Result<Option<HandoffFolder>> {
    let Some(folder) = choose_folder(&app, "그림을 넣을 폴더 선택")? else {
        return Ok(None);
    };
    let folder = folder.into_os_string().into_string();
    let folder = folder.map_err(|_| AppError::new(ErrorCode::ExportPathInvalid))?;
    handoff::export(&*s.library()?, &set_id, &folder).map(Some)
}

/// `token`은 `pick_import`가 돌려준 것이다.
#[tauri::command(async)]
pub fn handoff_receive(s: S, token: String, result: HandoffResult) -> Result<String> {
    let spec = handoff::receive(&*s.library()?, s.units(&token)?, result)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn tag_list(s: S) -> Result<Vec<String>> {
    s.library()?.read(tag::list)
}

#[tauri::command(async)]
pub fn tag_change(
    s: S,
    asset_ids: Vec<String>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<()> {
    s.library()?
        .write(|tx| tag::change(tx, &asset_ids, &add, &remove))
}

// ---- 출처와 라이선스

#[tauri::command(async)]
pub fn source_set(s: S, asset_id: String, source: SourceInfo) -> Result<()> {
    license::set_source(&*s.library()?, &asset_id, &source)
}

#[tauri::command(async)]
pub fn license_list(s: S) -> Result<Vec<License>> {
    s.library()?.read(licenses::list)
}

#[tauri::command(async)]
pub fn license_add(
    s: S,
    terms: LicenseTerms,
    proof: Option<String>,
    asset_ids: Vec<String>,
) -> Result<License> {
    let proof = proof.map(|token| s.path(&token)).transpose()?;
    license::add(&*s.library()?, &terms, proof.as_deref(), &asset_ids)
}

/// 증빙 없이 적어 둔 라이선스에 사본을 넣는다.
#[tauri::command(async)]
pub fn license_prove(s: S, license_id: String, proof: String) -> Result<()> {
    license::prove(&*s.library()?, &license_id, &s.path(&proof)?)
}

#[tauri::command(async)]
pub fn license_attach(s: S, asset_id: String, license_id: String) -> Result<()> {
    license::attach(&*s.library()?, &asset_id, &license_id)
}

#[tauri::command(async)]
pub fn license_detach(s: S, asset_id: String, license_id: String) -> Result<()> {
    license::detach(&*s.library()?, &asset_id, &license_id)
}

#[tauri::command(async)]
pub fn rights_get(s: S, revision_id: String) -> Result<Rights> {
    license::rights(&*s.library()?, &revision_id)
}

// ---- 프리셋과 변환

#[tauri::command(async)]
pub fn preset_list(s: S) -> Result<Vec<PresetRevision>> {
    s.library()?.read(preset::list)
}

#[tauri::command(async)]
pub fn preset_save(s: S, name: String, spec: StylePreset) -> Result<PresetRevision> {
    s.library()?.write(|tx| preset::save(tx, &name, &spec))
}

/// 프리셋에 맞는 기본 레시피.
#[tauri::command(async)]
pub fn pipeline_recipe(s: S, preset_revision_id: String) -> Result<Recipe> {
    let preset = s.library()?.read(|c| preset::get(c, &preset_revision_id))?;
    Ok(Recipe::from_preset(&preset.id, &preset.spec))
}

#[tauri::command(async)]
pub fn pipeline_preview(s: S, revision_id: String, recipe: Recipe) -> Result<PreviewInfo> {
    let shown = pipeline::preview(&*s.library()?, &revision_id, &recipe, &Cancel::default())?;
    let (width, height) = shown.image.dimensions();
    let id = s.keep_preview(encode_png(&shown.image)?);
    Ok(PreviewInfo {
        id,
        width,
        height,
        findings: shown.findings,
    })
}

#[tauri::command(async)]
pub fn pipeline_run(
    s: S,
    project_id: String,
    revision_ids: Vec<String>,
    recipe: Recipe,
) -> Result<String> {
    let cutter = cutter(&s);
    let spec = JobSpec::pipeline(&*s.library()?, &project_id, &revision_ids, recipe, cutter)?;
    s.jobs()?.submit(&spec)
}

// ---- 저장한 작업 순서

#[tauri::command(async)]
pub fn order_list(s: S) -> Result<Vec<Order>> {
    s.library()?.read(order::list)
}

#[tauri::command(async)]
pub fn order_save(s: S, id: Option<String>, name: String, recipe: Recipe) -> Result<Order> {
    s.library()?
        .write(|tx| order::save(tx, id.as_deref(), &name, &recipe))
}

#[tauri::command(async)]
pub fn order_delete(s: S, id: String) -> Result<()> {
    s.library()?.write(|tx| order::delete(tx, &id))
}

// ---- 순서와 규격을 파일로 주고받기

const EXCHANGE: (&str, &[&str]) = ("ATLAS STUDIO 파일", &["json"]);

/// 순서나 규격을 사용자가 정한 자리에 파일로 만들고 그 이름을 돌려준다. 그만두면 `None`이다.
#[tauri::command(async)]
pub fn exchange_send(
    app: AppHandle,
    s: S,
    name: String,
    order_id: Option<String>,
    preset_revision_id: Option<String>,
) -> Result<Option<String>> {
    let lib = s.library()?;
    let bytes = exchange::pack(&lib, order_id.as_deref(), preset_revision_id.as_deref())?;
    let path = match picked_by_test() {
        Some(paths) => paths.into_iter().next(),
        None => dialog(&app)
            .set_title("파일로 보내기")
            .set_file_name(format!("{}.atlas.json", path::safe_file_name(&name)))
            .add_filter(EXCHANGE.0, EXCHANGE.1)
            .blocking_save_file()
            .map(|f| f.into_path())
            .transpose()?,
    };
    let Some(path) = path else { return Ok(None) };
    std::fs::write(&path, bytes)?;
    Ok(path.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// 고른 파일에 든 순서와 규격을 등록한다. 그만두면 `None`이다.
#[tauri::command(async)]
pub fn exchange_receive(app: AppHandle, s: S, project_id: String) -> Result<Option<Unpacked>> {
    let path = match picked_by_test() {
        Some(paths) => paths.into_iter().next(),
        None => dialog(&app)
            .set_title("받은 파일 고르기")
            .add_filter(EXCHANGE.0, EXCHANGE.1)
            .blocking_pick_file()
            .map(|f| f.into_path())
            .transpose()?,
    };
    let Some(path) = path else { return Ok(None) };
    let mut bytes = vec![];
    std::fs::File::open(path)?
        .take(exchange::MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    exchange::unpack(&*s.library()?, &project_id, &bytes).map(Some)
}

/// 저장하지 않고 화면에 보여 주기만 하는 그림.
fn shown(s: &App, image: &RgbaImage) -> Result<PreviewInfo> {
    let (width, height) = image.dimensions();
    Ok(PreviewInfo {
        id: s.keep_preview(encode_png(image)?),
        width,
        height,
        findings: vec![],
    })
}

/// 단계마다 거기까지 한 그림. 저장하지 않는다.
#[tauri::command(async)]
pub fn order_preview(s: S, revision_id: String, recipe: Recipe) -> Result<OrderPreview> {
    let (made, error) = pipeline::steps(&*s.library()?, &revision_id, &recipe, &Cancel::default())?;
    let steps = made.iter().map(|image| shown(&s, image));
    let steps = steps.collect::<Result<_>>()?;
    Ok(OrderPreview { steps, error })
}

/// 시트의 프레임 정보. 시트가 아니면 없다.
#[tauri::command(async)]
pub fn sheet_info(s: S, revision_id: String) -> Result<Option<SheetMeta>> {
    sheet::meta(&*s.library()?, &revision_id)
}

/// 맵이나 타일셋 파일에 든 것. 그런 파일이 아니면 없다.
#[tauri::command(async)]
pub fn map_info(s: S, revision_id: String) -> Result<Option<MapInfo>> {
    tiles::map_info(&*s.library()?, &revision_id)
}

#[tauri::command(async)]
pub fn sheet_pack(
    s: S,
    project_id: String,
    revision_ids: Vec<String>,
    name: String,
    options: SheetPack,
) -> Result<String> {
    let lib = s.library()?;
    let spec = JobSpec::sheet_pack(&lib, &project_id, &revision_ids, &name, options)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn sheet_split(
    s: S,
    project_id: String,
    revision_id: String,
    options: SheetSplit,
) -> Result<String> {
    let spec = JobSpec::sheet_split(&*s.library()?, &project_id, &revision_id, options)?;
    s.jobs()?.submit(&spec)
}

/// 파츠를 겹친 모습. 저장하지 않는다.
#[tauri::command(async)]
pub fn layers_preview(s: S, project_id: String, layers: SheetLayers) -> Result<PartsPreview> {
    let lib = s.library()?;
    let (shown, problems) = parts::preview(&lib, &project_id, &layers)?;
    let (width, height) = shown.image.dimensions();
    Ok(PartsPreview {
        image: PreviewInfo {
            id: s.keep_preview(encode_png(&shown.image)?),
            width,
            height,
            findings: shown.findings,
        },
        sheet: shown.sheet,
        problems,
        names: parts::names(&lib, &layers)?,
    })
}

/// 파츠를 겹쳐 새 에셋을 만든다. `asset_id`를 주면 그 에셋의 새 결과로 만든다.
#[tauri::command(async)]
pub fn layers_make(
    s: S,
    project_id: String,
    name: String,
    asset_id: Option<String>,
    layers: SheetLayers,
) -> Result<String> {
    let spec = JobSpec::layers(&*s.library()?, &project_id, (&name, asset_id), layers)?;
    s.jobs()?.submit(&spec)
}

/// 늘려 쓸 때 그대로 둘 테두리. 정한 것이 없으면 그림을 보고 짐작한다.
#[tauri::command(async)]
pub fn nine_slice_suggest(s: S, revision_id: String) -> Result<NineSlice> {
    ui::suggest(&*s.library()?, &revision_id)
}

#[tauri::command(async)]
pub fn nine_slice(
    s: S,
    project_id: String,
    revision_id: String,
    slice: NineSlice,
) -> Result<String> {
    let spec = JobSpec::nine_slice(&*s.library()?, &project_id, &revision_id, slice)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn effect_look(s: S, revision_id: String) -> Result<EffectLook> {
    let look = vfx::look(&*s.library()?, &revision_id)?;
    Ok(EffectLook {
        revision_id: look.from,
        sheet: look.sheet,
        fixed: look.fixed.map(|im| shown(&s, &im)).transpose()?,
        on_black: look.on_black,
    })
}

#[tauri::command(async)]
pub fn sheet_effect(
    s: S,
    project_id: String,
    revision_id: String,
    effect: SheetEffect,
) -> Result<String> {
    let spec = JobSpec::effect(&*s.library()?, &project_id, &revision_id, effect)?;
    s.jobs()?.submit(&spec)
}

/// 이펙트의 사본을 Effekseer로 연다. 프로그램은 설정에 있는 것만 실행한다.
#[tauri::command(async)]
pub fn edit_start(s: S, revision_id: String) -> Result<ExternalEdit> {
    let tool = s.settings().tool(ToolKind::Effekseer);
    if let Some(problem) = tool.problem {
        return Err(problem);
    }
    let exe = tool.path.unwrap_or_default();
    edit::start(&*s.library()?, &revision_id, exe.as_ref())
}

#[tauri::command(async)]
pub fn edit_state(s: S, asset_id: String) -> Result<Option<ExternalEdit>> {
    edit::state(&*s.library()?, &asset_id)
}

#[tauri::command(async)]
pub fn edit_take(s: S, asset_id: String) -> Result<String> {
    edit::take(&*s.library()?, &asset_id)
}

#[tauri::command(async)]
pub fn edit_end(s: S, asset_id: String, discard: bool) -> Result<()> {
    edit::end(&*s.library()?, &asset_id, discard)
}

#[tauri::command(async)]
pub fn sheet_unfold(s: S, project_id: String, revision_id: String) -> Result<String> {
    let spec = JobSpec::sheet_unfold(&*s.library()?, &project_id, &revision_id)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn sheet_aseprite(s: S, project_id: String, revision_id: String) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Aseprite);
    let spec = JobSpec::sheet_aseprite(&*s.library()?, &project_id, &revision_id, &tool)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn sound_ogg(
    s: S,
    project_id: String,
    revision_ids: Vec<String>,
    quality: u8,
    edit: SoundEdit,
) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Ffmpeg);
    let how = (quality, edit);
    let spec = JobSpec::ogg(&*s.library()?, &project_id, &revision_ids, how, &tool)?;
    s.jobs()?.submit(&spec)
}

/// 빙 돌려 찍은 영상의 그림마다 본 방향을 짐작한다. 저장하지 않는다.
#[tauri::command(async)]
pub fn turntable_read(s: S, revision_id: String) -> Result<Turntable> {
    let tool = s.settings().tool(ToolKind::Ffmpeg);
    if let Some(problem) = tool.problem {
        return Err(problem);
    }
    let exe = tool.path.unwrap_or_default();
    let library = s.library()?;
    let (read, sheet) = turntable::read(&library, &revision_id, exe.as_ref(), &Cancel::default())?;
    Ok(Turntable {
        sheet: s.keep_preview(encode_png(&sheet)?),
        ..read
    })
}

#[tauri::command(async)]
pub fn turntable_split(
    s: S,
    project_id: String,
    revision_id: String,
    picks: Vec<TurnPick>,
) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Ffmpeg);
    let lib = s.library()?;
    let files = cutter(&s);
    let spec = template::from_video(&lib, &project_id, &revision_id, picks, &tool, files)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn model_normalize(
    app: AppHandle,
    s: S,
    project_id: String,
    revision_id: String,
    options: ModelNormalize,
) -> Result<String> {
    let tool = || s.settings().tool(ToolKind::Blender);
    let library = s.library()?;
    let spec = JobSpec::model(
        &library,
        &project_id,
        &revision_id,
        options,
        tool,
        &script(&app)?,
    )?;
    s.jobs()?.submit(&spec)
}

/// GLB의 면을 `triangles`에 적은 수마다 하나씩 줄인다.
#[tauri::command(async)]
pub fn model_reduce(
    s: S,
    project_id: String,
    revision_id: String,
    triangles: Vec<u32>,
) -> Result<String> {
    let library = s.library()?;
    let spec = JobSpec::reduce(&library, &project_id, &revision_id, triangles)?;
    s.jobs()?.submit(&spec)
}

/// GLB의 면을 새로 짜서 `triangles`개쯤으로 만든다.
#[tauri::command(async)]
pub fn model_retopo(
    app: AppHandle,
    s: S,
    project_id: String,
    revision_id: String,
    triangles: u32,
) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Blender);
    let (library, script) = (s.library()?, script(&app)?);
    let spec = JobSpec::retopo(
        &library,
        &project_id,
        &revision_id,
        triangles,
        tool,
        &script,
    )?;
    s.jobs()?.submit(&spec)
}

/// GLB의 겉면을 텍스처 한 장에 펼친다.
#[tauri::command(async)]
pub fn model_unwrap(s: S, project_id: String, revision_id: String) -> Result<String> {
    let library = s.library()?;
    let spec = JobSpec::unwrap(&library, &project_id, &revision_id)?;
    s.jobs()?.submit(&spec)
}

/// 원래 모델의 색과 굴곡을 가로세로 `side`인 텍스처 한 벌로 굽는다.
#[tauri::command(async)]
pub fn model_texture(s: S, project_id: String, revision_id: String, side: u32) -> Result<String> {
    let library = s.library()?;
    let spec = JobSpec::texture(&library, &project_id, &revision_id, side)?;
    s.jobs()?.submit(&spec)
}

/// 이 프로젝트에서 다른 모델에 입힐 수 있는 동작.
#[tauri::command(async)]
pub fn motion_list(s: S, project_id: String) -> Result<Vec<Motion>> {
    s.library()?.read(|c| asset::motions(c, &project_id))
}

/// `motion_id`에 든 `clip`번째 동작을 GLB에 입힌다.
#[tauri::command(async)]
pub fn model_motion(
    s: S,
    project_id: String,
    revision_id: String,
    motion_id: String,
    clip: u32,
) -> Result<String> {
    let library = s.library()?;
    let spec = JobSpec::motion(&library, &project_id, &revision_id, &motion_id, clip)?;
    s.jobs()?.submit(&spec)
}

/// `to.item`의 물건을 GLB의 몸에 붙인다.
#[tauri::command(async)]
pub fn model_attach(
    s: S,
    project_id: String,
    revision_id: String,
    to: ModelAttach,
) -> Result<String> {
    let library = s.library()?;
    let spec = JobSpec::attach(&library, &project_id, &revision_id, to)?;
    s.jobs()?.submit(&spec)
}

/// 모델에 물건을 붙이고 동작을 입혀 그리는 일까지, 고른 것을 한 작업으로 이어서 한다.
#[tauri::command(async)]
pub fn character_make(
    app: AppHandle,
    s: S,
    project_id: String,
    revision_id: String,
    plan: CharacterPlan,
) -> Result<String> {
    let tool = || s.settings().tool(ToolKind::Blender);
    let library = s.library()?;
    let script = script(&app)?;
    let spec = character::from_model(&library, &project_id, &revision_id, plan, tool, &script)?;
    s.jobs()?.submit(&spec)
}

/// 체형 값으로 몸을 만들어 기본 모델로 등록한다.
#[tauri::command(async)]
pub fn body_make(app: AppHandle, s: S, project_id: String, shape: BodyShape) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Blender);
    let spec = JobSpec::body(&project_id, shape, tool, &script(&app)?)?;
    s.jobs()?.submit(&spec)
}

/// 화면이 그린 모델의 작은 그림을 목록에서 쓰도록 맡긴다. 본문이 PNG이고, 리비전은 머리말에 적는다.
#[tauri::command(async)]
pub fn model_drawn(s: S, request: Request<'_>) -> Result<()> {
    let id = request
        .headers()
        .get("revision")
        .and_then(|v| v.to_str().ok());
    let (Some(id), InvokeBody::Raw(png)) = (id, request.body()) else {
        return Err(ErrorCode::NotFound.into());
    };
    serve::keep_drawn(&*s.library()?, id, png)
}

/// 모델을 지금 프로젝트 규격의 방향마다 그린다.
#[tauri::command(async)]
pub fn model_render(
    app: AppHandle,
    s: S,
    project_id: String,
    revision_id: String,
    how: RenderChoice,
) -> Result<String> {
    let tool = s.settings().tool(ToolKind::Blender);
    let library = s.library()?;
    let script = script(&app)?;
    let spec = JobSpec::render(&library, &project_id, &revision_id, how, tool, &script)?;
    s.jobs()?.submit(&spec)
}

/// Blender가 실행하는 스크립트.
fn script(app: &AppHandle) -> Result<std::path::PathBuf> {
    Ok(app
        .path()
        .resolve("blender/run.py", BaseDirectory::Resource)?)
}

#[tauri::command(async)]
pub fn svg_raster(s: S, project_id: String, revision_id: String, side: u32) -> Result<String> {
    let spec = JobSpec::svg_raster(&*s.library()?, &project_id, &revision_id, side)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn background_remove(s: S, project_id: String, revision_ids: Vec<String>) -> Result<String> {
    let files = ModelFiles::find(&s.models(), studio_adapters::model::background())?;
    let spec = JobSpec::remove_background(&*s.library()?, &project_id, &revision_ids, files)?;
    s.jobs()?.submit(&spec)
}

#[tauri::command(async)]
pub fn depth_estimate(
    s: S,
    project_id: String,
    revision_id: String,
    look: RenderLook,
) -> Result<String> {
    let files = ModelFiles::find(&s.models(), studio_adapters::model::depth())?;
    let spec = JobSpec::estimate(&*s.library()?, &project_id, &revision_id, look, files)?;
    s.jobs()?.submit(&spec)
}

// ---- 리비전 검토

#[tauri::command(async)]
pub fn revision_findings(s: S, revision_id: String) -> Result<Vec<Finding>> {
    s.library()?.read(|c| revision::findings(c, &revision_id))
}

#[tauri::command(async)]
pub fn model_check(s: S, revision_id: String, project_id: String) -> Result<Vec<Finding>> {
    model::check(&*s.library()?, &revision_id, &project_id)
}

/// 사람 모양의 뼈대가 든 GLB가 잘 구부러지는지 볼 자세.
#[tauri::command(async)]
pub fn model_stances(s: S, revision_id: String) -> Result<Vec<Stance>> {
    model::stances(&*s.library()?, &revision_id)
}

#[tauri::command(async)]
pub fn revision_compare(s: S, a: String, b: String) -> Result<Comparison> {
    let (stats, mask) = pipeline::compare(&*s.library()?, &a, &b)?;
    let diff_id = s.keep_preview(encode_png(&mask)?);
    Ok(Comparison { stats, diff_id })
}

#[tauri::command(async)]
pub fn revision_decide(s: S, request: DecisionRequest) -> Result<Revision> {
    review::decide(&*s.library()?, &request)
}

// ---- 작업

#[tauri::command(async)]
pub fn job_list(s: S) -> Result<Vec<Job>> {
    s.jobs()?.list(PAGE)
}

#[tauri::command(async)]
pub fn job_items(s: S, id: String) -> Result<Vec<JobItem>> {
    s.jobs()?.items(&id)
}

#[tauri::command(async)]
pub fn job_cancel(s: S, id: String) -> Result<()> {
    s.jobs()?.cancel(&id)
}

#[tauri::command(async)]
pub fn job_retry(s: S, id: String) -> Result<()> {
    s.jobs()?.retry(&id)
}

/// 확인을 기다리던 항목을 `rejected`만 빼고 이어서 한다.
#[tauri::command(async)]
pub fn job_decide(s: S, id: String, rejected: Vec<String>) -> Result<()> {
    s.jobs()?.decide(&id, &rejected)
}

/// 확인할 그림. 그림이 아니라 모델이면 없다.
#[tauri::command(async)]
pub fn job_picture(s: S, id: String, key: String) -> Result<Option<PreviewInfo>> {
    let made = s.jobs()?.picture(&id, &key)?;
    made.map(|image| shown(&s, &image)).transpose()
}

/// 진행 이벤트를 받을 채널을 등록한다. 화면은 하나이므로 마지막 채널만 쓴다.
#[tauri::command]
pub fn job_subscribe(s: S, channel: Channel<JobEvent>) {
    s.listen(channel);
}

// ---- 내보내기

#[tauri::command(async)]
pub fn export_pick(app: AppHandle, s: S) -> Result<Option<Picked>> {
    pick_folder(&app, &s, "내보낼 폴더 선택")
}

fn export_request(
    s: &App,
    project_id: String,
    folder: &str,
    choice: ExportChoice,
) -> Result<ExportRequest> {
    let target_dir = s.path(folder)?.into_os_string().into_string();
    let target_dir = target_dir.map_err(|_| AppError::new(ErrorCode::ExportPathInvalid))?;
    Ok(ExportRequest {
        project_id,
        target_dir,
        usage: choice.usage,
        engine: choice.engine,
        maps: choice.maps,
        ui_scale: choice.ui_scale,
        items: choice.items,
    })
}

#[tauri::command(async)]
pub fn export_plan(
    s: S,
    project_id: String,
    folder: String,
    choice: ExportChoice,
) -> Result<ExportPlan> {
    export::plan(
        &*s.library()?,
        &export_request(&s, project_id, &folder, choice)?,
    )
}

#[tauri::command(async)]
pub fn export_run(
    s: S,
    project_id: String,
    folder: String,
    choice: ExportChoice,
    plan_hash: String,
    overwrite: bool,
) -> Result<String> {
    let request = export_request(&s, project_id, &folder, choice)?;
    s.jobs()?.submit(&JobSpec::Export {
        request,
        plan_hash,
        overwrite,
    })
}
