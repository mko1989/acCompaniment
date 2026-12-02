//! `/api/audio`: the routes.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use axum::http::Method;
use serde_json::{Value, json};

use super::super::hub::field;
use super::audio_serve::serve_audio;
use super::audio_upload::{replace_audio, upload_audio};
use super::{
    Ctx, Lit, Param, Routed, body_get, fail_v, matches, method_is, ok_merge, require_uuid, thrown,
};
use crate::audio::devices;
use crate::core::jsv;
use crate::server::http;
use crate::server::op;

/// How long the device-list route waits for a device probe before answering from the last list.
const PROBE_LIMIT: Duration = Duration::from_secs(2);
/// Set while a device probe runs, so a slow one isn't joined by more (WO-059).
static PROBING: AtomicBool = AtomicBool::new(false);

pub(super) fn file_status(error: &Value) -> u16 {
    if error.as_str() == Some("Audio file not found") {
        404
    } else {
        400
    }
}

pub(super) async fn audio_routes(ctx: Ctx, rest: &[&str]) -> Routed {
    route!(ctx, rest, Method::GET, [], |p| {
        let (limit, offset) = http::pagination(&ctx.query);
        op(&ctx.sh, move |c| {
            let all = c.cm.afm.get_all_audio_files();
            let total = all.len();
            let slice: Vec<Value> = if limit > 0.0 {
                all.into_iter()
                    .skip(offset as usize)
                    .take(limit as usize)
                    .map(Value::Object)
                    .collect()
            } else {
                all.into_iter().map(Value::Object).collect()
            };
            http::json(
                200,
                &json!({
                    "success": true,
                    "audioFiles": slice,
                    "total": total,
                    "limit": if limit > 0.0 { jsv::num(limit) } else { Value::Null },
                    "offset": jsv::num(offset),
                }),
            )
        })
        .await
    });
    route!(
        ctx,
        rest,
        Method::GET,
        [Lit("stats"), Lit("overview")],
        |p| {
            op(&ctx.sh, |c| {
                let stats = c.cm.afm.get_audio_file_stats();
                http::json(200, &json!({ "success": true, "stats": stats }))
            })
            .await
        }
    );
    route!(ctx, rest, Method::GET, [Lit("output-devices")], |p| {
        // The engine lists the devices as RtAudio did (ADR-018). CoreAudio is asked first,
        // outside the core lock and for at most PROBE_LIMIT: a slow driver mustn't hold up the
        // cue list or cue presses. If it's slow, the last list answers (WO-059).
        let probed = tokio::task::spawn_blocking(|| {
            devices::probe_within(devices::probe_devices, PROBE_LIMIT, &PROBING)
        })
        .await
        .ok()
        .flatten();
        op(&ctx.sh, move |c| {
            let devices = c.cm.engine.output_devices_from(probed);
            http::json(200, &json!({ "success": true, "devices": devices }))
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("search"), Param], |p| {
        let q = p[0].clone();
        op(&ctx.sh, move |c| {
            let results: Vec<Value> =
                c.cm.afm
                    .search_audio_files(&json!(q))
                    .into_iter()
                    .map(Value::Object)
                    .collect();
            http::json(
                200,
                &json!({ "success": true, "results": results, "query": q }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("serve"), Param], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        serve_audio(&ctx, id).await
    });
    route!(ctx, rest, Method::POST, [Lit("upload")], |p| {
        upload_audio(&ctx).await
    });
    route!(ctx, rest, Method::POST, [Param, Lit("replace")], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        replace_audio(&ctx, id).await
    });
    route!(ctx, rest, Method::POST, [Lit("import")], |p| {
        let file_path = body_get(&ctx, "filePath");
        if !jsv::truthy(&file_path) {
            return Some(http::fail(400, "File path is required"));
        }
        let options = json!({
            "name": body_get(&ctx, "name"),
            "subdirectory": body_get(&ctx, "subdirectory"),
            "tags": body_get(&ctx, "tags"),
        });
        op(&ctx.sh, move |c| {
            let fp = jsv::to_js_string(&file_path);
            let r = c.cm.afm.import_audio_file(&fp, &options);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(200, &ok_merge(vec![("audioFile", field(&r, "audioFile"))]))
            } else {
                fail_v(400, field(&r, "error"))
            }
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("validate")], |p| {
        let file_path = body_get(&ctx, "filePath");
        if !jsv::truthy(&file_path) {
            return Some(http::fail(400, "File path is required"));
        }
        op(&ctx.sh, move |c| {
            let v = c.cm.afm.validate_audio_file(&jsv::to_js_string(&file_path));
            http::json(200, &json!({ "success": true, "validation": v }))
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Param], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| {
            match c.cm.afm.load_audio_file_metadata(&json!(id)) {
                Some(f) => http::json(
                    200,
                    &json!({ "success": true, "audioFile": Value::Object(f) }),
                ),
                None => http::fail(404, "Audio file not found"),
            }
        })
        .await
    });
    route!(ctx, rest, Method::PUT, [Param], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        let updates = ctx.body.clone();
        op(&ctx.sh, move |c| {
            let r = c.cm.afm.update_audio_file_metadata(&json!(id), &updates);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(200, &ok_merge(vec![("audioFile", field(&r, "audioFile"))]))
            } else {
                let e = field(&r, "error");
                fail_v(file_status(&e), e)
            }
        })
        .await
    });
    route!(ctx, rest, Method::DELETE, [Param], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| {
            let r = c.cm.afm.delete_audio_file(&json!(id));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(200, &json!({ "success": true }))
            } else {
                let e = field(&r, "error");
                fail_v(file_status(&e), e)
            }
        })
        .await
    });
    None
}
