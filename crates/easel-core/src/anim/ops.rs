//! The scene protocol: one JSON op per line, one JSON reply per op.
//!
//! `{"op":"scene",...}`, `add`, `patch`, `remove`, `edge`, `emit`, `behave`, `summary`, `snapshot`.
//! Replies are `{"ok":true}` or `{"ok":false,"error":"..."}` so agents can correct themselves.
//! A failed op changes nothing.

use serde_json::{json, Map, Value};

use super::spec::{EmitSpec, Params, Then, MAX_PARTICLES};
use super::{Animator, Particle};
use crate::geometry::edge_endpoints;
use crate::scene::{Behavior, NodeSpec, Scene, Target};

pub const OPS: &[&str] = &["scene", "add", "patch", "remove", "edge", "emit", "behave", "summary", "snapshot"];

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Ok,
    Summary(String),
    /// The caller should render the current frame to a PNG (the core does no file I/O).
    Snapshot(Option<String>),
    Err(String),
}

impl Reply {
    /// One line, `"ok"` first (as in the handoff), so replies read the same everywhere.
    pub fn to_json(&self) -> String {
        let s = |v: &str| json!(v).to_string();
        match self {
            Reply::Ok => r#"{"ok":true}"#.to_string(),
            Reply::Summary(t) => format!(r#"{{"ok":true,"summary":{}}}"#, s(t)),
            Reply::Snapshot(Some(p)) => format!(r#"{{"ok":true,"snapshot":{}}}"#, s(p)),
            Reply::Snapshot(None) => r#"{"ok":true,"snapshot":null}"#.to_string(),
            Reply::Err(e) => format!(r#"{{"ok":false,"error":{}}}"#, s(e)),
        }
    }

    pub fn is_ok(&self) -> bool {
        !matches!(self, Reply::Err(_))
    }
}

impl From<Result<(), crate::Error>> for Reply {
    fn from(r: Result<(), crate::Error>) -> Reply {
        match r {
            Ok(()) => Reply::Ok,
            Err(e) => Reply::Err(e.0),
        }
    }
}

impl Animator {
    /// Apply one op line.
    pub fn apply(&mut self, line: &str) -> Reply {
        match serde_json::from_str::<Value>(line) {
            Ok(v) => self.apply_value(v),
            Err(e) => Reply::Err(format!("not valid JSON: {e}")),
        }
    }

    pub fn apply_value(&mut self, v: Value) -> Reply {
        let Value::Object(o) = &v else {
            return Reply::Err("each line must be a JSON object with an \"op\"".into());
        };
        let Some(op) = o.get("op").and_then(Value::as_str) else {
            return Reply::Err(format!("missing \"op\"; one of {}", OPS.join(", ")));
        };
        let str_field = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
        match op {
            "scene" => match Scene::parse(&v.to_string()) {
                Ok(s) => {
                    if let Err(e) = self.check_emit_budget(&s) {
                        return Reply::Err(e);
                    }
                    self.set_scene(s);
                    Reply::Ok
                }
                Err(e) => Reply::Err(e.0),
            },
            "add" => {
                let mut spec = o.clone();
                spec.remove("op");
                match serde_json::from_value::<NodeSpec>(Value::Object(spec)) {
                    Ok(n) => self.scene.add(n).into(),
                    Err(e) => Reply::Err(format!("add: {e}")),
                }
            }
            "patch" => match str_field("id") {
                Some(id) => self.scene.patch(&id, o).into(),
                None => Reply::Err("patch needs \"id\"".into()),
            },
            "remove" => match str_field("id") {
                Some(id) => {
                    let r = self.scene.remove(&id);
                    self.prune();
                    r.into()
                }
                None => Reply::Err("remove needs \"id\"".into()),
            },
            "edge" => {
                if o.get("remove").and_then(Value::as_bool) == Some(true) {
                    let (Some(f), Some(t)) = (str_field("from"), str_field("to")) else {
                        return Reply::Err("edge remove needs \"from\" and \"to\"".into());
                    };
                    let r = self.scene.remove_edge(&f, &t);
                    self.prune();
                    r.into()
                } else {
                    self.scene.add_edge(&v).into()
                }
            }
            "emit" => self.emit_once(o),
            "behave" => self.behave(o),
            "summary" => Reply::Summary(self.summary()),
            "snapshot" => Reply::Snapshot(str_field("path")),
            other => Reply::Err(format!("unknown op \"{other}\"; one of {}", OPS.join(", "))),
        }
    }

    /// `{"op":"emit","on":"edge:a->b","label":"pkt#1","then":{"flash":{"node":"b"}}}`
    fn emit_once(&mut self, o: &Map<String, Value>) -> Reply {
        let Some(on) = o.get("on").and_then(Value::as_str) else {
            return Reply::Err("emit needs \"on\":\"edge:a->b\"".into());
        };
        let Target::Edge(from, to) = Target::parse(on) else {
            return Reply::Err(format!("emit runs along an edge: use \"on\":\"edge:a->b\", not \"{on}\""));
        };
        let mut p = Params::from_op(o, &["op", "on"], "emit");
        let spec = match EmitSpec::parse_from(&mut p, true).and_then(|s| p.done().map(|_| s)) {
            Ok(s) => s,
            Err(e) => return Reply::Err(e.0),
        };
        let Some((a, b)) = self.scene.edge(&from, &to).and_then(|e| edge_endpoints(&self.scene, e)) else {
            return Reply::Err(format!("emit: unknown edge \"{from}->{to}\""));
        };
        // check follow-up actions now, while the agent is listening
        for th in &spec.then {
            match th {
                Then::Flash { node: Some(id), .. } if self.scene.find(id).is_none() => {
                    return Reply::Err(format!("emit: then.flash: unknown node \"{id}\""));
                }
                Then::Patch { id, props } => {
                    let mut probe = self.scene.clone();
                    if let Err(e) = probe.patch(id, props) {
                        return Reply::Err(format!("emit: then.patch: {e}"));
                    }
                }
                _ => {}
            }
        }
        if self.particles.len() >= MAX_PARTICLES {
            return Reply::Err(format!("particle limit ({MAX_PARTICLES}) reached; send fewer emits or lower emit rates"));
        }
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        self.particles.push(Particle {
            from,
            to,
            birth: self.t,
            travel: spec.travel_ms(len) as f64,
            shape: spec.shape,
            color: spec.color,
            size: spec.size,
            label: spec.label,
            then: spec.then,
        });
        Reply::Ok
    }

    /// `{"op":"behave","on":"w1","pulse":{"period":800}}`, or `"clear":true` / `"clear":"pulse"`.
    fn behave(&mut self, o: &Map<String, Value>) -> Reply {
        let Some(on) = o.get("on").and_then(Value::as_str) else {
            return Reply::Err("behave needs \"on\" (a node id or \"edge:a->b\")".into());
        };
        let target = Target::parse(on);
        if let Some(c) = o.get("clear") {
            let name = match c {
                Value::Bool(true) => None,
                Value::String(s) => Some(s.as_str()),
                _ => return Reply::Err("\"clear\" is true (all behaviors) or a behavior name".into()),
            };
            if o.len() > 3 {
                return Reply::Err("behave: give a behavior or \"clear\", not both".into());
            }
            self.clear(&target, name);
            return Reply::Ok;
        }
        let mut b = o.clone();
        b.remove("op");
        let beh = match Behavior::from_value(&Value::Object(b), "behave") {
            Ok(b) => b,
            Err(e) => return Reply::Err(e.0),
        };
        if let Err(e) = beh.spec.check_target(&self.scene, &beh.on, "behave") {
            return Reply::Err(e.0);
        }
        let mut probe = self.scene.clone();
        probe.behaviors = vec![beh.clone()];
        if let Err(e) = self.check_emit_budget_with(&probe, true) {
            return Reply::Err(e);
        }
        self.attach(beh.on, beh.name, beh.params, beh.spec);
        Reply::Ok
    }

    /// Continuous emitters may not, at their steady rate, exceed the particle limit.
    fn check_emit_budget(&self, s: &Scene) -> Result<(), String> {
        self.check_emit_budget_with(s, false)
    }

    fn check_emit_budget_with(&self, s: &Scene, add_running: bool) -> Result<(), String> {
        let steady = |scene: &Scene, on: &Target, spec: &super::BehaviorSpec| -> f32 {
            let (super::BehaviorSpec::Emit(e), Target::Edge(f, t)) = (spec, on) else { return 0.0 };
            let Some((a, b)) = scene.edge(f, t).and_then(|edge| edge_endpoints(scene, edge)) else { return 0.0 };
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            e.rate * e.travel_ms(len) / 1000.0
        };
        let mut total: f32 = s.behaviors.iter().map(|b| steady(s, &b.on, &b.spec)).sum();
        if add_running {
            total += self.actives.iter().map(|a| steady(&self.scene, &a.on, &a.spec)).sum::<f32>();
        }
        if total > MAX_PARTICLES as f32 {
            return Err(format!(
                "emitters would keep about {} particles in flight; the limit is {MAX_PARTICLES}. Lower rate or travel time",
                total.round()
            ));
        }
        Ok(())
    }
}
