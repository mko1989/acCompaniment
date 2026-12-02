//! Port of `src/backend/audioFileManager.js`. PCM-cache warming (`_warm`) runs on one background
//! worker, a file at a time (WO-088), when `warm_pcm` is on (the server; the differential check
//! leaves it off).
//!
//! Records are JSON objects, as the original keeps them. A probe field that was `undefined`
//! keeps its key (as the JS `undefined` marker) so a later update lands in the same place;
//! it is left out when written. The metadata index holds each record once, by id; the path
//! indexes point at ids.

mod import;
mod records;
#[cfg(test)]
mod tests;

pub use import::AudioValidator;

use std::collections::HashMap;

use serde_json::{Value, json};

use super::jsv::{self, Obj};
use super::nodefs as nfs;
use super::paths::{FileInfo, PathManager};
use super::probe;
use crate::audio::pcm_warmer::{PcmWarmer, WarmJob};
use crate::js;

const SUPPORTED: [&str; 6] = [".mp3", ".wav", ".m4a", ".aac", ".ogg", ".flac"];
const UPDATABLE: [&str; 5] = ["name", "tags", "title", "artist", "album"];

#[derive(Default)]
struct Index {
    by_id: HashMap<String, Obj>,
    by_relative: HashMap<String, String>,
    by_absolute: HashMap<String, String>,
}

/// What `_probeAudio` found.
pub struct ProbeResult {
    pub size: u64,
    pub format: String,
    pub probe: probe::Probe,
}

fn key(v: Option<&Value>) -> String {
    v.map_or_else(|| "undefined".into(), jsv::stringify)
}

/// A probe value as the record holds it: a number, or the `undefined` marker.
fn opt_num(v: Option<f64>) -> Value {
    v.map_or_else(js::undefined, js::number)
}

fn opt_str(v: &Option<String>) -> Value {
    v.as_ref().map_or_else(js::undefined, |s| json!(s))
}

/// `Math.round(bytes / 1024 / 1024)`.
fn mb(bytes: f64) -> String {
    js::number_to_string(js::math_round(bytes / 1024.0 / 1024.0))
}

pub struct AudioFileManager {
    pm: PathManager,
    pub max_file_size: f64,
    pub pcm_sample_rate: f64,
    /// `_warm`: decode new and replaced files into the PCM cache in the background.
    pub warm_pcm: bool,
    warmer: PcmWarmer,
    index: Option<Index>,
}

impl AudioFileManager {
    pub fn new(pm: &PathManager) -> Self {
        AudioFileManager {
            pm: pm.clone(),
            max_file_size: 104_857_600.0,
            pcm_sample_rate: 48000.0,
            warm_pcm: false,
            warmer: PcmWarmer::default(),
            index: None,
        }
    }

    /// `_warm(audioFile)`: queued for the warming worker, not awaited, as in the original.
    fn warm(&self, rec: &Obj) {
        if !self.warm_pcm {
            return;
        }
        let Some(path) = rec.get("path").and_then(Value::as_str) else {
            return;
        };
        self.warmer.enqueue(WarmJob {
            path: path.to_string(),
            cache_dir: self.pm.pcm_cache_dir.clone(),
            sample_rate: self.pcm_sample_rate as u32,
            name: rec
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        });
    }

    pub fn set_pcm_sample_rate(&mut self, v: &Value) {
        if let Some(n) = v.as_f64().filter(|n| *n > 0.0) {
            self.pcm_sample_rate = n;
        }
    }

    pub fn set_max_file_size(&mut self, v: &Value) {
        if let Some(n) = v.as_f64().filter(|n| *n > 0.0) {
            self.max_file_size = n;
        }
    }

    pub fn metadata_dir(&self) -> String {
        self.pm.metadata_dir()
    }

    pub fn invalidate_metadata_index(&mut self) {
        self.index = None;
    }

    /// `_resolveRecordPath(record)` (WO-015): `relativePath` inside the audio dir first.
    fn resolve_record_path(&self, rec: &Obj) -> Result<Option<String>, ()> {
        let as_path =
            |v: &Value| -> Result<String, ()> { v.as_str().map(str::to_string).ok_or(()) };
        if let Some(rel) = rec.get("relativePath").filter(|v| jsv::truthy(v)) {
            return Ok(self.pm.resolve_within_audio_dir(&as_path(rel)?));
        }
        match rec.get("path").filter(|v| jsv::truthy(v)) {
            Some(p) => Ok(self.pm.resolve_within_audio_dir(&as_path(p)?)),
            None => Ok(None),
        }
    }

    fn ensure_index(&mut self) {
        if self.index.is_none() {
            self.rebuild_index();
        }
    }

    fn rebuild_index(&mut self) {
        let mut idx = Index::default();
        let dir = self.metadata_dir();
        let _ = nfs::ensure_dir(&dir);
        for file in nfs::readdir(&dir).unwrap_or_default() {
            if !file.ends_with(".json") {
                continue;
            }
            let Ok(Value::Object(mut rec)) = nfs::read_json(&nfs::join2(&dir, &file)) else {
                continue;
            };
            if !jsv::truthy_opt(rec.get("id")) {
                continue;
            }
            let id = key(rec.get("id"));
            if jsv::truthy_opt(rec.get("path")) || jsv::truthy_opt(rec.get("relativePath")) {
                // A path that isn't a string throws in the original: the record is skipped.
                let Ok(safe) = self.resolve_record_path(&rec) else {
                    continue;
                };
                if let Some(safe) = safe {
                    rec.insert("path".into(), json!(safe));
                    idx.by_absolute.insert(safe, id.clone());
                }
            }
            if let Some(rel) = rec.get("relativePath").filter(|v| jsv::truthy(v)) {
                idx.by_relative.insert(jsv::to_js_string(rel), id.clone());
            }
            idx.by_id.insert(id, rec);
        }
        self.index = Some(idx);
    }

    fn index_add(&mut self, rec: &Obj) {
        let Some(idx) = self.index.as_mut() else {
            return;
        };
        if !jsv::truthy_opt(rec.get("id")) {
            return;
        }
        let id = key(rec.get("id"));
        if let Some(rel) = rec.get("relativePath").filter(|v| jsv::truthy(v)) {
            idx.by_relative.insert(jsv::to_js_string(rel), id.clone());
        }
        if let Some(p) = rec.get("path").filter(|v| jsv::truthy(v)) {
            idx.by_absolute.insert(jsv::to_js_string(p), id.clone());
        }
        idx.by_id.insert(id, rec.clone());
    }

    fn index_remove(&mut self, id: &Value, rec: Option<&Obj>) {
        let Some(idx) = self.index.as_mut() else {
            return;
        };
        let k = key(Some(id));
        let existing = rec.cloned().or_else(|| idx.by_id.get(&k).cloned());
        idx.by_id.remove(&k);
        if let Some(e) = existing {
            if let Some(rel) = e.get("relativePath").filter(|v| jsv::truthy(v)) {
                idx.by_relative.remove(&jsv::to_js_string(rel));
            }
            if let Some(p) = e.get("path").filter(|v| jsv::truthy(v)) {
                idx.by_absolute.remove(&jsv::to_js_string(p));
            }
        }
    }

    fn by_relative(&self, rel: &str) -> Option<&Obj> {
        let idx = self.index.as_ref()?;
        idx.by_id.get(idx.by_relative.get(rel)?)
    }

    fn by_absolute(&self, abs: &str) -> Option<&Obj> {
        let idx = self.index.as_ref()?;
        idx.by_id.get(idx.by_absolute.get(abs)?)
    }

    fn file_info_json(fi: &FileInfo) -> Value {
        json!({
            "path": fi.path,
            "relativePath": fi.relative_path,
            "name": fi.name,
            "size": fi.size,
            "created": nfs::date_json(fi.created_ms),
            "modified": nfs::date_json(fi.modified_ms),
            "extension": fi.extension,
        })
    }

    fn metadata_json(p: &probe::Probe) -> Obj {
        let mut m = Obj::new();
        m.insert("duration".into(), opt_num(p.duration));
        m.insert("bitrate".into(), opt_num(p.bitrate));
        m.insert("sampleRate".into(), opt_num(p.sample_rate));
        m.insert("channels".into(), opt_num(p.channels));
        m.insert("codec".into(), js::undefined());
        m.insert("title".into(), opt_str(&p.title));
        m.insert("artist".into(), opt_str(&p.artist));
        m.insert("album".into(), opt_str(&p.album));
        m
    }

    fn unsupported(ext: &str) -> String {
        format!(
            "Unsupported format: {ext}. Supported: {}",
            SUPPORTED.join(", ")
        )
    }
}
