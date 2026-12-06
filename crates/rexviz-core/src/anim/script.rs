//! Scripts: a JSONL file of ops, each with an optional `"at"` time in ms. Used by tests and
//! `rexviz render --script` to replay an agent session deterministically.

use serde_json::Value;

use super::{Animator, Reply};
use crate::scene::Error;

#[derive(Clone, Debug)]
pub struct Script {
    /// (time ms, op), sorted by time; ops without "at" keep their order at time 0.
    ops: Vec<(f64, Value)>,
    next: usize,
}

impl Script {
    /// Ops may span lines; lines starting with `//` are comments.
    pub fn parse(text: &str) -> Result<Script, Error> {
        let body: String = text
            .lines()
            .map(|l| if l.trim_start().starts_with("//") { "" } else { l })
            .collect::<Vec<_>>()
            .join("\n");
        let mut ops = Vec::new();
        for (i, v) in serde_json::Deserializer::from_str(&body).into_iter::<Value>().enumerate() {
            let mut v = v.map_err(|e| Error(format!("op {}: not valid JSON: {e}", i + 1)))?;
            // a bare scene document (no "op", has "nodes") is a scene op
            if let Some(o) = v.as_object_mut() {
                if !o.contains_key("op") && o.contains_key("nodes") {
                    o.insert("op".into(), Value::from("scene"));
                }
            }
            let at = match v.as_object_mut().and_then(|o| o.remove("at")) {
                None => 0.0,
                Some(t) => t.as_f64().filter(|t| *t >= 0.0).ok_or_else(|| Error(format!("op {}: \"at\" must be a time in ms", i + 1)))?,
            };
            ops.push((at, v));
        }
        ops.sort_by(|a, b| a.0.total_cmp(&b.0)); // stable: same-time ops keep file order
        Ok(Script { ops, next: 0 })
    }

    /// Apply every op due by the animator's current time. Errors name the op's time.
    pub fn apply_due(&mut self, a: &mut Animator) -> Result<(), Error> {
        while let Some((at, op)) = self.ops.get(self.next) {
            if *at > a.time_ms() + 1e-6 {
                break;
            }
            if let Reply::Err(e) = a.apply_value(op.clone()) {
                return Err(Error(format!("op at {at} ms ({}): {e}", op.get("op").and_then(Value::as_str).unwrap_or("?"))));
            }
            self.next += 1;
        }
        Ok(())
    }

    /// Run to frame `n` with a fixed step, applying ops as their times come up.
    pub fn run_to_frame(&mut self, a: &mut Animator, n: u32, step_ms: f64) -> Result<(), Error> {
        self.apply_due(a)?;
        for _ in 0..n {
            a.advance(step_ms);
            self.apply_due(a)?;
        }
        Ok(())
    }
}
