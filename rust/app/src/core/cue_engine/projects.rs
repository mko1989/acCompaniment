//! Projects (workspaces): new, open, rename, delete, list and import.

use super::CueManager;
use super::helpers::{get, js_trim, nullish, obj, slice_units, strict_eq, success};
use crate::core::jsv::{self, Obj};
use crate::core::{library, nodefs as nfs};
use crate::js;
use indexmap::IndexMap;
use serde_json::{Value, json};

impl CueManager {
    // --- Projects -------------------------------------------------------------------------

    pub fn get_current_workspace(&self) -> Value {
        self.cdm.current_workspace().unwrap_or(Value::Null)
    }

    pub fn read_project_by_id(&mut self, id: &Value) -> Value {
        if self.cdm.current_id().as_ref() == Some(id) {
            return json!({ "success": true, "workspace": self.get_current_workspace() });
        }
        self.cdm.read_workspace(id)
    }

    fn switch_project(
        &mut self,
        activate: impl FnOnce(&mut Self) -> Result<Value, String>,
    ) -> Result<Value, String> {
        self.flush_persist_workspace();
        self.reset_playback_state();
        let result = activate(self)?;
        if success(&result) {
            let ws = self.get_current_workspace();
            let id = get(&ws, "id").cloned().unwrap_or_else(js::undefined);
            self.ws.broadcast_workspace_update(ws);
            self.broadcast_cues();
            self.opened_project = Some(id);
        }
        Ok(result)
    }

    /// Stops every cue and forgets their live state: the cues are about to be others.
    fn reset_playback_state(&mut self) {
        self.stop_all_cues(Some(&json!("stop")));
        self.cue_states.clear();
        self.shuffle_orders.clear();
        self.playing_cues.clear();
        self.queued_next.clear();
    }

    /// `PUT /api/workspaces/:id`: changes a project's file. When it is the open project, its
    /// pending edits are saved first, so the change is made to them, and the clients are told;
    /// a new cue list also stops the cues and forgets their state, as opening a project does
    /// (WO-071).
    pub fn update_project_by_id(&mut self, id: &Value, updates: &Value) -> Result<Value, String> {
        if !strict_eq(Some(id), self.cdm.current_id().as_ref()) {
            return self.cdm.update_workspace_by_id(id, updates);
        }
        if self.save_debounce_timer.is_some() {
            // Not saved: changing the file now would throw the pending edits away.
            let saved = self.flush_persist_workspace();
            if !success(&saved) {
                return Ok(saved);
            }
        }
        let result = self.cdm.update_workspace_by_id(id, updates)?;
        if success(&result) {
            let new_cues = get(updates, "cues").is_some_and(jsv::truthy);
            if new_cues {
                self.reset_playback_state();
            }
            let ws = self.get_current_workspace();
            self.ws.broadcast_workspace_update(ws);
            if new_cues {
                self.broadcast_cues();
            }
        }
        self.run_deferred();
        Ok(result)
    }

    pub fn new_project(&mut self, name: &Value) -> Value {
        let trimmed = js_trim(&jsv::to_js_string(&jsv::or(Some(name), json!(""))));
        let project_name = if trimmed.is_empty() {
            "Untitled Project".to_string()
        } else {
            trimmed
        };
        let r = self.switch_project(|cm| {
            let ws = cm
                .cdm
                .create_workspace(Some(&json!(project_name)), None, &json!({}))
                .map_err(|e| e.to_string())?;
            Ok(json!({ "success": true, "workspace": ws }))
        });
        self.run_deferred();
        r.unwrap_or_else(|e| json!({ "$error": e }))
    }

    pub fn open_project(&mut self, project_id: &Value) -> Value {
        let id = project_id.clone();
        let r = self.switch_project(|cm| Ok(cm.cdm.load_workspace(&id)));
        self.run_deferred();
        r.unwrap_or_else(|e| json!({ "$error": e }))
    }

    pub fn rename_project(&mut self, name: &Value) -> Value {
        let raw = nullish(Some(name), json!(""));
        let project_name = js_trim(&jsv::to_js_string(&raw));
        if project_name.is_empty() {
            return json!({ "success": false, "error": "Project name cannot be empty" });
        }
        if self.cdm.current_workspace().is_none() {
            return json!({ "success": false, "error": "No project is open" });
        }
        self.cdm.set_current_name(slice_units(&project_name, 200));
        let saved = self.flush_persist_workspace();
        let ws = self.get_current_workspace();
        self.ws.broadcast_workspace_update(ws);
        if success(&saved) {
            json!({ "success": true, "project": Self::project_summary(&self.get_current_workspace()) })
        } else {
            saved
        }
    }

    pub fn delete_project(&mut self, project_id: &Value) -> Value {
        if strict_eq(Some(project_id), self.cdm.current_id().as_ref()) {
            return json!({ "success": false, "error": "The open project cannot be deleted - open another one first" });
        }
        self.cdm.delete_workspace(project_id)
    }

    fn project_summary(ws: &Value) -> Value {
        let cue_count = match get(ws, "cues") {
            Some(Value::Array(a)) => json!(a.len()),
            _ => nullish(get(ws, "cueCount"), json!(0)),
        };
        let mut o = Obj::new();
        o.insert(
            "id".into(),
            get(ws, "id").cloned().unwrap_or_else(js::undefined),
        );
        o.insert(
            "name".into(),
            get(ws, "name").cloned().unwrap_or_else(js::undefined),
        );
        o.insert("cueCount".into(), cue_count);
        o.insert(
            "createdAt".into(),
            get(ws, "createdAt").cloned().unwrap_or_else(js::undefined),
        );
        o.insert(
            "updatedAt".into(),
            jsv::or(
                get(ws, "updatedAt"),
                get(ws, "lastModified")
                    .cloned()
                    .unwrap_or_else(js::undefined),
            ),
        );
        Value::Object(o)
    }

    pub fn list_projects(&mut self) -> Value {
        self.flush_persist_workspace();
        let current = self.cdm.current_id();
        let workspaces = self.cdm.get_all_workspaces(false);
        Value::Array(
            workspaces
                .iter()
                .map(|w| {
                    let mut o = obj(Self::project_summary(w));
                    o.insert(
                        "isCurrent".into(),
                        json!(strict_eq(w.get("id"), current.as_ref())),
                    );
                    Value::Object(o)
                })
                .collect(),
        )
    }

    pub fn get_current_project(&self) -> Value {
        match self.cdm.current_workspace() {
            Some(ws) => {
                let mut o = obj(ws);
                o.insert("cues".into(), Value::Array(self.cdm.get_cues()));
                Self::project_summary(&Value::Object(o))
            }
            None => Value::Null,
        }
    }

    /// `importProject({ project, audio })`: `audio` is `(path, name)` of each unpacked file.
    pub fn import_project(&mut self, project: &Value, audio: &[(String, String)]) -> Value {
        let mut by_name: IndexMap<String, Obj> = IndexMap::new();
        let (mut added, mut reused, mut renamed) = (0, 0, 0);
        let mut failed = Vec::new();
        for (path, name) in audio {
            let r = self.afm.add_file(path, Some(name), &json!({}));
            if !success(&r) {
                failed.push(json!({ "name": name, "error": r.get("error").cloned().unwrap_or_else(js::undefined) }));
                continue;
            }
            by_name.insert(
                jsv::lower(name),
                obj(r.get("audioFile").cloned().unwrap_or(Value::Null)),
            );
            if jsv::truthy_opt(r.get("reused")) {
                reused += 1;
            } else {
                added += 1;
            }
            if jsv::truthy_opt(r.get("renamed")) {
                renamed += 1;
            }
        }
        let mut cues = nullish(get(project, "cues"), json!([]));
        library::rewrite_cue_references(Some(&mut cues), &mut |_, rel| {
            let rel = rel.filter(|v| jsv::truthy(v))?;
            let record = by_name.get(&jsv::lower(&nfs::basename(&jsv::to_js_string(rel), None)))?;
            let mut o = Obj::new();
            o.insert(
                "audioFileId".into(),
                record.get("id").cloned().unwrap_or_else(js::undefined),
            );
            o.insert(
                "relativePath".into(),
                record
                    .get("relativePath")
                    .cloned()
                    .unwrap_or_else(js::undefined),
            );
            Some(o)
        });
        let trimmed = js_trim(&jsv::to_js_string(&jsv::or(
            get(project, "name"),
            json!(""),
        )));
        let name = if trimmed.is_empty() {
            "Imported Project".to_string()
        } else {
            trimmed
        };
        let description = jsv::or(get(project, "description"), json!(""));
        let mut options = Obj::new();
        options.insert("cues".into(), cues);
        options.insert(
            "layout".into(),
            get(project, "layout")
                .cloned()
                .unwrap_or_else(js::undefined),
        );
        let options = Value::Object(options);
        let r = self.switch_project(|cm| {
            let ws = cm
                .cdm
                .create_workspace(Some(&json!(name)), Some(&description), &options)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "success": true, "workspace": ws }))
        });
        self.run_deferred();
        match r {
            Ok(result) => {
                let mut o = obj(result);
                o.insert("project".into(), self.get_current_project());
                o.insert(
                    "audio".into(),
                    json!({ "added": added, "reused": reused, "renamed": renamed, "failed": failed }),
                );
                Value::Object(o)
            }
            Err(e) => json!({ "$error": e }),
        }
    }
}
