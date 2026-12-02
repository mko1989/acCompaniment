//! JavaScript semantics the engine needs: numbers as JSON writes them, `===`, `??`, and
//! reading cue fields.

use serde_json::{Value, json};

use crate::core::jsv::{self, Obj};
use crate::js;

/// A JS number as `JSON.stringify` writes it: NaN and infinities are `null`.
pub fn num(f: f64) -> Value {
    if !f.is_finite() {
        Value::Null
    } else if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
        Value::from(f as i64)
    } else {
        Value::from(f)
    }
}

pub(super) fn opt_num(f: Option<f64>) -> Value {
    f.map_or_else(js::undefined, num)
}

/// `Math.max` / `Math.min` (NaN wins).
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `a === b` for JSON values (`None` is `undefined`).
pub(crate) fn strict_eq(a: Option<&Value>, b: Option<&Value>) -> bool {
    let a = a.filter(|v| !js::is_undefined(v));
    let b = b.filter(|v| !js::is_undefined(v));
    match (a, b) {
        (None, None) => true,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        (Some(Value::Object(_)), _) | (_, Some(Value::Object(_))) => false,
        (Some(Value::Array(_)), _) | (_, Some(Value::Array(_))) => false,
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// `x ?? y`.
pub(super) fn nullish(x: Option<&Value>, y: Value) -> Value {
    match x {
        Some(v) if !v.is_null() && !js::is_undefined(v) => v.clone(),
        _ => y,
    }
}

pub(super) fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key).filter(|v| !js::is_undefined(v))
}

/// A JS number from a value used as one (`Number(x)` for what reaches arithmetic).
pub(super) fn number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(v) if js::is_undefined(v) => f64::NAN,
        Some(v) => jsv::to_number(v),
    }
}

/// `x || 0` as a number.
pub(super) fn num_or0(v: Option<&Value>) -> Value {
    jsv::or(v, json!(0))
}

/// `array[index]` for a JS array value and an index value.
pub(super) fn at<'a>(array: Option<&'a Value>, index: &Value) -> Option<&'a Value> {
    let items = array?.as_array()?;
    let i = index.as_f64()?;
    if i >= 0.0 && i.fract() == 0.0 {
        items.get(i as usize).filter(|v| !js::is_undefined(v))
    } else {
        None
    }
}

pub(super) fn items_len(cue: &Value) -> usize {
    get(cue, "playlistItems")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

pub(super) fn is_playlist(cue: &Value) -> bool {
    get(cue, "type").and_then(Value::as_str) == Some("playlist")
}

/// JS `String.prototype.trim`.
pub(super) fn js_trim(s: &str) -> String {
    let ws = |c: char| {
        matches!(c as u32, 0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029
            | 0x202f | 0x205f | 0x3000 | 0xfeff)
    };
    s.trim_matches(ws).to_string()
}

/// `s.slice(0, n)` in UTF-16 code units.
pub(super) fn slice_units(s: &str, n: usize) -> Value {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() <= n {
        return json!(s);
    }
    js::utf16_string(&units[..n])
}

pub(super) fn order_vec(order: Option<&Value>) -> Option<Vec<f64>> {
    order?.as_array()?.iter().map(js::as_number).collect()
}

pub(super) fn order_value(order: &[Option<f64>]) -> Value {
    Value::Array(
        order
            .iter()
            .map(|x| x.map_or_else(js::undefined, num))
            .collect(),
    )
}

pub(super) fn obj(v: Value) -> Obj {
    match v {
        Value::Object(o) => o,
        _ => Obj::new(),
    }
}

pub(super) fn success(v: &Value) -> bool {
    jsv::truthy_opt(v.get("success"))
}
