//! The retained layer: a tree of nodes whose properties are [`Anim`] values. A stage is a
//! pure function of time — [`Stage::render`] at any `t`, in any order, gives the same
//! frame — so animations can be scrubbed, replayed and tested frame by frame.

use std::sync::Arc;

use crate::anim::{Anim, Ctx};
use crate::canvas::{Canvas, DrawOpts, Image};
use crate::color::Color;
use crate::font::{Font, TextStyle};
use crate::geom::{Point, Rect, Transform};
use crate::math;
use crate::paint::{Blend, Paint, Stroke};
use crate::path::Path;

/// Most instances one node may draw in a frame.
pub const MAX_INSTANCES: u32 = 10_000;

/// A per-pixel colour function: the moment, and a point in the node's local space.
pub type ShaderFn = Arc<dyn Fn(&Ctx, Point) -> Color + Send + Sync>;
/// Free drawing: the canvas, the moment, and the node's local-to-canvas transform.
pub type DrawFn = Arc<dyn Fn(&mut Canvas, &Ctx, Transform) + Send + Sync>;

/// What a node draws itself (its children draw on top).
#[derive(Clone)]
pub enum Shape {
    /// Nothing; just a container for children.
    Group,
    /// A vector path, filled and/or stroked.
    Path(Anim<Path>),
    /// Text, as outlines: fill, stroke and trim work as for paths.
    Text {
        /// The text; `\n` breaks lines.
        text: Anim<String>,
        /// Font.
        font: Font,
        /// Layout around the node's origin.
        style: TextStyle,
        /// How much of the text is shown, 0 to 1 by characters (typing); `None`: all.
        shown: Option<Anim<f32>>,
    },
    /// A raster image stretched into `rect` (local units).
    Image {
        /// The pixels.
        image: Image,
        /// Where to draw it.
        rect: Rect,
    },
    /// Every pixel inside `area` coloured by a function.
    Shader {
        /// Which pixels to shade (local units).
        area: Path,
        /// The colour of each pixel.
        f: ShaderFn,
    },
    /// Anything: an immediate-mode callback.
    Draw(DrawFn),
}

impl std::fmt::Debug for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Shape::Group => f.write_str("Group"),
            Shape::Path(p) => f.debug_tuple("Path").field(p).finish(),
            Shape::Text { text, .. } => f.debug_struct("Text").field("text", text).finish_non_exhaustive(),
            Shape::Image { rect, .. } => f.debug_struct("Image").field("rect", rect).finish_non_exhaustive(),
            Shape::Shader { area, .. } => f.debug_struct("Shader").field("area", area).finish_non_exhaustive(),
            Shape::Draw(_) => f.write_str("Draw(..)"),
        }
    }
}

/// Moving a node along a path.
#[derive(Clone, Debug)]
pub struct Motion {
    /// The route, in the parent's coordinates (added to the node's x, y). It may itself
    /// be animated, e.g. a connector between two moving nodes.
    pub path: Anim<Path>,
    /// How far along, 0..=1 (by length).
    pub progress: Anim<f32>,
    /// Turn the node to face along the path.
    pub orient: bool,
}

/// Drawing many copies of a node. Each copy gets its own [`Ctx::i`], [`Ctx::life`] and
/// [`Ctx::rand`], so properties written as functions can differ per copy.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Instances {
    /// `n` copies, all present from the node's start.
    Count(u32),
    /// A stream: copy `k` appears `k / rate` seconds after the node's start and lives
    /// for `lifetime` seconds. Optionally stop after `max` copies. Because births are a
    /// function of time, streams can be scrubbed like everything else.
    Spawn {
        /// Copies per second.
        rate: f64,
        /// Seconds each copy lives.
        lifetime: f64,
        /// Total copies, or `None` for an endless stream.
        max: Option<u32>,
    },
}

/// One element of a [`Stage`].
#[derive(Clone, Debug)]
pub struct Node {
    /// Name used to find, change or remove it.
    pub id: String,
    /// What it draws.
    pub shape: Shape,
    /// Horizontal position of the origin in the parent's space.
    pub x: Anim<f32>,
    /// Vertical position.
    pub y: Anim<f32>,
    /// Rotation in degrees, clockwise, about the origin.
    pub rotate: Anim<f32>,
    /// Uniform scale about the origin.
    pub scale: Anim<f32>,
    /// Extra horizontal scale.
    pub scale_x: Anim<f32>,
    /// Extra vertical scale.
    pub scale_y: Anim<f32>,
    /// The pivot, in local units: this point lands on (x, y) and is the centre of
    /// rotation and scaling.
    pub origin: Point,
    /// 0..=1. A group with children fades as one layer.
    pub opacity: Anim<f32>,
    /// Fill paint, if any.
    pub fill: Option<Anim<Paint>>,
    /// Stroke paint, if any.
    pub stroke: Option<Anim<Paint>>,
    /// Stroke style (width, caps, dashes).
    pub stroke_style: Stroke,
    /// Animated stroke width (overrides `stroke_style.width` when not constant 0).
    pub stroke_width: Anim<f32>,
    /// Animated dash offset, added to `stroke_style.dash_offset`.
    pub dash_offset: Anim<f32>,
    /// Draw only from this fraction of the outline…
    pub trim_start: Anim<f32>,
    /// …to this fraction.
    pub trim_end: Anim<f32>,
    /// Shift the trimmed window round the outline (wraps).
    pub trim_offset: Anim<f32>,
    /// How it combines with what is below.
    pub blend: Blend,
    /// Optional route.
    pub motion: Option<Motion>,
    /// Clip this node and its children to a local-space path.
    pub clip: Option<Path>,
    /// Seconds on the parent's clock when this node appears (its `life` starts at 0).
    pub start: f64,
    /// Seconds on the parent's clock when it disappears.
    pub end: Option<f64>,
    /// Drawing order among siblings: higher draws later (on top). Ties keep insertion order.
    pub z: f32,
    /// A hard drop shadow: the shape again, offset by this much (local units), in this colour.
    pub shadow: Option<(Point, Color)>,
    /// A bevel this wide (local units) inside the fill: light along the top-left edge,
    /// dark along the bottom-right.
    pub bevel: Option<(f32, Color, Color)>,
    /// Copies.
    pub instances: Option<Instances>,
    /// Drawn after (on top of) this node, in its local space.
    pub children: Vec<Node>,
}

impl Node {
    /// A node drawing `shape`.
    pub fn new(id: impl Into<String>, shape: Shape) -> Node {
        Node {
            id: id.into(),
            shape,
            x: 0.0.into(),
            y: 0.0.into(),
            rotate: 0.0.into(),
            scale: 1.0.into(),
            scale_x: 1.0.into(),
            scale_y: 1.0.into(),
            origin: Point::ZERO,
            opacity: 1.0.into(),
            fill: None,
            stroke: None,
            stroke_style: Stroke::default(),
            stroke_width: 0.0.into(),
            dash_offset: 0.0.into(),
            trim_start: 0.0.into(),
            trim_end: 1.0.into(),
            trim_offset: 0.0.into(),
            blend: Blend::Normal,
            motion: None,
            clip: None,
            start: 0.0,
            end: None,
            z: 0.0,
            shadow: None,
            bevel: None,
            instances: None,
            children: Vec::new(),
        }
    }

    /// An empty group.
    pub fn group(id: impl Into<String>) -> Node {
        Node::new(id, Shape::Group)
    }

    /// A path node.
    pub fn path(id: impl Into<String>, path: impl Into<Anim<Path>>) -> Node {
        Node::new(id, Shape::Path(path.into()))
    }

    /// A text node using the default font.
    pub fn text(id: impl Into<String>, text: impl Into<Anim<String>>, style: TextStyle) -> Node {
        Node::new(id, Shape::Text { text: text.into(), font: Font::default(), style, shown: None })
    }

    /// An image node.
    pub fn image(id: impl Into<String>, image: Image, rect: Rect) -> Node {
        Node::new(id, Shape::Image { image, rect })
    }

    /// A per-pixel shader node.
    pub fn shader(id: impl Into<String>, area: Path, f: impl Fn(&Ctx, Point) -> Color + Send + Sync + 'static) -> Node {
        Node::new(id, Shape::Shader { area, f: Arc::new(f) })
    }

    /// A free-drawing node.
    pub fn draw(id: impl Into<String>, f: impl Fn(&mut Canvas, &Ctx, Transform) + Send + Sync + 'static) -> Node {
        Node::new(id, Shape::Draw(Arc::new(f)))
    }

    /// Set the position.
    pub fn at(mut self, x: impl Into<Anim<f32>>, y: impl Into<Anim<f32>>) -> Node {
        self.x = x.into();
        self.y = y.into();
        self
    }

    /// Set the fill.
    pub fn fill(mut self, p: impl Into<Anim<Paint>>) -> Node {
        self.fill = Some(p.into());
        self
    }

    /// Set the stroke paint and style.
    pub fn stroke(mut self, p: impl Into<Anim<Paint>>, style: Stroke) -> Node {
        self.stroke = Some(p.into());
        self.stroke_style = style;
        self
    }

    /// Set the rotation.
    pub fn rotate(mut self, deg: impl Into<Anim<f32>>) -> Node {
        self.rotate = deg.into();
        self
    }

    /// Set the uniform scale.
    pub fn scale(mut self, s: impl Into<Anim<f32>>) -> Node {
        self.scale = s.into();
        self
    }

    /// Set the opacity.
    pub fn opacity(mut self, o: impl Into<Anim<f32>>) -> Node {
        self.opacity = o.into();
        self
    }

    /// Set the pivot.
    pub fn origin(mut self, p: Point) -> Node {
        self.origin = p;
        self
    }

    /// Set the trim window.
    pub fn trim(mut self, start: impl Into<Anim<f32>>, end: impl Into<Anim<f32>>) -> Node {
        self.trim_start = start.into();
        self.trim_end = end.into();
        self
    }

    /// Set the blend mode.
    pub fn blend(mut self, b: Blend) -> Node {
        self.blend = b;
        self
    }

    /// Move along a path.
    pub fn follow(mut self, path: impl Into<Anim<Path>>, progress: impl Into<Anim<f32>>, orient: bool) -> Node {
        self.motion = Some(Motion { path: path.into(), progress: progress.into(), orient });
        self
    }

    /// Show only between `start` and `end` seconds on the parent's clock.
    pub fn during(mut self, start: f64, end: Option<f64>) -> Node {
        self.start = start;
        self.end = end;
        self
    }

    /// Draw `n` copies.
    pub fn copies(mut self, n: u32) -> Node {
        self.instances = Some(Instances::Count(n));
        self
    }

    /// Draw a stream of copies.
    pub fn spawn(mut self, rate: f64, lifetime: f64, max: Option<u32>) -> Node {
        self.instances = Some(Instances::Spawn { rate, lifetime, max });
        self
    }

    /// Clip to a local path.
    pub fn clip(mut self, p: Path) -> Node {
        self.clip = Some(p);
        self
    }

    /// Set the drawing order.
    pub fn z(mut self, z: f32) -> Node {
        self.z = z;
        self
    }

    /// Add a child.
    pub fn child(mut self, n: Node) -> Node {
        self.children.push(n);
        self
    }

    /// This node or a descendant with `id`.
    pub fn find(&self, id: &str) -> Option<&Node> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    /// Mutable [`Node::find`].
    pub fn find_mut(&mut self, id: &str) -> Option<&mut Node> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| c.find_mut(id))
    }

    /// The local-to-parent transform at this moment (without motion).
    pub fn local_transform(&self, cx: &Ctx) -> Transform {
        self.transform_at(cx).0
    }

    fn transform_at(&self, cx: &Ctx) -> (Transform, f32) {
        let s = self.scale.sample(cx);
        let (mut x, mut y, mut rot) = (self.x.sample(cx), self.y.sample(cx), self.rotate.sample(cx));
        if let Some(m) = &self.motion {
            let (p, ang) = m.path.sample(cx).point_at(m.progress.sample(cx));
            x += p.x;
            y += p.y;
            if m.orient {
                rot += ang;
            }
        }
        let tf = Transform::translate(-self.origin.x, -self.origin.y)
            .then_scale(s * self.scale_x.sample(cx), s * self.scale_y.sample(cx))
            .then_rotate(rot)
            .then_translate(x, y);
        (tf, rot)
    }

    /// Contexts for every copy alive at parent life `plife`.
    fn contexts(&self, parent: &Ctx, seed: u64) -> Vec<Ctx> {
        let life = parent.life - self.start;
        if life < 0.0 || self.end.is_some_and(|e| parent.life >= e) {
            return Vec::new();
        }
        let base = Ctx { t: parent.t, life, i: parent.i, n: parent.n, seed: if parent.seed == 0 { seed } else { parent.seed } };
        match self.instances {
            None => vec![base],
            Some(Instances::Count(n)) => {
                let n = n.min(MAX_INSTANCES);
                (0..n).map(|i| Ctx { i, n, seed, ..base }).collect()
            }
            Some(Instances::Spawn { rate, lifetime, max }) => {
                if rate <= 0.0 || lifetime <= 0.0 {
                    return Vec::new();
                }
                let newest = (life * rate).floor() as i64;
                let oldest = ((life - lifetime) * rate).floor() as i64 + 1;
                let mut last = newest;
                if let Some(m) = max {
                    last = last.min(m as i64 - 1);
                }
                let first = oldest.max(0).max(last - MAX_INSTANCES as i64 + 1);
                let n = max.unwrap_or(0);
                (first..=last)
                    .map(|k| Ctx { i: k as u32, n, seed, life: life - k as f64 / rate, ..base })
                    .filter(|c| c.life >= 0.0 && c.life < lifetime)
                    .collect()
            }
        }
    }

    fn render(&self, cv: &mut Canvas, parent_tf: Transform, parent: &Ctx, stage_seed: u64) {
        let seed = math::hash(stage_seed ^ fnv(&self.id));
        for cx in self.contexts(parent, seed) {
            let opacity = self.opacity.sample(&cx).clamp(0.0, 1.0);
            if opacity <= 0.0 {
                continue;
            }
            let tf = parent_tf.pre(self.transform_at(&cx).0);
            let layered = (!self.children.is_empty() || matches!(self.shape, Shape::Draw(_)))
                && (opacity < 1.0 || self.blend != Blend::Normal);
            let own = if layered { DrawOpts::default() } else { DrawOpts { opacity, blend: self.blend, ..Default::default() } };
            let body = |cv: &mut Canvas| {
                self.draw_shape(cv, tf, &cx, own);
                let mut kids: Vec<&Node> = self.children.iter().collect();
                kids.sort_by(|a, b| a.z.total_cmp(&b.z));
                for k in kids {
                    k.render(cv, tf, &cx, stage_seed);
                }
            };
            let clipped = |cv: &mut Canvas| match &self.clip {
                Some(c) => cv.clip(c, tf, body),
                None => body(cv),
            };
            if layered {
                cv.layer(opacity, self.blend, clipped);
            } else {
                clipped(cv);
            }
        }
    }

    fn draw_shape(&self, cv: &mut Canvas, tf: Transform, cx: &Ctx, o: DrawOpts) {
        let is_text = matches!(self.shape, Shape::Text { .. });
        match cv.pass() {
            crate::canvas::Pass::NoText if is_text => return,
            crate::canvas::Pass::TextOnly if !is_text => return,
            _ => {}
        }
        let path = match &self.shape {
            Shape::Group => return,
            Shape::Path(p) => p.sample(cx),
            Shape::Text { text, font, style, shown } => {
                let s = text.sample(cx);
                match shown {
                    None => font.text_path(&s, style),
                    Some(f) => font.text_path(&first_chars(&s, f.sample(cx)), style),
                }
            }
            Shape::Image { image, rect } => return cv.image(image, *rect, tf, o),
            Shape::Shader { area, f } => return cv.shade(area, tf, o, |p| f(cx, p)),
            Shape::Draw(f) => return f(cv, cx, tf),
        };
        let path = self.trimmed(path, cx);
        if path.is_empty() {
            return;
        }
        let stroke = self.stroke.as_ref().map(|s| {
            let mut st = self.stroke_style.clone();
            if !matches!(self.stroke_width, Anim::Const(w) if w == 0.0) {
                st.width = self.stroke_width.sample(cx);
            }
            st.dash_offset += self.dash_offset.sample(cx);
            // without smoothing, a line under one pixel wide can miss every pixel centre and
            // vanish: keep it at least one pixel
            if !cv.smooth() && st.width > 0.0 {
                st.width = st.width.max(device_px(tf));
            }
            (s.sample(cx), st)
        });
        let fill = self.fill.as_ref().map(|f| f.sample(cx));
        if let Some((d, c)) = self.shadow {
            let stf = tf.pre(Transform::translate(d.x, d.y));
            let shade = Paint::Solid(c);
            if fill.as_ref().is_some_and(|f| !f.is_invisible()) {
                cv.fill(&path, &shade, stf, o);
            }
            if let Some((_, st)) = &stroke {
                cv.stroke(&path, &shade, st, stf, o);
            }
        }
        if let Some(fill) = &fill {
            match fill {
                Paint::Pattern { kind, back, ink, size } => {
                    let (kind, back, ink, size) = (*kind, *back, *ink, *size);
                    cv.shade(&path, tf, o, move |p| if kind.ink(p.x, p.y, size) { ink } else { back });
                }
                f => cv.fill(&path, f, tf, o),
            }
            if let Some((b, light, dark)) = self.bevel {
                let shift = |d: f32| tf.pre(Transform::translate(d, d));
                let base = fill.clone();
                let p2 = path.clone();
                cv.clip(&path, tf, |cv| {
                    cv.fill(&p2, &Paint::Solid(light), tf, o);
                    cv.fill(&p2, &Paint::Solid(dark), shift(b), o);
                    cv.clip(&p2, shift(b), |cv| {
                        if let Paint::Pattern { kind, back, ink, size } = base {
                            cv.shade(&p2, shift(-b), o, move |p| if kind.ink(p.x - b, p.y - b, size) { ink } else { back });
                        } else {
                            cv.fill(&p2, &base, shift(-b), o);
                        }
                    });
                });
            }
        }
        if let Some((paint, st)) = &stroke {
            cv.stroke(&path, paint, st, tf, o);
        } else if let (Shape::Text { font, style, .. }, Some(fill), false) = (&self.shape, &fill, cv.smooth()) {
            // at pixel grain thin strokes break up: thicken outline text with its own colour
            if !font.is_pixel() {
                // at most about half a pixel each side, so small glyphs keep their gaps
                let px = device_px(tf);
                let st = Stroke { width: (style.size * 0.09).min(px * 0.9), join: crate::paint::Join::Round, ..Default::default() };
                cv.stroke(&path, fill, &st, tf, o);
            }
        }
    }

    fn trimmed(&self, path: Path, cx: &Ctx) -> Path {
        let (s, e, off) = (self.trim_start.sample(cx), self.trim_end.sample(cx), self.trim_offset.sample(cx));
        if off == 0.0 {
            return if s <= 0.0 && e >= 1.0 { path } else { path.trim(s, e) };
        }
        if e - s >= 1.0 {
            return path;
        }
        if e <= s {
            return Path::empty();
        }
        let a = (s + off).rem_euclid(1.0);
        let mut b = (e + off).rem_euclid(1.0);
        if b == 0.0 {
            b = 1.0;
        }
        path.trim(a, b)
    }

    /// The parent-clock time after which this node never changes, or `None` if it
    /// animates forever.
    pub fn settles(&self) -> Option<f64> {
        let mut last = Some(self.end.unwrap_or(self.start));
        let mut add = |s: Option<f64>| {
            last = match (last, s) {
                (Some(a), Some(b)) => Some(a.max(self.start + b)),
                _ => None,
            }
        };
        for a in [&self.x, &self.y, &self.rotate, &self.scale, &self.scale_x, &self.scale_y, &self.opacity] {
            add(a.settles());
        }
        for a in [&self.stroke_width, &self.dash_offset, &self.trim_start, &self.trim_end, &self.trim_offset] {
            add(a.settles());
        }
        for p in self.fill.iter().chain(&self.stroke) {
            add(p.settles());
        }
        if let Some(m) = &self.motion {
            add(m.progress.settles());
            add(m.path.settles());
        }
        match &self.shape {
            Shape::Path(p) => add(p.settles()),
            Shape::Text { text, shown, .. } => {
                add(text.settles());
                if let Some(f) = shown {
                    add(f.settles());
                }
            }
            Shape::Shader { .. } | Shape::Draw(_) => add(None),
            Shape::Group | Shape::Image { .. } => {}
        }
        let mut kids_end = Some(0.0);
        for c in &self.children {
            kids_end = match (kids_end, c.settles()) {
                (Some(a), Some(b)) => Some(f64::max(a, b)),
                _ => None,
            };
        }
        match self.instances {
            Some(Instances::Spawn { rate, lifetime, max: Some(m) }) if rate > 0.0 => {
                let longest = last.zip(kids_end).map(|(a, b)| a.max(self.start + b).max(self.start + lifetime));
                longest.map(|l| l + m as f64 / rate)
            }
            Some(Instances::Spawn { .. }) => None,
            _ => last.zip(kids_end).map(|(a, b)| a.max(self.start + b)),
        }
        .map(|v| match self.end {
            Some(e) => v.min(e),
            None => v,
        })
        .or(self.end)
    }
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// A scene graph with a logical size. Nodes draw in order (then by `z`).
#[derive(Clone, Debug)]
pub struct Stage {
    /// Logical width; the stage is scaled to fit the canvas, centred.
    pub width: f32,
    /// Logical height.
    pub height: f32,
    /// Filled behind everything (the whole canvas), if set.
    pub background: Option<Color>,
    /// Top-level nodes.
    pub nodes: Vec<Node>,
    /// Seed for [`Ctx::rand`]; change it for a different but equally repeatable variation.
    pub seed: u64,
    /// How finished frames are styled (pixel art, palette, glow, scanlines).
    pub look: crate::look::Look,
}

impl Stage {
    /// An empty stage of logical size `width` x `height`.
    pub fn new(width: f32, height: f32) -> Stage {
        Stage { width, height, background: None, nodes: Vec::new(), seed: 0, look: Default::default() }
    }

    /// Add a node on top.
    pub fn add(&mut self, n: Node) -> &mut Node {
        self.nodes.push(n);
        self.nodes.last_mut().expect("just pushed")
    }

    /// A node anywhere in the tree.
    pub fn find(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find_map(|n| n.find(id))
    }

    /// Mutable [`Stage::find`].
    pub fn find_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find_map(|n| n.find_mut(id))
    }

    /// Remove a node (and its children) anywhere in the tree.
    pub fn remove(&mut self, id: &str) -> Option<Node> {
        fn take(v: &mut Vec<Node>, id: &str) -> Option<Node> {
            if let Some(i) = v.iter().position(|n| n.id == id) {
                return Some(v.remove(i));
            }
            v.iter_mut().find_map(|n| take(&mut n.children, id))
        }
        take(&mut self.nodes, id)
    }

    /// The transform that fits the logical stage into a `w` x `h` canvas, centred.
    pub fn view(&self, w: u32, h: u32) -> Transform {
        if self.width <= 0.0 || self.height <= 0.0 {
            return Transform::IDENTITY;
        }
        let k = (w as f32 / self.width).min(h as f32 / self.height);
        Transform::scale(k, k).then_translate((w as f32 - self.width * k) / 2.0, (h as f32 - self.height * k) / 2.0)
    }

    /// Draw the moment `t` (seconds) onto `cv`, fitted to its size.
    pub fn render(&self, t: f64, cv: &mut Canvas) {
        let view = self.view(cv.width(), cv.height());
        self.render_with(t, cv, view);
    }

    /// Draw the moment `t` with an explicit stage-to-canvas transform.
    pub fn render_with(&self, t: f64, cv: &mut Canvas, view: Transform) {
        if let Some(bg) = self.background.filter(|_| cv.pass() != crate::canvas::Pass::TextOnly) {
            cv.clear(bg);
        }
        let root = Ctx { t, life: t, i: 0, n: 1, seed: 0 };
        let mut nodes: Vec<&Node> = self.nodes.iter().collect();
        nodes.sort_by(|a, b| a.z.total_cmp(&b.z));
        for n in nodes {
            n.render(cv, view, &root, self.seed);
        }
    }

    /// A new canvas of `w` x `h` with the moment `t` drawn on it.
    /// The stage's [`Stage::look`] is applied.
    pub fn frame(&self, t: f64, w: u32, h: u32) -> Canvas {
        use crate::canvas::Pass;
        // grain counts rows down the scene as shown, not down the whole canvas (a wide pane
        // shows the scene shorter than the window)
        let fit = if self.width > 0.0 && self.height > 0.0 { (w as f32 / self.width).min(h as f32 / self.height) } else { 1.0 };
        let shown_h = ((self.height * fit).round() as u32).max(1);
        let k = self.look.factor(shown_h, self.height);
        // pixel looks draw without smoothing even at k = 1, so crisp text needs its own pass then too
        let split = self.look.crisp_text && (self.look.is_pixel() || !self.look.palette.is_empty());
        let mut cv = Canvas::new(w.div_ceil(k).max(1), h.div_ceil(k).max(1));
        cv.set_smooth(!self.look.is_pixel());
        cv.set_pass(if split { Pass::NoText } else { Pass::All });
        self.render(t, &mut cv);
        self.look.apply_small(&mut cv);
        let mut cv = if k > 1 { cv.upscale(k, w, h) } else { cv };
        self.look.apply_large(&mut cv, k);
        if split {
            // text on its own layer, sharp, snapped to the palette (no dithering), then on top
            let mut txt = Canvas::new(w, h);
            txt.set_pass(Pass::TextOnly);
            self.render(t, &mut txt);
            self.look.snap_text(&mut txt);
            cv.draw_canvas(&txt, 0, 0, DrawOpts::default());
        }
        cv
    }

    /// The time after which no frame changes, or `None` if something animates forever.
    /// A live renderer can stop redrawing after this.
    pub fn settles(&self) -> Option<f64> {
        self.nodes.iter().try_fold(0.0, |acc: f64, n| n.settles().map(|s| acc.max(s)))
    }
}

/// One output pixel, in the local units of `tf`.
fn device_px(tf: Transform) -> f32 {
    let t = &tf.0;
    1.0 / (t.sx * t.sy - t.kx * t.ky).abs().sqrt().max(1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Ease, Keyframes};
    use crate::geom::pt;

    fn square(id: &str) -> Node {
        Node::path(id, Path::rect(Rect::new(-5.0, -5.0, 10.0, 10.0))).fill(Color::rgb(255, 0, 0))
    }

    #[test]
    fn keyframed_position_is_scrubbable() {
        let mut st = Stage::new(100.0, 20.0);
        st.add(square("a").at(Keyframes::new(10.0).key(1.0, 90.0, Ease::Linear), 10.0));
        let f = st.frame(0.5, 100, 20);
        assert_eq!(f.pixel(50, 10), Color::rgb(255, 0, 0));
        assert_eq!(f.pixel(10, 10).a, 0);
        // render out of order: same answer
        let _ = st.frame(1.0, 100, 20);
        assert_eq!(st.frame(0.5, 100, 20).pixel(50, 10), Color::rgb(255, 0, 0));
        assert_eq!(st.settles(), Some(1.0));
    }

    #[test]
    fn functions_copies_and_streams() {
        let mut st = Stage::new(100.0, 10.0);
        // ten copies spread out by index
        st.add(square("row").at(Anim::func(|c: &Ctx| 5.0 + c.i as f32 * 10.0), 5.0).copies(10));
        let f = st.frame(0.0, 100, 10);
        assert!((0..10).all(|i| f.pixel(5 + i * 10, 5).a == 255));
        // a stream: one copy per second, each moving right 10/s, living 3 s
        let mut st = Stage::new(100.0, 10.0);
        st.add(square("s").at(Anim::func(|c: &Ctx| 5.0 + c.life as f32 * 10.0), 5.0).spawn(1.0, 3.0, None));
        let f = st.frame(5.5, 100, 10);
        // alive: born at 3, 4, 5 -> at x 30, 20, 10 (+5)
        assert!(f.pixel(10, 5).a > 0 && f.pixel(20, 5).a > 0 && f.pixel(30, 5).a > 0);
        assert_eq!(f.pixel(40, 5).a, 0, "born at 2 is gone");
        assert_eq!(st.settles(), None);
        // each copy's random number is stable
        let a = Ctx { seed: 1, i: 4, ..Default::default() };
        assert_eq!(a.rand(0), a.rand(0));
    }

    #[test]
    fn motion_trim_children_and_windows() {
        let mut st = Stage::new(100.0, 100.0);
        st.add(square("m").follow(Path::line(pt(0.0, 50.0), pt(100.0, 50.0)), Keyframes::new(0.0).key(2.0, 1.0, Ease::Linear), true));
        assert!(st.frame(1.0, 100, 100).pixel(50, 50).a == 255);
        let mut st = Stage::new(100.0, 10.0);
        st.add(
            Node::path("l", Path::line(pt(0.0, 5.0), pt(100.0, 5.0)))
                .stroke(Color::BLACK, Stroke::new(4.0))
                .trim(0.0, Keyframes::new(0.0).key(1.0, 1.0, Ease::Linear)),
        );
        let f = st.frame(0.5, 100, 10);
        assert!(f.pixel(25, 5).a == 255 && f.pixel(75, 5).a == 0);
        // a group moves its children and only appears in its window
        let mut st = Stage::new(100.0, 100.0);
        st.add(Node::group("g").at(50.0, 50.0).during(1.0, Some(2.0)).child(square("c")));
        assert_eq!(st.frame(0.5, 100, 100).pixel(50, 50).a, 0);
        assert_eq!(st.frame(1.5, 100, 100).pixel(50, 50).a, 255);
        assert_eq!(st.frame(2.5, 100, 100).pixel(50, 50).a, 0);
        assert!(st.find("c").is_some());
        assert!(st.remove("c").is_some() && st.find("c").is_none());
    }

    #[test]
    fn letterboxes_into_canvas() {
        let mut st = Stage::new(10.0, 10.0);
        st.background = Some(Color::BLACK);
        st.add(Node::path("full", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0))).fill(Color::WHITE));
        let f = st.frame(0.0, 40, 20);
        assert_eq!(f.pixel(20, 10), Color::WHITE);
        assert_eq!(f.pixel(2, 10), Color::BLACK);
    }
}

/// The first `frac` (0 to 1) of a text's characters.
fn first_chars(s: &str, frac: f32) -> String {
    let n = s.chars().count() as f32;
    s.chars().take((frac.clamp(0.0, 1.0) * n).round() as usize).collect()
}
