//! `validateCue` and the rules `updateCue` applies when a cue changes.

use super::{normalize_aliases, null_prop_error, output_patch, props};
use crate::core::jsv::{self, Obj};
use serde_json::{Value, json};

/// The fields `validate_cue` checks the type of.
const TYPED_FIELDS: [&str; 10] = [
    "volume",
    "fadeInTime",
    "fadeOutTime",
    "loop",
    "trimStartTime",
    "trimEndTime",
    "isDuckingTrigger",
    "enableDucking",
    "duckingLevel",
    "outputPatch",
];

/// `validateCue(cue)`: the cue with every field it must have. A field it has keeps its value, except
/// that a field with a type (a number, a flag, the output patch) gets its default when its value
/// isn't one (WO-069; the original spread the cue last, letting `volume: "loud"` through).
pub fn validate_cue(cue: &Value) -> Result<Value, String> {
    let cue = normalize_aliases(cue);
    if cue.is_null() {
        return Err(null_prop_error("id"));
    }
    let c = props(&cue);
    let now = jsv::iso_now();
    let num_or = |k: &str, d: Value| match c.get(k) {
        Some(v @ Value::Number(_)) => v.clone(),
        _ => d,
    };
    let bool_of = |k: &str| json!(jsv::truthy_opt(c.get(k)));
    let mut v = Obj::new();
    v.insert("id".into(), jsv::or(c.get("id"), json!(jsv::random_uuid())));
    v.insert("name".into(), jsv::or(c.get("name"), json!("Unnamed Cue")));
    v.insert("type".into(), jsv::or(c.get("type"), json!("single_file")));
    v.insert("status".into(), jsv::or(c.get("status"), json!("stopped")));
    v.insert(
        "currentTime".into(),
        jsv::or(c.get("currentTime"), json!(0)),
    );
    v.insert("totalTime".into(), jsv::or(c.get("totalTime"), json!(0)));
    v.insert("volume".into(), num_or("volume", json!(1)));
    v.insert("fadeInTime".into(), num_or("fadeInTime", json!(0)));
    v.insert("fadeOutTime".into(), num_or("fadeOutTime", json!(0)));
    v.insert("loop".into(), bool_of("loop"));
    v.insert(
        "retriggerBehavior".into(),
        jsv::or(c.get("retriggerBehavior"), json!("restart")),
    );
    v.insert("trimStartTime".into(), num_or("trimStartTime", json!(0)));
    v.insert("trimEndTime".into(), num_or("trimEndTime", Value::Null));
    v.insert("isDuckingTrigger".into(), bool_of("isDuckingTrigger"));
    v.insert("enableDucking".into(), bool_of("enableDucking"));
    v.insert("duckingLevel".into(), num_or("duckingLevel", json!(80)));
    v.insert("outputPatch".into(), output_patch(c.get("outputPatch")));
    v.insert("createdAt".into(), jsv::or(c.get("createdAt"), json!(now)));
    v.insert("updatedAt".into(), jsv::or(c.get("updatedAt"), json!(now)));
    let checked: Vec<(&str, Value)> = TYPED_FIELDS
        .iter()
        .map(|k| (*k, v.get(*k).cloned().unwrap_or(Value::Null)))
        .collect();
    jsv::spread(&mut v, &cue);
    // Back over what the spread copied (the same keys, so the order stays).
    for (k, value) in checked {
        v.insert(k.into(), value);
    }
    match v.get("type").and_then(Value::as_str) {
        Some("single_file") => {
            let fp = jsv::or(v.get("filePath"), json!(""));
            v.insert("filePath".into(), fp);
            let rp = jsv::or(v.get("relativePath"), json!(""));
            v.insert("relativePath".into(), rp);
            let kd = match v.get("knownDuration") {
                Some(n @ Value::Number(_)) => n.clone(),
                _ => json!(0),
            };
            v.insert("knownDuration".into(), kd);
        }
        Some("playlist") => {
            let items = match v.get("playlistItems") {
                Some(a @ Value::Array(_)) => a.clone(),
                _ => json!([]),
            };
            v.insert("playlistItems".into(), items);
            let idx = match v.get("currentPlaylistIndex") {
                Some(n @ Value::Number(_)) => n.clone(),
                _ => json!(0),
            };
            v.insert("currentPlaylistIndex".into(), idx);
            keep_playlist_index_in_range(&mut v);
            let sh = json!(jsv::truthy_opt(v.get("shufflePlaylist")));
            v.insert("shufflePlaylist".into(), sh);
            let ro = json!(jsv::truthy_opt(v.get("repeatOnePlaylistItem")));
            v.insert("repeatOnePlaylistItem".into(), ro);
            let pm = jsv::or(v.get("playlistPlayMode"), json!("continue"));
            v.insert("playlistPlayMode".into(), pm);
        }
        _ => {}
    }
    Ok(Value::Object(v))
}

/// `keepPlaylistIndexInRange(cue)` (WO-022): an index outside the items starts over at 0.
pub(super) fn keep_playlist_index_in_range(cue: &mut Obj) {
    if cue.get("type").and_then(Value::as_str) != Some("playlist") {
        return;
    }
    let Some(Value::Array(items)) = cue.get("playlistItems") else {
        return;
    };
    let len = items.len() as f64;
    if let Some(i) = cue.get("currentPlaylistIndex").and_then(Value::as_f64)
        && (i < 0.0 || i >= len)
    {
        cue.insert("currentPlaylistIndex".into(), json!(0));
    }
}

/// `keepOwnFileWhenBecomingPlaylist(previous, cue)`.
pub(super) fn keep_own_file_when_becoming_playlist(previous: &Obj, cue: Obj) -> Obj {
    let ty = |o: &Obj| o.get("type").and_then(Value::as_str).map(str::to_string);
    if ty(&cue).as_deref() != Some("playlist")
        || ty(previous).as_deref() == Some("playlist")
        || !jsv::truthy_opt(previous.get("audioFileId"))
    {
        return cue;
    }
    let items: Vec<Value> = match cue.get("playlistItems") {
        Some(Value::Array(a)) => a.clone(),
        _ => Vec::new(),
    };
    let own_id = previous.get("audioFileId");
    if items
        .iter()
        .any(|i| jsv::truthy(i) && i.get("audioFileId") == own_id)
    {
        return cue;
    }
    let mut own = Obj::new();
    own.insert("id".into(), json!(jsv::random_uuid()));
    for (k, from) in [
        ("name", "name"),
        ("path", "relativePath"),
        ("relativePath", "relativePath"),
        ("audioFileId", "audioFileId"),
    ] {
        if let Some(v) = previous.get(from) {
            own.insert(k.into(), v.clone());
        }
    }
    own.insert("volume".into(), json!(1));
    own.insert("fadeInTime".into(), json!(0));
    own.insert("fadeOutTime".into(), json!(0));
    own.insert(
        "trimStartTime".into(),
        jsv::or(previous.get("trimStartTime"), json!(0)),
    );
    own.insert(
        "trimEndTime".into(),
        jsv::or(previous.get("trimEndTime"), json!(0)),
    );
    own.insert(
        "knownDuration".into(),
        jsv::or(previous.get("knownDuration"), json!(0)),
    );
    let mut out = cue;
    let mut list = vec![Value::Object(own)];
    list.extend(items);
    out.insert("playlistItems".into(), Value::Array(list));
    out
}

/// `moveTrimOnTypeChange(previous, cue, updates)` (WO-003).
pub(super) fn move_trim_on_type_change(
    previous: &Obj,
    cue: Obj,
    updates: &Value,
) -> Result<Obj, String> {
    let ty = |o: &Obj| o.get("type").and_then(Value::as_str).map(str::to_string);
    let is_pl = ty(&cue).as_deref() == Some("playlist");
    let was_pl = ty(previous).as_deref() == Some("playlist");
    if is_pl && !was_pl {
        let mut out = cue;
        out.insert("trimStartTime".into(), json!(0));
        out.insert("trimEndTime".into(), Value::Null);
        return Ok(out);
    }
    if !is_pl && was_pl {
        let has = |k: &str| -> Result<bool, String> {
            match updates {
                Value::Object(o) => Ok(o.contains_key(k)),
                Value::Array(a) => Ok(k.parse::<usize>().is_ok_and(|i| i < a.len())),
                Value::String(_) | Value::Number(_) | Value::Bool(_) => Err(format!(
                    "Cannot use 'in' operator to search for '{k}' in {}",
                    jsv::to_js_string(updates)
                )),
                Value::Null => Err(format!(
                    "Cannot use 'in' operator to search for '{k}' in null"
                )),
            }
        };
        if !has("trimStartTime")? && !has("trimEndTime")? {
            let items: &[Value] = match previous.get("playlistItems") {
                Some(Value::Array(a)) => a,
                _ => &[],
            };
            let cue_file = cue.get("audioFileId");
            if let Some(item) = items
                .iter()
                .find(|i| jsv::truthy(i) && i.get("audioFileId") == cue_file)
            {
                let mut out = cue;
                out.insert(
                    "trimStartTime".into(),
                    jsv::or(item.get("trimStartTime"), json!(0)),
                );
                out.insert(
                    "trimEndTime".into(),
                    jsv::or(item.get("trimEndTime"), Value::Null),
                );
                return Ok(out);
            }
        }
    }
    Ok(cue)
}
