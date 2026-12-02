//! A cue manager for unit tests: a data directory of its own, an engine that plays nothing and
//! a broadcaster that keeps what it was asked to send.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{AudioEngine, Broadcaster, CueManager, EngineEvent};
use crate::core::audio_files::AudioFileManager;
use crate::core::clock::Clock;
use crate::core::cues::CueDataManager;
use crate::core::jsv::{self, Obj};
use crate::core::paths::PathManager;

/// A data directory of its own, removed when the test is done.
pub struct TempData(pub String);

impl TempData {
    pub fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("accompaniment-cm-{}", jsv::random_uuid()));
        TempData(dir.to_string_lossy().into_owned())
    }
}

impl Drop for TempData {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the broadcaster was asked to send, as `(kind, payload)`.
pub type Sent = Arc<Mutex<Vec<(String, Value)>>>;

struct RecordingBroadcaster(Sent);

impl RecordingBroadcaster {
    fn push(&mut self, kind: &str, payload: Value) {
        if let Ok(mut sent) = self.0.lock() {
            sent.push((kind.into(), payload));
        }
    }
}

impl Broadcaster for RecordingBroadcaster {
    fn broadcast(&mut self, message: Value) {
        self.push("message", message);
    }
    fn broadcast_cues_update(&mut self, cues: Vec<Value>) {
        self.push("cues", Value::Array(cues));
    }
    fn broadcast_cue_update(&mut self, cue_id: &str, updates: &Value) {
        self.push("cue", json!({ "cueId": cue_id, "updates": updates }));
    }
    fn broadcast_cue_status(&mut self, cue_id: &str, status: &str, _extra: Option<Obj>) {
        self.push("status", json!({ "cueId": cue_id, "status": status }));
    }
    fn broadcast_workspace_update(&mut self, workspace: Value) {
        self.push("workspace", workspace);
    }
}

/// An engine with nothing playing that says yes to everything.
struct SilentEngine;

impl AudioEngine for SilentEngine {
    fn init(&mut self, _config: &Value) {}
    fn set_playback_end_callback(&mut self) {}
    fn set_playback_advance_callback(&mut self) {}
    fn set_engine_error_callback(&mut self) {}
    fn is_initialized(&self) -> bool {
        true
    }
    fn playing_cue_ids(&self) -> Vec<String> {
        Vec::new()
    }
    fn is_playing(&self, _cue_id: &str) -> bool {
        false
    }
    fn apply_audio_config(&mut self, _config: &Value) -> Value {
        json!({ "success": true })
    }
    fn play_cue(&mut self, _cue_id: &str, _file_path: &Value, _options: &Value) -> Value {
        json!({ "success": true })
    }
    fn stop_cue(&mut self, _cue_id: &str, _fade_out: bool, _seconds: f64) -> Value {
        json!({ "success": true, "fading": false })
    }
    fn stop_all_cues(&mut self, _fade_out: bool, _seconds: Option<f64>) -> Value {
        json!({ "success": true, "results": [] })
    }
    fn pause_cue(&mut self, _cue_id: &str) -> Value {
        json!({ "success": true })
    }
    fn resume_cue(&mut self, _cue_id: &str) -> Value {
        json!({ "success": true })
    }
    fn set_cue_volume(&mut self, _cue_id: &str, _volume: &Value) {}
    fn set_cue_duck(&mut self, _cue_id: &str, _multiplier: f64, _seconds: f64) {}
    fn set_master_volume(&mut self, _volume: f64) {}
    fn master_volume(&self) -> f64 {
        1.0
    }
    fn voice_count(&self, _cue_id: &str) -> usize {
        0
    }
    fn clear_next(&mut self, _cue_id: &str) {}
    fn queue_next(
        &mut self,
        _cue_id: &str,
        _file_path: &Value,
        _options: &Value,
        _still_wanted: &mut dyn FnMut() -> bool,
    ) -> bool {
        true
    }
    fn forget_buffer(&mut self, _path: &Value) {}
    fn voices(&self) -> Vec<Value> {
        Vec::new()
    }
    fn drain_peak_levels(&mut self) -> Obj {
        Obj::new()
    }
    fn device_id(&self) -> Value {
        json!("default")
    }
    fn sample_rate(&self) -> Value {
        json!(48000)
    }
    fn channel_count(&self) -> Value {
        json!(2)
    }
    fn cleanup(&mut self) {}
    fn take_events(&mut self) -> Vec<EngineEvent> {
        Vec::new()
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A cue manager on `data`, started up as the server starts it, and what it broadcasts.
pub fn manager(data: &TempData) -> (CueManager, Sent) {
    let pm = PathManager::new(&data.0);
    let sent = Sent::default();
    let mut cm = CueManager::new(
        AudioFileManager::new(&pm),
        CueDataManager::new(&pm),
        Box::new(RecordingBroadcaster(sent.clone())),
        Box::new(SilentEngine),
        &pm.pcm_cache_dir,
        Clock::fake(0.0),
    );
    cm.set_config(json!({}));
    cm.initialize().expect("initialize");
    (cm, sent)
}
