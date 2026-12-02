//! Port of `src/backend/cueDataManager.js`.
//!
//! In the original the open project's `cues` and `this.cues` are the same array object, so an
//! edit through either shows in both. Here the open project is kept without its cues: its
//! `"cues"` key is a placeholder that always reads `self.cues` (`current_workspace()`).

use std::collections::HashMap;

use serde_json::{Value, json};

use super::cue_aliases;
use super::jsv::{self, Obj};
use super::library;
use super::nodefs as nfs;
use super::output_patch;
use super::paths::PathManager;
use crate::js;

mod validate;
mod workspace_files;
mod workspaces;

#[cfg(test)]
mod tests;

pub use validate::validate_cue;
use validate::{
    keep_own_file_when_becoming_playlist, keep_playlist_index_in_range, move_trim_on_type_change,
};

const BACKUPS_PER_PROJECT: usize = 20;
/// How a project file that isn't a project is kept in the backups: `corrupted_<ms>_<file>`.
const CORRUPTED_PREFIX: &str = "corrupted_";

/// `isHiddenCue(cue)`: a Spotify cue (ADR-003).
pub fn is_hidden_cue(cue: &Value) -> bool {
    jsv::truthy(cue) && cue.get("type").and_then(Value::as_str) == Some("spotify")
}

/// `normalizeCueFieldAliases(data)` (Wave A port, `rust/cue-aliases`).
pub fn normalize_aliases(data: &Value) -> Value {
    cue_aliases::normalize_cue_field_aliases(data.clone()).unwrap_or_else(|_| data.clone())
}

/// `normalizeOutputPatch(patch)` (Wave A port, `rust/output-patch`); `None` is `undefined`.
fn output_patch(patch: Option<&Value>) -> Value {
    let arg = patch.cloned().unwrap_or_else(js::undefined);
    let out = output_patch::normalize_output_patch(arg, None).unwrap_or_else(|_| vec![0.0, 1.0]);
    Value::Array(out.into_iter().map(js::number).collect())
}

fn default_layout() -> Value {
    json!({ "gridColumns": 4, "gridRows": 4, "cuePositions": {} })
}

/// A JS `Map` key for a JSON value.
fn key(v: Option<&Value>) -> String {
    v.map_or_else(|| "undefined".into(), jsv::stringify)
}

fn null_prop_error(prop: &str) -> String {
    format!("Cannot read properties of null (reading '{prop}')")
}

/// The object view of a value whose properties the original reads (`undefined` for primitives).
fn props(v: &Value) -> Obj {
    v.as_object().cloned().unwrap_or_default()
}

struct HiddenCue {
    cue: Value,
    after: Vec<Option<Value>>,
}

pub struct CueDataManager {
    pm: PathManager,
    pub workspaces_dir: String,
    pub backups_dir: String,
    pub templates_dir: String,
    current: Option<Obj>,
    pub cues: Vec<Value>,
    hidden: HashMap<String, Vec<HiddenCue>>,
}

impl CueDataManager {
    pub fn new(pm: &PathManager) -> Self {
        let m = CueDataManager {
            pm: pm.clone(),
            workspaces_dir: nfs::join2(&pm.cues_dir, "workspaces"),
            backups_dir: nfs::join2(&pm.cues_dir, "backups"),
            templates_dir: nfs::join2(&pm.cues_dir, "templates"),
            current: None,
            cues: Vec::new(),
            hidden: HashMap::new(),
        };
        let _ = nfs::ensure_dir(&m.workspaces_dir);
        let _ = nfs::ensure_dir(&m.backups_dir);
        let _ = nfs::ensure_dir(&m.templates_dir);
        m
    }

    /// `createCue(cueData)`.
    pub fn create_cue(&self, cue_data: &Value) -> Result<Value, String> {
        let data = normalize_aliases(cue_data);
        if data.is_null() {
            return Err(null_prop_error("id"));
        }
        let d = props(&data);
        let now = jsv::iso_now();
        let mut cue = Obj::new();
        cue.insert("id".into(), jsv::or(d.get("id"), json!(jsv::random_uuid())));
        cue.insert("name".into(), jsv::or(d.get("name"), json!("New Cue")));
        cue.insert("type".into(), jsv::or(d.get("type"), json!("single_file")));
        cue.insert("status".into(), json!("stopped"));
        cue.insert("currentTime".into(), json!(0));
        cue.insert("totalTime".into(), json!(0));
        cue.insert("volume".into(), jsv::or(d.get("volume"), json!(1)));
        cue.insert("fadeInTime".into(), jsv::or(d.get("fadeInTime"), json!(0)));
        cue.insert(
            "fadeOutTime".into(),
            jsv::or(d.get("fadeOutTime"), json!(0)),
        );
        cue.insert("loop".into(), jsv::or(d.get("loop"), json!(false)));
        cue.insert(
            "retriggerBehavior".into(),
            jsv::or(d.get("retriggerBehavior"), json!("restart")),
        );
        cue.insert(
            "trimStartTime".into(),
            jsv::or(d.get("trimStartTime"), json!(0)),
        );
        cue.insert(
            "trimEndTime".into(),
            jsv::or(d.get("trimEndTime"), Value::Null),
        );
        cue.insert(
            "isDuckingTrigger".into(),
            jsv::or(d.get("isDuckingTrigger"), json!(false)),
        );
        cue.insert(
            "enableDucking".into(),
            jsv::or(d.get("enableDucking"), json!(false)),
        );
        cue.insert(
            "duckingLevel".into(),
            jsv::or(d.get("duckingLevel"), json!(80)),
        );
        cue.insert("outputPatch".into(), output_patch(d.get("outputPatch")));
        cue.insert("createdAt".into(), json!(now));
        cue.insert("updatedAt".into(), json!(now));
        jsv::spread(&mut cue, &data);
        match cue.get("type").and_then(Value::as_str) {
            Some("single_file") => {
                cue.insert("filePath".into(), jsv::or(d.get("filePath"), json!("")));
                cue.insert(
                    "relativePath".into(),
                    jsv::or(d.get("relativePath"), json!("")),
                );
                cue.insert(
                    "knownDuration".into(),
                    jsv::or(d.get("knownDuration"), json!(0)),
                );
            }
            Some("playlist") => {
                cue.insert(
                    "playlistItems".into(),
                    jsv::or(d.get("playlistItems"), json!([])),
                );
                cue.insert("currentPlaylistIndex".into(), json!(0));
                cue.insert(
                    "shufflePlaylist".into(),
                    jsv::or(d.get("shufflePlaylist"), json!(false)),
                );
                cue.insert(
                    "repeatOnePlaylistItem".into(),
                    jsv::or(d.get("repeatOnePlaylistItem"), json!(false)),
                );
                cue.insert(
                    "playlistPlayMode".into(),
                    jsv::or(d.get("playlistPlayMode"), json!("continue")),
                );
            }
            _ => {}
        }
        Ok(Value::Object(cue))
    }

    /// `addCue(cue)`.
    pub fn add_cue(&mut self, cue: Value) -> Value {
        self.cues.push(cue.clone());
        cue
    }

    fn index_of(&self, cue_id: &Value) -> Option<usize> {
        self.cues.iter().position(|c| c.get("id") == Some(cue_id))
    }

    /// `updateCue(cueId, updates)`.
    pub fn update_cue(&mut self, cue_id: &Value, updates: &Value) -> Result<Value, String> {
        let Some(i) = self.index_of(cue_id) else {
            return Ok(json!({ "success": false, "error": "Cue not found" }));
        };
        let previous = self.cues[i].clone();
        let normalized = normalize_aliases(updates);
        let mut merged = props(&previous);
        jsv::spread(&mut merged, &normalized);
        merged.insert("updatedAt".into(), json!(jsv::iso_now()));
        let cue = keep_own_file_when_becoming_playlist(&props(&previous), merged);
        let mut cue = move_trim_on_type_change(&props(&previous), cue, &normalized)?;
        keep_playlist_index_in_range(&mut cue);
        self.cues[i] = Value::Object(cue);
        Ok(json!({ "success": true, "cue": self.cues[i] }))
    }

    /// `reorderCues(orderedIds)`.
    pub fn reorder_cues(&mut self, ordered_ids: &Value) -> Value {
        let Value::Array(ids) = ordered_ids else {
            return json!({ "success": false, "error": "cueIds must be an array" });
        };
        let mut by_id: HashMap<String, Value> = HashMap::new();
        for c in &self.cues {
            by_id.insert(key(c.get("id")), c.clone());
        }
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut reordered = Vec::new();
        for id in ids {
            let k = key(Some(id));
            if let Some(c) = by_id.get(&k)
                && !seen.contains(&k)
            {
                reordered.push(c.clone());
                seen.insert(k);
            }
        }
        for c in &self.cues {
            if !seen.contains(&key(c.get("id"))) {
                reordered.push(c.clone());
            }
        }
        self.cues = reordered;
        let order: Vec<Value> = self
            .cues
            .iter()
            .map(|c| c.get("id").cloned().unwrap_or(Value::Null))
            .collect();
        json!({ "success": true, "order": order })
    }

    /// `rewriteAudioReferences(mapRef)`: the open project in memory, every other one on disk.
    pub fn rewrite_audio_references(&mut self, map_ref: &mut library::MapRef) -> Value {
        let current_id = self
            .current
            .as_ref()
            .and_then(|c| c.get("id"))
            .map(jsv::to_js_string);
        let mut arr = Value::Array(std::mem::take(&mut self.cues));
        let cues_updated = library::rewrite_cue_references(Some(&mut arr), map_ref);
        if let Value::Array(a) = arr {
            self.cues = a;
        }
        let mut projects_updated = usize::from(cues_updated > 0);
        let skip = format!("{}.json", current_id.unwrap_or_else(|| "undefined".into()));
        for file in nfs::readdir(&self.workspaces_dir).unwrap_or_default() {
            if !file.ends_with(".json") || file == skip {
                continue;
            }
            let fp = nfs::join2(&self.workspaces_dir, &file);
            if let Ok(mut ws) = nfs::read_json(&fp)
                && library::rewrite_cue_references(ws.get_mut("cues"), map_ref) > 0
                && nfs::write_json_atomic(&fp, &ws).is_ok()
            {
                projects_updated += 1;
            }
        }
        json!({ "cuesUpdated": cues_updated, "projectsUpdated": projects_updated })
    }

    /// `deleteCue(cueId)`.
    pub fn delete_cue(&mut self, cue_id: &Value) -> Value {
        let Some(i) = self.index_of(cue_id) else {
            return json!({ "success": false, "error": "Cue not found" });
        };
        let deleted = self.cues.remove(i);
        json!({ "success": true, "cue": deleted })
    }

    pub fn get_cue(&self, cue_id: &Value) -> Option<&Value> {
        self.cues.iter().find(|c| c.get("id") == Some(cue_id))
    }

    pub fn get_cues(&self) -> Vec<Value> {
        self.cues.clone()
    }

    /// `_takeHiddenCues(workspaceId, cues)`.
    fn take_hidden_cues(&mut self, workspace_id: &Value, cues: Option<&Value>) -> Vec<Value> {
        let list: &[Value] = match cues {
            Some(Value::Array(a)) => a,
            _ => &[],
        };
        let mut hidden = Vec::new();
        let mut visible: Vec<Value> = Vec::new();
        for cue in list {
            if is_hidden_cue(cue) {
                hidden.push(HiddenCue {
                    cue: cue.clone(),
                    after: visible.iter().rev().map(|c| c.get("id").cloned()).collect(),
                });
            } else {
                visible.push(cue.clone());
            }
        }
        let k = key(Some(workspace_id));
        if hidden.is_empty() {
            self.hidden.remove(&k);
        } else {
            self.hidden.insert(k, hidden);
        }
        visible
    }

    /// `withHiddenCues(workspace)`.
    pub fn with_hidden_cues(&self, workspace: &Obj) -> Obj {
        let Some(hidden) = self.hidden.get(&key(workspace.get("id"))) else {
            return workspace.clone();
        };
        let visible: Vec<Value> = match workspace.get("cues") {
            Some(Value::Array(a)) => a.clone(),
            Some(v) if jsv::truthy(v) => Vec::new(),
            _ => Vec::new(),
        };
        let ids: Vec<Option<Value>> = visible.iter().map(|c| c.get("id").cloned()).collect();
        let mut by_anchor: Vec<(Option<Value>, Vec<Value>)> = Vec::new();
        for h in hidden {
            // `after.find(id => ids.has(id)) ?? null`: an undefined id counts as no anchor.
            let anchor = h
                .after
                .iter()
                .find(|id| ids.contains(id))
                .cloned()
                .flatten();
            match by_anchor.iter_mut().find(|(a, _)| *a == anchor) {
                Some((_, list)) => list.push(h.cue.clone()),
                None => by_anchor.push((anchor, vec![h.cue.clone()])),
            }
        }
        let after = |id: Option<&Value>| -> Vec<Value> {
            by_anchor
                .iter()
                .find(|(a, _)| a.as_ref() == id)
                .map(|(_, l)| l.clone())
                .unwrap_or_default()
        };
        let mut cues = after(None);
        for cue in &visible {
            cues.push(cue.clone());
            if let Some(id) = cue.get("id") {
                cues.extend(after(Some(id)));
            }
        }
        let mut out = workspace.clone();
        out.insert("cues".into(), Value::Array(cues));
        out
    }
}
