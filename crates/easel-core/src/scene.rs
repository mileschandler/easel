//! Scene model: parsing, validation, structural edits and the plain-text summary.
//!
//! A scene is what an agent sends with `{"op":"scene", ...}`: nodes, edges between
//! nodes, and behaviors (stored here, run by the animation engine in M2).
//! Every error is one line that names the node or edge at fault, so an agent can fix it.

use std::collections::HashSet;
use std::fmt;

use resvg::tiny_skia::{Path, PathBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::anim::BehaviorSpec;
use crate::color::{parse_paint, Paint, Theme};

pub const DEFAULT_CANVAS: (f32, f32) = (800.0, 450.0);
/// Most nodes a scene may hold, children included. Errors instead of slowing down.
pub const MAX_NODES: usize = 500;

#[derive(Debug, Clone, PartialEq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn err<T>(msg: impl Into<String>) -> Result<T, Error> {
    Err(Error(msg.into()))
}

// ------------------------------------------------------------------ node spec (as written)

/// A node exactly as the agent wrote it. Unknown props are rejected.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSpec {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    #[serde(default)]
    pub w: Option<f32>,
    #[serde(default)]
    pub h: Option<f32>,
    #[serde(default)]
    pub r: Option<f32>,
    #[serde(default)]
    pub x2: Option<f32>,
    #[serde(default)]
    pub y2: Option<f32>,
    #[serde(default)]
    pub fill: Option<String>,
    #[serde(default)]
    pub stroke: Option<String>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub opacity: Option<f32>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub z: Option<i32>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default)]
    pub align: Option<String>,
    #[serde(default)]
    pub arrow: Option<bool>,
    #[serde(default)]
    pub d: Option<String>,
    #[serde(default)]
    pub src: Option<String>,
    #[serde(default)]
    pub svg: Option<String>,
    #[serde(default)]
    pub lon: Option<f32>,
    #[serde(default)]
    pub lat: Option<f32>,
    #[serde(default)]
    pub texture: Option<String>,
    /// Degrees clockwise about the node's centre (or origin, for paths and groups).
    #[serde(default)]
    pub rotate: Option<f32>,
    /// Uniform scale about the same point.
    #[serde(default)]
    pub scale: Option<f32>,
    #[serde(default)]
    pub children: Option<Vec<NodeSpec>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rect,
    Circle,
    Line,
    Path,
    Text,
    Group,
    Image,
    Svg,
    Globe,
}

impl Kind {
    pub const ALL: &'static [(&'static str, Kind)] = &[
        ("rect", Kind::Rect),
        ("circle", Kind::Circle),
        ("line", Kind::Line),
        ("path", Kind::Path),
        ("text", Kind::Text),
        ("group", Kind::Group),
        ("image", Kind::Image),
        ("svg", Kind::Svg),
        ("globe", Kind::Globe),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(_, k)| *k == self).unwrap().0
    }

    /// Props this kind requires, and the extra props it accepts.
    /// Every kind also accepts id, type, label, z and opacity.
    fn props(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Kind::Rect => (&["x", "y", "w", "h"], &["r", "fill", "stroke", "width", "size", "rotate", "scale"]),
            Kind::Circle => (&["x", "y", "r"], &["fill", "stroke", "width", "size", "rotate", "scale"]),
            Kind::Line => (&["x", "y", "x2", "y2"], &["stroke", "width", "arrow", "rotate", "scale"]),
            Kind::Path => (&["d"], &["x", "y", "fill", "stroke", "width", "rotate", "scale"]),
            Kind::Text => (&["x", "y"], &["text", "size", "align", "fill", "scale"]),
            Kind::Group => (&["children"], &["x", "y", "rotate", "scale"]),
            Kind::Image => (&["x", "y", "src"], &["w", "h", "rotate", "scale"]),
            Kind::Svg => (&["x", "y", "svg"], &["w", "h", "rotate", "scale"]),
            Kind::Globe => (&["x", "y", "r"], &["lon", "lat", "texture", "fill", "stroke", "width", "size", "scale"]),
        }
    }

    /// Whether this kind has `prop` (required, optional, or common to all kinds).
    pub fn accepts(self, prop: &str) -> bool {
        let (req, opt) = self.props();
        req.contains(&prop) || opt.contains(&prop) || matches!(prop, "label" | "z" | "opacity")
    }
}

impl NodeSpec {
    /// Names of the optional props that are set, for "does not apply" checks.
    fn set_props(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        macro_rules! check {
            ($($f:ident),*) => { $( if self.$f.is_some() { v.push(stringify!($f)); } )* };
        }
        check!(x, y, w, h, r, x2, y2, fill, stroke, width, text, size, align, arrow, d, src, svg, lon, lat, texture, rotate, scale, children);
        v
    }
}

// ------------------------------------------------------------------ validated node

/// A validated node. `spec` keeps what the agent wrote; the rest is parsed from it.
#[derive(Debug, Clone)]
pub struct Node {
    pub spec: NodeSpec,
    pub kind: Kind,
    pub fill: Option<Paint>,
    pub stroke: Option<Paint>,
    pub opacity: f32,
    pub z: i32,
    /// Parsed path data, for `path` nodes.
    pub path: Option<Path>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn id(&self) -> &str {
        &self.spec.id
    }

    /// Text shown on or for the node: `text` for text nodes, otherwise `label`.
    pub fn caption(&self) -> Option<&str> {
        self.spec.text.as_deref().or(self.spec.label.as_deref())
    }

    pub fn from_spec(spec: NodeSpec) -> Result<Node, Error> {
        let at = |msg: String| Error(format!("node \"{}\": {msg}", spec.id));
        if spec.id.trim().is_empty() {
            return err("node with empty id: every node needs a non-empty \"id\"");
        }
        if spec.id.contains("->") || spec.id.starts_with("edge:") || spec.id.chars().any(char::is_whitespace) {
            return Err(at("ids may not contain whitespace or \"->\", or start with \"edge:\"".into()));
        }
        let kind = Kind::ALL
            .iter()
            .find(|(n, _)| *n == spec.kind)
            .map(|(_, k)| *k)
            .ok_or_else(|| {
                let names: Vec<&str> = Kind::ALL.iter().map(|(n, _)| *n).collect();
                at(format!("unknown type \"{}\"; expected one of {}", spec.kind, names.join(", ")))
            })?;

        let (required, optional) = kind.props();
        let set = spec.set_props();
        for p in required {
            if !set.contains(p) {
                return Err(at(format!("{} needs \"{p}\" (required: {})", kind.name(), required.join(", "))));
            }
        }
        for p in &set {
            if !required.contains(p) && !optional.contains(p) {
                let mut ok: Vec<&str> = required.iter().chain(optional.iter()).copied().collect();
                ok.extend(["label", "z", "opacity"]);
                return Err(at(format!("\"{p}\" does not apply to {}; it accepts {}", kind.name(), ok.join(", "))));
            }
        }
        if kind == Kind::Text && spec.text.is_none() && spec.label.is_none() {
            return Err(at("text needs \"text\" (or \"label\")".into()));
        }

        // numbers
        let nums = [
            ("x", spec.x), ("y", spec.y), ("w", spec.w), ("h", spec.h), ("r", spec.r), ("x2", spec.x2),
            ("y2", spec.y2), ("width", spec.width), ("opacity", spec.opacity), ("size", spec.size),
            ("lon", spec.lon), ("lat", spec.lat), ("rotate", spec.rotate), ("scale", spec.scale),
        ];
        for (name, v) in nums {
            if let Some(v) = v {
                if !v.is_finite() {
                    return Err(at(format!("\"{name}\" must be a finite number")));
                }
                if matches!(name, "w" | "h" | "r" | "width" | "size") && v < 0.0 {
                    return Err(at(format!("\"{name}\" must not be negative (got {v})")));
                }
            }
        }
        if spec.scale.is_some_and(|s| s <= 0.0) {
            return Err(at("\"scale\" must be greater than 0".into()));
        }
        let opacity = spec.opacity.unwrap_or(1.0);
        if !(0.0..=1.0).contains(&opacity) {
            return Err(at(format!("\"opacity\" must be between 0 and 1 (got {opacity})")));
        }
        if let Some(a) = &spec.align {
            if !matches!(a.as_str(), "left" | "center" | "right") {
                return Err(at(format!("\"align\" must be left, center or right (got \"{a}\")")));
            }
        }
        if let Some(lat) = spec.lat {
            if !(-90.0..=90.0).contains(&lat) {
                return Err(at(format!("\"lat\" must be between -90 and 90 (got {lat})")));
            }
        }

        let paint = |v: &Option<String>| v.as_deref().map(parse_paint).transpose().map_err(&at);
        let fill = paint(&spec.fill)?;
        let stroke = paint(&spec.stroke)?;

        let path = match &spec.d {
            Some(d) => Some(parse_path(d).map_err(at)?),
            None => None,
        };
        if kind == Kind::Svg {
            let s = spec.svg.as_deref().unwrap_or_default();
            if !s.trim_start().starts_with('<') {
                return Err(at("\"svg\" must be inline SVG markup starting with <svg".into()));
            }
        }

        let children = match &spec.children {
            Some(cs) => cs.iter().cloned().map(Node::from_spec).collect::<Result<Vec<_>, _>>()?,
            None => Vec::new(),
        };

        Ok(Node {
            kind,
            fill,
            stroke,
            opacity,
            z: spec.z.unwrap_or(0),
            path,
            children,
            spec,
        })
    }

    fn count(&self) -> usize {
        1 + self.children.iter().map(Node::count).sum::<usize>()
    }

    fn visit<'a>(&'a self, ox: f32, oy: f32, f: &mut dyn FnMut(&'a Node, f32, f32)) {
        f(self, ox, oy);
        if self.kind == Kind::Group {
            let (gx, gy) = (ox + self.spec.x.unwrap_or(0.0), oy + self.spec.y.unwrap_or(0.0));
            for c in &self.children {
                c.visit(gx, gy, f);
            }
        }
    }
}

/// Parse SVG path data ("M 0 0 L 10 10 Z", arcs and relative commands included).
pub fn parse_path(d: &str) -> Result<Path, String> {
    use svgtypes::SimplePathSegment as S;
    let mut pb = PathBuilder::new();
    for seg in svgtypes::SimplifyingPathParser::from(d) {
        match seg.map_err(|e| format!("bad path data \"{}\": {e}", short(d)))? {
            S::MoveTo { x, y } => pb.move_to(x as f32, y as f32),
            S::LineTo { x, y } => pb.line_to(x as f32, y as f32),
            S::CurveTo { x1, y1, x2, y2, x, y } => {
                pb.cubic_to(x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32)
            }
            S::Quadratic { x1, y1, x, y } => pb.quad_to(x1 as f32, y1 as f32, x as f32, y as f32),
            S::ClosePath => pb.close(),
        }
    }
    pb.finish().ok_or_else(|| format!("bad path data \"{}\": draws nothing", short(d)))
}

fn short(s: &str) -> String {
    if s.chars().count() > 40 {
        format!("{}…", s.chars().take(40).collect::<String>())
    } else {
        s.to_string()
    }
}

// ------------------------------------------------------------------ edges and behaviors

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub stroke: Option<Paint>,
    pub width: Option<f32>,
    pub arrow: bool,
}

impl Edge {
    /// The edge's id as used in targets: "from->to".
    pub fn id(&self) -> String {
        format!("{}->{}", self.from, self.to)
    }

    pub fn from_value(v: &Value, at: &str) -> Result<Edge, Error> {
        let shape = || Error(format!("{at}: an edge is [\"from\",\"to\"] or {{\"from\":..,\"to\":..}}"));
        match v {
            Value::Array(a) => match a.as_slice() {
                [Value::String(f), Value::String(t)] => Ok(Edge {
                    from: f.clone(),
                    to: t.clone(),
                    label: None,
                    stroke: None,
                    width: None,
                    arrow: true,
                }),
                _ => Err(shape()),
            },
            Value::Object(o) => {
                for k in o.keys() {
                    if !matches!(k.as_str(), "from" | "to" | "label" | "stroke" | "width" | "arrow" | "op" | "remove") {
                        return err(format!("{at}: unknown edge prop \"{k}\"; edges accept from, to, label, stroke, width, arrow"));
                    }
                }
                let s = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
                let (Some(from), Some(to)) = (s("from"), s("to")) else { return Err(shape()) };
                let stroke = s("stroke")
                    .map(|c| parse_paint(&c))
                    .transpose()
                    .map_err(|e| Error(format!("{at}: {e}")))?;
                let width = match o.get("width") {
                    None | Some(Value::Null) => None,
                    Some(w) => Some(w.as_f64().filter(|w| *w >= 0.0).ok_or_else(|| Error(format!("{at}: \"width\" must be a non-negative number")))? as f32),
                };
                let arrow = match o.get("arrow") {
                    None | Some(Value::Null) => true,
                    Some(Value::Bool(b)) => *b,
                    Some(_) => return err(format!("{at}: \"arrow\" must be true or false")),
                };
                Ok(Edge { from, to, label: s("label"), stroke, width, arrow })
            }
            _ => Err(shape()),
        }
    }
}

/// What a behavior or one-shot event acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Node(String),
    Edge(String, String),
}

impl Target {
    pub fn parse(s: &str) -> Target {
        match s.strip_prefix("edge:").and_then(|e| e.split_once("->")) {
            Some((f, t)) => Target::Edge(f.to_string(), t.to_string()),
            None => Target::Node(s.to_string()),
        }
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Target::Node(id) => f.write_str(id),
            Target::Edge(a, b) => write!(f, "edge:{a}->{b}"),
        }
    }
}

/// A behavior attached to a target: run by the [`crate::anim::Animator`].
#[derive(Debug, Clone, PartialEq)]
pub struct Behavior {
    pub on: Target,
    /// Behavior name: spin, pulse, tween, follow, emit or flash.
    pub name: String,
    /// Parameters as written, for the summary.
    pub params: Value,
    pub spec: BehaviorSpec,
}

pub const BEHAVIORS: &[&str] = &["spin", "pulse", "tween", "follow", "emit", "flash"];

impl Behavior {
    pub fn from_value(v: &Value, at: &str) -> Result<Behavior, Error> {
        let o = v.as_object().ok_or_else(|| Error(format!("{at}: a behavior is an object like {{\"on\":\"id\",\"pulse\":{{}}}}")))?;
        let on = o
            .get("on")
            .and_then(Value::as_str)
            .ok_or_else(|| Error(format!("{at}: missing \"on\" (a node id or \"edge:a->b\")")))?;
        let names: Vec<&String> = o.keys().filter(|k| k.as_str() != "on").collect();
        let [name] = names.as_slice() else {
            return err(format!("{at}: give exactly one behavior, one of {}", BEHAVIORS.join(", ")));
        };
        if !BEHAVIORS.contains(&name.as_str()) {
            return err(format!("{at}: unknown behavior \"{name}\"; expected one of {}", BEHAVIORS.join(", ")));
        }
        let params = o[name.as_str()].clone();
        let spec = BehaviorSpec::parse(name, &params, at)?;
        Ok(Behavior { on: Target::parse(on), name: name.to_string(), params, spec })
    }
}

// ------------------------------------------------------------------ scene

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneSpec {
    #[serde(default)]
    op: Option<String>,
    #[serde(default)]
    canvas: Option<[f32; 2]>,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    nodes: Vec<NodeSpec>,
    #[serde(default)]
    edges: Vec<Value>,
    #[serde(default)]
    behaviors: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct Scene {
    /// Logical canvas size; coordinates are in this space, origin top-left.
    pub canvas: (f32, f32),
    pub background: Paint,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub behaviors: Vec<Behavior>,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            canvas: DEFAULT_CANVAS,
            background: Paint::Color(Theme::get("bg")),
            nodes: Vec::new(),
            edges: Vec::new(),
            behaviors: Vec::new(),
        }
    }
}

/// Deserialize with a path to the failing field ("nodes[2].colour: unknown field ...").
fn from_json<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, Error> {
    let de = &mut serde_json::Deserializer::from_str(json);
    serde_path_to_error::deserialize(de).map_err(|e| {
        let path = e.path().to_string();
        let inner = e.into_inner().to_string();
        if path == "." || path.is_empty() {
            Error(inner)
        } else {
            Error(format!("{path}: {inner}"))
        }
    })
}

impl Scene {
    /// Parse and validate a scene document (`{"op":"scene", ...}`; `op` may be left out).
    pub fn parse(json: &str) -> Result<Scene, Error> {
        let spec: SceneSpec = from_json(json)?;
        if let Some(op) = &spec.op {
            if op != "scene" {
                return err(format!("expected op \"scene\", got \"{op}\""));
            }
        }
        let canvas = match spec.canvas {
            Some([w, h]) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => (w, h),
            Some(c) => return err(format!("canvas must be [width, height] with positive numbers (got {c:?})")),
            None => DEFAULT_CANVAS,
        };
        let background = match &spec.background {
            Some(b) => parse_paint(b).map_err(|e| Error(format!("background: {e}")))?,
            None => Paint::Color(Theme::get("bg")),
        };
        let nodes = spec.nodes.into_iter().map(Node::from_spec).collect::<Result<Vec<_>, _>>()?;
        let mut scene = Scene { canvas, background, nodes, edges: Vec::new(), behaviors: Vec::new() };
        scene.check_nodes()?;
        for (i, e) in spec.edges.iter().enumerate() {
            let edge = Edge::from_value(e, &format!("edges[{i}]"))?;
            scene.insert_edge(edge)?;
        }
        for (i, b) in spec.behaviors.iter().enumerate() {
            let beh = Behavior::from_value(b, &format!("behaviors[{i}]"))?;
            beh.spec.check_target(&scene, &beh.on, &format!("behaviors[{i}]"))?;
            scene.behaviors.push(beh);
        }
        Ok(scene)
    }

    /// Ids must be unique across the whole tree; the node count is capped.
    fn check_nodes(&self) -> Result<(), Error> {
        let total: usize = self.nodes.iter().map(Node::count).sum();
        if total > MAX_NODES {
            return err(format!("scene has {total} nodes; the limit is {MAX_NODES}. Group or summarise instead"));
        }
        let mut seen = HashSet::new();
        let mut dup = None;
        self.visit(&mut |n, _, _| {
            if !seen.insert(n.id().to_string()) && dup.is_none() {
                dup = Some(n.id().to_string());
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

    /// Visit every node depth-first with the offset its parent groups add.
    pub fn visit<'a>(&'a self, f: &mut dyn FnMut(&'a Node, f32, f32)) {
        for n in &self.nodes {
            n.visit(0.0, 0.0, f);
        }
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        self.find_with_offset(id).map(|(n, _, _)| n)
    }

    /// A node and the offset (from enclosing groups) to add to its x/y.
    pub fn find_with_offset(&self, id: &str) -> Option<(&Node, f32, f32)> {
        let mut hit = None;
        self.visit(&mut |n, ox, oy| {
            if hit.is_none() && n.id() == id {
                hit = Some((n, ox, oy));
            }
        });
        hit
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Node> {
        fn walk<'a>(nodes: &'a mut [Node], id: &str) -> Option<&'a mut Node> {
            for n in nodes {
                if n.spec.id == id {
                    return Some(n);
                }
                if let Some(hit) = walk(&mut n.children, id) {
                    return Some(hit);
                }
            }
            None
        }
        walk(&mut self.nodes, id)
    }

    /// Remove an edge (and behaviors on it).
    pub fn remove_edge(&mut self, from: &str, to: &str) -> Result<(), Error> {
        let before = self.edges.len();
        self.edges.retain(|e| !(e.from == from && e.to == to));
        if self.edges.len() == before {
            return err(format!("unknown edge \"{from}->{to}\""));
        }
        self.behaviors.retain(|b| b.on != Target::Edge(from.to_string(), to.to_string()));
        Ok(())
    }

    pub fn edge(&self, from: &str, to: &str) -> Option<&Edge> {
        self.edges.iter().find(|e| e.from == from && e.to == to)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.iter().map(Node::count).sum()
    }

    // -------------------------------------------------------------- structural edits

    /// Add a top-level node. On error the scene is unchanged.
    pub fn add(&mut self, spec: NodeSpec) -> Result<(), Error> {
        let node = Node::from_spec(spec)?;
        let mut next = self.clone();
        next.nodes.push(node);
        next.check_nodes()?;
        *self = next;
        Ok(())
    }

    /// Change some props of a node. A `null` value clears a prop; `id` and `type` can't change.
    pub fn patch(&mut self, id: &str, props: &Map<String, Value>) -> Result<(), Error> {
        let Some(node) = self.find(id) else { return err(format!("unknown node \"{id}\"")) };
        let mut v = serde_json::to_value(&node.spec).expect("spec serializes");
        let obj = v.as_object_mut().unwrap();
        for (k, val) in props {
            if k == "op" || k == "id" {
                continue;
            }
            if k == "type" {
                return err(format!("node \"{id}\": \"type\" can't be patched; remove and add the node instead"));
            }
            obj.insert(k.clone(), val.clone());
        }
        let spec: NodeSpec = from_json(&v.to_string()).map_err(|e| Error(format!("node \"{id}\": {e}")))?;
        let new = Node::from_spec(spec)?;
        let mut next = self.clone();
        replace_node(&mut next.nodes, id, new);
        next.check_nodes()?;
        *self = next;
        Ok(())
    }

    /// Remove a node (and its children), plus edges and behaviors that refer to it.
    pub fn remove(&mut self, id: &str) -> Result<(), Error> {
        if self.find(id).is_none() {
            return err(format!("unknown node \"{id}\""));
        }
        remove_node(&mut self.nodes, id);
        let alive = |s: &str, scene: &Scene| scene.find(s).is_some();
        let snapshot = self.clone();
        self.edges.retain(|e| alive(&e.from, &snapshot) && alive(&e.to, &snapshot));
        self.behaviors.retain(|b| match &b.on {
            Target::Node(n) => alive(n, &snapshot),
            Target::Edge(a, c) => alive(a, &snapshot) && alive(c, &snapshot),
        });
        Ok(())
    }

    pub fn add_edge(&mut self, v: &Value) -> Result<(), Error> {
        let e = Edge::from_value(v, "edge")?;
        self.insert_edge(e)
    }

    // -------------------------------------------------------------- summary

    /// Plain-text description of the scene, for agents and logs.
    pub fn summary(&self) -> String {
        let mut s = format!("scene {}x{}: {} nodes, {} edges", self.canvas.0, self.canvas.1, self.node_count(), self.edges.len());
        if !self.behaviors.is_empty() {
            s += &format!(", {} behaviors", self.behaviors.len());
        }
        s.push('\n');
        self.visit(&mut |n, ox, oy| {
            let depth = if ox != 0.0 || oy != 0.0 { "    " } else { "  " };
            let mut line = format!("{depth}{} {}", n.id(), n.kind.name());
            if let Some(c) = n.caption() {
                line += &format!(" \"{c}\"");
            }
            if let (Some(x), Some(y)) = (n.spec.x, n.spec.y) {
                line += &format!(" at ({}, {})", x + ox, y + oy);
            }
            if let (Some(w), Some(h)) = (n.spec.w, n.spec.h) {
                line += &format!(" size {w}x{h}");
            } else if let Some(r) = n.spec.r.filter(|_| n.kind != Kind::Rect) {
                line += &format!(" r {r}");
            }
            if n.kind == Kind::Group {
                line += &format!(" ({} children)", n.children.len());
            }
            if let Some(r) = n.spec.rotate.filter(|r| *r != 0.0) {
                line += &format!(" rotate {r}");
            }
            if n.opacity < 1.0 {
                line += &format!(" opacity {}", n.opacity);
            }
            s += &line;
            s.push('\n');
        });
        if !self.edges.is_empty() {
            let es: Vec<String> = self
                .edges
                .iter()
                .map(|e| match &e.label {
                    Some(l) => format!("{} \"{l}\"", e.id()),
                    None => e.id(),
                })
                .collect();
            s += &format!("  edges: {}\n", es.join(", "));
        }
        for b in &self.behaviors {
            s += &format!("  behavior: {} on {} {}\n", b.name, b.on, b.params);
        }
        s
    }
}

fn replace_node(nodes: &mut [Node], id: &str, new: Node) -> bool {
    for n in nodes.iter_mut() {
        if n.id() == id {
            *n = new;
            return true;
        }
        if replace_node(&mut n.children, id, new.clone()) {
            // keep the group's spec in step with its children
            n.spec.children = Some(n.children.iter().map(|c| c.spec.clone()).collect());
            return true;
        }
    }
    false
}

fn remove_node(nodes: &mut Vec<Node>, id: &str) -> bool {
    if let Some(i) = nodes.iter().position(|n| n.id() == id) {
        nodes.remove(i);
        return true;
    }
    for n in nodes.iter_mut() {
        if remove_node(&mut n.children, id) {
            n.spec.children = Some(n.children.iter().map(|c| c.spec.clone()).collect());
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const PACKETS: &str = r#"{"op":"scene","nodes":[
 {"id":"prod","type":"rect","x":40,"y":200,"w":120,"h":50,"label":"producer"},
 {"id":"q","type":"rect","x":300,"y":200,"w":120,"h":50,"label":"queue (0)"},
 {"id":"w1","type":"rect","x":600,"y":100,"w":120,"h":50,"label":"worker 1"},
 {"id":"w2","type":"rect","x":600,"y":300,"w":120,"h":50,"label":"worker 2"}],
 "edges":[["prod","q"],["q","w1"],["q","w2"]],
 "behaviors":[{"on":"edge:prod->q","emit":{"rate":4,"shape":"dot"}}]}"#;

    fn parse_err(json: &str) -> String {
        Scene::parse(json).unwrap_err().0
    }

    #[test]
    fn parses_handoff_packet_example() {
        let s = Scene::parse(PACKETS).unwrap();
        assert_eq!(s.nodes.len(), 4);
        assert_eq!(s.edges.iter().map(Edge::id).collect::<Vec<_>>(), ["prod->q", "q->w1", "q->w2"]);
        assert_eq!(s.behaviors[0].on, Target::Edge("prod".into(), "q".into()));
        assert_eq!(s.behaviors[0].name, "emit");
        let sum = s.summary();
        assert!(sum.starts_with("scene 800x450: 4 nodes, 3 edges, 1 behaviors"), "{sum}");
        assert!(sum.contains("q rect \"queue (0)\" at (300, 200) size 120x50"), "{sum}");
    }

    #[test]
    fn errors_name_the_problem() {
        let e = parse_err(r#"{"nodes":[{"id":"a","type":"rectt","x":0,"y":0}]}"#);
        assert!(e.starts_with("node \"a\": unknown type \"rectt\"; expected one of rect, circle"), "{e}");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"rect","x":0,"y":0,"w":1,"h":1,"colour":"red"}]}"#);
        assert!(e.starts_with("nodes[0].colour: unknown field `colour`"), "{e}");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"rect","x":0,"y":0,"w":1}]}"#);
        assert_eq!(e, "node \"a\": rect needs \"h\" (required: x, y, w, h)");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5,"d":"M0 0"}]}"#);
        assert!(e.starts_with("node \"a\": \"d\" does not apply to circle"), "{e}");

        let e = parse_err(r##"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5,"fill":"#ggg"}]}"##);
        assert!(e.starts_with("node \"a\": bad color \"#ggg\""), "{e}");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"path","d":"M 0 0 L"}]}"#);
        assert!(e.starts_with("node \"a\": bad path data"), "{e}");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5},{"id":"a","type":"circle","x":0,"y":0,"r":5}]}"#);
        assert_eq!(e, "duplicate node id \"a\"");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5}],"edges":[["a","w9"]]}"#);
        assert_eq!(e, "edge a->w9: unknown node \"w9\"");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5}],"behaviors":[{"on":"a","wobble":{}}]}"#);
        assert!(e.starts_with("behaviors[0]: unknown behavior \"wobble\""), "{e}");

        let e = parse_err(r#"{"nodes":[{"id":"a","type":"circle","x":0,"y":0,"r":5,"opacity":2}]}"#);
        assert_eq!(e, "node \"a\": \"opacity\" must be between 0 and 1 (got 2)");

        let e = parse_err(r#"{"op":"patch"}"#);
        assert_eq!(e, "expected op \"scene\", got \"patch\"");
    }

    #[test]
    fn caps_node_count() {
        let nodes: Vec<String> = (0..=MAX_NODES)
            .map(|i| format!(r#"{{"id":"n{i}","type":"circle","x":0,"y":0,"r":1}}"#))
            .collect();
        let e = parse_err(&format!(r#"{{"nodes":[{}]}}"#, nodes.join(",")));
        assert!(e.starts_with("scene has 501 nodes; the limit is 500"), "{e}");
    }

    #[test]
    fn group_children_are_found_with_offsets_and_ids_are_global() {
        let s = Scene::parse(r#"{"nodes":[{"id":"g","type":"group","x":10,"y":20,"children":[
            {"id":"c","type":"circle","x":5,"y":5,"r":2}]}],"edges":[]}"#)
        .unwrap();
        let (n, ox, oy) = s.find_with_offset("c").unwrap();
        assert_eq!((n.id(), ox, oy), ("c", 10.0, 20.0));
        let e = parse_err(r#"{"nodes":[{"id":"c","type":"circle","x":0,"y":0,"r":1},{"id":"g","type":"group","children":[
            {"id":"c","type":"circle","x":5,"y":5,"r":2}]}]}"#);
        assert_eq!(e, "duplicate node id \"c\"");
    }

    #[test]
    fn patch_add_remove() {
        let mut s = Scene::parse(PACKETS).unwrap();
        let p: Map<String, Value> = serde_json::from_str(r#"{"op":"patch","id":"q","label":"queue (17)"}"#).unwrap();
        s.patch("q", &p).unwrap();
        assert_eq!(s.find("q").unwrap().spec.label.as_deref(), Some("queue (17)"));

        // a bad patch leaves the scene unchanged
        let bad: Map<String, Value> = serde_json::from_str(r##"{"fill":"#zzz"}"##).unwrap();
        assert!(s.patch("q", &bad).unwrap_err().0.contains("bad color"));
        assert_eq!(s.find("q").unwrap().fill, None);
        assert_eq!(s.patch("w9", &p).unwrap_err().0, "unknown node \"w9\"");

        let clear: Map<String, Value> = serde_json::from_str(r#"{"label":null}"#).unwrap();
        s.patch("q", &clear).unwrap();
        assert_eq!(s.find("q").unwrap().spec.label, None);

        s.add(serde_json::from_str(r#"{"id":"w3","type":"rect","x":600,"y":380,"w":120,"h":50}"#).unwrap()).unwrap();
        s.add_edge(&serde_json::json!(["q", "w3"])).unwrap();
        assert_eq!(s.add_edge(&serde_json::json!(["q", "w3"])).unwrap_err().0, "duplicate edge q->w3");

        s.remove("q").unwrap();
        assert!(s.edges.is_empty(), "edges touching q go with it");
        assert!(s.behaviors.is_empty(), "behaviors on edges touching q go with it");
    }

    #[test]
    fn patches_a_child_inside_a_group() {
        let mut s = Scene::parse(r#"{"nodes":[{"id":"g","type":"group","children":[
            {"id":"c","type":"circle","x":5,"y":5,"r":2}]}]}"#)
        .unwrap();
        let p: Map<String, Value> = serde_json::from_str(r#"{"r":9}"#).unwrap();
        s.patch("c", &p).unwrap();
        assert_eq!(s.find("c").unwrap().spec.r, Some(9.0));
        assert_eq!(s.nodes[0].spec.children.as_ref().unwrap()[0].r, Some(9.0));
    }
}
