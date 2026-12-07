//! `$name` substitution: named values (`let`), definition arguments, `each` items (`$1`)
//! and the copy index (`$#`).
//!
//! A string that is exactly `"$name"` becomes the value itself (any JSON). Inside a longer
//! string, `$name` becomes the value's text. Names that aren't known are left alone, so
//! text like "costs $5" survives; [`leftover`] finds exact `"$name"` strings nobody filled.

use serde_json::{Map, Value};

/// Replace `$name` tokens in every string of `v` (object keys excepted) using `look`.
pub fn apply(v: &Value, look: &dyn Fn(&str) -> Option<Value>) -> Value {
    match v {
        Value::String(s) => string(s, look),
        Value::Array(a) => Value::Array(a.iter().map(|x| apply(x, look)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), apply(x, look))).collect()),
        _ => v.clone(),
    }
}

fn string(s: &str, look: &dyn Fn(&str) -> Option<Value>) -> Value {
    if !s.contains('$') {
        return Value::String(s.to_string());
    }
    if let Some(name) = s.strip_prefix('$') {
        if token_len(name) == name.len() {
            if let Some(v) = look(name) {
                return v;
            }
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let n = token_len(after);
        match (n > 0).then(|| look(&after[..n])).flatten() {
            Some(v) => {
                out.push_str(&text(&v));
                rest = &after[n..];
            }
            None => {
                out.push('$');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Value::String(out)
}

/// Length of the token after a `$`: a name (`[A-Za-z_][A-Za-z0-9_]*`), digits, or `#`.
fn token_len(s: &str) -> usize {
    let b = s.as_bytes();
    match b.first() {
        Some(b'#') => 1,
        Some(c) if c.is_ascii_digit() => b.iter().take_while(|c| c.is_ascii_digit()).count(),
        Some(c) if c.is_ascii_alphabetic() || *c == b'_' => b.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_').count(),
        _ => 0,
    }
}

/// A value as text, for use inside a longer string.
pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

/// The first string that is exactly `"$name"` (a name nothing filled), if any.
pub fn leftover(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let n = s.strip_prefix('$')?;
            let l = token_len(n);
            (l > 0 && l == n.len() && !n.starts_with(|c: char| c.is_ascii_digit() || c == '#')).then(|| s.clone())
        }
        Value::Array(a) => a.iter().find_map(leftover),
        Value::Object(o) => o.values().find_map(leftover),
        _ => None,
    }
}

/// Resolve `let` values that refer to other lets.
pub fn resolve_lets(lets: &Map<String, Value>) -> Map<String, Value> {
    let mut cur = lets.clone();
    for _ in 0..8 {
        let snap = cur.clone();
        let next: Map<String, Value> = snap.iter().map(|(k, v)| (k.clone(), apply(v, &|n| snap.get(n).cloned()))).collect();
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

/// The copy index: `#` in ids and `$#` in every string become `k`.
pub fn index(v: &Value, k: usize) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(key, x)| {
                    let x = match (key.as_str(), x) {
                        ("id", Value::String(s)) => Value::String(s.replace("$#", &k.to_string()).replace('#', &k.to_string())),
                        _ => index(x, k),
                    };
                    (key.clone(), x)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(|x| index(x, k)).collect()),
        Value::String(s) if s.contains("$#") => Value::String(s.replace("$#", &k.to_string())),
        _ => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_and_partial() {
        let look = |n: &str| match n {
            "w" => Some(json!(200)),
            "c" => Some(json!({"keys": [[0, 1]]})),
            "1" => Some(json!("s1")),
            _ => None,
        };
        assert_eq!(apply(&json!("$w"), &look), json!(200));
        assert_eq!(apply(&json!("$c"), &look), json!({"keys": [[0, 1]]}));
        assert_eq!(apply(&json!("w=$w px, @$1."), &look), json!("w=200 px, @s1."));
        assert_eq!(apply(&json!("costs $5 or $x"), &look), json!("costs $5 or $x"));
        assert_eq!(leftover(&json!({"a": ["$nope"]})), Some("$nope".into()));
        assert_eq!(leftover(&json!({"a": "$5"})), None);
    }

    #[test]
    fn copy_index() {
        let v = index(&json!({"id": "w#", "label": "worker $#", "fill": "#2a3142"}), 3);
        assert_eq!(v, json!({"id": "w3", "label": "worker 3", "fill": "#2a3142"}));
    }

    #[test]
    fn lets_see_lets() {
        let l = resolve_lets(json!({"a": "$b", "b": 4, "c": "x$b"}).as_object().unwrap());
        assert_eq!(Value::Object(l), json!({"a": 4, "b": 4, "c": "x4"}));
    }
}
