//! Node's fs errors, with Node's messages.

use std::io;

// ---- errors -----------------------------------------------------------------------------------

/// A Node fs error: `ENOENT: no such file or directory, stat '/x'`.
#[derive(Debug, Clone)]
pub struct NodeError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for NodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<NodeError> for String {
    fn from(e: NodeError) -> String {
        e.message
    }
}

fn code_of(e: &io::Error) -> (&'static str, &'static str) {
    use io::ErrorKind as K;
    match e.kind() {
        K::NotFound => ("ENOENT", "no such file or directory"),
        K::PermissionDenied => ("EACCES", "permission denied"),
        K::AlreadyExists => ("EEXIST", "file already exists"),
        K::NotADirectory => ("ENOTDIR", "not a directory"),
        K::IsADirectory => ("EISDIR", "illegal operation on a directory"),
        K::DirectoryNotEmpty => ("ENOTEMPTY", "directory not empty"),
        K::CrossesDevices => ("EXDEV", "cross-device link not permitted"),
        K::StorageFull => ("ENOSPC", "no space left on device"),
        K::InvalidFilename => ("ENAMETOOLONG", "name too long"),
        _ => ("UNKNOWN", "unknown error"),
    }
}

pub fn err(e: &io::Error, syscall: &str, path: &str) -> NodeError {
    let (code, desc) = code_of(e);
    NodeError {
        code,
        message: format!("{code}: {desc}, {syscall} '{path}'"),
    }
}

pub fn err2(e: &io::Error, syscall: &str, from: &str, to: &str) -> NodeError {
    let (code, desc) = code_of(e);
    NodeError {
        code,
        message: format!("{code}: {desc}, {syscall} '{from}' -> '{to}'"),
    }
}

pub fn plain(message: impl Into<String>) -> NodeError {
    NodeError {
        code: "",
        message: message.into(),
    }
}

pub type NResult<T> = Result<T, NodeError>;
