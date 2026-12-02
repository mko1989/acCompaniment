//! The Rust port of `src/backend/soundboardMixer.js` (through `rust/shims/soundboard-mixer/`).
//!
//! [`Mixer`] is the real-time mixer the audio engine will use; [`run_mixer`] is the deterministic
//! driver the shim exposes for recording. The port keeps the original's number semantics on
//! purpose: positions, trims, gains and ramps are f64 (JS numbers), source and output samples are
//! f32 (`Float32Array`), and every output write rounds `out + x` to f32 as `+=` on a typed array
//! does. `Math.min`/`Math.max` propagate NaN (unlike `f64::min`), so they are [`js_min`]/[`js_max`].

#![forbid(unsafe_code)]

use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::Value;

mod driver;
mod mixer;
#[cfg(test)]
mod tests;

pub use driver::run_mixer;

/// `Math.min`: NaN if either is NaN, `-0` below `+0`.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}

/// `Math.max`: NaN if either is NaN, `+0` above `-0`.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { b } else { a }
    } else if a > b {
        a
    } else {
        b
    }
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    js_max(min, js_min(max, value))
}

/// JS `x || fallback` for a number (`undefined`, `null`, `0`, `-0` and NaN are falsy).
fn or(x: Option<f64>, fallback: f64) -> f64 {
    match x {
        Some(v) if v != 0.0 && !v.is_nan() => v,
        _ => fallback,
    }
}

fn seconds_to_frame(time_sec: f64, sample_rate: f64) -> f64 {
    js_max(0.0, (time_sec * sample_rate).floor())
}

fn compute_gain_step(current: f64, target: f64, fade_seconds: f64, sample_rate: f64) -> f64 {
    if fade_seconds <= 0.0 || sample_rate <= 0.0 {
        return target - current;
    }
    let fade_frames = fade_seconds * sample_rate;
    if fade_frames <= 0.0 {
        return target - current;
    }
    (target - current) / fade_frames
}

/// Advances a ramp (fade or duck) by one frame.
fn step_ramp(current: f64, target: f64, step: f64) -> f64 {
    if current == target {
        return current;
    }
    let next = current + step;
    if (target - next).abs() < step.abs() {
        target
    } else {
        next
    }
}

fn ramp_remaining_sec(current: f64, target: f64, step: f64, sample_rate: f64) -> f64 {
    if step == 0.0 || current == target {
        return 0.0;
    }
    js_max(0.0, (target - current) / step) / sample_rate
}

/// A typed-array element: `None` (JS `undefined`) unless `index` is an integer inside the array.
fn element(buffer: &[f32], index: f64) -> Option<f32> {
    if index.fract() == 0.0 && index >= 0.0 && index < buffer.len() as f64 {
        Some(buffer[index as usize])
    } else {
        None
    }
}

/// `out[index] += x` on a `Float32Array`: ignored outside it, rounded to f32 inside.
fn add_to(out: &mut [f32], index: f64, x: f64) {
    if index.fract() == 0.0 && index >= 0.0 && index < out.len() as f64 {
        let i = index as usize;
        out[i] = (f64::from(out[i]) + x) as f32;
    }
}

/// `playCue`/`queueNext` options. `None` is JS `undefined`/`null`.
#[derive(Debug, Clone, Default)]
pub struct PlayOptions {
    pub channels: Option<f64>,
    pub sample_rate: Option<f64>,
    pub trim_start_time: Option<f64>,
    pub trim_end_time: Option<f64>,
    pub volume: Option<f64>,
    pub fade_in_time: Option<f64>,
    /// `None`: the default `[0, 1]`; elements are `outputPatch[i]` (`None` = missing or null).
    pub output_patch: Option<Vec<Option<f64>>>,
    pub duck_gain: Option<f64>,
    pub new_instance: bool,
    pub loop_: bool,
    /// Handed back by [`MixerEvent::Advance`] (`queueNext`).
    pub token: Option<Value>,
}

/// What a render reports, in the original's callback order: every advance, then every removal.
#[derive(Debug, Clone, PartialEq)]
pub enum MixerEvent {
    /// `onCueAdvance`: a voice went on into its queued next buffer.
    Advance {
        cue_id: Arc<str>,
        token: Option<Value>,
    },
    /// `onCueComplete`: a cue's last voice ended (`"completed"` or `"stopped"`).
    Complete {
        cue_id: Arc<str>,
        reason: &'static str,
    },
}

struct Segment {
    buffer: Arc<[f32]>,
    channels: f64,
    sample_rate: f64,
    trim_start_frame: f64,
    trim_end_frame: f64,
    token: Option<Value>,
}

struct Voice {
    cue_id: Arc<str>,
    voice_id: Arc<str>,
    buffer: Arc<[f32]>,
    channels: f64,
    sample_rate: f64,
    trim_start_frame: f64,
    trim_end_frame: f64,
    position: f64,
    loop_: bool,
    output_patch: [f64; 2],
    volume: f64,
    current_gain: f64,
    gain_target: f64,
    gain_step: f64,
    duck_gain: f64,
    duck_target: f64,
    duck_step: f64,
    stopping: bool,
    is_paused: bool,
    next: Option<Segment>,
    peak_accum: f64,
}

/// One voice in [`Mixer::status`] (`getStatus().playing[i]`).
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceStatus {
    pub cue_id: Arc<str>,
    pub voice_id: Arc<str>,
    pub is_paused: bool,
    pub stopping: bool,
    pub is_fading_out: bool,
    pub is_fading_in: bool,
    pub fade_remaining_sec: f64,
    pub is_ducked: bool,
    pub duck_gain: f64,
    pub position_sec: f64,
    pub trim_start_sec: f64,
    pub trim_end_sec: f64,
    pub volume: f64,
    pub current_gain: f64,
    pub output_patch: [f64; 2],
}

/// `getStatus()`.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerStatus {
    pub sample_rate: f64,
    pub channel_count: f64,
    pub active_count: usize,
    pub master_gain: f64,
    pub playing: Vec<VoiceStatus>,
}

/// The mixer (`SoundboardMixer`). Voices keep start order; a cue may have several ("new instance").
pub struct Mixer {
    pub sample_rate: f64,
    pub channel_count: f64,
    pub master_gain: f64,
    voices: IndexMap<Arc<str>, Voice>,
    voice_counter: u64,
    events: Vec<MixerEvent>,
    removals: Vec<(usize, &'static str)>,
}

fn trims(len: usize, channels: f64, sample_rate: f64, opts: &PlayOptions) -> (f64, f64) {
    let total_frames = (len as f64 / channels).floor();
    let trim_start_time = or(opts.trim_start_time, 0.0);
    let trim_end_time = opts.trim_end_time.unwrap_or(total_frames / sample_rate);
    let start = clamp(
        seconds_to_frame(trim_start_time, sample_rate),
        0.0,
        js_max(0.0, total_frames - 1.0),
    );
    let end = clamp(
        seconds_to_frame(trim_end_time, sample_rate),
        start + 1.0,
        total_frames,
    );
    (start, end)
}
