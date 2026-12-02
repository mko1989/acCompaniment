use super::*;
use crate::core::paths::PathManager;

/// A data directory of its own, removed when the test is done.
struct TempData(String);

impl TempData {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("accompaniment-cues-{}", jsv::random_uuid()));
        TempData(dir.to_string_lossy().into_owned())
    }
}

impl Drop for TempData {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manager(data: &TempData) -> CueDataManager {
    CueDataManager::new(&PathManager::new(&data.0))
}

fn backups(cdm: &CueDataManager) -> Vec<String> {
    let mut names = nfs::readdir(&cdm.backups_dir).unwrap_or_default();
    names.sort();
    names
}

// --- validate_cue (WO-069) ----------------------------------------------------------

#[test]
fn validate_cue_replaces_invalid_values_with_the_defaults() {
    let cue = validate_cue(&json!({
        "id": "c1",
        "name": "Cue",
        "type": "single_file",
        "volume": "loud",
        "fadeInTime": "slow",
        "fadeOutTime": null,
        "loop": "yes",
        "trimStartTime": "start",
        "trimEndTime": "end",
        "isDuckingTrigger": 1,
        "enableDucking": "",
        "duckingLevel": "half",
        "outputPatch": "left",
    }))
    .unwrap();
    assert_eq!(cue["volume"], json!(1));
    assert_eq!(cue["fadeInTime"], json!(0));
    assert_eq!(cue["fadeOutTime"], json!(0));
    assert_eq!(cue["loop"], json!(true));
    assert_eq!(cue["trimStartTime"], json!(0));
    assert_eq!(cue["trimEndTime"], Value::Null);
    assert_eq!(cue["isDuckingTrigger"], json!(true));
    assert_eq!(cue["enableDucking"], json!(false));
    assert_eq!(cue["duckingLevel"], json!(80));
    assert_eq!(cue["outputPatch"], output_patch(None));
}

#[test]
fn validate_cue_keeps_valid_values_and_fields_it_does_not_know() {
    let input = json!({
        "id": "c1",
        "name": "",
        "type": "single_file",
        "volume": 0.5,
        "fadeInTime": 0,
        "fadeOutTime": 250,
        "loop": false,
        "trimStartTime": 1.5,
        "trimEndTime": 0,
        "isDuckingTrigger": true,
        "enableDucking": false,
        "duckingLevel": 0.3,
        "outputPatch": [1, 1],
        "audioFileId": "a1",
        "relativePath": "tone.wav",
        "custom": { "x": 1 },
    });
    let cue = validate_cue(&input).unwrap();
    for (k, v) in input.as_object().unwrap() {
        assert_eq!(&cue[k], v, "{k}");
    }
    // The fields every cue has come first, in the order validate_cue has always used.
    let keys: Vec<&str> = cue
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(&keys[..3], ["id", "name", "type"]);
    assert_eq!(&keys[6..9], ["volume", "fadeInTime", "fadeOutTime"]);
}

#[test]
fn validate_cue_fixes_a_playlists_fields_too() {
    let cue = validate_cue(&json!({
        "id": "p1",
        "type": "playlist",
        "volume": [],
        "playlistItems": "none",
        "currentPlaylistIndex": "2",
        "shufflePlaylist": "on",
    }))
    .unwrap();
    assert_eq!(cue["volume"], json!(1));
    assert_eq!(cue["playlistItems"], json!([]));
    assert_eq!(cue["currentPlaylistIndex"], json!(0));
    assert_eq!(cue["shufflePlaylist"], json!(true));
}

// --- corrupted project files and backups (WO-068) -----------------------------------

#[test]
fn a_corrupted_project_file_is_moved_aside_once() {
    let data = TempData::new();
    let cdm = manager(&data);
    let broken = nfs::join2(&cdm.workspaces_dir, "broken.json");
    nfs::write_bytes(&broken, b"{ not json").unwrap();
    for _ in 0..3 {
        assert!(cdm.get_all_workspaces(false).is_empty());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!nfs::path_exists(&broken), "no longer among the projects");
    let copies: Vec<String> = backups(&cdm)
        .into_iter()
        .filter(|f| f.ends_with("_broken.json"))
        .collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].starts_with(CORRUPTED_PREFIX));
    let kept = nfs::read_file(&nfs::join2(&cdm.backups_dir, &copies[0])).unwrap();
    assert_eq!(kept, b"{ not json");
}

#[test]
fn corrupted_copies_do_not_push_good_backups_out() {
    let data = TempData::new();
    let mut cdm = manager(&data);
    let ws = cdm.create_workspace(None, None, &json!({})).unwrap();
    let file = format!("{}.json", ws["id"].as_str().unwrap());
    for ms in 0..BACKUPS_PER_PROJECT {
        let name = format!(
            "{CORRUPTED_PREFIX}{}_{file}",
            1_700_000_000_000u64 + ms as u64
        );
        nfs::write_bytes(&nfs::join2(&cdm.backups_dir, &name), b"{").unwrap();
    }
    assert_eq!(cdm.save_workspace(None, None)["success"], json!(true));
    let good: Vec<String> = backups(&cdm)
        .into_iter()
        .filter(|f| f.ends_with(&file) && !f.starts_with(CORRUPTED_PREFIX))
        .collect();
    assert_eq!(good.len(), 1, "the save's backup is kept");
}

#[test]
fn corrupted_copies_are_pruned_on_their_own() {
    let data = TempData::new();
    let mut cdm = manager(&data);
    let ws = cdm.create_workspace(None, None, &json!({})).unwrap();
    let file = format!("{}.json", ws["id"].as_str().unwrap());
    let extra = 5;
    for ms in 0..BACKUPS_PER_PROJECT + extra {
        let name = format!(
            "{CORRUPTED_PREFIX}{}_{file}",
            1_700_000_000_000u64 + ms as u64
        );
        nfs::write_bytes(&nfs::join2(&cdm.backups_dir, &name), b"{").unwrap();
    }
    for _ in 0..3 {
        assert_eq!(cdm.save_workspace(None, None)["success"], json!(true));
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let all = backups(&cdm);
    let corrupted: Vec<&String> = all
        .iter()
        .filter(|f| f.starts_with(CORRUPTED_PREFIX))
        .collect();
    assert_eq!(corrupted.len(), BACKUPS_PER_PROJECT);
    // The oldest went.
    assert!(!corrupted.iter().any(|f| f.contains("1700000000000_")));
    assert!(corrupted.iter().any(|f| f.contains(&format!(
        "{}_",
        1_700_000_000_000u64 + (BACKUPS_PER_PROJECT + extra - 1) as u64
    ))));
    assert_eq!(
        all.len() - corrupted.len(),
        3,
        "every save's backup is kept"
    );
}
