//! `/api/remote`.

use axum::http::Method;
use serde_json::{Value, json};

use super::super::hub::field;
use super::cues::{navigate_response, stop_all_response, stop_response, trigger_response};
use super::{Ctx, Lit, Param, Routed, body_get, fail_v, matches, method_is, thrown};
use crate::core::jsv::{self, Obj};
use crate::js;
use crate::server::http;
use crate::server::{net, op};

fn or_default(cue: &Value, key: &str, default: Value) -> Value {
    jsv::or(cue.get(key), default)
}

pub(super) async fn remote_routes(ctx: Ctx, rest: &[&str]) -> Routed {
    route!(ctx, rest, Method::GET, [Lit("cues")], |p| {
        op(&ctx.sh, |c| {
            let cues: Vec<Value> = c
                .cm
                .get_cues()
                .iter()
                .map(|cue| {
                    let volume = match cue.get("volume") {
                        Some(v @ Value::Number(_)) => v.clone(),
                        _ => json!(1.0),
                    };
                    json!({
                        "id": field(cue, "id"),
                        "name": field(cue, "name"),
                        "type": field(cue, "type"),
                        "status": or_default(cue, "status", json!("stopped")),
                        "currentTime": or_default(cue, "currentTime", json!(0)),
                        "totalTime": or_default(cue, "totalTime", json!(0)),
                        "volume": volume,
                        "fadeInTime": or_default(cue, "fadeInTime", json!(0)),
                        "fadeOutTime": or_default(cue, "fadeOutTime", json!(0)),
                        "loop": or_default(cue, "loop", json!(false)),
                        "retriggerBehavior": or_default(cue, "retriggerBehavior", json!("restart")),
                        "currentPlaylistIndex": or_default(cue, "currentPlaylistIndex", json!(0)),
                        "playlistItems": or_default(cue, "playlistItems", json!([])),
                        "shufflePlaylist": or_default(cue, "shufflePlaylist", json!(false)),
                        "repeatOnePlaylistItem": or_default(cue, "repeatOnePlaylistItem", json!(false)),
                        "playlistPlayMode": or_default(cue, "playlistPlayMode", json!("continue")),
                    })
                })
                .collect();
            http::json(200, &json!({ "success": true, "cues": cues }))
        })
        .await
    });
    route!(
        ctx,
        rest,
        Method::POST,
        [Lit("cues"), Param, Lit("trigger")],
        |p| {
            let id = p[0].clone();
            // `{ source: 'remote_http', ...req.body }`
            let mut options = Obj::new();
            options.insert("source".into(), json!("remote_http"));
            jsv::spread(&mut options, &ctx.body);
            let options = Value::Object(options);
            op(&ctx.sh, move |c| trigger_response(c, &id, &options, false)).await
        }
    );
    route!(
        ctx,
        rest,
        Method::POST,
        [Lit("cues"), Param, Lit("stop")],
        |p| {
            let id = p[0].clone();
            let fade = body_get(&ctx, "fadeOut");
            op(&ctx.sh, move |c| stop_response(c, &id, &fade, false)).await
        }
    );
    route!(
        ctx,
        rest,
        Method::POST,
        [Lit("cues"), Lit("stop-all")],
        |p| {
            let behavior = body_get(&ctx, "behavior");
            op(&ctx.sh, move |c| stop_all_response(c, &behavior)).await
        }
    );
    route!(
        ctx,
        rest,
        Method::POST,
        [Lit("cues"), Param, Lit("playlist"), Lit("navigate")],
        |p| {
            let id = p[0].clone();
            let direction = body_get(&ctx, "direction");
            op(&ctx.sh, move |c| {
                navigate_response(c, &id, &direction, false)
            })
            .await
        }
    );
    route!(ctx, rest, Method::GET, [Lit("master-volume")], |p| {
        op(&ctx.sh, |c| {
            http::json(
                200,
                &json!({ "success": true, "volume": jsv::num(c.cm.get_master_volume()) }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("master-volume")], |p| {
        let volume = body_get(&ctx, "volume");
        op(&ctx.sh, move |c| {
            let r = c.cm.set_master_volume(&volume);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(
                    200,
                    &json!({ "success": true, "volume": field(&r, "volume") }),
                )
            } else {
                fail_v(400, field(&r, "error"))
            }
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("crossfade")], |p| {
        op(&ctx.sh, |c| {
            http::json(
                200,
                &json!({ "success": true, "enabled": c.cm.get_crossfade_mode() }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("crossfade")], |p| {
        let enabled = body_get(&ctx, "enabled");
        if !enabled.is_boolean() {
            return Some(http::fail(400, "enabled must be true or false"));
        }
        op(&ctx.sh, move |c| {
            http::json(200, &c.cm.set_crossfade_mode(&enabled))
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("status")], |p| {
        op(&ctx.sh, |c| {
            http::json(
                200,
                &json!({ "success": true, "status": c.cm.get_playback_status() }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("info")], |p| {
        op(&ctx.sh, |c| {
            let config = c.config.get_config();
            let port = c.config.get_listening_port();
            http::json(
                200,
                &json!({
                    "success": true,
                    "info": {
                        "name": "acCompaniment",
                        "version": env!("CARGO_PKG_VERSION"),
                        "httpPort": port,
                        "websocketPort": port,
                        "networkInterfaces": net::interfaces(&port),
                        "features": {
                            "httpRemote": true,
                            "websocket": config.get("websocketEnabled").cloned().unwrap_or_else(js::undefined),
                            "audioFormats": config.get("supportedAudioFormats").cloned().unwrap_or_else(js::undefined),
                        }
                    }
                }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("health")], |p| {
        let clients = ctx.sh.hub.len();
        op(&ctx.sh, move |c| {
            let status = c.cm.get_playback_status();
            let timestamp = jsv::iso_now();
            http::json(
                200,
                &json!({
                    "status": "ok",
                    "timestamp": timestamp,
                    "success": true,
                    "health": {
                        "status": "healthy",
                        "timestamp": timestamp,
                        "playback": {
                            "totalPlaying": field(&status, "totalPlaying"),
                            "playingCues": field(&status, "playingCues"),
                        },
                        "websocket": { "connectedClients": clients },
                    }
                }),
            )
        })
        .await
    });
    None
}
