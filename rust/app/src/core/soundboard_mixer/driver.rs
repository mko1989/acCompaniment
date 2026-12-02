//! The deterministic driver (`runMixer` in the shim).

use super::{Mixer, MixerEvent, MixerStatus, PlayOptions};
use crate::js;
use serde_json::{Map, Value, json};
use std::sync::Arc;

// ---- the driver (`runMixer` in the shim) ----------------------------------------------------

fn num(v: Option<&Value>) -> Option<f64> {
    v.and_then(js::as_number)
}

/// JS truthiness of a JSON value.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(v) => js::as_number(v).is_none_or(|n| n != 0.0 && !n.is_nan()),
    }
}

fn play_options(v: Option<&Value>) -> PlayOptions {
    let get = |k: &str| v.and_then(|o| o.get(k));
    PlayOptions {
        channels: num(get("channels")),
        sample_rate: num(get("sampleRate")),
        trim_start_time: num(get("trimStartTime")),
        trim_end_time: num(get("trimEndTime")),
        volume: num(get("volume")),
        fade_in_time: num(get("fadeInTime")),
        output_patch: get("outputPatch")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(js::as_number).collect()),
        duck_gain: num(get("duckGain")),
        new_instance: truthy(get("newInstance")),
        loop_: truthy(get("loop")),
        token: get("token").cloned(),
    }
}

fn status_json(s: &MixerStatus) -> Value {
    let playing: Vec<Value> = s
        .playing
        .iter()
        .map(|p| {
            json!({
                "cueId": &*p.cue_id, "voiceId": &*p.voice_id, "isPaused": p.is_paused,
                "stopping": p.stopping, "isFadingOut": p.is_fading_out, "isFadingIn": p.is_fading_in,
                "fadeRemainingSec": js::number(p.fade_remaining_sec), "isDucked": p.is_ducked,
                "duckGain": js::number(p.duck_gain), "positionSec": js::number(p.position_sec),
                "trimStartSec": js::number(p.trim_start_sec), "trimEndSec": js::number(p.trim_end_sec),
                "volume": js::number(p.volume), "currentGain": js::number(p.current_gain),
                "outputPatch": [js::number(p.output_patch[0]), js::number(p.output_patch[1])],
            })
        })
        .collect();
    json!({
        "sampleRate": js::number(s.sample_rate), "channelCount": js::number(s.channel_count),
        "activeCount": s.active_count, "masterGain": js::number(s.master_gain), "playing": playing,
    })
}

fn command(mixer: &mut Mixer, buffers: &[Arc<[f32]>], cmd: &Value) -> Value {
    let cue = cmd
        .get("cue")
        .and_then(Value::as_str)
        .unwrap_or("undefined");
    let buffer = || {
        let i = num(cmd.get("source")).unwrap_or(0.0);
        buffers
            .get(i as usize)
            .cloned()
            .unwrap_or_else(|| Arc::from(Vec::new()))
    };
    let opts = || play_options(cmd.get("options"));
    let value = num(cmd.get("value")).unwrap_or(f64::NAN);
    let secs = num(cmd.get("seconds"));
    match cmd.get("op").and_then(Value::as_str).unwrap_or("") {
        "play" => Value::from(&*mixer.play_cue(cue, buffer(), &opts())),
        "queueNext" => Value::from(mixer.queue_next(cue, buffer(), &opts())),
        "clearNext" => {
            mixer.clear_next(cue);
            Value::Null
        }
        "stop" => Value::from(mixer.stop_cue(cue, secs.unwrap_or(0.0))),
        "stopAll" => {
            mixer.stop_all(secs.unwrap_or(0.0));
            Value::Null
        }
        "setGain" => Value::from(mixer.set_gain(cue, value, secs.unwrap_or(0.05))),
        "setDuck" => Value::from(mixer.set_duck(cue, value, secs.unwrap_or(0.0))),
        "pause" => Value::from(mixer.pause_cue(cue)),
        "resume" => Value::from(mixer.resume_cue(cue)),
        "setMasterGain" => {
            mixer.set_master_gain(value);
            js::number(mixer.master_gain)
        }
        "setChannelCount" => {
            mixer.channel_count = value;
            Value::Null
        }
        "setSampleRate" => {
            mixer.sample_rate = value;
            Value::Null
        }
        "hasCue" => Value::from(mixer.has_cue(cue)),
        "voiceCount" => Value::from(mixer.voice_count(cue)),
        _ => Value::from("unknown op"),
    }
}

/// Port of `runMixer` (`rust/shims/soundboard-mixer/index.ts`): the deterministic driver.
pub fn run_mixer(
    sample_rate: f64,
    channel_count: f64,
    sources: Vec<Value>,
    commands: Vec<Value>,
    blocks: f64,
    frames: f64,
) -> Result<Value, String> {
    let mut mixer = Mixer::new(sample_rate, channel_count);
    let buffers: Vec<Arc<[f32]>> = sources
        .iter()
        .map(|s| {
            let samples = s.get("samples").and_then(Value::as_array);
            samples
                .into_iter()
                .flatten()
                .map(|x| js::as_number(x).unwrap_or(f64::NAN) as f32)
                .collect()
        })
        .collect();
    let (mut output, mut events, mut returns, mut status, mut peaks) =
        (vec![], vec![], vec![], vec![], vec![]);
    let frames = frames as usize;
    let mut block = 0.0;
    while block < blocks {
        for cmd in &commands {
            if num(cmd.get("block")) == Some(block) {
                let result = command(&mut mixer, &buffers, cmd);
                returns.push(
                    json!({ "block": js::number(block), "op": cmd.get("op"), "result": result }),
                );
            }
        }
        let n_channels = mixer.channel_count as usize;
        let mut out = vec![0.0f32; frames * n_channels];
        mixer.render(&mut out, frames, n_channels);
        for event in mixer.events() {
            events.push(match event {
                MixerEvent::Advance { cue_id, token } => json!({
                    "block": js::number(block), "type": "advance", "cueId": &**cue_id,
                    "token": token.clone().unwrap_or(Value::Null),
                }),
                MixerEvent::Complete { cue_id, reason } => json!({
                    "block": js::number(block), "type": "complete", "cueId": &**cue_id, "reason": reason,
                }),
            });
        }
        output.push(Value::Array(
            out.iter()
                .map(|&x| {
                    if x.is_nan() {
                        Value::Null
                    } else {
                        js::number(f64::from(x))
                    }
                })
                .collect(),
        ));
        status.push(status_json(&mixer.status()));
        let mut levels = Map::new();
        for (cue_id, level) in mixer.drain_peak_levels() {
            levels.insert(cue_id.to_string(), js::number(level));
        }
        peaks.push(Value::Object(levels));
        block += 1.0;
    }
    Ok(
        json!({ "output": output, "events": events, "returns": returns, "status": status, "peaks": peaks }),
    )
}
