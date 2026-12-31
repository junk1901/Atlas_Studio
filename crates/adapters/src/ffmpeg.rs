//! FFmpeg로 소리의 정보를 읽고 OGG(Vorbis)로 바꾼다. 영상에서는 그림을 꺼낸다.

use std::{
    ffi::{OsStr, OsString},
    fs,
    path::Path,
    time::Duration,
};

use serde::Deserialize;
use studio_core::{AppError, AudioInfo, Cancel, ErrorCode, Result, SoundEdit, VideoInfo};

use crate::process::{Run, run};

/// 우리가 판정한 형식을 FFmpeg의 이름으로 바꾼다. 내용을 보고 고르게 두면 재생 목록처럼 다른 파일을
/// 여는 형식으로 읽을 수 있다.
fn demuxer(format: &str) -> &str {
    match format {
        "m4a" | "mp4" => "mov",
        "webm" => "matroska",
        other => other,
    }
}

#[derive(Deserialize)]
struct Said {
    #[serde(default)]
    streams: Vec<Stream>,
    format: Option<Format>,
}

#[derive(Deserialize)]
struct Stream {
    codec_name: Option<String>,
    codec_tag_string: Option<String>,
    sample_rate: Option<String>,
    channels: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    color_space: Option<String>,
}

#[derive(Deserialize)]
struct Format {
    duration: Option<String>,
}

/// 파일 탓이면 파일 오류로 바꾼다. 프로그램을 다시 고르거나 다시 시도해도 달라지지 않는다.
fn blame(e: AppError) -> AppError {
    match e.detail {
        Some(said) if e.code == ErrorCode::ToolFailed && said.contains("Invalid data found") => {
            AppError::new(ErrorCode::FileTruncated).with_detail(said)
        }
        detail => AppError { detail, ..e },
    }
}

fn unsupported(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::FormatUnsupported).with_detail(why)
}

/// `ffmpeg` 옆에 있는 `ffprobe`에게 첫 소리나 영상의 정보와 파일의 길이(초)를 묻는다.
fn ask(
    ffmpeg: &Path,
    (file, format): (&Path, &str),
    (which, entries): (&str, &str),
    cancel: &Cancel,
) -> Result<(Option<Stream>, Option<f64>)> {
    let entries = format!("stream={entries}:format=duration");
    let mut input = OsString::from("file:");
    input.push(file);
    let args = [
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-select_streams",
        which,
        "-show_entries",
        &entries,
        "-of",
        "json",
        "-f",
        demuxer(format),
        "-i",
    ];
    let args: Vec<_> = args
        .iter()
        .map(OsStr::new)
        .chain([input.as_os_str()])
        .collect();
    let said = run(&Run {
        exe: &ffmpeg.with_file_name("ffprobe.exe"),
        args: &args,
        dir: &std::env::temp_dir(),
        limit: Duration::from_secs(60),
        cancel,
        tick: &|| {},
    })
    .map_err(blame)?;
    let said: Said = serde_json::from_str(&said)?;
    let seconds = said.format.and_then(|f| f.duration?.parse::<f64>().ok());
    Ok((
        said.streams.into_iter().next(),
        seconds.filter(|s| *s > 0.0),
    ))
}

/// 길이, 채널 수, 표본율을 읽는다.
pub fn probe(ffmpeg: &Path, file: &Path, format: &str, cancel: &Cancel) -> Result<AudioInfo> {
    let entries = "codec_name,codec_tag_string,sample_rate,channels";
    let (stream, seconds) = ask(ffmpeg, (file, format), ("a:0", entries), cancel)?;
    let stream = stream.ok_or_else(|| unsupported("소리가 들어 있지 않습니다"))?;
    if stream.codec_tag_string.as_deref() == Some("drms") {
        return Err(unsupported(
            "DRM으로 잠겨 있어 다른 프로그램이 읽을 수 없습니다",
        ));
    }
    if format == "ogg" && stream.codec_name.as_deref() != Some("vorbis") {
        return Err(unsupported("Vorbis가 아닙니다"));
    }
    let rate = stream.sample_rate.as_ref().and_then(|r| r.parse().ok());
    match (seconds, stream.channels, rate) {
        (Some(seconds), Some(channels @ 1..), Some(sample_rate @ 1..)) => Ok(AudioInfo {
            duration_ms: (seconds * 1000.0).round() as u32,
            channels,
            sample_rate,
        }),
        _ => Err(unsupported("길이나 채널 수, 표본율을 알 수 없습니다")),
    }
}

/// 영상의 길이와 크기, 1초의 장수를 읽는다.
pub fn probe_video(ffmpeg: &Path, file: &Path, format: &str, cancel: &Cancel) -> Result<VideoInfo> {
    let (stream, seconds) = ask(
        ffmpeg,
        (file, format),
        ("v:0", "width,height,avg_frame_rate,color_space"),
        cancel,
    )?;
    let stream = stream.ok_or_else(|| unsupported("영상이 들어 있지 않습니다"))?;
    let fps = stream.avg_frame_rate.and_then(|r| {
        let (up, down) = r.split_once('/')?;
        Some(up.parse::<f64>().ok()? / down.parse::<f64>().ok()?)
    });
    match (seconds, stream.width, stream.height, fps) {
        (Some(seconds), Some(width @ 1..), Some(height @ 1..), Some(fps))
            if fps.is_finite() && fps > 0.0 =>
        {
            Ok(VideoInfo {
                duration_ms: (seconds * 1000.0).round() as u32,
                width,
                height,
                fps,
                color: stream.color_space.filter(|c| c != "unknown"),
            })
        }
        _ => Err(unsupported("영상의 길이나 크기를 알 수 없습니다")),
    }
}

/// 영상에서 꺼낼 그림.
pub struct Pictures<'a> {
    /// 1초에 꺼낼 장수. 아래의 차례는 이 간격으로 센다.
    pub fps: f64,
    /// 긴 변을 이보다 크지 않게 줄인다.
    pub side: Option<u32>,
    /// 꺼낼 차례. 작은 것부터 적는다. 비어 있으면 모두 꺼낸다.
    pub only: &'a [u32],
}

/// 색이 세 바이트인 그림 하나.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// `dir`에 잠깐 쓴 뒤 읽는다. 같은 입력과 같은 FFmpeg로는 언제나 같은 그림이 나온다.
pub fn pictures(
    ffmpeg: &Path,
    (file, format): (&Path, &str),
    info: &VideoInfo,
    want: &Pictures<'_>,
    dir: &Path,
    cancel: &Cancel,
) -> Result<Vec<Picture>> {
    let mut input = OsString::from("file:");
    input.push(file);
    let mut filter = format!("fps={:.6}", want.fps);
    if !want.only.is_empty() {
        let each: Vec<_> = want.only.iter().map(|i| format!("eq(n,{i})")).collect();
        filter += &format!(",select='{}'", each.join("+"));
    }
    let size = match want.side {
        Some(side) => format!(
            "w='min(iw,{side})':h='min(ih,{side})':force_original_aspect_ratio=decrease:flags=area"
        ),
        None => "flags=accurate_rnd+full_chroma_int".into(),
    };
    filter += &format!(",scale={size}");
    // 색의 규격이 적히지 않은 HD 영상은 재생기처럼 BT.709로 읽는다. FFmpeg는 언제나 BT.601로 읽는다.
    if info.color.is_none() && info.width.max(info.height) >= 1280 {
        filter += ":in_color_matrix=bt709";
    }
    let args = [
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        demuxer(format),
        "-i",
    ]
    .map(OsStr::new);
    let rest = [
        "-map",
        "0:v:0",
        "-vf",
        &filter,
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgb24",
        "-c:v",
        "ppm",
        "-f",
        "image2pipe",
        "-y",
        "frames.ppm",
    ]
    .map(OsStr::new);
    let args: Vec<_> = args
        .into_iter()
        .chain([input.as_os_str()])
        .chain(rest)
        .collect();
    run(&Run {
        exe: ffmpeg,
        args: &args,
        dir,
        limit: Duration::from_secs(600),
        cancel,
        tick: &|| {},
    })
    .map_err(blame)?;
    let bytes = fs::read(dir.join("frames.ppm"))?;
    split(&bytes).ok_or_else(|| {
        AppError::new(ErrorCode::ToolFailed).with_detail("FFmpeg가 만든 그림을 읽을 수 없습니다")
    })
}

/// 이어 붙은 PPM(P6)을 나눈다.
fn split(mut bytes: &[u8]) -> Option<Vec<Picture>> {
    let mut all = vec![];
    while !bytes.is_empty() {
        let mut words = bytes.splitn(5, |b| b.is_ascii_whitespace());
        let mut word = || std::str::from_utf8(words.next()?).ok();
        if word()? != "P6" {
            return None;
        }
        let (width, height) = (word()?.parse::<u32>().ok()?, word()?.parse::<u32>().ok()?);
        if word()? != "255" {
            return None;
        }
        let body = words.next()?;
        let len = width as usize * height as usize * 3;
        all.push(Picture {
            width,
            height,
            rgb: body.get(..len)?.to_vec(),
        });
        bytes = &body[len..];
    }
    (!all.is_empty()).then_some(all)
}

/// 맞출 수 있는 크기(LUFS).
const LOUDNESS: std::ops::RangeInclusive<i32> = -40..=-5;
/// 이보다 크면 재생할 때 소리가 찢어진다(dBTP).
const PEAK: f64 = -1.0;
/// 이보다 작으면 소리가 없는 것이다(LUFS).
pub const SILENT: f64 = -69.0;

/// 고친 뒤의 길이(ms)와, 그렇게 고치는 필터.
struct Plan {
    length_ms: u32,
    filter: String,
}

/// 할 수 없는 것을 시키면 까닭을 알린다. 표본을 세어 자르므로 이음매가 어긋나지 않는다.
fn plan(edit: &SoundEdit, info: &AudioInfo) -> Result<Plan> {
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    let samples = |ms: u32| u64::from(ms) * u64::from(info.sample_rate) / 1000;
    let end = edit.end_ms.unwrap_or(info.duration_ms);
    if edit.start_ms >= end || end > info.duration_ms {
        return bad("끝은 시작보다 뒤이고 소리의 길이 안이어야 합니다");
    }
    let length = end - edit.start_ms;
    if edit.fade_in_ms.saturating_add(edit.fade_out_ms) > length {
        return bad("서서히 커지고 작아지는 시간이 소리보다 깁니다");
    }
    if edit.loudness.is_some_and(|l| !LOUDNESS.contains(&l)) {
        return bad("맞출 수 있는 크기는 -40부터 -5 LUFS까지입니다");
    }
    let mut filter = format!("[0:a:0]atrim=start_sample={}", samples(edit.start_ms));
    // 파일에 적힌 길이는 실제와 조금 다를 수 있다. 끝을 고르지 않았으면 있는 만큼 다 쓴다.
    if edit.end_ms.is_some() {
        filter += &format!(":end_sample={}", samples(end));
    }
    filter += ",asetpts=PTS-STARTPTS,aformat=sample_fmts=fltp";
    if edit.fade_in_ms > 0 {
        filter += &format!(",afade=t=in:ns={}", samples(edit.fade_in_ms));
    }
    if edit.fade_out_ms > 0 {
        let (from, long) = (
            samples(length - edit.fade_out_ms),
            samples(edit.fade_out_ms),
        );
        filter += &format!(",afade=t=out:ss={from}:ns={long}");
    }
    let Some(over) = edit.loop_ms else {
        return Ok(Plan {
            length_ms: length,
            filter,
        });
    };
    if edit.fade_in_ms + edit.fade_out_ms > 0 {
        return bad("반복할 소리는 서서히 커지거나 작아지게 할 수 없습니다");
    }
    if samples(over) == 0 || over > length / 2 {
        return bad("겹치는 시간은 소리의 절반보다 짧아야 합니다");
    }
    // 끝부분을 떼어 처음에 겹친다. 그러면 새 끝에서 새 처음으로 원래 소리가 그대로 이어진다.
    let (rest, over_samples) = (samples(length - over), samples(over));
    filter += &format!(
        ",asplit[a][b];[a]atrim=start_sample={rest},asetpts=PTS-STARTPTS,afade=t=out:ns={over_samples}[tail];\
         [b]atrim=end_sample={rest},afade=t=in:ns={over_samples}[head];\
         [head][tail]amix=inputs=2:normalize=0:duration=first"
    );
    Ok(Plan {
        length_ms: length - over,
        filter,
    })
}

/// 이 소리에 할 수 있는 것인지 미리 본다.
pub fn check(edit: &SoundEdit, info: &AudioInfo) -> Result<()> {
    plan(edit, info).map(drop)
}

/// 크기가 `now`이고 가장 큰 곳이 `peak`인 소리를 `want`로 맞출 때 키울 정도(dB). 찢어지기 직전까지만 키운다.
fn gain(want: i32, now: f64, peak: f64) -> f64 {
    let room = PEAK - 20.0 * peak.max(1e-9).log10();
    match now < SILENT {
        true => 0.0,
        false => (f64::from(want) - now).min(room),
    }
}

/// FFmpeg가 적은 마지막 값.
fn last(said: &str, key: &str) -> Option<f64> {
    said.lines()
        .rev()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
}

/// `file`을 OGG로 바꾼다. `dir`에 원본의 사본과 결과를 쓴다. 채널 수와 표본율은 원본을 따르고, 표지
/// 그림은 버린다. 같은 입력과 같은 FFmpeg로는 언제나 같은 파일이 나온다.
pub fn to_ogg(
    ffmpeg: &Path,
    file: &[u8],
    format: &str,
    (quality, edit): (u8, &SoundEdit),
    dir: &Path,
    max: u64,
    cancel: &Cancel,
) -> Result<Ogg> {
    let [input, output] = ["in", "out.ogg"].map(|n| dir.join(n));
    fs::write(&input, file)?;
    let from = probe(ffmpeg, &input, format, cancel)?;
    let head = [
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        demuxer(format),
        "-i",
        "in",
    ];
    let go = |rest: &[&str]| {
        let args: Vec<_> = head.iter().chain(rest).map(OsStr::new).collect();
        let run = run(&Run {
            exe: ffmpeg,
            args: &args,
            dir,
            limit: Duration::from_secs(600),
            cancel,
            tick: &|| {},
        });
        run.map_err(blame)
    };
    let failed = |why: String| AppError::new(ErrorCode::ToolFailed).with_detail(why);
    let Plan {
        length_ms,
        mut filter,
    } = plan(edit, &from)?;
    let mut loudness = None;
    if let Some(want) = edit.loudness {
        // 크기는 0.4초씩 재므로 짧은 소리에는 조용한 뒤를 붙여 잰다.
        let measure = format!(
            "{filter},apad=whole_dur=0.5,ebur128=peak=true:metadata=1,ametadata=mode=print:file=loud.txt[out]"
        );
        go(&[
            "-filter_complex",
            &measure,
            "-map",
            "[out]",
            "-f",
            "null",
            "-",
        ])?;
        let said = fs::read_to_string(dir.join("loud.txt")).unwrap_or_default();
        let read =
            |key| last(&said, key).ok_or_else(|| failed("소리의 크기를 재지 못했습니다".into()));
        let now = read("lavfi.r128.I")?;
        let more = gain(want, now, read("lavfi.r128.true_peak")?);
        filter += &format!(",volume={more:.3}dB");
        loudness = Some(now + more);
    }
    filter += "[out]";
    // 고친 것이 없으면 거치지 않는다. 전에 바꾼 것과 바이트까지 같다.
    let source = match *edit == SoundEdit::default() {
        true => vec!["-map", "0:a:0"],
        false => vec!["-filter_complex", &filter, "-map", "[out]"],
    };
    // 1초쯤인 한 쪽에 다 담기면 FFmpeg로 읽는 재생기가 끝의 128표본을 흘린다. 짧은 소리는 잘게 나눈다.
    let page = if length_ms < 2000 { "1" } else { "1000000" };
    let quality = quality.to_string();
    let make = [
        "-c:a",
        "libvorbis",
        "-q:a",
        &quality,
        "-fflags",
        "+bitexact",
        "-flags:a",
        "+bitexact",
        "-f",
        "ogg",
        "-page_duration",
        page,
        "-y",
        "out.ogg",
    ];
    go(&[&source[..], &make].concat())?;
    let size = fs::metadata(&output).map(|m| m.len());
    if size.map_err(|_| failed("FFmpeg가 OGG를 만들지 않았습니다".into()))? > max {
        return Err(AppError::new(ErrorCode::LimitExceeded).with_detail("out.ogg"));
    }
    let to = probe(ffmpeg, &output, "ogg", cancel)?;
    if (to.channels, to.sample_rate) != (from.channels, from.sample_rate) {
        return Err(failed(format!(
            "채널 수나 표본율이 달라졌습니다: {}채널 {}Hz → {}채널 {}Hz",
            from.channels, from.sample_rate, to.channels, to.sample_rate
        )));
    }
    Ok(Ogg {
        bytes: fs::read(output)?,
        from,
        to,
        length_ms,
        loudness,
    })
}

/// 만든 파일과, 원본과 결과에 적힌 정보.
#[derive(Debug)]
pub struct Ogg {
    pub bytes: Vec<u8>,
    pub from: AudioInfo,
    pub to: AudioInfo,
    /// 고친 뒤에 되어야 하는 길이.
    pub length_ms: u32,
    /// 크기를 맞추었으면 맞춘 뒤의 크기(LUFS). 찢어지지 않게 하느라 바란 것보다 작을 수 있다.
    pub loudness: Option<f64>,
}

/// 시험용 실행 파일을 FFmpeg의 이름으로 `dir`에 놓는다.
#[cfg(any(test, feature = "mock"))]
pub fn fake(tool: &Path, dir: &Path) -> std::path::PathBuf {
    std::fs::create_dir_all(dir).expect("폴더");
    let [ffmpeg, ffprobe] = ["ffmpeg.exe", "ffprobe.exe"].map(|n| dir.join(n));
    std::fs::copy(tool, &ffmpeg).expect("ffmpeg");
    std::fs::copy(tool, ffprobe).expect("ffprobe");
    ffmpeg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::tests::fake as tool;
    use std::fs;
    use studio_core::{ErrorCode, ToolKind};

    const MAX: u64 = 1 << 20;
    const KEEP: SoundEdit = SoundEdit {
        start_ms: 0,
        end_ms: None,
        fade_in_ms: 0,
        fade_out_ms: 0,
        loudness: None,
        loop_ms: None,
    };

    fn info(duration_ms: u32, channels: u32, sample_rate: u32) -> AudioInfo {
        AudioInfo {
            duration_ms,
            channels,
            sample_rate,
        }
    }

    #[test]
    fn tc_m16_03_reads_what_the_file_says_or_why_it_cannot() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake(&tool(), &dir.path().join("bin"));
        let file = dir.path().join("0");
        let read = |bytes: &[u8]| {
            fs::write(&file, bytes).unwrap();
            probe(&exe, &file, "wav", &Cancel::default())
        };
        assert_eq!(read(b"RIFF").unwrap(), info(500, 1, 22_050));
        assert_eq!(
            read(b"broken").unwrap_err().code,
            ErrorCode::FileTruncated,
            "프로그램 탓이 아니다"
        );
        let locked = read(b"drms").unwrap_err();
        assert_eq!(locked.code, ErrorCode::FormatUnsupported);
        assert!(locked.detail.unwrap().contains("DRM"));
    }

    #[test]
    fn tc_m16_04_makes_ogg_and_reports_both_lengths() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake(&tool(), &dir.path().join("bin"));
        let make = |bytes: &[u8], max| {
            to_ogg(
                &exe,
                bytes,
                "wav",
                (5, &KEEP),
                dir.path(),
                max,
                &Cancel::default(),
            )
        };
        let made = make(b"RIFF", MAX).unwrap();
        assert!(made.bytes.starts_with(b"OggS"));
        assert_eq!(
            (made.from, made.to),
            (info(500, 1, 22_050), info(500, 1, 22_050))
        );
        assert_eq!(make(b"RIFF cut", MAX).unwrap().to.duration_ms, 300);
        assert_eq!(
            make(b"RIFF", 10).unwrap_err().code,
            ErrorCode::LimitExceeded
        );
    }

    #[test]
    fn tc_m16_02_only_possible_edits_are_accepted() {
        let info = info(1000, 1, 44_100);
        let length = |edit: SoundEdit| plan(&edit, &info).map(|p| p.length_ms).map_err(|e| e.code);
        let bad = Err(ErrorCode::InvalidInput);
        let part = |start_ms, end_ms| SoundEdit {
            start_ms,
            end_ms,
            ..KEEP
        };
        assert_eq!(length(KEEP), Ok(1000));
        assert_eq!(length(part(200, Some(700))), Ok(500));
        for wrong in [part(700, Some(700)), part(0, Some(1001)), part(1000, None)] {
            assert_eq!(length(wrong), bad);
        }
        let fade = |fade_in_ms, fade_out_ms| SoundEdit {
            fade_in_ms,
            fade_out_ms,
            ..part(500, None)
        };
        assert_eq!(length(fade(250, 250)), Ok(500));
        assert_eq!(length(fade(250, 251)), bad);
        assert_eq!(length(fade(u32::MAX, 1)), bad);
        let looped = |ms, edit| SoundEdit {
            loop_ms: Some(ms),
            ..edit
        };
        assert_eq!(length(looped(100, KEEP)), Ok(900), "겹친 만큼 짧아진다");
        assert_eq!(length(looped(501, KEEP)), bad);
        assert_eq!(length(looped(0, KEEP)), bad);
        assert_eq!(length(looped(10, fade(1, 0))), bad);
        let loud = |l| SoundEdit {
            loudness: Some(l),
            ..KEEP
        };
        assert_eq!((length(loud(-18)), length(loud(0))), (Ok(1000), bad));
    }

    #[test]
    fn tc_m16_02_loudness_stops_before_it_breaks_up() {
        // 가장 큰 곳이 절반(-6dB)이면 5dB까지만 키울 수 있다.
        assert_eq!(gain(-18, -20.0, 0.5), 2.0);
        assert!((gain(-10, -20.0, 0.5) - 5.02).abs() < 0.01);
        assert_eq!(gain(-24, -20.0, 1.0), -4.0);
        assert_eq!(gain(-18, -70.0, 0.0), 0.0, "아무 소리도 없다");

        let dir = tempfile::tempdir().unwrap();
        let exe = fake(&tool(), &dir.path().join("bin"));
        let made = |want| {
            let edit = SoundEdit {
                loudness: Some(want),
                ..KEEP
            };
            let none = Cancel::default();
            to_ogg(&exe, b"RIFF", "wav", (5, &edit), dir.path(), MAX, &none).unwrap()
        };
        assert_eq!(made(-18).loudness, Some(-18.0));
        assert!((made(-10).loudness.unwrap() + 14.98).abs() < 0.01);
    }

    /// 만든 소리를 풀어 표본을 읽고, 크기(LUFS)를 다시 잰다.
    fn hear(exe: &Path, ogg: &[u8]) -> (Vec<f32>, f64) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.ogg"), ogg).unwrap();
        let ran = std::process::Command::new(exe)
            .current_dir(dir.path())
            .args(["-v", "info", "-i", "a.ogg", "-f", "f32le", "a.raw"])
            .args(["-af", "apad=whole_dur=0.5,ebur128", "-f", "null", "-"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        let at = said.rfind("I:").expect("크기");
        let loud = said[at + 2..].split_whitespace().next().unwrap().parse();
        let raw = fs::read(dir.path().join("a.raw")).unwrap();
        let samples = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b));
        (samples.collect(), loud.unwrap())
    }

    /// 실제 FFmpeg로 고친 소리를 다시 재 본다. 실행: `STUDIO_FFMPEG`에 ffmpeg.exe의 경로를 적고
    /// `cargo test -p studio-adapters real_ffmpeg -- --ignored`.
    #[test]
    #[ignore = "FFmpeg가 깔린 PC에서만 실행한다"]
    fn tc_m16_02_real_ffmpeg_edits_as_asked() {
        let exe = std::env::var_os("STUDIO_FFMPEG").expect("STUDIO_FFMPEG이 필요합니다");
        let exe = Path::new(&exe);
        const RATE: usize = 44_100;
        // 2초짜리 사인파. 앞의 1초는 작고 뒤는 크다. 진동수가 딱 떨어지지 않아 그대로 이으면 튄다.
        let wave = |i: usize| {
            let size = if i < RATE { 0.05 } else { 0.2 };
            size * (i as f64 / RATE as f64 * 313.7 * std::f64::consts::TAU).sin()
        };
        let sound = |count: usize| {
            let data: Vec<u8> = (0..count)
                .flat_map(|i| ((wave(i) * 32767.0) as i16).to_le_bytes())
                .collect();
            let head = |v: &[u32]| v.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
            let len = data.len() as u32;
            let format = head(&[16, 0x0001_0001, RATE as u32, RATE as u32 * 2, 0x0010_0002]);
            [
                &b"RIFF"[..],
                &head(&[36 + len]),
                b"WAVEfmt ",
                &format,
                b"data",
                &head(&[len]),
                &data,
            ]
            .concat()
        };
        let long = sound(RATE * 2);
        let make = |bytes: &[u8], edit: SoundEdit| {
            let dir = tempfile::tempdir().unwrap();
            let none = Cancel::default();
            let made = to_ogg(exe, bytes, "wav", (8, &edit), dir.path(), MAX, &none).unwrap();
            assert!(
                made.to.duration_ms.abs_diff(made.length_ms) <= 1,
                "{edit:?}"
            );
            let (samples, loud) = hear(exe, &made.bytes);
            (samples, loud, made)
        };
        let near = |a: f64, b: f64, slack: f64| assert!((a - b).abs() < slack, "{a} != {b}");
        let size = |s: &[f32]| s.iter().fold(0f32, |m, v| m.max(v.abs()));

        // 자른 곳이 원본의 그 자리다.
        let part = SoundEdit {
            start_ms: 1200,
            end_ms: Some(1700),
            ..KEEP
        };
        let (s, ..) = make(&long, part.clone());
        assert_eq!(s.len(), RATE / 2);
        let from = RATE * 12 / 10;
        for i in (500..s.len() - 500).step_by(97) {
            near(s[i].into(), wave(from + i), 0.02);
        }
        // 처음과 끝이 서서히 커지고 작아진다.
        let (s, ..) = make(
            &long,
            SoundEdit {
                fade_in_ms: 100,
                fade_out_ms: 200,
                ..part.clone()
            },
        );
        assert!(size(&s[..200]) < 0.02 && size(&s[s.len() - 200..]) < 0.02);
        near(size(&s[2000..2400]).into(), 0.1, 0.02);
        near(size(&s[8000..12_000]).into(), 0.2, 0.02);

        // 크기를 맞춘다. 아주 짧은 소리도 된다.
        let loud = |want| SoundEdit {
            loudness: Some(want),
            ..KEEP
        };
        for bytes in [&long, &sound(RATE / 10)] {
            for want in [-30, -24, -18] {
                let (_, now, made) = make(bytes, loud(want));
                near(now, want.into(), 0.5);
                near(made.loudness.unwrap(), want.into(), 0.01);
            }
        }
        // 찢어지지 않는 데까지만 키운다.
        let (s, now, made) = make(&long, loud(-5));
        assert!(now < -5.5 && size(&s) < 1.0, "{now}");
        near(made.loudness.unwrap(), now, 0.5);

        // 반복하면 끝에서 처음으로 넘어갈 때 튀지 않는다.
        let jump = |s: &[f32]| (s[0] - s[s.len() - 1]).abs();
        let cut = SoundEdit {
            start_ms: 1000,
            end_ms: Some(1903),
            ..KEEP
        };
        let step = 0.2 * 313.7 * std::f32::consts::TAU / RATE as f32;
        assert!(
            jump(&make(&long, cut.clone()).0) > step * 4.0,
            "그대로면 튄다"
        );
        for over in [10, 300] {
            let looped = SoundEdit {
                loop_ms: Some(over),
                loudness: Some(-20),
                ..cut.clone()
            };
            let (s, now, _) = make(&long, looped);
            assert_eq!(s.len(), (903 - over as usize) * RATE / 1000);
            let step = step * size(&s) / 0.2;
            assert!(jump(&s) < step * 1.5, "{over}: {} > {step}", jump(&s));
            near(now, -20.0, 0.5);
        }
        assert_eq!(make(&long, part.clone()).2.bytes, make(&long, part).2.bytes);
    }

    /// 실제 FFmpeg로 여러 형식을 바꾼다. 실행: `STUDIO_FFMPEG`에 ffmpeg.exe의 경로를 적고
    /// `cargo test -p studio-adapters real_ffmpeg -- --ignored`.
    #[test]
    #[ignore = "FFmpeg가 깔린 PC에서만 실행한다"]
    fn real_ffmpeg_converts_every_format() {
        let exe = std::env::var_os("STUDIO_FFMPEG").expect("STUDIO_FFMPEG이 필요합니다");
        let exe = Path::new(&exe);
        println!("{}", crate::tool::probe(ToolKind::Ffmpeg, exe).unwrap());
        for (name, format, said) in [
            ("tone.wav", "wav", info(500, 1, 22_050)),
            ("tone.mp3", "mp3", info(1200, 2, 44_100)),
            ("tone.m4a", "m4a", info(1200, 2, 48_000)),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = Path::new("../../tests/fixtures/audio").join(name);
            let path = fs::canonicalize(path).unwrap();
            let bytes = fs::read(&path).unwrap();
            let none = Cancel::default();
            assert_eq!(probe(exe, &path, format, &none).unwrap(), said, "{name}");
            let make = |quality| {
                to_ogg(
                    exe,
                    &bytes,
                    format,
                    (quality, &KEEP),
                    dir.path(),
                    MAX,
                    &none,
                )
                .unwrap()
            };
            let made = make(5);
            assert_eq!(made.from, said, "{name}");
            assert_eq!(
                (made.to.channels, made.to.sample_rate),
                (said.channels, said.sample_rate),
                "{name}"
            );
            assert!(
                made.to.duration_ms.abs_diff(said.duration_ms) < 100,
                "{name}"
            );
            assert_eq!(made.bytes, make(5).bytes, "{name}: 다시 만들어도 같다");
            assert!(make(9).bytes.len() > make(0).bytes.len(), "{name}");
            // 뒤가 잘린 MP3는 길이가 달라지고, 나머지는 읽지 못한다.
            let cut = &bytes[..bytes.len() / 2];
            let cut = to_ogg(exe, cut, format, (5, &KEEP), dir.path(), MAX, &none);
            match format {
                "m4a" => assert_eq!(cut.unwrap_err().code, ErrorCode::FileTruncated),
                "mp3" => assert!(cut.unwrap().to.duration_ms < 900),
                _ => assert!(cut.unwrap().to.duration_ms < 400),
            }
        }
    }
}
