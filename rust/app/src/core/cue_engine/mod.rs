//! The cue engine (B3, rust/DECISIONS.md ADR-015): a port of `src/backend/cueManager.js`, on the
//! B1 data layer, in the same structure and the same order of side effects.
//!
//! Differences that come from Rust, not from behavior:
//! - The original is async; this is synchronous. Its per-cue operation queue (`_serialized`)
//!   becomes "one operation at a time" (B2 holds the core behind one lock). Engine events (item
//!   ended, playlist advanced, engine error) arrive as `EngineEvent`s that `pump_engine_events`
//!   handles between operations, as the original handles its callbacks between awaits.
//! - `_queueNextItem` is started without being awaited in the original: its first part runs at
//!   once, the rest (after looking up the next file) later. Here the rest is a `Deferred` that runs
//!   when the current operation is done (`run_deferred`), which is where the original's runs too.
//! - Time is a `Clock`: `Date.now()`, the debounced save and the 100 ms playback-time broadcast.

use std::collections::VecDeque;

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::core::audio_files::AudioFileManager;
use crate::core::clock::Clock;
use crate::core::cues::CueDataManager;
use crate::core::jsv::Obj;

mod cue_edit;
mod events;
mod helpers;
mod lifecycle;
mod playback;
mod playlist;
mod projects;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
mod transport;
mod trigger;

pub use helpers::num;
use helpers::{get, opt_num};
pub(crate) use helpers::{js_max, js_min, strict_eq};

/// How long ducking takes to lower / restore affected cues (legacy app: 1s).
const DEFAULT_DUCK_FADE_MS: f64 = 1000.0;
const AUDIO_ENGINE_CONFIG_KEYS: [&str; 4] = [
    "audioOutputDeviceId",
    "audioOutputChannelCount",
    "audioSampleRate",
    "audioBufferSize",
];

fn spotify_removed() -> Value {
    json!({ "success": false, "error": "Spotify cues are no longer supported" })
}

/// What the audio engine reports back: the three callbacks the original registers.
#[derive(Clone, Debug)]
pub enum EngineEvent {
    /// `setPlaybackEndCallback`: a cue's last voice ended (`completed`) or faded out (`stopped`).
    PlaybackEnd { cue_id: String, reason: String },
    /// `setPlaybackAdvanceCallback`: a playlist moved on into its queued next item.
    Advance { cue_id: String, token: Value },
    /// `setEngineErrorCallback`.
    Error(Value),
}

/// The `AudioPlaybackManager` surface `cueManager.js` uses, call for call. Results are the
/// original's result objects. B4 implements it on cpal; `cue_fakes::FakeEngine` records calls.
pub trait AudioEngine: Send {
    fn init(&mut self, config: &Value);
    fn set_playback_end_callback(&mut self);
    fn set_playback_advance_callback(&mut self);
    fn set_engine_error_callback(&mut self);
    fn is_initialized(&self) -> bool;
    /// `playingCues.keys()`, in the engine's order.
    fn playing_cue_ids(&self) -> Vec<String>;
    fn is_playing(&self, cue_id: &str) -> bool;
    fn apply_audio_config(&mut self, config: &Value) -> Value;
    fn play_cue(&mut self, cue_id: &str, file_path: &Value, options: &Value) -> Value;
    fn stop_cue(&mut self, cue_id: &str, fade_out: bool, seconds: f64) -> Value;
    fn stop_all_cues(&mut self, fade_out: bool, seconds: Option<f64>) -> Value;
    fn pause_cue(&mut self, cue_id: &str) -> Value;
    fn resume_cue(&mut self, cue_id: &str) -> Value;
    fn set_cue_volume(&mut self, cue_id: &str, volume: &Value);
    fn set_cue_duck(&mut self, cue_id: &str, multiplier: f64, seconds: f64);
    fn set_master_volume(&mut self, volume: f64);
    fn master_volume(&self) -> f64;
    fn voice_count(&self, cue_id: &str) -> usize;
    fn clear_next(&mut self, cue_id: &str);
    /// `queueNext(cueId, filePath, opts, stillWanted)`: `still_wanted` answers whether the item
    /// is still the one to queue (the original passes a closure the engine calls).
    fn queue_next(
        &mut self,
        cue_id: &str,
        file_path: &Value,
        options: &Value,
        still_wanted: &mut dyn FnMut() -> bool,
    ) -> bool;
    /// `audioBuffers.delete(path)`.
    fn forget_buffer(&mut self, path: &Value);
    /// `mixer.getStatus().playing` (and `getPlaybackStatus().mixer.playing`).
    fn voices(&self) -> Vec<Value>;
    fn drain_peak_levels(&mut self) -> Obj;
    fn device_id(&self) -> Value;
    fn sample_rate(&self) -> Value;
    fn channel_count(&self) -> Value;
    fn cleanup(&mut self);
    fn take_events(&mut self) -> Vec<EngineEvent>;
    /// `getOutputDevices()` (`GET /api/audio/output-devices`): none unless the engine has devices.
    fn output_devices(&mut self) -> Value {
        Value::Array(Vec::new())
    }
    /// The same list from devices probed outside the core lock (`devices::probe_within`), or with
    /// `None` (the probe was slow) the last known list, without probing here (WO-059).
    fn output_devices_from(
        &mut self,
        probed: Option<Vec<crate::audio::devices::DeviceInfo>>,
    ) -> Value {
        let _ = probed;
        self.output_devices()
    }
    /// For the differential check's driver, to reach its fake engine.
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

/// The `WebSocketManager` calls the cue manager makes.
pub trait Broadcaster: Send {
    fn broadcast(&mut self, message: Value);
    fn broadcast_cues_update(&mut self, cues: Vec<Value>);
    fn broadcast_cue_update(&mut self, cue_id: &str, updates: &Value);
    fn broadcast_cue_status(&mut self, cue_id: &str, status: &str, extra: Option<Obj>);
    fn broadcast_workspace_update(&mut self, workspace: Value);
}

/// `decideItemEnd`'s answer.
#[derive(Clone, Debug)]
pub struct Decision {
    pub action: &'static str,
    pub next_index: Option<f64>,
    /// The order to keep (a JS array value), or `None` (`order: null`).
    pub order: Option<Value>,
}

impl Decision {
    fn to_value(&self) -> Value {
        let mut o = Obj::new();
        o.insert("action".into(), json!(self.action));
        o.insert("nextIndex".into(), opt_num(self.next_index));
        o.insert("order".into(), self.order.clone().unwrap_or(Value::Null));
        Value::Object(o)
    }
}

#[derive(Clone, Debug)]
pub struct Queued {
    pub token: f64,
    pub decision: Decision,
}

/// The part of `_queueNextItem` that runs after its first `await`.
enum Deferred {
    QueueNext {
        cue_id: String,
        token: f64,
        decision: Decision,
        item: Value,
        from_index: Value,
    },
}

pub struct CueManager {
    pub afm: AudioFileManager,
    pub cdm: CueDataManager,
    pub ws: Box<dyn Broadcaster>,
    pub engine: Box<dyn AudioEngine>,
    /// cueId -> what `startCuePlayback` answered (`{ success, playbackInfo }`).
    pub playing_cues: IndexMap<String, Obj>,
    /// cueId -> live state (`status`, `startTime`, ...).
    pub cue_states: IndexMap<String, Obj>,
    pub config: Value,
    pub crossfade_mode: bool,
    pub shuffle_orders: IndexMap<String, Value>,
    pub queued_next: IndexMap<String, Queued>,
    pub queue_token: f64,
    pub duck_state: IndexMap<String, f64>,
    pub rng: Box<dyn FnMut() -> f64 + Send>,
    pub clock: Clock,
    /// `setProjectOpenedListener`: the id of a project just switched to, for the server to act
    /// on after the operation (server.js remembers it as `lastOpenedProjectId`).
    pub opened_project: Option<Value>,
    save_debounce_timer: Option<u64>,
    playback_time_interval: Option<u64>,
    save_debounce_ms: f64,
    pcm_cache_dir: Value,
    deferred: VecDeque<Deferred>,
}

impl CueManager {
    pub fn new(
        afm: AudioFileManager,
        cdm: CueDataManager,
        ws: Box<dyn Broadcaster>,
        engine: Box<dyn AudioEngine>,
        pcm_cache_dir: &str,
        clock: Clock,
    ) -> Self {
        CueManager {
            afm,
            cdm,
            ws,
            engine,
            playing_cues: IndexMap::new(),
            cue_states: IndexMap::new(),
            config: Value::Null,
            crossfade_mode: false,
            shuffle_orders: IndexMap::new(),
            queued_next: IndexMap::new(),
            queue_token: 0.0,
            duck_state: IndexMap::new(),
            rng: Box::new(rand_unit),
            clock,
            opened_project: None,
            save_debounce_timer: None,
            playback_time_interval: None,
            save_debounce_ms: 300.0,
            pcm_cache_dir: json!(pcm_cache_dir),
            deferred: VecDeque::new(),
        }
    }

    fn now(&self) -> f64 {
        self.clock.now()
    }

    fn cfg(&self, key: &str) -> Option<&Value> {
        get(&self.config, key)
    }
}

/// `Math.random()` for the app (the differential check injects its own sequence).
fn rand_unit() -> f64 {
    let bytes = *uuid::Uuid::new_v4().as_bytes();
    let n = u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]);
    (n >> 11) as f64 / (1u64 << 53) as f64
}
