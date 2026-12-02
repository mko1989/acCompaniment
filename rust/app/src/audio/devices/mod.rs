//! Output devices as the original reports them (RtAudio's `getDevices()`, ADR-018).
//!
//! RtAudio numbers devices from 129 in probe order and keeps a device's number while it stays
//! connected (`RtApiCore::probeDevices`); a device it fails to probe gets no number. On macOS the
//! name is `"<manufacturer>: <name>"`. This module probes CoreAudio the same way (macOS) and gives
//! each device the cpal id to open it with. Elsewhere it lists cpal's devices with RtAudio-style
//! numbers (WASAPI's friendly names and PulseAudio's descriptions are RtAudio's names there).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

/// `RtAudio::DeviceInfo`, the fields the app uses, plus how to open the device with cpal.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub id: u32,
    pub name: String,
    pub output_channels: u32,
    pub input_channels: u32,
    pub is_default_output: bool,
    pub preferred_sample_rate: u32,
    pub sample_rates: Vec<u32>,
    /// cpal's `DeviceId` string (CoreAudio: the device UID).
    pub cpal_id: String,
    /// The platform's own handle, to recognise the same device on the next probe.
    key: String,
}

impl DeviceInfo {
    /// `formatOutputDevices`' entry.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "outputChannels": self.output_channels,
            "isDefaultOutput": self.is_default_output,
            "preferredSampleRate": self.preferred_sample_rate,
            "sampleRates": self.sample_rates,
        })
    }

    /// ALSA's `null` PCM: it takes the sound and throws it away.
    fn discards(&self) -> bool {
        self.cpal_id == "alsa:null"
    }

    /// The name without RtAudio's `"Manufacturer: "` prefix (cpal's name on macOS).
    pub fn plain_name(&self) -> &str {
        self.name.split_once(": ").map_or(&self.name, |(_, n)| n)
    }
}

/// The default output, else the first output that plays somewhere: never ALSA's `null` device,
/// which discards the sound (and doesn't keep time), WO-042.
fn pick_default_output(devices: &[DeviceInfo]) -> Option<&DeviceInfo> {
    let output = |d: &&DeviceInfo| d.output_channels > 0 && !d.discards();
    devices
        .iter()
        .filter(output)
        .find(|d| d.is_default_output)
        .or_else(|| devices.iter().find(output))
}

const SAMPLE_RATES: [u32; 14] = [
    4000, 5512, 8000, 9600, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000,
];

/// RtAudio's preferred rate rule: the first rate, then any higher one up to 48000.
fn prefer(preferred: &mut u32, rate: u32) {
    if *preferred == 0 || (rate <= 48000 && rate > *preferred) {
        *preferred = rate;
    }
}

/// The device list, with RtAudio's numbering kept across probes (`deviceIds_`, `currentDeviceId_`).
#[derive(Debug, Default)]
pub struct Registry {
    devices: Vec<DeviceInfo>,
    next_id: u32,
}

impl Registry {
    pub fn new() -> Self {
        Registry {
            devices: Vec::new(),
            next_id: 129,
        }
    }

    /// `getDevices()`: probe again, number new devices, drop disconnected ones.
    pub fn devices(&mut self) -> Vec<DeviceInfo> {
        self.merge(probe())
    }

    /// The list from the last probe, without probing again.
    pub fn known(&self) -> Vec<DeviceInfo> {
        self.devices.clone()
    }

    /// Takes a list probed elsewhere (`probe_within`, outside the core lock - WO-059): numbers new
    /// devices, drops disconnected ones, as `devices()` does.
    pub fn merge(&mut self, found: Vec<DeviceInfo>) -> Vec<DeviceInfo> {
        let mut kept: Vec<DeviceInfo> = Vec::new();
        for mut d in found {
            if let Some(old) = self.devices.iter().find(|o| o.key == d.key) {
                d.id = old.id;
            } else {
                d.id = self.next_id;
                self.next_id += 1;
            }
            kept.push(d);
        }
        // RtAudio keeps its list in first-probe order.
        kept.sort_by_key(|d| d.id);
        self.devices = kept;
        self.devices.clone()
    }

    /// `rt.getDefaultOutputDevice()`: the default output's number, else the first output's.
    pub fn default_output(&mut self) -> Option<u32> {
        pick_default_output(&self.devices()).map(|d| d.id)
    }

    /// `resolveDeviceId(spec)`: `'default'`/null/`''` -> the default output; a number -> that
    /// number; a name -> the device with that name, in RtAudio's form or the plain form (ADR-018);
    /// anything else -> the default output.
    pub fn resolve(&mut self, spec: &Value) -> Value {
        let default = || json!(Value::Null);
        match spec {
            Value::Null => self.default_output().map_or_else(default, |id| json!(id)),
            Value::String(s) if s == "default" || s.is_empty() => {
                self.default_output().map_or_else(default, |id| json!(id))
            }
            _ => {
                let n = crate::core::jsv::to_number(spec);
                if !n.is_nan() {
                    return crate::core::jsv::num(n);
                }
                let name = spec.as_str().unwrap_or_default();
                let devices = self.devices();
                devices
                    .iter()
                    .find(|d| d.name == name)
                    .or_else(|| devices.iter().find(|d| d.plain_name() == name))
                    .map_or_else(
                        || self.default_output().map_or_else(default, |id| json!(id)),
                        |d| json!(d.id),
                    )
            }
        }
    }

    /// The device with this number, from the last probe (probing again if it isn't known).
    pub fn by_id(&mut self, id: &Value) -> Option<DeviceInfo> {
        let want = id.as_f64()?;
        let find = |list: &[DeviceInfo]| list.iter().find(|d| f64::from(d.id) == want).cloned();
        find(&self.devices).or_else(|| find(&self.devices()))
    }
}

/// Asks the platform for its devices: CoreAudio on macOS, cpal elsewhere. It can take seconds
/// when a driver is slow to answer (virtual devices, a busy coreaudiod), so the device-list route
/// runs it through `probe_within`, outside the core lock (WO-059).
pub fn probe_devices() -> Vec<DeviceInfo> {
    probe()
}

/// Runs `probe` on its own thread and waits for it at most `limit`; one probe at a time per
/// `busy` flag. `None` when it takes longer, or one is already running: the caller then answers
/// from the last list (`Registry::known`). A probe that runs late still finishes, on its thread,
/// and clears `busy`; its list is dropped, the next request probes again.
pub fn probe_within<F>(
    probe: F,
    limit: Duration,
    busy: &'static AtomicBool,
) -> Option<Vec<DeviceInfo>>
where
    F: FnOnce() -> Vec<DeviceInfo> + Send + 'static,
{
    if busy.swap(true, Ordering::SeqCst) {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let found = probe();
        busy.store(false, Ordering::SeqCst);
        let _ = tx.send(found);
    });
    rx.recv_timeout(limit).ok()
}

#[cfg(target_os = "macos")]
fn probe() -> Vec<DeviceInfo> {
    coreaudio::probe()
}

#[cfg(not(target_os = "macos"))]
fn probe() -> Vec<DeviceInfo> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let default_id = host
        .default_output_device()
        .and_then(|d| d.id().ok())
        .map(|i| i.to_string());
    let Ok(list) = host.devices() else {
        return Vec::new();
    };
    // ALSA's "default" is not always among the hints cpal lists; the app must still find it,
    // or it falls back to whatever is listed first (WO-042).
    let mut list: Vec<cpal::Device> = list.collect();
    if let Some(default) = host.default_output_device() {
        let listed = default_id.is_some()
            && list
                .iter()
                .any(|d| d.id().ok().map(|i| i.to_string()) == default_id);
        if !listed {
            list.insert(0, default);
        }
    }
    let mut out = Vec::new();
    for d in list {
        let Ok(id) = d.id() else { continue };
        let id = id.to_string();
        let name = d
            .description()
            .map(|desc| desc.name().to_string())
            .unwrap_or_else(|_| id.clone());
        let mut output_channels = 0;
        let mut preferred = 0;
        let mut rates = Vec::new();
        if let Ok(configs) = d.supported_output_configs() {
            for c in configs {
                output_channels = output_channels.max(u32::from(c.channels()));
                for r in SAMPLE_RATES {
                    if r >= c.min_sample_rate() && r <= c.max_sample_rate() {
                        rates.push(r);
                        prefer(&mut preferred, r);
                    }
                }
            }
        }
        let input_channels = d
            .supported_input_configs()
            .map(|cs| cs.map(|c| u32::from(c.channels())).max().unwrap_or(0))
            .unwrap_or(0);
        rates.sort_unstable();
        rates.dedup();
        if rates.is_empty() {
            continue;
        }
        out.push(DeviceInfo {
            id: 0,
            is_default_output: default_id.as_deref() == Some(id.as_str()),
            name,
            output_channels,
            input_channels,
            preferred_sample_rate: preferred,
            sample_rates: rates,
            cpal_id: id.clone(),
            key: id,
        });
    }
    out
}

/// `RtApiCore::probeDevices` / `probeDeviceInfo`, on the CoreAudio HAL.
#[cfg(target_os = "macos")]
mod coreaudio;

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: u32, cpal_id: &str, default: bool) -> DeviceInfo {
        DeviceInfo {
            id,
            name: cpal_id.to_string(),
            output_channels: 2,
            input_channels: 0,
            is_default_output: default,
            preferred_sample_rate: 48000,
            sample_rates: vec![48000],
            cpal_id: cpal_id.to_string(),
            key: cpal_id.to_string(),
        }
    }

    #[test]
    fn the_default_output_is_never_alsas_null_device() {
        // ALSA lists "null" first; with no usable "default" the app opened it and played into
        // nothing, finishing every cue at once (WO-042).
        let devices = [
            device(129, "alsa:null", false),
            device(130, "alsa:plughw:CARD=PCH,DEV=0", false),
        ];
        assert_eq!(pick_default_output(&devices).map(|d| d.id), Some(130));
        let only_null = [device(129, "alsa:null", true)];
        assert_eq!(pick_default_output(&only_null), None);
    }

    #[test]
    fn a_merged_probe_keeps_each_devices_number_and_numbers_new_ones() {
        let mut reg = Registry::new();
        let first = reg.merge(vec![device(0, "a", true), device(0, "b", false)]);
        assert_eq!(first.iter().map(|d| d.id).collect::<Vec<_>>(), [129, 130]);
        // "a" unplugged, "c" plugged in: "b" keeps 130, "c" gets the next number.
        let second = reg.merge(vec![device(0, "c", false), device(0, "b", true)]);
        let ids: Vec<(String, u32)> = second.iter().map(|d| (d.cpal_id.clone(), d.id)).collect();
        assert_eq!(ids, [("b".to_string(), 130), ("c".to_string(), 131)]);
        assert_eq!(reg.known(), second);
    }

    #[test]
    fn a_slow_probe_is_given_up_on_after_the_limit_and_runs_one_at_a_time() {
        // WO-059: a slow CoreAudio must not hold up the device-list request (or, under the core
        // lock, everything else); the route answers from the last list instead.
        static BUSY: AtomicBool = AtomicBool::new(false);
        let slow = || {
            std::thread::sleep(Duration::from_millis(600));
            vec![device(0, "slow", true)]
        };
        let t = std::time::Instant::now();
        assert_eq!(probe_within(slow, Duration::from_millis(50), &BUSY), None);
        assert!(
            t.elapsed() < Duration::from_millis(400),
            "waited {:?}",
            t.elapsed()
        );
        // Still running: a second request doesn't start another probe.
        assert_eq!(
            probe_within(|| vec![device(0, "x", true)], Duration::from_secs(5), &BUSY),
            None
        );
        // Once it has finished, probing works again.
        std::thread::sleep(Duration::from_millis(800));
        let found = probe_within(
            || vec![device(0, "fast", true)],
            Duration::from_secs(5),
            &BUSY,
        );
        assert_eq!(
            found.map(|l| l[0].cpal_id.clone()),
            Some("fast".to_string())
        );
    }

    #[test]
    fn the_default_output_is_the_marked_one_when_there_is_one() {
        let devices = [
            device(129, "alsa:null", false),
            device(130, "alsa:hw:CARD=PCH,DEV=0", false),
            device(131, "alsa:default", true),
        ];
        assert_eq!(pick_default_output(&devices).map(|d| d.id), Some(131));
    }
}
