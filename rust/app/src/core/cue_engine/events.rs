//! Engine events, timers, playback status, master volume, cleanup and the debug state.

use super::helpers::num;
use super::{CueManager, EngineEvent};
use crate::core::clock::TimerKind;
use crate::core::jsv::{self, Obj};
use crate::js;
use indexmap::IndexMap;
use serde_json::{Value, json};

impl CueManager {
    // --- Engine events, status, master volume, cleanup ------------------------------------

    /// Handles what the engine reported (the original's callbacks).
    pub fn pump_engine_events(&mut self) {
        loop {
            let events = self.engine.take_events();
            if events.is_empty() {
                break;
            }
            for event in events {
                match event {
                    EngineEvent::PlaybackEnd { cue_id, reason } => {
                        self.handle_cue_playback_complete(&cue_id, &reason);
                    }
                    EngineEvent::Advance { cue_id, token } => {
                        self.handle_playlist_advance(&cue_id, &token);
                    }
                    EngineEvent::Error(payload) => {
                        self.ws
                            .broadcast(json!({ "type": "audio-engine-error", "payload": payload }));
                    }
                }
                self.run_deferred();
            }
        }
    }

    /// Runs every timer due within `ms` (the fake clock's `advance`).
    pub fn advance_clock(&mut self, ms: f64) {
        let target = self.now() + ms;
        while let Some(kind) = self.clock.take_due(target) {
            self.run_timer(kind);
        }
        self.clock.set_now(target);
    }

    /// Runs every timer due now (the real clock, polled by the server).
    pub fn run_due_timers(&mut self) {
        let now = self.now();
        while let Some(kind) = self.clock.take_due(now) {
            self.run_timer(kind);
        }
    }

    fn run_timer(&mut self, kind: TimerKind) {
        match kind {
            TimerKind::SaveDebounce => self.on_save_debounce(),
            TimerKind::PlaybackTime => self.playback_time_tick(),
        }
        self.run_deferred();
    }

    pub fn get_playback_status(&self) -> Value {
        let mut status = Obj::new();
        status.insert(
            "playingCues".into(),
            Value::Array(self.playing_cues.keys().map(|k| json!(k)).collect()),
        );
        status.insert("totalPlaying".into(), json!(self.playing_cues.len()));
        let mut states = Obj::new();
        for (k, v) in &self.cue_states {
            states.insert(k.clone(), Value::Object(v.clone()));
        }
        jsv::js_order(&mut states);
        status.insert("cueStates".into(), Value::Object(states));
        status.insert("masterVolume".into(), num(self.engine.master_volume()));
        status.insert("crossfadeMode".into(), json!(self.crossfade_mode));
        status.insert(
            "engine".into(),
            json!({
                "deviceId": self.engine.device_id(),
                "sampleRate": self.engine.sample_rate(),
                "channelCount": self.engine.channel_count(),
            }),
        );
        let voices: Vec<Value> = self
            .engine
            .voices()
            .into_iter()
            .map(|v| {
                let mut o = Obj::new();
                for (to, from) in [
                    ("cueId", "cueId"),
                    ("voiceId", "voiceId"),
                    ("isPaused", "isPaused"),
                    ("isFadingIn", "isFadingIn"),
                    ("isFadingOut", "isFadingOut"),
                    ("isDucked", "isDucked"),
                    ("duckGain", "duckGain"),
                    ("gain", "currentGain"),
                    ("volume", "volume"),
                    ("positionSec", "positionSec"),
                    ("trimStartSec", "trimStartSec"),
                    ("trimEndSec", "trimEndSec"),
                    ("outputPatch", "outputPatch"),
                ] {
                    o.insert(
                        to.into(),
                        v.get(from).cloned().unwrap_or_else(js::undefined),
                    );
                }
                Value::Object(o)
            })
            .collect();
        status.insert("voices".into(), Value::Array(voices));
        Value::Object(status)
    }

    pub fn set_master_volume(&mut self, volume: &Value) -> Value {
        let Some(v) = volume.as_f64() else {
            return json!({ "success": false, "error": "volume must be a number" });
        };
        self.engine.set_master_volume(v);
        let applied = num(self.engine.master_volume());
        self.ws.broadcast(
            json!({ "type": "master-volume-updated", "payload": { "volume": applied } }),
        );
        json!({ "success": true, "volume": applied })
    }

    pub fn get_master_volume(&self) -> f64 {
        self.engine.master_volume()
    }

    pub fn cleanup(&mut self) {
        self.stop_all_cues(Some(&json!("stop")));
        self.engine.cleanup();
        if let Some(id) = self.playback_time_interval.take() {
            self.clock.clear(id);
        }
        self.flush_persist_workspace();
        self.run_deferred();
    }

    /// The live state the differential check compares (`rust/scripts/drive-data.js`).
    pub fn debug_state(&self) -> Value {
        let map = |m: &IndexMap<String, Value>| {
            let mut o = Obj::new();
            for (k, v) in m {
                o.insert(k.clone(), v.clone());
            }
            Value::Object(o)
        };
        let mut playing = Obj::new();
        for (k, v) in &self.playing_cues {
            playing.insert(k.clone(), Value::Object(v.clone()));
        }
        let mut queued = Obj::new();
        for (k, q) in &self.queued_next {
            queued.insert(
                k.clone(),
                json!({ "token": num(q.token), "decision": q.decision.to_value() }),
            );
        }
        let mut duck = Obj::new();
        for (k, v) in &self.duck_state {
            duck.insert(k.clone(), num(*v));
        }
        json!({
            "status": self.get_playback_status(),
            "playingCues": playing,
            "shuffleOrders": map(&self.shuffle_orders),
            "queuedNext": queued,
            "queueToken": num(self.queue_token),
            "duckState": duck,
            "crossfadeMode": self.crossfade_mode,
            "config": self.config,
            "timers": self.clock.pending().into_iter()
                .map(|(due, interval)| json!({ "due": num(due), "interval": interval.map_or(Value::Null, num) }))
                .collect::<Vec<_>>(),
            "now": num(self.now()),
        })
    }
}
