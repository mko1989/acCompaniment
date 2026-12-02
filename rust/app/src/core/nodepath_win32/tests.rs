use super::*;

/// On Windows Node resolves a drive-relative path against that drive's own working
/// directory (`process.env["=D:"]`) when there is one, and against the drive's root when
/// the process's working directory is on another drive. Off Windows Node never reads it, so
/// the recorded cases can't show this branch.
#[test]
fn a_drive_relative_path_uses_that_drives_working_directory() {
    let drives = |d: &str| (d == "D:").then(|| "D:\\dcwd\\sub".to_string());
    assert_eq!(
        resolve_with(&["D:x"], "C:\\work", &drives),
        "D:\\dcwd\\sub\\x"
    );
    assert_eq!(resolve_with(&["E:x"], "C:\\work", &drives), "E:\\x");
    assert_eq!(resolve_with(&["c:x"], "C:\\work", &drives), "c:\\work\\x");
}
