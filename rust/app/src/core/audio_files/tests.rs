use std::time::{Duration, Instant};

use serde_json::json;

use super::AudioFileManager;
use crate::audio::pcm_cache::gauge;
use crate::core::paths::PathManager;

/// A data folder under the system temp dir, removed when dropped.
struct Scratch(String);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "accompaniment-{tag}-{}",
            crate::core::jsv::random_uuid()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir.to_string_lossy().into_owned())
    }

    fn path(&self, name: &str) -> String {
        format!("{}/{name}", self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A 16-bit stereo 44.1 kHz sine WAV (a rate the cache resamples, so decoding takes a while).
fn wav(seconds: f64, freq: f64) -> Vec<u8> {
    let rate = 44_100u32;
    let frames = (f64::from(rate) * seconds) as u32;
    let data_len = frames * 4;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let t = f64::from(i) / f64::from(rate);
        let s = ((t * freq * std::f64::consts::TAU).sin() * 8000.0) as i16;
        b.extend_from_slice(&s.to_le_bytes());
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "timed out: {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn pcm_warming_decodes_one_file_at_a_time() {
    let data = Scratch::new("warm");
    let pm = PathManager::new(&data.0);
    let mut afm = AudioFileManager::new(&pm);
    afm.warm_pcm = true;
    let files: u32 = 6;
    for i in 0..files {
        let src = data.path(&format!("source-{i}.wav"));
        std::fs::write(&src, wav(20.0, 220.0 + 55.0 * f64::from(i))).unwrap();
        let r = afm.add_file(
            &src,
            Some(&format!("Bulk {i}.wav")),
            &json!({ "copy": true }),
        );
        assert_eq!(r["success"], json!(true), "{r}");
    }
    wait_for("every file warmed", || {
        gauge::counts(&pm.pcm_cache_dir).finished == files as usize
    });
    let counts = gauge::counts(&pm.pcm_cache_dir);
    assert_eq!(counts.max_running, 1, "{counts:?}");
}
