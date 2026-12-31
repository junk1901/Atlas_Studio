//! Effekseer로 이펙트 파일 열기. 화면이 있는 프로그램이라 끝나기를 기다리지 않는다.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use studio_core::{AppError, ErrorCode, Result};

use crate::process::check_exe;

/// `Tool\Effekseer.exe`는 옆의 진짜 프로그램을 띄우기만 한다. 한글이 아닌 글자가 든 경로를 망가뜨리므로
/// 진짜 프로그램을 바로 부른다.
fn program(exe: &Path) -> PathBuf {
    exe.with_file_name("bin").join("Effekseer.exe")
}

/// 실행하면 창이 뜨므로, 실행하지 않고 파일에 적힌 버전을 읽는다.
pub fn version(exe: &Path) -> Result<String> {
    check_exe(exe)?;
    let bytes = fs::read(exe)?;
    let real = program(exe).is_file() && value(&bytes, "ProductName") == "Effekseer";
    let version = value(&bytes, "ProductVersion");
    if !real || version.is_empty() {
        return Err(AppError::new(ErrorCode::ToolFailed).with_detail(format!(
            "Effekseer가 아닙니다: {}. 압축을 푼 폴더의 Tool 안에 있는 Effekseer.exe를 골라 주세요",
            exe.display()
        )));
    }
    Ok(version)
}

/// 실행 파일의 정보에서 `key` 다음에 적힌 값.
fn value(bytes: &[u8], key: &str) -> String {
    let wide = |s: &str| {
        s.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let key = wide(&format!("{key}\0"));
    let Some(at) = bytes.windows(key.len()).position(|w| w == key) else {
        return String::new();
    };
    // 값은 4바이트 자리에 맞추므로 사이에 0이 더 있을 수 있다.
    let units = bytes[at + key.len()..].as_chunks().0.iter();
    let units = units.map(|c| u16::from_le_bytes(*c));
    let text = units.skip_while(|u| *u == 0).take_while(|u| *u != 0);
    String::from_utf16_lossy(&text.take(40).collect::<Vec<_>>())
}

/// 창을 띄우고 바로 돌아온다. 이 앱을 꺼도 고치던 창은 남는다.
pub fn open(exe: &Path, file: &Path) -> Result<()> {
    version(exe)?;
    Command::new(program(exe))
        .arg(file)
        .current_dir(exe.parent().unwrap_or(exe))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            AppError::new(ErrorCode::ToolFailed).with_detail(format!("{}: {e}", exe.display()))
        })?;
    Ok(())
}

/// 시험용. `dir`에 Effekseer처럼 생긴 폴더를 만들고 고를 파일을 돌려준다.
#[cfg(any(test, feature = "mock"))]
pub fn fake(tool: &Path, dir: &Path) -> PathBuf {
    let exe = dir.join("Effekseer.exe");
    fs::create_dir_all(dir.join("bin")).expect("폴더");
    let info = "ProductName\0\0Effekseer\0\0ProductVersion\x001.80.8\0";
    let info: Vec<_> = info.encode_utf16().flat_map(u16::to_le_bytes).collect();
    fs::write(&exe, [b"MZ".to_vec(), info].concat()).expect("실행 파일");
    fs::copy(tool, program(&exe)).expect("실행 파일");
    exe
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc_m15_02_the_version_is_read_without_opening_a_window() {
        let dir = tempfile::tempdir().unwrap();
        let tool = crate::process::tests::fake();
        let exe = fake(&tool, dir.path());
        assert_eq!(version(&exe).unwrap(), "1.80.8");
        // 안쪽의 것을 골랐으면 바깥 것을 고르라고 알린다.
        let e = version(&program(&exe)).unwrap_err();
        assert!(e.detail.unwrap().contains("Tool"));
        fs::remove_file(program(&exe)).unwrap();
        assert_eq!(version(&exe).unwrap_err().code, ErrorCode::ToolFailed);
    }
}
