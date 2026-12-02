//! Invoke messages (`handleInvokeMessage`): requests that carry a `requestId` and get a
//! `<type>_response`.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::super::hub::{ToClient, field, resolve_cue_file_paths};
use super::{get, send};
use crate::core::audio_files::AudioValidator;
use crate::core::jsv::{self, Obj};
use crate::js;
use crate::server::{Core, Shared, net, op};

/// `handleInvokeMessage(ws, data)`: `{ type: '<type>_response', requestId, payload | error }`.
pub(super) async fn handle_invoke(sh: &Arc<Shared>, tx: &UnboundedSender<ToClient>, data: &Value) {
    let ty_v = get(data, "type").cloned().unwrap_or_else(js::undefined);
    let ty = if js::is_undefined(&ty_v) {
        "undefined".to_string()
    } else {
        jsv::to_js_string(&ty_v)
    };
    let request_id = get(data, "requestId").cloned().unwrap_or(Value::Null);
    let payload = get(data, "payload").cloned().unwrap_or_else(js::undefined);
    let t = ty.clone();
    let outcome: Result<Value, String> = match ty.as_str() {
        "get-app-config" => Ok(op(sh, |c| Value::Object(c.config.get_config())).await),
        "save-app-config" => {
            if jsv::truthy(&payload) {
                Ok(op(sh, move |c| save_app_config(c, &payload)).await)
            } else {
                Err("AppConfigManager not available or invalid payload".into())
            }
        }
        "save-reordered-cues" => Ok(op(sh, move |c| c.cm.reorder_cues(&payload)).await),
        "get-crossfade-mode" => {
            Ok(op(sh, |c| json!({ "enabled": c.cm.get_crossfade_mode() })).await)
        }
        "set-crossfade-mode" => {
            let enabled = jsv::truthy_opt(get(&payload, "enabled"));
            Ok(op(sh, move |c| c.cm.set_crossfade_mode(&json!(enabled))).await)
        }
        "get-cues" => Ok(op(sh, |c| {
            let cues = c.cm.get_cues();
            Value::Array(resolve_cue_file_paths(&mut c.cm.afm, &cues))
        })
        .await),
        "add-or-update-cue" => {
            if jsv::truthy(&payload) {
                Ok(op(sh, move |c| {
                    let id = field(&payload, "id");
                    let existing = jsv::truthy(&id)
                        && id.as_str() != Some("new")
                        && c.cm.get_cue(&jsv::to_js_string(&id)).is_some();
                    let r = if existing {
                        c.cm.update_cue(&jsv::to_js_string(&id), &payload)
                    } else {
                        c.cm.create_cue(&payload)
                    };
                    let mut o = Obj::new();
                    o.insert("success".into(), field(&r, "success"));
                    o.insert("cue".into(), field(&r, "cue"));
                    Value::Object(o)
                })
                .await)
            } else {
                Err("CueManager not available or invalid payload".into())
            }
        }
        "generate-uuid" => Ok(json!(jsv::random_uuid())),
        "get-media-duration" => {
            let fp = get(&payload, "filePath").cloned();
            match fp.filter(jsv::truthy) {
                None => Err("AudioFileManager not available or invalid payload".into()),
                Some(Value::String(path)) => media_duration(sh, path).await,
                Some(_) => Err(
                    "Error getting duration: payload.filePath.startsWith is not a function".into(),
                ),
            }
        }
        "get-http-remote-info" => Ok(op(sh, |c| {
            let port = c.config.get_listening_port();
            let interfaces: Vec<Value> = net::interfaces(&port)
                .iter()
                .map(|i| {
                    json!({
                        "interface": field(i, "name"),
                        "url": format!("{}/remote", jsv::to_js_string(&field(i, "httpUrl"))),
                    })
                })
                .collect();
            json!({ "enabled": true, "port": port, "interfaces": interfaces })
        })
        .await),
        "delete-cue" => {
            let cue_id = match &payload {
                Value::String(s) => json!(s),
                p if jsv::truthy(p) => field(p, "cueId"),
                _ => js::undefined(),
            };
            if jsv::truthy(&cue_id) {
                let id = jsv::to_js_string(&cue_id);
                Ok(op(sh, move |c| {
                    let r = c.cm.delete_cue(&id);
                    let mut o = Obj::new();
                    o.insert("success".into(), field(&r, "success"));
                    o.insert("error".into(), field(&r, "error"));
                    Value::Object(o)
                })
                .await)
            } else {
                Err("Cue ID required for delete".into())
            }
        }
        _ => Err(format!("Unknown invoke message type: {t}")),
    };
    let outcome = match outcome {
        Ok(v) => match v.get("$error") {
            Some(e) => Err(jsv::to_js_string(e)),
            None => Ok(v),
        },
        Err(e) => Err(e),
    };
    let mut o = Obj::new();
    o.insert("type".into(), json!(format!("{ty}_response")));
    o.insert("requestId".into(), request_id);
    match outcome {
        Ok(p) => o.insert("payload".into(), p),
        Err(e) => o.insert("error".into(), json!(e)),
    };
    send(tx, &Value::Object(o));
}

/// `save-app-config`: `{ success }`, then the cue manager and every page get the new config.
fn save_app_config(c: &mut Core, payload: &Value) -> Value {
    let prev = Value::Object(c.config.get_config());
    let r = c.config.update_config(payload);
    let ok = jsv::truthy_opt(r.get("success"));
    if ok {
        let next = Value::Object(c.config.get_config());
        c.cm.apply_config(&prev, next.clone());
        c.cm.ws
            .broadcast(json!({ "type": "config-updated", "payload": { "config": next } }));
    }
    json!({ "success": field(&r, "success") })
}

/// `get-media-duration`: the duration in the file's record; otherwise the file is probed - with
/// the core free for other requests, since that reads the whole file - and the duration kept in
/// its record for next time (WO-087).
async fn media_duration(sh: &Arc<Shared>, path: String) -> Result<Value, String> {
    let known = {
        let path = path.clone();
        op(sh, move |c| known_duration(c, &path)).await
    };
    let (record_id, validator) = match known {
        Known::Duration(d) => return Ok(d),
        Known::Unknown {
            record_id,
            validator,
        } => (record_id, validator),
    };
    let checked = match tokio::task::spawn_blocking(move || validator.check(&path)).await {
        Ok(r) => r,
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    };
    let found = checked.ok().and_then(|(fi, p)| {
        p.duration
            .filter(|d| *d != 0.0 && !d.is_nan())
            .map(|d| (fi, d))
    });
    let Some((fi, d)) = found else {
        return Err("Could not determine duration".into());
    };
    if let Some(id) = record_id {
        op(sh, move |c| c.cm.afm.remember_duration(&id, &fi, d)).await;
    }
    Ok(js::number(d))
}

/// What the core knows of a file's duration.
enum Known {
    Duration(Value),
    /// Not known: probe it, and keep it in this record.
    Unknown {
        record_id: Option<Value>,
        validator: AudioValidator,
    },
}

fn known_duration(c: &mut Core, path: &str) -> Known {
    let mut file = c.cm.afm.get_audio_file_by_path(path);
    if file.is_none()
        && crate::core::nodefs::is_absolute(path)
        && let Some(rel) = c.pm.to_relative_path(path)
    {
        file = c.cm.afm.get_audio_file_by_path(&rel);
    }
    if let Some(f) = &file {
        let fv = Value::Object(f.clone());
        if let Some(d) = get(&fv, "metadata")
            .and_then(|m| get(m, "duration"))
            .filter(|d| jsv::truthy(d))
        {
            return Known::Duration(d.clone());
        }
        if let Some(d) = f.get("duration").filter(|d| jsv::truthy(d)) {
            return Known::Duration(d.clone());
        }
    }
    Known::Unknown {
        record_id: file.and_then(|f| f.get("id").cloned()),
        validator: c.cm.afm.validator(),
    }
}
