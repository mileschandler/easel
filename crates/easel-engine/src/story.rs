//! Sequencing: a story of beats, each a list of steps that run in order, so no step
//! carries an absolute time.
//!
//! A step starts when the one before it ends. `"with": "prev"` starts it with the one
//! before instead, and `"start": "+0.8"` waits that long first. Steps:
//! `set` (patch, or tween with `for`), `add`, `remove`, `travel` (move a node along the
//! route between two nodes), `text`, `focus` (move the camera), `wait`, `each` (repeat
//! steps over a list, `$1` `$2` for the item's parts) and `steps` (a nested sequence).
//! A step with `"op"` is a plain op, run at its turn.

use serde_json::{json, Map, Value};

use crate::{parse_anchor, subst, Engine, CAM, R};

const STORY_KEYS: &[&str] = &["op", "at", "beats", "steps", "text_to", "gap", "move"];
const BEAT_KEYS: &[&str] = &["focus", "text", "steps", "hold"];
const KINDS: &[&str] = &["op", "set", "add", "remove", "travel", "text", "focus", "wait", "each", "steps"];

struct Story {
    out: Vec<(f64, Value)>,
    text_to: Option<String>,
    /// seconds a camera move takes
    move_s: f64,
}

/// Expand a story starting at `t0`; returns its ops and when it ends.
pub fn run(e: &mut Engine, o: &Map<String, Value>, t0: f64) -> R<(Vec<(f64, Value)>, f64)> {
    for k in o.keys() {
        if !STORY_KEYS.contains(&k.as_str()) {
            return Err(format!("story: unknown field \"{k}\"; a story has beats (or steps), text_to, gap, move"));
        }
    }
    let num = |k: &str, d: f64| -> R<f64> {
        match o.get(k) {
            None => Ok(d),
            Some(v) => v.as_f64().filter(|n| *n >= 0.0).ok_or_else(|| format!("story: \"{k}\" must be seconds")),
        }
    };
    let gap = num("gap", 0.8)?;
    let mut s = Story { out: Vec::new(), text_to: o.get("text_to").and_then(Value::as_str).map(str::to_string), move_s: num("move", 1.6)? };
    let beats: Vec<Value> = match (o.get("beats"), o.get("steps")) {
        (Some(Value::Array(b)), None) => b.clone(),
        (None, Some(steps)) => vec![json!({ "steps": steps })],
        _ => return Err("story: give \"beats\" (a list of {focus, text, steps}) or \"steps\"".into()),
    };
    let mut cursor = t0;
    let mut end = t0;
    for (i, b) in beats.iter().enumerate() {
        let be = |m: String| format!("beat {}: {m}", i + 1);
        let b = b.as_object().ok_or_else(|| be("a beat is an object like {\"focus\":..,\"text\":..,\"steps\":[..]}".into()))?;
        for k in b.keys() {
            if !BEAT_KEYS.contains(&k.as_str()) {
                return Err(be(format!("unknown field \"{k}\"; a beat has focus, text, steps, hold")));
            }
        }
        let t = cursor;
        let mut first = t;
        if let Some(f) = b.get("focus") {
            s.focus(e, f, t, s.move_s).map_err(be)?;
            first = t + s.move_s;
        }
        let mut read = 0.0;
        if let Some(text) = b.get("text") {
            s.text(e, text, None, t).map_err(be)?;
            read = 1.5 + subst::text(text).chars().count() as f64 / 18.0;
        }
        let steps_end = match b.get("steps") {
            None => first,
            Some(Value::Array(st)) => s.steps(e, st, first).map_err(be)?,
            Some(_) => return Err(be("\"steps\" must be a list".into())),
        };
        let hold = match b.get("hold") {
            None => 0.0,
            Some(h) => h.as_f64().filter(|h| *h >= 0.0).ok_or_else(|| be("\"hold\" must be seconds".into()))?,
        };
        end = (steps_end + hold).max(t + read).max(first);
        cursor = end + gap;
    }
    Ok((s.out, end))
}

impl Story {
    /// Run steps in order from `t0`; returns when the last one ends.
    fn steps(&mut self, e: &mut Engine, steps: &[Value], t0: f64) -> R<f64> {
        let (mut prev, mut end) = ((t0, t0), t0);
        for (i, st) in steps.iter().enumerate() {
            let se = |m: String| format!("step {}: {m}", i + 1);
            let o = st.as_object().ok_or_else(|| se(format!("a step is an object with one of {}", KINDS.join(", "))))?;
            let base = match o.get("with") {
                None => prev.1,
                Some(Value::String(w)) if w == "prev" => prev.0,
                Some(w) => return Err(se(format!("\"with\" can only be \"prev\" (got {w})"))),
            };
            let delay = match o.get("start") {
                None => 0.0,
                Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
                Some(Value::String(s)) => s.trim_start_matches('+').trim().parse::<f64>().map_err(|_| se(format!("\"start\" is a delay like \"+0.8\" (got \"{s}\")")))?,
                Some(v) => return Err(se(format!("\"start\" is a delay like \"+0.8\" (got {v})"))),
            };
            let t = base + delay.max(0.0);
            let d = self.step(e, o, t).map_err(se)?;
            prev = (t, t + d);
            end = end.max(t + d);
        }
        Ok(end)
    }

    /// One step at time `t`; returns how long it takes.
    fn step(&mut self, e: &mut Engine, o: &Map<String, Value>, t: f64) -> R<f64> {
        let kind = KINDS.iter().find(|k| o.contains_key(**k)).ok_or_else(|| format!("a step needs one of {}", KINDS.join(", ")))?;
        let seconds = |k: &str| -> R<Option<f64>> {
            match o.get(k) {
                None => Ok(None),
                Some(v) => v.as_f64().filter(|n| *n >= 0.0).map(Some).ok_or_else(|| format!("\"{k}\" must be seconds")),
            }
        };
        let rest = |skip: &[&str]| -> Map<String, Value> {
            o.iter().filter(|(k, _)| !skip.contains(&k.as_str()) && !matches!(k.as_str(), "with" | "start")).map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        match *kind {
            "op" => {
                let ops = e.expand(Value::Object(rest(&[])), Some(t))?;
                self.out.extend(ops);
                Ok(0.0)
            }
            "wait" => Ok(seconds("wait")?.ok_or("\"wait\" must be seconds")?),
            "text" => {
                self.text(e, &o["text"], o.get("to").and_then(Value::as_str), t)?;
                Ok(0.0)
            }
            "focus" => {
                let d = seconds("for")?.unwrap_or(self.move_s);
                self.focus(e, &o["focus"], t, d)?;
                Ok(d)
            }
            "remove" => {
                for id in ids(&o["remove"], "remove")? {
                    let ops = e.remove(&id);
                    self.out.extend(ops.into_iter().map(|v| (t, v)));
                }
                Ok(0.0)
            }
            "add" => {
                let Value::Object(mut node) = o["add"].clone() else { return Err("\"add\" must be a node".into()) };
                node.extend(rest(&["add"]));
                let ops = e.add(Value::Object(node))?;
                self.out.extend(ops.into_iter().map(|v| (t, v)));
                Ok(0.0)
            }
            "set" => {
                let targets = ids(&o["set"], "set")?;
                let props = rest(&["set", "for", "ease", "stagger"]);
                if props.is_empty() {
                    return Err("\"set\" needs at least one property to change".into());
                }
                let dur = seconds("for")?;
                let stagger = seconds("stagger")?.unwrap_or(0.0);
                for (k, id) in targets.iter().enumerate() {
                    if !e.known.contains(id) {
                        return Err(format!("set: there is no node \"{id}\""));
                    }
                    let p = subst::apply(&Value::Object(props.clone()), &|n| (n == "#").then(|| json!(k + 1)));
                    let mut op = Map::new();
                    op.insert("op".into(), json!(if dur.is_some() { "animate" } else { "patch" }));
                    op.insert("id".into(), json!(id));
                    op.extend(e.lets_in(&p).as_object().expect("object").clone());
                    if let Some(d) = dur {
                        op.insert("duration".into(), json!(d));
                        op.insert("ease".into(), o.get("ease").cloned().unwrap_or(json!("in-out-sine")));
                    }
                    if op.contains_key("text") && !op.contains_key("chars") {
                        if let Some(c) = e.chars.get(id) {
                            op.insert("chars".into(), c.clone());
                        }
                    }
                    self.out.push((t + stagger * k as f64, Value::Object(op)));
                }
                Ok(dur.unwrap_or(0.0) + stagger * targets.len().saturating_sub(1) as f64)
            }
            "travel" => self.travel(e, o, t),
            "each" => {
                let items = o["each"].as_array().ok_or("\"each\" must be a list (of values, or of lists for $1, $2...)")?;
                let body = match o.get("do") {
                    Some(Value::Array(d)) => d.clone(),
                    _ => return Err("\"each\" needs \"do\": the steps to run for every item".into()),
                };
                let stagger = seconds("stagger")?;
                let mut cur = t;
                let mut end = t;
                for (k, item) in items.iter().enumerate() {
                    let parts: Vec<Value> = match item {
                        Value::Array(a) => a.clone(),
                        v => vec![v.clone()],
                    };
                    let look = |n: &str| n.parse::<usize>().ok().filter(|i| *i >= 1).and_then(|i| parts.get(i - 1).cloned());
                    let steps: Vec<Value> = body.iter().map(|s| subst::apply(s, &look)).collect();
                    let start = match stagger {
                        Some(g) => t + g * k as f64,
                        None => cur,
                    };
                    let done = self.steps(e, &steps, start).map_err(|m| format!("each item {}: {m}", k + 1))?;
                    cur = done;
                    end = end.max(done);
                }
                Ok(end - t)
            }
            "steps" => {
                let st = o["steps"].as_array().ok_or("\"steps\" must be a list")?.clone();
                Ok(self.steps(e, &st, t)? - t)
            }
            _ => unreachable!(),
        }
    }

    /// Move a node along the route between two nodes, once (`for` seconds) or as a stream
    /// (`rate` per second, each taking `for`).
    fn travel(&mut self, e: &mut Engine, o: &Map<String, Value>, t: f64) -> R<f64> {
        for k in o.keys() {
            if !matches!(k.as_str(), "travel" | "along" | "to" | "for" | "rate" | "ease" | "id" | "with" | "start") {
                return Err(format!("travel: unknown field \"{k}\"; use along, to, for, rate, ease, id"));
            }
        }
        let routes = ids(o.get("along").ok_or("travel needs \"along\": \"a>b\" (or a list)")?, "along")?;
        let to = match o.get("to") {
            None => None,
            Some(Value::String(s)) if s.starts_with('@') => {
                let (id, side) = parse_anchor(s)?;
                Some(e.anchor(&id, &side)?)
            }
            Some(v) => return Err(format!("travel \"to\" is \"@id\" or \"@id.side\" (got {v})")),
        };
        let rate = match o.get("rate") {
            None => None,
            Some(r) => Some(r.as_f64().filter(|r| *r > 0.0).ok_or("travel \"rate\" is how many per second (> 0)")?),
        };
        let given = match o.get("for") {
            None => None,
            Some(v) => Some(v.as_f64().filter(|n| *n > 0.0).ok_or("travel \"for\" must be seconds (> 0)")?),
        };
        let ease = o.get("ease").cloned().unwrap_or(json!("in-out-sine"));
        let mut longest: f64 = 0.0;
        for (k, along) in routes.iter().enumerate() {
            let (a, b) = along.split_once('>').ok_or_else(|| format!("travel \"along\" is \"from>to\" (got \"{along}\")"))?;
            let curve = e.route(a, b, to)?;
            let dur = given.unwrap_or_else(|| (curve.length() / 300.0).clamp(0.3, 3.0));
            longest = longest.max(dur);
            let gid = match o.get("id").and_then(Value::as_str) {
                Some(id) if routes.len() == 1 => id.to_string(),
                Some(id) => format!("{id}{}", k + 1),
                None => e.next_id("_t"),
            };
            let kids = e.group_kids(std::slice::from_ref(&o["travel"]))?;
            let mut g = Map::new();
            g.insert("op".into(), json!("add"));
            g.insert("id".into(), json!(gid));
            g.insert("type".into(), json!("group"));
            g.insert("children".into(), Value::Array(kids));
            match rate {
                Some(r) => {
                    g.insert("spawn".into(), json!({"rate": r, "life": dur}));
                    g.insert("follow".into(), json!({"path": curve.d(), "progress": format!("=min(life/{dur}, 1)")}));
                }
                None => {
                    g.insert("end".into(), json!(dur));
                    g.insert("follow".into(), json!({"path": curve.d(), "duration": dur, "ease": ease}));
                }
            }
            if e.camera.is_some() {
                g.insert("parent".into(), json!(CAM));
            }
            e.known.insert(gid.clone());
            self.out.push((t, Value::Object(g)));
            if rate.is_none() {
                self.out.push((t + dur + 0.05, json!({"op": "remove", "id": gid})));
            }
        }
        Ok(if rate.is_some() { 0.0 } else { longest })
    }

    fn text(&mut self, e: &Engine, text: &Value, to: Option<&str>, t: f64) -> R<()> {
        let id = to.map(str::to_string).or_else(|| self.text_to.clone()).ok_or("\"text\" needs somewhere to go: \"text_to\" on the story (a text node's id), or \"to\" on the step")?;
        let mut op = Map::new();
        op.insert("op".into(), json!("patch"));
        op.insert("id".into(), json!(id));
        op.insert("text".into(), e.lets_in(text));
        if let Some(c) = e.chars.get(&id) {
            op.insert("chars".into(), c.clone());
        }
        self.out.push((t, Value::Object(op)));
        Ok(())
    }

    fn focus(&mut self, e: &Engine, ids: &Value, t: f64, dur: f64) -> R<()> {
        if e.camera.is_none() {
            return Err("focus moves the camera: give the scene a \"view\" ([width, height] of the screen; \"canvas\" is then the world)".into());
        }
        let (x, y, s) = e.fit(e.focus_rect(ids)?);
        self.out.push((t, json!({"op": "animate", "id": CAM, "x": x, "y": y, "scale": s, "duration": dur.max(0.01), "ease": "in-out-cubic"})));
        Ok(())
    }
}

/// An id or a list of ids.
fn ids(v: &Value, what: &str) -> R<Vec<String>> {
    match v {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(a) => a.iter().map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("\"{what}\" takes an id or a list of ids"))).collect(),
        _ => Err(format!("\"{what}\" takes an id or a list of ids")),
    }
}
