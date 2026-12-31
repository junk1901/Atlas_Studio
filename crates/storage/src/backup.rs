//! 라이브러리를 다른 폴더에 백업하고, 백업에서 새 라이브러리를 만든다.
//!
//! 백업 폴더에는 때마다 하나씩 `catalogs/<시각>.db`가 생기고, 파일은 `blobs/`에 함께 쌓인다. 파일의 이름이 내용의
//! 해시라 두 번째부터는 새로 생긴 것만 복사한다. 목록은 파일을 다 복사한 뒤에 제 이름을 얻으므로, 도중에 멈춘
//! 백업은 되살릴 목록에 나오지 않는다.

use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags};
use studio_core::{
    AppError, BackupPoint, Cancel, CopyProgress, CopyReport, ErrorCode, Result, new_id, now_ms,
};

use crate::{
    Library,
    blob::{copy_hashed, place, remove_readonly, set_readonly},
    library::{CATALOG, connect},
    migrate::{MIGRATIONS, version},
};

/// 고른 폴더 안에 만드는 폴더.
pub const FOLDER: &str = "ATLAS STUDIO 백업";
const NOTE: &str = "ATLAS STUDIO가 만든 백업입니다. 이 폴더의 파일을 지우거나 이름을 바꾸지 마세요.\r\n\
되살리려면 앱의 설정에서 \"백업에서 되살리기\"를 누르고 이 폴더를 고르세요.\r\n";

type Tick<'a> = &'a dyn Fn(CopyProgress);

fn invalid(why: &str) -> AppError {
    AppError::new(ErrorCode::InvalidInput).with_detail(why)
}

/// 사용자가 고른 곳이 백업 폴더이거나 그 안에 백업 폴더가 있으면 그것을 돌려준다.
fn find(picked: &Path) -> Option<PathBuf> {
    [picked.to_owned(), picked.join(FOLDER)]
        .into_iter()
        .find(|p| p.join("catalogs").is_dir())
}

/// `path`가 라이브러리나 백업 폴더인 `of`의 안이면 막는다. 둘 다 있는 폴더여야 한다.
fn outside(path: &Path, of: &Path) -> Result<()> {
    if fs::canonicalize(path)?.starts_with(fs::canonicalize(of)?) {
        return Err(invalid(
            "라이브러리나 백업 폴더의 안쪽이 아닌 다른 폴더를 골라 주세요",
        ));
    }
    Ok(())
}

/// 백업한다. 전에 백업한 곳이면 새로 생긴 파일만 더한다.
pub fn save(lib: &Library, picked: &Path, cancel: &Cancel, tick: Tick) -> Result<CopyReport> {
    if !picked.is_dir() {
        return Err(invalid(
            "백업할 폴더를 찾을 수 없습니다. USB라면 꽂은 뒤에, 아니면 다른 곳에 백업해 주세요",
        ));
    }
    outside(picked, lib.root())?;
    let to = find(picked).unwrap_or_else(|| picked.join(FOLDER));
    let catalogs = to.join("catalogs");
    fs::create_dir_all(&catalogs)?;
    fs::write(to.join("읽어 주세요.txt"), NOTE)?;

    // 느린 드라이브에 바로 쓰면 그동안 앱이 멈추므로 라이브러리 안에 먼저 만든다. 남아도 다음에 켤 때 지운다.
    let staging = lib.root().join("staging").join(new_id());
    fs::create_dir_all(&staging)?;
    let made = (|| {
        let snapshot = fs::canonicalize(&staging)?.join(CATALOG);
        lib.read(|c| Ok(c.execute("VACUUM INTO ?1", [snapshot.to_string_lossy()])?))?;
        let part = catalogs.join("new.part");
        remove(&part)?;
        copy_hashed(&mut File::open(&snapshot)?, &part, cancel)?;
        let mut report = copy_files(&connect(&snapshot, READ)?, lib.root(), &to, cancel, tick)?;
        report.editing = editing(lib)?;
        fs::rename(&part, catalogs.join(format!("{}.db", now_ms())))?;
        Ok(report)
    })();
    let _ = fs::remove_dir_all(&staging);
    made
}

const READ: OpenFlags = OpenFlags::SQLITE_OPEN_READ_ONLY;

fn remove(path: &Path) -> Result<()> {
    if path.exists() {
        remove_readonly(path)?;
        fs::remove_file(path)?;
    }
    Ok(())
}

/// 외부 프로그램으로 고치는 중인 에셋의 이름. 그 사본은 백업하지 않는다.
fn editing(lib: &Library) -> Result<Vec<String>> {
    let mut names = vec![];
    for entry in fs::read_dir(lib.root().join("edits"))? {
        let id = entry?.file_name().to_string_lossy().into_owned();
        names.extend(lib.read(|c| crate::asset::label(c, &id)).map(|l| l.0));
    }
    Ok(names)
}

/// 목록에 있는 파일을 `from`에서 `to`로 복사한다. 깨진 파일이 있어도 나머지는 끝까지 복사한다.
fn copy_files(
    catalog: &Connection,
    from: &Path,
    to: &Path,
    cancel: &Cancel,
    tick: Tick,
) -> Result<CopyReport> {
    let all: Vec<(String, u64)> = catalog
        .prepare("SELECT hash, size FROM blob WHERE removed_at IS NULL ORDER BY hash")?
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?
        .collect::<rusqlite::Result<_>>()?;
    let total = all.iter().map(|b| b.1).sum();
    let (mut done, mut copied, mut damaged) = (0, 0, HashSet::new());
    for (hash, size) in &all {
        cancel.check()?;
        tick(CopyProgress { done, total });
        done += size;
        let (source, target) = (place(from, hash)?, place(to, hash)?);
        // 다 쓴 뒤에 제 이름을 얻으므로 크기까지 같으면 전에 복사한 것이다. 내용은 되살릴 때 확인한다.
        if fs::metadata(&target).is_ok_and(|m| m.len() == *size) {
            continue;
        }
        let Ok(mut source) = File::open(source) else {
            damaged.insert(hash.clone());
            continue;
        };
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = target.with_extension("part");
        remove(&part)?;
        let written = copy_hashed(&mut source, &part, cancel)
            .inspect_err(|_| drop(fs::remove_file(&part)))?;
        if written.hash != *hash {
            fs::remove_file(&part)?;
            damaged.insert(hash.clone());
            continue;
        }
        remove(&target)?;
        fs::rename(&part, &target)?;
        set_readonly(&target)?;
        copied += size;
    }
    tick(CopyProgress { done, total });
    Ok(CopyReport {
        folder: to.display().to_string(),
        files: all.len() as u32,
        size: total,
        copied,
        damaged: owners(catalog, &damaged)?,
        editing: vec![],
    })
}

/// 그 파일을 쓰는 에셋과 라이선스의 이름. 다시 만들 수 있는 중간 파일은 이름이 없다.
fn owners(catalog: &Connection, hashes: &HashSet<String>) -> Result<Vec<String>> {
    let mut names = vec![];
    let mut find = catalog.prepare(
        "SELECT DISTINCT a.display_name FROM revision_file f JOIN revision r ON r.id = f.revision_id
         JOIN asset a ON a.id = r.asset_id WHERE f.blob_hash = ?1 AND a.deleted_at IS NULL
         UNION SELECT name FROM license_record WHERE proof_blob = ?1",
    )?;
    for hash in hashes {
        let of: Vec<String> = find
            .query_map([hash], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        names.extend(of);
    }
    names.sort();
    names.dedup();
    Ok(names)
}

/// 고른 폴더에 있는 백업 폴더와 백업한 때. 최신이 먼저다.
pub fn list(picked: &Path) -> Result<(PathBuf, Vec<BackupPoint>)> {
    let missing =
        || invalid("이 폴더에는 백업이 없습니다. \"ATLAS STUDIO 백업\" 폴더를 골라 주세요");
    let folder = find(picked).ok_or_else(missing)?;
    let mut points = vec![];
    for entry in fs::read_dir(folder.join("catalogs"))? {
        let path = entry?.path();
        let id = path.file_stem().unwrap_or_default().to_string_lossy();
        if path.extension().is_some_and(|e| e == "db")
            && let Ok(at) = id.parse()
        {
            // 하나가 깨졌어도 다른 때의 것은 되살릴 수 있다.
            points.extend(point(&path, &id, at));
        }
    }
    if points.is_empty() {
        return Err(missing());
    }
    points.sort_by_key(|p: &BackupPoint| -p.at);
    Ok((folder, points))
}

fn point(path: &Path, id: &str, at: i64) -> Result<BackupPoint> {
    let c = connect(&fs::canonicalize(path)?, READ)?;
    let count = |sql: &str| -> Result<i64> { Ok(c.query_row(sql, [], |r| r.get(0))?) };
    let projects = c
        .prepare("SELECT name FROM project WHERE archived_at IS NULL ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(BackupPoint {
        id: id.into(),
        at,
        projects,
        assets: count("SELECT count(*) FROM asset WHERE deleted_at IS NULL")? as u32,
        size: count("SELECT coalesce(sum(size), 0) FROM blob WHERE removed_at IS NULL")? as u64,
    })
}

/// 백업한 때 하나로 빈 폴더에 라이브러리를 만든다. 다른 라이브러리는 건드리지 않는다.
pub fn restore(
    picked: &Path,
    id: &str,
    to: &Path,
    cancel: &Cancel,
    tick: Tick,
) -> Result<CopyReport> {
    let (folder, points) = list(picked)?;
    if !points.iter().any(|p| p.id == id) {
        return Err(AppError::new(ErrorCode::NotFound).with_detail(id));
    }
    let ours = !to.exists();
    if !ours && fs::read_dir(to)?.next().is_some() {
        return Err(invalid("빈 폴더에만 되살릴 수 있습니다"));
    }
    fs::create_dir_all(to)?;
    let made = (|| {
        outside(to, &folder)?;
        let from = fs::canonicalize(folder.join("catalogs").join(format!("{id}.db")))?;
        // 목록이 제 이름을 얻기 전에 멈추면 라이브러리로 열리지 않는다.
        let part = to.join("catalog.part");
        copy_hashed(&mut File::open(from)?, &part, cancel)?;
        let catalog = connect(&fs::canonicalize(&part)?, READ)?;
        let healthy: String = catalog.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if healthy != "ok" {
            return Err(AppError::new(ErrorCode::BlobCorrupt).with_detail(healthy));
        }
        if version(&catalog)? > MIGRATIONS.len() {
            return Err(ErrorCode::LibraryTooNew.into());
        }
        let report = copy_files(&catalog, &folder, to, cancel, tick)?;
        drop(catalog);
        fs::rename(&part, to.join(CATALOG))?;
        Ok(report)
    })();
    if made.is_err() {
        // 처음에 비어 있던 폴더라 안에 든 것은 모두 여기서 만든 것이다.
        let _ = fs::remove_dir_all(to);
        if !ours {
            let _ = fs::create_dir(to);
        }
    }
    made
}
