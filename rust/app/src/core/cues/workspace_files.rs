//! Deleting a workspace, backups (and corrupted project files), export and import.

use super::CueDataManager;
use super::{BACKUPS_PER_PROJECT, CORRUPTED_PREFIX, key, props};
use crate::core::audio_files::AudioFileManager;
use crate::core::id_validation;
use crate::core::jsv;
use crate::core::nodefs as nfs;
use serde_json::{Value, json};

impl CueDataManager {
    /// `deleteWorkspace(workspaceId)`.
    pub fn delete_workspace(&mut self, workspace_id: &Value) -> Value {
        if !workspace_id.as_str().is_some_and(id_validation::is_uuid) {
            return json!({ "success": false, "error": "Invalid workspaceId: must be a UUID" });
        }
        let id = jsv::to_js_string(workspace_id);
        let path = nfs::join2(&self.workspaces_dir, &format!("{id}.json"));
        if !nfs::path_exists(&path) {
            return json!({ "success": false, "error": "Workspace not found" });
        }
        self.create_backup(&path);
        if let Err(e) = nfs::remove(&path) {
            return json!({ "success": false, "error": e.message });
        }
        self.hidden.remove(&key(Some(workspace_id)));
        if self.current_id().as_ref() == Some(workspace_id) {
            self.clear_current_workspace();
        }
        json!({ "success": true })
    }

    /// `createBackup(filePath)`: errors are only logged.
    pub fn create_backup(&self, file_path: &str) {
        let ts = jsv::iso_now().replace([':', '.'], "-");
        let name = nfs::basename(file_path, None);
        let backup = nfs::join2(&self.backups_dir, &format!("{ts}_{name}"));
        if nfs::copy(file_path, &backup).is_ok() {
            self.prune_backups(&name);
        }
    }

    /// Moves a project file that isn't a project (`get_all_workspaces`) out of the projects into
    /// the backups as `corrupted_<ms>_<file>`, so that it is kept once and no longer listed
    /// (WO-068: the original copied it there on every listing and left it in place).
    pub(super) fn set_aside_corrupted(&self, path: &str, file: &str) {
        let dest = nfs::join2(
            &self.backups_dir,
            &format!("{CORRUPTED_PREFIX}{}_{file}", jsv::now_ms() as u64),
        );
        match nfs::move_path(path, &dest, false) {
            Ok(()) => {
                eprintln!("Projects: {path} is not a valid project file; moved it to {dest}");
                self.prune_backups(file);
            }
            Err(e) => eprintln!(
                "Projects: {path} is not a valid project file and could not be moved to {dest}: {}",
                e.message
            ),
        }
    }

    /// Keeps the newest `BACKUPS_PER_PROJECT` backups of a file, and apart from them (so that
    /// they can't push the good ones out, WO-068) the newest `BACKUPS_PER_PROJECT` corrupted
    /// copies of it.
    fn prune_backups(&self, file_name: &str) {
        let suffix = format!("_{file_name}");
        let (corrupted, saved): (Vec<String>, Vec<String>) = nfs::readdir(&self.backups_dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|f| f.ends_with(&suffix))
            .partition(|f| f.starts_with(CORRUPTED_PREFIX));
        // In each group the names sort by when they were made (ISO time; ms since 1970).
        for mut names in [saved, corrupted] {
            names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            let excess = names.len().saturating_sub(BACKUPS_PER_PROJECT);
            for old in &names[..excess] {
                let _ = nfs::remove(&nfs::join2(&self.backups_dir, old));
            }
        }
    }

    /// `exportWorkspace(workspaceId, exportPath, includeAudioFiles, audioFileManager)`.
    pub fn export_workspace(
        &mut self,
        workspace_id: &Value,
        export_path: &str,
        include_audio_files: &Value,
        audio_files: Option<&mut AudioFileManager>,
    ) -> Value {
        let read = self.read_workspace(workspace_id);
        if read.get("success") != Some(&json!(true)) {
            return read;
        }
        let ws = read.get("workspace").map(props).unwrap_or_default();
        let mut data = self.with_hidden_cues(&ws);
        data.insert("exportedAt".into(), json!(jsv::iso_now()));
        data.insert("includeAudioFiles".into(), include_audio_files.clone());
        let mut copied = 0;
        let include = jsv::truthy(include_audio_files);
        if include && let Some(afm) = audio_files {
            let mut rels: Vec<String> = Vec::new();
            let mut add = |r: Option<&Value>| {
                if let Some(s) = r.filter(|v| jsv::truthy(v)).map(jsv::to_js_string)
                    && !rels.contains(&s)
                {
                    rels.push(s);
                }
            };
            if let Some(Value::Array(cues)) = data.get("cues") {
                for cue in cues {
                    match cue.get("type").and_then(Value::as_str) {
                        Some("single_file") => add(cue.get("relativePath")),
                        Some("playlist") => {
                            if let Some(Value::Array(items)) = cue.get("playlistItems") {
                                for item in items {
                                    add(item.get("relativePath"));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            let audio_dir = nfs::join2(
                &nfs::dirname(export_path),
                &format!("{}_audio", nfs::basename(export_path, Some(".json"))),
            );
            for rel in rels {
                let Some(af) = afm.get_audio_file_by_path(&rel) else {
                    continue;
                };
                let Some(src) = af.get("path").and_then(Value::as_str) else {
                    continue;
                };
                if !nfs::path_exists(src) {
                    continue;
                }
                let dest = nfs::join2(&audio_dir, &rel);
                if nfs::ensure_dir(&nfs::dirname(&dest)).is_ok() && nfs::copy(src, &dest).is_ok() {
                    copied += 1;
                }
            }
            if copied > 0 {
                data.insert("audioFilesDir".into(), json!(audio_dir));
            }
        }
        if let Err(e) = nfs::write_json_atomic(export_path, &Value::Object(data)) {
            return json!({ "success": false, "error": e.message });
        }
        let mut out = json!({ "success": true, "exportPath": export_path });
        if include {
            out["audioFilesCopied"] = json!(copied);
        }
        out
    }

    /// `importWorkspace(importPath)`.
    pub fn import_workspace(&mut self, import_path: &str) -> Value {
        let Some(resolved) = self.pm.resolve_within_data_dir(import_path) else {
            return json!({ "success": false, "error": "Import path must be within application data directory" });
        };
        let mut ws = match nfs::read_json(&resolved) {
            Ok(Value::Object(o)) => o,
            Ok(Value::Null) => {
                return json!({ "success": false, "error": "Cannot read properties of null (reading 'name')" });
            }
            Ok(_) => return json!({ "success": false, "error": "Invalid workspace format" }),
            Err(e) => return json!({ "success": false, "error": e.message }),
        };
        if !jsv::truthy_opt(ws.get("name")) || !matches!(ws.get("cues"), Some(Value::Array(_))) {
            return json!({ "success": false, "error": "Invalid workspace format" });
        }
        let id = json!(jsv::random_uuid());
        ws.insert("id".into(), id.clone());
        ws.insert("importedAt".into(), json!(jsv::iso_now()));
        let visible = self.take_hidden_cues(&id, ws.get("cues"));
        match self.validate_all(visible) {
            Ok(c) => {
                ws.insert("cues".into(), Value::Array(c));
            }
            Err(e) => return json!({ "success": false, "error": e }),
        }
        let path = nfs::join2(
            &self.workspaces_dir,
            &format!("{}.json", jsv::to_js_string(&id)),
        );
        if let Err(e) = nfs::write_json_atomic(&path, &Value::Object(self.with_hidden_cues(&ws))) {
            return json!({ "success": false, "error": e.message });
        }
        json!({ "success": true, "workspace": ws })
    }
}
