//! The cpal stream: the host thread that owns it, opening it (device, buffer size, the
//! callback), its errors and dropouts, and the engine's open / close / reopen.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::{Value, json};

use super::super::devices::DeviceInfo;
use super::audio_thread::AudioState;
use super::{CpalEngine, MAX_REOPENS, REOPEN_WINDOW};
use crate::core::jsv;

/// A request for the host thread that owns the cpal stream.
pub(super) enum HostReq {
    Open {
        device: DeviceInfo,
        channels: u16,
        /// None: whatever rate the device runs at now (a reopen after an error, WO-025).
        sample_rate: Option<u32>,
        buffer_size: u32,
        state: Arc<Mutex<AudioState>>,
        alive: Arc<AtomicBool>,
        errors: Arc<Mutex<Vec<Value>>>,
        dropouts: Arc<Dropouts>,
        reply: mpsc::Sender<Result<Opened, String>>,
    },
    Close(mpsc::Sender<()>),
}

/// What a stream opened with.
pub(super) struct Opened {
    pub(super) device_name: String,
    pub(super) sample_rate: u32,
    /// Frames per callback, as the backend reports it; None when it can't tell (WO-065).
    pub(super) buffer_frames: Option<u32>,
}

pub(super) fn host_thread(rx: mpsc::Receiver<HostReq>) {
    let mut stream: Option<cpal::Stream> = None;
    while let Ok(req) = rx.recv() {
        match req {
            HostReq::Open {
                device,
                channels,
                sample_rate,
                buffer_size,
                state,
                alive,
                errors,
                dropouts,
                reply,
            } => {
                stream = None; // close the old one first
                alive.store(false, Ordering::SeqCst);
                let result = open_stream(
                    &device,
                    channels,
                    sample_rate,
                    buffer_size,
                    state,
                    alive.clone(),
                    errors,
                    dropouts,
                );
                let _ = reply.send(result.map(|(s, sample_rate, buffer_frames)| {
                    stream = Some(s);
                    alive.store(true, Ordering::SeqCst);
                    Opened {
                        device_name: device.name.clone(),
                        sample_rate,
                        buffer_frames,
                    }
                }));
            }
            HostReq::Close(reply) => {
                stream = None;
                let _ = reply.send(());
            }
        }
    }
    drop(stream);
}

fn cpal_device(info: &DeviceInfo) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    #[cfg(target_os = "macos")]
    let want = cpal::DeviceId::new(host.id(), &info.cpal_id).to_string();
    #[cfg(not(target_os = "macos"))]
    let want = info.cpal_id.clone();
    let is_want = |d: &cpal::Device| d.id().map(|i| i.to_string()).as_deref() == Ok(want.as_str());
    host.devices()
        .map_err(|e| e.to_string())?
        .find(is_want)
        // ALSA's "default" may not be listed (WO-042, devices.rs `probe`).
        .or_else(|| host.default_output_device().filter(is_want))
        .ok_or_else(|| format!("Output device not found: {}", info.name))
}

/// Dropout accounting (`audioEngineWorker.js`' `dropouts`, WO-029): underflows the driver
/// reported (cpal's `Xrun`) and callbacks that came more than two periods after the previous one.
#[derive(Default)]
pub(super) struct Dropouts {
    pub(super) underflows: AtomicU64,
    late: AtomicU64,
    /// The worst gap between callbacks, in microseconds.
    worst_gap_us: AtomicU64,
    /// The latest callback's period, in microseconds.
    period_us: AtomicU64,
}

impl Dropouts {
    /// The counts since the last call, as the worker's `dropouts` log line; None when there were
    /// none (`WorkerMixer._onMessage`, case 'dropouts').
    pub(super) fn take_report(&self, interval: Duration) -> Option<String> {
        let underflows = self.underflows.swap(0, Ordering::Relaxed);
        let late = self.late.swap(0, Ordering::Relaxed);
        let worst_ms = self.worst_gap_us.swap(0, Ordering::Relaxed) as f64 / 1000.0;
        if underflows == 0 && late == 0 {
            return None;
        }
        let period_ms = self.period_us.load(Ordering::Relaxed) as f64 / 1000.0;
        Some(format!(
            "WorkerMixer: Audio dropouts in the last {}s: {underflows} underflow(s) reported by the \
             driver, {late} late buffer(s) (worst gap {worst_ms:.1} ms, buffer period {period_ms:.1} ms)",
            interval.as_secs_f64()
        ))
    }
}

/// When the previous callback came, to count late ones (lives in the audio callback).
#[derive(Default, Clone)]
pub(super) struct CallbackClock {
    last: Option<Instant>,
}

impl CallbackClock {
    pub(super) fn tick(&mut self, now: Instant, period: Duration, dropouts: &Dropouts) {
        if let Some(last) = self.last {
            let gap = now.saturating_duration_since(last);
            if gap > period * 2 {
                dropouts.late.fetch_add(1, Ordering::Relaxed);
                dropouts
                    .worst_gap_us
                    .fetch_max(gap.as_micros() as u64, Ordering::Relaxed);
            }
        }
        dropouts
            .period_us
            .store(period.as_micros() as u64, Ordering::Relaxed);
        self.last = Some(now);
    }
}

/// The stream's error callback. cpal reports fatal and harmless errors alike through it (WO-028):
/// an overload is a dropout, counted for the report; a default-device change leaves the stream
/// running; anything else stopped the stream.
pub(super) fn stream_error(
    err: &cpal::Error,
    alive: &AtomicBool,
    errors: &Mutex<Vec<Value>>,
    dropouts: &Dropouts,
) {
    match err.kind() {
        cpal::ErrorKind::Xrun => {
            dropouts.underflows.fetch_add(1, Ordering::Relaxed);
        }
        cpal::ErrorKind::DeviceChanged => {
            eprintln!("AudioEngineWorker: {err} (the stream carries on)");
        }
        kind => {
            alive.store(false, Ordering::SeqCst);
            if let Ok(mut list) = errors.lock() {
                list.push(json!({ "type": format!("{kind:?}"), "message": err.to_string() }));
            }
        }
    }
}

fn open_stream(
    info: &DeviceInfo,
    engine_channels: u16,
    sample_rate: Option<u32>,
    buffer_size: u32,
    state: Arc<Mutex<AudioState>>,
    alive: Arc<AtomicBool>,
    errors: Arc<Mutex<Vec<Value>>>,
    dropouts: Arc<Dropouts>,
) -> Result<(cpal::Stream, u32, Option<u32>), String> {
    let device = cpal_device(info)?;
    // Following the device's current rate doesn't set it, so other apps' streams on the device
    // aren't disturbed (RtAudio's stream simply carries on at the new rate).
    let sample_rate = match sample_rate {
        Some(rate) => rate,
        None => device
            .default_output_config()
            .map_err(|e| e.to_string())?
            .sample_rate(),
    };
    // Opened at the device's full width (ADR-018); the engine's channels come first.
    let device_channels = (info.output_channels as u16).max(engine_channels).max(1);
    // RtAudio clamps the buffer size into the device's range; cpal refuses one outside it.
    // The range comes from a config with the stream's channel count, else from any config: some
    // devices (ALSA's "default") report it only on others (WO-045).
    let ranges: Vec<(u16, u32, u32)> = device
        .supported_output_configs()
        .map(|configs| {
            configs
                .filter_map(|c| match c.buffer_size() {
                    cpal::SupportedBufferSize::Range { min, max } => {
                        Some((c.channels(), *min, *max))
                    }
                    cpal::SupportedBufferSize::Unknown => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let buffer = clamp_buffer(buffer_size, device_channels, &ranges);
    let config = |buffer_size| cpal::StreamConfig {
        channels: device_channels,
        sample_rate,
        buffer_size,
    };
    let dc = usize::from(device_channels);
    let err_alive = alive.clone();
    let err_dropouts = dropouts.clone();
    let clock = CallbackClock::default();
    let rate = f64::from(sample_rate.max(1));
    let build = |buffer_size| {
        let state = state.clone();
        let dropouts = dropouts.clone();
        let mut clock = clock.clone();
        let (err_alive, errors, err_dropouts) =
            (err_alive.clone(), errors.clone(), err_dropouts.clone());
        device.build_output_stream::<f32, _, _>(
            config(buffer_size),
            move |data: &mut [f32], _| {
                let frames = data.len() / dc.max(1);
                let period = Duration::from_secs_f64(frames as f64 / rate);
                clock.tick(Instant::now(), period, &dropouts);
                match state.try_lock() {
                    Ok(mut st) => st.render(data, dc),
                    Err(_) => data.fill(0.0),
                }
            },
            move |err| stream_error(&err, &err_alive, &errors, &err_dropouts),
            Some(Duration::from_secs(2)),
        )
    };
    // A device that refuses the size asked for still plays, at its own size (WO-045).
    let (stream, fixed) = match build(cpal::BufferSize::Fixed(buffer)) {
        Ok(stream) => (stream, Some(buffer)),
        Err(first) => {
            let stream = build(cpal::BufferSize::Default)
                .map_err(|e| format!("{first}; at the device's own buffer size: {e}"))?;
            (stream, None)
        }
    };
    stream.play().map_err(|e| e.to_string())?;
    let frames = opened_buffer_frames(stream.buffer_size().ok(), fixed);
    Ok((stream, sample_rate, frames))
}

/// The stream's frames per callback: what the backend reports, else the fixed size it accepted
/// (clamped into the device's range), else unknown (the device's own size) (WO-065).
pub(super) fn opened_buffer_frames(reported: Option<u32>, fixed: Option<u32>) -> Option<u32> {
    reported.filter(|f| *f > 0).or(fixed)
}

/// The stream-open log's buffer size: the one the stream opened with, and the one asked for when
/// that differs (WO-065).
pub(super) fn buffer_description(opened: Option<u32>, requested: u32) -> String {
    match opened {
        Some(frames) if frames == requested => format!("buffer {frames}"),
        Some(frames) => format!("buffer {frames} (asked for {requested})"),
        None => format!("buffer: the device's own (asked for {requested})"),
    }
}

/// The buffer size to ask for: RtAudio clamps it into the device's range (cpal refuses one
/// outside it), from a config with the stream's channel count if there is one, else any.
pub(super) fn clamp_buffer(wanted: u32, channels: u16, ranges: &[(u16, u32, u32)]) -> u32 {
    let wanted = wanted.max(1);
    ranges
        .iter()
        .find(|(c, _, _)| *c == channels)
        .or_else(|| ranges.first())
        .map_or(wanted, |&(_, min, max)| wanted.clamp(min, max.max(min)))
}

impl CpalEngine {
    /// After a stream error: reopen the stream (WO-025), unless it has been reopened
    /// `MAX_REOPENS` times within `REOPEN_WINDOW` already. True when it is running again.
    pub(super) fn reopen_after_error(&mut self) -> bool {
        if !self.initialized || self.state.is_none() {
            return false;
        }
        let now = Instant::now();
        self.reopens
            .retain(|t| now.saturating_duration_since(*t) < REOPEN_WINDOW);
        if self.reopens.len() >= MAX_REOPENS {
            eprintln!(
                "AudioPlaybackManager: not reopening the stream: reopened {} times in {} s",
                self.reopens.len(),
                REOPEN_WINDOW.as_secs()
            );
            return false;
        }
        self.reopens.push(now);
        match self.open_at(None) {
            Ok(()) => {
                eprintln!("AudioPlaybackManager: stream reopened after the engine error");
                true
            }
            Err(e) => {
                eprintln!("AudioPlaybackManager: reopening the stream failed: {e}");
                false
            }
        }
    }

    pub(super) fn stream_running(&self) -> bool {
        self.stream_open && self.alive.load(Ordering::SeqCst)
    }

    /// `_openStream`.
    pub(super) fn open(&mut self) -> Result<(), String> {
        self.open_at(Some(self.rate_u32()))
    }

    /// Opens the stream at `rate`, or at the device's current rate (None). The mixer keeps the
    /// configured rate either way.
    fn open_at(&mut self, rate: Option<u32>) -> Result<(), String> {
        self.ensure_mixer();
        let device = self
            .registry
            .by_id(&self.device_id)
            .ok_or_else(|| "No audio output device available".to_string())?;
        let (reply, rx) = mpsc::channel();
        let buffer = jsv::to_number(&self.buffer_size);
        let requested = if buffer.is_finite() && buffer > 0.0 {
            buffer as u32
        } else {
            512
        };
        self.host
            .send(HostReq::Open {
                device,
                channels: self.channels_u16(),
                sample_rate: rate,
                buffer_size: requested,
                state: self.state.clone().ok_or("Audio engine not initialized")?,
                alive: self.alive.clone(),
                errors: self.errors.clone(),
                dropouts: self.dropouts.clone(),
                reply,
            })
            .map_err(|_| "Audio engine stopped".to_string())?;
        let opened = rx
            .recv()
            .map_err(|_| "Audio engine stopped".to_string())??;
        self.stream_open = true;
        // The size the stream runs at, which may not be the one asked for: clamped into the
        // device's range, or the device's own (WO-065). Unknown, the one asked for is the guess.
        self.period_sec = f64::from(opened.buffer_frames.unwrap_or(requested))
            / f64::from(opened.sample_rate.max(1));
        self.init_error = None;
        eprintln!(
            "AudioPlaybackManager: cpal stream open (audio thread) — {}, {}ch @ {}Hz, {}",
            opened.device_name,
            self.channels_u16(),
            opened.sample_rate,
            buffer_description(opened.buffer_frames, requested)
        );
        Ok(())
    }

    pub(super) fn close(&mut self) {
        let (reply, rx) = mpsc::channel();
        if self.host.send(HostReq::Close(reply)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
        self.alive.store(false, Ordering::SeqCst);
        self.stream_open = false;
    }

    /// `ensureStreamOpen`.
    pub(super) fn ensure_stream_open(&mut self) -> Result<(), String> {
        if !self.initialized {
            return Err(self
                .init_error
                .clone()
                .unwrap_or_else(|| "Audio engine not initialized".into()));
        }
        self.sync();
        if self.stream_running() {
            return Ok(());
        }
        self.open()
    }
}
