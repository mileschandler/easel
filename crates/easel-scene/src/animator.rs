//! The live scene: a clock, the ops protocol, and frames.
//!
//! One JSON op per line, one JSON reply per op: `scene`, `add`, `patch`, `animate`,
//! `remove`, `edge`, `emit`, `summary`, `snapshot`. Replies are `{"ok":true}` or
//! `{"ok":false,"error":"..."}`. A failed op changes nothing.

use serde_json::{json, Map, Value};

use easel_gfx::{Anim, Canvas, Ctx, Paint, Rect, Shape, Stage};

use crate::compile::{compile, AssetCache, Assets, Compiled};
use crate::scene::{Error, SNode, Scene};
use crate::value;

/// Every op name.
pub const OPS: &[&str] = &["scene", "sketch", "add", "patch", "animate", "remove", "edge", "emit", "summary", "snapshot"];
/// Most emits in flight at once.
pub const MAX_EMITS: usize = 500;

/// The answer to one op.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Done.
    Ok,
    /// The plain-text state.
    Summary(String),
    /// The caller should save the current frame (the scene crate does no file I/O).
    Snapshot(Option<String>),
    /// Nothing changed; here is why.
    Err(String),
}

impl Reply {
    /// One line, `"ok"` first.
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

    /// Whether the op succeeded.
    pub fn is_ok(&self) -> bool {
        !matches!(self, Reply::Err(_))
    }
}

/// A scene with a clock. Ops change it; [`Animator::frame`] draws the current moment.
pub struct Animator {
    scene: Scene,
    sketch: Option<crate::sketch::Sketch>,
    // Keep materialized bitmap layers available to later live edits.
    sketch_assets: Option<AssetCache>,
    /// Seconds since the animator started (scripts are timed on this clock).
    clock: f64,
    /// Clock time of the last `scene` op: scene time is `clock - epoch`.
    epoch: f64,
    assets: AssetCache,
    compiled: Option<Compiled>,
    /// Ops scheduled by emits (`then`), by clock time.
    pending: Vec<(f64, Value)>,
    emits: u64,
    /// Problems from scheduled ops, oldest first.
    pub log: Vec<String>,
}

impl Animator {
    /// An empty scene reading images through `assets`.
    pub fn new(assets: impl Assets + Send + 'static) -> Animator {
        let mut a = Animator {
            scene: Scene::default(),
            sketch: None,
            sketch_assets: None,
            clock: 0.0,
            epoch: 0.0,
            assets: AssetCache::new(assets),
            compiled: None,
            pending: Vec::new(),
            emits: 0,
            log: Vec::new(),
        };
        a.recompile().expect("an empty scene compiles");
        a
    }

    /// Seconds since the animator started.
    pub fn clock(&self) -> f64 {
        self.clock
    }

    /// Seconds since the current scene was set (`t` in formulas).
    pub fn scene_time(&self) -> f64 {
        self.clock - self.epoch
    }

    /// The scene as written.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The compiled stage.
    pub fn stage(&self) -> &Stage {
        &self.compiled.as_ref().expect("always compiled").stage
    }

    /// Warnings from the last compile (missing images and the like).
    pub fn warnings(&self) -> &[String] {
        &self.compiled.as_ref().expect("always compiled").warnings
    }

    /// Move the clock on by `dt` seconds, running scheduled ops as they come due.
    pub fn advance(&mut self, dt: f64) {
        if let Err(e) = self.advance_checked(dt) { self.log.push(e.0); }
    }

    fn advance_checked(&mut self, dt: f64) -> Result<(), Error> {
        let target = self.clock + dt.max(0.0);
        loop {
            self.pending.sort_by(|a, b| a.0.total_cmp(&b.0));
            match self.pending.first() {
                Some((at, _)) if *at <= target + 1e-9 => {
                    let (at, op) = self.pending.remove(0);
                    self.clock = self.clock.max(at);
                    if let Reply::Err(e) = self.apply_value(op.clone()) {
                        let name = op.get("op").and_then(Value::as_str).unwrap_or("?");
                        self.log.push(format!("at {:.2}s, scheduled {name}: {e}", self.scene_time()));
                    }
                }
                _ => break,
            }
        }
        let changed = target > self.clock;
        self.clock = target;
        if changed {
            if let Some(sketch) = &self.sketch {
                match sketch.frame(self.scene_time()) {
                    Ok((scene, compiled, assets)) => {
                        self.sketch_assets = Some(assets);
                        self.scene = scene;
                        self.compiled = Some(compiled);
                    }
                    Err(e) => {
                        self.sketch = None;
                        return Err(e);
                    }
                }
            }
        }
        self.prune();
        Ok(())
    }

    /// Draw the current moment at `w` x `h` pixels.
    pub fn frame(&self, w: u32, h: u32) -> Canvas {
        self.stage().frame(self.scene_time(), w, h)
    }

    /// Whether nothing will change from now on unless an op arrives (a live view can idle).
    pub fn is_settled(&self) -> bool {
        self.sketch.is_none() && self.pending.is_empty() && self.stage().settles().is_some_and(|s| s <= self.scene_time())
    }

    /// Apply one op line.
    pub fn apply(&mut self, line: &str) -> Reply {
        match serde_json::from_str::<Value>(line) {
            Ok(v) => self.apply_value(v),
            Err(e) => Reply::Err(format!("not valid JSON: {e}")),
        }
    }

    /// Apply one op. On error nothing changes.
    pub fn apply_value(&mut self, v: Value) -> Reply {
        let Value::Object(o) = &v else {
            return Reply::Err("each op must be a JSON object with an \"op\"".into());
        };
        let Some(op) = o.get("op").and_then(Value::as_str) else {
            return Reply::Err(format!("missing \"op\"; one of {}", OPS.join(", ")));
        };
        match op {
            "sketch" => {
                let Some(source) = o.get("source").and_then(Value::as_str) else { return Reply::Err("sketch needs source".into()); };
                return match crate::sketch::Sketch::new(source).and_then(|sketch| Ok((sketch.frame(0.0)?, sketch))) {
                    Ok(((scene, compiled, assets), sketch)) => {
                        self.sketch_assets = Some(assets);
                        self.scene = scene;
                        self.compiled = Some(compiled);
                        self.sketch = Some(sketch);
                        self.epoch = self.clock;
                        self.pending.clear();
                        Reply::Ok
                    }
                    Err(e) => Reply::Err(e.0),
                };
            }
            "summary" => return Reply::Summary(self.summary()),
            "snapshot" => return Reply::Snapshot(o.get("path").and_then(Value::as_str).map(str::to_string)),
            _ => {}
        }
        let saved = (self.scene.clone(), self.epoch, self.pending.clone(), self.emits);
        let r = self.edit(op, o).and_then(|()| {
            if op == "scene" {
                self.compiled = Some(compile(&self.scene, &mut self.assets)?);
                self.sketch_assets = None;
                Ok(())
            } else {
                self.recompile()
            }
        });
        match r {
            Ok(()) => {
                self.sketch = None;
                Reply::Ok
            }
            Err(e) => {
                (self.scene, self.epoch, self.pending, self.emits) = saved;
                // recompile only replaces the stage after successful compilation.
                Reply::Err(e.0)
            }
        }
    }

    fn recompile(&mut self) -> Result<(), Error> {
        let assets = self.sketch_assets.as_mut().unwrap_or(&mut self.assets);
        self.compiled = Some(compile(&self.scene, assets)?);
        Ok(())
    }

    fn edit(&mut self, op: &str, o: &Map<String, Value>) -> Result<(), Error> {
        let now = self.scene_time();
        let id = || o.get("id").and_then(Value::as_str).map(str::to_string).ok_or_else(|| Error(format!("{op} needs \"id\"")));
        match op {
            "scene" => {
                self.scene = Scene::from_value(&Value::Object(o.clone()), 0.0)?;
                self.epoch = self.clock;
                self.pending.clear();
            }
            "add" => {
                let mut spec = o.clone();
                spec.remove("op");
                spec.remove("at");
                let parent = match spec.remove("parent") {
                    None => None,
                    Some(Value::String(p)) => Some(p),
                    Some(_) => return Err(Error("add: \"parent\" must be a group id".into())),
                };
                let node = SNode::from_value(&Value::Object(spec), now)?;
                if self.scene.find(&node.id).is_some() {
                    return Err(Error(format!("node \"{}\" already exists; patch it or remove it first", node.id)));
                }
                self.scene.add(node, parent.as_deref())?;
            }
            "patch" => self.scene.patch(&id()?, o, now)?,
            "animate" => self.animate(&id()?, o, now)?,
            "remove" => self.scene.remove(&id()?)?,
            "edge" => {
                if o.get("remove").and_then(Value::as_bool) == Some(true) {
                    let s = |k: &str| o.get(k).and_then(Value::as_str);
                    let (Some(f), Some(t)) = (s("from"), s("to")) else {
                        return Err(Error("edge remove needs \"from\" and \"to\"".into()));
                    };
                    self.scene.remove_edge(f, t)?;
                } else {
                    self.scene.add_edge(&Value::Object(o.clone()))?;
                }
            }
            "emit" => self.emit(o, now)?,
            other => return Err(Error(format!("unknown op \"{other}\"; one of {}", OPS.join(", ")))),
        }
        Ok(())
    }

    /// Like patch, plus tweens: `{"op":"animate","id":"q","x":300,"fill":"good","duration":0.5,"ease":"out-cubic"}`
    /// moves each plain value from where it is now to the new value.
    fn animate(&mut self, id: &str, o: &Map<String, Value>, now: f64) -> Result<(), Error> {
        let duration = match o.get("duration") {
            None => None,
            Some(d) => Some(value::seconds(d, "duration").map_err(|e| Error(format!("animate: {e}")))?.max(1e-3)),
        };
        let ease = match o.get("ease") {
            None => "linear".to_string(),
            Some(Value::String(e)) => {
                easel_gfx::Ease::parse(e).map_err(|m| Error(format!("animate: {m}")))?;
                e.clone()
            }
            Some(_) => return Err(Error("animate: \"ease\" must be a name like \"out-cubic\"".into())),
        };
        let node = self.scene.find(id).ok_or_else(|| Error(format!("unknown node \"{id}\"")))?.clone();
        let cx = Ctx { t: now, life: now - node.born, ..Default::default() };
        let mut props = Map::new();
        for (k, v) in o {
            if matches!(k.as_str(), "op" | "id" | "at" | "duration" | "ease") {
                continue;
            }
            let animated = matches!(v, Value::Object(m) if m.contains_key("keys")) || matches!(v, Value::String(s) if s.starts_with('='));
            if animated {
                props.insert(k.clone(), v.clone());
                continue;
            }
            let Some(d) = duration else {
                return Err(Error(format!(
                    "animate \"{k}\": give \"duration\" to tween to {v}, keyframes ({{\"keys\":[[0,a],[1,b]]}}), or a formula; or use patch to set it at once"
                )));
            };
            let from = current(&node, k, &cx).map_err(|m| Error(format!("node \"{id}\": animate \"{k}\": {m}")))?;
            props.insert(k.clone(), json!({"keys": [[0, from], [d, v, ease]]}));
        }
        if props.is_empty() {
            return Err(Error("animate: give at least one property to change".into()));
        }
        self.scene.patch(id, &props, now)
    }

    /// Send a shape along an edge or path, then optionally run ops when it arrives.
    fn emit(&mut self, o: &Map<String, Value>, now: f64) -> Result<(), Error> {
        let e = |m: &str| Error(format!("emit: {m}"));
        for k in o.keys() {
            if !matches!(k.as_str(), "op" | "at" | "on" | "path" | "duration" | "ease" | "node" | "label" | "then") {
                return Err(e(&format!("unknown option \"{k}\"; use on (\"edge:a->b\") or path, duration, ease, node, label, then")));
            }
        }
        let route = match (o.get("on").and_then(Value::as_str), o.get("path").and_then(Value::as_str)) {
            (Some(on), None) => {
                let Some((a, b)) = on.strip_prefix("edge:").and_then(|r| r.split_once("->")) else {
                    return Err(e(&format!("\"on\" must be \"edge:a->b\" (got \"{on}\")")));
                };
                if self.scene.edge(a, b).is_none() {
                    return Err(e(&format!("unknown edge \"{a}->{b}\"")));
                }
                on.to_string()
            }
            (None, Some(d)) => d.to_string(),
            _ => return Err(e("give \"on\":\"edge:a->b\" or \"path\" (SVG path data)")),
        };
        let duration = match o.get("duration") {
            Some(d) => value::seconds(d, "duration").map_err(|m| e(&m))?.max(0.05),
            None => {
                // about 300 px per second along the route as it is now
                let len = self.route_length(&route);
                (len as f64 / 300.0).clamp(0.3, 3.0)
            }
        };
        let ease = o.get("ease").cloned().unwrap_or(Value::from("in-out-sine"));
        let in_flight = self.scene.nodes.iter().filter(|n| n.id.starts_with("_emit")).count();
        if in_flight >= MAX_EMITS {
            return Err(e(&format!("{MAX_EMITS} emits are already in flight; send fewer or shorten them")));
        }
        self.emits += 1;
        let id = format!("_emit{}", self.emits);
        let mut shape = match o.get("node") {
            None => json!({"type":"circle","r":5,"fill":"accent","stroke":"none"}),
            Some(Value::Object(n)) => {
                let mut n = n.clone();
                n.entry("type").or_insert(Value::from("circle"));
                if n.get("type") == Some(&Value::from("circle")) {
                    n.entry("r").or_insert(Value::from(5));
                }
                Value::Object(n)
            }
            Some(_) => return Err(e("\"node\" must be an object of node props, like {\"type\":\"rect\",\"w\":8,\"h\":8}")),
        };
        let so = shape.as_object_mut().expect("object");
        so.insert("id".into(), Value::from(format!("{id}-dot")));
        so.entry("x").or_insert(Value::from(0));
        so.entry("y").or_insert(Value::from(0));
        for k in ["follow", "start", "end", "spawn", "copies"] {
            if so.contains_key(k) {
                return Err(e(&format!("\"node\" may not set \"{k}\"")));
            }
        }
        let mut children = vec![shape];
        if let Some(l) = o.get("label") {
            children.push(json!({"id": format!("{id}-label"), "type":"text","x":0,"y":-14,"text": l, "size": 11, "align":"center","fill":"fg"}));
        }
        let group = json!({
            "id": id, "type": "group", "children": children, "end": duration,
            "follow": {"path": route, "duration": duration, "ease": ease}
        });
        let node = SNode::from_value(&group, now).map_err(|m| e(&m.0))?;
        self.scene.add(node, None)?;
        match o.get("then") {
            None => {}
            Some(Value::Array(ops)) => {
                for op in ops {
                    self.schedule(op, duration)?;
                }
            }
            Some(op) => self.schedule(op, duration)?,
        }
        Ok(())
    }

    fn schedule(&mut self, op: &Value, after: f64) -> Result<(), Error> {
        match op.get("op").and_then(Value::as_str) {
            Some("scene" | "sketch") => Err(Error("emit: \"then\" can't replace the scene".into())),
            Some(name) if OPS.contains(&name) => {
                self.pending.push((self.clock + after, op.clone()));
                Ok(())
            }
            _ => Err(Error("emit: each \"then\" item must be an op object, like {\"op\":\"patch\",\"id\":\"q\",\"label\":\"done\"}".to_string())),
        }
    }

    fn route_length(&self, route: &str) -> f32 {
        let t = self.scene_time();
        if let Some(edge) = route.strip_prefix("edge:") {
            if let Some(n) = self.stage().find(&format!("edge:{edge}")) {
                if let Shape::Path(p) = &n.shape {
                    return p.sample(&Ctx::at(t)).length();
                }
            }
            return 300.0;
        }
        easel_gfx::Path::from_svg(route).map(|p| p.length()).unwrap_or(300.0)
    }

    /// Drop emits whose trip is over.
    fn prune(&mut self) {
        let now = self.scene_time();
        let before = self.scene.nodes.len();
        self.scene.nodes.retain(|n| {
            !(n.id.starts_with("_emit") && n.props.get("end").and_then(Value::as_f64).is_some_and(|e| n.born + e < now))
        });
        if self.scene.nodes.len() != before {
            self.recompile().expect("removing finished emits keeps the scene valid");
        }
    }

    /// Plain-text description of the scene at this moment, for agents and logs.
    pub fn summary(&self) -> String {
        let now = self.scene_time();
        let s = &self.scene;
        let user_nodes = s.nodes.iter().filter(|n| !n.id.starts_with("_emit")).count();
        let emits = s.nodes.len() - user_nodes;
        let mut out = format!(
            "scene {}x{} at {:.2}s: {} nodes, {} edges",
            s.canvas.0,
            s.canvas.1,
            now,
            s.node_count() - s.nodes.iter().filter(|n| n.id.starts_with("_emit")).map(|n| 1 + n.children.len()).sum::<usize>(),
            s.edges.len()
        );
        if emits > 0 {
            out += &format!(", {emits} emits in flight");
        }
        out.push('\n');
        s.visit(&mut |n, depth| {
            if n.id.starts_with("_emit") {
                return;
            }
            let cx = Ctx { t: now, life: now - n.born, ..Default::default() };
            let num = |k: &str| n.props.get(k).and_then(|v| value::num(v, k).ok()).map(|a| a.sample(&cx));
            let mut line = format!("{}{} {}", "  ".repeat(depth + 1), n.id, n.kind.name());
            let cap = n.props.get("text").or(n.props.get("label")).and_then(|v| value::text(v, "text").ok()).map(|a| a.sample(&cx));
            if let Some(c) = cap {
                line += &format!(" \"{c}\"");
            }
            if let (Some(x), Some(y)) = (num("x"), num("y")) {
                line += &format!(" at ({}, {})", value::fmt_num(x as f64), value::fmt_num(y as f64));
            }
            if let (Some(w), Some(h)) = (num("w"), num("h")) {
                line += &format!(" size {}x{}", value::fmt_num(w as f64), value::fmt_num(h as f64));
            } else if let Some(r) = num("r") {
                line += &format!(" r {}", value::fmt_num(r as f64));
            }
            for k in ["rotate", "scale", "opacity"] {
                if let Some(v) = num(k).filter(|v| *v != if k == "rotate" { 0.0 } else { 1.0 }) {
                    line += &format!(" {k} {}", value::fmt_num(v as f64));
                }
            }
            if let Some(f) = n.props.get("fill").and_then(Value::as_str) {
                line += &format!(" fill {f}");
            }
            if n.kind == crate::scene::Kind::Group {
                line += &format!(" ({} children)", n.children.len());
            }
            let moving: Vec<&str> = n
                .props
                .iter()
                .filter(|(_, v)| matches!(v, Value::Object(m) if m.contains_key("keys")) || matches!(v, Value::String(s) if s.starts_with('=')))
                .filter(|(k, v)| still_moving(k, v, &cx))
                .map(|(k, _)| k.as_str())
                .collect();
            if !moving.is_empty() {
                line += &format!(" [animating {}]", moving.join(", "));
            }
            for k in ["follow", "copies", "spawn"] {
                if let Some(v) = n.props.get(k) {
                    line += &format!(" {k} {v}");
                }
            }
            out += &line;
            out.push('\n');
        });
        if !s.edges.is_empty() {
            let es: Vec<String> = s
                .edges
                .iter()
                .map(|e| match e.props.get("label").and_then(Value::as_str) {
                    Some(l) => format!("{} \"{l}\"", e.id()),
                    None => e.id(),
                })
                .collect();
            out += &format!("  edges: {}\n", es.join(", "));
        }
        out
    }
}

/// Whether an animated prop still changes after this moment.
fn still_moving(k: &str, v: &Value, cx: &Ctx) -> bool {
    let settles = match k {
        "fill" | "stroke" => value::paint(v, k, Rect::default()).ok().flatten().map(|a| a.settles()),
        "text" | "label" => value::text(v, k).ok().map(|a| a.settles()),
        "d" => value::path(v, k).ok().map(|a| a.settles()),
        _ => value::num(v, k).ok().map(|a| a.settles()),
    };
    match settles {
        Some(Some(end)) => cx.life < end,
        _ => true,
    }
}

/// The value of a node's prop right now, as JSON, to tween from.
fn current(n: &SNode, k: &str, cx: &Ctx) -> Result<Value, String> {
    let default = |k: &str| -> Option<Value> {
        Some(Value::from(match k {
            "rotate" | "dash_offset" | "trim_offset" | "x" | "y" => 0.0,
            "scale" | "scale_x" | "scale_y" | "opacity" => 1.0,
            _ => return None,
        }))
    };
    match k {
        "fill" | "stroke" => {
            let v = n.props.get(k).cloned().unwrap_or(Value::from(match (k, n.kind) {
                ("fill", crate::scene::Kind::Text) => "fg",
                ("fill", _) => "surface",
                _ => "muted",
            }));
            match value::paint(&v, k, Rect::default())?.map(|a| a.sample(cx)) {
                Some(Paint::Solid(c)) => Ok(Value::from(c.to_hex())),
                None => Ok(Value::from("#0000")),
                Some(_) => Err("can't tween from a gradient; give keyframes instead".into()),
            }
        }
        "text" | "label" | "d" | "points" | "children" | "follow" | "spawn" | "copies" | "src" | "svg" => {
            Err("only numbers and colours can be tweened; give keyframes or patch it".into())
        }
        _ => {
            let v = match n.props.get(k) {
                Some(v) => v.clone(),
                None => default(k).ok_or_else(|| format!("the node has no \"{k}\" to tween from; set it first"))?,
            };
            let a: Anim<f32> = value::num(&v, k)?;
            Ok(Value::from(a.sample(cx) as f64))
        }
    }
}

/// A script: ops with optional `"at"` times in seconds, replayed on the animator clock.
#[derive(Clone, Debug)]
pub struct Script<T = ()> {
    ops: Vec<(f64, Value, Option<T>)>,
    next: usize,
}

impl Script {
    /// Ops may span lines; lines starting with `//` are comments. A bare scene document
    /// (no `op`, has `nodes`) is a scene op.
    pub fn parse(text: &str) -> Result<Script, Error> {
        let body: String = text.lines().map(|l| if l.trim_start().starts_with("//") { "" } else { l }).collect::<Vec<_>>().join("\n");
        let values = serde_json::Deserializer::from_str(&body)
            .into_iter::<Value>()
            .enumerate()
            .map(|(i, v)| v.map_err(|e| Error(format!("op {}: not valid JSON: {e}", i + 1))))
            .collect::<Result<Vec<_>, _>>()?;
        Script::from_values(values)
    }

    /// A script from ops already read; each may have `"at"`.
    pub fn from_values(values: Vec<Value>) -> Result<Script, Error> {
        Script::with_state(values)
    }
}

impl<T> Script<T> {
    /// Build a script that can carry caller state alongside subsequently scheduled operations.
    pub fn with_state(values: Vec<Value>) -> Result<Self, Error> {
        let mut ops = Vec::new();
        for (i, mut v) in values.into_iter().enumerate() {
            if let Some(o) = v.as_object_mut() {
                if !o.contains_key("op") && o.contains_key("nodes") {
                    o.insert("op".into(), Value::from("scene"));
                }
            }
            let at = match v.as_object_mut().and_then(|o| o.remove("at")) {
                None => 0.0,
                Some(t) => t.as_f64().filter(|t| *t >= 0.0).ok_or_else(|| Error(format!("op {}: \"at\" must be a time in seconds", i + 1)))?,
            };
            ops.push((at, v, None));
        }
        ops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Script { ops, next: 0 })
    }

    /// Run to clock time `t`, applying ops as their times come up. Errors name the op.
    pub fn run_to(&mut self, a: &mut Animator, t: f64) -> Result<(), Error> {
        self.run_to_with(a, t, |_| {})
    }

    /// Commit the associated caller state only after the corresponding operation succeeds.
    pub fn run_to_with(&mut self, a: &mut Animator, t: f64, mut commit: impl FnMut(T)) -> Result<(), Error> {
        loop {
            match self.ops.get(self.next) {
                Some((at, op, _)) if *at <= t + 1e-9 => {
                    a.advance_checked(*at - a.clock())?;
                    if let Reply::Err(e) = a.apply_value(op.clone()) {
                        return Err(Error(format!("op at {at}s ({}): {e}", op.get("op").and_then(Value::as_str).unwrap_or("?"))));
                    }
                    if let Some(state) = self.ops[self.next].2.take() { commit(state); }
                    self.next += 1;
                }
                _ => break,
            }
        }
        a.advance_checked(t - a.clock())
    }

    /// Schedule one more op at clock time `at` (after any already due then).
    pub fn push(&mut self, at: f64, op: Value) {
        self.push_with(at, op, None);
    }

    /// Queue an operation and its optional state in the same order.
    pub fn push_with(&mut self, at: f64, op: Value, state: Option<T>) {
        let i = self.next + self.ops[self.next..].iter().take_while(|(t, _, _)| *t <= at).count();
        self.ops.insert(i, (at, op, state));
    }

    /// When the last op is due, in seconds (0 for a script of one scene).
    pub fn end(&self) -> f64 {
        self.ops.last().map(|(t, _, _)| *t).unwrap_or(0.0)
    }

    /// Whether every op has been applied.
    pub fn done(&self) -> bool {
        self.next >= self.ops.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushed_ops_run_in_time_order() {
        let mut s = Script::parse(r#"{"op":"patch","id":"a","at":1} {"op":"patch","id":"b","at":3}"#).unwrap();
        s.next = 1; // the op at 1 s has run
        s.push(2.0, json!({"op":"patch","id":"c"}));
        s.push(3.0, json!({"op":"patch","id":"d"}));
        s.push(0.5, json!({"op":"patch","id":"e"})); // already due: runs next
        let ids: Vec<&str> = s.ops[s.next..].iter().map(|(_, o, _)| o["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["e", "c", "b", "d"]);
    }
}
