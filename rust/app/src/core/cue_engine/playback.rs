//! Ducking, crossfade mode and starting a cue's playback in the engine.

use super::helpers::{at, get, items_len, js_max, js_min, nullish, num, num_or0, number, success};
use super::{CueManager, DEFAULT_DUCK_FADE_MS};
use crate::core::jsv::{self, Obj};
use crate::js;
use serde_json::{Value, json};

impl CueManager {
    // --- Ducking --------------------------------------------------------------------------

    fn duck_multiplier_for(&self, cue_id: &str) -> f64 {
        let Some(cue) = self.raw_cue(cue_id) else {
            return 1.0;
        };
        if !jsv::truthy_opt(get(cue, "enableDucking")) {
            return 1.0;
        }
        let mut strongest: Option<f64> = None;
        for (other_id, state) in &self.cue_states {
            if other_id == cue_id || state.get("status").and_then(Value::as_str) != Some("playing")
            {
                continue;
            }
            if !self.engine.is_playing(other_id) {
                continue;
            }
            let Some(other) = self.raw_cue(other_id) else {
                continue;
            };
            if !jsv::truthy_opt(get(other, "isDuckingTrigger")) {
                continue;
            }
            let level = js_min(
                100.0,
                js_max(
                    0.0,
                    number(Some(&nullish(get(other, "duckingLevel"), json!(80)))),
                ),
            );
            strongest = Some(match strongest {
                None => level,
                Some(s) => js_max(s, level),
            });
        }
        match strongest {
            None => 1.0,
            Some(s) => 1.0 - s / 100.0,
        }
    }

    pub(super) fn update_ducking(&mut self) {
        let playing = self.active_cue_ids();
        let stale: Vec<String> = self
            .duck_state
            .keys()
            .filter(|k| !playing.contains(k))
            .cloned()
            .collect();
        for k in stale {
            self.duck_state.shift_remove(&k);
        }
        for cue_id in playing {
            let target = self.duck_multiplier_for(&cue_id);
            let current = self.duck_state.get(&cue_id).copied().unwrap_or(1.0);
            if (target - current).abs() > 1e-9 {
                let secs = self.duck_fade_seconds();
                self.engine.set_cue_duck(&cue_id, target, secs);
                self.duck_state.insert(cue_id, target);
            }
        }
    }

    fn duck_fade_seconds(&self) -> f64 {
        let ms = nullish(self.cfg("duckingFadeTime"), num(DEFAULT_DUCK_FADE_MS));
        js_max(0.0, number(Some(&ms))) / 1000.0
    }

    // --- Crossfade mode -------------------------------------------------------------------

    pub fn set_crossfade_mode(&mut self, enabled: &Value) -> Value {
        self.crossfade_mode = jsv::truthy(enabled);
        self.ws.broadcast(json!({
            "type": "crossfade-mode-updated",
            "payload": { "enabled": self.crossfade_mode },
        }));
        json!({ "success": true, "enabled": self.crossfade_mode })
    }

    pub fn get_crossfade_mode(&self) -> bool {
        self.crossfade_mode
    }

    pub(super) fn start_cue_playback(&mut self, cue: &Value, options: &Value) -> Value {
        let id = Self::cue_id_of(cue);
        let mut file_path: Option<Value> = None;
        let mut audio_file: Option<Obj> = None;
        let kind = get(cue, "type").and_then(Value::as_str);
        if kind == Some("single_file") && jsv::truthy_opt(get(cue, "relativePath")) {
            let rel = jsv::to_js_string(&cue["relativePath"]);
            audio_file = self.afm.get_audio_file_by_path(&rel);
            if let Some(af) = &audio_file {
                file_path = Some(af.get("path").cloned().unwrap_or_else(js::undefined));
            }
        }
        let index = num_or0(get(cue, "currentPlaylistIndex"));
        if kind == Some("playlist")
            && items_len(cue) > 0
            && let Some(item) = at(get(cue, "playlistItems"), &index).filter(|i| jsv::truthy(i))
        {
            let rel = jsv::to_js_string(get(item, "relativePath").unwrap_or(&js::undefined()));
            audio_file = self.afm.get_audio_file_by_path(&rel);
            if let Some(af) = &audio_file {
                file_path = Some(af.get("path").cloned().unwrap_or_else(js::undefined));
            }
        }
        let Some(file_path) = file_path.filter(jsv::truthy) else {
            return json!({ "success": false, "error": "Audio file not found" });
        };
        let volume = match get(cue, "volume") {
            Some(v @ Value::Number(_)) => v.clone(),
            _ => json!(1.0),
        };
        let fade_in_ms = nullish(
            get(options, "fadeInOverrideMs"),
            nullish(get(cue, "fadeInTime"), json!(0)),
        );
        let empty = json!({});
        let trim_source = if kind == Some("playlist") {
            at(get(cue, "playlistItems"), &index)
                .filter(|i| jsv::truthy(i))
                .unwrap_or(&empty)
        } else {
            cue
        };
        let duck_gain = self.duck_multiplier_for(&id);
        let mut po = Obj::new();
        po.insert("volume".into(), volume.clone());
        po.insert(
            "fadeInTime".into(),
            num(js_max(0.0, number(Some(&fade_in_ms))) / 1000.0),
        );
        po.insert(
            "fadeOutTime".into(),
            num(number(Some(&num_or0(get(cue, "fadeOutTime")))) / 1000.0),
        );
        po.insert(
            "trimStartTime".into(),
            num_or0(get(trim_source, "trimStartTime")),
        );
        po.insert(
            "trimEndTime".into(),
            jsv::or(get(trim_source, "trimEndTime"), Value::Null),
        );
        po.insert(
            "loop".into(),
            json!(if kind == Some("playlist") {
                false
            } else {
                jsv::truthy_opt(get(cue, "loop"))
            }),
        );
        po.insert(
            "outputPatch".into(),
            get(cue, "outputPatch")
                .cloned()
                .unwrap_or_else(js::undefined),
        );
        po.insert("duckGain".into(), num(duck_gain));
        po.insert(
            "newInstance".into(),
            json!(jsv::truthy_opt(get(options, "newInstance"))),
        );
        let result = self.engine.play_cue(&id, &file_path, &Value::Object(po));
        if !success(&result) {
            return result;
        }
        self.duck_state.insert(id.clone(), duck_gain);
        let af = audio_file.unwrap_or_default();
        let mut info = Obj::new();
        info.insert("cueId".into(), json!(id));
        info.insert("startTime".into(), num(self.now()));
        info.insert("duration".into(), jsv::or(af.get("duration"), json!(0)));
        info.insert("volume".into(), volume);
        info.insert("fadeInTime".into(), fade_in_ms);
        info.insert("fadeOutTime".into(), num_or0(get(cue, "fadeOutTime")));
        info.insert(
            "source".into(),
            jsv::or(get(options, "source"), json!("unknown")),
        );
        info.insert(
            "audioFileId".into(),
            af.get("id").cloned().unwrap_or_else(js::undefined),
        );
        info.insert("filePath".into(), file_path);
        if kind == Some("playlist") {
            self.queue_next_item(&id);
        }
        json!({ "success": true, "playbackInfo": info })
    }
}
