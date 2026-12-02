//! `/api/cues`.

use axum::http::Method;
use axum::response::Response;
use serde_json::{Value, json};

use super::super::hub::field;
use super::{
    Ctx, Lit, Param, Routed, body_get, fail_v, matches, method_is, not_found_status, ok_merge,
    require_uuid, thrown,
};
use crate::core::jsv;
use crate::js;
use crate::server::http;
use crate::server::{Core, op};

pub(super) async fn cue_routes(ctx: Ctx, rest: &[&str]) -> Routed {
    route!(ctx, rest, Method::GET, [], |p| {
        op(&ctx.sh, |c| {
            http::json(200, &json!({ "success": true, "cues": c.cm.get_cues() }))
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("stop-all")], |p| {
        let behavior = body_get(&ctx, "behavior");
        op(&ctx.sh, move |c| stop_all_response(c, &behavior)).await
    });
    route!(ctx, rest, Method::POST, [Lit("reorder")], |p| {
        let ids = body_get(&ctx, "cueIds");
        op(&ctx.sh, move |c| {
            let r = c.cm.reorder_cues(&ids);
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
    route!(
        ctx,
        rest,
        Method::GET,
        [Lit("status"), Lit("playback")],
        |p| {
            op(&ctx.sh, |c| {
                http::json(
                    200,
                    &json!({ "success": true, "status": c.cm.get_playback_status() }),
                )
            })
            .await
        }
    );
    route!(ctx, rest, Method::GET, [Param], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| match c.cm.get_cue(&id) {
            Some(cue) => http::json(200, &json!({ "success": true, "cue": cue })),
            None => http::fail(404, "Cue not found"),
        })
        .await
    });
    route!(ctx, rest, Method::POST, [], |p| {
        let data = ctx.body.clone();
        op(&ctx.sh, move |c| {
            let r = c.cm.create_cue(&data);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(201, &ok_merge(vec![("cue", field(&r, "cue"))]))
            } else {
                fail_v(400, field(&r, "error"))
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
            let r = c.cm.update_cue(&id, &updates);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(200, &ok_merge(vec![("cue", field(&r, "cue"))]))
            } else {
                let e = field(&r, "error");
                fail_v(not_found_status(&e), e)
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
            let r = c.cm.delete_cue(&id);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(200, &json!({ "success": true }))
            } else {
                let e = field(&r, "error");
                fail_v(not_found_status(&e), e)
            }
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Param, Lit("trigger")], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        let options = ctx.body.clone();
        op(&ctx.sh, move |c| trigger_response(c, &id, &options, true)).await
    });
    route!(ctx, rest, Method::POST, [Param, Lit("stop")], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        let fade = body_get(&ctx, "fadeOut");
        op(&ctx.sh, move |c| stop_response(c, &id, &fade, true)).await
    });
    route!(ctx, rest, Method::POST, [Param, Lit("toggle-pause")], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| {
            let r = c.cm.toggle_pause_cue(&id);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                let status = field(&r, "status");
                http::json(
                    200,
                    &json!({
                        "success": true,
                        "status": status,
                        "message": format!("Cue {}", js_str(&status)),
                    }),
                )
            } else {
                fail_v(400, field(&r, "error"))
            }
        })
        .await
    });
    route!(
        ctx,
        rest,
        Method::POST,
        [Param, Lit("playlist"), Lit("jump")],
        |p| {
            let id = p[0].clone();
            if let Some(r) = require_uuid(&id) {
                return Some(r);
            }
            let index = body_get(&ctx, "index");
            op(&ctx.sh, move |c| {
                let r = c.cm.jump_to_playlist_item(&id, &index);
                if let Some(e) = thrown(&r) {
                    return http::fail(500, &e);
                }
                if jsv::truthy_opt(r.get("success")) {
                    http::json(200, &r)
                } else {
                    http::json(not_found_status(&field(&r, "error")), &r)
                }
            })
            .await
        }
    );
    route!(
        ctx,
        rest,
        Method::POST,
        [Param, Lit("playlist"), Lit("navigate")],
        |p| {
            let id = p[0].clone();
            if let Some(r) = require_uuid(&id) {
                return Some(r);
            }
            let direction = body_get(&ctx, "direction");
            op(&ctx.sh, move |c| {
                navigate_response(c, &id, &direction, true)
            })
            .await
        }
    );
    None
}

/// `String(value)` for a template literal (`undefined` reads "undefined").
fn js_str(v: &Value) -> String {
    if js::is_undefined(v) {
        "undefined".into()
    } else {
        jsv::to_js_string(v)
    }
}

pub(super) fn stop_all_response(c: &mut Core, behavior: &Value) -> Response {
    let b = (!js::is_undefined(behavior)).then_some(behavior);
    let r = c.cm.stop_all_cues(b);
    if let Some(e) = thrown(&r) {
        return http::fail(500, &e);
    }
    if jsv::truthy_opt(r.get("success")) {
        let n = r
            .get("results")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        http::json(
            200,
            &json!({ "success": true, "stoppedCount": n, "message": format!("Stopped {n} cues") }),
        )
    } else {
        fail_v(400, field(&r, "error"))
    }
}

pub(super) fn trigger_response(
    c: &mut Core,
    id: &str,
    options: &Value,
    uuid_route: bool,
) -> Response {
    let r = c.cm.trigger_cue(id, options);
    if let Some(e) = thrown(&r) {
        return http::fail(500, &e);
    }
    if jsv::truthy_opt(r.get("success")) {
        // `result.status ?? cueManager.getCue(id)?.status`
        let status = match r
            .get("status")
            .filter(|s| !s.is_null() && !js::is_undefined(s))
        {
            Some(s) => s.clone(),
            None => {
                c.cm.get_cue(id)
                    .map_or_else(js::undefined, |cue| field(&cue, "status"))
            }
        };
        http::json(
            200,
            &json!({ "success": true, "message": "Cue triggered successfully", "status": status }),
        )
    } else {
        let e = field(&r, "error");
        fail_v(
            if uuid_route {
                not_found_status(&e)
            } else {
                400
            },
            e,
        )
    }
}

pub(super) fn stop_response(c: &mut Core, id: &str, fade: &Value, uuid_route: bool) -> Response {
    let r = c.cm.stop_cue(id, jsv::truthy(fade));
    if let Some(e) = thrown(&r) {
        return http::fail(500, &e);
    }
    if jsv::truthy_opt(r.get("success")) {
        http::json(
            200,
            &json!({ "success": true, "message": "Cue stopped successfully" }),
        )
    } else {
        let e = field(&r, "error");
        fail_v(
            if uuid_route {
                not_found_status(&e)
            } else {
                400
            },
            e,
        )
    }
}

pub(super) fn navigate_response(
    c: &mut Core,
    id: &str,
    direction: &Value,
    uuid_route: bool,
) -> Response {
    let d = direction.as_str();
    if !matches!(d, Some("next" | "previous")) {
        return http::fail(400, "Direction must be \"next\" or \"previous\"");
    }
    let r = c.cm.navigate_playlist(id, direction);
    if let Some(e) = thrown(&r) {
        return http::fail(500, &e);
    }
    if jsv::truthy_opt(r.get("success")) {
        http::json(
            200,
            &json!({
                "success": true,
                "newIndex": field(&r, "newIndex"),
                "message": format!("Playlist navigated {}", d.unwrap_or("")),
            }),
        )
    } else {
        let e = field(&r, "error");
        fail_v(
            if uuid_route {
                not_found_status(&e)
            } else {
                400
            },
            e,
        )
    }
}
