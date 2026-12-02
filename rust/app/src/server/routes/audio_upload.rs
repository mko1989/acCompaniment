//! `/api/audio/upload` and `/api/audio/:id/replace`: receiving a file.

use std::sync::Arc;

use axum::response::Response;
use serde_json::{Map, Value, json};

use super::super::hub::field;
use super::super::upload::{self, Rules, UploadError};
use super::audio::file_status;
use super::{Ctx, fail_v, ok_merge, take_stream, thrown};
use crate::core::jsv;
use crate::core::nodefs as nfs;
use crate::js;
use crate::server::http;
use crate::server::{Shared, op};

const SUPPORTED_FORMATS: [&str; 6] = [".mp3", ".wav", ".m4a", ".aac", ".ogg", ".flac"];

/// `getMaxUploadBytes(req)`: `maxAudioFileSize || 100 MiB`, read per request.
async fn max_upload_bytes(sh: &Arc<Shared>) -> (u64, Value) {
    op(sh, |c| {
        let cfg = c.config.get_config();
        let v = jsv::or(cfg.get("maxAudioFileSize"), json!(100 * 1024 * 1024));
        let n = jsv::to_number(&v);
        let bytes = if n.is_finite() && n >= 0.0 {
            n as u64
        } else {
            u64::MAX
        };
        (bytes, v)
    })
    .await
}

/// `handleMulterError`.
fn multer_error(e: UploadError, max: &Value) -> Response {
    match e {
        UploadError::TooLarge => http::fail(
            413,
            &format!(
                "File too large. Maximum size is {} bytes",
                jsv::to_js_string(max)
            ),
        ),
        UploadError::Other(m) => http::fail(400, &m),
    }
}

/// `parseTags(req.body.tags)`.
fn parse_tags(raw: Option<&Value>) -> Result<Value, String> {
    let Some(raw) = raw.filter(|v| jsv::truthy(v)) else {
        return Ok(json!([]));
    };
    if raw.is_array() {
        return Ok(raw.clone());
    }
    match jsv::parse_str(&jsv::to_js_string(raw)) {
        Ok(v @ Value::Array(_)) => Ok(v),
        Ok(_) => Ok(json!([])),
        Err(_) => Err("Invalid tags: must be a JSON array".into()),
    }
}

async fn receive_audio(ctx: &Ctx) -> Result<upload::Received, Box<Response>> {
    let (max, max_v) = max_upload_bytes(&ctx.sh).await;
    let Some(body) = take_stream(ctx) else {
        return Ok(upload::Received {
            file: None,
            fields: Map::new(),
        });
    };
    let rules = Rules {
        field: "audioFile",
        upload_dir: nfs::join2(&ctx.sh.pm.temp_dir, "uploads"),
        max_bytes: max,
        allowed: Some(&SUPPORTED_FORMATS),
        fixed_ext: None,
    };
    upload::receive(&ctx.headers, body, &rules)
        .await
        .map_err(|e| Box::new(multer_error(e, &max_v)))
}

pub(super) async fn upload_audio(ctx: &Ctx) -> Response {
    let received = match receive_audio(ctx).await {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let Some(file) = received.file else {
        return http::fail(400, "No file uploaded");
    };
    let tags = match parse_tags(received.fields.get("tags")) {
        Ok(t) => t,
        Err(e) => {
            let _ = tokio::fs::remove_file(&file.path).await;
            return http::fail(400, &e);
        }
    };
    let name = received
        .fields
        .get("name")
        .filter(|v| jsv::truthy(v))
        .cloned()
        .unwrap_or_else(js::undefined);
    op(&ctx.sh, move |c| {
        let r = c.cm.afm.add_file(
            &file.path,
            Some(&file.original_name),
            &json!({ "name": name, "tags": tags }),
        );
        if let Some(e) = thrown(&r) {
            let _ = nfs::remove(&file.path);
            return http::fail(500, &e);
        }
        if jsv::truthy_opt(r.get("success")) {
            http::json(
                200,
                &ok_merge(vec![
                    ("audioFile", field(&r, "audioFile")),
                    ("reused", field(&r, "reused")),
                    ("renamed", field(&r, "renamed")),
                ]),
            )
        } else {
            let _ = nfs::remove(&file.path);
            fail_v(400, field(&r, "error"))
        }
    })
    .await
}

pub(super) async fn replace_audio(ctx: &Ctx, id: String) -> Response {
    let received = match receive_audio(ctx).await {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let Some(file) = received.file else {
        return http::fail(400, "No file uploaded");
    };
    op(&ctx.sh, move |c| {
        let r =
            c.cm.afm
                .replace_file(&json!(id), &file.path, Some(&file.original_name));
        if let Some(e) = thrown(&r) {
            let _ = nfs::remove(&file.path);
            return http::fail(500, &e);
        }
        if !jsv::truthy_opt(r.get("success")) {
            let e = field(&r, "error");
            return fail_v(file_status(&e), e);
        }
        let af = field(&r, "audioFile");
        let refs = c.cm.handle_audio_file_replaced(&af, &field(&r, "previous"));
        if let Some(e) = thrown(&refs) {
            let _ = nfs::remove(&file.path);
            return http::fail(500, &e);
        }
        http::json(
            200,
            &ok_merge(vec![
                ("audioFile", af),
                ("cuesUpdated", field(&refs, "cuesUpdated")),
                ("projectsUpdated", field(&refs, "projectsUpdated")),
            ]),
        )
    })
    .await
}
