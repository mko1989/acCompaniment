//! `/api/config`.

use axum::http::Method;
use serde_json::{Value, json};

use super::super::hub::field;
use super::{Ctx, Lit, Routed, fail_v, matches, method_is};
use crate::core::jsv;
use crate::server::http;
use crate::server::{Core, net, op};

pub(super) async fn config_routes(ctx: Ctx, rest: &[&str]) -> Routed {
    route!(ctx, rest, Method::GET, [], |p| {
        op(&ctx.sh, |c| {
            http::json(
                200,
                &json!({ "success": true, "config": Value::Object(c.config.get_config()) }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::PUT, [], |p| {
        let updates = ctx.body.clone();
        op(&ctx.sh, move |c| {
            let current = c.config.get_config();
            let mut merged = current.clone();
            jsv::spread(&mut merged, &updates);
            let errors = crate::core::config::AppConfigManager::validate_config(&merged);
            if !errors.is_empty() {
                return http::json(
                    400,
                    &json!({ "success": false, "error": "Invalid configuration", "details": errors }),
                );
            }
            let result = c.config.update_config(&updates);
            if jsv::truthy_opt(result.get("success")) {
                let next = field(&result, "config");
                propagate_config(c, &Value::Object(current), next.clone());
                http::json(200, &json!({ "success": true, "config": next }))
            } else {
                fail_v(500, field(&result, "error"))
            }
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("reset")], |p| {
        op(&ctx.sh, |c| {
            let prev = Value::Object(c.config.get_config());
            let config = Value::Object(c.config.reset_to_defaults());
            propagate_config(c, &prev, config.clone());
            http::json(200, &json!({ "success": true, "config": config }))
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("network")], |p| {
        op(&ctx.sh, |c| {
            let port = c.config.get_listening_port();
            http::json(
                200,
                &json!({ "success": true, "interfaces": net::interfaces(&port) }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("path")], |p| {
        op(&ctx.sh, |c| {
            http::json(
                200,
                &json!({ "success": true, "path": c.config.config_path }),
            )
        })
        .await
    });
    None
}

/// `propagateConfig`: the cue manager gets the new config (reopening the engine if an audio
/// setting changed) and every page is told.
fn propagate_config(c: &mut Core, prev: &Value, next: Value) {
    c.cm.apply_config(prev, next.clone());
    c.cm.ws
        .broadcast(json!({ "type": "config-updated", "payload": { "config": next } }));
}
