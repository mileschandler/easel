//! Animation engine: owns time, so agents describe motion once and never sit in the frame loop.
//!
//! An [`Animator`] holds the base [`Scene`] (what the agent declared), the running behaviors
//! and the particles in flight. [`Animator::advance`] moves time forward; [`Animator::frame`]
//! returns the scene as it looks right now, ready for the [`crate::Renderer`].
//!
//! Time is in milliseconds. Driving it with a fixed step and a fixed seed gives identical
//! frames on every run, which the tests rely on.

pub mod ops;
pub mod path;
pub mod script;
pub mod spec;

use serde_json::Value;

use crate::color::{Paint, Rgba, Theme};
use crate::geometry::edge_endpoints;
use crate::scene::{Kind, Node, NodeSpec, Scene, Target};
pub use ops::Reply;
pub use path::Polyline;
pub use script::Script;
pub use spec::{BehaviorSpec, Ease, EmitSpec, FollowPath, Shape, Then, Travel, TweenValue, MAX_PARTICLES};

/// Particles draw above everything else.
const PARTICLE_Z: i32 = 1_000_000;

/// A behavior that is running.
#[derive(Clone, Debug)]
struct Active {
    on: Target,
    name: String,
    params: Value,
    spec: BehaviorSpec,
    /// When it started, ms.
    start: f64,
    /// Emitters: when the next particle is due.
    next_spawn: f64,
    /// Tweens: the value it started from.
    from: Option<TweenValue>,
}

#[derive(Clone, Debug)]
struct Particle {
    from: String,
    to: String,
    birth: f64,
    travel: f64,
    shape: Shape,
    color: Rgba,
    size: f32,
    label: Option<String>,
    then: Vec<Then>,
}

/// Small deterministic PRNG (splitmix64): the same seed gives the same jitter.
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next_f32(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }
}

pub struct Animator {
    scene: Scene,
    t: f64,
    rng: Rng,
    actives: Vec<Active>,
    particles: Vec<Particle>,
    paused: bool,
}

impl Animator {
    pub fn new(scene: Scene, seed: u64) -> Animator {
        let mut a = Animator { scene: Scene::default(), t: 0.0, rng: Rng(seed), actives: Vec::new(), particles: Vec::new(), paused: false };
        a.set_scene(scene);
        a
    }

    /// The base scene: what the agent declared, with finished tweens and follows committed.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn time_ms(&self) -> f64 {
        self.t
    }

    pub fn particle_count(&self) -> usize {
        self.particles.len()
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// True while anything moves. When false, nothing changes until the next op: render 0 fps.
    pub fn is_animating(&self) -> bool {
        !self.paused && (!self.actives.is_empty() || !self.particles.is_empty())
    }

    /// Replace the whole scene. Its behaviors start now; particles in flight are dropped.
    pub fn set_scene(&mut self, mut scene: Scene) {
        let behaviors = std::mem::take(&mut scene.behaviors);
        self.scene = scene;
        self.particles.clear();
        self.actives.clear();
        for b in behaviors {
            self.attach(b.on, b.name, b.params, b.spec);
        }
    }

    fn attach(&mut self, on: Target, name: String, params: Value, spec: BehaviorSpec) {
        // a new behavior of the same kind on the same target replaces the old one
        let replaced = self.actives.iter().position(|a| {
            a.on == on
                && a.name == name
                && match (&a.spec, &spec) {
                    (BehaviorSpec::Tween { prop: p1, .. }, BehaviorSpec::Tween { prop: p2, .. }) => p1 == p2,
                    _ => true,
                }
        });
        let mut from = None;
        if let (BehaviorSpec::Tween { prop, from: given, .. }, Target::Node(id)) = (&spec, &on) {
            // start from what is on screen now, so a replaced tween doesn't jump
            from = given.or_else(|| self.frame().find(id).map(|n| read_prop(n, prop)));
        }
        if let Some(i) = replaced {
            self.actives.remove(i);
        }
        self.actives.push(Active { on, name, params, spec, start: self.t, next_spawn: self.t, from });
    }

    /// Stop behaviors on a target: all of them, or only those named.
    pub fn clear(&mut self, on: &Target, name: Option<&str>) -> usize {
        let before = self.actives.len();
        self.actives.retain(|a| !(a.on == *on && name.is_none_or(|n| n == a.name)));
        before - self.actives.len()
    }

    /// Move time forward by `dt` ms (ignored while paused).
    pub fn advance(&mut self, dt: f64) {
        if self.paused || dt <= 0.0 {
            return;
        }
        let t1 = self.t + dt;
        self.spawn_until(t1);
        self.t = t1;
        self.land_particles();
        self.finish_one_shots();
    }

    /// Advance `frames` fixed steps of `step_ms`: the deterministic clock.
    pub fn step(&mut self, frames: u32, step_ms: f64) {
        for _ in 0..frames {
            self.advance(step_ms);
        }
    }

    fn spawn_until(&mut self, t1: f64) {
        let mut spawned = Vec::new();
        for a in &mut self.actives {
            let (BehaviorSpec::Emit(e), Target::Edge(from, to)) = (&a.spec, &a.on) else { continue };
            if e.rate <= 0.0 {
                continue;
            }
            let Some((p, q)) = self.scene.edge(from, to).and_then(|edge| edge_endpoints(&self.scene, edge)) else { continue };
            let travel = e.travel_ms(dist(p, q)) as f64;
            while a.next_spawn <= t1 {
                let birth = a.next_spawn;
                let jitter = 1.0 + e.jitter * (self.rng.next_f32() * 2.0 - 1.0);
                a.next_spawn += (1000.0 / e.rate as f64 * jitter as f64).max(1.0);
                // after a long gap (pane hidden, paused), skip particles that would already have landed
                if birth + travel > t1 {
                    spawned.push(Particle {
                        from: from.clone(),
                        to: to.clone(),
                        birth,
                        travel,
                        shape: e.shape,
                        color: e.color,
                        size: e.size,
                        label: e.label.clone(),
                        then: Vec::new(),
                    });
                }
            }
        }
        let room = MAX_PARTICLES.saturating_sub(self.particles.len());
        self.particles.extend(spawned.into_iter().take(room));
    }

    fn land_particles(&mut self) {
        let t = self.t;
        let (mut landed, flying): (Vec<Particle>, Vec<Particle>) = std::mem::take(&mut self.particles)
            .into_iter()
            .partition(|p| p.birth + p.travel <= t);
        self.particles = flying;
        landed.sort_by(|a, b| (a.birth + a.travel).total_cmp(&(b.birth + b.travel)));
        for p in landed {
            let arrival = p.birth + p.travel;
            for th in p.then {
                match th {
                    Then::Flash { node, color, ms } => {
                        let id = node.unwrap_or(p.to.clone());
                        if self.scene.find(&id).is_some() {
                            let spec = BehaviorSpec::Flash { color, ms };
                            self.actives.retain(|a| !(a.on == Target::Node(id.clone()) && a.name == "flash"));
                            self.actives.push(Active {
                                on: Target::Node(id),
                                name: "flash".into(),
                                params: Value::Null,
                                spec,
                                start: arrival,
                                next_spawn: 0.0,
                                from: None,
                            });
                        }
                    }
                    Then::Patch { id, props } => {
                        // checked when the emit was sent; a node removed since is simply skipped
                        let _ = self.scene.patch(&id, &props);
                    }
                }
            }
        }
    }

    fn finish_one_shots(&mut self) {
        let t = self.t;
        let mut done = Vec::new();
        self.actives.retain(|a| {
            let end = match &a.spec {
                BehaviorSpec::Tween { ms, .. } | BehaviorSpec::Flash { ms, .. } => Some(*ms),
                BehaviorSpec::Follow { ms, looped: false, .. } => Some(*ms),
                _ => None,
            };
            match end {
                Some(ms) if t - a.start >= ms as f64 => {
                    done.push(a.clone());
                    false
                }
                _ => true,
            }
        });
        for a in done {
            let Target::Node(id) = &a.on else { continue };
            match &a.spec {
                BehaviorSpec::Tween { prop, to, .. } => {
                    let v = match to {
                        TweenValue::Num(n) => Value::from(*n),
                        TweenValue::Color(c) => Value::from(c.to_string()),
                    };
                    let mut m = serde_json::Map::new();
                    m.insert(prop.clone(), v);
                    let _ = self.scene.patch(id, &m);
                }
                BehaviorSpec::Follow { remove: true, .. } => {
                    let _ = self.scene.remove(id);
                    self.prune();
                }
                BehaviorSpec::Follow { path, .. } => {
                    let Some(poly) = self.polyline(path) else { continue };
                    let Some((mut n, ox, oy)) = self.scene.find_with_offset(id).map(|(n, ox, oy)| (n.clone(), ox, oy)) else { continue };
                    place(&mut n, poly.at(1.0), ox, oy);
                    let mut m = serde_json::Map::new();
                    for (k, v) in [("x", n.spec.x), ("y", n.spec.y), ("x2", n.spec.x2), ("y2", n.spec.y2)] {
                        if let Some(v) = v {
                            m.insert(k.into(), Value::from(v));
                        }
                    }
                    let _ = self.scene.patch(id, &m);
                }
                _ => {}
            }
        }
    }

    /// Drop behaviors and particles whose targets are gone.
    fn prune(&mut self) {
        let scene = &self.scene;
        self.actives.retain(|a| {
            let target_ok = match &a.on {
                Target::Node(id) => scene.find(id).is_some(),
                Target::Edge(f, t) => scene.edge(f, t).is_some(),
            };
            let path_ok = match &a.spec {
                BehaviorSpec::Follow { path: FollowPath::Edge(f, t), .. } => scene.edge(f, t).is_some(),
                _ => true,
            };
            target_ok && path_ok
        });
        self.particles.retain(|p| scene.edge(&p.from, &p.to).is_some());
    }

    fn polyline(&self, path: &FollowPath) -> Option<Polyline> {
        match path {
            FollowPath::Edge(f, t) => {
                let e = self.scene.edge(f, t)?;
                let (p, q) = edge_endpoints(&self.scene, e)?;
                Some(Polyline::line(p, q))
            }
            FollowPath::Data(_, p) => Some(Polyline::from_path(p)),
        }
    }

    /// The scene as it looks at the current time: behaviors applied, particles added.
    pub fn frame(&self) -> Scene {
        let mut d = self.scene.clone();
        for a in &self.actives {
            let Target::Node(id) = &a.on else { continue };
            let el = (self.t - a.start).max(0.0) as f32;
            match &a.spec {
                BehaviorSpec::Follow { path, ms, ease, looped, .. } => {
                    let Some(poly) = self.polyline(path) else { continue };
                    let lin = el / ms;
                    let f = ease.apply(if *looped { lin.fract() } else { lin.min(1.0) });
                    let Some((_, ox, oy)) = d.find_with_offset(id) else { continue };
                    if let Some(n) = d.find_mut(id) {
                        place(n, poly.at(f), ox, oy);
                    }
                }
                spec => {
                    if let Some(n) = d.find_mut(id) {
                        apply_effect(n, spec, a.from, el);
                    }
                }
            }
        }
        for (i, p) in self.particles.iter().enumerate() {
            let Some(edge) = d.edge(&p.from, &p.to) else { continue };
            let Some((a, b)) = edge_endpoints(&d, edge) else { continue };
            let f = ((self.t - p.birth) / p.travel).clamp(0.0, 1.0) as f32;
            let pos = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
            d.nodes.extend(particle_nodes(i, p, pos));
        }
        d
    }

    /// Plain-text state: the scene, then time, behaviors and particles.
    pub fn summary(&self) -> String {
        let mut s = self.scene.summary();
        s += &format!(
            "  time {:.2}s, {}, {} behaviors, {} particles in flight\n",
            self.t / 1000.0,
            if self.paused { "paused" } else if self.is_animating() { "animating" } else { "idle" },
            self.actives.len(),
            self.particles.len()
        );
        for a in &self.actives {
            let mut line = format!("  behavior: {} on {}", a.name, a.on);
            if !a.params.is_null() {
                line += &format!(" {}", a.params);
            }
            let ms = match &a.spec {
                BehaviorSpec::Tween { ms, .. } | BehaviorSpec::Flash { ms, .. } => Some(*ms),
                BehaviorSpec::Follow { ms, looped: false, .. } => Some(*ms),
                _ => None,
            };
            if let Some(ms) = ms {
                line += &format!(" ({:.0}% done)", ((self.t - a.start) / ms as f64 * 100.0).clamp(0.0, 100.0));
            }
            s += &line;
            s.push('\n');
        }
        s
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

/// Move a node so its centre (or origin) sits at canvas point `p`. `ox`/`oy`: enclosing group offset.
fn place(n: &mut Node, p: (f32, f32), ox: f32, oy: f32) {
    let s = &mut n.spec;
    let (px, py) = (p.0 - ox, p.1 - oy);
    match n.kind {
        Kind::Rect | Kind::Image | Kind::Svg if s.w.is_some() && s.h.is_some() => {
            s.x = Some(px - s.w.unwrap() / 2.0);
            s.y = Some(py - s.h.unwrap() / 2.0);
        }
        Kind::Line => {
            let (x, y, x2, y2) = (s.x.unwrap_or(0.0), s.y.unwrap_or(0.0), s.x2.unwrap_or(0.0), s.y2.unwrap_or(0.0));
            let (dx, dy) = (px - (x + x2) / 2.0, py - (y + y2) / 2.0);
            (s.x, s.y, s.x2, s.y2) = (Some(x + dx), Some(y + dy), Some(x2 + dx), Some(y2 + dy));
        }
        _ => {
            s.x = Some(px);
            s.y = Some(py);
        }
    }
}

/// The theme default a renderer uses for an unset paint (see render.rs).
fn default_paint(kind: Kind, prop: &str) -> Rgba {
    let token = match (kind, prop) {
        (Kind::Rect | Kind::Circle, "fill") => "surface",
        (Kind::Rect | Kind::Circle, _) => "muted",
        (Kind::Path | Kind::Globe, "fill") => "bg",
        _ => "fg",
    };
    Theme::get(token)
}

fn paint_value(p: Option<Paint>, kind: Kind, prop: &str) -> Rgba {
    match p {
        Some(Paint::Color(c)) => c,
        Some(Paint::None) => Rgba { a: 0, ..default_paint(kind, prop) },
        None => default_paint(kind, prop),
    }
}

fn read_prop(n: &Node, prop: &str) -> TweenValue {
    let s = &n.spec;
    let num = |v: Option<f32>, d: f32| TweenValue::Num(v.unwrap_or(d));
    match prop {
        "fill" => TweenValue::Color(paint_value(n.fill, n.kind, "fill")),
        "stroke" => TweenValue::Color(paint_value(n.stroke, n.kind, "stroke")),
        "opacity" => TweenValue::Num(n.opacity),
        "x" => num(s.x, 0.0),
        "y" => num(s.y, 0.0),
        "w" => num(s.w, 0.0),
        "h" => num(s.h, 0.0),
        "r" => num(s.r, if n.kind == Kind::Rect { 6.0 } else { 0.0 }),
        "x2" => num(s.x2, 0.0),
        "y2" => num(s.y2, 0.0),
        "width" => num(s.width, 2.0),
        "size" => num(s.size, 16.0),
        "lon" => num(s.lon, 0.0),
        "lat" => num(s.lat, 0.0),
        "rotate" => num(s.rotate, 0.0),
        "scale" => num(s.scale, 1.0),
        _ => TweenValue::Num(0.0),
    }
}

fn write_prop(n: &mut Node, prop: &str, v: TweenValue) {
    match (prop, v) {
        ("fill", TweenValue::Color(c)) => n.fill = Some(Paint::Color(c)),
        ("stroke", TweenValue::Color(c)) => n.stroke = Some(Paint::Color(c)),
        ("opacity", TweenValue::Num(x)) => n.opacity = x.clamp(0.0, 1.0),
        (p, TweenValue::Num(x)) => {
            let s = &mut n.spec;
            let slot = match p {
                "x" => &mut s.x,
                "y" => &mut s.y,
                "w" => &mut s.w,
                "h" => &mut s.h,
                "r" => &mut s.r,
                "x2" => &mut s.x2,
                "y2" => &mut s.y2,
                "width" => &mut s.width,
                "size" => &mut s.size,
                "lon" => &mut s.lon,
                "lat" => &mut s.lat,
                "rotate" => &mut s.rotate,
                "scale" => &mut s.scale,
                _ => return,
            };
            let x = if matches!(p, "w" | "h" | "r" | "width" | "size") { x.max(0.0) } else { x };
            *slot = Some(if p == "scale" { x.max(0.001) } else { x });
        }
        _ => {}
    }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: l(a.a, b.a) }
}

fn lerp(a: TweenValue, b: TweenValue, t: f32) -> TweenValue {
    match (a, b) {
        (TweenValue::Num(x), TweenValue::Num(y)) => TweenValue::Num(x + (y - x) * t),
        (TweenValue::Color(x), TweenValue::Color(y)) => TweenValue::Color(mix(x, y, t)),
        (_, b) => b,
    }
}

/// Apply a node behavior (not follow) at `el` ms after it started.
fn apply_effect(n: &mut Node, spec: &BehaviorSpec, from: Option<TweenValue>, el: f32) {
    match spec {
        BehaviorSpec::Spin { rate } => {
            let deg = rate * el / 1000.0;
            if n.kind == Kind::Globe {
                n.spec.lon = Some(n.spec.lon.unwrap_or(0.0) + deg);
            } else {
                n.spec.rotate = Some(n.spec.rotate.unwrap_or(0.0) + deg);
            }
        }
        BehaviorSpec::Pulse { period, min, scale } => {
            let k = 0.5 + 0.5 * (std::f32::consts::TAU * el / period).cos();
            n.opacity *= min + (1.0 - min) * k;
            if *scale > 0.0 {
                n.spec.scale = Some(n.spec.scale.unwrap_or(1.0) * (1.0 + scale * (1.0 - k)));
            }
        }
        BehaviorSpec::Tween { prop, to, ms, ease, .. } => {
            let f = ease.apply(el / ms);
            let start = from.unwrap_or_else(|| read_prop(n, prop));
            write_prop(n, prop, lerp(start, *to, f));
        }
        BehaviorSpec::Flash { color, ms } => {
            let f = (el / ms).clamp(0.0, 1.0);
            let k = 1.0 - f;
            match n.kind {
                Kind::Text => n.fill = Some(Paint::Color(mix(*color, paint_value(n.fill, n.kind, "fill"), f))),
                Kind::Line | Kind::Path => {
                    n.stroke = Some(Paint::Color(mix(*color, paint_value(n.stroke, n.kind, "stroke"), f)));
                    n.spec.width = Some(n.spec.width.unwrap_or(2.0) + 3.0 * k);
                }
                _ => {
                    n.stroke = Some(Paint::Color(mix(*color, paint_value(n.stroke, n.kind, "stroke"), f)));
                    n.spec.width = Some(n.spec.width.unwrap_or(2.0) + 3.0 * k);
                    if n.kind != Kind::Globe {
                        n.fill = Some(Paint::Color(mix(paint_value(n.fill, n.kind, "fill"), *color, 0.35 * k)));
                    }
                }
            }
        }
        BehaviorSpec::Emit(_) | BehaviorSpec::Follow { .. } => {}
    }
}

/// Nodes that draw one particle (and its label), built directly: they never fail validation.
fn particle_nodes(i: usize, p: &Particle, (x, y): (f32, f32)) -> Vec<Node> {
    let node = |spec: NodeSpec, kind: Kind, fill: Paint| Node {
        spec,
        kind,
        fill: Some(fill),
        stroke: Some(Paint::None),
        opacity: 1.0,
        z: PARTICLE_Z,
        path: None,
        children: Vec::new(),
    };
    let mut v = Vec::new();
    let s = p.size;
    let dot = match p.shape {
        Shape::Dot => NodeSpec { id: format!("~p{i}"), kind: "circle".into(), x: Some(x), y: Some(y), r: Some(s), ..NodeSpec::default() },
        Shape::Square => NodeSpec {
            id: format!("~p{i}"),
            kind: "rect".into(),
            x: Some(x - s),
            y: Some(y - s),
            w: Some(2.0 * s),
            h: Some(2.0 * s),
            r: Some(s * 0.3),
            ..NodeSpec::default()
        },
    };
    let kind = if p.shape == Shape::Dot { Kind::Circle } else { Kind::Rect };
    v.push(node(dot, kind, Paint::Color(p.color)));
    if let Some(label) = &p.label {
        let t = NodeSpec {
            id: format!("~p{i}l"),
            kind: "text".into(),
            x: Some(x),
            y: Some(y - s - 9.0),
            text: Some(label.clone()),
            size: Some(11.0),
            align: Some("center".into()),
            ..NodeSpec::default()
        };
        v.push(node(t, Kind::Text, Paint::Color(Theme::get("fg"))));
    }
    v
}

#[cfg(test)]
mod tests;
