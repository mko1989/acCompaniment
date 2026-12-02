use super::*;

#[test]
/// `path.posix` (the Windows rules are checked by tests/unit_cases.rs, path-win32).
fn node_path_posix() {
    assert_eq!(posix_extname("a."), ".");
    assert_eq!(posix_extname(".mp3"), "");
    assert_eq!(posix_extname("..mp3"), ".mp3");
    assert_eq!(posix_extname("x..mp3"), ".mp3");
    assert_eq!(posix_basename("/a/b/Song.mp3", Some(".mp3")), "Song");
    assert_eq!(posix_basename("dir/", None), "dir");
    assert_eq!(posix_normalize("a/../../b/./c/"), "../b/c/");
    assert_eq!(posix_join(&["a", "", "/b", ".."]), "a");
    assert_eq!(
        posix_relative("/data/audio", "/data/audio/x/y.wav"),
        "x/y.wav"
    );
    assert_eq!(posix_relative("/data/audio", "/data/other"), "../other");
    assert_eq!(posix_dirname("/a/b/c"), "/a/b");
    assert_eq!(posix_dirname("a"), ".");
    assert_eq!(posix_resolve(&["/x", "../y", "z"]), "/y/z");
}

/// A folder under the system temp dir, removed when dropped.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "accompaniment-{tag}-{}",
            crate::core::jsv::random_uuid()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn names(&self) -> Vec<String> {
        readdir(&self.0.to_string_lossy()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn move_path_changes_only_the_case() {
    let dir = Scratch::new("move-case");
    let (upper, lower) = (dir.path("Song.mp3"), dir.path("song.mp3"));
    std::fs::write(&upper, b"audio").unwrap();
    if std::fs::symlink_metadata(&lower).is_err() {
        eprintln!("skipped: the temp folder's filesystem is case-sensitive");
        return;
    }
    move_path(&upper, &lower, true).unwrap();
    assert_eq!(dir.names(), ["song.mp3"]);
    assert_eq!(std::fs::read(&lower).unwrap(), b"audio");
    // Without overwrite too: the destination "exists" only because it is the source.
    move_path(&lower, &upper, false).unwrap();
    assert_eq!(dir.names(), ["Song.mp3"]);
    assert_eq!(std::fs::read(&upper).unwrap(), b"audio");
}

#[test]
fn move_missing_source_keeps_destination() {
    let dir = Scratch::new("missing-source");
    let dest = dir.path("keep.wav");
    std::fs::write(&dest, b"existing audio").unwrap();
    assert!(move_path(&dir.path("missing.wav"), &dest, true).is_err());
    assert_eq!(std::fs::read(&dest).unwrap(), b"existing audio");
}

#[test]
fn move_path_over_another_file() {
    let dir = Scratch::new("move-over");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    std::fs::write(&a, b"new").unwrap();
    std::fs::write(&b, b"old").unwrap();
    assert_eq!(
        move_path(&a, &b, false).unwrap_err().message,
        "dest already exists."
    );
    assert_eq!(std::fs::read(&b).unwrap(), b"old");
    move_path(&a, &b, true).unwrap();
    assert_eq!(dir.names(), ["b.wav"]);
    assert_eq!(std::fs::read(&b).unwrap(), b"new");
    // Moving a file onto itself leaves it alone.
    move_path(&b, &b, true).unwrap();
    assert_eq!(std::fs::read(&b).unwrap(), b"new");
}

#[test]
fn write_json_atomic_cleans_up_after_a_failure() {
    let dir = Scratch::new("atomic");
    let target = dir.path("project.json");
    // A non-empty folder where the file should go: the final rename fails.
    std::fs::create_dir(&target).unwrap();
    std::fs::write(dir.0.join("project.json").join("keep"), b"x").unwrap();
    assert!(write_json_atomic(&target, &serde_json::json!({ "a": 1 })).is_err());
    assert_eq!(dir.names(), ["project.json"], "no temp file left behind");
}

#[test]
fn write_json_atomic_writes_the_file() {
    let dir = Scratch::new("atomic-ok");
    let target = dir.path("project.json");
    write_json_atomic(&target, &serde_json::json!({ "a": 1 })).unwrap();
    write_json_atomic(&target, &serde_json::json!({ "a": 2 })).unwrap();
    assert_eq!(dir.names(), ["project.json"]);
    assert_eq!(read_json(&target).unwrap(), serde_json::json!({ "a": 2 }));
}
