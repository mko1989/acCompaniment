//! Taking what the audio thread reported: events, errors, dropouts and the status report.

use std::time::{Duration, Instant};

use indexmap::IndexMap;
use serde_json::Value;

use super::audio_thread::{AudioEvent, Report};
use super::{CpalEngine, DROPOUT_REPORT_INTERVAL};
use crate::core::cue_engine::{EngineEvent, strict_eq};
use crate::core::jsv;
use crate::js;

impl CpalEngine {
    /// Take what the audio thread reported: events (`complete`, `advanced`), engine errors and
    /// the latest status (`_onMessage`, `_applyStatus`).
    pub(super) fn sync(&mut self) {
        self.apply_if_no_stream();
        // The status before the events: whatever the audio thread sent before writing it is in
        // the queue by now, so the events taken below cover everything it reflects (WO-066).
        let mut fresh = false;
        let mut status = None;
        if let Ok(mut r) = self.report.lock() {
            status = Some((r.applied, r.dropped_events));
            if r.fresh {
                r.fresh = false;
                fresh = true;
                self.last_voices.clear();
                self.last_voices.extend(r.voices.iter().cloned());
                // Swapped, not taken: the list the audio thread pushes into keeps its capacity,
                // so the callback doesn't allocate (WO-062).
                std::mem::swap(&mut r.peaks, &mut self.peak_spare);
            }
        }
        let mut events = Vec::new();
        if let Some(rx) = self.event_rx.as_mut() {
            while let Ok(e) = rx.pop() {
                events.push(e);
            }
        }
        for e in events {
            match e {
                AudioEvent::Complete { cue, reason, seq } => {
                    let cue = cue.to_string();
                    let matches = self.cues.get(&cue).is_some_and(|c| Some(c.seq) == seq);
                    if matches {
                        self.cues.shift_remove(&cue);
                        self.handle_playback_end(&cue, reason);
                    }
                }
                AudioEvent::Advanced { cue, token, seq } => {
                    let cue = cue.to_string();
                    let matches = self.cues.get(&cue).is_some_and(|c| Some(c.seq) == seq);
                    if matches {
                        self.handle_playback_advance(&cue, token.unwrap_or_else(js::undefined));
                    }
                }
            }
        }
        let errors: Vec<Value> = self
            .errors
            .lock()
            .map(|mut l| std::mem::take(&mut *l))
            .unwrap_or_default();
        if !errors.is_empty() {
            for error in &errors {
                eprintln!(
                    "AudioEngineWorker: RtAudio error ({}): {}",
                    jsv::to_js_string(error.get("type").unwrap_or(&Value::Null)),
                    jsv::to_js_string(error.get("message").unwrap_or(&Value::Null))
                );
            }
            self.stream_open = false;
            // RtAudio's stream lives through what kills cpal's (a device rate change): reopen,
            // and the voices carry on (WO-025). Reported to the UI only if that fails.
            if !self.reopen_after_error() {
                self.pending
                    .extend(errors.into_iter().map(EngineEvent::Error));
            }
        }
        if self.dropouts_reported_at.elapsed() >= DROPOUT_REPORT_INTERVAL {
            self.dropouts_reported_at = Instant::now();
            if let Some(line) = self.dropouts.take_report(DROPOUT_REPORT_INTERVAL) {
                eprintln!("{line}");
            }
        }
        if fresh {
            for (cue, level) in self.peak_spare.drain(..) {
                let entry = self.peaks.entry(cue.to_string()).or_insert(0.0);
                *entry = entry.max(level);
            }
            let mut counts: IndexMap<String, (usize, Option<u64>)> = IndexMap::new();
            for (v, seq) in &self.last_voices {
                let e = counts.entry(v.cue_id.to_string()).or_insert((0, *seq));
                e.0 += 1;
            }
            for (cue, track) in self.cues.iter_mut() {
                if let Some((count, seq)) = counts.get(cue)
                    && *count > 0
                    && *seq == Some(track.seq)
                {
                    track.voices = *count;
                }
            }
        }
        if let Some((applied, dropped)) = status {
            self.reconcile_dropped_events(applied, dropped);
        }
    }

    /// Ends the cues whose end the audio thread couldn't report. An event that didn't fit in the
    /// queue (the core stalled) is counted in the status (WO-066); a cue whose latest play that
    /// status reflects, and which has no voice in it, has ended: it ends here as its lost
    /// `Complete` would have ended it. (A lost `Advanced` can't be recovered this way: the cue
    /// plays on into its next item and ends as usual.)
    fn reconcile_dropped_events(&mut self, applied: u64, dropped: u64) {
        if dropped <= self.reconciled_drops {
            return;
        }
        eprintln!(
            "AudioEngine: {} event(s) lost (the event queue was full); ending the cues that are no \
             longer playing",
            dropped - self.reconciled_drops
        );
        self.reconciled_drops = dropped;
        let voices = &self.last_voices;
        let ended: Vec<String> = self
            .cues
            .iter()
            .filter(|(cue, track)| {
                track.posted_at <= applied && !voices.iter().any(|(v, _)| *v.cue_id == ***cue)
            })
            .map(|(cue, _)| cue.clone())
            .collect();
        for cue in ended {
            let stopping = self.cues.shift_remove(&cue).is_some_and(|t| t.stopping);
            self.handle_playback_end(&cue, if stopping { "stopped" } else { "completed" });
        }
    }

    fn handle_playback_end(&mut self, cue: &str, reason: &str) {
        self.playing.shift_remove(cue);
        self.queued_next.remove(cue);
        self.pending.push(EngineEvent::PlaybackEnd {
            cue_id: cue.to_string(),
            reason: reason.to_string(),
        });
    }

    fn handle_playback_advance(&mut self, cue: &str, token: Value) {
        let next = self.queued_next.get(cue).cloned();
        if let Some(next) = next
            && strict_eq(Some(&next.token), Some(&token))
            && let Some(info) = self.playing.get_mut(cue)
        {
            self.queued_next.remove(cue);
            info.file_path = next.file_path;
            info.trim_start_time = next.trim_start_time;
            info.trim_end_time = next.trim_end_time;
        }
        self.pending.push(EngineEvent::Advance {
            cue_id: cue.to_string(),
            token,
        });
    }

    /// The latest status report, once it reflects every command posted so far. The worker
    /// reports straight after each command, so in the original the voices a request reads right
    /// after a play or stop already show it; here the audio thread applies commands at its next
    /// callback, so wait for that (a few periods at most) rather than report the state before.
    pub(super) fn settled_report(&self) -> std::sync::MutexGuard<'_, Report> {
        let lock = || self.report.lock().unwrap_or_else(|e| e.into_inner());
        if !self.stream_running() {
            self.apply_if_no_stream();
            return lock();
        }
        let wait = (self.period_sec * 3.0 + 0.02).min(0.2);
        let deadline = Instant::now() + Duration::from_secs_f64(wait);
        // Past the deadline the callback isn't coming (a stream killed but not yet reported
        // dead, or a very long period): apply the commands here (WO-024). The callback only
        // `try_lock`s, so taking the state is safe; if the callback holds it, it is applying
        // them right now - wait for it, up to a hard limit.
        let hard_deadline = deadline + Duration::from_millis(200);
        loop {
            if !self.stream_running() {
                self.apply_if_no_stream();
                return lock();
            }
            let report = lock();
            if report.applied >= self.posted {
                return report;
            }
            drop(report);
            let now = Instant::now();
            if now >= deadline
                && let Some(state) = &self.state
                && let Ok(mut st) = state.try_lock()
            {
                st.drain_commands();
                st.publish_status();
                drop(st);
                return lock();
            }
            if now >= hard_deadline {
                return lock();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
