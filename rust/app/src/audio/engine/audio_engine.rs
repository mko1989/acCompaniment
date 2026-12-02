//! The cue engine's [`AudioEngine`] trait, on [`CpalEngine`].

use std::sync::Arc;

use serde_json::{Value, json};

use super::super::devices::DeviceInfo;
use super::audio_thread::Cmd;
use super::{CpalEngine, QueuedNext, coalesce, n};
use crate::core::cue_engine::{AudioEngine, EngineEvent, js_max, js_min, strict_eq};
use crate::core::jsv::{self, Obj};
use crate::core::soundboard_mixer::PlayOptions;
use crate::js;

impl AudioEngine for CpalEngine {
    fn init(&mut self, config: &Value) {
        self.apply_values(config);
        self.ensure_mixer();
        self.initialized = true;
        self.stream_open = false;
        self.init_error = None;
        eprintln!(
            "AudioPlaybackManager: Engine ready (device {}, {}ch @ {}Hz — stream opens on playback)",
            self.device_id, self.channel_count, self.sample_rate
        );
    }
    fn set_playback_end_callback(&mut self) {}
    fn set_playback_advance_callback(&mut self) {}
    fn set_engine_error_callback(&mut self) {}
    fn is_initialized(&self) -> bool {
        self.initialized
    }
    fn playing_cue_ids(&self) -> Vec<String> {
        self.playing.keys().cloned().collect()
    }
    fn is_playing(&self, cue_id: &str) -> bool {
        self.playing.contains_key(cue_id)
    }
    fn apply_audio_config(&mut self, config: &Value) -> Value {
        let spec = config
            .get("audioOutputDeviceId")
            .cloned()
            .unwrap_or(Value::Null);
        let next_device = self.registry.resolve(&spec);
        let next_channels =
            self.resolve_channels(config.get("audioOutputChannelCount"), &next_device);
        let next_rate = jsv::or(
            config.get("audioSampleRate"),
            jsv::or(Some(&self.sample_rate), json!(48000)),
        );
        let next_buffer = jsv::or(
            config.get("audioBufferSize"),
            jsv::or(Some(&self.buffer_size), json!(512)),
        );
        let unchanged = self.initialized
            && strict_eq(Some(&self.device_id), Some(&next_device))
            && strict_eq(Some(&self.channel_count), Some(&next_channels))
            && strict_eq(Some(&self.sample_rate), Some(&next_rate))
            && strict_eq(Some(&self.buffer_size), Some(&next_buffer));
        if unchanged {
            return json!({ "success": true, "unchanged": true });
        }
        self.stop_all_cues(false, None);
        let mut merged = config.as_object().cloned().unwrap_or_default();
        merged.insert("audioOutputChannelCount".into(), next_channels);
        merged.insert("audioSampleRate".into(), next_rate);
        merged.insert("audioBufferSize".into(), next_buffer);
        let cache = coalesce(
            config.get("pcmCacheDir"),
            self.pcm_cache_dir
                .clone()
                .map_or(Value::Null, Value::String),
        );
        merged.insert("pcmCacheDir".into(), cache);
        // Buffers decoded at the old rate are decoded again on their next play (`load`, WO-061).
        self.apply_values(&Value::Object(merged));
        match self.open() {
            Ok(()) => {
                // A reopen that failed earlier marked the engine unusable; this one worked (WO-017).
                self.initialized = true;
                json!({ "success": true, "unchanged": false })
            }
            Err(e) => {
                self.initialized = false;
                self.init_error = Some(e.clone());
                json!({ "success": false, "error": e })
            }
        }
    }
    fn play_cue(&mut self, cue_id: &str, file_path: &Value, options: &Value) -> Value {
        if !self.initialized || self.state.is_none() {
            let error = self
                .init_error
                .clone()
                .unwrap_or_else(|| "Audio engine not initialized".into());
            return json!({ "success": false, "error": error });
        }
        match self.do_play(cue_id, file_path, options) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("AudioPlaybackManager: Error playing cue {cue_id}: {e}");
                json!({ "success": false, "error": e })
            }
        }
    }
    fn stop_cue(&mut self, cue_id: &str, fade_out: bool, seconds: f64) -> Value {
        self.stop_cue_impl(cue_id, fade_out, Some(seconds))
    }
    fn stop_all_cues(&mut self, fade_out: bool, seconds: Option<f64>) -> Value {
        let ids: Vec<String> = self.playing.keys().cloned().collect();
        let mut results = Vec::new();
        for id in ids {
            let r = self.stop_cue_impl(&id, fade_out, seconds);
            let mut o = Obj::new();
            o.insert("cueId".into(), json!(id));
            if let Value::Object(m) = r {
                o.extend(m);
            }
            results.push(Value::Object(o));
        }
        json!({ "success": true, "results": results })
    }
    fn pause_cue(&mut self, cue_id: &str) -> Value {
        let ok = self.playing.get(cue_id).is_some_and(|i| !i.is_paused) && self.state.is_some();
        if !ok {
            return json!({ "success": false, "error": "Cue not playing" });
        }
        match self.cues.get_mut(cue_id) {
            Some(c) if !c.paused => c.paused = true,
            _ => return json!({ "success": false, "error": "Cue not playing" }),
        }
        self.post(Cmd::Pause(Arc::from(cue_id)));
        if let Some(i) = self.playing.get_mut(cue_id) {
            i.is_paused = true;
        }
        json!({ "success": true, "status": "paused" })
    }
    fn resume_cue(&mut self, cue_id: &str) -> Value {
        let ok = self.playing.get(cue_id).is_some_and(|i| i.is_paused) && self.state.is_some();
        if !ok {
            return json!({ "success": false, "error": "Cue not paused" });
        }
        match self.cues.get_mut(cue_id) {
            Some(c) if c.paused => c.paused = false,
            _ => return json!({ "success": false, "error": "Cue not paused" }),
        }
        self.post(Cmd::Resume(Arc::from(cue_id)));
        if let Some(i) = self.playing.get_mut(cue_id) {
            i.is_paused = false;
        }
        json!({ "success": true, "status": "playing" })
    }
    fn set_cue_volume(&mut self, cue_id: &str, volume: &Value) {
        if let Some(i) = self.playing.get_mut(cue_id) {
            i.volume = volume.clone();
        }
        if self.cues.contains_key(cue_id) {
            self.post(Cmd::SetGain(
                Arc::from(cue_id),
                jsv::to_number(volume),
                0.05,
            ));
        }
    }
    fn set_cue_duck(&mut self, cue_id: &str, multiplier: f64, seconds: f64) {
        if self.cues.contains_key(cue_id) {
            self.post(Cmd::SetDuck(Arc::from(cue_id), multiplier, seconds));
        }
    }
    fn set_master_volume(&mut self, volume: f64) {
        // `Math.max(0, Math.min(2, Number(volume)))`, then WorkerMixer's `Number(value) || 0`.
        self.master = js_max(0.0, js_min(2.0, volume));
        self.mixer_master = if self.master.is_nan() {
            0.0
        } else {
            self.master
        }
        .clamp(0.0, 2.0);
        let m = self.mixer_master;
        self.post(Cmd::Master(m));
    }
    fn master_volume(&self) -> f64 {
        self.master
    }
    fn voice_count(&self, cue_id: &str) -> usize {
        self.cues.get(cue_id).map_or(0, |c| c.voices)
    }
    fn clear_next(&mut self, cue_id: &str) {
        if self.queued_next.remove(cue_id).is_some() && self.cues.contains_key(cue_id) {
            self.post(Cmd::ClearNext(Arc::from(cue_id)));
        }
    }
    fn queue_next(
        &mut self,
        cue_id: &str,
        file_path: &Value,
        options: &Value,
        still_wanted: &mut dyn FnMut() -> bool,
    ) -> bool {
        if self.state.is_none() || !self.playing.contains_key(cue_id) {
            return false;
        }
        // Decode first, then ask whether the item is still wanted (the original awaits the load).
        let path = file_path.as_str().unwrap_or_default().to_string();
        let loaded = match self.load(&path) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("AudioPlaybackManager: Could not load the next item of {cue_id}: {e}");
                return false;
            }
        };
        self.sync();
        if !self.playing.contains_key(cue_id) || !still_wanted() {
            return false;
        }
        let trim_start = coalesce(options.get("trimStartTime"), json!(0));
        let trim_end = coalesce(options.get("trimEndTime"), jsv::num(loaded.duration_sec));
        let token = options.get("token").cloned().unwrap_or_else(js::undefined);
        self.queued_next.insert(
            cue_id.to_string(),
            QueuedNext {
                file_path: file_path.clone(),
                trim_start_time: trim_start.clone(),
                trim_end_time: trim_end.clone(),
                token: token.clone(),
            },
        );
        if !self.cues.contains_key(cue_id) {
            return false;
        }
        let opts = PlayOptions {
            channels: Some(loaded.channels as f64),
            sample_rate: Some(f64::from(loaded.sample_rate)),
            trim_start_time: Some(n(Some(&trim_start))),
            trim_end_time: Some(n(Some(&trim_end))),
            token: Some(token),
            ..PlayOptions::default()
        };
        self.post(Cmd::QueueNext {
            cue: Arc::from(cue_id),
            buffer: loaded.buffer,
            opts: Box::new(opts),
        });
        true
    }
    fn forget_buffer(&mut self, path: &Value) {
        if let Some(p) = path.as_str() {
            self.buffers.delete(&p.to_string());
        }
    }
    fn voices(&self) -> Vec<Value> {
        let report = self.settled_report();
        let mut out = Vec::new();
        for (v, seq) in &report.voices {
            let Some(cue) = self.cues.get(&*v.cue_id) else {
                continue;
            };
            if *seq != Some(cue.seq) {
                continue;
            }
            out.push(json!({
                "cueId": &*v.cue_id, "voiceId": &*v.voice_id, "isPaused": cue.paused,
                "stopping": v.stopping, "isFadingOut": v.is_fading_out, "isFadingIn": v.is_fading_in,
                "fadeRemainingSec": js::number(v.fade_remaining_sec), "isDucked": v.is_ducked,
                "duckGain": js::number(v.duck_gain), "positionSec": js::number(v.position_sec),
                "trimStartSec": js::number(v.trim_start_sec), "trimEndSec": js::number(v.trim_end_sec),
                "volume": js::number(v.volume), "currentGain": js::number(v.current_gain),
                "outputPatch": [js::number(v.output_patch[0]), js::number(v.output_patch[1])],
            }));
        }
        out
    }
    fn drain_peak_levels(&mut self) -> Obj {
        self.sync();
        let mut levels = Obj::new();
        for (cue, track) in &self.cues {
            let level = if track.paused {
                0.0
            } else {
                self.peaks.get(cue).copied().unwrap_or(0.0)
            };
            levels.insert(cue.clone(), jsv::num(level));
        }
        self.peaks.clear();
        levels
    }
    fn device_id(&self) -> Value {
        self.device_id.clone()
    }
    fn sample_rate(&self) -> Value {
        self.sample_rate.clone()
    }
    fn channel_count(&self) -> Value {
        self.channel_count.clone()
    }
    fn cleanup(&mut self) {
        self.stop_all_cues(false, None);
        self.buffers.clear();
        self.close();
        self.state = None;
        self.cmd_tx = None;
        self.event_rx = None;
        self.cues.clear();
        self.initialized = false;
        eprintln!("AudioPlaybackManager: Cleanup completed");
    }
    fn take_events(&mut self) -> Vec<EngineEvent> {
        self.sync();
        std::mem::take(&mut self.pending)
    }
    fn output_devices(&mut self) -> Value {
        outputs_json(&self.registry.devices())
    }
    fn output_devices_from(&mut self, probed: Option<Vec<DeviceInfo>>) -> Value {
        match probed {
            Some(found) => outputs_json(&self.registry.merge(found)),
            None => outputs_json(&self.registry.known()),
        }
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `formatOutputDevices`: the devices that have outputs.
fn outputs_json(devices: &[DeviceInfo]) -> Value {
    Value::Array(
        devices
            .iter()
            .filter(|d| d.output_channels > 0)
            .map(DeviceInfo::to_json)
            .collect(),
    )
}
