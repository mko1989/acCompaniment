use super::helpers::slice_units;
use super::test_support::{Sent, TempData, manager};
use super::*;
use crate::js;

#[test]
fn mmss_matches_the_original() {
    assert_eq!(CueManager::format_time_mmss(0.0), "00:00");
    assert_eq!(CueManager::format_time_mmss(9.99), "00:09");
    assert_eq!(CueManager::format_time_mmss(61.5), "01:01");
    assert_eq!(CueManager::format_time_mmss(f64::NAN), "00:00");
    assert_eq!(CueManager::format_time_mmss(-3.0), "00:00");
    assert_eq!(CueManager::format_time_mmss(6000.0), "100:00");
}

#[test]
fn strict_equality_is_javascripts() {
    assert!(strict_eq(Some(&json!(2)), Some(&json!(2.0))));
    assert!(strict_eq(None, Some(&js::undefined())));
    assert!(!strict_eq(Some(&json!(0)), Some(&json!("0"))));
    assert!(!strict_eq(Some(&json!(null)), None));
    assert!(!strict_eq(Some(&json!([1])), Some(&json!([1]))));
}

#[test]
fn js_max_and_min_let_nan_through() {
    assert!(js_max(0.0, f64::NAN).is_nan());
    assert!(js_min(100.0, f64::NAN).is_nan());
    assert_eq!(js_max(0.0, -1.0), 0.0);
}

#[test]
fn numbers_print_as_json_stringify_does() {
    assert_eq!(num(f64::NAN), Value::Null);
    assert_eq!(num(3.0), json!(3));
    assert_eq!(num(0.25), json!(0.25));
}

#[test]
fn slice_keeps_utf16_units() {
    assert_eq!(slice_units("abc", 2), json!("ab"));
    // Cutting an emoji in half leaves a lone surrogate, as `slice` does in JS.
    assert_eq!(slice_units("a😀", 2), js::utf16_string(&[0x61, 0xD83D]));
}

// --- the queued next playlist item (WO-072) ------------------------------------------

fn queue_an_item(cm: &mut CueManager, cue_id: &str) {
    cm.queued_next.insert(
        cue_id.into(),
        Queued {
            token: 1.0,
            decision: Decision {
                action: "next",
                next_index: Some(1.0),
                order: None,
            },
        },
    );
}

#[test]
fn stop_all_forgets_the_queued_next_item() {
    let data = TempData::new();
    let (mut cm, _) = manager(&data);
    queue_an_item(&mut cm, "playlist");
    cm.stop_all(Some(&json!("stop")));
    assert!(cm.queued_next.is_empty());
}

#[test]
fn stop_all_with_a_fade_forgets_the_queued_next_item() {
    let data = TempData::new();
    let (mut cm, _) = manager(&data);
    queue_an_item(&mut cm, "playlist");
    cm.stop_all(Some(&json!("fade_out_and_stop")));
    assert!(cm.queued_next.is_empty());
}

#[test]
fn switching_project_forgets_the_queued_next_item() {
    let data = TempData::new();
    let (mut cm, _) = manager(&data);
    queue_an_item(&mut cm, "playlist");
    assert_eq!(cm.new_project(&json!("Other"))["success"], json!(true));
    assert!(cm.queued_next.is_empty());
}

// --- PUT /api/workspaces/:id on the open project (WO-071) ----------------------------

fn kinds(sent: &Sent) -> Vec<String> {
    sent.lock()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect()
}

#[test]
fn updating_the_open_project_keeps_a_pending_edit() {
    let data = TempData::new();
    let (mut cm, sent) = manager(&data);
    let id = cm.cdm.current_id().unwrap();
    let cue = cm.create_cue(&json!({ "name": "Cue" }))["cue"].clone();
    cm.flush_persist_workspace();
    let cue_id = cue["id"].as_str().unwrap();
    assert_eq!(
        cm.update_cue(cue_id, &json!({ "name": "Edited" }))["success"],
        json!(true)
    );
    sent.lock().unwrap().clear();

    let r = cm
        .update_project_by_id(&id, &json!({ "name": "Renamed" }))
        .unwrap();
    assert_eq!(r["success"], json!(true));
    assert_eq!(r["workspace"]["cues"][0]["name"], json!("Edited"));
    assert_eq!(cm.get_cue(cue_id).unwrap()["name"], json!("Edited"));
    assert_eq!(cm.get_current_workspace()["name"], json!("Renamed"));
    assert_eq!(kinds(&sent), ["workspace"], "only the project changed");
}

#[test]
fn new_cues_for_the_open_project_reset_the_cues_live_state() {
    let data = TempData::new();
    let (mut cm, sent) = manager(&data);
    let id = cm.cdm.current_id().unwrap();
    cm.cue_states.insert("old".into(), Obj::new());
    cm.playing_cues.insert("old".into(), Obj::new());
    cm.shuffle_orders.insert("old".into(), json!([1, 0]));
    queue_an_item(&mut cm, "old");

    let r = cm
        .update_project_by_id(&id, &json!({ "cues": [{ "id": "new", "name": "New" }] }))
        .unwrap();
    assert_eq!(r["success"], json!(true));
    assert!(cm.cue_states.is_empty());
    assert!(cm.playing_cues.is_empty());
    assert!(cm.shuffle_orders.is_empty());
    assert!(cm.queued_next.is_empty());
    assert_eq!(cm.get_cues().len(), 1);
    assert_eq!(kinds(&sent).last().map(String::as_str), Some("cues"));
}

#[test]
fn updating_another_project_leaves_the_open_one_alone() {
    let data = TempData::new();
    let (mut cm, sent) = manager(&data);
    let open = cm.cdm.current_id().unwrap();
    let other = cm
        .cdm
        .create_workspace(None, None, &json!({ "setAsCurrent": false }))
        .unwrap()["id"]
        .clone();
    cm.cue_states.insert("playing".into(), Obj::new());
    sent.lock().unwrap().clear();

    let r = cm
        .update_project_by_id(&other, &json!({ "cues": [], "name": "Other" }))
        .unwrap();
    assert_eq!(r["success"], json!(true));
    assert_eq!(cm.cdm.current_id(), Some(open));
    assert_eq!(cm.cue_states.len(), 1);
    assert!(kinds(&sent).is_empty());
}
