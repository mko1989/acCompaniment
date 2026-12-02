//! The metadata records: saving and loading them, records for files found in the library
//! folder, listing, searching, updating and deleting.

use serde_json::{Value, json};

use super::{AudioFileManager, UPDATABLE, key};
use crate::core::id_validation;
use crate::core::jsv::{self, Obj};
use crate::core::nodefs as nfs;
use crate::core::paths::FileInfo;
use crate::js;

impl AudioFileManager {
    /// `saveAudioFileMetadata(audioFile)`: written to disk, then indexed. A failure is logged
    /// and returned, and leaves the index as it was (WO-081).
    pub fn save_audio_file_metadata(&mut self, rec: &Obj) -> nfs::NResult<()> {
        let id = rec
            .get("id")
            .map(jsv::to_js_string)
            .unwrap_or_else(|| "undefined".into());
        let dir = self.metadata_dir();
        let written = nfs::ensure_dir(&dir).and_then(|()| {
            nfs::write_json_atomic(
                &nfs::join2(&dir, &format!("{id}.json")),
                &Value::Object(rec.clone()),
            )
        });
        if let Err(e) = &written {
            eprintln!("AudioFileManager: could not save the record of audio file {id}: {e}");
            return written;
        }
        self.ensure_index();
        self.index_add(rec);
        Ok(())
    }

    /// `loadAudioFileMetadata(audioFileId)`: a copy of the record, or `None`.
    pub fn load_audio_file_metadata(&mut self, id: &Value) -> Option<Obj> {
        if !id.as_str().is_some_and(id_validation::is_uuid) {
            return None;
        }
        self.ensure_index();
        if let Some(r) = self
            .index
            .as_ref()
            .and_then(|i| i.by_id.get(&key(Some(id))))
        {
            return Some(r.clone());
        }
        let p = nfs::join2(
            &self.metadata_dir(),
            &format!("{}.json", jsv::to_js_string(id)),
        );
        if !nfs::path_exists(&p) {
            return None;
        }
        let Ok(Value::Object(mut rec)) = nfs::read_json(&p) else {
            return None;
        };
        if jsv::truthy_opt(rec.get("path")) || jsv::truthy_opt(rec.get("relativePath")) {
            let safe = self.resolve_record_path(&rec).ok().flatten()?;
            rec.insert("path".into(), json!(safe));
        }
        self.index_add(&rec);
        Some(rec)
    }

    /// `_ensureMetadataForDiscoveredFile(file)`.
    pub(super) fn ensure_metadata_for_discovered_file(
        &mut self,
        path: &str,
        name: &str,
        size: u64,
        modified_ms: f64,
        extension: &str,
    ) -> Option<Obj> {
        let rel = self.pm.to_relative_path(path)?;
        self.ensure_index();
        if let Some(existing) = self.by_relative(&rel).or_else(|| self.by_absolute(path)) {
            return Some(existing.clone());
        }
        let mut rec = Obj::new();
        rec.insert("id".into(), json!(jsv::random_uuid()));
        rec.insert("path".into(), json!(path));
        rec.insert("relativePath".into(), json!(rel));
        rec.insert("filename".into(), json!(name));
        rec.insert(
            "name".into(),
            json!(nfs::basename(name, Some(&nfs::extname(name)))),
        );
        rec.insert("size".into(), json!(size));
        rec.insert("format".into(), json!(extension));
        rec.insert("importedAt".into(), json!(jsv::iso_from_ms(modified_ms)));
        rec.insert("discoveredAt".into(), json!(jsv::iso_now()));
        // Not saved (logged): the file is still listed, under an id that lasts until the
        // next scan.
        let _ = self.save_audio_file_metadata(&rec);
        Some(rec)
    }

    /// Keeps a duration probed without the manager (`get-media-duration`, WO-087) in the
    /// record of `probed`, unless the record or the file changed meanwhile. Whether it was kept.
    pub fn remember_duration(&mut self, id: &Value, probed: &FileInfo, duration: f64) -> bool {
        let Some(mut rec) = self.load_audio_file_metadata(id) else {
            return false;
        };
        let unchanged = nfs::stat(&probed.path)
            .is_ok_and(|st| st.size == probed.size && st.mtime_ms == probed.modified_ms);
        if !unchanged
            || rec.get("path").and_then(Value::as_str) != Some(probed.path.as_str())
            || jsv::truthy_opt(rec.get("duration"))
        {
            return false;
        }
        rec.insert("duration".into(), js::number(duration));
        self.save_audio_file_metadata(&rec).is_ok()
    }

    /// `getAllAudioFiles()`.
    pub fn get_all_audio_files(&mut self) -> Vec<Obj> {
        self.ensure_index();
        let mut out = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let audio_dir = self.pm.audio_dir.clone();
        for f in self.pm.get_audio_files(&audio_dir) {
            let Some(rec) = self.ensure_metadata_for_discovered_file(
                &f.path,
                &f.name,
                f.size,
                f.modified_ms,
                &f.extension,
            ) else {
                continue;
            };
            if let Some(rel) = rec
                .get("relativePath")
                .filter(|v| jsv::truthy(v))
                .map(jsv::to_js_string)
                && !seen.contains(&rel)
            {
                seen.push(rel);
                out.push(rec);
            }
        }
        out
    }

    /// `getAudioFileByPath(filePath)`.
    pub fn get_audio_file_by_path(&mut self, file_path: &str) -> Option<Obj> {
        let resolved = self.pm.resolve_path(file_path)?;
        self.ensure_index();
        if let Some(rel) = self.pm.to_relative_path(&resolved)
            && let Some(r) = self.by_relative(&rel)
        {
            return Some(r.clone());
        }
        if let Some(r) = self.by_absolute(&resolved) {
            return Some(r.clone());
        }
        let fi = self.pm.get_file_info(&resolved)?;
        self.ensure_metadata_for_discovered_file(
            &fi.path,
            &fi.name,
            fi.size,
            fi.modified_ms,
            &fi.extension,
        )
    }

    /// `deleteAudioFile(audioFileId)`.
    pub fn delete_audio_file(&mut self, id: &Value) -> Value {
        let Some(af) = self.load_audio_file_metadata(id) else {
            return json!({ "success": false, "error": "Audio file not found" });
        };
        if let Some(p) = af.get("path").and_then(Value::as_str)
            && nfs::path_exists(p)
            && let Err(e) = nfs::remove(p)
        {
            return json!({ "success": false, "error": e.message });
        }
        let mp = nfs::join2(
            &self.metadata_dir(),
            &format!("{}.json", jsv::to_js_string(id)),
        );
        if nfs::path_exists(&mp)
            && let Err(e) = nfs::remove(&mp)
        {
            return json!({ "success": false, "error": e.message });
        }
        self.index_remove(id, Some(&af));
        json!({ "success": true })
    }

    /// `updateAudioFileMetadata(audioFileId, updates)`.
    pub fn update_audio_file_metadata(&mut self, id: &Value, updates: &Value) -> Value {
        let Some(mut af) = self.load_audio_file_metadata(id) else {
            return json!({ "success": false, "error": "Audio file not found" });
        };
        if let Value::Object(u) = updates {
            for (k, v) in u {
                if UPDATABLE.contains(&k.as_str()) {
                    af.insert(k.clone(), v.clone());
                }
            }
        }
        af.insert("updatedAt".into(), json!(jsv::iso_now()));
        if let Err(e) = self.save_audio_file_metadata(&af) {
            return json!({ "success": false, "error": e.message });
        }
        json!({ "success": true, "audioFile": af })
    }

    /// `searchAudioFiles(query)`.
    pub fn search_audio_files(&mut self, query: &Value) -> Vec<Obj> {
        let Some(q) = query.as_str() else {
            return Vec::new();
        };
        let term = jsv::lower(q);
        let all = self.get_all_audio_files();
        let mut out = Vec::new();
        for af in all {
            let mut hit = false;
            for f in ["name", "filename", "title", "artist", "album"] {
                let Some(v) = af.get(f).filter(|v| jsv::truthy(v)) else {
                    continue;
                };
                // A non-string field throws in the original, which then finds nothing at all.
                let Some(s) = v.as_str() else {
                    return Vec::new();
                };
                if jsv::lower(s).contains(&term) {
                    hit = true;
                    break;
                }
            }
            if hit {
                out.push(af);
            }
        }
        out
    }

    /// `getAudioFileStats()`.
    pub fn get_audio_file_stats(&mut self) -> Value {
        let all = self.get_all_audio_files();
        let mut total_size = 0.0;
        let mut total_duration = 0.0;
        let mut formats = Obj::new();
        for f in &all {
            total_size += f
                .get("size")
                .filter(|v| jsv::truthy(v))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            total_duration += f
                .get("duration")
                .filter(|v| jsv::truthy(v))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let fmt = jsv::to_js_string(&jsv::or(f.get("format"), json!("unknown")));
            let n = formats.get(&fmt).and_then(Value::as_f64).unwrap_or(0.0) + 1.0;
            formats.insert(fmt, js::number(n));
        }
        let n = all.len() as f64;
        json!({
            "totalFiles": all.len(),
            "totalSize": js::number(total_size),
            "totalDuration": js::number(total_duration),
            "formats": formats,
            "averageDuration": js::number(if n > 0.0 { total_duration / n } else { 0.0 }),
            "averageSize": js::number(if n > 0.0 { total_size / n } else { 0.0 }),
        })
    }
}
