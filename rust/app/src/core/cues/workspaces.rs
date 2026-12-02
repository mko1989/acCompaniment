//! The open project and the workspace files: create, save, read, update, load and list.

use super::CueDataManager;
use super::{default_layout, is_hidden_cue, props, validate_cue};
use crate::core::id_validation;
use crate::core::jsv::{self, Obj};
use crate::core::nodefs::{self as nfs, NResult};
use crate::js;
use serde_json::{Value, json};

impl CueDataManager {
    /// `cleanupOrphanWorkspaceFiles()`.
    pub fn cleanup_orphan_workspace_files(&self) -> Value {
        let files = match nfs::readdir(&self.workspaces_dir) {
            Ok(f) => f,
            Err(e) => return json!({ "removed": 0, "error": e.message }),
        };
        let mut removed = 0;
        for file in files {
            if !file.ends_with(".json") {
                continue;
            }
            let wp = nfs::join2(&self.workspaces_dir, &file);
            let should_remove = (|| -> Result<bool, ()> {
                let st = nfs::stat(&wp).map_err(|_| ())?;
                if st.size == 0 {
                    return Ok(true);
                }
                let bytes = nfs::read_file(&wp).map_err(|_| ())?;
                let text = String::from_utf8_lossy(&bytes);
                if text.trim_matches(jsv::is_js_space).is_empty() {
                    return Ok(true);
                }
                let parsed = jsv::parse_str(&text).map_err(|_| ())?;
                Ok(!jsv::truthy(&parsed) || !jsv::truthy_opt(parsed.get("id")))
            })();
            if let Ok(true) = should_remove
                && nfs::remove(&wp).is_ok()
            {
                removed += 1;
            }
        }
        json!({ "removed": removed })
    }

    /// The open project as the original holds it (`getCurrentWorkspace()`), cues included.
    pub fn current_workspace(&self) -> Option<Value> {
        let mut ws = self.current.clone()?;
        if ws.contains_key("cues") {
            ws.insert("cues".into(), Value::Array(self.cues.clone()));
        }
        Some(Value::Object(ws))
    }

    pub fn current_id(&self) -> Option<Value> {
        self.current.as_ref().and_then(|c| c.get("id").cloned())
    }

    /// Makes `ws` the open project, its cues becoming `self.cues` (the shared array).
    fn set_current_shared(&mut self, mut ws: Obj) {
        self.cues = match ws.get("cues") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        ws.insert("cues".into(), Value::Null);
        self.current = Some(ws);
    }

    /// `setCurrentWorkspace(workspace)`.
    pub fn set_current_workspace(&mut self, workspace: Option<&Value>) {
        match workspace.and_then(Value::as_object) {
            Some(ws) if ws.contains_key("cues") && jsv::truthy_opt(ws.get("cues")) => {
                self.set_current_shared(ws.clone());
            }
            Some(ws) => {
                self.current = Some(ws.clone());
                self.cues = Vec::new();
            }
            None => {
                self.current = None;
                self.cues = Vec::new();
            }
        }
    }

    /// `getCurrentWorkspace().name = name` (the cue manager's `renameProject`).
    pub fn set_current_name(&mut self, name: Value) {
        if let Some(ws) = self.current.as_mut() {
            ws.insert("name".into(), name);
        }
    }

    /// `clearCurrentWorkspace()`.
    pub fn clear_current_workspace(&mut self) {
        self.current = None;
        self.cues = Vec::new();
    }

    pub(super) fn validate_all(&self, cues: Vec<Value>) -> Result<Vec<Value>, String> {
        cues.iter().map(validate_cue).collect()
    }

    /// `createWorkspace(name, description = '', options = {})`.
    pub fn create_workspace(
        &mut self,
        name: Option<&Value>,
        description: Option<&Value>,
        options: &Value,
    ) -> NResult<Value> {
        let o = props(options);
        let set_as_current = o.get("setAsCurrent").is_none_or(jsv::truthy);
        let id = json!(jsv::random_uuid());
        let now = jsv::iso_now();
        let mut ws = Obj::new();
        ws.insert("id".into(), id.clone());
        ws.insert("name".into(), jsv::or(name, json!("New Workspace")));
        if let Some(d) = description.or(Some(&json!(""))) {
            ws.insert("description".into(), d.clone());
        }
        ws.insert("cues".into(), json!([]));
        ws.insert("layout".into(), jsv::or(o.get("layout"), default_layout()));
        ws.insert("createdAt".into(), json!(now));
        ws.insert("updatedAt".into(), json!(now));
        let visible = self.take_hidden_cues(&id, o.get("cues"));
        let cues = self.validate_all(visible).map_err(nfs::plain)?;
        ws.insert("cues".into(), Value::Array(cues));
        let path = nfs::join2(
            &self.workspaces_dir,
            &format!("{}.json", jsv::to_js_string(&id)),
        );
        nfs::write_json_atomic(&path, &Value::Object(self.with_hidden_cues(&ws)))?;
        if set_as_current {
            self.set_current_shared(ws.clone());
        }
        Ok(Value::Object(ws))
    }

    fn write_workspace_to_disk(&self, ws: &Obj) -> NResult<String> {
        let id = ws
            .get("id")
            .map(jsv::to_js_string)
            .unwrap_or_else(|| "undefined".into());
        let path = nfs::join2(&self.workspaces_dir, &format!("{id}.json"));
        if nfs::path_exists(&path) {
            self.create_backup(&path);
        }
        nfs::write_json_atomic(&path, &Value::Object(self.with_hidden_cues(ws)))?;
        Ok(path)
    }

    /// `saveWorkspace(name = null, description = null)`.
    pub fn save_workspace(&mut self, name: Option<&Value>, description: Option<&Value>) -> Value {
        let Some(cur) = self
            .current
            .clone()
            .filter(|c| jsv::truthy_opt(c.get("id")))
        else {
            return json!({ "success": false, "error": "No active workspace to save" });
        };
        let now = jsv::iso_now();
        let mut ws = Obj::new();
        ws.insert("id".into(), cur.get("id").cloned().unwrap_or(Value::Null));
        let fallback = jsv::or(cur.get("name"), json!("Current Workspace"));
        ws.insert("name".into(), jsv::or(name, fallback));
        // `workspaceDescription ?? current.description ?? ''`
        let desc = description
            .filter(|v| !v.is_null())
            .or(cur.get("description").filter(|v| !v.is_null()))
            .cloned()
            .unwrap_or(json!(""));
        ws.insert("description".into(), desc);
        ws.insert("cues".into(), Value::Array(self.cues.clone()));
        ws.insert(
            "layout".into(),
            jsv::or(cur.get("layout"), default_layout()),
        );
        ws.insert(
            "createdAt".into(),
            jsv::or(cur.get("createdAt"), json!(now)),
        );
        ws.insert("updatedAt".into(), json!(now));
        match self.write_workspace_to_disk(&ws) {
            Ok(_) => {
                self.set_current_shared(ws.clone());
                json!({ "success": true, "workspace": ws })
            }
            Err(e) => json!({ "success": false, "error": e.message }),
        }
    }

    /// `readWorkspace(workspaceId)`.
    pub fn read_workspace(&mut self, workspace_id: &Value) -> Value {
        if !workspace_id.as_str().is_some_and(id_validation::is_uuid) {
            return json!({ "success": false, "error": "Invalid workspaceId: must be a UUID" });
        }
        let id = jsv::to_js_string(workspace_id);
        let path = nfs::join2(&self.workspaces_dir, &format!("{id}.json"));
        if !nfs::path_exists(&path) {
            return json!({ "success": false, "error": "Workspace not found" });
        }
        let bytes = match nfs::read_file(&path) {
            Ok(b) => b,
            Err(e) => return json!({ "success": false, "error": e.message }),
        };
        let text = String::from_utf8_lossy(&bytes);
        if text.trim_matches(jsv::is_js_space).is_empty() {
            return json!({ "success": false, "error": "Workspace file is empty" });
        }
        let mut ws = match jsv::parse_str(&text) {
            Ok(v) => v,
            Err(e) => return json!({ "success": false, "error": e }),
        };
        match &mut ws {
            Value::Null => {
                return json!({ "success": false, "error": "Cannot set properties of null (setting 'cues')" });
            }
            Value::Object(o) => {
                let visible = self.take_hidden_cues(workspace_id, o.get("cues"));
                match self.validate_all(visible) {
                    Ok(cues) => {
                        o.insert("cues".into(), Value::Array(cues));
                    }
                    Err(e) => return json!({ "success": false, "error": e }),
                }
            }
            _ => {
                // Assigning a property to a primitive is ignored (sloppy mode).
                self.take_hidden_cues(workspace_id, None);
            }
        }
        json!({ "success": true, "workspace": ws })
    }

    /// `updateWorkspaceById(workspaceId, updates)`.
    pub fn update_workspace_by_id(
        &mut self,
        workspace_id: &Value,
        updates: &Value,
    ) -> Result<Value, String> {
        let read = self.read_workspace(workspace_id);
        if read.get("success") != Some(&json!(true)) {
            return Ok(read);
        }
        let mut ws = read.get("workspace").map(props).unwrap_or_default();
        jsv::spread(&mut ws, updates);
        ws.insert("id".into(), workspace_id.clone());
        ws.insert("updatedAt".into(), json!(jsv::iso_now()));
        if let Some(c) = updates.get("cues").filter(|c| jsv::truthy(c)) {
            let Value::Array(list) = c else {
                return Err("updates.cues.filter is not a function".into());
            };
            // Spotify cues can't be added this way (ADR-003).
            let kept: Vec<Value> = list.iter().filter(|c| !is_hidden_cue(c)).cloned().collect();
            ws.insert("cues".into(), Value::Array(self.validate_all(kept)?));
        }
        self.write_workspace_to_disk(&ws).map_err(String::from)?;
        if self.current_id().as_ref() == Some(workspace_id) {
            self.set_current_shared(ws.clone());
        }
        Ok(json!({ "success": true, "workspace": ws }))
    }

    /// `loadWorkspace(workspaceId)`.
    pub fn load_workspace(&mut self, workspace_id: &Value) -> Value {
        let read = self.read_workspace(workspace_id);
        if read.get("success") != Some(&json!(true)) {
            return read;
        }
        let ws = read.get("workspace").cloned().unwrap_or(Value::Null);
        match &ws {
            Value::Object(o) => self.set_current_shared(o.clone()),
            _ => {
                self.current = None;
                self.cues = Vec::new();
            }
        }
        json!({ "success": true, "workspace": ws })
    }

    /// `getAllWorkspaces({ includeCues })`. A file that isn't a project (not JSON, or `null`) is
    /// moved into the backups (`set_aside_corrupted`); one that can't be read is left alone.
    pub fn get_all_workspaces(&self, include_cues: bool) -> Vec<Value> {
        let Ok(files) = nfs::readdir(&self.workspaces_dir) else {
            return Vec::new();
        };
        let mut list: Vec<(f64, Value)> = Vec::new();
        for file in files {
            if !file.ends_with(".json") {
                continue;
            }
            let wp = nfs::join2(&self.workspaces_dir, &file);
            match self.list_entry(&wp, include_cues) {
                Ok(Some(entry)) => list.push(entry),
                Ok(None) => {}
                Err(Unlisted::Corrupted) => self.set_aside_corrupted(&wp, &file),
                Err(Unlisted::Unreadable(e)) => {
                    eprintln!("Projects: could not read {wp}: {e}");
                }
            }
        }
        js::sort(&mut list, |a, b| b.0 - a.0);
        list.into_iter().map(|(_, w)| w).collect()
    }

    /// One project file as `get_all_workspaces` lists it, with its modification time; `None` for
    /// a file it skips (empty, or without an `id`).
    fn list_entry(&self, wp: &str, include_cues: bool) -> Result<Option<(f64, Value)>, Unlisted> {
        let unreadable = |e: nfs::NodeError| Unlisted::Unreadable(e.message);
        let bytes = nfs::read_file(wp).map_err(unreadable)?;
        let text = String::from_utf8_lossy(&bytes);
        if text.trim_matches(jsv::is_js_space).is_empty() {
            return Ok(None);
        }
        let parsed = jsv::parse_str(&text).map_err(|_| Unlisted::Corrupted)?;
        if parsed.is_null() {
            return Err(Unlisted::Corrupted);
        }
        if !jsv::truthy_opt(parsed.get("id")) {
            return Ok(None);
        }
        let Value::Object(mut ws) = parsed else {
            return Ok(None);
        };
        let cues: Vec<Value> = match ws.get("cues") {
            Some(Value::Array(a)) => a.iter().filter(|c| !is_hidden_cue(c)).cloned().collect(),
            _ => Vec::new(),
        };
        if include_cues {
            ws.insert("cues".into(), Value::Array(cues));
        } else {
            ws.insert("cueCount".into(), json!(cues.len()));
            ws.shift_remove("cues");
        }
        let st = nfs::stat(wp).map_err(unreadable)?;
        ws.insert("filePath".into(), json!(wp));
        ws.insert("fileSize".into(), json!(st.size));
        ws.insert("lastModified".into(), nfs::date_json(st.mtime_ms));
        Ok(Some((st.mtime_ms.trunc(), Value::Object(ws))))
    }
}

/// Why a project file isn't listed.
enum Unlisted {
    /// Not a project: invalid JSON, or `null`.
    Corrupted,
    /// Reading it failed (the message).
    Unreadable(String),
}
