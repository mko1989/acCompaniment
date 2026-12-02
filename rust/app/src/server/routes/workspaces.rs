//! `/api/workspaces`.

use axum::http::Method;
use serde_json::{Value, json};

use super::super::hub::field;
use super::{Ctx, Lit, Param, Routed, body_get, fail_v, matches, method_is, require_uuid, thrown};
use crate::core::jsv;
use crate::core::nodefs as nfs;
use crate::js;
use crate::server::http;
use crate::server::op;

pub(super) async fn workspace_routes(ctx: Ctx, rest: &[&str]) -> Routed {
    route!(ctx, rest, Method::GET, [], |p| {
        let include = ctx.query.get("includeCues").and_then(Value::as_str) == Some("true");
        let (limit, offset) = http::pagination(&ctx.query);
        op(&ctx.sh, move |c| {
            let all = c.cm.cdm.get_all_workspaces(include);
            let total = all.len();
            let slice: Vec<Value> = if limit > 0.0 {
                all.into_iter()
                    .skip(offset as usize)
                    .take(limit as usize)
                    .collect()
            } else {
                all
            };
            http::json(
                200,
                &json!({
                    "success": true,
                    "workspaces": slice,
                    "total": total,
                    "limit": if limit > 0.0 { jsv::num(limit) } else { Value::Null },
                    "offset": jsv::num(offset),
                }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Lit("current")], |p| {
        op(&ctx.sh, |c| {
            http::json(
                200,
                &json!({ "success": true, "workspace": c.cm.get_current_workspace() }),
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
                return fail_v(400, field(&r, "error"));
            }
            http::json(
                201,
                &json!({ "success": true, "workspace": c.cm.get_current_workspace() }),
            )
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Param, Lit("load")], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| {
            let r = c.cm.open_project(&json!(id));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(
                    200,
                    &json!({
                        "success": true,
                        "workspace": field(&r, "workspace"),
                        "message": "Workspace loaded successfully",
                    }),
                )
            } else {
                fail_v(400, field(&r, "error"))
            }
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("save")], |p| {
        let name = body_get(&ctx, "name");
        let description = body_get(&ctx, "description");
        op(&ctx.sh, move |c| {
            // `saveWorkspace(name, description)`: a missing one is `undefined` → its default `null`.
            let n = (!js::is_undefined(&name)).then_some(&name);
            let d = (!js::is_undefined(&description)).then_some(&description);
            let r = c.cm.save_workspace(n, d);
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(
                    200,
                    &json!({
                        "success": true,
                        "workspace": field(&r, "workspace"),
                        "message": "Workspace saved successfully",
                    }),
                )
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
            match c.cm.update_project_by_id(&json!(id), &updates) {
                Err(e) => http::fail(500, &e),
                Ok(r) => {
                    if jsv::truthy_opt(r.get("success")) {
                        http::json(
                            200,
                            &json!({
                                "success": true,
                                "workspace": field(&r, "workspace"),
                                "message": "Workspace updated successfully",
                            }),
                        )
                    } else {
                        let e = field(&r, "error");
                        let status = if e.as_str() == Some("Workspace not found") {
                            404
                        } else {
                            400
                        };
                        fail_v(status, e)
                    }
                }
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
            let r = c.cm.delete_project(&json!(id));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(
                    200,
                    &json!({ "success": true, "message": "Workspace deleted successfully" }),
                )
            } else {
                fail_v(400, field(&r, "error"))
            }
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Param, Lit("export")], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        // `const { includeAudioFiles = false } = req.body`
        let include = match body_get(&ctx, "includeAudioFiles") {
            v if js::is_undefined(&v) => json!(false),
            v => v,
        };
        op(&ctx.sh, move |c| {
            let timestamp = jsv::iso_now().replace([':', '.'], "-");
            let export_path = nfs::join2(
                &c.pm.cues_dir,
                &format!("workspace_export_{id}_{timestamp}.json"),
            );
            let r =
                c.cm.cdm
                    .export_workspace(&json!(id), &export_path, &include, Some(&mut c.cm.afm));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(
                    200,
                    &json!({
                        "success": true,
                        "exportPath": field(&r, "exportPath"),
                        "message": "Workspace exported successfully",
                    }),
                )
            } else {
                fail_v(400, field(&r, "error"))
            }
        })
        .await
    });
    route!(ctx, rest, Method::POST, [Lit("import")], |p| {
        let import_path = body_get(&ctx, "importPath");
        if !jsv::truthy(&import_path) {
            return Some(http::fail(400, "Import path is required"));
        }
        op(&ctx.sh, move |c| {
            let r = c.cm.cdm.import_workspace(&jsv::to_js_string(&import_path));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(
                    200,
                    &json!({
                        "success": true,
                        "workspace": field(&r, "workspace"),
                        "message": "Workspace imported successfully",
                    }),
                )
            } else {
                fail_v(400, field(&r, "error"))
            }
        })
        .await
    });
    route!(ctx, rest, Method::GET, [Param], |p| {
        let id = p[0].clone();
        if let Some(r) = require_uuid(&id) {
            return Some(r);
        }
        op(&ctx.sh, move |c| {
            let r = c.cm.read_project_by_id(&json!(id));
            if let Some(e) = thrown(&r) {
                return http::fail(500, &e);
            }
            if jsv::truthy_opt(r.get("success")) {
                http::json(
                    200,
                    &json!({ "success": true, "workspace": field(&r, "workspace") }),
                )
            } else {
                fail_v(404, field(&r, "error"))
            }
        })
        .await
    });
    None
}
