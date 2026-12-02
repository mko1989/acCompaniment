//! Loading buffers, playing and stopping a cue (`AudioPlaybackManager` + `WorkerMixer`).

use std::sync::Arc;

use serde_json::{Value, json};

use super::super::decode::{Decoded, decode_to_float32};
use super::super::pcm_cache;
use super::audio_thread::Cmd;
use super::{CpalEngine, CueTrack, Loaded, PlaybackInfo, coalesce, n};
use crate::core::cue_engine::AudioEngine;
use crate::core::jsv::{self, Obj};
use crate::core::output_patch::normalize_output_patch;
use crate::core::soundboard_mixer::PlayOptions;
use crate::js;

impl CpalEngine {
    /// `loadAudioBuffer`: the LRU, then the PCM cache, then the decoder.
    ///
    /// Buffers are decoded at the engine's rate and the mixer plays one buffer frame per output
    /// frame, so a cached buffer decoded at another rate (before `audioSampleRate` changed) would
    /// play out of tune: it is decoded again and replaces the stale one (WO-061). Replaced here
    /// rather than cleared when the rate changes, so the stale buffers are freed on this thread:
    /// cleared then, the voices being stopped would hold their last reference, and the audio
    /// thread would free them.
    pub(super) fn load(&mut self, file_path: &str) -> Result<Loaded, String> {
        let rate = self.rate_u32();
        if let Some(l) = self
            .buffers
            .get(&file_path.to_string())
            .filter(|l| l.sample_rate == rate)
        {
            return Ok(l.clone());
        }
        let decoded: Decoded = match self
            .pcm_cache_dir
            .as_deref()
            .and_then(|dir| pcm_cache::get_cached(file_path, dir, rate))
        {
            Some(d) => d,
            None => decode_to_float32(file_path, rate)?,
        };
        let bytes = (decoded.samples.len() * 4) as f64;
        let loaded = Loaded {
            buffer: Arc::from(decoded.samples.into_boxed_slice()),
            sample_rate: decoded.sample_rate,
            channels: decoded.channels,
            duration_sec: decoded.duration_sec,
        };
        self.buffers
            .set(file_path.to_string(), loaded.clone(), bytes.max(1.0));
        Ok(loaded)
    }

    fn play_options(loaded: &Loaded, info: &PlaybackInfo, options: &Value) -> PlayOptions {
        PlayOptions {
            channels: Some(loaded.channels as f64),
            sample_rate: Some(f64::from(loaded.sample_rate)),
            trim_start_time: Some(n(Some(&info.trim_start_time))),
            trim_end_time: Some(n(Some(&info.trim_end_time))),
            volume: Some(n(Some(&info.volume))),
            fade_in_time: Some(n(Some(&info.fade_in_time))),
            output_patch: Some(info.output_patch.iter().map(|c| Some(*c)).collect()),
            duck_gain: Some(n(Some(&coalesce(options.get("duckGain"), json!(1))))),
            new_instance: jsv::truthy_opt(options.get("newInstance")),
            loop_: jsv::truthy(&info.loop_),
            token: None,
        }
    }

    fn playback_json(cue: &str, info: &PlaybackInfo) -> Value {
        let mut o = Obj::new();
        o.insert("cueId".into(), json!(cue));
        o.insert("filePath".into(), info.file_path.clone());
        o.insert("trimStartTime".into(), info.trim_start_time.clone());
        o.insert("trimEndTime".into(), info.trim_end_time.clone());
        o.insert("volume".into(), info.volume.clone());
        o.insert("fadeInTime".into(), info.fade_in_time.clone());
        o.insert("fadeOutTime".into(), info.fade_out_time.clone());
        o.insert("loop".into(), info.loop_.clone());
        o.insert("isPaused".into(), json!(info.is_paused));
        o.insert(
            "outputPatch".into(),
            Value::Array(info.output_patch.iter().map(|c| jsv::num(*c)).collect()),
        );
        Value::Object(o)
    }

    pub(super) fn do_play(
        &mut self,
        cue: &str,
        file_path: &Value,
        options: &Value,
    ) -> Result<Value, String> {
        self.ensure_stream_open()?;
        let new_instance = jsv::truthy_opt(options.get("newInstance"));
        if self.playing.contains_key(cue) && !new_instance {
            self.stop_cue_impl(cue, false, None);
        } else if new_instance {
            self.clear_next(cue);
        }
        let path = file_path.as_str().unwrap_or_default().to_string();
        let loaded = self.load(&path)?;
        let trim_start = jsv::or(options.get("trimStartTime"), json!(0));
        let trim_end = coalesce(options.get("trimEndTime"), jsv::num(loaded.duration_sec));
        let patch = normalize_output_patch(
            options
                .get("outputPatch")
                .cloned()
                .unwrap_or_else(js::undefined),
            Some(jsv::to_number(&self.channel_count)),
        )
        .unwrap_or_else(|_| vec![0.0, 1.0]);
        let info = PlaybackInfo {
            file_path: file_path.clone(),
            trim_start_time: trim_start,
            trim_end_time: trim_end,
            volume: coalesce(options.get("volume"), json!(1.0)),
            fade_in_time: jsv::or(options.get("fadeInTime"), json!(0)),
            fade_out_time: jsv::or(options.get("fadeOutTime"), json!(0)),
            loop_: jsv::or(options.get("loop"), json!(false)),
            is_paused: false,
            output_patch: patch,
        };
        let opts = Self::play_options(&loaded, &info, options);
        // WorkerMixer.playCue
        self.seq += 1;
        let seq = self.seq;
        let voices = match self.cues.get(cue) {
            Some(existing) if new_instance => existing.voices + 1,
            _ => 1,
        };
        self.post(Cmd::Play {
            cue: Arc::from(cue),
            seq,
            buffer: loaded.buffer.clone(),
            opts: Box::new(opts),
        });
        self.cues.insert(
            cue.to_string(),
            CueTrack {
                voices,
                paused: false,
                seq,
                stopping: false,
                posted_at: self.posted,
            },
        );
        let result = Self::playback_json(cue, &info);
        self.playing.insert(cue.to_string(), info);
        Ok(json!({ "success": true, "playbackInfo": result }))
    }

    /// `stopCue(cueId, fadeOut, fadeOverrideSeconds)`.
    pub(super) fn stop_cue_impl(
        &mut self,
        cue: &str,
        fade_out: bool,
        override_secs: Option<f64>,
    ) -> Value {
        let Some(info) = self.playing.get(cue).cloned() else {
            return json!({ "success": true, "fading": false });
        };
        if self.state.is_none() {
            return json!({ "success": true, "fading": false });
        }
        let mut fade = 0.0;
        if fade_out {
            fade = override_secs.unwrap_or_else(|| n(Some(&info.fade_out_time)));
        }
        if info.is_paused {
            fade = 0.0;
        }
        self.queued_next.remove(cue);
        // WorkerMixer.stopCue
        if self.cues.contains_key(cue) {
            // `!(fadeOutSeconds > 0)`: NaN counts as no fade too.
            if fade.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                self.cues.shift_remove(cue);
            } else if let Some(track) = self.cues.get_mut(cue) {
                track.stopping = true;
            }
            self.post(Cmd::Stop(Arc::from(cue), fade));
        }
        let fading = fade > 0.0;
        if !fading {
            self.playing.shift_remove(cue);
        }
        json!({ "success": true, "fading": fading })
    }
}
