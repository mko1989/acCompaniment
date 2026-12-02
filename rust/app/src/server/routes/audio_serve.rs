//! `/api/audio/serve/:id`: streaming a file, with ranges.

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::Ctx;
use crate::core::jsv;
use crate::core::nodefs as nfs;
use crate::server::http;
use crate::server::op;

fn mime_of(path: &str) -> &'static str {
    match nfs::extname(path).to_lowercase().as_str() {
        ".mp3" => "audio/mpeg",
        ".wav" => "audio/wav",
        ".m4a" => "audio/mp4",
        ".aac" => "audio/aac",
        ".ogg" => "audio/ogg",
        ".flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}

/// `GET /api/audio/serve/:id` (`audio.js:175-264`): the file, with its exact-string ETag and
/// single-range support.
pub(super) async fn serve_audio(ctx: &Ctx, id: String) -> Response {
    let record = op(&ctx.sh, move |c| {
        c.cm.afm.load_audio_file_metadata(&json!(id))
    })
    .await;
    let Some(record) = record else {
        return http::fail(404, "Audio file not found");
    };
    let path = record
        .get("path")
        .map(jsv::to_js_string)
        .unwrap_or_default();
    let Ok(meta) = tokio::fs::metadata(&path).await else {
        return http::fail(404, "Audio file not found on disk");
    };
    let size = meta.len();
    let mtime_ms = meta
        .modified()
        .map(|t| jsv::system_time_ms(t).floor())
        .unwrap_or(0.0);
    let etag = format!("\"{size:x}-{:x}\"", mtime_ms as i64);
    let header_str = |k: header::HeaderName| {
        ctx.headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let base = |status: u16| {
        let mut r = Response::new(Body::empty());
        *r.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        r.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        if let Ok(v) = HeaderValue::from_str(&etag) {
            r.headers_mut().insert(header::ETAG, v);
        }
        r
    };
    if header_str(header::IF_NONE_MATCH).as_deref() == Some(etag.as_str()) {
        return base(304);
    }
    let unsatisfiable = |error: &str| {
        let mut r = http::fail(416, error);
        r.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        if let Ok(v) = HeaderValue::from_str(&etag) {
            r.headers_mut().insert(header::ETAG, v);
        }
        // The audio type was set before the range check; `res.json` keeps it and adds a charset.
        if let Ok(v) = HeaderValue::from_str(&format!("{}; charset=utf-8", mime_of(&path))) {
            r.headers_mut().insert(header::CONTENT_TYPE, v);
        }
        if let Ok(v) = HeaderValue::from_str(&format!("bytes */{size}")) {
            r.headers_mut().insert(header::CONTENT_RANGE, v);
        }
        r.headers_mut()
            .insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        r
    };
    let (status, start, end) = match header_str(header::RANGE) {
        Some(range) => {
            // `/^bytes=(\d*)-(\d*)$/`
            let parsed = range.strip_prefix("bytes=").and_then(|r| {
                let (a, b) = r.split_once('-')?;
                (a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit()))
                    .then(|| (a.to_string(), b.to_string()))
            });
            let Some((a, b)) = parsed.filter(|(a, b)| !(a.is_empty() && b.is_empty())) else {
                return unsatisfiable("Invalid Range header");
            };
            let num = |s: &str| s.parse::<f64>().unwrap_or(f64::INFINITY);
            let fsize = size as f64;
            let (start, end) = if a.is_empty() {
                ((fsize - num(&b)).max(0.0), fsize - 1.0)
            } else {
                let start = num(&a);
                (start, if b.is_empty() { fsize - 1.0 } else { num(&b) })
            };
            if start > end || start >= fsize {
                return unsatisfiable("Range not satisfiable");
            }
            (206, start as u64, end.min(fsize - 1.0) as u64)
        }
        None => (200, 0, size.saturating_sub(1)),
    };
    let Ok(mut file) = tokio::fs::File::open(&path).await else {
        return http::fail(500, "Failed to read audio file");
    };
    let len = if size == 0 { 0 } else { end - start + 1 };
    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return http::fail(500, "Failed to read audio file");
    }
    let stream = tokio_util::io::ReaderStream::new(file.take(len));
    let mut r = base(status);
    *r.body_mut() = Body::from_stream(stream);
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(mime_of(&path)),
    );
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if status == 206
        && let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{end}/{size}"))
    {
        h.insert(header::CONTENT_RANGE, v);
    }
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    r
}
