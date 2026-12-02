//! `/api/projects`, with the bundle import and download.

use axum::body::Body;
use axum::http::{HeaderValue, Method, header};
use axum::response::Response;
use serde_json::{Map, Value, json};

use super::super::hub::field;
use super::super::upload::{self, Rules, UploadError};
use super::{
    Ctx, Lit, Param, Routed, body_get, matches, method_is, require_uuid, take_stream, thrown,
};
use crate::core::jsv::{self, Obj};
use crate::core::{bundle, nodefs as nfs};
use crate::server::http;
use crate::server::op;

const MAX_BUNDLE_BYTES: u64 = 20 * 1024 * 1024 * 1024;

/// "My Show: Act 1" -> a safe-ish ASCII fallback plus the real name (RFC 5987).
fn content_disposition(name: &Value) -> String {
    let raw = if jsv::truthy(name) {
        jsv::to_js_string(name)
    } else {
        "Project".into()
    };
    let replaced: String = raw
        .chars()
        .map(|c| {
            if (c as u32) < 0x20 || c == '\u{7f}' || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_matches(jsv::is_js_space);
    let base = if trimmed.is_empty() {
        "Project"
    } else {
        trimmed
    };
    // `replace(/[^\x20-\x7e]/g, '_')` works on UTF-16 units: an astral character is two.
    let ascii: String = base
        .chars()
        .flat_map(|c| {
            if (' '..='~').contains(&c) {
                vec![c]
            } else {
                vec!['_'; c.len_utf16()]
            }
        })
        .collect();
    let encoded: String =
        percent_encoding::utf8_percent_encode(&format!("{base}.zip"), &ENCODE_URI_COMPONENT)
            .to_string();
    format!("attachment; filename=\"{ascii}.zip\"; filename*=UTF-8''{encoded}")
}

/// What `encodeURIComponent` leaves alone: `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
const ENCODE_URI_COMPONENT: percent_encoding::AsciiSet = percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn not_found_re(error: &Value) -> bool {
    jsv::to_js_string(error)
        .to_lowercase()
        .contains("not found")
}

pub(super) async fn project_routes(ctx: Ctx, rest: &[&str]) -> Routed {
    route!(ctx, rest, Method::GET, [], |p| {
        op(&ctx.sh, |c| {
            let r = c.cm.list_projects();
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            http::json(200, &json!({ "success": true, "projects": r }))
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("current")], |p| {
        op(&ctx.sh, |c| {
            let project = c.cm.get_current_project();
            if !jsv::truthy(&project) {
                return http::fail(404, "No project is open");
            }
            http::json(200, &json!({ "success": true, "project": project }))
        })
        .await
    });
    route!(ctx, rest, Method::PUT, [Lit("current")], |p| {
        let name = body_get(&ctx, "name");
        op(&ctx.sh, move |c| {
            let r = c.cm.rename_project(&name);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            http::json(
                if jsv::truthy_opt(r.get("success")) {
                    200
                } else {
                    400
                },
                &r,
            )
        })
        .await
    });
    route!(ctx, rest, Method::POST, [], |p| {
        let name = body_get(&ctx, "name");
        op(&ctx.sh, move |c| {
            let r = c.cm.new_project(&name);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if !jsv::truthy_opt(r.get("success")) {
                return http::json(400, &r);
            }
            http::json(
                201,
                &json!({ "success": true, "project": c.cm.get_current_project() }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("import")], |p| {
        import_bundle(&ctx).await
    });
    route!(ctx, rest, Method::GET, [Param, Lit("bundle")], |p| {
        download_bundle(&ctx, p[0].clone()).await
    });
    route!(ctx, rest, Method::POST, [Param, Lit("open")], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| {
            let r = c.cm.open_project(&json!(id));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if !jsv::truthy_opt(r.get("success")) {
                let status = if not_found_re(&field(&r, "error")) {
                    404
                } else {
                    400
                };
                return http::json(status, &r);
            }
            http::json(
                200,
                &json!({ "success": true, "project": c.cm.get_current_project() }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::DELETE, [Param], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| {
            let r = c.cm.delete_project(&json!(id));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if !jsv::truthy_opt(r.get("success")) {
                let status = if not_found_re(&field(&r, "error")) {
                    404
                } else {
                    409
                };
                return http::json(status, &r);
            }
            http::json(200, &json!({ "success": true }))
        })
        .await
    });
    None
}

/// `POST /api/projects/import` (`projects.js:78-121`): temp files removed before answering.
async fn import_bundle(ctx: &Ctx) -> Response {
    let upload_dir = nfs::join2(&ctx.sh.pm.temp_dir, "uploads");
    let received = match take_stream(ctx) {
        None => Ok(upload::Received {
            file: None,
            fields: Map::new(),
        }),
        Some(body) => {
            let rules = Rules {
                field: "bundle",
                upload_dir,
                max_bytes: MAX_BUNDLE_BYTES,
                allowed: None,
                fixed_ext: Some(".zip"),
            };
            upload::receive(&ctx.headers, body, &rules).await
        }
    };
    let received = match received {
        Ok(r) => r,
        Err(UploadError::TooLarge) => return http::fail(413, "File too large"),
        Err(UploadError::Other(m)) => return http::fail(400, &m),
    };
    let extract_dir = nfs::join(&[&ctx.sh.pm.temp_dir, "imports", &jsv::random_uuid()]);
    let file = received.file;
    op(&ctx.sh, move |c| {
        let (status, body) = match &file {
            None => (
                400,
                json!({ "success": false, "error": "No bundle uploaded" }),
            ),
            Some(f) => match bundle::read_bundle(&f.path, &extract_dir) {
                Err(e) => (400, json!({ "success": false, "error": e })),
                Ok(b) => {
                    let audio: Vec<(String, String)> = b
                        .get("audio")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .map(|x| {
                                    (
                                        x.get("path").map(jsv::to_js_string).unwrap_or_default(),
                                        x.get("name").map(jsv::to_js_string).unwrap_or_default(),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let r = c.cm.import_project(&field(&b, "project"), &audio);
                    if let Some(e) = thrown(&r) {
                        (500, json!({ "success": false, "error": e }))
                    } else if jsv::truthy_opt(r.get("success")) {
                        (
                            201,
                            json!({
                                "success": true,
                                "project": field(&r, "project"),
                                "audio": field(&r, "audio"),
                                "missingAudio": field(&b, "missingAudio"),
                            }),
                        )
                    } else {
                        (400, r)
                    }
                }
            },
        };
        if let Some(f) = &file {
            let _ = nfs::remove(&f.path);
        }
        let _ = nfs::remove(&extract_dir);
        http::json(status, &body)
    })
    .await
}

/// `GET /api/projects/:id/bundle`: the zip is written to a temp file (the core's writer needs to
/// seek) and streamed from there; the file is removed once sent.
async fn download_bundle(ctx: &Ctx, id: String) -> Response {
    let tmp = nfs::join(&[
        &ctx.sh.pm.temp_dir,
        "exports",
        &format!("{}.zip", jsv::random_uuid()),
    ]);
    let tmp2 = tmp.clone();
    let made = op(&ctx.sh, move |c| {
        c.cm.flush_persist_workspace();
        let id = if id == "current" {
            c.cm.get_current_workspace().get("id").cloned()
        } else {
            Some(json!(id))
        };
        let read = match id {
            Some(id) if jsv::truthy(&id) => c.cm.cdm.read_workspace(&id),
            _ => json!({ "success": false, "error": "No project is open" }),
        };
        if !jsv::truthy_opt(read.get("success")) {
            let error = jsv::or(read.get("error"), json!("Project not found"));
            return Err(Box::new(http::json(
                404,
                &json!({ "success": false, "error": error }),
            )));
        }
        let ws = read
            .get("workspace")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let name = field(&Value::Object(ws.clone()), "name");
        let project = c.cm.cdm.with_hidden_cues(&ws);
        let _ = nfs::ensure_dir(&nfs::dirname(&tmp2));
        let afm = &mut c.cm.afm;
        let mut resolve = |r: &Obj| -> Option<Obj> {
            if let Some(id) = r.get("audioFileId").filter(|v| jsv::truthy(v))
                && let Some(f) = afm.load_audio_file_metadata(id)
            {
                return Some(f);
            }
            r.get("relativePath")
                .filter(|v| jsv::truthy(v))
                .and_then(Value::as_str)
                .and_then(|p| afm.get_audio_file_by_path(p))
        };
        match bundle::write_bundle(&project, &tmp2, &mut resolve) {
            Ok(_) => Ok(name),
            Err(e) => {
                let _ = nfs::remove(&tmp2);
                Err(Box::new(http::fail(500, &e.to_string())))
            }
        }
    })
    .await;
    let name = match made {
        Ok(n) => n,
        Err(r) => return *r,
    };
    let Ok(file) = tokio::fs::File::open(&tmp).await else {
        return http::fail(500, "Failed to read the bundle");
    };
    // Unix lets the open file outlive its name; the bytes are still streamed.
    #[cfg(unix)]
    let _ = std::fs::remove_file(&tmp);
    let stream = tokio_util::io::ReaderStream::new(file);
    #[cfg(not(unix))]
    let stream = {
        use futures_util::StreamExt;
        let tmp = tmp.clone();
        stream.chain(futures_util::stream::once(async move {
            let _ = tokio::fs::remove_file(&tmp).await;
            Ok::<_, std::io::Error>(axum::body::Bytes::new())
        }))
    };
    let mut r = Response::new(Body::from_stream(stream));
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    if let Ok(v) = HeaderValue::from_str(&content_disposition(&name)) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    r
}
