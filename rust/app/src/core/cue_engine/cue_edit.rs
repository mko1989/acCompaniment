//! Reading and editing cues.

use super::helpers::{get, nullish, number, obj, strict_eq, success};
use super::{CueManager, spotify_removed};
use crate::core::jsv::{self, Obj};
use crate::js;
use serde_json::{Value, json};

impl CueManager {
    // --- Cues -----------------------------------------------------------------------------

    pub fn get_cues(&self) -> Vec<Value> {
        self.cdm
            .get_cues()
            .into_iter()
            .map(|c| self.merge_live_state(c))
            .collect()
    }

    pub fn get_cue(&self, cue_id: &str) -> Option<Value> {
        self.cdm
            .get_cue(&json!(cue_id))
            .cloned()
            .map(|c| self.merge_live_state(c))
    }

    pub(super) fn raw_cue(&self, cue_id: &str) -> Option<&Value> {
        self.cdm.get_cue(&json!(cue_id))
    }

    fn merge_live_state(&self, cue: Value) -> Value {
        let id = jsv::to_js_string(cue.get("id").unwrap_or(&Value::Null));
        let Some(live) = self.cue_states.get(&id) else {
            return cue;
        };
        let mut out = obj(cue.clone());
        out.insert(
            "status".into(),
            live.get("status").cloned().unwrap_or_else(js::undefined),
        );
        out.insert(
            "currentTime".into(),
            nullish(
                live.get("currentTime"),
                get(&cue, "currentTime")
                    .cloned()
                    .unwrap_or_else(js::undefined),
            ),
        );
        out.insert(
            "totalTime".into(),
            nullish(
                live.get("totalTime"),
                get(&cue, "totalTime")
                    .cloned()
                    .unwrap_or_else(js::undefined),
            ),
        );
        Value::Object(out)
    }

    pub(super) fn broadcast_cues(&mut self) {
        let cues = self.get_cues();
        self.ws.broadcast_cues_update(cues);
    }

    pub fn create_cue(&mut self, cue_data: &Value) -> Value {
        let r = self.create_cue_inner(cue_data);
        self.run_deferred();
        r.unwrap_or_else(|e| json!({ "success": false, "error": e }))
    }

    fn create_cue_inner(&mut self, cue_data: &Value) -> Result<Value, String> {
        if get(cue_data, "type").and_then(Value::as_str) == Some("spotify") {
            return Ok(spotify_removed());
        }
        if cue_data.is_null() || js::is_undefined(cue_data) {
            let what = if cue_data.is_null() {
                "null"
            } else {
                "undefined"
            };
            return Err(format!("Cannot read properties of {what} (reading 'type')"));
        }
        let mut data = cue_data.clone();
        let kind = get(&data, "type")
            .and_then(Value::as_str)
            .map(str::to_string);
        if kind.as_deref() == Some("single_file") && jsv::truthy_opt(get(&data, "audioFileId")) {
            let id = get(&data, "audioFileId").cloned().unwrap_or(Value::Null);
            if let Some(af) = self.afm.load_audio_file_metadata(&id)
                && jsv::truthy_opt(af.get("duration"))
                && let Some(o) = data.as_object_mut()
            {
                o.insert("knownDuration".into(), af["duration"].clone());
            }
        }
        if kind.as_deref() == Some("playlist") && jsv::truthy_opt(get(&data, "playlistItems")) {
            match data.get("playlistItems").cloned() {
                Some(Value::Array(items)) => {
                    let mut out = Vec::with_capacity(items.len());
                    for mut item in items {
                        if item.is_null() || js::is_undefined(&item) {
                            let what = if item.is_null() { "null" } else { "undefined" };
                            return Err(format!(
                                "Cannot read properties of {what} (reading 'audioFileId')"
                            ));
                        }
                        if jsv::truthy_opt(get(&item, "audioFileId")) {
                            let id = get(&item, "audioFileId").cloned().unwrap_or(Value::Null);
                            if let Some(af) = self.afm.load_audio_file_metadata(&id)
                                && jsv::truthy_opt(af.get("duration"))
                                && let Some(o) = item.as_object_mut()
                            {
                                o.insert("knownDuration".into(), af["duration"].clone());
                            }
                        }
                        out.push(item);
                    }
                    if let Some(o) = data.as_object_mut() {
                        o.insert("playlistItems".into(), Value::Array(out));
                    }
                }
                Some(Value::String(_)) => {}
                _ => return Err("cueData.playlistItems is not iterable".into()),
            }
        }
        let cue = self.cdm.create_cue(&data)?;
        let cue = self.cdm.add_cue(cue);
        self.broadcast_cues();
        self.schedule_persist_workspace();
        Ok(json!({ "success": true, "cue": cue }))
    }

    pub fn update_cue(&mut self, cue_id: &str, updates: &Value) -> Value {
        let r = self.update_cue_now(cue_id, updates);
        self.run_deferred();
        r
    }

    pub(super) fn update_cue_now(&mut self, cue_id: &str, updates: &Value) -> Value {
        if get(updates, "type").and_then(Value::as_str) == Some("spotify") {
            return spotify_removed();
        }
        let result = match self.cdm.update_cue(&json!(cue_id), updates) {
            Ok(r) => r,
            Err(e) => return json!({ "success": false, "error": e }),
        };
        if success(&result) {
            let u = if jsv::truthy(updates) {
                updates.clone()
            } else {
                json!({})
            };
            self.apply_live_updates(cue_id, &u);
            self.ws.broadcast_cue_update(cue_id, updates);
            self.broadcast_cues();
            self.schedule_persist_workspace();
        }
        result
    }

    fn apply_live_updates(&mut self, cue_id: &str, updates: &Value) {
        let has = |k: &str| updates.as_object().is_some_and(|o| o.contains_key(k));
        if let Some(v @ Value::Number(_)) = updates.get("volume")
            && self.engine.is_playing(cue_id)
        {
            let v = v.clone();
            self.engine.set_cue_volume(cue_id, &v);
        }
        if has("playlistItems") {
            self.shuffle_orders.shift_remove(cue_id);
        }
        if [
            "playlistItems",
            "shufflePlaylist",
            "loop",
            "playlistPlayMode",
            "repeatOnePlaylistItem",
        ]
        .iter()
        .any(|k| has(k))
            && self.engine.is_playing(cue_id)
        {
            self.queue_next_item(cue_id);
        }
        if ["isDuckingTrigger", "enableDucking", "duckingLevel"]
            .iter()
            .any(|k| has(k))
        {
            self.update_ducking();
        }
    }

    /// `handleAudioFileReplaced(audioFile, previous)`.
    pub fn handle_audio_file_replaced(&mut self, audio_file: &Value, previous: &Value) -> Value {
        let af_id = audio_file.get("id").cloned();
        let af_rel = audio_file.get("relativePath").cloned();
        let duration = jsv::or(audio_file.get("duration"), json!(0));
        let prev_rel = get(previous, "relativePath").cloned();
        let mut map_ref = |id: Option<&Value>, rel: Option<&Value>| -> Option<Obj> {
            let matches = strict_eq(id, af_id.as_ref())
                || (prev_rel.as_ref().is_some_and(jsv::truthy)
                    && strict_eq(rel, prev_rel.as_ref()));
            matches.then(|| {
                let mut o = Obj::new();
                o.insert(
                    "audioFileId".into(),
                    af_id.clone().unwrap_or_else(js::undefined),
                );
                o.insert(
                    "relativePath".into(),
                    af_rel.clone().unwrap_or_else(js::undefined),
                );
                o.insert("knownDuration".into(), duration.clone());
                o
            })
        };
        let result = self.cdm.rewrite_audio_references(&mut map_ref);
        self.engine
            .forget_buffer(get(previous, "path").unwrap_or(&Value::Null));
        self.engine
            .forget_buffer(get(audio_file, "path").unwrap_or(&Value::Null));
        if number(result.get("cuesUpdated")) > 0.0 {
            self.schedule_persist_workspace();
        }
        self.broadcast_cues();
        self.run_deferred();
        result
    }

    pub fn reorder_cues(&mut self, order: &Value) -> Value {
        let Some(items) = order.as_array() else {
            return json!({ "success": false, "error": "cueIds must be an array" });
        };
        let ids: Vec<Value> = items
            .iter()
            .map(|e| match e {
                Value::String(_) => e.clone(),
                Value::Object(o) if !js::is_undefined(e) => {
                    o.get("id").cloned().unwrap_or_else(js::undefined)
                }
                _ => js::undefined(),
            })
            .collect();
        let result = self.cdm.reorder_cues(&Value::Array(ids));
        if success(&result) {
            self.broadcast_cues();
            self.schedule_persist_workspace();
        }
        result
    }

    pub fn delete_cue(&mut self, cue_id: &str) -> Value {
        let _ = self.stop_cue_now(cue_id, false);
        let result = self.cdm.delete_cue(&json!(cue_id));
        if success(&result) {
            self.playing_cues.shift_remove(cue_id);
            self.cue_states.shift_remove(cue_id);
            self.shuffle_orders.shift_remove(cue_id);
            self.duck_state.shift_remove(cue_id);
            self.update_ducking();
            self.broadcast_cues();
            self.schedule_persist_workspace();
        }
        self.run_deferred();
        result
    }
}
