//! The audio engine (B4): `audioPlaybackManager.js` + `workerMixer.js` + `audioEngineWorker.js`
//! on cpal, behind the cue engine's [`AudioEngine`] trait.
//!
//! Threads, as in the original:
//! - the caller (the core, under its lock) runs the `AudioPlaybackManager` and `WorkerMixer`
//!   bookkeeping: what plays, sequence numbers, queued items, the decoded-buffer LRU;
//! - the audio callback (cpal's real-time thread) owns the mixer (`rust/soundboard-mixer`'s port):
//!   it takes commands from a lock-free queue (rtrb), renders, sends advance/complete events back
//!   on another, and every ~40 ms (and after commands) publishes a status report;
//! - a host thread owns the cpal stream (it isn't `Send` on every platform): it opens and closes
//!   it on request, like the worker's `open`/`close`.
//!
//! The callback never blocks: the mixer state sits in a mutex the callback only `try_lock`s (no one
//! else takes it while a stream runs: the core applies commands itself only when no stream does),
//! and the status report is written with `try_lock` too (skipped for one period if the core is
//! reading it). Rendering and status reports don't allocate; applying a play or queue command
//! does (ids, the voice's entry), as the original's worker did.

mod audio_engine;
mod audio_thread;
mod playback;
mod stream;
mod sync;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use rtrb::{Consumer, Producer, RingBuffer};
use serde_json::{Value, json};

use super::devices::Registry;
use crate::core::cue_engine::{EngineEvent, js_max, js_min};
use crate::core::jsv;
use crate::core::lru_cache::LruCache;
use crate::core::soundboard_mixer::{Mixer, VoiceStatus};
use crate::js;
use audio_thread::{AudioEvent, AudioState, Cmd, Report};
use stream::{Dropouts, HostReq, host_thread};

const STATUS_INTERVAL_SEC: f64 = 0.04;
/// How often the dropout counts are logged, when there are any (`DROPOUT_REPORT_INTERVAL_MS`).
const DROPOUT_REPORT_INTERVAL: Duration = Duration::from_secs(5);
/// Automatic reopens after a stream error (WO-025): at most this many within the window, so two
/// apps insisting on different rates for one device don't flip it back and forth for ever.
const MAX_REOPENS: usize = 3;
const REOPEN_WINDOW: Duration = Duration::from_secs(10);
const QUEUE: usize = 4096;
/// Cues the peak lists hold without growing.
const PEAK_CAPACITY: usize = 256;
/// Largest callback the scratch buffer covers without chunking.
const SCRATCH_FRAMES: usize = 8192;

/// `WorkerMixer._cues`' entry: voices, paused, the seq of the cue's latest play.
#[derive(Clone)]
struct CueTrack {
    voices: usize,
    paused: bool,
    seq: u64,
    /// Fading out after a stop: it ends `"stopped"`, not `"completed"` (for WO-066's reconcile).
    stopping: bool,
    /// `posted` once its latest play was posted: a status whose `applied` is at least this
    /// reflects that play (WO-066).
    posted_at: u64,
}

/// `playingCues`' entry (`playbackInfo`).
#[derive(Clone)]
struct PlaybackInfo {
    file_path: Value,
    trim_start_time: Value,
    trim_end_time: Value,
    volume: Value,
    fade_in_time: Value,
    fade_out_time: Value,
    loop_: Value,
    is_paused: bool,
    output_patch: Vec<f64>,
}

#[derive(Clone)]
struct QueuedNext {
    file_path: Value,
    trim_start_time: Value,
    trim_end_time: Value,
    token: Value,
}

#[derive(Clone)]
struct Loaded {
    buffer: Arc<[f32]>,
    sample_rate: u32,
    channels: usize,
    duration_sec: f64,
}

/// The engine: `AudioPlaybackManager` + `WorkerMixer`.
pub struct CpalEngine {
    registry: Registry,
    host: mpsc::Sender<HostReq>,
    state: Option<Arc<Mutex<AudioState>>>,
    cmd_tx: Option<Producer<Cmd>>,
    event_rx: Option<Consumer<AudioEvent>>,
    report: Arc<Mutex<Report>>,
    alive: Arc<AtomicBool>,
    errors: Arc<Mutex<Vec<Value>>>,
    dropouts: Arc<Dropouts>,
    /// When the dropout counts were last logged.
    dropouts_reported_at: Instant,
    /// When the stream was reopened automatically after an error, within `REOPEN_WINDOW`.
    reopens: Vec<Instant>,
    // AudioPlaybackManager
    playing: IndexMap<String, PlaybackInfo>,
    queued_next: std::collections::HashMap<String, QueuedNext>,
    buffers: LruCache<String, Loaded>,
    initialized: bool,
    stream_open: bool,
    init_error: Option<String>,
    sample_rate: Value,
    channel_count: Value,
    buffer_size: Value,
    device_id: Value,
    pcm_cache_dir: Option<String>,
    master: f64,
    // WorkerMixer
    cues: IndexMap<String, CueTrack>,
    seq: u64,
    last_voices: Vec<(VoiceStatus, Option<u64>)>,
    /// Swapped with the status report's peak list at each sync, so the list the audio thread
    /// pushes into always has its capacity (WO-062).
    peak_spare: Vec<(Arc<str>, f64)>,
    peaks: IndexMap<String, f64>,
    mixer_master: f64,
    pending: Vec<EngineEvent>,
    /// Commands pushed to the audio thread (compared with `Report::applied`).
    posted: u64,
    /// `Report::dropped_events` as of the last reconcile (WO-066).
    reconciled_drops: u64,
    /// The stream's callback period, for how long `voices` waits on it.
    period_sec: f64,
}

impl Default for CpalEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn n(v: Option<&Value>) -> f64 {
    v.map_or(f64::NAN, jsv::to_number)
}

fn nullish(v: Option<&Value>) -> bool {
    v.is_none_or(|v| v.is_null() || js::is_undefined(v))
}

/// `a ?? b`.
fn coalesce(v: Option<&Value>, b: Value) -> Value {
    if nullish(v) {
        b
    } else {
        v.cloned().unwrap_or(b)
    }
}

impl CpalEngine {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("audio-host".into())
            .spawn(move || host_thread(rx))
            .expect("starting the audio host thread");
        CpalEngine {
            registry: Registry::new(),
            host: tx,
            state: None,
            cmd_tx: None,
            event_rx: None,
            report: Arc::default(),
            alive: Arc::new(AtomicBool::new(false)),
            errors: Arc::default(),
            dropouts: Arc::default(),
            dropouts_reported_at: Instant::now(),
            reopens: Vec::new(),
            playing: IndexMap::new(),
            queued_next: std::collections::HashMap::new(),
            buffers: LruCache::new(50.0, 512.0 * 1024.0 * 1024.0),
            initialized: false,
            stream_open: false,
            init_error: None,
            sample_rate: json!(48000),
            channel_count: json!(2),
            buffer_size: json!(512),
            device_id: Value::Null,
            pcm_cache_dir: None,
            master: 1.0,
            cues: IndexMap::new(),
            seq: 0,
            last_voices: Vec::new(),
            peak_spare: Vec::new(),
            posted: 0,
            reconciled_drops: 0,
            period_sec: 0.0,
            peaks: IndexMap::new(),
            mixer_master: 1.0,
            pending: Vec::new(),
        }
    }

    fn rate_u32(&self) -> u32 {
        let r = jsv::to_number(&self.sample_rate);
        if r.is_finite() && r > 0.0 {
            r as u32
        } else {
            48000
        }
    }

    fn channels_u16(&self) -> u16 {
        let c = jsv::to_number(&self.channel_count);
        if c.is_finite() && c >= 1.0 {
            c as u16
        } else {
            2
        }
    }

    /// `resolveChannelCount(requested, deviceId)`.
    fn resolve_channels(&mut self, requested: Option<&Value>, device: &Value) -> Value {
        let max = self
            .registry
            .by_id(device)
            .map(|d| f64::from(d.output_channels))
            .filter(|c| *c != 0.0)
            .unwrap_or(2.0);
        let channels = jsv::to_number(&jsv::or(requested, json!(2)));
        jsv::num(js_max(1.0, js_min(channels, max)))
    }

    /// `_applyConfigValues`.
    fn apply_values(&mut self, config: &Value) {
        self.sample_rate = jsv::or(config.get("audioSampleRate"), json!(48000));
        self.buffer_size = jsv::or(config.get("audioBufferSize"), json!(512));
        self.pcm_cache_dir = config
            .get("pcmCacheDir")
            .filter(|v| jsv::truthy(v))
            .and_then(Value::as_str)
            .map(str::to_string);
        let spec = config
            .get("audioOutputDeviceId")
            .cloned()
            .unwrap_or(Value::Null);
        self.device_id = self.registry.resolve(&spec);
        let id = self.device_id.clone();
        self.channel_count = self.resolve_channels(config.get("audioOutputChannelCount"), &id);
    }

    /// `_ensureMixer`.
    fn ensure_mixer(&mut self) {
        let rate = jsv::to_number(&self.sample_rate);
        let channels = jsv::to_number(&self.channel_count);
        if self.state.is_some() {
            self.post(Cmd::Format(Some(rate), Some(channels)));
            return;
        }
        let (cmd_tx, cmd_rx) = RingBuffer::new(QUEUE);
        let (evt_tx, evt_rx) = RingBuffer::new(QUEUE);
        let mut mixer = Mixer::new(rate, channels);
        mixer.set_master_gain(self.mixer_master);
        self.report = Arc::default();
        self.posted = 0;
        let state = AudioState {
            mixer,
            cmds: cmd_rx,
            events: evt_tx,
            play_seqs: std::collections::HashMap::with_capacity(256),
            report: self.report.clone(),
            voice_buf: Vec::with_capacity(256),
            peak_buf: Vec::with_capacity(PEAK_CAPACITY),
            scratch: vec![0.0; SCRATCH_FRAMES * 64],
            frames_since_status: 0.0,
            status_due: false,
            was_active: false,
            applied: 0,
            dropped_events: 0,
        };
        self.state = Some(Arc::new(Mutex::new(state)));
        self.cmd_tx = Some(cmd_tx);
        self.event_rx = Some(evt_rx);
        self.reconciled_drops = 0;
        if let Ok(mut r) = self.report.lock() {
            r.voices.reserve(256);
            r.peaks.reserve(PEAK_CAPACITY);
        }
        self.peak_spare.clear();
        self.peak_spare.reserve(PEAK_CAPACITY);
    }

    /// `WorkerMixer._post`. With no stream running the audio thread isn't there to take the
    /// command, so it is applied here, as the worker would without a stream.
    fn post(&mut self, cmd: Cmd) {
        let Some(tx) = self.cmd_tx.as_mut() else {
            return;
        };
        if tx.push(cmd).is_err() {
            eprintln!("AudioEngine: command queue full; command dropped");
        } else {
            self.posted += 1;
        }
        self.apply_if_no_stream();
    }

    /// With no stream running (never opened, closed, or died with an error) nothing takes the
    /// commands off the queue; the worker applies them regardless of its stream, so do it here.
    fn apply_if_no_stream(&self) {
        if !self.alive.load(Ordering::SeqCst)
            && let Some(state) = &self.state
            && let Ok(mut st) = state.lock()
        {
            st.drain_commands();
            st.publish_status();
        }
    }
}
