//! Triggering a cue: retrigger behavior, starting, new instances, skipping to the next item.

use super::helpers::{
    get, is_playlist, items_len, js_max, nullish, num, num_or0, number, obj, opt_num, order_value,
    order_vec, strict_eq, success,
};
use super::{CueManager, Decision};
use crate::core::jsv::{self, Obj};
use crate::core::{playlist_logic, retrigger_logic};
use serde_json::{Value, json};

impl CueManager {
    // --- Triggering -----------------------------------------------------------------------

    pub(super) fn status_of(&self, cue_id: &str) -> Option<String> {
        self.cue_states
            .get(cue_id)
            .and_then(|s| s.get("status"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// The one entry point for "the operator pressed this cue".
    pub fn trigger_cue(&mut self, cue_id: &str, options: &Value) -> Value {
        let r = self.trigger_cue_now(cue_id, options);
        self.run_deferred();
        r
    }

    pub fn toggle_cue(&mut self, cue_id: &str, options: &Value) -> Value {
        self.trigger_cue(cue_id, options)
    }

    pub(super) fn trigger_cue_now(&mut self, cue_id: &str, options: &Value) -> Value {
        let Some(cue) = self.get_cue(cue_id) else {
            return json!({ "success": false, "error": "Cue not found" });
        };
        let status = self.status_of(cue_id);
        if let Some(status @ ("playing" | "paused")) = status.as_deref() {
            let behavior = jsv::or(
                get(options, "retriggerBehavior"),
                jsv::or(get(&cue, "retriggerBehavior"), json!("restart")),
            );
            let action = retrigger_logic::resolve_retrigger(
                behavior,
                status.to_string(),
                Some(is_playlist(&cue)),
            )
            .unwrap_or_default();
            return self.apply_retrigger_action(&cue, &action, options);
        }
        self.start_cue(cue, options)
    }

    fn with(options: &Value, key: &str, value: Value) -> Value {
        let mut o = options.as_object().cloned().unwrap_or_default();
        o.insert(key.into(), value);
        Value::Object(o)
    }

    pub(super) fn cue_id_of(cue: &Value) -> String {
        jsv::to_js_string(cue.get("id").unwrap_or(&Value::Null))
    }

    fn apply_retrigger_action(&mut self, cue: &Value, action: &str, options: &Value) -> Value {
        let id = Self::cue_id_of(cue);
        match action {
            "restart" => {
                self.stop_cue_playback(&id, &json!(0));
                let Some(c) = self.get_cue(&id) else {
                    return json!({ "success": false, "error": "Cannot read properties of undefined (reading 'type')" });
                };
                self.start_cue(c, &Self::with(options, "noCrossfade", json!(true)))
            }
            "pause" => self.pause_cue(&id),
            "resume" => self.resume_cue(&id),
            "stop" => self.stop_cue_playback(&id, &json!(0)),
            "fade_stop" => {
                let ms = self.fade_out_ms_for(cue);
                self.stop_cue_playback(&id, &num(ms))
            }
            "nothing" => json!({ "success": true, "message": "Cue already playing" }),
            "new_instance" => self.start_new_instance(cue, options),
            "next_item" => self.skip_to_next_item(cue),
            other => {
                json!({ "success": false, "error": format!("Unknown retrigger action: {other}") })
            }
        }
    }

    pub(super) fn fade_out_ms_for(&self, cue: &Value) -> f64 {
        let n = number(get(cue, "fadeOutTime"));
        js_max(0.0, if n.is_nan() || n == 0.0 { 0.0 } else { n })
    }

    pub(super) fn start_cue(&mut self, mut cue: Value, options: &Value) -> Value {
        let id = Self::cue_id_of(&cue);
        if is_playlist(&cue) && items_len(&cue) > 0 {
            cue = self.prepare_playlist_for_start(cue);
        }
        let mut fade_in_override = Value::Null;
        if self.crossfade_mode && !jsv::truthy_opt(get(options, "noCrossfade")) {
            let crossfade_ms = nullish(self.cfg("crossfadeTime"), json!(2000));
            let others: Vec<String> = self
                .active_cue_ids()
                .into_iter()
                .filter(|o| *o != id)
                .collect();
            for other in others {
                self.stop_cue_playback(&other, &crossfade_ms);
            }
            fade_in_override = crossfade_ms;
        }
        let playback = self.start_cue_playback(
            &cue,
            &Self::with(options, "fadeInOverrideMs", fade_in_override),
        );
        if success(&playback) {
            let total = num_or0(get(&cue, "totalTime"));
            self.playing_cues.insert(id.clone(), obj(playback.clone()));
            let mut state = Obj::new();
            state.insert("status".into(), json!("playing"));
            state.insert("startTime".into(), num(self.now()));
            state.insert("currentTime".into(), json!(0));
            state.insert("totalTime".into(), total.clone());
            self.cue_states.insert(id.clone(), state);
            let mut extra = Obj::new();
            extra.insert("currentTime".into(), json!(0));
            extra.insert("totalTime".into(), total);
            for (k, v) in self.playlist_position(&cue) {
                extra.insert(k, v);
            }
            self.ws.broadcast_cue_status(&id, "playing", Some(extra));
            self.update_ducking();
        }
        playback
    }

    fn prepare_playlist_for_start(&mut self, cue: Value) -> Value {
        let id = Self::cue_id_of(&cue);
        let item_count = items_len(&cue) as f64;
        if !jsv::truthy_opt(get(&cue, "shufflePlaylist")) {
            self.shuffle_orders.shift_remove(&id);
            return cue;
        }
        let stored = self.shuffle_orders.get(&id).cloned().unwrap_or(Value::Null);
        if playlist_logic::is_valid_order(stored, item_count).unwrap_or(false) {
            return cue;
        }
        let rng = &mut self.rng;
        let order = match playlist_logic::shuffled_order_with(item_count, &mut || rng()) {
            Ok(o) => o,
            Err(_) => return cue,
        };
        let first = order.first().copied().flatten();
        self.shuffle_orders.insert(id.clone(), order_value(&order));
        let is_cued = self.status_of(&id).as_deref() == Some("cued_next");
        let current = num_or0(get(&cue, "currentPlaylistIndex"));
        if !is_cued && !strict_eq(Some(&opt_num(first)), Some(&current)) {
            let mut u = Obj::new();
            u.insert("currentPlaylistIndex".into(), opt_num(first));
            self.update_cue_now(&id, &Value::Object(u));
            return self.get_cue(&id).unwrap_or(cue);
        }
        cue
    }

    pub(super) fn playlist_position(&self, cue: &Value) -> Obj {
        let mut o = Obj::new();
        if !is_playlist(cue) || items_len(cue) == 0 {
            return o;
        }
        let id = Self::cue_id_of(cue);
        let current = num_or0(get(cue, "currentPlaylistIndex"));
        let next = playlist_logic::peek_next_index(
            items_len(cue) as f64,
            number(Some(&current)),
            jsv::truthy_opt(get(cue, "shufflePlaylist")),
            self.shuffle_orders.get(&id).cloned().unwrap_or(Value::Null),
            jsv::truthy_opt(get(cue, "loop")),
        )
        .unwrap_or(Value::Null);
        o.insert("playlistIndex".into(), current);
        o.insert("nextPlaylistIndex".into(), next);
        o
    }

    fn start_new_instance(&mut self, cue: &Value, options: &Value) -> Value {
        let id = Self::cue_id_of(cue);
        let result = self.start_cue_playback(cue, &Self::with(options, "newInstance", json!(true)));
        if success(&result) {
            let count = self.engine.voice_count(&id);
            let mut extra = Obj::new();
            extra.insert("voiceCount".into(), json!(count));
            for (k, v) in self.playlist_position(cue) {
                extra.insert(k, v);
            }
            self.ws.broadcast_cue_status(&id, "playing", Some(extra));
        }
        result
    }

    pub(super) fn decide(
        &mut self,
        cue: &Value,
        mode: &str,
        repeat_one: bool,
    ) -> Result<Decision, String> {
        let id = Self::cue_id_of(cue);
        let order = order_vec(self.shuffle_orders.get(&id));
        let rng = &mut self.rng;
        let d = playlist_logic::decide_item_end_with(
            items_len(cue) as f64,
            number(Some(&num_or0(get(cue, "currentPlaylistIndex")))),
            mode,
            repeat_one,
            jsv::truthy_opt(get(cue, "loop")),
            jsv::truthy_opt(get(cue, "shufflePlaylist")),
            order,
            &mut || rng(),
        )?;
        Ok(Decision {
            action: d.action,
            next_index: d.next_index,
            order: d.order.as_deref().map(order_value),
        })
    }

    fn skip_to_next_item(&mut self, cue: &Value) -> Value {
        let id = Self::cue_id_of(cue);
        let decision = match self.decide(cue, "continue", false) {
            Ok(d) => d,
            Err(e) => return json!({ "success": false, "error": e }),
        };
        self.stop_cue_playback(&id, &json!(0));
        self.remember_order(&id, decision.order.clone());
        self.set_playlist_index(cue, decision.next_index);
        if decision.action == "finish" {
            return json!({ "success": true, "finished": true });
        }
        match self.get_cue(&id) {
            Some(c) => self.start_cue(c, &json!({ "noCrossfade": true })),
            None => {
                json!({ "success": false, "error": "Cannot read properties of undefined (reading 'type')" })
            }
        }
    }

    pub(super) fn remember_order(&mut self, cue_id: &str, order: Option<Value>) {
        match order {
            Some(o) => {
                self.shuffle_orders.insert(cue_id.to_string(), o);
            }
            None => {
                self.shuffle_orders.shift_remove(cue_id);
            }
        }
    }

    pub(super) fn set_playlist_index(&mut self, cue: &Value, index: Option<f64>) {
        let current = num_or0(get(cue, "currentPlaylistIndex"));
        let index = opt_num(index);
        if !strict_eq(Some(&current), Some(&index)) {
            let id = Self::cue_id_of(cue);
            let mut u = Obj::new();
            u.insert("currentPlaylistIndex".into(), index);
            self.update_cue_now(&id, &Value::Object(u));
        }
    }
}
