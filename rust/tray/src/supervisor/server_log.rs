//! The server's log file, `<dataDir>/logs/accompaniment-server.log`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use super::LOG_ROTATE_BYTES;

/// Now as ISO 8601 UTC with milliseconds, like JS `new Date().toISOString()`.
pub fn iso_now() -> String {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = d.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        d.subsec_millis()
    )
}

pub fn log_path(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("accompaniment-server.log")
}

/// Appends to the server log, rotating it to `.old` past 5 MB.
pub fn append_log(data_dir: &Path, text: &str) {
    append_rotating(&log_path(data_dir), text, LOG_ROTATE_BYTES);
}

/// Held while the log is checked, rotated and appended to. The server's stdout and stderr are
/// read on two threads that both write here: without it both could see the log over the limit,
/// and the second rename would replace the rotated log with the fresh one (WO-085).
static LOG_LOCK: Mutex<()> = Mutex::new(());

/// Appends `text` to `path`, first renaming the file to `<path>.old` when it is over `limit`.
pub(super) fn append_rotating(path: &Path, text: &str, limit: u64) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > limit) {
        let _ = std::fs::rename(path, path.with_extension("log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(text.as_bytes());
    }
}
