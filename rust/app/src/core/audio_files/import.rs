//! Bringing files into the library: validating and probing them, `addFile`, `replaceFile` and
//! `importAudioFile`.

use serde_json::{Value, json};

use super::{AudioFileManager, ProbeResult, SUPPORTED, mb};
use crate::core::jsv::{self, Obj};
use crate::core::library;
use crate::core::nodefs as nfs;
use crate::core::paths::{FileInfo, PathManager};
use crate::core::probe;
use crate::js;

/// What `validateAudioFile` needs, apart from the manager: it reads the whole file, so the
/// server runs it without holding the core (WO-087).
#[derive(Clone)]
pub struct AudioValidator {
    pm: PathManager,
    max_file_size: f64,
}

impl AudioValidator {
    /// `validateAudioFile(filePath)`: a path inside the library.
    pub fn validate(&self, file_path: &str) -> Value {
        match self.check(file_path) {
            Ok((fi, p)) => json!({
                "valid": true,
                "fileInfo": AudioFileManager::file_info_json(&fi),
                "metadata": Value::Object(AudioFileManager::metadata_json(&p)),
            }),
            Err(e) => json!({ "valid": false, "error": e }),
        }
    }

    /// The file and what its probe found, or why it is not valid.
    pub fn check(&self, file_path: &str) -> Result<(FileInfo, probe::Probe), String> {
        let fi = self.pm.get_file_info(file_path).ok_or("File not found")?;
        if !SUPPORTED.contains(&fi.extension.as_str()) {
            return Err(AudioFileManager::unsupported(&fi.extension));
        }
        if fi.size as f64 > self.max_file_size {
            return Err(format!(
                "File too large: {}MB. Max: {}MB",
                mb(fi.size as f64),
                mb(self.max_file_size)
            ));
        }
        match probe::parse_file(&fi.path, false) {
            Ok(p) => Ok((fi, p)),
            Err(e) => Err(format!("Invalid audio file: {e}")),
        }
    }
}

impl AudioFileManager {
    pub fn validator(&self) -> AudioValidator {
        AudioValidator {
            pm: self.pm.clone(),
            max_file_size: self.max_file_size,
        }
    }

    /// `validateAudioFile(filePath)`: a path inside the library.
    pub fn validate_audio_file(&self, file_path: &str) -> Value {
        self.validator().validate(file_path)
    }

    /// `_probeAudio(filePath, displayName)`.
    pub fn probe_audio(&self, file_path: &str, display_name: &str) -> Result<ProbeResult, String> {
        let name = if display_name.is_empty() {
            file_path
        } else {
            display_name
        };
        let ext = nfs::extname(name).to_lowercase();
        if !SUPPORTED.contains(&ext.as_str()) {
            return Err(Self::unsupported(if ext.is_empty() {
                "(none)"
            } else {
                &ext
            }));
        }
        let st = match nfs::stat(file_path) {
            Ok(s) if s.is_file => s,
            _ => return Err("File not found".into()),
        };
        if st.size as f64 > self.max_file_size {
            return Err(format!(
                "File too large: {}MB. Max: {}MB",
                mb(st.size as f64),
                mb(self.max_file_size)
            ));
        }
        match probe::parse_file(file_path, true) {
            Ok(p) if p.duration.is_some_and(|d| d > 0.0) => Ok(ProbeResult {
                size: st.size,
                format: ext,
                probe: p,
            }),
            Ok(_) => Err("Invalid audio file: no playable audio found".into()),
            Err(e) => Err(format!("Invalid audio file: {e}")),
        }
    }

    fn record_fields(r: &ProbeResult) -> Obj {
        let mut o = Obj::new();
        o.insert("size".into(), json!(r.size));
        o.insert("format".into(), json!(r.format));
        for (k, v) in Self::metadata_json(&r.probe) {
            o.insert(k, v);
        }
        o
    }

    /// `_recordForLibraryFile(actualName)`.
    fn record_for_library_file(&mut self, actual_name: &str) -> Result<Option<Obj>, String> {
        let file_path = nfs::join2(&self.pm.audio_dir, actual_name);
        self.ensure_index();
        let mut record = self
            .by_absolute(&file_path)
            .or_else(|| self.by_relative(actual_name))
            .cloned();
        if record.is_none() {
            let st = nfs::stat(&file_path).map_err(String::from)?;
            record = self.ensure_metadata_for_discovered_file(
                &file_path,
                actual_name,
                st.size,
                st.mtime_ms,
                &nfs::extname(actual_name).to_lowercase(),
            );
        }
        let Some(mut rec) = record else {
            return Err("Cannot read properties of null (reading 'hash')".into());
        };
        if !jsv::truthy_opt(rec.get("hash")) {
            rec.insert(
                "hash".into(),
                json!(library::hash_file(&file_path).map_err(String::from)?),
            );
            // Not saved (logged): the hash is worked out again next time.
            let _ = self.save_audio_file_metadata(&rec);
        }
        Ok(Some(rec))
    }

    /// `addFile(sourcePath, originalName, { copy, name, tags })`.
    pub fn add_file(
        &mut self,
        source_path: &str,
        original_name: Option<&str>,
        options: &Value,
    ) -> Value {
        let copy = jsv::truthy_opt(options.get("copy"));
        let name = library::sanitize_filename(
            original_name
                .filter(|n| !n.is_empty())
                .unwrap_or(&nfs::basename(source_path, None)),
        );
        let discard = |p: &str| {
            if !copy {
                let _ = nfs::remove(p);
            }
        };
        let result = (|| -> Result<Value, String> {
            if !library::is_supported_audio(&name) {
                discard(source_path);
                let ext = nfs::extname(&name);
                return Ok(json!({
                    "success": false,
                    "error": format!("Unsupported file format: {}", if ext.is_empty() { "(none)".into() } else { ext }),
                }));
            }
            let probe = match self.probe_audio(source_path, &name) {
                Ok(p) => p,
                Err(e) => {
                    discard(source_path);
                    return Ok(json!({ "success": false, "error": e }));
                }
            };
            let hash = library::hash_file(source_path).map_err(String::from)?;
            let audio_dir = self.pm.audio_dir.clone();
            nfs::ensure_dir(&audio_dir).map_err(String::from)?;
            for n in 1.. {
                let candidate = library::with_copy_number(&name, n);
                match library::find_existing_name(&audio_dir, &candidate) {
                    None => {
                        let target = nfs::join2(&audio_dir, &candidate);
                        if copy {
                            nfs::copy(source_path, &target).map_err(String::from)?;
                        } else {
                            nfs::move_path(source_path, &target, false).map_err(String::from)?;
                        }
                        let mut rec = Obj::new();
                        rec.insert("id".into(), json!(jsv::random_uuid()));
                        rec.insert("path".into(), json!(target));
                        rec.insert("relativePath".into(), json!(candidate));
                        rec.insert("filename".into(), json!(candidate));
                        let base = nfs::basename(&candidate, Some(&nfs::extname(&candidate)));
                        rec.insert("name".into(), jsv::or(options.get("name"), json!(base)));
                        for (k, v) in Self::record_fields(&probe) {
                            rec.insert(k, v);
                        }
                        rec.insert("hash".into(), json!(hash));
                        rec.insert("importedAt".into(), json!(jsv::iso_now()));
                        rec.insert("tags".into(), jsv::or(options.get("tags"), json!([])));
                        // A file without its record would come back under a new id at the next
                        // scan, breaking the cues that use this one (WO-081).
                        if let Err(e) = self.save_audio_file_metadata(&rec) {
                            let _ = nfs::remove(&target);
                            return Err(e.message);
                        }
                        self.warm(&rec);
                        return Ok(
                            json!({ "success": true, "audioFile": rec, "reused": false, "renamed": n > 1 }),
                        );
                    }
                    Some(existing_name) => {
                        let existing = self
                            .record_for_library_file(&existing_name)?
                            .unwrap_or_default();
                        if existing.get("hash") == Some(&json!(hash)) {
                            discard(source_path);
                            return Ok(
                                json!({ "success": true, "audioFile": existing, "reused": true, "renamed": false }),
                            );
                        }
                    }
                }
            }
            Ok(Value::Null)
        })();
        match result {
            Ok(v) => v,
            Err(e) => {
                discard(source_path);
                json!({ "success": false, "error": e })
            }
        }
    }

    /// `replaceFile(audioFileId, sourcePath, originalName)`.
    pub fn replace_file(
        &mut self,
        audio_file_id: &Value,
        source_path: &str,
        original_name: Option<&str>,
    ) -> Value {
        let discard = |p: &str| {
            let _ = nfs::remove(p);
        };
        let result = (|| -> Result<Value, String> {
            let Some(record) = self.load_audio_file_metadata(audio_file_id) else {
                discard(source_path);
                return Ok(json!({ "success": false, "error": "Audio file not found" }));
            };
            let incoming = library::sanitize_filename(
                original_name
                    .filter(|n| !n.is_empty())
                    .unwrap_or(&nfs::basename(source_path, None)),
            );
            let probe = match self.probe_audio(source_path, &incoming) {
                Ok(p) => p,
                Err(e) => {
                    discard(source_path);
                    return Ok(json!({ "success": false, "error": e }));
                }
            };
            let Some(rec_path) = record
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                return Err(
                    "The \"path\" argument must be of type string. Received undefined".into(),
                );
            };
            let mut previous = Obj::new();
            previous.insert(
                "path".into(),
                record.get("path").cloned().unwrap_or_else(js::undefined),
            );
            previous.insert(
                "relativePath".into(),
                record
                    .get("relativePath")
                    .cloned()
                    .unwrap_or_else(js::undefined),
            );
            // The new version stays where the old one is (WO-080): the same file, or with a new
            // extension a free name in the same folder - never another record's file.
            let old_ext = nfs::extname(&rec_path).to_lowercase();
            let new_ext = nfs::extname(&incoming).to_lowercase();
            let target = if new_ext == old_ext {
                rec_path.clone()
            } else {
                let folder = nfs::dirname(&rec_path);
                let old_name = nfs::basename(&rec_path, None);
                let base = format!(
                    "{}{new_ext}",
                    nfs::basename(&old_name, Some(&nfs::extname(&old_name)))
                );
                let free = (1..)
                    .map(|n| library::with_copy_number(&base, n))
                    .find(|c| library::find_existing_name(&folder, c).is_none());
                nfs::join2(&folder, &free.unwrap_or_default())
            };
            let target_rel = self
                .pm
                .to_relative_path(&target)
                .ok_or_else(|| format!("Not in the library folder: {target}"))?;
            let hash = library::hash_file(source_path).map_err(String::from)?;
            nfs::move_path(source_path, &target, target == rec_path).map_err(String::from)?;
            self.index_remove(record.get("id").unwrap_or(&Value::Null), Some(&record));
            let mut updated = record.clone();
            updated.insert("path".into(), json!(target));
            updated.insert("relativePath".into(), json!(target_rel));
            updated.insert("filename".into(), json!(nfs::basename(&target, None)));
            for (k, v) in Self::record_fields(&probe) {
                updated.insert(k, v);
            }
            updated.insert("hash".into(), json!(hash));
            updated.insert("replacedAt".into(), json!(jsv::iso_now()));
            if let Err(e) = self.save_audio_file_metadata(&updated) {
                // With a new extension the old version and its record are still there: keep
                // them. The index starts again from what is on disk (WO-081).
                if target != rec_path {
                    let _ = nfs::remove(&target);
                }
                self.invalidate_metadata_index();
                return Err(e.message);
            }
            if target != rec_path {
                let _ = nfs::remove(&rec_path);
            }
            self.warm(&updated);
            Ok(json!({ "success": true, "audioFile": updated, "previous": previous }))
        })();
        match result {
            Ok(v) => v,
            Err(e) => {
                discard(source_path);
                json!({ "success": false, "error": e })
            }
        }
    }

    /// `importAudioFile(sourcePath, options)`: copied in, same rules as uploads.
    pub fn import_audio_file(&mut self, source_path: &str, options: &Value) -> Value {
        let Some(resolved) = self.pm.resolve_within_data_dir(source_path) else {
            return json!({ "success": false, "error": "Import path must be within the application data directory" });
        };
        let mut opts = options.as_object().cloned().unwrap_or_default();
        opts.insert("copy".into(), json!(true));
        let name = nfs::basename(&resolved, None);
        self.add_file(&resolved, Some(&name), &Value::Object(opts))
    }
}
