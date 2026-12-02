//! Stopping, pausing and resuming cues.

use super::CueManager;
use super::helpers::{js_max, nullish, num, number, success};
use crate::core::jsv;
use serde_json::{Value, json};

impl CueManager {
    // --- Stopping -------------------------------------------------------------------------

    pub fn stop_cue(&mut self, cue_id: &str, fade_out: bool) -> Value {
        let r = self.stop_cue_now(cue_id, fade_out);
        self.run_deferred();
        r
    }

    pub(super) fn stop_cue_now(&mut self, cue_id: &str, fade_out: bool) -> Value {
        let Some(cue) = self.get_cue(cue_id) else {
            return json!({ "success": false, "error": "Cue not found" });
        };
        let ms = if fade_out {
            self.fade_out_ms_for(&cue)
        } else {
            0.0
        };
        self.stop_cue_playback(cue_id, &num(ms))
    }

    /// `stopAllCues(behavior)`. No playlist moves on afterwards, fading out or not (WO-072).
    pub fn stop_all_cues(&mut self, behavior: Option<&Value>) -> Value {
        self.queued_next.clear();
        let effective = jsv::or(
            behavior,
            jsv::or(self.cfg("defaultStopAllBehavior"), json!("stop")),
        );
        let fade_out = effective.as_str() == Some("fade_out_and_stop");
        let fade_ms = nullish(self.cfg("defaultStopAllFadeOutTime"), json!(1500));
        let seconds = fade_out.then(|| js_max(0.0, number(Some(&fade_ms))) / 1000.0);
        let result = self.engine.stop_all_cues(fade_out, seconds);
        if success(&result) {
            let results = result
                .get("results")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for r in &results {
                if jsv::truthy_opt(r.get("fading")) {
                    continue;
                }
                let id = jsv::to_js_string(r.get("cueId").unwrap_or(&Value::Null));
                self.playing_cues.shift_remove(&id);
                self.cue_states.shift_remove(&id);
                self.ws.broadcast_cue_status(&id, "stopped", None);
            }
            let cued: Vec<String> = self
                .cue_states
                .iter()
                .filter(|(_, s)| s.get("status").and_then(Value::as_str) == Some("cued_next"))
                .map(|(k, _)| k.clone())
                .collect();
            for id in cued {
                self.cue_states.shift_remove(&id);
                self.ws.broadcast_cue_status(&id, "stopped", None);
            }
            if !fade_out {
                self.playing_cues.clear();
                self.cue_states.clear();
            }
            self.update_ducking();
        }
        result
    }

    /// `stopAllCues` as an operation of its own (runs what it deferred).
    pub fn stop_all(&mut self, behavior: Option<&Value>) -> Value {
        let r = self.stop_all_cues(behavior);
        self.run_deferred();
        r
    }

    pub(super) fn stop_cue_playback(&mut self, cue_id: &str, fade_out_ms: &Value) -> Value {
        self.queued_next.shift_remove(cue_id);
        let n = number(Some(fade_out_ms));
        let fade_ms = js_max(0.0, if n.is_nan() || n == 0.0 { 0.0 } else { n });
        let result = self
            .engine
            .stop_cue(cue_id, fade_ms > 0.0, fade_ms / 1000.0);
        let is_fading = jsv::truthy_opt(result.get("fading"));
        if success(&result) && !is_fading {
            let had_state =
                self.playing_cues.contains_key(cue_id) || self.cue_states.contains_key(cue_id);
            self.playing_cues.shift_remove(cue_id);
            self.cue_states.shift_remove(cue_id);
            if had_state {
                self.ws.broadcast_cue_status(cue_id, "stopped", None);
            }
            self.update_ducking();
        }
        result
    }

    // --- Pause / resume -------------------------------------------------------------------

    pub(super) fn pause_cue(&mut self, cue_id: &str) -> Value {
        let has_state = self.cue_states.contains_key(cue_id);
        let result = self.engine.pause_cue(cue_id);
        if !success(&result) || !has_state {
            return if success(&result) {
                json!({ "success": false, "error": "Cue not playing" })
            } else {
                result
            };
        }
        let now = self.now();
        if let Some(state) = self.cue_states.get_mut(cue_id) {
            state.insert("status".into(), json!("paused"));
            state.insert("pausedAt".into(), num(now));
        }
        self.ws.broadcast_cue_status(cue_id, "paused", None);
        self.update_ducking();
        json!({ "success": true, "status": "paused" })
    }

    pub(super) fn resume_cue(&mut self, cue_id: &str) -> Value {
        let has_state = self.cue_states.contains_key(cue_id);
        let result = self.engine.resume_cue(cue_id);
        if !success(&result) || !has_state {
            return if success(&result) {
                json!({ "success": false, "error": "Cue not paused" })
            } else {
                result
            };
        }
        let now = self.now();
        if let Some(state) = self.cue_states.get_mut(cue_id) {
            state.insert("status".into(), json!("playing"));
            state.insert("resumedAt".into(), num(now));
        }
        self.ws.broadcast_cue_status(cue_id, "playing", None);
        self.update_ducking();
        json!({ "success": true, "status": "playing" })
    }

    pub fn toggle_pause_cue(&mut self, cue_id: &str) -> Value {
        let r = if self.get_cue(cue_id).is_none() {
            json!({ "success": false, "error": "Cue not found" })
        } else {
            match self.status_of(cue_id).as_deref() {
                Some("playing") => self.pause_cue(cue_id),
                Some("paused") => self.resume_cue(cue_id),
                _ => json!({ "success": false, "error": "Cue not playing" }),
            }
        };
        self.run_deferred();
        r
    }

    /// "Make this cue play" (Companion's Play Cue), whatever its retrigger behavior (WO-008).
    pub fn play_cue(&mut self, cue_id: &str, options: &Value) -> Value {
        let r = match self.status_of(cue_id).as_deref() {
            Some("playing") => json!({ "success": true, "message": "Cue already playing" }),
            Some("paused") => self.resume_cue(cue_id),
            _ => self.trigger_cue_now(cue_id, options),
        };
        self.run_deferred();
        r
    }
}
