//! The audio thread's side (`audioEngineWorker.js`): the commands it takes, the events and
//! status it reports, and the state it renders from. Runs in the audio callback.

use std::sync::{Arc, Mutex};

use rtrb::{Consumer, Producer};
use serde_json::Value;

use super::{SCRATCH_FRAMES, STATUS_INTERVAL_SEC};
use crate::core::soundboard_mixer::{Mixer, MixerEvent, PlayOptions, VoiceStatus};

/// A command for the audio thread (`WorkerMixer._post`).
pub(super) enum Cmd {
    Play {
        cue: Arc<str>,
        seq: u64,
        buffer: Arc<[f32]>,
        opts: Box<PlayOptions>,
    },
    QueueNext {
        cue: Arc<str>,
        buffer: Arc<[f32]>,
        opts: Box<PlayOptions>,
    },
    ClearNext(Arc<str>),
    Stop(Arc<str>, f64),
    SetGain(Arc<str>, f64, f64),
    SetDuck(Arc<str>, f64, f64),
    Pause(Arc<str>),
    Resume(Arc<str>),
    Master(f64),
    Format(Option<f64>, Option<f64>),
}

/// What the audio thread reports back (`complete` / `advanced` messages, with the play's seq).
pub(super) enum AudioEvent {
    Complete {
        cue: Arc<str>,
        reason: &'static str,
        seq: Option<u64>,
    },
    Advanced {
        cue: Arc<str>,
        token: Option<Value>,
        seq: Option<u64>,
    },
}

/// The worker's `status` message: voices (with the seq the audio thread knows for their cue) and
/// the peak levels since the last report.
#[derive(Default)]
pub(super) struct Report {
    pub(super) voices: Vec<(VoiceStatus, Option<u64>)>,
    pub(super) peaks: Vec<(Arc<str>, f64)>,
    pub(super) fresh: bool,
    /// How many commands the audio thread had applied when it wrote this report.
    pub(super) applied: u64,
    /// How many events it had dropped (its event queue full) when it wrote this report: with
    /// `voices`, what the core needs to tell which cues ended unreported (WO-066).
    pub(super) dropped_events: u64,
}

/// The audio thread's side: the mixer and its queues (`audioEngineWorker.js`).
pub(super) struct AudioState {
    pub(super) mixer: Mixer,
    pub(super) cmds: Consumer<Cmd>,
    pub(super) events: Producer<AudioEvent>,
    pub(super) play_seqs: std::collections::HashMap<Arc<str>, u64>,
    pub(super) report: Arc<Mutex<Report>>,
    pub(super) voice_buf: Vec<VoiceStatus>,
    pub(super) peak_buf: Vec<(Arc<str>, f64)>,
    pub(super) scratch: Vec<f32>,
    pub(super) frames_since_status: f64,
    pub(super) status_due: bool,
    pub(super) was_active: bool,
    pub(super) applied: u64,
    /// Events that didn't fit in the queue, since the mixer was made (WO-066).
    pub(super) dropped_events: u64,
}

impl AudioState {
    fn apply(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Play {
                cue,
                seq,
                buffer,
                opts,
            } => {
                self.play_seqs.insert(cue.clone(), seq);
                self.mixer.play_cue(&cue, buffer, &opts);
            }
            Cmd::QueueNext { cue, buffer, opts } => {
                self.mixer.queue_next(&cue, buffer, &opts);
            }
            Cmd::ClearNext(cue) => self.mixer.clear_next(&cue),
            Cmd::Stop(cue, fade) => {
                self.mixer.stop_cue(&cue, fade);
                if !self.mixer.has_cue(&cue) {
                    self.play_seqs.remove(&cue);
                }
            }
            Cmd::SetGain(cue, volume, ramp) => {
                self.mixer.set_gain(&cue, volume, ramp);
            }
            Cmd::SetDuck(cue, m, fade) => {
                self.mixer.set_duck(&cue, m, fade);
            }
            Cmd::Pause(cue) => {
                self.mixer.pause_cue(&cue);
            }
            Cmd::Resume(cue) => {
                self.mixer.resume_cue(&cue);
            }
            Cmd::Master(v) => self.mixer.set_master_gain(v),
            Cmd::Format(rate, channels) => {
                if let Some(r) = rate.filter(|r| *r != 0.0 && !r.is_nan()) {
                    self.mixer.sample_rate = r;
                }
                if let Some(c) = channels.filter(|c| *c != 0.0 && !c.is_nan()) {
                    self.mixer.channel_count = c;
                }
            }
        }
        self.applied += 1;
        self.status_due = true;
    }

    pub(super) fn drain_commands(&mut self) {
        while let Ok(cmd) = self.cmds.pop() {
            self.apply(cmd);
        }
    }

    /// Sends the mixer's events to the core. They are moved, not cloned (a token clone would
    /// allocate here, WO-062). One that doesn't fit (the core stalled, the queue full) is counted
    /// and reported in the status, from which the core reconciles (WO-066).
    fn forward_events(&mut self) {
        for event in self.mixer.drain_events() {
            let event = match event {
                MixerEvent::Advance { cue_id, token } => AudioEvent::Advanced {
                    seq: self.play_seqs.get(&cue_id).copied(),
                    cue: cue_id,
                    token,
                },
                MixerEvent::Complete { cue_id, reason } => AudioEvent::Complete {
                    seq: self.play_seqs.remove(&cue_id),
                    cue: cue_id,
                    reason,
                },
            };
            if self.events.push(event).is_err() {
                self.dropped_events += 1;
                self.status_due = true;
            }
        }
    }

    /// `sendStatus()`: only while something plays, and once more after it stops.
    pub(super) fn publish_status(&mut self) {
        let active = self.mixer.active_count() > 0;
        let Ok(mut report) = self.report.try_lock() else {
            return; // the core is reading it: next period
        };
        report.applied = self.applied;
        report.dropped_events = self.dropped_events;
        self.status_due = false;
        self.frames_since_status = 0.0;
        if !active && !self.was_active {
            return;
        }
        self.was_active = active;
        self.mixer.status_into(&mut self.voice_buf);
        report.voices.clear();
        for v in self.voice_buf.drain(..) {
            let seq = self.play_seqs.get(&v.cue_id).copied();
            report.voices.push((v, seq));
        }
        self.mixer.drain_peak_levels_into(&mut self.peak_buf);
        for (cue, level) in self.peak_buf.drain(..) {
            match report.peaks.iter_mut().find(|(c, _)| *c == cue) {
                Some((_, l)) => *l = l.max(level),
                None => report.peaks.push((cue, level)),
            }
        }
        report.fresh = true;
    }

    /// One callback: commands, render (`device_channels` wide), events, status.
    pub(super) fn render(&mut self, out: &mut [f32], device_channels: usize) {
        self.drain_commands();
        let cc = (self.mixer.channel_count as usize).clamp(1, device_channels.max(1));
        let frames = out.len() / device_channels.max(1);
        if cc == device_channels {
            self.mixer.render(out, frames, cc);
            self.forward_events();
        } else {
            // The device is wider than the engine's channel count (ADR-018): render the engine's
            // channels and leave the rest silent.
            out.fill(0.0);
            let mut done = 0;
            while done < frames {
                let n = (frames - done).min(SCRATCH_FRAMES);
                let scratch = &mut self.scratch[..n * cc];
                self.mixer.render(scratch, n, cc);
                for f in 0..n {
                    let dst = (done + f) * device_channels;
                    out[dst..dst + cc].copy_from_slice(&scratch[f * cc..f * cc + cc]);
                }
                self.forward_events();
                done += n;
            }
        }
        self.frames_since_status += frames as f64;
        if self.status_due
            || self.frames_since_status >= self.mixer.sample_rate * STATUS_INTERVAL_SEC
        {
            self.publish_status();
        }
    }
}
