//! 폴더를 Windows 휴지통으로 보낸다.
//!
//! Windows는 휴지통이 없거나 용량이 모자라면 묻지 않고 완전히 지운다. 그래서 그 드라이브의 휴지통 설정을 먼저 읽어,
//! 확실히 들어갈 때만 보낸다.

use std::{ffi::OsStr, path::Path, time::Duration};

use studio_core::{AppError, Cancel, ErrorCode, Result};

use crate::process::{Run, run};

/// 일하는 폴더 안의 `NAME`을 보낸다. USB나 네트워크 폴더에는 휴지통 설정이 없어 여기서 멈춘다.
const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
$path = Join-Path (Get-Location).ProviderPath 'NAME'
$volume = (mountvol ([IO.Path]::GetPathRoot($path)) /L).Trim()
if ($volume -notmatch '\{[0-9a-f-]+\}') { exit 3 }
$bin = Get-ItemProperty ('HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\' + $Matches[0])
$size = (Get-ChildItem -LiteralPath $path -Recurse -File -Force | Measure-Object Length -Sum).Sum
if ($bin.NukeOnDelete -ne 0 -or $size -ge $bin.MaxCapacity * 1MB) { exit 3 }
Add-Type -AssemblyName Microsoft.VisualBasic
[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($path, 'OnlyErrorDialogs', 'SendToRecycleBin')
";

/// 휴지통에 넣지 못하면 폴더를 그대로 두고 오류를 돌려준다.
pub fn folder(path: &Path) -> Result<()> {
    let bad =
        || AppError::new(ErrorCode::InvalidInput).with_detail("휴지통으로 보낼 수 없는 경로입니다");
    let (Some(parent), Some(name)) = (path.parent(), path.file_name().and_then(OsStr::to_str))
    else {
        return Err(bad());
    };
    let system = std::env::var_os("SystemRoot").ok_or_else(bad)?;
    let exe = Path::new(&system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script = SCRIPT.replace("NAME", &name.replace('\'', "''"));
    run(&Run {
        exe: &exe,
        args: &["-NoProfile", "-NonInteractive", "-Command", &script].map(OsStr::new),
        dir: parent,
        limit: Duration::from_secs(600),
        cancel: &Cancel::default(),
        tick: &|| {},
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "이 PC의 휴지통에 작은 폴더 하나를 넣는다"]
    fn real_recycle_bin_takes_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let made = dir.path().join("ATLAS STUDIO '시험' 2026");
        std::fs::create_dir_all(made.join("속")).unwrap();
        std::fs::write(made.join("속/가.txt"), "시험").unwrap();
        folder(&made).unwrap();
        assert!(!made.exists());
    }

    #[test]
    fn a_folder_without_a_recycle_bin_is_left_alone() {
        // 네트워크 경로로 부르면 같은 폴더라도 휴지통이 없다. 관리 공유가 꺼진 PC에서도 폴더는 남아야 한다.
        let dir = tempfile::tempdir().unwrap();
        let made = dir.path().join("남을 것");
        std::fs::create_dir(&made).unwrap();
        let shared = format!(
            r"\\localhost\{}",
            made.display().to_string().replacen(':', "$", 1)
        );
        assert!(folder(Path::new(&shared)).is_err());
        assert!(made.exists());
    }
}
