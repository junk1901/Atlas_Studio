//! Blender로 모델을 GLB로 바꾸고, 방향마다 그린다. Blender는 앱과 함께 나가는 `scripts/blender/run.py`만 실행하고,
//! 앱과는 `job.json`, `progress.json`, `result.json`으로만 이야기한다.

use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use studio_core::{AppError, BodyShape, Cancel, ErrorCode, ModelRender, Result};

use crate::process::{Run, run};

/// 설정에서 찾은 프로그램과, 앱과 함께 설치된 스크립트.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Blender {
    pub exe: PathBuf,
    pub script: PathBuf,
}

/// Blender가 읽은 것. 앱이 읽은 값과 맞대어 본다.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Seen {
    pub meshes: u32,
    pub vertices: u32,
    pub faces: u32,
    pub triangles: u32,
    pub materials: Vec<String>,
    pub bones: u32,
    pub clips: Vec<String>,
    /// BLEND 밖에 있어 뺀 그림의 이름.
    #[serde(default)]
    pub lost: Vec<String>,
    /// BLEND에서 그대로 옮기지 않고 빼거나 바꾼 것.
    #[serde(default)]
    pub skipped: Vec<String>,
}

#[derive(Debug)]
pub struct Made {
    pub glb: Vec<u8>,
    pub seen: Seen,
}

/// 켜고, 읽고, 바꾸는 데 기다려 주는 시간.
const LIMIT: Duration = Duration::from_secs(600);

/// 한 방향에서 그린 그림.
#[derive(Debug)]
pub struct View {
    pub png: Vec<u8>,
    /// 모양이 차지하는 자리(왼쪽, 위, 오른쪽, 아래). 배율을 곱하기 전의 픽셀이고 그림 밖일 수도 있다.
    pub bounds: [f64; 4],
}

#[derive(Debug)]
pub struct Drawn {
    /// 방향마다 프레임 순서대로.
    pub views: Vec<View>,
    /// 되풀이하는 동작이 한 번에 옮겨 가는 거리(m). 모델의 왼쪽(+X)과 앞쪽(+Z)이다.
    pub moved_m: [f64; 2],
    /// 참고 그림에서 가장 먼 곳과 가장 가까운 곳. 원점보다 카메라에 얼마나 가까운지(m)다.
    pub depth_m: Option<[f64; 2]>,
}

#[derive(Default, Deserialize)]
struct Answer {
    error: Option<String>,
    seen: Option<Seen>,
    bounds: Option<Vec<[f64; 4]>>,
    moved_m: Option<[f64; 2]>,
    depth_m: Option<[f64; 2]>,
    mpfb: Option<String>,
}

const PROGRESS: &str = "progress.json";

/// GLB로 바꾸는 동안 `run.py`가 적는 지금 하는 일.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Progress {
    pub step: String,
    pub done: u32,
    pub total: u32,
}

/// `dir` 안의 `input`을 GLB로 바꾼다. 함께 쓰는 파일도 `dir`에 있어야 한다. 하는 일이 바뀔 때마다 `tell`에 알린다.
pub fn to_glb(
    blender: &Blender,
    dir: &Path,
    input: &str,
    max: u64,
    cancel: &Cancel,
    tell: &dyn Fn(Progress),
) -> Result<Made> {
    let output = "out.glb";
    let job = serde_json::json!({
        "schema": "asset-studio/blender-job@1",
        "kind": "convert",
        "input": input,
        "output": output,
    });
    let answer = ask_and_tell(blender, dir, &job.to_string(), cancel, tell)?;
    let seen = answer.seen.ok_or_else(nothing)?;
    Ok(Made {
        glb: take(&dir.join(output), max)?,
        seen,
    })
}

/// 체형 값으로 뼈대가 있는 몸을 `dir`에 만들어 GLB와, 만든 MPFB의 버전을 준다.
pub fn make_body(
    blender: &Blender,
    dir: &Path,
    shape: &BodyShape,
    rig: &str,
    max: u64,
    cancel: &Cancel,
    tell: &dyn Fn(Progress),
) -> Result<(Vec<u8>, String)> {
    let output = "out.glb";
    let job = serde_json::json!({
        "schema": "asset-studio/blender-job@1",
        "kind": "make_body",
        "output": output,
        "gender": shape.gender,
        "age": shape.age,
        "muscle": shape.muscle,
        "weight": shape.weight,
        "height_m": shape.height_m,
        "rig": rig,
    });
    let answer = ask_and_tell(blender, dir, &job.to_string(), cancel, tell)?;
    let version = answer.mpfb.ok_or_else(nothing)?;
    Ok((take(&dir.join(output), max)?, version))
}

/// 점과, 점의 번호 셋으로 적은 면.
pub type Net = (Vec<[f32; 3]>, Vec<[u32; 3]>);

/// 모양마다 면을 새로 짠다. 함께 주는 수는 만들 삼각형의 수다. 짜지 못한 모양은 없다.
pub fn retopo(
    blender: &Blender,
    dir: &Path,
    nets: &[(Net, u32)],
    max: u64,
    cancel: &Cancel,
    tell: &dyn Fn(Progress),
) -> Result<Vec<Option<Net>>> {
    let (input, output) = ("in", "out");
    fs::create_dir_all(dir.join(input))?;
    for (i, ((points, faces), _)) in nets.iter().enumerate() {
        let points: Vec<u8> = points
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let faces: Vec<u8> = faces
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        fs::write(dir.join(input).join(format!("{i}.xyz")), points)?;
        fs::write(dir.join(input).join(format!("{i}.tri")), faces)?;
    }
    let goals: Vec<_> = nets.iter().map(|(_, n)| n.div_ceil(2)).collect();
    let job = serde_json::json!({
        "schema": "asset-studio/blender-job@1",
        "kind": "retopo",
        "input": input,
        "output": output,
        "goals": goals,
    });
    ask_and_tell(blender, dir, &job.to_string(), cancel, tell)?;
    let read = |i: usize| {
        let file = |kind: &str| dir.join(output).join(format!("{i}.{kind}"));
        if !file("tri").exists() {
            return Ok(None);
        }
        let (points, faces) = (take(&file("xyz"), max)?, take(&file("tri"), max)?);
        let three = |bytes: &[u8]| -> Vec<[[u8; 4]; 3]> {
            bytes.as_chunks::<4>().0.as_chunks::<3>().0.to_vec()
        };
        Ok(Some((
            three(&points)
                .iter()
                .map(|p| p.map(f32::from_le_bytes))
                .collect(),
            three(&faces)
                .iter()
                .map(|f| f.map(u32::from_le_bytes))
                .collect(),
        )))
    };
    (0..nets.len()).map(read).collect()
}

/// 일을 시키고, 하는 일이 바뀔 때마다 `tell`에 알린다.
fn ask_and_tell(
    blender: &Blender,
    dir: &Path,
    job: &str,
    cancel: &Cancel,
    tell: &dyn Fn(Progress),
) -> Result<Answer> {
    let news = dir.join(PROGRESS);
    let _ = fs::remove_file(&news);
    let looked = Cell::new(Instant::now());
    let told = RefCell::new(None);
    let hear = || {
        let read = fs::read(&news).ok();
        let now: Option<Progress> = read.and_then(|b| serde_json::from_slice(&b).ok());
        if let Some(now) = now.filter(|p| told.borrow().as_ref() != Some(p)) {
            tell(now.clone());
            told.replace(Some(now));
        }
    };
    let look = || {
        // 화면에는 1초에 열 번까지만 알리므로, 그보다 드물게 보아야 빠뜨리지 않는다.
        if looked.get().elapsed() >= Duration::from_millis(200) {
            looked.set(Instant::now());
            hear();
        }
    };
    let answer = ask(blender, dir, job, LIMIT, cancel, &look)?;
    hear();
    Ok(answer)
}

/// `dir` 안의 `input`을 `spec`의 방향과 프레임마다 그린다. 동작은 파일에 하나만 있어야 한다. 그림의 크기는 부르는 쪽에서 확인한다.
/// 그린 그림이 늘어날 때마다 `tell`에 지금까지의 수를 알린다.
pub fn render(
    blender: &Blender,
    dir: &Path,
    input: &str,
    spec: &ModelRender,
    max: u64,
    cancel: &Cancel,
    tell: &dyn Fn(u32),
) -> Result<Drawn> {
    let output = "out";
    let turns: Vec<_> = spec.directions.iter().map(|d| d.azimuth_deg()).collect();
    let times = spec.times_s();
    let count = turns.len() * times.len();
    let looped = spec.clip.as_ref().filter(|c| c.looped && c.seconds > 0.0);
    let job = serde_json::json!({
        "schema": "asset-studio/blender-job@1",
        "kind": "render_views",
        "input": input,
        "output": output,
        "azimuths_deg": turns,
        "times_s": times,
        "loop_s": looped.map(|c| c.seconds),
        "elevation_deg": spec.elevation_deg,
        "pixels_per_meter": spec.pixels_per_meter,
        "width": spec.width,
        "height": spec.height,
        "anchor": spec.anchor,
        "supersample": spec.supersample,
        "light": spec.light,
        "engine": spec.engine,
        "look": spec.look,
    });
    // 시험한 PC에서는 한 장에 0.2초가 안 걸린다. 느린 PC를 생각해 넉넉히 기다린다.
    let limit = LIMIT + Duration::from_secs(2) * count as u32;
    let told = Cell::new(0);
    let look = || {
        let made = fs::read_dir(dir.join(output)).map_or(0, |d| d.count() as u32);
        if made > told.replace(made) {
            tell(made);
        }
    };
    let answer = ask(blender, dir, &job.to_string(), limit, cancel, &look)?;
    look();
    let bounds = answer
        .bounds
        .filter(|b| b.len() == count)
        .ok_or_else(nothing)?;
    let view = |(i, bounds)| {
        let png = take(&dir.join(output).join(format!("{i:04}.png")), max)?;
        Ok(View { png, bounds })
    };
    Ok(Drawn {
        views: bounds
            .into_iter()
            .enumerate()
            .map(view)
            .collect::<Result<_>>()?,
        moved_m: answer.moved_m.unwrap_or_default(),
        depth_m: answer.depth_m,
    })
}

fn nothing() -> AppError {
    AppError::new(ErrorCode::ToolFailed).with_detail("Blender가 결과를 만들지 않았습니다")
}

/// 만들었다고 한 파일을 읽는다.
fn take(path: &Path, max: u64) -> Result<Vec<u8>> {
    if fs::metadata(path).map_err(|_| nothing())?.len() > max {
        let name = path.file_name().unwrap_or_default();
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(name.display()));
    }
    Ok(fs::read(path)?)
}

/// 일을 시키고 답을 읽는다. 끝났다고 해도 답이 없으면 비어 있다.
fn ask(
    blender: &Blender,
    dir: &Path,
    job: &str,
    limit: Duration,
    cancel: &Cancel,
    tick: &dyn Fn(),
) -> Result<Answer> {
    if !blender.script.is_file() {
        return Err(AppError::new(ErrorCode::ToolMissing).with_detail(blender.script.display()));
    }
    fs::write(dir.join("job.json"), job)?;
    let result = dir.join("result.json");
    let _ = fs::remove_file(&result);
    let before = [
        "-b",
        "--factory-startup",
        "--disable-autoexec",
        "--offline-mode",
        "--python-exit-code",
        "1",
        "-P",
    ]
    .map(OsStr::new);
    let after = [blender.script.as_ref(), "--".as_ref(), "job.json".as_ref()];
    let ran = run(&Run {
        exe: &blender.exe,
        args: &[&before[..], &after].concat(),
        dir,
        limit,
        cancel,
        tick,
    });
    let answer = fs::read(result).ok();
    let answer: Answer = answer
        .and_then(|a| serde_json::from_slice(&a).ok())
        .unwrap_or_default();
    match (ran, &answer.error) {
        (Err(e), Some(why)) if e.code == ErrorCode::ToolFailed => Err(e.with_detail(why)),
        (Err(e), _) => Err(e),
        (Ok(_), _) => Ok(answer),
    }
}

/// 시험용 실행 파일을 Blender의 이름으로 `dir`에 놓는다.
#[cfg(any(test, feature = "mock"))]
pub fn fake(tool: &Path, dir: &Path) -> Blender {
    std::fs::create_dir_all(dir).expect("폴더");
    let [exe, script] = ["blender.exe", "run.py"].map(|n| dir.join(n));
    std::fs::copy(tool, &exe).expect("blender");
    std::fs::write(&script, "").expect("스크립트");
    Blender { exe, script }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{process::tests::fake as tool, tool::probe};
    use studio_core::{Clip, Direction, RenderClip, RenderLook, ToolKind};

    const MAX: u64 = 1 << 20;

    #[test]
    fn tc_m10_01_blender_gets_a_job_and_answers_with_a_result() {
        let dir = tempfile::tempdir().unwrap();
        let blender = fake(&tool(), &dir.path().join("bin"));
        let make = |text: &str, max| {
            fs::write(dir.path().join("in.obj"), text).unwrap();
            to_glb(
                &blender,
                dir.path(),
                "in.obj",
                max,
                &Cancel::default(),
                &|_| {},
            )
        };
        let made = make("v 0 0 0", MAX).unwrap();
        assert!(made.glb.starts_with(b"glTF"));
        assert_eq!((made.seen.triangles, made.seen.bones), (24, 2));

        let e = make("broken", MAX).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolFailed);
        assert_eq!(e.detail.as_deref(), Some("까닭"), "Blender가 적은 까닭");
        // 앞의 결과가 남아 있어도 이번 것으로 보지 않는다.
        let e = make("silent", MAX).unwrap_err();
        assert_eq!(
            e.code,
            ErrorCode::ToolFailed,
            "끝났다고 해도 결과가 없으면 실패다"
        );
        assert_eq!(make("", 10).unwrap_err().code, ErrorCode::LimitExceeded);

        fs::remove_file(&blender.script).unwrap();
        let gone = to_glb(
            &blender,
            dir.path(),
            "in.obj",
            MAX,
            &Cancel::default(),
            &|_| {},
        );
        assert!(gone.unwrap_err().detail.unwrap().contains("run.py"));
    }

    #[test]
    fn converting_tells_what_it_is_doing() {
        let dir = tempfile::tempdir().unwrap();
        let blender = fake(&tool(), &dir.path().join("bin"));
        fs::write(dir.path().join("in.obj"), "slow").unwrap();
        // 앞의 일이 남긴 소식은 알리지 않는다.
        fs::write(
            dir.path().join(PROGRESS),
            r#"{"step":"옛일","done":1,"total":2}"#,
        )
        .unwrap();
        let told = std::cell::RefCell::new(vec![]);
        let tell = |p: Progress| told.borrow_mut().push((p.step, p.done, p.total));
        let cancel = Cancel::default();
        to_glb(&blender, dir.path(), "in.obj", MAX, &cancel, &tell).unwrap();
        assert_eq!(told.into_inner(), [("모양 정리".to_owned(), 1, 3)]);
    }

    #[test]
    fn tc_m10_02_every_direction_comes_back_as_a_picture() {
        let dir = tempfile::tempdir().unwrap();
        let blender = fake(&tool(), &dir.path().join("bin"));
        let mut spec = views();
        let draw = |text: &str, spec: &ModelRender, max| {
            fs::write(dir.path().join("in.glb"), text).unwrap();
            let cancel = Cancel::default();
            render(&blender, dir.path(), "in.glb", spec, max, &cancel, &|_| {})
        };
        let made = draw("", &spec, MAX).unwrap().views;
        assert_eq!(made.len(), 2);
        assert!(made.iter().all(|v| v.png.starts_with(b"\x89PNG")));
        assert_ne!(made[0].png, made[1].png);
        let e = draw("silent", &spec, MAX).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolFailed);
        let e = draw("", &spec, 10).unwrap_err();
        assert_eq!(e.code, ErrorCode::LimitExceeded);

        // 동작은 방향마다 프레임 수만큼 나온다.
        let walk = Clip {
            name: "walk".into(),
            duration_ms: 1000,
        };
        spec.clip = Some(RenderClip::new(0, &walk, true, 3));
        let made = draw("", &spec, MAX).unwrap();
        assert_eq!((made.views.len(), made.moved_m), (6, [0.0, 1.3]));

        // 한 장이라도 모자라면 실패다.
        spec.directions.push(Direction::N);
        let e = draw("missing", &spec, MAX).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolFailed);
    }

    #[test]
    fn the_number_of_finished_pictures_is_told_while_drawing() {
        let dir = tempfile::tempdir().unwrap();
        let blender = fake(&tool(), &dir.path().join("bin"));
        fs::write(dir.path().join("in.glb"), "slow").unwrap();
        let told = std::cell::RefCell::new(vec![]);
        let tell = |n| told.borrow_mut().push(n);
        let cancel = Cancel::default();
        render(
            &blender,
            dir.path(),
            "in.glb",
            &views(),
            MAX,
            &cancel,
            &tell,
        )
        .unwrap();
        assert_eq!(told.into_inner(), [1, 2]);
    }

    #[test]
    fn every_net_comes_back_or_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let blender = fake(&tool(), &dir.path().join("bin"));
        let net: Net = (
            vec![[0.0; 3], [1.5, 0.0, 0.0], [0.0, 2.0, 0.0]],
            vec![[0, 1, 2]],
        );
        let weave = |goals: [u32; 2], max| {
            let work = tempfile::tempdir().unwrap();
            let nets = goals.map(|n| (net.clone(), n));
            retopo(
                &blender,
                work.path(),
                &nets,
                max,
                &Cancel::default(),
                &|_| {},
            )
        };
        let made = weave([400, 499], MAX).unwrap();
        assert_eq!(made, [Some(net.clone()), None]);
        assert_eq!(
            weave([400, 400], 10).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
    }

    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn a_real_blender_weaves_closed_and_open_shapes() {
        let blender = real();
        let grid = |n: u32, at: &dyn Fn(f32, f32) -> [f32; 3], round: bool| -> Net {
            let points =
                (0..=n).flat_map(|y| (0..=n).map(move |x| [x, y].map(|v| v as f32 / n as f32)));
            let i = |x: u32, y: u32| y * (n + 1) + if round { x % n } else { x };
            let faces = (0..n).flat_map(|y| (0..n).map(move |x| (x, y)));
            let faces = faces.flat_map(|(x, y)| {
                let [a, b, c, d] = [i(x, y), i(x + 1, y), i(x, y + 1), i(x + 1, y + 1)];
                [[a, b, c], [b, d, c]]
            });
            (points.map(|[x, y]| at(x, y)).collect(), faces.collect())
        };
        // 아주 작은 물결 천과, 양 끝이 열린 관.
        let cloth = grid(
            40,
            &|x, y| [x, (x * 9.0).sin() * 0.05, y].map(|v| v * 0.001),
            false,
        );
        let tube = |x: f32, y: f32| {
            let (sin, cos) = (x * std::f32::consts::TAU).sin_cos();
            [cos, y * 5.0, sin]
        };
        let tube = grid(40, &tube, true);
        let dir = tempfile::tempdir().unwrap();
        let nets = [(cloth, 800), (tube, 800)];
        let made = retopo(
            &blender,
            dir.path(),
            &nets,
            MAX,
            &Cancel::default(),
            &|_| {},
        )
        .unwrap();
        for (made, (was, goal)) in made.into_iter().zip(&nets) {
            let (points, faces) = made.unwrap();
            assert!(
                (goal / 2..goal * 2).contains(&(faces.len() as u32)),
                "{}",
                faces.len()
            );
            for k in [0, 2] {
                let ends = |all: &[[f32; 3]]| {
                    let each = || all.iter().map(|p| p[k]);
                    [
                        each().fold(f32::MAX, f32::min),
                        each().fold(f32::MIN, f32::max),
                    ]
                };
                let ([a, b], [low, high]) = (ends(&points), ends(&was.0));
                let near = (high - low) * 0.05;
                assert!(
                    (a - low).abs() < near && (b - high).abs() < near,
                    "{a} {b} {low} {high}"
                );
            }
        }
    }

    fn real() -> Blender {
        let exe = std::env::var_os("STUDIO_BLENDER").expect("STUDIO_BLENDER가 필요합니다");
        Blender {
            exe: exe.into(),
            script: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/blender/run.py"),
        }
    }

    fn views() -> ModelRender {
        ModelRender {
            directions: vec![Direction::S, Direction::E],
            elevation_deg: 0.0,
            pixels_per_meter: 8.0,
            width: 16,
            height: 16,
            anchor: [8.0, 14.0],
            supersample: 2,
            light: "top_left_soft".into(),
            engine: "eevee".into(),
            blender: None,
            clip: None,
            look: RenderLook::Color,
            depth_m: None,
        }
    }

    #[test]
    fn only_versions_that_were_tried_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let ok = fake(&tool(), &dir.path().join("bin"));
        assert_eq!(probe(ToolKind::Blender, &ok.exe).unwrap(), "5.2.6 LTS");
        let new = fake(&tool(), &dir.path().join("5.3"));
        let e = probe(ToolKind::Blender, &new.exe).unwrap_err();
        assert!(e.detail.unwrap().contains("5.2"));
    }

    /// 앱과 함께 나가는 스크립트를 실제 Blender로 실행한다. 실행: `STUDIO_BLENDER`에 blender.exe의 경로를
    /// 적고 `cargo test -p studio-adapters real_blender -- --ignored`.
    #[test]
    #[ignore = "Blender가 깔린 PC에서만 실행한다"]
    fn tc_m10_01_real_blender_refuses_what_is_not_on_the_list() {
        let blender = real();
        println!("{}", probe(ToolKind::Blender, &blender.exe).unwrap());
        let good = r#""schema":"asset-studio/blender-job@1","kind":"convert","input":"in/a.obj","output":"a.glb""#;
        let ask = |job: String| {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("in")).unwrap();
            fs::write(
                dir.path().join("in/a.obj"),
                "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3",
            )
            .unwrap();
            let done = super::ask(
                &blender,
                dir.path(),
                &job,
                super::LIMIT,
                &Cancel::default(),
                &|| {},
            );
            let done = done.map(|answer| assert_eq!(answer.seen.unwrap().triangles, 1));
            done.map_err(|e| e.detail.unwrap()).err()
        };
        assert_eq!(ask(format!("{{{good}}}")), None);
        for (job, why) in [
            (format!(r#"{{{good},"script":"x"}}"#), "script"),
            (good_with(good, "convert", "exec"), "모르는 일"),
            (good_with(good, "in/a.obj", "../a.obj"), "밖을"),
            (good_with(good, "a.glb", "C:/a.glb"), "밖을"),
            (good_with(good, "job@1", "job@2"), "모르는 job"),
        ] {
            let said = ask(job).expect("거부해야 한다");
            assert!(said.contains(why), "{said}");
        }
    }

    fn good_with(good: &str, from: &str, to: &str) -> String {
        format!("{{{}}}", good.replace(from, to))
    }
}
