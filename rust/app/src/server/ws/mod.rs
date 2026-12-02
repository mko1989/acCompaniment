//! `websocketManager.js`: connections, the initial messages, and every client message
//! (rust/research/http-websocket.md §1.7). Like ws: any path, any origin, no compression, 100 MiB
//! messages, pings answered. One connection's messages are handled one at a time, in the order they
//! arrived (WO-063); each connection has its own task, so a slow message only holds up its own client.

use std::sync::Arc;

use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{Message, WebSocket};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedSender};

use super::hub::{ToClient, field, resolve_cue_file_paths};
use super::{Core, Shared, op};
use crate::core::jsv::{self, Obj};
use crate::js;

mod invoke;

use invoke::handle_invoke;

const MAX_MESSAGE: usize = 100 * 1024 * 1024;

pub fn upgrade(sh: Arc<Shared>, up: WebSocketUpgrade) -> Response {
    up.max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| connection(sh, socket))
}

async fn connection(sh: Arc<Shared>, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<ToClient>();
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            match m {
                ToClient::Text(t) => {
                    if sink.send(Message::Text(t.as_ref().into())).await.is_err() {
                        break;
                    }
                }
                ToClient::Close => {
                    let _ = sink.close().await;
                    break;
                }
            }
        }
    });
    let id = join(&sh, tx.clone()).await;
    while let Some(msg) = stream.next().await {
        let text = match msg {
            Ok(Message::Text(t)) => t.as_str().to_string(),
            Ok(Message::Binary(b)) => String::from_utf8_lossy(&b).into_owned(),
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => continue,
        };
        // Awaited here, not spawned: the next message waits for this one (WO-063).
        handle_message(&sh, &tx, &text).await;
    }
    sh.hub.remove(id);
    drop(tx);
    let _ = writer.await;
}

fn send(tx: &UnboundedSender<ToClient>, message: &Value) {
    let _ = tx.send(ToClient::Text(Arc::from(jsv::stringify(message))));
}

/// `sendInitialData(ws)`, then the client joins the broadcast set: both under the core lock, so
/// every change is either in the initial data or broadcast after it (WO-064). The original added
/// the client first, so a change broadcast before its initial data was sent could be overwritten
/// by that older data.
async fn join(sh: &Arc<Shared>, tx: UnboundedSender<ToClient>) -> u64 {
    let shared = sh.clone();
    op(sh, move |c| {
        for m in initial_data(c) {
            send(&tx, &m);
        }
        shared.hub.add(tx)
    })
    .await
}

/// The initial messages: the cues, what is playing, crossfade, master volume, config, workspace.
fn initial_data(c: &mut Core) -> Vec<Value> {
    let mut out = Vec::new();
    let cues = c.cm.get_cues();
    let cues = resolve_cue_file_paths(&mut c.cm.afm, &cues);
    out.push(json!({ "type": "cues-updated", "payload": { "cues": cues } }));
    let status = c.cm.get_playback_status();
    if let Some(Value::Object(states)) = status.get("cueStates") {
        for (cue_id, state) in states {
            let s = state.get("status").and_then(Value::as_str).unwrap_or("");
            if !matches!(s, "playing" | "paused" | "cued_next") {
                continue;
            }
            out.push(json!({
                "type": "cue_status",
                "payload": {
                    "cueId": cue_id,
                    "status": s,
                    "currentTime": jsv::or(state.get("currentTime"), json!(0)),
                    "totalTime": jsv::or(state.get("totalTime"), json!(0)),
                }
            }));
        }
    }
    out.push(json!({
        "type": "crossfade-mode-updated",
        "payload": { "enabled": jsv::truthy_opt(status.get("crossfadeMode")) }
    }));
    out.push(json!({
        "type": "master-volume-updated",
        "payload": { "volume": field(&status, "masterVolume") }
    }));
    out.push(json!({
        "type": "config-updated",
        "payload": { "config": Value::Object(c.config.get_config()) }
    }));
    let ws = c.cm.get_current_workspace();
    if jsv::truthy(&ws) {
        out.push(json!({ "type": "workspace-updated", "payload": { "workspace": ws } }));
    }
    out
}

fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.as_object()?.get(key)
}

/// `payload.x` where reading a property of `undefined`/`null` throws in the original.
fn prop(payload: &Value, key: &str) -> Result<Value, ()> {
    if payload.is_null() || js::is_undefined(payload) {
        return Err(());
    }
    Ok(get(payload, key).cloned().unwrap_or_else(js::undefined))
}

fn error_reply(tx: &UnboundedSender<ToClient>, verb: &str) {
    send(
        tx,
        &json!({ "type": "error", "payload": { "error": format!("Failed to {verb}") } }),
    );
}

/// `handleMessage(ws, message)`.
async fn handle_message(sh: &Arc<Shared>, tx: &UnboundedSender<ToClient>, text: &str) {
    let Ok(data) = jsv::parse_str(text) else {
        send(
            tx,
            &json!({ "type": "error", "payload": { "error": "Invalid message format" } }),
        );
        return;
    };
    if data.is_null() {
        // `data.requestId` on null throws: caught as a bad message.
        send(
            tx,
            &json!({ "type": "error", "payload": { "error": "Invalid message format" } }),
        );
        return;
    }
    if get(&data, "requestId").is_some_and(|r| !r.is_null()) {
        handle_invoke(sh, tx, &data).await;
        return;
    }
    let payload = get(&data, "payload").cloned().unwrap_or_else(js::undefined);
    let ty = get(&data, "type").and_then(Value::as_str).unwrap_or("");
    match ty {
        "trigger_cue" => {
            let Ok(cue_id) = prop(&payload, "cueId") else {
                return error_reply(tx, "trigger cue");
            };
            if !jsv::truthy(&cue_id) {
                return;
            }
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| {
                c.cm.trigger_cue(
                    &id,
                    &json!({ "source": "websocket", "clientId": js::undefined() }),
                )
            })
            .await;
            reply_result(tx, "cue_triggered", &cue_id, &r, &[]);
        }
        "toggle_cue" => {
            let Ok(cue_id) = prop(&payload, "cueId") else {
                return error_reply(tx, "toggle cue");
            };
            if !jsv::truthy(&cue_id) {
                return;
            }
            let mut options = Obj::new();
            options.insert(
                "retriggerBehavior".into(),
                field(&payload, "retriggerBehavior"),
            );
            options.insert(
                "fromCompanion".into(),
                jsv::or(get(&payload, "fromCompanion"), json!(false)),
            );
            options.insert("source".into(), json!("websocket"));
            options.insert("clientId".into(), js::undefined());
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| c.cm.toggle_cue(&id, &Value::Object(options))).await;
            reply_result(tx, "cue_toggled", &cue_id, &r, &["status"]);
        }
        "play_cue" => {
            let Ok(cue_id) = prop(&payload, "cueId") else {
                return error_reply(tx, "play cue");
            };
            if !jsv::truthy(&cue_id) {
                return;
            }
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| {
                c.cm.play_cue(
                    &id,
                    &json!({ "source": "websocket", "clientId": js::undefined() }),
                )
            })
            .await;
            reply_result(tx, "cue_played", &cue_id, &r, &[]);
        }
        "stop_cue" => {
            let Ok(cue_id) = prop(&payload, "cueId") else {
                return error_reply(tx, "stop cue");
            };
            if !jsv::truthy(&cue_id) {
                return;
            }
            let fade = jsv::truthy(&field(&payload, "fadeOut"));
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| c.cm.stop_cue(&id, fade)).await;
            reply_result(tx, "cue_stopped", &cue_id, &r, &[]);
        }
        "stop_all_cues" => {
            let behavior = get(&payload, "behavior").cloned();
            let r = op(sh, move |c| {
                let b = behavior.filter(|v| !js::is_undefined(v));
                c.cm.stop_all_cues(b.as_ref())
            })
            .await;
            let mut p = Obj::new();
            p.insert("success".into(), field(&r, "success"));
            p.insert("error".into(), field(&r, "error"));
            send(
                tx,
                &json!({ "type": "all_cues_stopped", "payload": Value::Object(p) }),
            );
        }
        "set_crossfade_mode" => {
            let enabled = jsv::truthy_opt(get(&payload, "enabled"));
            op(sh, move |c| c.cm.set_crossfade_mode(&json!(enabled))).await;
        }
        "playlist_navigate" => {
            let Ok(cue_id) = prop(&payload, "cueId") else {
                return error_reply(tx, "navigate playlist");
            };
            let direction = field(&payload, "direction");
            if !jsv::truthy(&cue_id) || !jsv::truthy(&direction) {
                return;
            }
            let id = jsv::to_js_string(&cue_id);
            let d = direction.clone();
            let r = op(sh, move |c| c.cm.navigate_playlist(&id, &d)).await;
            let mut p = Obj::new();
            p.insert("cueId".into(), cue_id);
            p.insert("direction".into(), direction);
            p.insert("success".into(), field(&r, "success"));
            p.insert("error".into(), field(&r, "error"));
            send(
                tx,
                &json!({ "type": "playlist_navigated", "payload": Value::Object(p) }),
            );
        }
        "playlist_jump" => {
            let cue_id = get(&payload, "cueId")
                .cloned()
                .unwrap_or_else(js::undefined);
            if !jsv::truthy(&cue_id) {
                return;
            }
            let index = field(&payload, "index");
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| c.cm.jump_to_playlist_item(&id, &index)).await;
            send_spread(tx, "playlist_jumped", &cue_id, &r);
        }
        "toggle_pause_cue" => {
            let cue_id = get(&payload, "cueId")
                .cloned()
                .unwrap_or_else(js::undefined);
            if !jsv::truthy(&cue_id) {
                return;
            }
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| c.cm.toggle_pause_cue(&id)).await;
            send_spread(tx, "cue_pause_toggled", &cue_id, &r);
        }
        "set_master_volume" => {
            let volume = jsv::to_number(&field(&payload, "volume"));
            let r = op(sh, move |c| c.cm.set_master_volume(&jsv::num(volume))).await;
            send(tx, &json!({ "type": "master_volume_set", "payload": r }));
        }
        "update_cue" => {
            let Ok(cue_id) = prop(&payload, "cueId") else {
                return error_reply(tx, "update cue");
            };
            let updates = field(&payload, "updates");
            if !jsv::truthy(&cue_id) || !jsv::truthy(&updates) {
                return;
            }
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| c.cm.update_cue(&id, &updates)).await;
            reply_result(tx, "cue_updated", &cue_id, &r, &[]);
        }
        "delete_cue" => {
            let Ok(cue_id) = prop(&payload, "cueId") else {
                return error_reply(tx, "delete cue");
            };
            if !jsv::truthy(&cue_id) {
                return;
            }
            let id = jsv::to_js_string(&cue_id);
            let r = op(sh, move |c| c.cm.delete_cue(&id)).await;
            reply_result(tx, "cue_deleted", &cue_id, &r, &[]);
        }
        "create_cue" => {
            if !jsv::truthy(&payload) {
                return;
            }
            let r = op(sh, move |c| c.cm.create_cue(&payload)).await;
            let mut p = Obj::new();
            p.insert("success".into(), field(&r, "success"));
            p.insert("cue".into(), field(&r, "cue"));
            p.insert("error".into(), field(&r, "error"));
            send(
                tx,
                &json!({ "type": "cue_created", "payload": Value::Object(p) }),
            );
        }
        "ping" => send(tx, &json!({ "type": "pong" })),
        "playback-time-update" if jsv::truthy(&payload) => {
            sh.hub
                .send_all(&json!({ "type": "playback-time-update", "payload": payload }));
        }
        _ => {}
    }
}

/// `{ type, payload: { cueId, success, [extra...], error } }`.
fn reply_result(
    tx: &UnboundedSender<ToClient>,
    ty: &str,
    cue_id: &Value,
    r: &Value,
    extra: &[&str],
) {
    if let Some(e) = r.get("$error") {
        // The handler's catch.
        let _ = e;
        let verb = match ty {
            "cue_triggered" => "trigger cue",
            "cue_toggled" => "toggle cue",
            "cue_played" => "play cue",
            "cue_stopped" => "stop cue",
            "cue_updated" => "update cue",
            "cue_deleted" => "delete cue",
            _ => "handle message",
        };
        return error_reply(tx, verb);
    }
    let mut p = Obj::new();
    p.insert("cueId".into(), cue_id.clone());
    p.insert("success".into(), field(r, "success"));
    for k in extra {
        p.insert((*k).into(), field(r, k));
    }
    p.insert("error".into(), field(r, "error"));
    send(tx, &json!({ "type": ty, "payload": Value::Object(p) }));
}

/// `{ type, payload: { cueId, ...result } }`.
fn send_spread(tx: &UnboundedSender<ToClient>, ty: &str, cue_id: &Value, r: &Value) {
    let mut p = Obj::new();
    p.insert("cueId".into(), cue_id.clone());
    jsv::spread(&mut p, r);
    send(tx, &json!({ "type": ty, "payload": Value::Object(p) }));
}
