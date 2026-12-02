//! The mixer's controls, status and render (`SoundboardMixer`).

use super::{
    Mixer, MixerEvent, MixerStatus, PlayOptions, Segment, Voice, VoiceStatus, add_to, clamp,
    compute_gain_step, element, js_max, or, ramp_remaining_sec, step_ramp, trims,
};
use indexmap::IndexMap;
use std::sync::Arc;

impl Mixer {
    pub fn new(sample_rate: f64, channel_count: f64) -> Self {
        Mixer {
            sample_rate,
            channel_count,
            master_gain: 1.0,
            voices: IndexMap::new(),
            voice_counter: 0,
            events: Vec::new(),
            removals: Vec::new(),
        }
    }

    /// `setMasterGain`: `clamp(Number(value) || 0, 0, 2)`.
    pub fn set_master_gain(&mut self, value: f64) {
        self.master_gain = clamp(or(Some(value), 0.0), 0.0, 2.0);
    }

    fn voices_of<'a>(&'a self, cue_id: &'a str) -> impl Iterator<Item = &'a Voice> + 'a {
        self.voices.values().filter(move |v| &*v.cue_id == cue_id)
    }

    pub fn has_cue(&self, cue_id: &str) -> bool {
        self.voices_of(cue_id).next().is_some()
    }

    pub fn voice_count(&self, cue_id: &str) -> usize {
        self.voices_of(cue_id).count()
    }

    pub fn active_count(&self) -> usize {
        self.voices.len()
    }

    /// `playCue`: replaces the cue's voices (silently) unless `new_instance`; returns the voice id.
    pub fn play_cue(&mut self, cue_id: &str, buffer: Arc<[f32]>, opts: &PlayOptions) -> Arc<str> {
        let channels = or(opts.channels, 2.0);
        let sample_rate = or(opts.sample_rate, self.sample_rate);
        let (trim_start_frame, trim_end_frame) = trims(buffer.len(), channels, sample_rate, opts);
        let volume = opts.volume.unwrap_or(1.0);
        let fade_in_time = or(opts.fade_in_time, 0.0);
        let duck_gain = clamp(opts.duck_gain.unwrap_or(1.0), 0.0, 1.0);
        if !opts.new_instance {
            self.voices.retain(|_, v| &*v.cue_id != cue_id);
        }
        let patch = opts
            .output_patch
            .as_deref()
            .unwrap_or(&[Some(0.0), Some(1.0)]);
        let first = patch.first().copied().flatten();
        let second = patch.get(1).copied().flatten();
        let last = self.channel_count - 1.0;
        self.voice_counter += 1;
        let voice_id: Arc<str> = format!("{cue_id}#{}", self.voice_counter).into();
        let start_gain = if fade_in_time > 0.0 { 0.0 } else { volume };
        let voice = Voice {
            cue_id: cue_id.into(),
            voice_id: voice_id.clone(),
            buffer,
            channels,
            sample_rate,
            trim_start_frame,
            trim_end_frame,
            position: trim_start_frame,
            loop_: opts.loop_,
            output_patch: [
                clamp(first.unwrap_or(0.0), 0.0, last),
                clamp(second.or(first).unwrap_or(1.0), 0.0, last),
            ],
            volume,
            current_gain: start_gain,
            gain_target: volume,
            gain_step: compute_gain_step(start_gain, volume, fade_in_time, sample_rate),
            duck_gain,
            duck_target: duck_gain,
            duck_step: 0.0,
            stopping: false,
            is_paused: false,
            next: None,
            peak_accum: 0.0,
        };
        self.voices.insert(voice_id.clone(), voice);
        voice_id
    }

    /// `queueNext`: what the cue's newest voice plays when it reaches its end (WO-006).
    pub fn queue_next(&mut self, cue_id: &str, buffer: Arc<[f32]>, opts: &PlayOptions) -> bool {
        let channels = or(opts.channels, 2.0);
        let default_rate = self.sample_rate;
        let Some(voice) = self
            .voices
            .values_mut()
            .filter(|v| &*v.cue_id == cue_id)
            .last()
        else {
            return false;
        };
        if voice.stopping {
            return false;
        }
        let sample_rate = or(opts.sample_rate, default_rate);
        let (trim_start_frame, trim_end_frame) = trims(buffer.len(), channels, sample_rate, opts);
        voice.next = Some(Segment {
            buffer,
            channels,
            sample_rate,
            trim_start_frame,
            trim_end_frame,
            token: opts.token.clone(),
        });
        true
    }

    pub fn clear_next(&mut self, cue_id: &str) {
        for v in self.voices.values_mut().filter(|v| &*v.cue_id == cue_id) {
            v.next = None;
        }
    }

    /// `stopCue(cueId, fadeOutSeconds = 0)`: at once (silently) or by fading out.
    pub fn stop_cue(&mut self, cue_id: &str, fade_out_seconds: f64) -> bool {
        if !self.has_cue(cue_id) {
            return false;
        }
        if fade_out_seconds <= 0.0 {
            self.voices.retain(|_, v| &*v.cue_id != cue_id);
            return true;
        }
        for v in self.voices.values_mut().filter(|v| &*v.cue_id == cue_id) {
            v.next = None;
            v.stopping = true;
            v.gain_target = 0.0;
            v.gain_step = compute_gain_step(v.current_gain, 0.0, fade_out_seconds, v.sample_rate);
        }
        true
    }

    pub fn stop_all(&mut self, fade_out_seconds: f64) {
        let mut cue_ids: Vec<Arc<str>> = Vec::new();
        for v in self.voices.values() {
            if !cue_ids.contains(&v.cue_id) {
                cue_ids.push(v.cue_id.clone());
            }
        }
        for cue_id in cue_ids {
            self.stop_cue(&cue_id, fade_out_seconds);
        }
    }

    /// `setGain(cueId, volume, rampSeconds = 0.05)`: a voice fading out keeps fading.
    pub fn set_gain(&mut self, cue_id: &str, volume: f64, ramp_seconds: f64) -> bool {
        let mut any = false;
        for v in self.voices.values_mut().filter(|v| &*v.cue_id == cue_id) {
            any = true;
            v.volume = volume;
            if v.stopping {
                continue;
            }
            v.gain_target = volume;
            v.gain_step = compute_gain_step(v.current_gain, volume, ramp_seconds, v.sample_rate);
        }
        any
    }

    /// `setDuck(cueId, multiplier, fadeSeconds = 0)`.
    pub fn set_duck(&mut self, cue_id: &str, multiplier: f64, fade_seconds: f64) -> bool {
        let target = clamp(multiplier, 0.0, 1.0);
        let mut any = false;
        for v in self.voices.values_mut().filter(|v| &*v.cue_id == cue_id) {
            any = true;
            v.duck_target = target;
            v.duck_step = compute_gain_step(v.duck_gain, target, fade_seconds, v.sample_rate);
        }
        any
    }

    fn set_paused(&mut self, cue_id: &str, paused: bool) -> bool {
        let mut any = false;
        for v in self.voices.values_mut() {
            if &*v.cue_id == cue_id && v.is_paused != paused {
                v.is_paused = paused;
                any = true;
            }
        }
        any
    }

    pub fn pause_cue(&mut self, cue_id: &str) -> bool {
        self.set_paused(cue_id, true)
    }

    pub fn resume_cue(&mut self, cue_id: &str) -> bool {
        self.set_paused(cue_id, false)
    }

    fn voice_status(v: &Voice) -> VoiceStatus {
        let ramping = v.gain_step != 0.0 && v.gain_target != v.current_gain;
        VoiceStatus {
            cue_id: v.cue_id.clone(),
            voice_id: v.voice_id.clone(),
            is_paused: v.is_paused,
            stopping: v.stopping,
            is_fading_out: ramping && v.stopping,
            is_fading_in: ramping && !v.stopping && v.gain_step > 0.0,
            fade_remaining_sec: if ramping {
                ramp_remaining_sec(v.current_gain, v.gain_target, v.gain_step, v.sample_rate)
            } else {
                0.0
            },
            is_ducked: v.duck_target < 1.0,
            duck_gain: v.duck_gain,
            position_sec: v.position / v.sample_rate,
            trim_start_sec: v.trim_start_frame / v.sample_rate,
            trim_end_sec: v.trim_end_frame / v.sample_rate,
            volume: v.volume,
            current_gain: v.current_gain,
            output_patch: v.output_patch,
        }
    }

    pub fn status(&self) -> MixerStatus {
        let mut playing = Vec::new();
        self.status_into(&mut playing);
        MixerStatus {
            sample_rate: self.sample_rate,
            channel_count: self.channel_count,
            active_count: self.voices.len(),
            master_gain: self.master_gain,
            playing,
        }
    }

    /// `getStatus().playing` into a reused vector: no allocation once it has room (the audio
    /// thread reports status this way).
    pub fn status_into(&self, out: &mut Vec<VoiceStatus>) {
        out.clear();
        out.extend(self.voices.values().map(Self::voice_status));
    }

    /// `drainPeakLevels`: the loudest output per cue since the last drain, in first-seen order.
    pub fn drain_peak_levels(&mut self) -> Vec<(Arc<str>, f64)> {
        let mut levels = Vec::new();
        self.drain_peak_levels_into(&mut levels);
        levels
    }

    /// [`Mixer::drain_peak_levels`] into a reused vector (cleared first).
    pub fn drain_peak_levels_into(&mut self, levels: &mut Vec<(Arc<str>, f64)>) {
        levels.clear();
        for v in self.voices.values_mut() {
            let level = if v.is_paused { 0.0 } else { v.peak_accum };
            match levels.iter_mut().find(|(c, _)| *c == v.cue_id) {
                Some((_, l)) => *l = js_max(or(Some(*l), 0.0), level),
                None => levels.push((v.cue_id.clone(), js_max(0.0, level))),
            }
            v.peak_accum = 0.0;
        }
    }

    /// The events of the last [`Mixer::render`], in callback order.
    pub fn events(&self) -> &[MixerEvent] {
        &self.events
    }

    /// Takes the events of the last [`Mixer::render`], in callback order, without cloning them;
    /// the list keeps its capacity.
    pub fn drain_events(&mut self) -> std::vec::Drain<'_, MixerEvent> {
        self.events.drain(..)
    }

    /// `render(outputBuffer, nFrames, nChannels)`: zeroes `out` and mixes every voice into it.
    pub fn render(&mut self, out: &mut [f32], n_frames: usize, n_channels: usize) {
        out.fill(0.0);
        self.events.clear();
        self.removals.clear();
        let master = self.master_gain;
        let n_ch = n_channels as f64;
        for (index, v) in self.voices.values_mut().enumerate() {
            if v.is_paused {
                continue;
            }
            let [patch_l, patch_r] = v.output_patch;
            for f in 0..n_frames {
                if v.position >= v.trim_end_frame {
                    if v.loop_ {
                        v.position = v.trim_start_frame;
                    } else if let Some(next) = v.next.take() {
                        v.buffer = next.buffer;
                        v.channels = next.channels;
                        v.sample_rate = next.sample_rate;
                        v.trim_start_frame = next.trim_start_frame;
                        v.trim_end_frame = next.trim_end_frame;
                        v.position = next.trim_start_frame;
                        self.events.push(MixerEvent::Advance {
                            cue_id: v.cue_id.clone(),
                            token: next.token,
                        });
                    } else {
                        self.removals.push((index, "completed"));
                        break;
                    }
                }
                let idx = v.position * v.channels;
                // Non-finite samples (NaN, +/-Infinity) are silenced on both sides, -0 reads as 0,
                // and a missing right sample falls back to the left (WO-018). On a 1-channel
                // buffer `idx + 1` is the next frame, as in the original.
                let finite = |x: f32| {
                    if x.is_finite() && x != 0.0 {
                        f64::from(x)
                    } else {
                        0.0
                    }
                };
                let left = element(&v.buffer, idx).map_or(0.0, finite);
                let right = element(&v.buffer, idx + 1.0).map_or(left, finite);
                let vol = v.current_gain * v.duck_gain * master;
                let mut out_l = left * vol;
                let mut out_r = right * vol;
                let base = f as f64 * n_ch;
                if patch_r != patch_l {
                    add_to(out, base + patch_l, out_l);
                    add_to(out, base + patch_r, out_r);
                } else {
                    // Both sides to one output: fold down, half of each (WO-005).
                    out_l = (out_l + out_r) * 0.5;
                    out_r = out_l;
                    add_to(out, base + patch_l, out_l);
                }
                let abs_l = if out_l < 0.0 { -out_l } else { out_l };
                let abs_r = if out_r < 0.0 { -out_r } else { out_r };
                if abs_l > v.peak_accum {
                    v.peak_accum = abs_l;
                }
                if abs_r > v.peak_accum {
                    v.peak_accum = abs_r;
                }
                v.position += 1.0;
                if v.duck_gain != v.duck_target {
                    v.duck_gain = step_ramp(v.duck_gain, v.duck_target, v.duck_step);
                }
                if v.gain_target != v.current_gain {
                    v.current_gain = step_ramp(v.current_gain, v.gain_target, v.gain_step);
                }
                if v.stopping && v.current_gain == 0.0 {
                    self.removals.push((index, "stopped"));
                    break;
                }
            }
        }
        // In iteration order, so "the cue's last voice" is decided as the original decides it.
        for (removed, &(index, reason)) in self.removals.iter().enumerate() {
            if let Some((_, voice)) = self.voices.shift_remove_index(index - removed) {
                let cue_id = voice.cue_id;
                if !self.voices.values().any(|v| v.cue_id == cue_id) {
                    self.events.push(MixerEvent::Complete { cue_id, reason });
                }
            }
        }
    }
}
