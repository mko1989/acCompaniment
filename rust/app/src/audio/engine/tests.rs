use super::stream::{CallbackClock, clamp_buffer, stream_error};
use super::*;
use crate::core::cue_engine::AudioEngine;
use crate::core::soundboard_mixer::PlayOptions;

#[test]
fn the_buffer_size_is_clamped_into_a_range_the_device_reports() {
    // ALSA's "default" on the owner's Ubuntu box: only 1024, reported on another channel
    // count than the stream's; asking for 512 failed every cue (WO-045).
    assert_eq!(clamp_buffer(512, 2, &[(1, 1024, 1024)]), 1024);
    assert_eq!(clamp_buffer(512, 2, &[(1, 1024, 1024), (2, 64, 4096)]), 512);
    assert_eq!(clamp_buffer(8192, 2, &[(2, 64, 4096)]), 4096);
    assert_eq!(clamp_buffer(512, 2, &[]), 512);
}

/// WO-024: a stream that still counts as running but whose callback no longer runs (killed,
/// the error not yet reported): the status must still include every command sent.
#[test]
fn settled_report_applies_commands_a_stalled_stream_never_took() {
    let mut engine = CpalEngine::new();
    engine.ensure_mixer();
    engine.stream_open = true;
    engine.alive.store(true, Ordering::SeqCst);
    engine.period_sec = 0.01;
    engine.post(Cmd::Master(0.5));
    engine.post(Cmd::Master(0.25));
    let applied = engine.settled_report().applied;
    assert_eq!(applied, engine.posted, "commands the status reflects");
}

/// WO-028: cpal reports an overload (a dropout) through the error callback; the stream runs on.
#[test]
fn an_overload_leaves_the_stream_running() {
    let alive = AtomicBool::new(true);
    let errors = Mutex::new(Vec::new());
    let dropouts = Dropouts::default();
    stream_error(&cpal::ErrorKind::Xrun.into(), &alive, &errors, &dropouts);
    assert!(alive.load(Ordering::SeqCst), "stream still counted running");
    assert!(errors.lock().unwrap().is_empty(), "no engine error");
    assert_eq!(
        dropouts.underflows.load(Ordering::Relaxed),
        1,
        "counted as an underflow"
    );
    // A real failure still stops it.
    stream_error(
        &cpal::ErrorKind::StreamInvalidated.into(),
        &alive,
        &errors,
        &dropouts,
    );
    assert!(!alive.load(Ordering::SeqCst));
    assert_eq!(errors.lock().unwrap().len(), 1);
}

/// WO-029: a callback more than two periods after the previous one is a late buffer, and
/// the counts come out as the worker's log line, then reset.
#[test]
fn a_late_callback_is_reported_as_a_dropout() {
    let dropouts = Dropouts::default();
    let mut clock = CallbackClock::default();
    let period = Duration::from_millis(10);
    let t0 = Instant::now();
    clock.tick(t0, period, &dropouts);
    clock.tick(t0 + Duration::from_millis(15), period, &dropouts);
    assert_eq!(
        dropouts.take_report(DROPOUT_REPORT_INTERVAL),
        None,
        "on time: nothing"
    );
    clock.tick(t0 + Duration::from_millis(50), period, &dropouts);
    dropouts.underflows.fetch_add(2, Ordering::Relaxed);
    assert_eq!(
        dropouts.take_report(DROPOUT_REPORT_INTERVAL).as_deref(),
        Some(
            "WorkerMixer: Audio dropouts in the last 5s: 2 underflow(s) reported by the \
             driver, 1 late buffer(s) (worst gap 35.0 ms, buffer period 10.0 ms)"
        )
    );
    assert_eq!(dropouts.take_report(DROPOUT_REPORT_INTERVAL), None, "reset");
}

/// A 16-bit stereo WAV of `frames` frames of a quiet ramp at `rate`, in a fresh temp dir.
fn test_wav(rate: u32, frames: u32) -> String {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "accompaniment-engine-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("tone-{rate}-{frames}.wav"));
    let data_len = frames * 4;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes()); // channels
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for f in 0..frames {
        let s = ((f % 200) as i16 - 100) * 50;
        wav.extend_from_slice(&s.to_le_bytes());
        wav.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(&path, wav).unwrap();
    path.to_string_lossy().into_owned()
}

/// WO-061: a buffer decoded before a sample-rate change is at the old rate; the mixer steps one
/// buffer frame per output frame, so playing it at the new rate is out of tune. The next load
/// after the change must decode again, at the new rate.
#[test]
fn a_sample_rate_change_decodes_cached_buffers_again_at_the_new_rate() {
    let path = test_wav(48000, 4800);
    let mut engine = CpalEngine::new();
    engine.apply_values(&json!({ "audioSampleRate": 48000 }));
    let before = engine.load(&path).unwrap();
    assert_eq!(before.sample_rate, 48000);
    assert_eq!(before.buffer.len(), 4800 * 2);
    engine.apply_values(&json!({ "audioSampleRate": 44100 }));
    let after = engine.load(&path).unwrap();
    assert_eq!(after.sample_rate, 44100, "decoded at the new rate");
    let frames = after.buffer.len() / after.channels;
    assert!(
        frames.abs_diff(4410) <= 2,
        "0.1 s at 44.1 kHz is 4410 frames, got {frames}"
    );
    let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
}

/// WO-062: the audio callback pushes into the status report's peak list; the core must hand it
/// back with its capacity, or the callback's next push allocates.
#[test]
fn the_status_reports_peak_list_keeps_its_capacity_across_syncs() {
    let mut engine = CpalEngine::new();
    engine.ensure_mixer();
    for round in 0..3 {
        {
            let mut r = engine.report.lock().unwrap();
            assert!(
                r.peaks.capacity() >= 256,
                "round {round}: the callback's peak list has capacity {}",
                r.peaks.capacity()
            );
            r.peaks
                .push((Arc::from("cue"), 0.25 * f64::from(round + 1)));
            r.fresh = true;
        }
        engine.sync();
        assert_eq!(
            engine.peaks.get("cue").copied(),
            Some(0.25 * f64::from(round + 1))
        );
        engine.peaks.clear();
    }
}

/// A cue the engine counts as playing, as `do_play` leaves it: `frames` of silence.
fn track_playing(engine: &mut CpalEngine, cue: &str, frames: usize) {
    engine.seq += 1;
    let seq = engine.seq;
    engine.cues.insert(
        cue.to_string(),
        CueTrack {
            voices: 1,
            paused: false,
            seq,
            stopping: false,
            posted_at: u64::MAX,
        },
    );
    engine.playing.insert(
        cue.to_string(),
        PlaybackInfo {
            file_path: json!("/tmp/x.wav"),
            trim_start_time: json!(0),
            trim_end_time: json!(0.001),
            volume: json!(1),
            fade_in_time: json!(0),
            fade_out_time: json!(0),
            loop_: json!(false),
            is_paused: false,
            output_patch: vec![0.0, 1.0],
        },
    );
    engine.post(Cmd::Play {
        cue: Arc::from(cue),
        seq,
        buffer: Arc::from(vec![0.0f32; frames * 2].into_boxed_slice()),
        opts: Box::new(PlayOptions {
            channels: Some(2.0),
            sample_rate: Some(48000.0),
            ..PlayOptions::default()
        }),
    });
    engine.cues.get_mut(cue).unwrap().posted_at = engine.posted;
}

/// Fills the audio thread's event queue, then renders `frames`.
fn render_with_a_full_event_queue(engine: &CpalEngine, frames: usize) {
    let state = engine.state.clone().unwrap();
    let mut st = state.lock().unwrap();
    while st
        .events
        .push(AudioEvent::Advanced {
            cue: Arc::from("filler"),
            token: None,
            seq: None,
        })
        .is_ok()
    {}
    let mut out = vec![0.0f32; frames * 2];
    st.render(&mut out, 2);
}

/// WO-066: a cue ends while the event queue is full (the core stalled): its `Complete` can't be
/// queued. The engine must still learn that it ended, not count it playing for ever.
#[test]
fn a_cue_that_ends_while_the_event_queue_is_full_still_ends() {
    let mut engine = CpalEngine::new();
    engine.ensure_mixer();
    track_playing(&mut engine, "cue", 48);
    render_with_a_full_event_queue(&engine, 256);
    let events = engine.take_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            EngineEvent::PlaybackEnd { cue_id, reason } if cue_id == "cue" && reason == "completed"
        )),
        "the cue's end is reported"
    );
    assert!(!engine.is_playing("cue"), "no longer counted playing");
    assert!(!engine.cues.contains_key("cue"));
}

/// WO-066: the reconcile ends only cues whose play the status reflects: one the audio thread
/// hasn't taken yet has no voice in it, but hasn't ended.
#[test]
fn the_reconcile_leaves_a_cue_whose_play_the_audio_thread_has_not_taken() {
    let mut engine = CpalEngine::new();
    engine.ensure_mixer();
    track_playing(&mut engine, "ended", 48);
    render_with_a_full_event_queue(&engine, 256);
    // A stream runs from here on: commands wait for its callback (which never comes here).
    engine.alive.store(true, Ordering::SeqCst);
    track_playing(&mut engine, "queued", 48);
    let events = engine.take_events();
    let ended: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::PlaybackEnd { cue_id, .. } => Some(cue_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(ended, ["ended"]);
    assert!(engine.cues.contains_key("queued"), "still playing");
    assert!(engine.is_playing("queued"));
}

/// WO-066: a cue fading out after a stop ends "stopped" (not "completed", which would advance a
/// playlist) when its end is reconciled.
#[test]
fn a_cue_stopped_with_a_fade_is_reconciled_as_stopped() {
    let mut engine = CpalEngine::new();
    engine.ensure_mixer();
    track_playing(&mut engine, "cue", 48000);
    engine.stop_cue("cue", true, 0.001);
    assert!(engine.cues.get("cue").is_some_and(|t| t.stopping));
    render_with_a_full_event_queue(&engine, 256);
    let events = engine.take_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            EngineEvent::PlaybackEnd { cue_id, reason } if cue_id == "cue" && reason == "stopped"
        )),
        "ended as stopped"
    );
    assert!(!engine.is_playing("cue"));
}

/// WO-066: with nothing dropped, a cue's end comes from its own event as before.
#[test]
fn a_cue_that_ends_reports_its_end_once() {
    let mut engine = CpalEngine::new();
    engine.ensure_mixer();
    track_playing(&mut engine, "cue", 48);
    {
        let state = engine.state.clone().unwrap();
        let mut out = vec![0.0f32; 512];
        state.lock().unwrap().render(&mut out, 2);
    }
    let mut ends = engine.take_events();
    ends.extend(engine.take_events());
    let ends = ends
        .iter()
        .filter(|e| matches!(e, EngineEvent::PlaybackEnd { .. }))
        .count();
    assert_eq!(ends, 1);
    assert_eq!(engine.report.lock().unwrap().dropped_events, 0);
}

/// WO-065: the period and the log follow the size the stream opened with.
#[test]
fn the_opened_buffer_size_is_what_the_backend_reports() {
    use super::stream::{buffer_description, opened_buffer_frames};
    assert_eq!(opened_buffer_frames(Some(1024), Some(512)), Some(1024));
    assert_eq!(opened_buffer_frames(None, Some(4096)), Some(4096));
    assert_eq!(opened_buffer_frames(Some(0), None), None);
    assert_eq!(buffer_description(Some(512), 512), "buffer 512");
    assert_eq!(
        buffer_description(Some(4096), 1 << 20),
        "buffer 4096 (asked for 1048576)"
    );
    assert_eq!(
        buffer_description(None, 512),
        "buffer: the device's own (asked for 512)"
    );
}
