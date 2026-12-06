//! Property values as written in JSON, turned into animated gfx values.
//!
//! Any animatable property may be:
//! * a constant: `100`, `"accent"`, `"M0 0 L10 10"`;
//! * a formula string starting with `=`: `"=100 + 40*sin(t*tau)"` (numbers only; text
//!   uses `{...}` holes: `"=done {round(life*10)}%"`);
//! * keyframes: `{"keys":[[0, 0], [0.5, 100, "out-cubic"]], "repeat":"forever",
//!   "alternate":true, "delay":0.2}` — times in seconds from when the node appears (or from
//!   now, in `patch`/`animate`), the optional third item eases into that key.

use easel_gfx::{pt, stop, Anim, Color, Ctx, Ease, Expr, Keyframes, Lerp, Paint, Path, Rect};
use serde_json::{Map, Value};

use crate::theme;

/// Variables available in property formulas, in evaluation order.
pub const VARS: [&str; 4] = ["t", "life", "i", "n"];

fn vals(cx: &Ctx) -> [f64; 4] {
    [cx.t, cx.life, cx.i as f64, cx.n as f64]
}

/// The example shown in errors about animatable numbers.
const NUM_FORMS: &str = "a number, a formula like \"=100+20*sin(t)\", or keyframes like {\"keys\":[[0,0],[1,100]]}";

/// Seconds as a non-negative number.
pub fn seconds(v: &Value, what: &str) -> Result<f64, String> {
    v.as_f64().filter(|s| s.is_finite() && *s >= 0.0).ok_or_else(|| format!("\"{what}\" must be a time in seconds (a number >= 0)"))
}

/// A finite number.
pub fn number(v: &Value, what: &str) -> Result<f32, String> {
    v.as_f64().filter(|n| n.is_finite()).map(|n| n as f32).ok_or_else(|| format!("\"{what}\" must be a number"))
}

/// A formula over [`VARS`] (the leading `=` already removed).
pub fn formula(src: &str, what: &str) -> Result<Expr, String> {
    Expr::parse(src, &VARS).map_err(|e| format!("\"{what}\": {e}"))
}

/// An animatable number.
pub fn num(v: &Value, what: &str) -> Result<Anim<f32>, String> {
    match v {
        Value::Number(_) => Ok(Anim::Const(number(v, what)?)),
        Value::String(s) if s.trim_start().starts_with('=') => {
            let e = formula(&s.trim_start()[1..], what)?;
            if e.is_const() {
                return Ok(Anim::Const(e.eval(&[]) as f32));
            }
            Ok(Anim::func(move |cx: &Ctx| {
                let v = e.eval(&vals(cx)) as f32;
                if v.is_finite() {
                    v
                } else {
                    0.0
                }
            }))
        }
        Value::Object(o) if o.contains_key("keys") => keys(o, what, |v, w| number(v, w)).map(Anim::Keys),
        _ => Err(format!("\"{what}\" must be {NUM_FORMS}")),
    }
}

/// Parse a keyframe object with values read by `value`.
pub fn keys<T: Lerp>(o: &Map<String, Value>, what: &str, value: impl Fn(&Value, &str) -> Result<T, String>) -> Result<Keyframes<T>, String> {
    for k in o.keys() {
        if !matches!(k.as_str(), "keys" | "repeat" | "alternate" | "delay" | "ease") {
            return Err(format!("\"{what}\": unknown keyframe option \"{k}\"; use keys, repeat, alternate, delay, ease"));
        }
    }
    let default_ease = match o.get("ease") {
        Some(Value::String(s)) => Ease::parse(s).map_err(|e| format!("\"{what}\": {e}"))?,
        Some(_) => return Err(format!("\"{what}\": \"ease\" must be a name like \"out-cubic\"")),
        None => Ease::Linear,
    };
    let list = o.get("keys").and_then(Value::as_array).filter(|l| !l.is_empty());
    let Some(list) = list else {
        return Err(format!("\"{what}\": \"keys\" must be a non-empty list like [[0, 0], [1, 100]]"));
    };
    let mut track: Option<Keyframes<T>> = None;
    let mut last_at = f64::NEG_INFINITY;
    for (i, k) in list.iter().enumerate() {
        let at = |s: &str| format!("\"{what}\" key {i}: {s}");
        let (time, val, ease) = match k {
            Value::Array(a) if a.len() == 2 || a.len() == 3 => (&a[0], &a[1], a.get(2)),
            Value::Object(m) => match (m.get("at"), m.get("value")) {
                (Some(t), Some(v)) => (t, v, m.get("ease")),
                _ => return Err(at("an object key needs \"at\" and \"value\"")),
            },
            _ => return Err(at("write a key as [time, value] or [time, value, \"ease\"]")),
        };
        let time = seconds(time, "time").map_err(|e| at(&e))?;
        if time < last_at {
            return Err(at("keys must be in time order"));
        }
        last_at = time;
        let val = value(val, what).map_err(|e| at(&e))?;
        let ease = match ease {
            None => default_ease,
            Some(Value::String(s)) => Ease::parse(s).map_err(|e| at(&e))?,
            Some(_) => return Err(at("the easing must be a name like \"out-cubic\"")),
        };
        track = Some(match track {
            None => {
                let mut kf = Keyframes::new(val);
                kf.keys[0].at = time;
                kf
            }
            Some(kf) => kf.key(time, val, ease),
        });
    }
    let mut kf = track.expect("non-empty");
    if let Some(r) = o.get("repeat") {
        kf.repeat.times = match r {
            Value::String(s) if s == "forever" => None,
            Value::Number(_) => Some(r.as_f64().filter(|n| *n > 0.0).ok_or_else(|| format!("\"{what}\": \"repeat\" must be a positive number or \"forever\""))?),
            _ => return Err(format!("\"{what}\": \"repeat\" must be a positive number or \"forever\"")),
        };
    }
    if let Some(a) = o.get("alternate") {
        kf.repeat.alternate = a.as_bool().ok_or_else(|| format!("\"{what}\": \"alternate\" must be true or false"))?;
    }
    if let Some(d) = o.get("delay") {
        kf.delay = d.as_f64().filter(|d| d.is_finite()).ok_or_else(|| format!("\"{what}\": \"delay\" must be a number of seconds"))?;
    }
    // keys are relative to their first time; the first time acts as extra delay
    let first = kf.keys[0].at;
    if first != 0.0 {
        for k in &mut kf.keys {
            k.at -= first;
        }
        kf.delay += first;
    }
    Ok(kf)
}

/// A paint as written: `Ok(None)` means `none`. Gradient coordinates are fractions of
/// `bbox` (the node's own box in local units): `{"linear":[0,0,1,0],"stops":["accent","bad"]}`
/// runs left to right, `{"radial":[0.5,0.5,0.5],"stops":[...]}` fills the box from its centre.
pub fn paint(v: &Value, what: &str, bbox: Rect) -> Result<Option<Anim<Paint>>, String> {
    match v {
        Value::String(s) => Ok(theme::color(s).map_err(|e| format!("\"{what}\": {e}"))?.map(|c| Anim::Const(Paint::Solid(c)))),
        Value::Object(o) if o.contains_key("keys") => {
            keys(o, what, |v, w| solid_paint(v, w, bbox)).map(|k| Some(Anim::Keys(k)))
        }
        Value::Object(_) => Ok(Some(Anim::Const(solid_paint(v, what, bbox)?))),
        _ => Err(format!(
            "\"{what}\" must be a colour (\"#4f9dff\", \"accent\", \"none\"), a gradient like {{\"linear\":[0,0,1,0],\"stops\":[\"accent\",\"bad\"]}}, or keyframes of those"
        )),
    }
}

/// A paint that is not `none`: a colour or a gradient.
fn solid_paint(v: &Value, what: &str, b: Rect) -> Result<Paint, String> {
    let o = match v {
        Value::String(s) => return theme::solid(s).map(Paint::Solid),
        Value::Object(o) => o,
        _ => return Err(format!("\"{what}\": expected a colour or a gradient")),
    };
    if let Some(kind) = o.get("pattern") {
        for k in o.keys() {
            if !matches!(k.as_str(), "pattern" | "colors" | "size") {
                return Err(format!("\"{what}\": unknown pattern field \"{k}\"; use pattern, colors, size"));
            }
        }
        let names = || easel_gfx::PatternKind::ALL.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
        let kind = kind
            .as_str()
            .and_then(|k| easel_gfx::PatternKind::ALL.iter().find(|(n, _)| *n == k).map(|(_, p)| *p))
            .ok_or_else(|| format!("\"{what}\": \"pattern\" must be one of {}", names()))?;
        let (back, ink) = match o.get("colors") {
            None => (theme::token("surface"), theme::token("muted")),
            Some(Value::Array(a)) if a.len() == 2 => {
                let c = |v: &Value| v.as_str().ok_or_else(|| format!("\"{what}\": pattern colours must be strings")).and_then(|s| theme::solid(s).map_err(|e| format!("\"{what}\": {e}")));
                (c(&a[0])?, c(&a[1])?)
            }
            Some(_) => return Err(format!("\"{what}\": pattern \"colors\" must be [background, ink]")),
        };
        let size = match o.get("size") {
            None => 8.0,
            Some(v) => v.as_f64().filter(|s| *s > 0.0).ok_or_else(|| format!("\"{what}\": pattern \"size\" must be a positive number"))? as f32,
        };
        return Ok(Paint::Pattern { kind, back, ink, size });
    }
    for k in o.keys() {
        if !matches!(k.as_str(), "linear" | "radial" | "stops") {
            return Err(format!("\"{what}\": unknown gradient field \"{k}\"; use linear or radial, and stops (or pattern)"));
        }
    }
    let stops = match o.get("stops").and_then(Value::as_array) {
        Some(s) if !s.is_empty() => s,
        _ => return Err(format!("\"{what}\": a gradient needs \"stops\": a list of colours or [offset, colour] pairs")),
    };
    let n = stops.len();
    let mut parsed = Vec::with_capacity(n);
    for (i, s) in stops.iter().enumerate() {
        let even = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
        let (off, c) = match s {
            Value::String(c) => (even, c.as_str()),
            Value::Array(a) => match (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_str)) {
                (Some(o), Some(c)) if a.len() == 2 => (o as f32, c),
                _ => return Err(format!("\"{what}\": stop {i} must be a colour or [offset, colour]")),
            },
            _ => return Err(format!("\"{what}\": stop {i} must be a colour or [offset, colour]")),
        };
        parsed.push(stop(off.clamp(0.0, 1.0), theme::solid(c).map_err(|e| format!("\"{what}\": {e}"))?));
    }
    let at = |fx: f32, fy: f32| pt(b.x + fx * b.w, b.y + fy * b.h);
    let coords = |k: &str, len: usize| -> Result<Option<Vec<f32>>, String> {
        match o.get(k) {
            None => Ok(None),
            Some(Value::Array(a)) if a.len() == len && a.iter().all(Value::is_number) => {
                Ok(Some(a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()))
            }
            Some(_) => Err(format!("\"{what}\": \"{k}\" must be {len} numbers")),
        }
    };
    match (coords("linear", 4)?, coords("radial", 3)?) {
        (Some(l), None) => Ok(Paint::Linear { start: at(l[0], l[1]), end: at(l[2], l[3]), stops: parsed }),
        (None, Some(r)) => Ok(Paint::Radial { center: at(r[0], r[1]), radius: r[2] * b.w.max(b.h), stops: parsed }),
        (None, None) => Err(format!("\"{what}\": a gradient needs \"linear\":[x1,y1,x2,y2] or \"radial\":[cx,cy,r] (fractions of the node's box)")),
        (Some(_), Some(_)) => Err(format!("\"{what}\": give \"linear\" or \"radial\", not both")),
    }
}

/// Animatable text: a string, `"=..."` with `{formula}` holes, or keyframes of strings.
pub fn text(v: &Value, what: &str) -> Result<Anim<String>, String> {
    match v {
        Value::String(s) if s.starts_with('=') => {
            let parts = template(&s[1..], what)?;
            Ok(Anim::func(move |cx: &Ctx| {
                let v = vals(cx);
                parts
                    .iter()
                    .map(|p| match p {
                        Part::Lit(s) => s.clone(),
                        Part::Expr(e) => fmt_num(e.eval(&v)),
                    })
                    .collect()
            }))
        }
        Value::String(s) => Ok(Anim::Const(s.clone())),
        Value::Number(n) => Ok(Anim::Const(n.to_string())),
        Value::Object(o) if o.contains_key("keys") => keys(o, what, |v, w| match v {
            Value::String(s) => Ok(s.clone()),
            Value::Number(n) => Ok(n.to_string()),
            _ => Err(format!("\"{w}\" keys must be strings")),
        })
        .map(Anim::Keys),
        _ => Err(format!("\"{what}\" must be a string, \"=text with {{formula}} holes\", or keyframes of strings")),
    }
}

enum Part {
    Lit(String),
    Expr(Expr),
}

fn template(s: &str, what: &str) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('{') {
        if open > 0 {
            parts.push(Part::Lit(rest[..open].to_string()));
        }
        let close = rest[open..].find('}').ok_or_else(|| format!("\"{what}\": a \"{{\" has no closing \"}}\""))? + open;
        parts.push(Part::Expr(formula(&rest[open + 1..close], what)?));
        rest = &rest[close + 1..];
    }
    if !rest.is_empty() {
        parts.push(Part::Lit(rest.to_string()));
    }
    Ok(parts)
}

/// Numbers in text: whole numbers without a decimal point, others to 2 places.
pub fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "?".into();
    }
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// An animatable path: SVG path data, or keyframes of path data (they morph).
pub fn path(v: &Value, what: &str) -> Result<Anim<Path>, String> {
    match v {
        Value::String(d) => Path::from_svg(d).map(Anim::Const).map_err(|e| format!("\"{what}\": {e}")),
        Value::Object(o) if o.contains_key("keys") => keys(o, what, |v, w| match v {
            Value::String(d) => Path::from_svg(d).map_err(|e| format!("\"{w}\": {e}")),
            _ => Err(format!("\"{w}\" keys must be path data strings")),
        })
        .map(Anim::Keys),
        _ => Err(format!("\"{what}\" must be SVG path data like \"M 0 0 L 100 0\", or keyframes of path data")),
    }
}

/// Combine two animated numbers.
pub fn map2(a: &Anim<f32>, b: &Anim<f32>, f: impl Fn(f32, f32) -> f32 + Send + Sync + 'static) -> Anim<f32> {
    match (a, b) {
        (Anim::Const(x), Anim::Const(y)) => Anim::Const(f(*x, *y)),
        _ => {
            let (a, b) = (a.clone(), b.clone());
            Anim::func(move |cx: &Ctx| f(a.sample(cx), b.sample(cx)))
        }
    }
}

/// A constant colour for contrast decisions, if the paint is a plain colour.
pub fn const_color(p: &Option<Anim<Paint>>) -> Option<Color> {
    match p {
        Some(Anim::Const(Paint::Solid(c))) => Some(*c),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(a: &Anim<f32>, t: f64) -> f32 {
        a.sample(&Ctx { t, life: t, ..Default::default() })
    }

    #[test]
    fn numbers_formulas_and_keys() {
        assert_eq!(at(&num(&json!(5), "x").unwrap(), 9.0), 5.0);
        assert_eq!(at(&num(&json!("=10 + t*2"), "x").unwrap(), 3.0), 16.0);
        assert!(num(&json!("=2*3"), "x").unwrap().is_const());
        let k = num(&json!({"keys":[[1, 0], [2, 10, "linear"]], "repeat":"forever"}), "x").unwrap();
        assert_eq!(at(&k, 0.5), 0.0);
        assert_eq!(at(&k, 1.5), 5.0);
        assert_eq!(at(&k, 2.5), 5.0);
        let e = num(&json!("=t +"), "x").unwrap_err();
        assert!(e.starts_with("\"x\": formula ends too soon"), "{e}");
        let e = num(&json!({"keys":[[1, 0], [0, 1]]}), "x").unwrap_err();
        assert!(e.contains("key 1: keys must be in time order"), "{e}");
        assert!(num(&json!(true), "x").unwrap_err().contains("formula like"));
    }

    #[test]
    fn paints_and_text() {
        let b = Rect::new(0.0, 0.0, 100.0, 50.0);
        assert!(paint(&json!("none"), "fill", b).unwrap().is_none());
        let g = paint(&json!({"linear":[0,0,1,0],"stops":["black","white"]}), "fill", b).unwrap().unwrap();
        let Anim::Const(Paint::Linear { end, .. }) = g else { panic!() };
        assert_eq!(end, pt(100.0, 0.0));
        assert!(paint(&json!({"linear":[0,0,1],"stops":["black"]}), "fill", b).unwrap_err().contains("4 numbers"));
        let k = paint(&json!({"keys":[[0,"black"],[1,"white"]]}), "fill", b).unwrap().unwrap();
        assert_eq!(k.sample(&Ctx::at(1.0)), Paint::Solid(Color::WHITE));
        let t = text(&json!("=done {round(t*100)}% ({t})"), "text").unwrap();
        assert_eq!(t.sample(&Ctx::at(0.25)), "done 25% (0.25)");
    }
}
