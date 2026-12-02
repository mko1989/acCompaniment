//! Starting up, the playback-time broadcast, the app config and the debounced workspace save.

use super::helpers::{get, js_max, nullish, num, number, strict_eq};
use super::{AUDIO_ENGINE_CONFIG_KEYS, CueManager};
use crate::core::clock::TimerKind;
use crate::core::jsv::{self, Obj};
use crate::js;
use indexmap::IndexMap;
use serde_json::{Value, json};

impl CueManager {
    // --- Lifecycle ------------------------------------------------------------------------

    pub fn initialize(&mut self) -> Result<(), String> {
        let _ = self.cdm.cleanup_orphan_workspace_files();
        self.open_startup_project()?;
        let config = self.audio_engine_config();
        self.engine.init(&config);
        self.engine.set_playback_end_callback();
        self.engine.set_playback_advance_callback();
        self.engine.set_engine_error_callback();
        self.start_playback_time_broadcast();
        Ok(())
    }

    /// Reopens the project that was open last; failing that the most recently changed one that
    /// loads; failing that (none, or none loads) a new one. A project that doesn't load is
    /// logged and left as it is on disk (WO-070: there used to be no project open, and every
    /// edit was lost).
    fn open_startup_project(&mut self) -> Result<(), String> {
        let workspaces = self.cdm.get_all_workspaces(false);
        let last_opened = self.cfg("lastOpenedProjectId").cloned();
        let is_last = |w: &&Value| strict_eq(w.get("id"), last_opened.as_ref());
        let ids: Vec<Value> = workspaces
            .iter()
            .filter(is_last)
            .chain(workspaces.iter().filter(|w| !is_last(w)))
            .map(|w| w.get("id").cloned().unwrap_or(Value::Null))
            .collect();
        for id in &ids {
            let r = self.cdm.load_workspace(id);
            if jsv::truthy_opt(r.get("success")) {
                return Ok(());
            }
            let error = r.get("error").map(jsv::to_js_string).unwrap_or_default();
            eprintln!(
                "Projects: could not open project {}: {error}",
                jsv::to_js_string(id)
            );
        }
        if !ids.is_empty() {
            eprintln!("Projects: no project could be opened; starting a new one");
        }
        self.cdm
            .create_workspace(Some(&json!("Default Workspace")), None, &json!({}))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn audio_engine_config(&self) -> Value {
        json!({
            "audioOutputDeviceId": nullish(self.cfg("audioOutputDeviceId"), json!("default")),
            "audioOutputChannelCount": nullish(self.cfg("audioOutputChannelCount"), json!(2)),
            "audioSampleRate": nullish(self.cfg("audioSampleRate"), json!(48000)),
            "audioBufferSize": nullish(self.cfg("audioBufferSize"), json!(512)),
            "pcmCacheDir": self.pcm_cache_dir.clone(),
        })
    }

    pub(super) fn format_time_mmss(seconds: f64) -> String {
        let s0 = if seconds.is_nan() || seconds == 0.0 {
            0.0
        } else {
            seconds
        };
        let sec = js_max(0.0, s0.floor());
        let m = (sec / 60.0).floor();
        let s = sec % 60.0;
        format!(
            "{:0>2}:{:0>2}",
            js::number_to_string(m),
            js::number_to_string(s)
        )
    }

    fn start_playback_time_broadcast(&mut self) {
        if let Some(id) = self.playback_time_interval.take() {
            self.clock.clear(id);
        }
        self.playback_time_interval = Some(self.clock.set_interval(TimerKind::PlaybackTime, 100.0));
    }

    pub(super) fn playback_time_tick(&mut self) {
        if !self.engine.is_initialized() {
            return;
        }
        let playing = self.engine.voices();
        let peak_levels = self.engine.drain_peak_levels();
        // One update per cue; with layered voices the newest one drives the display.
        let mut newest: IndexMap<String, Value> = IndexMap::new();
        let mut counts: IndexMap<String, usize> = IndexMap::new();
        for entry in playing {
            let id = jsv::to_js_string(entry.get("cueId").unwrap_or(&Value::Null));
            *counts.entry(id.clone()).or_insert(0) += 1;
            newest.insert(id, entry);
        }
        for (cue_id, entry) in newest {
            let cue = self.get_cue(&cue_id);
            let f = |k: &str| number(entry.get(k));
            let total_time = f("trimEndSec") - f("trimStartSec");
            let current_time = js_max(0.0, f("positionSec") - f("trimStartSec"));
            let remaining = js_max(0.0, total_time - current_time);
            let paused = jsv::truthy_opt(entry.get("isPaused"));
            let mut p = Obj::new();
            p.insert(
                "cueId".into(),
                entry.get("cueId").cloned().unwrap_or(Value::Null),
            );
            p.insert(
                "cueName".into(),
                jsv::or(cue.as_ref().and_then(|c| get(c, "name")), json!("")),
            );
            p.insert("currentTimeSec".into(), num(current_time));
            p.insert("totalDurationSec".into(), num(total_time));
            p.insert("remainingTimeSec".into(), num(remaining));
            p.insert(
                "currentTimeFormatted".into(),
                json!(Self::format_time_mmss(current_time)),
            );
            p.insert(
                "totalDurationFormatted".into(),
                json!(Self::format_time_mmss(total_time)),
            );
            p.insert(
                "remainingTimeFormatted".into(),
                json!(Self::format_time_mmss(remaining)),
            );
            p.insert(
                "status".into(),
                json!(if paused { "paused" } else { "playing" }),
            );
            p.insert(
                "peakLevel".into(),
                if paused {
                    json!(0)
                } else {
                    jsv::or(peak_levels.get(&cue_id), json!(0))
                },
            );
            p.insert(
                "isFadingIn".into(),
                json!(jsv::truthy_opt(entry.get("isFadingIn"))),
            );
            p.insert(
                "isFadingOut".into(),
                json!(jsv::truthy_opt(entry.get("isFadingOut"))),
            );
            let fade = number(Some(&jsv::or(entry.get("fadeRemainingSec"), json!(0))));
            p.insert(
                "fadeTimeRemainingMs".into(),
                num(js::math_round(fade * 1000.0)),
            );
            p.insert(
                "isDucked".into(),
                json!(jsv::truthy_opt(entry.get("isDucked"))),
            );
            p.insert("duckGain".into(), nullish(entry.get("duckGain"), json!(1)));
            p.insert(
                "voiceCount".into(),
                json!(counts.get(&cue_id).copied().unwrap_or(0)),
            );
            if let Some(cue) = &cue {
                for (k, v) in self.playlist_position(cue) {
                    p.insert(k, v);
                }
            }
            self.ws
                .broadcast(json!({ "type": "playback-time-update", "payload": p }));
        }
    }

    /// Every cue making (or, paused, holding) sound.
    pub(super) fn active_cue_ids(&self) -> Vec<String> {
        self.engine.playing_cue_ids()
    }

    pub fn get_config(&self) -> &Value {
        &self.config
    }

    pub fn set_config(&mut self, config: Value) {
        self.config = config;
    }

    /// `applyConfig(prevConfig, nextConfig)`.
    pub fn apply_config(&mut self, prev: &Value, next: Value) -> Value {
        self.set_config(next);
        let changed = AUDIO_ENGINE_CONFIG_KEYS
            .iter()
            .any(|k| !strict_eq(get(prev, k), get(&self.config, k)));
        if !changed {
            return json!({ "success": true, "unchanged": true });
        }
        self.apply_audio_engine_config()
    }

    pub fn apply_audio_engine_config(&mut self) -> Value {
        if !self.engine.playing_cue_ids().is_empty() {
            self.stop_all_cues(Some(&json!("stop")));
        }
        let config = self.audio_engine_config();
        let result = self.engine.apply_audio_config(&config);
        if let Some(rate) = self.cfg("audioSampleRate").cloned()
            && jsv::truthy(&rate)
        {
            self.afm.set_pcm_sample_rate(&rate);
        }
        result
    }

    pub(super) fn schedule_persist_workspace(&mut self) {
        if let Some(id) = self.save_debounce_timer.take() {
            self.clock.clear(id);
        }
        self.save_debounce_timer = Some(
            self.clock
                .set_timeout(TimerKind::SaveDebounce, self.save_debounce_ms),
        );
    }

    pub(super) fn on_save_debounce(&mut self) {
        self.save_debounce_timer = None;
        let _ = self.cdm.save_workspace(None, None);
    }

    pub fn flush_persist_workspace(&mut self) -> Value {
        self.save_workspace(None, None)
    }

    pub fn save_workspace(&mut self, name: Option<&Value>, description: Option<&Value>) -> Value {
        let result = self.cdm.save_workspace(name, description);
        if super::helpers::success(&result)
            && let Some(id) = self.save_debounce_timer.take()
        {
            self.clock.clear(id);
        }
        result
    }
}
