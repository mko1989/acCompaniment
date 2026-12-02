//! The Express app: middleware order and every route of `src/backend/routes/*.js`.
//!
//! Matching copies Express 5 (rust/research/http-websocket.md §1.2): case-insensitive, one
//! trailing slash optional, `:param` = one non-empty segment run through `decodeURIComponent`, no
//! 405 (a method mismatch falls through to later routes, finally the 404 page), HEAD answered by
//! GET routes. Routes are tried in the original's registration order.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, Method};
use axum::response::Response;
use serde_json::{Map, Value, json};

use super::Shared;
use super::http::{self, Parsed};
use super::upload;
use crate::core::id_validation;
use crate::core::jsv::{self, Obj};
use crate::js;

/// Every request: WebSocket upgrades on any path (ws shares the HTTP server and never reaches
/// Express), then the Express app, then CORS headers on the way out.
pub async fn entry(
    State(sh): State<Arc<Shared>>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
    req: Request,
) -> Response {
    if let Ok(up) = upgrade {
        return super::ws::upgrade(sh, up);
    }
    let req_headers = req.headers().clone();
    if req.method() == Method::OPTIONS {
        return http::cors_preflight(&req_headers);
    }
    let is_head = req.method() == Method::HEAD;
    let mut res = app(&sh, req).await;
    http::add_cors(&req_headers, &mut res);
    if is_head {
        *res.body_mut() = Body::empty();
    }
    res
}

/// What a route gets.
struct Ctx {
    sh: Arc<Shared>,
    method: Method,
    headers: HeaderMap,
    query: Map<String, Value>,
    /// `req.body` after body-parser and server.js's `req.body ??= {}`.
    body: Value,
    /// The request body when body-parser left it (multipart). In a mutex so `&Ctx` is `Send`;
    /// shared with `app`, which drains what no route read.
    stream: Arc<std::sync::Mutex<Option<Body>>>,
}

async fn app(sh: &Arc<Shared>, req: Request) -> Response {
    let (parts, body_stream) = req.into_parts();
    let raw_path = parts.uri.path().to_string();
    let method = parts.method.clone();
    let headers = parts.headers.clone();

    // body-parser (json, urlencoded), then `req.body ??= {}`.
    let (body, stream) = if http::wants_body_parser(&headers) {
        let bytes = match axum::body::to_bytes(body_stream, http::JSON_LIMIT).await {
            Ok(b) => b,
            Err(_) => return http::status_page(413),
        };
        match http::parse_body(&headers, &bytes) {
            Parsed::Body(v) => (v, None),
            Parsed::Untouched => (json!({}), None),
            Parsed::Error(status) => return http::status_page(status),
        }
    } else {
        (json!({}), Some(body_stream))
    };

    // express.static(src/frontend): GET and HEAD, falling through on anything it can't serve.
    let get_like = method == Method::GET || method == Method::HEAD;
    if get_like && let Some(r) = http::serve_static(&sh.frontend, &raw_path, &headers).await {
        return r;
    }

    let mut segs: Vec<&str> = raw_path.split('/').skip(1).collect();
    // `strict: false`: one trailing slash is optional.
    if segs.len() > 1 && segs.last() == Some(&"") {
        segs.pop();
    }
    if segs == [""] {
        segs.clear();
    }

    let leftover = Arc::new(std::sync::Mutex::new(stream));
    let ctx = Ctx {
        sh: sh.clone(),
        method: method.clone(),
        headers,
        query: http::parse_query(parts.uri.query()),
        body,
        stream: leftover.clone(),
    };
    let res = route_app(ctx, get_like, &segs, &method, &raw_path).await;
    // Node discards a request body nobody read; hyper would reset the connection while the
    // client still sends (an upload answered early: a bad id, a missing file).
    let unread = leftover.lock().ok().and_then(|mut s| s.take());
    if let Some(body) = unread {
        upload::drain(body).await;
    }
    res
}

async fn route_app(
    ctx: Ctx,
    get_like: bool,
    segs: &[&str],
    method: &Method,
    raw_path: &str,
) -> Response {
    let segs = segs.to_vec();
    let raw_path = raw_path.to_string();
    let method = method.clone();

    // `GET /` (index.html) and `GET /remote` (the remote control page).
    if get_like && segs.is_empty() {
        return send_page(&ctx, &["index.html"]).await;
    }
    if get_like && segs.len() == 1 && segs[0].eq_ignore_ascii_case("remote") {
        return send_page(&ctx, &["remote_control", "remote.html"]).await;
    }

    if segs.len() >= 2 && segs[0].eq_ignore_ascii_case("api") {
        let area = segs[1].to_ascii_lowercase();
        let rest: Vec<&str> = segs[2..].to_vec();
        let r = match area.as_str() {
            "config" => config_routes(ctx, &rest).await,
            "cues" => cue_routes(ctx, &rest).await,
            "audio" => audio_routes(ctx, &rest).await,
            "workspaces" => workspace_routes(ctx, &rest).await,
            "projects" => project_routes(ctx, &rest).await,
            "remote" => remote_routes(ctx, &rest).await,
            _ => None,
        };
        return r.unwrap_or_else(|| http::not_found(&method, &raw_path));
    }
    http::not_found(&method, &raw_path)
}

async fn send_page(ctx: &Ctx, rel: &[&str]) -> Response {
    let mut p = ctx.sh.frontend.clone();
    for r in rel {
        p.push(r);
    }
    match tokio::fs::metadata(&p).await {
        Ok(m) => match http::send_file(&p, &m, &ctx.headers).await {
            Some(r) => r,
            None => http::status_page(500),
        },
        Err(_) => http::status_page(404),
    }
}

// --- Matching -----------------------------------------------------------------------------

/// A pattern segment: a literal word, or `:param`.
enum Seg {
    Lit(&'static str),
    Param,
}

/// Matches `rest` against a pattern; `Some(Ok(params))`, `Some(Err(()))` when a param can't be
/// decoded (Express answers 400), `None` when it doesn't match.
fn matches(rest: &[&str], pat: &[Seg]) -> Option<Result<Vec<String>, ()>> {
    if rest.len() != pat.len() {
        return None;
    }
    let mut params = Vec::new();
    for (s, p) in rest.iter().zip(pat) {
        match p {
            Seg::Lit(w) => {
                if !s.eq_ignore_ascii_case(w) {
                    return None;
                }
            }
            Seg::Param => {
                if s.is_empty() {
                    return None;
                }
                match http::decode_component(s) {
                    Some(d) => params.push(d),
                    None => return Some(Err(())),
                }
            }
        }
    }
    Some(Ok(params))
}

fn method_is(ctx: &Ctx, m: &Method) -> bool {
    ctx.method == *m || (*m == Method::GET && ctx.method == Method::HEAD)
}

/// The result of trying the routes of one router: a response, or `None` (no route matched).
type Routed = Option<Response>;

macro_rules! route {
    ($ctx:ident, $rest:ident, $method:expr, [$($seg:expr),*], |$params:ident| $body:expr) => {
        if method_is(&$ctx, &$method) {
            match matches($rest, &[$($seg),*]) {
                Some(Ok($params)) => {
                    #[allow(unused_variables)]
                    let $params = $params;
                    return Some($body);
                }
                Some(Err(())) => return Some(http::status_page(400)),
                None => {}
            }
        }
    };
}

use Seg::{Lit, Param};

// The route modules come after `route!`, which they use (a macro is in scope only below its
// definition).
mod audio;
mod audio_serve;
mod audio_upload;
mod config;
mod cues;
mod projects;
mod remote;
mod workspaces;

use audio::audio_routes;
use config::config_routes;
use cues::cue_routes;
use projects::project_routes;
use remote::remote_routes;
use workspaces::workspace_routes;

/// `requireUuid('id')`.
fn require_uuid(id: &str) -> Option<Response> {
    (!id_validation::is_uuid(id)).then(|| http::fail(400, "Invalid id: must be a UUID"))
}

fn body_get(ctx: &Ctx, key: &str) -> Value {
    match &ctx.body {
        Value::Object(o) => o.get(key).cloned().unwrap_or_else(js::undefined),
        _ => js::undefined(),
    }
}

/// A function of the original that threw: the route's catch answers 500.
fn thrown(v: &Value) -> Option<String> {
    v.get("$error").map(jsv::to_js_string)
}

fn ok_merge(fields: Vec<(&str, Value)>) -> Value {
    let mut o = Obj::new();
    o.insert("success".into(), json!(true));
    for (k, v) in fields {
        o.insert(k.into(), v);
    }
    Value::Object(o)
}

fn not_found_status(error: &Value) -> u16 {
    if error.as_str() == Some("Cue not found") {
        404
    } else {
        400
    }
}

fn fail_v(status: u16, error: Value) -> Response {
    let mut o = Obj::new();
    o.insert("success".into(), json!(false));
    o.insert("error".into(), error);
    http::json(status, &Value::Object(o))
}

fn take_stream(ctx: &Ctx) -> Option<Body> {
    ctx.stream.lock().ok().and_then(|mut s| s.take())
}
