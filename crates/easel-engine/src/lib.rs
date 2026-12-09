//! easel-engine: shorthand that expands to plain easel scene ops.
//!
//! An agent writes less and gets fewer numbers wrong: `let` names values, `defs` names
//! node templates, `layout` places things, `"at": "@id.side"` pins things to other
//! things, `links` draws connectors, a `story` sequences steps without absolute times,
//! and `focus` moves a camera. The output is ordinary scene JSON (see `easel expand`).
//!
//! The rule: the engine knows no domain nouns (service, packet...) and no named effects
//! (flash, pulse...). Those live in the scene, as its own `defs` and `let`.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

mod geom;
mod graph;
mod story;
pub mod subst;

use geom::{Curve, Rect, P};

/// The id of the camera group, when the scene has a `view`.
pub const CAM: &str = "_cam";

/// Node kinds that need `x` and `y` (filled in as 0 when missing).
const XY: &[&str] = &["rect", "circle", "ellipse", "line", "arc", "text", "image", "svg", "shader", "sprite"];

const SCENE_KEYS: &[&str] = &["op", "at", "let", "defs", "canvas", "view", "safe", "background", "look", "nodes", "edges", "links", "layout"];

type R<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Justify {
    Start,
    Center,
    End,
    Between,
}

#[derive(Clone, Debug)]
struct Layout {
    row: bool,
    gap: f64,
    /// top, right, bottom, left
    pad: [f64; 4],
    /// cross-axis placement: 0 start, 0.5 center, 1 end
    align: f64,
    justify: Justify,
}

/// A node on its way out: engine keys taken off, children it lays out kept apart.
#[derive(Clone, Debug)]
struct Item {
    id: String,
    /// `None`: a layout frame, which places its children but draws nothing.
    kind: Option<String>,
    props: Map<String, Value>,
    kids: Vec<Item>,
    layout: Option<Layout>,
    anchor: Option<(String, String)>,
    d: P,
    screen: bool,
    size: P,
    origin: P,
}

struct Camera {
    view: P,
    /// insets of the view that focus keeps clear: top, right, bottom, left
    safe: [f64; 4],
}

/// Expands documents. It keeps what earlier documents defined (lets, defs, where things
/// are), so later ops, including live ones, can use them.
pub struct Engine {
    lets: Map<String, Value>,
    defs: Map<String, Value>,
    boxes: HashMap<String, Rect>,
    /// container id -> ids drawn for it and its children
    family: HashMap<String, Vec<String>>,
    routes: HashMap<(String, String), Curve>,
    camera: Option<Camera>,
    world: P,
    /// text nodes with a `chars` value, restarted when a story changes their text
    chars: HashMap<String, Value>,
    known: HashSet<String>,
    auto: u64,
    /// when the last story ends
    end: f64,
}

impl Default for Engine {
    fn default() -> Self {
        Engine::new()
    }
}

/// Strip `//` comment lines and read the JSON documents in order.
pub fn documents(text: &str) -> R<Vec<Value>> {
    let text = text.trim();
    let text = match text.split_once('\n') {
        Some((fence, body)) if ["```", "```js", "```javascript", "```json", "```jsonl"].contains(&fence.trim()) =>
            body.strip_suffix("```").ok_or("missing closing code fence")?.trim_end(),
        _ => text,
    };
    let first = text.lines().map(str::trim).find(|s| !s.is_empty() && !s.starts_with("//")).unwrap_or("");
    if ["function ", "const ", "let ", "var "].iter().any(|prefix| first.starts_with(prefix)) {
        return Ok(vec![json!({"op":"sketch","source":text})]);
    }
    let body: String = text.lines().map(|l| if l.trim_start().starts_with("//") { "" } else { l }).collect::<Vec<_>>().join("\n");
    serde_json::Deserializer::from_str(&body)
        .into_iter::<Value>()
        .enumerate()
        .map(|(i, v)| v.map_err(|e| format!("document {}: not valid JSON: {e}", i + 1)))
        .collect()
}

fn translate_coord(v: &mut Value, delta: f64) {
    if let Some(n) = v.as_f64() {
        *v = json!(round(n + delta, 2));
    } else if let Some(keys) = v.get_mut("keys").and_then(Value::as_array_mut) {
        for key in keys {
            if let Some(value) = key.get_mut(1) { translate_coord(value, delta); }
        }
    } else if let Some(expr) = v.as_str().and_then(|s| s.strip_prefix('=')) {
        *v = json!(format!("=({expr}) + ({delta})"));
    }
}

fn check_resolved(v: &Value) -> R<()> {
    if let Some(name) = subst::leftover(v) {
        return Err(format!("nothing is named \"{name}\": define it in \"let\" (or as an argument of the def that uses it)"));
    }
    Ok(())
}

impl Engine {
    pub fn new() -> Engine {
        Engine {
            lets: Map::new(),
            defs: Map::new(),
            boxes: HashMap::new(),
            family: HashMap::new(),
            routes: HashMap::new(),
            camera: None,
            world: (800.0, 450.0),
            chars: HashMap::new(),
            known: HashSet::new(),
            auto: 0,
            end: 0.0,
        }
    }

    /// Stage a replacement scene independently until the viewer has accepted it.
    pub fn for_replacement(&self) -> Self {
        Self { auto: self.auto, end: self.end, ..Self::new() }
    }

    /// Expand a whole script into plain ops, each with its absolute `"at"`.
    pub fn expand_script(&mut self, text: &str) -> R<Vec<Value>> {
        let mut out = Vec::new();
        for (i, doc) in documents(text)?.into_iter().enumerate() {
            for (t, mut op) in self.expand(doc, None).map_err(|e| format!("document {}: {e}", i + 1))? {
                if let Some(o) = op.as_object_mut() {
                    o.insert("at".into(), json!(round(t, 3)));
                }
                out.push(op);
            }
        }
        Ok(out)
    }

    /// Expand one document into timed plain ops. `now` is the time for a live document
    /// (scripts pass `None`: ops default to 0, stories to where the last one ended).
    pub fn expand(&mut self, doc: Value, now: Option<f64>) -> R<Vec<(f64, Value)>> {
        let Value::Object(mut o) = doc else { return Err("each document must be a JSON object".into()) };
        if !o.contains_key("op") && o.contains_key("nodes") {
            o.insert("op".into(), json!("scene"));
        }
        let op = o.get("op").and_then(Value::as_str).unwrap_or("").to_string();
        let at = match o.get("at") {
            Some(Value::Number(n)) => Some(n.as_f64().filter(|t| *t >= 0.0).ok_or("\"at\" must be a time in seconds")?),
            Some(Value::String(s)) if op == "add" && s.starts_with('@') => None,
            Some(_) => return Err("\"at\" must be a time in seconds".into()),
            None => None,
        };
        let base = now.unwrap_or(0.0);
        let ops = match op.as_str() {
            "scene" => {
                let t = at.unwrap_or(base);
                // A rejected replacement (e.g. a graph with a missing endpoint) must
                // leave the active viewer's anchors, definitions and routes usable.
                let mut next = self.for_replacement();
                let scene = next.scene(&o)?;
                check_resolved(&scene)?;
                *self = next;
                return Ok(vec![(t, scene)]);
            }
            "sketch" => {
                if !o.get("source").is_some_and(Value::is_string) { return Err("sketch needs a source string".into()); }
                *self = self.for_replacement();
                return Ok(vec![(at.unwrap_or(base), Value::Object(o))]);
            }
            "story" => {
                let t = at.or(now).unwrap_or(self.end);
                let (ops, end) = story::run(self, &o, t)?;
                self.end = end;
                ops
            }
            "add" => {
                let t = at.unwrap_or(base);
                o.remove("op");
                if matches!(o.get("at"), Some(Value::Number(_))) {
                    o.remove("at");
                }
                self.add(Value::Object(o))?.into_iter().map(|v| (t, v)).collect()
            }
            "remove" => {
                let t = at.unwrap_or(base);
                let id = o.get("id").and_then(Value::as_str).ok_or("remove needs \"id\"")?;
                self.remove(id).into_iter().map(|v| (t, v)).collect()
            }
            _ => {
                let t = at.unwrap_or(base);
                o.remove("at");
                vec![(t, self.lets_in(&Value::Object(o)))]
            }
        };
        for (_, v) in &ops {
            check_resolved(v)?;
        }
        Ok(ops)
    }

    fn lets_in(&self, v: &Value) -> Value {
        subst::apply(v, &|n| self.lets.get(n).cloned())
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.auto += 1;
        format!("{prefix}{}", self.auto)
    }

    // ---- scene ----

    fn scene(&mut self, o: &Map<String, Value>) -> R<Value> {
        for k in o.keys() {
            if !SCENE_KEYS.contains(&k.as_str()) {
                return Err(format!("unknown scene field \"{k}\"; a scene has {}", SCENE_KEYS[2..].join(", ")));
            }
        }
        self.lets = match o.get("let") {
            None => Map::new(),
            Some(Value::Object(m)) => subst::resolve_lets(m),
            Some(_) => return Err("\"let\" must be an object of names and values".into()),
        };
        self.defs = match o.get("defs") {
            None => Map::new(),
            Some(Value::Object(m)) => m.clone(),
            Some(_) => return Err("\"defs\" must be an object of names and node templates".into()),
        };
        self.boxes.clear();
        self.family.clear();
        self.routes.clear();
        self.chars.clear();
        self.known.clear();
        self.world = pair(o.get("canvas"), "canvas")?.unwrap_or((800.0, 450.0));
        self.camera = match pair(o.get("view"), "view")? {
            None => None,
            Some(view) => {
                let safe = match o.get("safe") {
                    None => [0.0; 4],
                    Some(v) => sides(v).ok_or("\"safe\" must be insets like 24 or \"24 0 56\" (top right bottom left)")?,
                };
                Some(Camera { view, safe })
            }
        };
        let nodes = match o.get("nodes") {
            None => Vec::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(_) => return Err("\"nodes\" must be a list".into()),
        };
        let placed = match o.get("layout") {
            None => {
                let items = self.prep_list(&nodes)?;
                self.place_top(items)?
            }
            Some(layout) => {
                let direction = graph::Direction::parse(&self.lets_in(layout))?;
                let edges = o.get("edges").map(|v| self.lets_in(v));
                self.place_graph(&nodes, edges.as_ref(), direction, o.contains_key("canvas"))?
            }
        };
        let links = self.links(o.get("links"))?;

        let mut scene = Map::new();
        scene.insert("op".into(), json!("scene"));
        let canvas = self.camera.as_ref().map(|c| c.view).unwrap_or(self.world);
        scene.insert("canvas".into(), json!([canvas.0, canvas.1]));
        for k in ["background", "look", "edges"] {
            if let Some(v) = o.get(k) {
                scene.insert(k.into(), self.lets_in(v));
            }
        }
        let (world, screen): (Vec<_>, Vec<_>) = placed.into_iter().partition(|(s, _)| !s);
        let world: Vec<Value> = links.into_iter().chain(world.into_iter().map(|(_, v)| v)).collect();
        let nodes: Vec<Value> = match &self.camera {
            None => world.into_iter().chain(screen.into_iter().map(|(_, v)| v)).collect(),
            Some(_) => {
                let (x, y, s) = self.fit(Rect { x: 0.0, y: 0.0, w: self.world.0, h: self.world.1 });
                let mut cam = json!({"id": CAM, "type": "group", "x": x, "y": y, "scale": s, "children": world});
                let c = self.camera.as_ref().expect("camera");
                if c.safe != [0.0; 4] {
                    // the world stays out of the safe insets (bars drawn on the screen)
                    let [t, r, b, l] = c.safe;
                    cam = json!({"id": "_view", "type": "group", "clip": [l, t, c.view.0 - l - r, c.view.1 - t - b], "children": [cam]});
                }
                std::iter::once(cam).chain(screen.into_iter().map(|(_, v)| v)).collect()
            }
        };
        scene.insert("nodes".into(), Value::Array(nodes));
        Ok(Value::Object(scene))
    }

    // ---- definitions and copies ----

    /// Replace `"use"` with the named def, its args filled in, recursively.
    fn use_def(&self, v: &Value, depth: usize) -> R<Value> {
        let Some(o) = v.as_object() else { return Ok(v.clone()) };
        let Some(name) = o.get("use") else { return Ok(v.clone()) };
        let name = name.as_str().ok_or("\"use\" must name a def")?;
        if depth > 16 {
            return Err(format!("def \"{name}\" uses itself (or the chain is over 16 deep)"));
        }
        let def = self.defs.get(name).and_then(Value::as_object).ok_or_else(|| {
            let mut names: Vec<&str> = self.defs.keys().map(String::as_str).collect();
            names.sort();
            format!("no def named \"{name}\" (defs: {})", if names.is_empty() { "none".into() } else { names.join(", ") })
        })?;
        let defaults = match def.get("args") {
            None => Map::new(),
            Some(Value::Object(a)) => a.clone(),
            Some(_) => return Err(format!("def \"{name}\": \"args\" must be an object of names and default values")),
        };
        let mut args = defaults.clone();
        let mut extra = Map::new();
        for (k, x) in o {
            if k == "use" {
                continue;
            }
            if defaults.contains_key(k) {
                args.insert(k.clone(), x.clone());
            } else {
                extra.insert(k.clone(), x.clone());
            }
        }
        let mut body = def.clone();
        body.remove("args");
        let mut body = subst::apply(&Value::Object(body), &|n| args.get(n).cloned());
        let bo = body.as_object_mut().expect("object");
        for (k, x) in extra {
            bo.insert(k, x);
        }
        self.use_def(&body, depth + 1)
    }

    /// Expand defs and `#` copies of a list of nodes, then prepare each.
    fn prep_list(&mut self, list: &[Value]) -> R<Vec<Item>> {
        let mut out = Vec::new();
        for v in self.expand_list(list)? {
            out.push(self.prep(v)?);
        }
        Ok(out)
    }

    /// Defs, then copies: `"id": "w#", "copies": 3` is w1, w2, w3 (`$#` in strings is the number).
    fn expand_list(&self, list: &[Value]) -> R<Vec<Value>> {
        let mut out = Vec::new();
        for v in list {
            let v = self.use_def(v, 0)?;
            let copies = v.get("id").and_then(Value::as_str).filter(|id| id.contains('#')).and(v.get("copies"));
            match copies {
                None => out.push(v),
                Some(n) => {
                    let n = n.as_u64().filter(|n| (1..=500).contains(n)).ok_or("\"copies\" must be a whole number from 1 to 500")?;
                    for k in 1..=n as usize {
                        let mut c = subst::index(&v, k);
                        c.as_object_mut().expect("object").remove("copies");
                        out.push(c);
                    }
                }
            }
        }
        Ok(out)
    }

    fn prep(&mut self, v: Value) -> R<Item> {
        let v = self.lets_in(&v);
        let Value::Object(mut p) = v else { return Err(format!("a node must be a JSON object (got {v})")) };
        p.retain(|_, x| !x.is_null());
        let id = match p.remove("id") {
            Some(Value::String(s)) if !s.is_empty() => s,
            None => self.next_id("_n"),
            Some(x) => return Err(format!("node \"id\" must be a string (got {x})")),
        };
        let e = |m: String| format!("node \"{id}\": {m}");
        let layout = match p.remove("layout") {
            None => None,
            Some(l) => {
                let row = match l.as_str() {
                    Some("row") => true,
                    Some("column") => false,
                    _ => return Err(e(format!("\"layout\" is \"row\" or \"column\" (got {l})"))),
                };
                let gap = geom::num(p.remove("gap").as_ref()).unwrap_or(0.0);
                let pad = match p.remove("pad") {
                    None => [0.0; 4],
                    Some(v) => sides(&v).ok_or_else(|| e("\"pad\" must be like 12 or \"40 12 12\" (top right bottom left)".into()))?,
                };
                let align = match p.remove("align").as_ref().and_then(Value::as_str) {
                    None | Some("center") => 0.5,
                    Some("start" | "top" | "left") => 0.0,
                    Some("end" | "bottom" | "right") => 1.0,
                    Some(a) => return Err(e(format!("\"align\" is start, center or end (got \"{a}\")"))),
                };
                let justify = match p.remove("justify").as_ref().and_then(Value::as_str) {
                    None | Some("center") => Justify::Center,
                    Some("start") => Justify::Start,
                    Some("end") => Justify::End,
                    Some("between") => Justify::Between,
                    Some(j) => return Err(e(format!("\"justify\" is start, center, end or between (got \"{j}\")"))),
                };
                Some(Layout { row, gap, pad, align, justify })
            }
        };
        let anchor = match p.remove("at") {
            None => None,
            Some(Value::String(s)) if s.starts_with('@') => Some(parse_anchor(&s).map_err(e)?),
            Some(x) => return Err(e(format!("\"at\" on a node pins it to another: \"@id\" or \"@id.side\" (got {x})"))),
        };
        let d = (geom::num(p.remove("dx").as_ref()).unwrap_or(0.0), geom::num(p.remove("dy").as_ref()).unwrap_or(0.0));
        let screen = p.remove("screen").and_then(|s| s.as_bool()).unwrap_or(false);
        let mut kind = p.get("type").and_then(Value::as_str).map(str::to_string);
        if layout.is_some() && kind.as_deref() == Some("group") {
            // a laid-out group is just a frame: its children are placed in the world
            p.remove("type");
            kind = None;
        }
        let children = p.remove("children");
        let mut kids = Vec::new();
        match (&kind, &layout, children) {
            (_, Some(_), Some(Value::Array(c))) => kids = self.prep_list(&c)?,
            (Some(k), None, Some(Value::Array(c))) if k != "group" => kids = self.prep_list(&c)?,
            (_, None, Some(Value::Array(c))) => {
                let c = self.group_kids(&c)?;
                p.insert("type".into(), json!("group"));
                p.insert("children".into(), Value::Array(c));
                kind = Some("group".into());
            }
            (_, _, Some(_)) => return Err(e("\"children\" must be a list of nodes".into())),
            (None, None, None) => return Err(e("needs a \"type\" (or \"children\" or \"layout\" to arrange other nodes)".into())),
            _ => {}
        }
        if let Some(k) = &kind {
            if XY.contains(&k.as_str()) {
                p.entry("x").or_insert(json!(0));
                p.entry("y").or_insert(json!(0));
            }
        }
        Ok(Item { id, kind, props: p, kids, layout, anchor, d, screen, size: (0.0, 0.0), origin: (0.0, 0.0) })
    }

    /// Children of a real group stay inside it, relative to it: defs, copies, lets, ids
    /// and default x, y are filled in; nothing is laid out.
    fn group_kids(&mut self, list: &[Value]) -> R<Vec<Value>> {
        let mut out = Vec::new();
        for v in self.expand_list(list)? {
            let v = self.lets_in(&v);
            let Value::Object(mut p) = v else { return Err(format!("a node must be a JSON object (got {v})")) };
            p.retain(|_, x| !x.is_null());
            let id = match p.remove("id") {
                Some(Value::String(s)) => s,
                _ => self.next_id("_n"),
            };
            if let Some(Value::Array(c)) = p.remove("children") {
                p.entry("type").or_insert(json!("group"));
                p.insert("children".into(), Value::Array(self.group_kids(&c)?));
            }
            if let Some(k) = p.get("type").and_then(Value::as_str) {
                if XY.contains(&k) {
                    p.entry("x").or_insert(json!(0));
                    p.entry("y").or_insert(json!(0));
                }
            }
            self.known.insert(id.clone());
            let mut n = Map::new();
            n.insert("id".into(), json!(id));
            n.extend(p);
            out.push(Value::Object(n));
        }
        Ok(out)
    }

    // ---- measuring and placing ----

    fn measure(&self, it: &mut Item, reference: (Option<f64>, Option<f64>)) {
        percent(&mut it.props, reference);
        let own = (geom::num(it.props.get("w")), geom::num(it.props.get("h")));
        let ext = it.kind.as_deref().and_then(|k| geom::extent(k, &it.props));
        match &it.layout {
            Some(l) => {
                let [pt, pr, pb, pl] = l.pad;
                let inner = (own.0.map(|w| w - pl - pr), own.1.map(|h| h - pt - pb));
                let (mut main, mut cross) = (0.0f64, 0.0f64);
                for (i, k) in it.kids.iter_mut().enumerate() {
                    self.measure(k, inner);
                    let (m, c) = if l.row { k.size } else { (k.size.1, k.size.0) };
                    main += m + if i > 0 { l.gap } else { 0.0 };
                    cross = cross.max(c);
                }
                let (cw, ch) = if l.row { (main, cross) } else { (cross, main) };
                it.size = (own.0.unwrap_or(cw + pl + pr), own.1.unwrap_or(ch + pt + pb));
                it.origin = ext.map(|e| (-e.0, -e.1)).unwrap_or((0.0, 0.0));
            }
            None => {
                if let Some((x0, y0, x1, y1)) = ext {
                    it.size = (x1 - x0, y1 - y0);
                    it.origin = (-x0, -y0);
                }
                let inner = (Some(it.size.0), Some(it.size.1));
                for k in &mut it.kids {
                    self.measure(k, inner);
                }
            }
        }
    }

    /// Where an item's box goes when nothing lays it out: pinned to an anchor, at its own
    /// numeric x, y (relative to `base`), or, for a frame with no x, y, centred in `area`.
    /// `None` when its position is a formula: it is drawn where it says, unrecorded.
    fn own_tl(&mut self, it: &mut Item, base: P, area: Rect) -> R<Option<P>> {
        if let Some((target, side)) = it.anchor.clone() {
            if it.kind.as_deref() == Some("text") && !it.props.contains_key("align") {
                it.props.insert("align".into(), json!("center"));
                self.measure(it, (None, None));
            }
            let p = self.anchor(&target, &side).map_err(|m| format!("node \"{}\": {m}", it.id))?;
            return Ok(Some((p.0 + it.d.0 - it.size.0 / 2.0, p.1 + it.d.1 - it.size.1 / 2.0)));
        }
        let (x, y) = (it.props.get("x"), it.props.get("y"));
        // a missing x or y is 0 (groups and paths may leave them out)
        let num = |v: Option<&Value>| match v {
            None => Some(0.0),
            Some(v) => v.as_f64(),
        };
        if it.kind.is_none() || (it.layout.is_some() && x.is_none() && y.is_none()) {
            let tl = match (x.and_then(Value::as_f64), y.and_then(Value::as_f64)) {
                (Some(x), Some(y)) => (base.0 + x, base.1 + y),
                _ => (area.x + (area.w - it.size.0) / 2.0, area.y + (area.h - it.size.1) / 2.0),
            };
            return Ok(Some((tl.0 + it.d.0, tl.1 + it.d.1)));
        }
        match (num(x), num(y)) {
            (Some(x), Some(y)) => Ok(Some((base.0 + x - it.origin.0 + it.d.0, base.1 + y - it.origin.1 + it.d.1))),
            _ => Ok(None),
        }
    }

    /// Place top-level items: unpinned ones first, so pins can find anything; output in
    /// document order (which is drawing order).
    fn place_top(&mut self, mut items: Vec<Item>) -> R<Vec<(bool, Value)>> {
        let mut slots: Vec<Vec<(bool, Value)>> = vec![Vec::new(); items.len()];
        for pass in [false, true] {
            for (i, it) in items.iter_mut().enumerate() {
                if it.anchor.is_some() != pass {
                    continue;
                }
                self.measure(it, (None, None));
                let area = match (&self.camera, it.screen) {
                    (Some(c), true) => Rect { x: 0.0, y: 0.0, w: c.view.0, h: c.view.1 },
                    _ => Rect { x: 0.0, y: 0.0, w: self.world.0, h: self.world.1 },
                };
                let tl = self.own_tl(it, (0.0, 0.0), area)?;
                let mut out = Vec::new();
                self.place(it.clone(), tl, it.screen, &mut out)?;
                slots[i] = out;
            }
        }
        Ok(slots.into_iter().flatten().collect())
    }

    /// Emit an item at `tl` (or where it says, for `None`), then its children.
    fn place(&mut self, mut it: Item, tl: Option<P>, screen: bool, out: &mut Vec<(bool, Value)>) -> R<Vec<String>> {
        let mut ids = Vec::new();
        if let Some(tl) = tl {
            self.boxes.insert(it.id.clone(), Rect { x: tl.0, y: tl.1, w: it.size.0, h: it.size.1 });
        }
        if it.kind.is_some() {
            if let Some(tl) = tl {
                if it.kind.as_deref() == Some("line") {
                    // Lines store both endpoints in parent coordinates.
                    for (a, b, start) in [("x", "x2", tl.0 + it.origin.0), ("y", "y2", tl.1 + it.origin.1)] {
                        if let Some(old) = geom::num(it.props.get(a)) {
                            let delta = start - old;
                            if delta != 0.0 {
                                for key in [a, b] {
                                    if let Some(v) = it.props.get_mut(key) { translate_coord(v, delta); }
                                }
                            }
                        }
                    }
                } else {
                    it.props.insert("x".into(), json!(round(tl.0 + it.origin.0, 2)));
                    it.props.insert("y".into(), json!(round(tl.1 + it.origin.1, 2)));
                }
            }
            if it.kind.as_deref() == Some("text") {
                if let Some(c) = it.props.get("chars") {
                    self.chars.insert(it.id.clone(), c.clone());
                }
            }
            let mut n = Map::new();
            n.insert("id".into(), json!(it.id));
            n.extend(it.props.clone());
            out.push((screen, Value::Object(n)));
            self.known.insert(it.id.clone());
            ids.push(it.id.clone());
        }
        let kids = std::mem::take(&mut it.kids);
        if kids.is_empty() {
            return Ok(ids);
        }
        let tl0 = tl.ok_or_else(|| format!("node \"{}\": a node with children needs a fixed x and y", it.id))?;
        match &it.layout {
            Some(l) => {
                let [pt, pr, pb, pl] = l.pad;
                let content = Rect { x: tl0.0 + pl, y: tl0.1 + pt, w: it.size.0 - pl - pr, h: it.size.1 - pt - pb };
                let mains: Vec<f64> = kids.iter().map(|k| if l.row { k.size.0 } else { k.size.1 }).collect();
                let total = mains.iter().sum::<f64>() + l.gap * (kids.len().saturating_sub(1)) as f64;
                let (span, cross_span) = if l.row { (content.w, content.h) } else { (content.h, content.w) };
                let free = span - total;
                let (start, extra) = match l.justify {
                    Justify::Start => (0.0, 0.0),
                    Justify::Center => (free / 2.0, 0.0),
                    Justify::End => (free, 0.0),
                    Justify::Between => (0.0, if kids.len() > 1 { free / (kids.len() - 1) as f64 } else { 0.0 }),
                };
                let mut cur = start;
                for k in kids {
                    let (m, c) = if l.row { k.size } else { (k.size.1, k.size.0) };
                    let off = (cross_span - c) * l.align;
                    let ktl = if l.row { (content.x + cur, content.y + off) } else { (content.x + off, content.y + cur) };
                    let ktl = (ktl.0 + k.d.0, ktl.1 + k.d.1);
                    cur += m + l.gap + extra;
                    let s = screen || k.screen;
                    ids.extend(self.place(k, Some(ktl), s, out)?);
                }
            }
            None => {
                let area = Rect { x: tl0.0, y: tl0.1, w: it.size.0, h: it.size.1 };
                for mut k in kids {
                    let ktl = self.own_tl(&mut k, tl0, area)?;
                    let s = screen || k.screen;
                    ids.extend(self.place(k, ktl, s, out)?);
                }
            }
        }
        self.family.insert(it.id.clone(), ids.clone());
        Ok(ids)
    }

    /// The point `side` of node `id`.
    fn anchor(&self, id: &str, side: &str) -> R<P> {
        let b = self.boxes.get(id).ok_or_else(|| format!("nothing to pin to at \"@{id}\": no node with that id has a fixed position"))?;
        b.side(side).ok_or_else(|| format!("\"@{id}.{side}\": the side is one of {}", geom::SIDES.join(", ")))
    }

    // ---- links ----

    fn links(&mut self, v: Option<&Value>) -> R<Vec<Value>> {
        let list = match v {
            None => return Ok(Vec::new()),
            Some(Value::Array(a)) => a.clone(),
            Some(_) => return Err("\"links\" must be a list like [{\"from\":\"a\",\"to\":\"b\"}]".into()),
        };
        let ids = |v: Option<&Value>, what: &str| -> R<Vec<String>> {
            match v {
                Some(Value::String(s)) => Ok(vec![s.clone()]),
                Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("link \"{what}\" ids must be strings"))).collect(),
                _ => Err(format!("each link needs \"{what}\": an id or a list of ids")),
            }
        };
        struct Pair {
            a: String,
            b: String,
            sides: (&'static str, &'static str, bool),
            style: Map<String, Value>,
            f: (f64, f64),
        }
        let mut pairs = Vec::new();
        for l in &list {
            let l = self.lets_in(l);
            let o = l.as_object().ok_or("each link must be an object like {\"from\":\"a\",\"to\":\"b\"}")?;
            let style: Map<String, Value> = o.iter().filter(|(k, _)| k.as_str() != "from" && k.as_str() != "to").map(|(k, v)| (k.clone(), v.clone())).collect();
            for a in ids(o.get("from"), "from")? {
                for b in ids(o.get("to"), "to")? {
                    let (ra, rb) = (self.boxed(&a)?, self.boxed(&b)?);
                    pairs.push(Pair { sides: geom::facing(&ra, &rb), a: a.clone(), b, style: style.clone(), f: (0.5, 0.5) });
                }
            }
        }
        // links sharing a side of a node spread out along it, ordered by where they go
        // (node, side) -> (link, is its start, where the other end is along the side)
        type Ends = HashMap<(String, &'static str), Vec<(usize, bool, f64)>>;
        let mut ends: Ends = HashMap::new();
        for (i, p) in pairs.iter().enumerate() {
            let (sa, sb, horizontal) = p.sides;
            let (ca, cb) = (self.boxes[&p.a].center(), self.boxes[&p.b].center());
            let along = |c: P| if horizontal { c.1 } else { c.0 };
            ends.entry((p.a.clone(), sa)).or_default().push((i, true, along(cb)));
            ends.entry((p.b.clone(), sb)).or_default().push((i, false, along(ca)));
        }
        for v in ends.values_mut() {
            v.sort_by(|x, y| x.2.total_cmp(&y.2));
            let n = v.len();
            for (k, (i, is_a, _)) in v.iter().enumerate() {
                let f = if n == 1 { 0.5 } else { 0.2 + 0.6 * k as f64 / (n - 1) as f64 };
                if *is_a {
                    pairs[*i].f.0 = f;
                } else {
                    pairs[*i].f.1 = f;
                }
            }
        }
        let mut out = Vec::new();
        for p in pairs {
            let (sa, sb, horizontal) = p.sides;
            let c = Curve::s(geom::port(&self.boxes[&p.a], sa, p.f.0), geom::port(&self.boxes[&p.b], sb, p.f.1), horizontal);
            let id = format!("{}>{}", p.a, p.b);
            let mut n = Map::new();
            n.insert("id".into(), json!(id));
            n.insert("type".into(), json!("path"));
            n.insert("d".into(), json!(c.d()));
            n.insert("fill".into(), json!("none"));
            n.insert("stroke".into(), json!("muted"));
            n.insert("width".into(), json!(2));
            n.extend(p.style);
            self.known.insert(id);
            self.routes.insert((p.a, p.b), c);
            out.push(Value::Object(n));
        }
        Ok(out)
    }

    fn boxed(&self, id: &str) -> R<Rect> {
        self.boxes.get(id).copied().ok_or_else(|| format!("no node \"{id}\" with a fixed position"))
    }

    /// The curve from `a` to `b`: the link between them (either way round), or a fresh one.
    /// With `to`, it ends at that point instead.
    fn route(&self, a: &str, b: &str, to: Option<P>) -> R<Curve> {
        let link = match self.routes.get(&(a.to_string(), b.to_string())) {
            Some(c) => Some(*c),
            None => self.routes.get(&(b.to_string(), a.to_string())).map(Curve::reversed),
        };
        let (ra, rb) = (self.boxed(a)?, self.boxed(b)?);
        let (sa, sb, horizontal) = geom::facing(&ra, &rb);
        let start = link.map(|c| c.start()).unwrap_or_else(|| geom::port(&ra, sa, 0.5));
        Ok(match (link, to) {
            (Some(c), None) => c,
            (_, Some(p)) => Curve::s(start, p, horizontal),
            (None, None) => Curve::s(start, geom::port(&rb, sb, 0.5), horizontal),
        })
    }

    // ---- camera ----

    /// Camera group x, y and scale that frame `r` in the view.
    fn fit(&self, r: Rect) -> (f64, f64, f64) {
        let Some(c) = &self.camera else { return (0.0, 0.0, 1.0) };
        let [t, rt, b, l] = c.safe;
        let avail = Rect { x: l, y: t, w: c.view.0 - l - rt, h: c.view.1 - t - b };
        let s = (avail.w / (r.w * 1.12).max(1.0)).min(avail.h / (r.h * 1.12).max(1.0)).clamp(0.05, 4.0);
        let (ac, rc) = (avail.center(), r.center());
        (round(ac.0 - s * rc.0, 2), round(ac.1 - s * rc.1, 2), round(s, 4))
    }

    fn focus_rect(&self, v: &Value) -> R<Rect> {
        if let Some([x, y, w, h]) = v.as_array().and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()).as_deref() {
            return Ok(Rect { x: *x, y: *y, w: *w, h: *h });
        }
        let ids: Vec<&str> = match v {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => return Err("\"focus\" is an id, a list of ids, or a world box [x, y, w, h]".into()),
        };
        let mut r: Option<Rect> = None;
        for id in ids {
            let b = self.boxed(id).map_err(|m| format!("focus: {m}"))?;
            r = Some(r.map_or(b, |r| r.union(&b)));
        }
        r.ok_or_else(|| "focus: name at least one node".into())
    }

    // ---- ops ----

    /// `add` with defs, copies, pins and percentages; one plain add per drawn node.
    fn add(&mut self, node: Value) -> R<Vec<Value>> {
        let mut out = Vec::new();
        let mut items = self.prep_list(&[node])?;
        for it in &mut items {
            let parent = it.props.remove("parent");
            let reference = match &it.anchor {
                Some((t, _)) => self.boxes.get(t).map(|b| (Some(b.w), Some(b.h))).unwrap_or((None, None)),
                None => (None, None),
            };
            self.measure(it, reference);
            let area = Rect { x: 0.0, y: 0.0, w: self.world.0, h: self.world.1 };
            let tl = self.own_tl(it, (0.0, 0.0), area)?;
            let mut placed = Vec::new();
            self.place(it.clone(), tl, it.screen, &mut placed)?;
            for (screen, v) in placed {
                let mut o = Map::new();
                o.insert("op".into(), json!("add"));
                o.extend(v.as_object().expect("node").clone());
                match (&parent, &self.camera) {
                    (Some(p), _) => {
                        o.insert("parent".into(), p.clone());
                    }
                    (None, Some(_)) if !screen => {
                        o.insert("parent".into(), json!(CAM));
                    }
                    _ => {}
                }
                out.push(Value::Object(o));
            }
        }
        Ok(out)
    }

    /// Remove a node, or everything drawn for a container.
    fn remove(&mut self, id: &str) -> Vec<Value> {
        let mut ids: Vec<String> = self.family.remove(id).unwrap_or_default();
        ids.reverse();
        if !ids.contains(&id.to_string()) && (self.known.contains(id) || ids.is_empty()) {
            ids.push(id.to_string());
        }
        for i in &ids {
            self.known.remove(i);
            self.boxes.remove(i);
        }
        ids.into_iter().map(|i| json!({"op": "remove", "id": i})).collect()
    }
}

fn parse_anchor(s: &str) -> Result<(String, String), String> {
    let body = &s[1..];
    if let Some((id, side)) = body.rsplit_once('.') {
        if geom::SIDES.contains(&side) {
            return Ok((id.to_string(), side.to_string()));
        }
        return Err(format!("\"{s}\": the side after \".\" is one of {}", geom::SIDES.join(", ")));
    }
    if body.is_empty() {
        return Err("\"@\" needs an id, like \"@box\" or \"@box.top\"".into());
    }
    Ok((body.to_string(), "center".to_string()))
}

/// Resolve `"90%"` in w and h (and inside their keyframes) against the parent's size.
fn percent(p: &mut Map<String, Value>, reference: (Option<f64>, Option<f64>)) {
    fn fix(v: &mut Value, r: f64) {
        match v {
            Value::String(s) if s.ends_with('%') => {
                if let Ok(n) = s.trim_end_matches('%').trim().parse::<f64>() {
                    *v = json!(round(n / 100.0 * r, 2));
                }
            }
            Value::Object(o) => {
                if let Some(Value::Array(keys)) = o.get_mut("keys") {
                    for k in keys {
                        if let Some(x) = k.get_mut(1) {
                            fix(x, r);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for (k, r) in [("w", reference.0), ("h", reference.1)] {
        if let (Some(v), Some(r)) = (p.get_mut(k), r) {
            fix(v, r);
        }
    }
}

/// `[w, h]` as numbers.
fn pair(v: Option<&Value>, what: &str) -> R<Option<P>> {
    match v {
        None => Ok(None),
        Some(Value::Array(a)) if a.len() == 2 && a.iter().all(|x| x.as_f64().is_some_and(|n| n > 0.0)) => Ok(Some((a[0].as_f64().unwrap(), a[1].as_f64().unwrap()))),
        Some(_) => Err(format!("\"{what}\" must be [width, height]")),
    }
}

/// CSS-style insets: one number, or "t r b l" with 1 to 4 numbers.
fn sides(v: &Value) -> Option<[f64; 4]> {
    let n: Vec<f64> = match v {
        Value::Number(n) => vec![n.as_f64()?],
        Value::String(s) => s.split_whitespace().map(|x| x.parse().ok()).collect::<Option<_>>()?,
        Value::Array(a) => a.iter().map(Value::as_f64).collect::<Option<_>>()?,
        _ => return None,
    };
    Some(match n.as_slice() {
        [a] => [*a; 4],
        [a, b] => [*a, *b, *a, *b],
        [a, b, c] => [*a, *b, *c, *b],
        [a, b, c, d] => [*a, *b, *c, *d],
        _ => return None,
    })
}

fn round(v: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (v * m).round() / m
}

#[cfg(test)]
mod tests;
