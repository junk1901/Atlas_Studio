//! 이미지 100장을 가져오기부터 내보내기까지 처리하고 1만 건 목록을 읽어 시간과 최대 메모리를 잰다.
//! 정한 시간보다 20% 넘게 느리면 실패한다 (TC-M24-09, TC-M24-12).
//! 사용법: `cargo run --release -p studio-workflow --example bench`

use std::{fmt::Display, fs, process::Command, sync::Arc, sync::mpsc, time::Instant};

use rayon::prelude::*;
use studio_core::{
    AppError, AssetFilter, Cancel, Category, Decision, DecisionRequest, ErrorCode, ExportRequest,
    ExportUsage, ImportOptions, JobState, Recipe, Result, SourceInfo, SourceOrigin, StylePreset,
};
use studio_processing::{Rgba, RgbaImage, encode_png};
use studio_storage::{Source, asset, preset, project};
use studio_workflow::{
    Library, export,
    jobs::{JobSpec, Jobs},
    review, serve,
};

const COUNT: u32 = 100;
const LISTED: u32 = 10_000;

/// 개발 PC(8코어, 32GB)에서 지킬 시간(초). 512px 100장, 2048px 100장 순서다.
/// 같은 프로그램도 PC 상태에 따라 1.7배까지 달라져, 느릴 때 잰 값에 맞췄다. 바꾸려면 사용자의 승인을 받는다.
const BUDGET: [(&str, [f64; 2]); 5] = [
    ("가져오기", [1.4, 1.5]),
    ("썸네일", [1.2, 2.4]),
    ("변환", [1.4, 2.3]),
    ("승인", [0.4, 0.4]),
    ("내보내기", [2.5, 2.6]),
];
/// 1만 건 목록의 첫 쪽과, 끝까지 모두 읽는 시간(초).
const LIST_BUDGET: [f64; 2] = [0.06, 0.2];
const MEMORY_MB: f64 = 210.0;
/// 다른 프로그램이 바빠서 느린 것과 가리려고, 넘으면 이만큼까지 다시 재서 가장 빠른 것을 본다.
const TRIES: usize = 3;

fn failed(e: impl Display) -> AppError {
    AppError::new(ErrorCode::Internal).with_detail(e)
}

/// 투명한 배경에 음영과 잡티가 있는 타원. 단색 그림은 PNG가 너무 작아 실제보다 빠르게 나온다.
fn picture(size: u32, seed: u32) -> RgbaImage {
    let half = size as f32 / 2.0;
    RgbaImage::from_fn(size, size, |x, y| {
        let (dx, dy) = ((x as f32 - half) / half, (y as f32 - half) / half);
        if dx * dx * 2.0 + dy * dy > 0.9 {
            return Rgba([0; 4]);
        }
        let noise = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ seed) % 12;
        let shade = |base: f32| ((base + dx * 60.0 - dy * 40.0) as u32 + noise) as u8;
        Rgba([
            shade(150.0),
            shade(110.0 + seed as f32 / 2.0),
            shade(90.0),
            255,
        ])
    })
}

/// 한 크기를 처음부터 끝까지 한 번 재서 `BUDGET`의 순서로 돌려준다.
fn bulk(size: u32) -> Result<Vec<f64>> {
    let dir = tempfile::tempdir()?;
    // 그림을 만드느라 쓴 메모리가 최댓값이 되지 않도록 네 장씩만 만든다.
    let painters = rayon::ThreadPoolBuilder::new().num_threads(4).build()?;
    let paths = painters.install(|| {
        (0..COUNT)
            .into_par_iter()
            .map(|i| {
                let path = dir.path().join(format!("{i:03}.png"));
                fs::write(&path, encode_png(&picture(size, i))?)?;
                Ok(path)
            })
            .collect::<Result<Vec<_>>>()
    })?;

    let lib = Arc::new(Library::create(&dir.path().join("lib"))?);
    let (events, finished) = mpsc::channel();
    let jobs = Jobs::start(lib.clone(), move |e| {
        if matches!(e.state, JobState::Succeeded | JobState::Failed) {
            let _ = events.send(e.state);
        }
    })?;
    let run = |spec: &JobSpec| -> Result<()> {
        jobs.submit(spec)?;
        match finished.recv().map_err(failed)? {
            JobState::Succeeded => Ok(()),
            state => Err(failed(format!("작업이 {state:?}로 끝났습니다"))),
        }
    };
    let project = lib.write(|tx| {
        let p = project::create(tx, "성능", "")?;
        let preset = preset::save(tx, "128px", &StylePreset::default())?;
        project::set_preset(tx, &p.id, Some(&preset.id))?;
        Ok((p.id, Recipe::from_preset(&preset.id, &preset.spec)))
    })?;
    let (project_id, recipe) = project;
    let filter = AssetFilter {
        project_id: Some(project_id.clone()),
        ..Default::default()
    };
    let latest = || -> Result<Vec<String>> {
        let page = lib.read(|c| asset::list(c, &filter, None, COUNT))?;
        Ok(page.rows.into_iter().map(|r| r.revision_id).collect())
    };

    let mut steps = Vec::new();
    let mut time = |step: &mut dyn FnMut() -> Result<()>| {
        let start = Instant::now();
        let result = step();
        steps.push(start.elapsed().as_secs_f64());
        result
    };
    time(&mut || {
        run(&JobSpec::Import {
            units: paths.iter().cloned().map(Into::into).collect(),
            options: ImportOptions {
                project_id: project_id.clone(),
                category: Category::Character,
                source: SourceInfo {
                    origin: SourceOrigin::SelfMade,
                    url: None,
                    creator: Some("성능 측정".into()),
                    tool: None,
                    tool_version: None,
                },
                keep_unreadable: false,
                handoff: None,
            },
            ffmpeg: None,
        })
    })?;
    let originals = latest()?;
    // 화면은 보이는 것을 한꺼번에 요청한다.
    time(&mut || {
        let lib = &*lib;
        std::thread::scope(|s| {
            let asked: Vec<_> = originals
                .iter()
                .map(|id| s.spawn(move || serve::image(lib, &format!("/{id}/256"))))
                .collect();
            for one in asked {
                one.join().map_err(|_| failed("썸네일"))??;
            }
            Ok(())
        })
    })?;
    time(&mut || {
        run(&JobSpec::pipeline(
            &lib,
            &project_id,
            &originals,
            recipe.clone(),
            None,
        )?)
    })?;
    let results = latest()?;
    time(&mut || {
        for id in &results {
            review::decide(
                &lib,
                &DecisionRequest {
                    revision_id: id.clone(),
                    project_id: project_id.clone(),
                    decision: Decision::Approved,
                    note: String::new(),
                    waived_rules: vec![],
                },
            )?;
        }
        Ok(())
    })?;
    let out = dir.path().join("out");
    fs::create_dir(&out)?;
    time(&mut || {
        let request = ExportRequest {
            project_id: project_id.clone(),
            target_dir: out.to_string_lossy().into_owned(),
            engine: studio_core::ExportEngine::Generic,
            maps: Default::default(),
            ui_scale: 1,
            usage: ExportUsage::Commercial,
            items: vec![],
        };
        let plan = export::plan(&lib, &request)?;
        run(&JobSpec::Export {
            request,
            plan_hash: plan.plan_hash,
            overwrite: false,
        })
    })?;

    Ok(steps)
}

/// 1만 건을 넣고 첫 쪽과 전체를 읽는다. 그림 하나를 함께 쓴다.
fn listing() -> Result<Vec<f64>> {
    let dir = tempfile::tempdir()?;
    let lib = Library::create(&dir.path().join("lib"))?;
    let png = encode_png(&picture(16, 0))?;
    let source = SourceInfo {
        origin: SourceOrigin::Unknown,
        url: None,
        creator: None,
        tool: None,
        tool_version: None,
    };
    let staged = lib.stage(None, &[Source::Bytes(&png)], &Cancel::default())?;
    let project_id = staged.commit(&["png"], |tx, stored| {
        let id = project::create(tx, "목록", "")?.id;
        for i in 0..LISTED {
            asset::insert_original(
                tx,
                &asset::NewOriginal {
                    project_id: &id,
                    category: Category::Prop,
                    file_name: &format!("{i:05}.png"),
                    hash: &stored[0].hash,
                    with: &[],
                    sheet: None,
                    source: &source,
                    original_path: "",
                    detail: serde_json::json!({}),
                },
            )?;
        }
        Ok(id)
    })?;
    let filter = AssetFilter {
        project_id: Some(project_id),
        ..Default::default()
    };
    let start = Instant::now();
    let mut page = lib.read(|c| asset::list(c, &filter, None, 200))?;
    let first = start.elapsed().as_secs_f64();
    let mut seen = page.rows.len();
    while let Some(next) = page.next {
        page = lib.read(|c| asset::list(c, &filter, Some(&next), 200))?;
        seen += page.rows.len();
    }
    if seen != LISTED as usize {
        return Err(failed(format!("{seen}건만 읽었습니다")));
    }
    Ok(vec![first, start.elapsed().as_secs_f64()])
}

/// 넘지 않을 때까지 다시 재고, 칸마다 가장 빠른 값을 정한 값과 견줘 적는다. 모두 지켰으면 참이다.
fn keeps(
    title: &str,
    names: &[&str],
    budget: &[f64],
    measure: impl Fn() -> Result<Vec<f64>>,
) -> Result<bool> {
    let over = |best: &[f64]| best.iter().zip(budget).any(|(s, b)| *s > b * 1.2);
    let mut best = measure()?;
    for _ in 1..TRIES {
        if !over(&best) {
            break;
        }
        for (old, new) in best.iter_mut().zip(measure()?) {
            *old = old.min(new);
        }
    }
    println!("{title}");
    for ((name, s), b) in names.iter().zip(&best).zip(budget) {
        let word = if *s > b * 1.2 { "느려짐" } else { "지킴" };
        println!("  {word}  {name} {s:.2} (정한 값 {b:.2})");
    }
    Ok(!over(&best))
}

fn main() -> Result<()> {
    let names = BUDGET.map(|(name, _)| name);
    let mut kept = true;
    for (i, size) in [512, 2048].into_iter().enumerate() {
        let budget = BUDGET.map(|(_, seconds)| seconds[i]);
        kept &= keeps(
            &format!("{size}px {COUNT}장 (초)"),
            &names,
            &budget,
            || bulk(size),
        )?;
    }
    let listed = ["첫 쪽", "끝까지"];
    kept &= keeps(
        &format!("목록 {LISTED}건 (초)"),
        &listed,
        &LIST_BUDGET,
        listing,
    )?;
    kept &= keeps("최대 메모리 (MB)", &["전체"], &[MEMORY_MB], memory)?;
    if !kept {
        std::process::exit(1);
    }
    Ok(())
}

/// Windows가 프로세스마다 기록한 최댓값을 읽는다.
fn memory() -> Result<Vec<f64>> {
    let query = format!("(Get-Process -Id {}).PeakWorkingSet64", std::process::id());
    let peak = Command::new("powershell")
        .args(["-NoProfile", "-Command", &query])
        .output()?;
    let peak: f64 = String::from_utf8_lossy(&peak.stdout)
        .trim()
        .parse()
        .map_err(failed)?;
    Ok(vec![peak / 1024.0 / 1024.0])
}
