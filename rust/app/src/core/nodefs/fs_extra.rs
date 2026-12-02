//! The `fs-extra` calls the original makes, plus `writeJsonAtomic`.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use serde_json::Value;

use super::{NResult, basename, dirname, err, err2, join2, plain, resolve1};
use crate::core::jsv;

// ---- fs-extra ---------------------------------------------------------------------------------

/// `fs.ensureDir` (`mkdir -p`).
pub fn ensure_dir(dir: &str) -> NResult<()> {
    match fs::create_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) => Err(err(&e, "mkdir", dir)),
    }
}

/// `fs.pathExists`.
pub fn path_exists(p: &str) -> bool {
    fs::metadata(p).is_ok()
}

/// `fs.remove` (`rm -rf`; nothing if missing).
pub fn remove(p: &str) -> NResult<()> {
    match fs::symlink_metadata(p) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => fs::remove_dir_all(p).map_err(|e| err(&e, "rm", p)),
        Ok(_) => match fs::remove_file(p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(err(&e, "rm", p)),
        },
    }
}

/// `fs.readdir(dir)`: names, sorted as libuv sorts them on Unix (byte order).
pub fn readdir(dir: &str) -> NResult<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map_err(|e| err(&e, "scandir", dir))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    Ok(names)
}

/// A `Dirent`: symlinks are neither files nor directories.
pub struct Dirent {
    pub name: String,
    pub is_file: bool,
    pub is_dir: bool,
}

/// `fs.readdir(dir, { withFileTypes: true })`.
pub fn readdir_types(dir: &str) -> NResult<Vec<Dirent>> {
    let mut out: Vec<Dirent> = fs::read_dir(dir)
        .map_err(|e| err(&e, "scandir", dir))?
        .filter_map(|e| e.ok())
        .map(|e| {
            let ft = e.file_type().ok();
            Dirent {
                name: e.file_name().to_string_lossy().into_owned(),
                is_file: ft.is_some_and(|t| t.is_file()),
                is_dir: ft.is_some_and(|t| t.is_dir()),
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub struct Stat {
    pub size: u64,
    pub is_file: bool,
    pub is_dir: bool,
    pub mtime_ms: f64,
    pub birthtime_ms: f64,
}

/// `fs.stat`.
pub fn stat(p: &str) -> NResult<Stat> {
    let m = fs::metadata(p).map_err(|e| err(&e, "stat", p))?;
    let ms = |t: io::Result<SystemTime>| t.map(jsv::system_time_ms).unwrap_or(0.0);
    Ok(Stat {
        size: m.len(),
        is_file: m.is_file(),
        is_dir: m.is_dir(),
        mtime_ms: ms(m.modified()),
        birthtime_ms: ms(m.created()),
    })
}

/// A Node `Date` from `stats.mtime` as it serializes: whole milliseconds, ISO.
pub fn date_json(ms: f64) -> Value {
    Value::String(jsv::iso_from_ms(ms))
}

pub fn read_file(p: &str) -> NResult<Vec<u8>> {
    fs::read(p).map_err(|e| err(&e, "open", p))
}

/// `fs.copy(src, dest)`: files or whole directories, overwriting; times not kept.
pub fn copy(src: &str, dest: &str) -> NResult<()> {
    let m = fs::symlink_metadata(src).map_err(|e| err(&e, "lstat", src))?;
    if m.is_dir() {
        ensure_dir(dest)?;
        for name in readdir(src)? {
            copy(&join2(src, &name), &join2(dest, &name))?;
        }
        Ok(())
    } else {
        if let Some(parent) = Path::new(dest).parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::copy(src, dest)
            .map(|_| ())
            .map_err(|e| err2(&e, "copyfile", src, dest))
    }
}

/// Whether two paths name the same file, as fs-extra's `areIdentical` (`lstat` dev + inode) -
/// so on a case-insensitive disk `A.mp3` and `a.mp3` are one file (WO-084).
#[cfg(unix)]
fn same_file(a: &str, b: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// Whether two paths name the same file. Windows' file index is not in stable Rust: both
/// paths resolved to the on-disk file instead, which also matches whatever the case.
#[cfg(not(unix))]
fn same_file(a: &str, b: &str) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// `fs.move(src, dest, { overwrite })`. A destination that is the source itself (the same
/// path, or only its case changing on a case-insensitive disk) is not in the way.
pub fn move_path(src: &str, dest: &str, overwrite: bool) -> NResult<()> {
    let source = fs::symlink_metadata(src).map_err(|e| err(&e, "lstat", src))?;
    if let Ok(destination) = fs::symlink_metadata(dest) {
        if same_file(src, dest) {
            let changing_case = basename(src, None) != basename(dest, None)
                && jsv::lower(&basename(src, None)) == jsv::lower(&basename(dest, None));
            if resolve1(src) != resolve1(dest) && !changing_case {
                // Two links to one file: renaming one onto the other does nothing.
                return Err(plain("Source and destination must not be the same."));
            }
        } else if !overwrite {
            return Err(plain("dest already exists."));
        } else if !source.is_file() || !destination.is_file() {
            remove(dest)?;
        }
    }
    if let Some(parent) = Path::new(dest).parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::rename(src, dest) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            if source.is_file() && overwrite {
                // Copy alongside the destination first. Copying directly onto an existing
                // file would truncate it (and any hard links) before the move succeeded.
                let staged =
                    Path::new(dest).with_file_name(format!(".move-{}", jsv::random_uuid()));
                fs::File::create_new(&staged)
                    .map_err(|e| err(&e, "open", &staged.to_string_lossy()))?;
                let copied = fs::copy(src, &staged).and_then(|_| fs::rename(&staged, dest));
                if let Err(e) = copied {
                    let _ = fs::remove_file(staged);
                    return Err(err2(&e, "move", src, dest));
                }
            } else {
                copy(src, dest)?;
            }
            remove(src)
        }
        Err(e) => Err(err2(&e, "rename", src, dest)),
    }
}

/// `fs.emptyDir`.
pub fn empty_dir(dir: &str) -> NResult<()> {
    match readdir(dir) {
        Ok(names) => {
            for n in names {
                remove(&join2(dir, &n))?;
            }
            Ok(())
        }
        Err(_) => ensure_dir(dir),
    }
}

pub fn write_bytes(p: &str, bytes: &[u8]) -> NResult<()> {
    fs::write(p, bytes).map_err(|e| err(&e, "open", p))
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// `writeJsonAtomic`: `JSON.stringify(data, null, 2)` to `<file>.tmp.<pid>.<ms>.<n>`, fsync,
/// rename over the file.
pub fn write_json_atomic(file: &str, data: &Value) -> NResult<()> {
    let content = jsv::stringify_pretty(data);
    ensure_dir(&dirname(file))?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::SeqCst) + 1;
    let tmp = format!(
        "{file}.tmp.{}.{}.{n}",
        std::process::id(),
        jsv::now_ms() as u64
    );
    let written = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)
            .map_err(|e| err(&e, "open", &tmp))?;
        f.write_all(content.as_bytes())
            .map_err(|e| err(&e, "write", &tmp))?;
        f.sync_all().map_err(|e| err(&e, "fsync", &tmp))?;
        drop(f);
        fs::rename(&tmp, file).map_err(|e| err2(&e, "rename", &tmp, file))
    })();
    if written.is_err() {
        // Whatever failed, the temp file is not left behind (WO-086).
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// `fs.readFile(p, 'utf-8')` then `JSON.parse`; the error is the message the original reports.
pub fn read_json(p: &str) -> NResult<Value> {
    let bytes = read_file(p)?;
    jsv::parse(&bytes).map_err(plain)
}
