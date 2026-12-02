//! Node's `path` (POSIX) and the `fs-extra` calls the original makes, with Node's error
//! messages, plus `writeJsonAtomic` (`src/backend/utils/atomicWrite.js`).
//!
//! Paths stay strings, exactly as the original builds them: a relative `ACCOMPANIMENT_DATA_DIR`
//! gives relative paths in metadata records, as it does in Node. On Windows the path functions
//! are Node's `path.win32` (`nodepath_win32.rs`, WO-038), elsewhere `path.posix`.

mod errors;
mod fs_extra;
mod posix;
#[cfg(test)]
mod tests;

use super::nodepath_win32 as win32;
use posix::{
    posix_basename, posix_dirname, posix_extname, posix_is_absolute, posix_join, posix_normalize,
    posix_relative, posix_resolve,
};

pub use errors::{NResult, NodeError, err, err2, plain};
pub use fs_extra::{
    Dirent, Stat, copy, date_json, empty_dir, ensure_dir, move_path, path_exists, read_file,
    read_json, readdir, readdir_types, remove, stat, write_bytes, write_json_atomic,
};

/// `path.sep` on this platform.
pub const SEP_STR: &str = if cfg!(windows) { "\\" } else { "/" };

// Node's `path` is `path.win32` on Windows (WO-038): the same choice here.

/// `path.resolve(...paths)`.
pub fn resolve(paths: &[&str]) -> String {
    if cfg!(windows) {
        win32::resolve(paths)
    } else {
        posix_resolve(paths)
    }
}

pub fn resolve1(p: &str) -> String {
    resolve(&[p])
}

/// `path.normalize(path)`.
pub fn normalize(path: &str) -> String {
    if cfg!(windows) {
        win32::normalize(path)
    } else {
        posix_normalize(path)
    }
}

/// `path.join(...paths)`.
pub fn join(paths: &[&str]) -> String {
    if cfg!(windows) {
        win32::join(paths)
    } else {
        posix_join(paths)
    }
}

pub fn join2(a: &str, b: &str) -> String {
    join(&[a, b])
}

/// `path.isAbsolute(path)`.
pub fn is_absolute(p: &str) -> bool {
    if cfg!(windows) {
        win32::is_absolute(p)
    } else {
        posix_is_absolute(p)
    }
}

/// `path.relative(from, to)`.
pub fn relative(from: &str, to: &str) -> String {
    if cfg!(windows) {
        win32::relative(from, to)
    } else {
        posix_relative(from, to)
    }
}

/// `path.dirname(path)`.
pub fn dirname(path: &str) -> String {
    if cfg!(windows) {
        win32::dirname(path)
    } else {
        posix_dirname(path)
    }
}

/// `path.basename(path, suffix?)`.
pub fn basename(path: &str, suffix: Option<&str>) -> String {
    if cfg!(windows) {
        win32::basename(path, suffix)
    } else {
        posix_basename(path, suffix)
    }
}

/// `path.extname(path)`.
pub fn extname(path: &str) -> String {
    if cfg!(windows) {
        win32::extname(path)
    } else {
        posix_extname(path)
    }
}
