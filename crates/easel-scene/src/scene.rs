//! The scene as the agent wrote it: nodes (kept as JSON props), edges, structural edits.
//! Values are checked when the scene compiles ([`crate::compile`]); this module checks
//! structure: kinds, which props apply, ids, limits.

use std::collections::HashSet;
use std::fmt;

use easel_gfx::Color;
use serde_json::{Map, Value};

use crate::theme;

/// Default logical canvas size.
pub const DEFAULT_CANVAS: (f32, f32) = (800.0, 450.0);
/// Most nodes a scene may hold, children included (copies and streams count once).
pub const MAX_NODES: usize = 500;

/// A one-line error naming what is wrong, so an agent can fix it.
#[derive(Debug, Clone, PartialEq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(s: String) -> Error {
        Error(s)
    }
}

fn err<T>(msg: impl Into<String>) -> Result<T, Error> {
    Err(Error(msg.into()))
}

/// Node types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Box, optionally rounded; `x`, `y` is the top-left corner.
    Rect,
    /// Circle centred on `x`, `y`.
    Circle,
    /// Ellipse centred on `x`, `y`.
    Ellipse,
    /// Straight line from `x`, `y` to `x2`, `y2`.
    Line,
    /// Circular arc centred on `x`, `y`: progress rings, gauges.
    Arc,
    /// Polygon or polyline through `points`.
    Polygon,
    /// SVG path data.
    Path,
    /// Text.
    Text,
    /// Container: children are positioned relative to it.
    Group,
    /// PNG image.
    Image,
    /// Inline SVG markup.
    Svg,
    /// Per-pixel colour formulas over a box or circle.
    Shader,
    /// Pixel art from rows of characters; `x`, `y` is the top-left corner.
    Sprite,
}

/// Position, transform, timing and repetition: accepted by every kind.
pub const COMMON: &[&str] =
    &["x", "y", "rotate", "scale", "scale_x", "scale_y", "opacity", "z", "blend", "start", "end", "copies", "spawn", "follow"];
/// Fill, stroke and outline props.
pub const PAINT: &[&str] = &["fill", "stroke", "width", "dash", "dash_offset", "cap", "join", "trim", "trim_offset", "shadow", "bevel"];
const STROKE_ONLY: &[&str] = &["stroke", "width", "dash", "dash_offset", "cap", "join", "trim", "trim_offset"];
const LABEL: &[&str] = &["label", "size", "font"];

impl Kind {
    /// Every kind with its name.
    pub const ALL: &'static [(&'static str, Kind)] = &[
        ("rect", Kind::Rect),
        ("circle", Kind::Circle),
        ("ellipse", Kind::Ellipse),
        ("line", Kind::Line),
        ("arc", Kind::Arc),
        ("polygon", Kind::Polygon),
        ("path", Kind::Path),
        ("text", Kind::Text),
        ("group", Kind::Group),
        ("image", Kind::Image),
        ("svg", Kind::Svg),
        ("shader", Kind::Shader),
        ("sprite", Kind::Sprite),
    ];

    /// The kind's name in JSON.
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(_, k)| *k == self).map(|(n, _)| *n).unwrap_or("?")
    }

    /// Required props, then the kind-specific optional ones (besides [`COMMON`]).
    pub fn props(self) -> (&'static [&'static str], Vec<&'static str>) {
        let with = |a: &[&'static str], b: &[&'static str]| -> Vec<&'static str> { a.iter().chain(b).copied().collect() };
        match self {
            Kind::Rect => (&["x", "y", "w", "h"], with(&["r", "notch"], &with(PAINT, LABEL))),
            Kind::Circle => (&["x", "y", "r"], with(PAINT, LABEL)),
            Kind::Ellipse => (&["x", "y", "rx", "ry"], with(PAINT, LABEL)),
            Kind::Line => (&["x", "y", "x2", "y2"], with(&["arrow"], &with(STROKE_ONLY, LABEL))),
            Kind::Arc => (&["x", "y", "r", "sweep"], with(&["from"], &with(STROKE_ONLY, LABEL))),
            Kind::Polygon => (&["points"], with(&["closed"], &with(PAINT, LABEL))),
            Kind::Path => (&["d"], with(PAINT, LABEL)),
            Kind::Text => (&["x", "y", "text"], with(&["size", "align", "font", "chars"], PAINT)),
            Kind::Group => (&["children"], vec!["clip"]),
            Kind::Image => (&["x", "y", "src"], with(&["w", "h"], LABEL)),
            Kind::Svg => (&["x", "y", "svg"], with(&["w", "h"], LABEL)),
            Kind::Shader => (&["x", "y"], with(&["w", "h", "r", "rgb", "hsl", "palette", "value", "alpha", "let"], LABEL)),
            Kind::Sprite => (&["x", "y", "pixels"], with(&["colors", "px"], LABEL)),
        }
    }

    fn parse(name: &str) -> Option<Kind> {
        Self::ALL.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
    }
}

/// Hints for props from older versions of the language.
fn removed_hint(prop: &str) -> Option<&'static str> {
    match prop {
        "lon" | "lat" | "texture" => Some("the globe type was removed; draw spheres with a \"shader\" node"),
        "behaviors" | "behave" => {
            Some("behaviors were removed; animate any property with keyframes ({\"keys\":[[0,0],[1,360]],\"repeat\":\"forever\"}) or a formula (\"=t*90\")")
        }
        _ => None,
    }
}

/// A node as written, plus when it was added (scene seconds).
#[derive(Debug, Clone, PartialEq)]
pub struct SNode {
    /// Unique id.
    pub id: String,
    /// Type.
    pub kind: Kind,
    /// Props as written, without `id`, `type` and `children`.
    pub props: Map<String, Value>,
    /// Child nodes (groups only).
    pub children: Vec<SNode>,
    /// Scene time (seconds) when the node was added; its `life` counts from here.
    pub born: f64,
}

impl SNode {
    /// Check structure and build. `born` is the scene time now.
    pub fn from_value(v: &Value, born: f64) -> Result<SNode, Error> {
        let Value::Object(o) = v else { return err("a node must be a JSON object with \"id\" and \"type\"") };
        let id = match o.get("id") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
            Some(Value::String(_)) | None => return err("node with no id: every node needs a non-empty \"id\""),
            Some(_) => return err("node \"id\" must be a string"),
        };
        let at = |m: String| Error(format!("node \"{id}\": {m}"));
        if id.contains("->") || id.contains('#') || id.starts_with("edge:") || id.chars().any(char::is_whitespace) {
            return Err(at("ids may not contain whitespace, \"#\" or \"->\", or start with \"edge:\"".into()));
        }
        let names = || Kind::ALL.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
        let kind = match o.get("type") {
            Some(Value::String(t)) => Kind::parse(t).ok_or_else(|| {
                if t == "globe" {
                    at("the globe type was removed; draw spheres with a \"shader\" node".into())
                } else {
                    at(format!("unknown type \"{t}\"; expected one of {}", names()))
                }
            })?,
            _ => return Err(at(format!("needs \"type\", one of {}", names()))),
        };
        let (required, optional) = kind.props();
        for p in required {
            if !o.contains_key(*p) {
                return Err(at(format!("{} needs \"{p}\" (required: {})", kind.name(), required.join(", "))));
            }
        }
        for k in o.keys() {
            let k = k.as_str();
            if k == "id" || k == "type" || required.contains(&k) || optional.contains(&k) || COMMON.contains(&k) {
                continue;
            }
            if let Some(h) = removed_hint(k) {
                return Err(at(format!("\"{k}\": {h}")));
            }
            if k == "label" && kind == Kind::Text {
                return Err(at("text nodes use \"text\", not \"label\"".into()));
            }
            let mut ok: Vec<&str> = required.to_vec();
            ok.extend(&optional);
            ok.extend(COMMON);
            return Err(at(format!("\"{k}\" does not apply to {}; it accepts {}", kind.name(), ok.join(", "))));
        }
        if kind == Kind::Shader {
            let has = |k: &str| o.contains_key(k);
            if !(has("r") || (has("w") && has("h"))) {
                return Err(at("shader needs \"w\" and \"h\" (a box) or \"r\" (a circle)".into()));
            }
            if [has("rgb"), has("hsl"), has("palette")].iter().filter(|b| **b).count() != 1 {
                return Err(at("shader needs exactly one of \"rgb\":[r,g,b], \"hsl\":[h,s,l] or \"palette\" with \"value\"".into()));
            }
        }
        let children = match o.get("children") {
            None => Vec::new(),
            Some(Value::Array(cs)) => cs.iter().map(|c| SNode::from_value(c, born)).collect::<Result<_, _>>()?,
            Some(_) => return Err(at("\"children\" must be a list of nodes".into())),
        };
        let mut props = o.clone();
        props.remove("id");
        props.remove("type");
        props.remove("children");
        Ok(SNode { id, kind, props, children, born })
    }

    /// Back to JSON as the agent would write it.
    pub fn to_value(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), self.id.clone().into());
        o.insert("type".into(), self.kind.name().into());
        o.extend(self.props.clone());
        if self.kind == Kind::Group {
            o.insert("children".into(), self.children.iter().map(SNode::to_value).collect());
        }
        Value::Object(o)
    }

    fn count(&self) -> usize {
        1 + self.children.iter().map(SNode::count).sum::<usize>()
    }

    /// This node or a descendant.
    pub fn find(&self, id: &str) -> Option<&SNode> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut SNode> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| c.find_mut(id))
    }

    /// Visit this node and descendants with their depth.
    pub fn visit<'a>(&'a self, depth: usize, f: &mut dyn FnMut(&'a SNode, usize)) {
        f(self, depth);
        for c in &self.children {
            c.visit(depth + 1, f);
        }
    }
}

/// A connector between two nodes, as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// Source node id.
    pub from: String,
    /// Target node id.
    pub to: String,
    /// Optional props: label, stroke, width, arrow, dash, dash_offset, opacity.
    pub props: Map<String, Value>,
}

/// Props an edge accepts besides from and to.
pub const EDGE_PROPS: &[&str] = &["label", "stroke", "width", "arrow", "dash", "dash_offset", "opacity"];

impl Edge {
    /// `"from->to"`.
    pub fn id(&self) -> String {
        format!("{}->{}", self.from, self.to)
    }

    /// From `["a","b"]` or `{"from":"a","to":"b",...}`.
    pub fn from_value(v: &Value, at: &str) -> Result<Edge, Error> {
        let shape = || Error(format!("{at}: an edge is [\"from\",\"to\"] or {{\"from\":..,\"to\":..}}"));
        match v {
            Value::Array(a) => match a.as_slice() {
                [Value::String(f), Value::String(t)] => Ok(Edge { from: f.clone(), to: t.clone(), props: Map::new() }),
                _ => Err(shape()),
            },
            Value::Object(o) => {
                let mut props = Map::new();
                for (k, v) in o {
                    match k.as_str() {
                        "from" | "to" | "op" | "remove" => {}
                        k if EDGE_PROPS.contains(&k) => {
                            props.insert(k.to_string(), v.clone());
                        }
                        _ => return err(format!("{at}: unknown edge prop \"{k}\"; edges accept from, to, {}", EDGE_PROPS.join(", "))),
                    }
                }
                let s = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
                let (Some(from), Some(to)) = (s("from"), s("to")) else { return Err(shape()) };
                Ok(Edge { from, to, props })
            }
            _ => Err(shape()),
        }
    }

    /// Back to JSON.
    pub fn to_value(&self) -> Value {
        if self.props.is_empty() {
            return Value::Array(vec![self.from.clone().into(), self.to.clone().into()]);
        }
        let mut o = Map::new();
        o.insert("from".into(), self.from.clone().into());
        o.insert("to".into(), self.to.clone().into());
        o.extend(self.props.clone());
        Value::Object(o)
    }
}

/// A whole scene.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Logical canvas size; coordinates are in this space, origin top-left.
    pub canvas: (f32, f32),
    /// Background colour, or `None` for transparent.
    pub background: Option<Color>,
    /// Top-level nodes.
    pub nodes: Vec<SNode>,
    /// Connectors.
    pub edges: Vec<Edge>,
    /// Frame styling, as written (`None`: plain).
    pub look: Option<Value>,
}

impl Default for Scene {
    fn default() -> Self {
        Scene { canvas: DEFAULT_CANVAS, background: Some(theme::token("bg")), nodes: Vec::new(), edges: Vec::new(), look: None }
    }
}

const SCENE_KEYS: &[&str] = &["op", "canvas", "background", "nodes", "edges", "look", "at"];

/// Named looks: shorthands for a `look` object.
pub const LOOK_PRESETS: &[(&str, &str)] = &[
    ("retro", r#"{"pixel":180,"palette":"retro16","dither":0.5,"text":"crisp"}"#),
    ("chunky", r#"{"pixel":100,"palette":"retro16","dither":0.4,"text":"crisp"}"#),
    ("crt", r#"{"pixel":200,"palette":"phosphor","dither":0.6,"glow":0.5,"scanlines":0.35,"text":"crisp"}"#),
    ("amber", r#"{"pixel":200,"palette":"amber","dither":0.6,"glow":0.5,"scanlines":0.35,"text":"crisp"}"#),
    ("handheld", r#"{"pixel":144,"palette":"handheld","dither":0.7,"text":"crisp"}"#),
    ("glow", r#"{"glow":0.6,"scanlines":0.2}"#),
    ("pixel", r#"{"pixel":225,"font":"pixel"}"#),
];

/// The default font a scene's `look` asks for: true for the pixel font.
pub fn look_wants_pixel_font(v: &Value) -> bool {
    let from_obj = |o: &Map<String, Value>| o.get("font").and_then(Value::as_str).map(|f| f == "pixel");
    let preset = |name: &str| {
        LOOK_PRESETS.iter().find(|(n, _)| *n == name).and_then(|(_, src)| serde_json::from_str::<Value>(src).ok()).and_then(|v| v.as_object().and_then(from_obj))
    };
    match v {
        Value::String(n) => preset(n).unwrap_or(false),
        Value::Object(o) => from_obj(o).or_else(|| o.get("preset").and_then(Value::as_str).and_then(preset)).unwrap_or(false),
        _ => false,
    }
}

/// Parse a scene's `look`: a preset name, or {preset?, pixel, palette, dither, glow, scanlines}.
pub fn parse_look(v: &Value) -> Result<easel_gfx::Look, Error> {
    let names = || LOOK_PRESETS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
    let preset = |name: &str| -> Result<Map<String, Value>, Error> {
        let (_, src) = LOOK_PRESETS.iter().find(|(n, _)| *n == name).ok_or_else(|| Error(format!("look: unknown preset \"{name}\"; one of {}", names())))?;
        Ok(serde_json::from_str::<Value>(src).expect("preset parses").as_object().expect("object").clone())
    };
    let o = match v {
        // no styling at all: smooth vector drawing at full resolution
        Value::Bool(false) | Value::Null => return Ok(easel_gfx::Look::default()),
        Value::String(n) if n == "none" || n == "smooth" => return Ok(easel_gfx::Look::default()),
        Value::String(name) => preset(name)?,
        Value::Object(o) => {
            let mut base = match o.get("preset") {
                None => Map::new(),
                Some(Value::String(n)) => preset(n)?,
                Some(_) => return err("look: \"preset\" must be a name"),
            };
            for (k, v) in o {
                if k != "preset" {
                    base.insert(k.clone(), v.clone());
                }
            }
            base
        }
        _ => return err(format!("look must be a preset name ({}) or an object", names())),
    };
    // fine grain unless the look says otherwise
    let mut look = easel_gfx::Look::house();
    let amount = |k: &str, v: &Value| -> Result<f32, Error> {
        v.as_f64().filter(|n| (0.0..=1.0).contains(n)).map(|n| n as f32).ok_or_else(|| Error(format!("look: \"{k}\" must be a number from 0 to 1")))
    };
    for (k, v) in &o {
        match k.as_str() {
            "pixel" => match v {
                Value::Bool(false) | Value::Null => look.pixel_rows = None,
                _ => {
                    let r = v.as_u64().filter(|r| (16..=2000).contains(r)).ok_or_else(|| Error("look: \"pixel\" is the number of pixel rows, 16 to 2000 (or false)".into()))?;
                    look.pixel_rows = Some(r as u32);
                }
            },
            "palette" => {
                look.palette = match v {
                    Value::Null | Value::Bool(false) => Vec::new(),
                    Value::String(n) => easel_gfx::look::palette(n).ok_or_else(|| Error(format!("look: unknown palette \"{n}\"; one of {}, or a list of colours", easel_gfx::look::PALETTES.join(", "))))?,
                    Value::Array(cs) if (2..=256).contains(&cs.len()) => cs
                        .iter()
                        .map(|c| c.as_str().ok_or_else(|| Error("look: palette colours must be strings".into())).and_then(|c| theme::solid(c).map_err(|m| Error(format!("look: palette: {m}")))))
                        .collect::<Result<_, _>>()?,
                    _ => return err("look: \"palette\" must be a name or a list of 2 to 256 colours"),
                }
            }
            "grain" => {
                let names = || easel_gfx::look::GRAINS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
                match v {
                    Value::Null | Value::Bool(false) => {
                        look.grain = None;
                        look.pixel_rows = None;
                    }
                    Value::String(n) => {
                        look.grain = None;
                        look.pixel_rows = Some(easel_gfx::look::grain(n).ok_or_else(|| Error(format!("look: unknown grain \"{n}\"; one of {}, false, or a size in scene units", names())))?);
                    }
                    Value::Number(n) => look.grain = Some(n.as_f64().filter(|g| (0.5..=20.0).contains(g)).ok_or_else(|| Error("look: \"grain\" in scene units must be 0.5 to 20".into()))? as f32),
                    _ => return err(format!("look: \"grain\" must be one of {}, false, or a size in scene units", names())),
                }
            }
            "dither" => look.dither = amount(k, v)?,
            "glow" => look.glow = amount(k, v)?,
            "scanlines" => look.scanlines = amount(k, v)?,
            "font" => match v.as_str() {
                Some("pixel" | "mono") => {}
                _ => return err("look: \"font\" must be \"pixel\" or \"mono\""),
            },
            "text" => {
                look.crisp_text = match v.as_str() {
                    Some("crisp") => true,
                    Some("pixel") => false,
                    _ => return err("look: \"text\" must be \"pixel\" or \"crisp\""),
                }
            }
            other => return err(format!("look: unknown field \"{other}\"; a look has preset, grain, pixel, palette, dither, glow, scanlines, text, font")),
        }
    }
    Ok(look)
}

impl Scene {
    /// Parse a scene document (`{"op":"scene", ...}`; `op` may be left out). Structure
    /// only: compile it to check values.
    pub fn parse(json: &str) -> Result<Scene, Error> {
        let v: Value = serde_json::from_str(json).map_err(|e| Error(format!("not valid JSON: {e}")))?;
        Scene::from_value(&v, 0.0)
    }

    /// From a parsed document; nodes are born at `now`.
    pub fn from_value(v: &Value, now: f64) -> Result<Scene, Error> {
        let Value::Object(o) = v else { return err("a scene must be a JSON object") };
        for k in o.keys() {
            if !SCENE_KEYS.contains(&k.as_str()) {
                if let Some(h) = removed_hint(k) {
                    return err(format!("\"{k}\": {h}"));
                }
                return err(format!("unknown scene field \"{k}\"; a scene has canvas, background, look, nodes, edges"));
            }
        }
        if let Some(op) = o.get("op") {
            if op != "scene" {
                return err(format!("expected op \"scene\", got {op}"));
            }
        }
        let canvas = match o.get("canvas") {
            None => DEFAULT_CANVAS,
            Some(Value::Array(a)) if a.len() == 2 => match (a[0].as_f64(), a[1].as_f64()) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite() => (w as f32, h as f32),
                _ => return err("canvas must be [width, height] with positive numbers"),
            },
            Some(_) => return err("canvas must be [width, height] with positive numbers"),
        };
        let background = match o.get("background") {
            None => Some(theme::token("bg")),
            Some(Value::String(s)) => theme::color(s).map_err(|e| Error(format!("background: {e}")))?,
            Some(_) => return err("background must be a colour"),
        };
        let nodes = match o.get("nodes") {
            None => Vec::new(),
            Some(Value::Array(ns)) => ns.iter().map(|n| SNode::from_value(n, now)).collect::<Result<_, _>>()?,
            Some(_) => return err("\"nodes\" must be a list"),
        };
        let look = match o.get("look") {
            None | Some(Value::Null) => None,
            Some(v) => {
                parse_look(v)?;
                Some(v.clone())
            }
        };
        let mut scene = Scene { canvas, background, nodes, edges: Vec::new(), look };
        scene.check_nodes()?;
        match o.get("edges") {
            None => {}
            Some(Value::Array(es)) => {
                for (i, e) in es.iter().enumerate() {
                    scene.insert_edge(Edge::from_value(e, &format!("edges[{i}]"))?)?;
                }
            }
            Some(_) => return err("\"edges\" must be a list"),
        }
        Ok(scene)
    }

    /// Back to a scene document.
    pub fn to_value(&self) -> Value {
        let mut o = Map::new();
        o.insert("op".into(), "scene".into());
        if self.canvas != DEFAULT_CANVAS {
            o.insert("canvas".into(), serde_json::json!([self.canvas.0, self.canvas.1]));
        }
        if self.background != Some(theme::token("bg")) {
            o.insert("background".into(), self.background.map(|c| c.to_hex()).unwrap_or_else(|| "none".into()).into());
        }
        if let Some(l) = &self.look {
            o.insert("look".into(), l.clone());
        }
        o.insert("nodes".into(), self.nodes.iter().map(SNode::to_value).collect());
        if !self.edges.is_empty() {
            o.insert("edges".into(), self.edges.iter().map(Edge::to_value).collect());
        }
        Value::Object(o)
    }

    fn check_nodes(&self) -> Result<(), Error> {
        let total = self.node_count();
        if total > MAX_NODES {
            return err(format!("scene has {total} nodes; the limit is {MAX_NODES}. Use \"copies\" or \"spawn\" for repeated shapes"));
        }
        let mut seen = HashSet::new();
        let mut dup = None;
        self.visit(&mut |n, _| {
            if !seen.insert(n.id.clone()) && dup.is_none() {
                dup = Some(n.id.clone());
            }
        });
        match dup {
            Some(id) => err(format!("duplicate node id \"{id}\"")),
            None => Ok(()),
        }
    }

    fn insert_edge(&mut self, e: Edge) -> Result<(), Error> {
        for end in [&e.from, &e.to] {
            if self.find(end).is_none() {
                return err(format!("edge {}: unknown node \"{end}\"", e.id()));
            }
        }
        if e.from == e.to {
            return err(format!("edge {}: an edge must join two different nodes", e.id()));
        }
        if self.edge(&e.from, &e.to).is_some() {
            return err(format!("duplicate edge {}", e.id()));
        }
        self.edges.push(e);
        Ok(())
    }

    /// Every node, depth first, with its depth.
    pub fn visit<'a>(&'a self, f: &mut dyn FnMut(&'a SNode, usize)) {
        for n in &self.nodes {
            n.visit(0, f);
        }
    }

    /// A node anywhere in the tree.
    pub fn find(&self, id: &str) -> Option<&SNode> {
        self.nodes.iter().find_map(|n| n.find(id))
    }

    /// An edge.
    pub fn edge(&self, from: &str, to: &str) -> Option<&Edge> {
        self.edges.iter().find(|e| e.from == from && e.to == to)
    }

    /// Nodes including children.
    pub fn node_count(&self) -> usize {
        self.nodes.iter().map(SNode::count).sum()
    }

    /// Add a node at the top level, or inside group `parent`.
    pub fn add(&mut self, node: SNode, parent: Option<&str>) -> Result<(), Error> {
        match parent {
            None => self.nodes.push(node),
            Some(p) => {
                let id = node.id.clone();
                let g = self.nodes.iter_mut().find_map(|n| n.find_mut(p)).ok_or_else(|| Error(format!("node \"{id}\": unknown parent \"{p}\"")))?;
                if g.kind != Kind::Group {
                    return err(format!("node \"{id}\": parent \"{p}\" is a {}, not a group", g.kind.name()));
                }
                g.children.push(node);
            }
        }
        self.check_nodes()
    }

    /// Change props of a node; `null` clears a prop. Keyframes in `props` start now:
    /// their delay is shifted by the node's age (`now - born`).
    pub fn patch(&mut self, id: &str, props: &Map<String, Value>, now: f64) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find_map(|n| n.find_mut(id)).ok_or_else(|| Error(format!("unknown node \"{id}\"")))?;
        let mut v = node.to_value();
        let o = v.as_object_mut().expect("object");
        let age = now - node.born;
        for (k, val) in props {
            match k.as_str() {
                "op" | "id" | "at" => continue,
                "type" => return err(format!("node \"{id}\": \"type\" can't be patched; remove and add the node instead")),
                "children" => return err(format!("node \"{id}\": change children with add (\"parent\") and remove")),
                _ => {}
            }
            if val.is_null() {
                o.remove(k);
            } else {
                o.insert(k.clone(), shift(val.clone(), age));
            }
        }
        let mut next = SNode::from_value(&v, node.born)?;
        next.children = std::mem::take(&mut node.children);
        *node = next;
        Ok(())
    }

    /// Remove a node (and its children) and the edges that touch them.
    pub fn remove(&mut self, id: &str) -> Result<(), Error> {
        fn take(v: &mut Vec<SNode>, id: &str) -> bool {
            if let Some(i) = v.iter().position(|n| n.id == id) {
                v.remove(i);
                return true;
            }
            v.iter_mut().any(|n| take(&mut n.children, id))
        }
        if !take(&mut self.nodes, id) {
            return err(format!("unknown node \"{id}\""));
        }
        let mut alive = HashSet::new();
        self.visit(&mut |n, _| {
            alive.insert(n.id.clone());
        });
        self.edges.retain(|e| alive.contains(&e.from) && alive.contains(&e.to));
        Ok(())
    }

    /// Add an edge from JSON.
    pub fn add_edge(&mut self, v: &Value) -> Result<(), Error> {
        let e = Edge::from_value(v, "edge")?;
        self.insert_edge(e)
    }

    /// Remove an edge.
    pub fn remove_edge(&mut self, from: &str, to: &str) -> Result<(), Error> {
        let before = self.edges.len();
        self.edges.retain(|e| !(e.from == from && e.to == to));
        if self.edges.len() == before {
            return err(format!("unknown edge \"{from}->{to}\""));
        }
        Ok(())
    }
}

/// Delay keyframes (and follow timings) by `age` seconds so they start now.
pub fn shift(v: Value, age: f64) -> Value {
    if age <= 0.0 {
        return v;
    }
    match v {
        Value::Object(mut o) if o.contains_key("keys") || o.contains_key("duration") => {
            let d = o.get("delay").and_then(Value::as_f64).unwrap_or(0.0);
            o.insert("delay".into(), Value::from(d + age));
            Value::Object(o)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse_err(json: &str) -> String {
        Scene::parse(json).unwrap_err().0
    }

    #[test]
    fn structure_errors_name_the_problem() {
        let e = parse_err(r#"{"nodes":[{"id":"a","type":"rectt","x":0,"y":0}]}"#);
        assert!(e.starts_with("node \"a\": unknown type \"rectt\"; expected one of rect, circle"), "{e}");
        let e = parse_err(r#"{"nodes":[{"id":"a","type":"rect","x":0,"y":0,"w":1,"h":1,"colour":"red"}]}"#);
        assert!(e.starts_with("node \"a\": \"colour\" does not apply to rect; it accepts x, y, w, h, r"), "{e}");
        assert_eq!(parse_err(r#"{"nodes":[{"id":"a","type":"rect","x":0,"y":0,"w":1}]}"#), "node \"a\": rect needs \"h\" (required: x, y, w, h)");
        let e = parse_err(r#"{"nodes":[{"id":"a","type":"globe","x":0,"y":0,"r":5}]}"#);
        assert!(e.contains("globe type was removed"), "{e}");
        let e = parse_err(r#"{"nodes":[],"behaviors":[]}"#);
        assert!(e.contains("behaviors were removed"), "{e}");
        let e = parse_err(r#"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5},{"id":"a","type":"circle","x":0,"y":0,"r":5}]}"#);
        assert_eq!(e, "duplicate node id \"a\"");
        assert_eq!(parse_err(r#"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5}],"edges":[["a","w9"]]}"#), "edge a->w9: unknown node \"w9\"");
        assert_eq!(parse_err(r#"{"op":"patch"}"#), "expected op \"scene\", got \"patch\"");
        let e = parse_err(r#"{"nodes":[{"id":"s","type":"shader","x":0,"y":0,"w":5,"h":5}]}"#);
        assert!(e.contains("exactly one of"), "{e}");
    }

    #[test]
    fn caps_node_count() {
        let nodes: Vec<String> = (0..=MAX_NODES).map(|i| format!(r#"{{"id":"n{i}","type":"circle","x":0,"y":0,"r":1}}"#)).collect();
        let e = parse_err(&format!(r#"{{"nodes":[{}]}}"#, nodes.join(",")));
        assert!(e.starts_with("scene has 501 nodes; the limit is 500"), "{e}");
    }

    #[test]
    fn edits() {
        let mut s = Scene::parse(r#"{"nodes":[{"id":"g","type":"group","children":[{"id":"c","type":"circle","x":5,"y":5,"r":2}]},
            {"id":"q","type":"rect","x":0,"y":0,"w":10,"h":10}],"edges":[["c","q"]]}"#)
        .unwrap();
        s.patch("c", json!({"r": 9, "x": {"keys":[[0,0],[1,10]]}}).as_object().unwrap(), 3.0).unwrap();
        let c = s.find("c").unwrap();
        assert_eq!(c.props["r"], json!(9));
        assert_eq!(c.props["x"]["delay"], json!(3.0), "keys in a patch start now");
        s.patch("q", json!({"label": null}).as_object().unwrap(), 0.0).unwrap();
        assert!(s.patch("q", json!({"type": "circle"}).as_object().unwrap(), 0.0).is_err());
        s.add(SNode::from_value(&json!({"id":"d","type":"circle","x":1,"y":1,"r":1}), 0.0).unwrap(), Some("g")).unwrap();
        assert_eq!(s.find("g").unwrap().children.len(), 2);
        assert!(s.add(SNode::from_value(&json!({"id":"e","type":"circle","x":1,"y":1,"r":1}), 0.0).unwrap(), Some("q")).is_err());
        s.remove("g").unwrap();
        assert!(s.edges.is_empty() && s.find("d").is_none());
        let round = Scene::from_value(&s.to_value(), 0.0).unwrap();
        assert_eq!(round.nodes.len(), s.nodes.len());
    }
}
