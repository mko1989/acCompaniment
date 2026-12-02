//! Playlist navigation, the end of a playlist item and gapless queueing of the next one.

use super::helpers::{
    at, get, is_playlist, items_len, js_max, num, num_or0, number, opt_num, strict_eq, success,
};
use super::{CueManager, Decision, Deferred, Queued};
use crate::core::jsv::{self, Obj};
use crate::core::playlist_logic;
use crate::js;
use serde_json::{Value, json};

impl CueManager {
    // --- Playlist navigation --------------------------------------------------------------

    pub fn navigate_playlist(&mut self, cue_id: &str, direction: &Value) -> Value {
        let r = self.navigate_playlist_now(cue_id, direction);
        self.run_deferred();
        r
    }

    fn navigate_playlist_now(&mut self, cue_id: &str, direction: &Value) -> Value {
        let cue = match self.get_cue(cue_id) {
            Some(c) if is_playlist(&c) => c,
            _ => return json!({ "success": false, "error": "Cue not found or not a playlist" }),
        };
        let current = num_or0(get(&cue, "currentPlaylistIndex"));
        let new_index = playlist_logic::step_index(
            items_len(&cue) as f64,
            number(Some(&current)),
            jsv::to_js_string(direction),
            jsv::truthy_opt(get(&cue, "shufflePlaylist")),
            self.shuffle_orders
                .get(cue_id)
                .cloned()
                .unwrap_or(Value::Null),
        )
        .unwrap_or(Value::Null);
        if !strict_eq(Some(&new_index), Some(&current)) {
            let mut u = Obj::new();
            u.insert("currentPlaylistIndex".into(), new_index.clone());
            self.update_cue_now(cue_id, &Value::Object(u));
            match self.status_of(cue_id).as_deref() {
                Some("playing" | "paused") => {
                    self.stop_cue_playback(cue_id, &json!(0));
                    if let Some(c) = self.get_cue(cue_id) {
                        self.start_cue(c, &json!({ "noCrossfade": true }));
                    }
                }
                Some("cued_next") => {
                    let name =
                        at(get(&cue, "playlistItems"), &new_index).and_then(|i| get(i, "name"));
                    let mut extra = Obj::new();
                    extra.insert("nextItem".into(), jsv::or(name, Value::Null));
                    extra.insert("playlistIndex".into(), new_index.clone());
                    self.ws
                        .broadcast_cue_status(cue_id, "cued_next", Some(extra));
                }
                _ => {}
            }
        }
        let mut r = Obj::new();
        r.insert("success".into(), json!(true));
        r.insert("newIndex".into(), new_index);
        Value::Object(r)
    }

    pub fn jump_to_playlist_item(&mut self, cue_id: &str, index: &Value) -> Value {
        let r = self.jump_now(cue_id, index);
        self.run_deferred();
        r
    }

    fn jump_now(&mut self, cue_id: &str, index: &Value) -> Value {
        let cue = match self.get_cue(cue_id) {
            Some(c) if is_playlist(&c) => c,
            _ => return json!({ "success": false, "error": "Cue not found or not a playlist" }),
        };
        let target = number(Some(index));
        let count = items_len(&cue) as f64;
        if !(target.is_finite() && target.fract() == 0.0) || target < 0.0 || target >= count {
            let max = js_max(0.0, count - 1.0);
            return json!({ "success": false, "error": format!("Item index must be 0-{}", js::number_to_string(max)) });
        }
        let mut u = Obj::new();
        u.insert("currentPlaylistIndex".into(), num(target));
        self.update_cue_now(cue_id, &Value::Object(u));
        match self.status_of(cue_id).as_deref() {
            Some("playing" | "paused") => {
                self.stop_cue_playback(cue_id, &json!(0));
                if let Some(c) = self.get_cue(cue_id) {
                    self.start_cue(c, &json!({ "noCrossfade": true }));
                }
            }
            Some("cued_next") => {
                let name =
                    at(get(&cue, "playlistItems"), &num(target)).and_then(|i| get(i, "name"));
                let mut extra = Obj::new();
                extra.insert("nextItem".into(), jsv::or(name, Value::Null));
                extra.insert("playlistIndex".into(), num(target));
                self.ws
                    .broadcast_cue_status(cue_id, "cued_next", Some(extra));
            }
            _ => {}
        }
        json!({ "success": true, "newIndex": num(target) })
    }

    // --- Playback end, playlists ----------------------------------------------------------

    pub(super) fn handle_cue_playback_complete(&mut self, cue_id: &str, reason: &str) {
        let Some(cue) = self.get_cue(cue_id) else {
            return;
        };
        self.playing_cues.shift_remove(cue_id);
        if reason == "completed" && is_playlist(&cue) && items_len(&cue) > 0 {
            self.handle_playlist_item_end(&cue);
            return;
        }
        let total = num_or0(get(&cue, "totalTime"));
        let mut state = Obj::new();
        state.insert("status".into(), json!(reason));
        state.insert("currentTime".into(), total.clone());
        state.insert("totalTime".into(), total);
        state.insert("completedAt".into(), num(self.now()));
        self.cue_states.insert(cue_id.to_string(), state);
        self.ws.broadcast_cue_status(cue_id, reason, None);
        self.update_ducking();
    }

    fn item_end_decision(&mut self, cue: &Value) -> Result<Decision, String> {
        let mode = jsv::to_js_string(&jsv::or(get(cue, "playlistPlayMode"), json!("continue")));
        let repeat_one = jsv::truthy_opt(get(cue, "repeatOnePlaylistItem"));
        self.decide(cue, &mode, repeat_one)
    }

    /// Gapless playlists (WO-006): queue the item that will follow the playing one.
    pub(super) fn queue_next_item(&mut self, cue_id: &str) {
        self.queue_token += 1.0;
        let token = self.queue_token;
        self.queued_next.shift_remove(cue_id);
        self.engine.clear_next(cue_id);
        let Some(cue) = self.get_cue(cue_id) else {
            return;
        };
        if !is_playlist(&cue) || items_len(&cue) == 0 || !self.engine.is_playing(cue_id) {
            return;
        }
        let from_index = num_or0(get(&cue, "currentPlaylistIndex"));
        let Ok(decision) = self.item_end_decision(&cue) else {
            return;
        };
        if decision.action != "play" {
            return;
        }
        let item = decision
            .next_index
            .and_then(|i| at(get(&cue, "playlistItems"), &num(i)))
            .cloned()
            .unwrap_or_else(js::undefined);
        if !jsv::truthy(&item) {
            return;
        }
        self.deferred.push_back(Deferred::QueueNext {
            cue_id: cue_id.to_string(),
            token,
            decision,
            item,
            from_index,
        });
    }

    fn queue_next_rest(
        &mut self,
        cue_id: String,
        token: f64,
        decision: Decision,
        item: Value,
        from_index: Value,
    ) {
        let rel = jsv::to_js_string(get(&item, "relativePath").unwrap_or(&js::undefined()));
        let Some(af) = self.afm.get_audio_file_by_path(&rel) else {
            return;
        };
        self.queued_next
            .insert(cue_id.clone(), Queued { token, decision });
        let path = af.get("path").cloned().unwrap_or_else(js::undefined);
        let mut opts = Obj::new();
        opts.insert("trimStartTime".into(), num_or0(get(&item, "trimStartTime")));
        opts.insert(
            "trimEndTime".into(),
            jsv::or(get(&item, "trimEndTime"), Value::Null),
        );
        opts.insert("token".into(), num(token));
        let queued_map = &self.queued_next;
        let cdm = &self.cdm;
        let id_value = json!(cue_id);
        let mut still_wanted = || {
            queued_map.get(&cue_id).is_some_and(|q| q.token == token)
                && strict_eq(
                    Some(&num_or0(
                        cdm.get_cue(&id_value)
                            .and_then(|c| get(c, "currentPlaylistIndex")),
                    )),
                    Some(&from_index),
                )
        };
        let queued =
            self.engine
                .queue_next(&cue_id, &path, &Value::Object(opts), &mut still_wanted);
        if !queued
            && self
                .queued_next
                .get(&cue_id)
                .is_some_and(|q| q.token == token)
        {
            self.queued_next.shift_remove(&cue_id);
        }
    }

    /// Runs the parts of operations the original runs after the operation itself (see the top).
    pub fn run_deferred(&mut self) {
        while let Some(d) = self.deferred.pop_front() {
            match d {
                Deferred::QueueNext {
                    cue_id,
                    token,
                    decision,
                    item,
                    from_index,
                } => {
                    self.queue_next_rest(cue_id, token, decision, item, from_index);
                }
            }
        }
    }

    pub(super) fn handle_playlist_advance(&mut self, cue_id: &str, token: &Value) {
        let Some(queued) = self.queued_next.get(cue_id).cloned() else {
            return;
        };
        if !strict_eq(Some(&num(queued.token)), Some(token)) {
            return;
        }
        self.queued_next.shift_remove(cue_id);
        let decision = queued.decision;
        self.remember_order(cue_id, decision.order.clone());
        let Some(cue) = self.get_cue(cue_id) else {
            return;
        };
        self.set_playlist_index(&cue, decision.next_index);
        let Some(cue) = self.get_cue(cue_id) else {
            return;
        };
        let start = self.now();
        let total = num_or0(get(&cue, "totalTime"));
        let mut state = Obj::new();
        state.insert("status".into(), json!("playing"));
        state.insert("startTime".into(), num(start));
        state.insert("currentTime".into(), json!(0));
        state.insert("totalTime".into(), total.clone());
        self.cue_states.insert(cue_id.to_string(), state);
        if self.playing_cues.contains_key(cue_id) {
            let item = decision
                .next_index
                .and_then(|i| at(get(&cue, "playlistItems"), &num(i)))
                .cloned();
            let af = match item.filter(jsv::truthy) {
                Some(item) => {
                    let rel =
                        jsv::to_js_string(get(&item, "relativePath").unwrap_or(&js::undefined()));
                    self.afm.get_audio_file_by_path(&rel)
                }
                None => None,
            };
            if let Some(info) = self.playing_cues.get_mut(cue_id) {
                let af = af.unwrap_or_default();
                info.insert("startTime".into(), num(start));
                info.insert("duration".into(), jsv::or(af.get("duration"), json!(0)));
                info.insert(
                    "audioFileId".into(),
                    af.get("id").cloned().unwrap_or_else(js::undefined),
                );
                info.insert(
                    "filePath".into(),
                    af.get("path").cloned().unwrap_or_else(js::undefined),
                );
            }
        }
        let mut extra = Obj::new();
        extra.insert("currentTime".into(), json!(0));
        extra.insert("totalTime".into(), total);
        for (k, v) in self.playlist_position(&cue) {
            extra.insert(k, v);
        }
        self.ws.broadcast_cue_status(cue_id, "playing", Some(extra));
        self.queue_next_item(cue_id);
    }

    fn handle_playlist_item_end(&mut self, cue: &Value) {
        let id = Self::cue_id_of(cue);
        self.queued_next.shift_remove(&id);
        let Ok(decision) = self.item_end_decision(cue) else {
            return;
        };
        self.remember_order(&id, decision.order.clone());
        self.set_playlist_index(cue, decision.next_index);
        if decision.action == "finish" {
            self.cue_states.shift_remove(&id);
            self.ws.broadcast_cue_status(&id, "completed", None);
            self.update_ducking();
            return;
        }
        if decision.action == "cue" {
            let next = decision
                .next_index
                .and_then(|i| at(get(cue, "playlistItems"), &num(i)));
            let name = next.and_then(|n| get(n, "name")).cloned();
            let mut state = Obj::new();
            state.insert("status".into(), json!("cued_next"));
            state.insert("currentTime".into(), json!(0));
            state.insert("totalTime".into(), json!(0));
            self.cue_states.insert(id.clone(), state);
            let mut extra = Obj::new();
            extra.insert("nextItem".into(), jsv::or(name.as_ref(), Value::Null));
            extra.insert("playlistIndex".into(), opt_num(decision.next_index));
            self.ws.broadcast_cue_status(&id, "cued_next", Some(extra));
            self.update_ducking();
            return;
        }
        let Some(c) = self.get_cue(&id) else { return };
        let result = self.start_cue(
            c,
            &json!({ "source": "playlist_advance", "noCrossfade": true }),
        );
        if !success(&result) {
            self.cue_states.shift_remove(&id);
            self.ws.broadcast_cue_status(&id, "stopped", None);
            self.update_ducking();
        }
    }
}
