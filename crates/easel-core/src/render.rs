//! Rasterizer: a [`Scene`] becomes an RGBA [`Pixmap`].
//!
//! The logical canvas (default 800×450) is scaled uniformly to fit the output and centred;
//! the rest is filled with the background. Nodes are drawn in `z` order (ties keep scene
//! order), group children in their own `z` order. Edges are drawn after nodes with z <= 0 and
//! before nodes with z > 0.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use resvg::tiny_skia::{
    self, FillRule, FilterQuality, LineCap, LineJoin, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};
use resvg::usvg;

use crate::color::{Paint, Rgba, Theme};
use crate::geometry::edge_endpoints;
use crate::scene::{Edge, Kind, Node, Scene};
use crate::text::{Align, TextRenderer, FONT, FONT_FAMILY};
use crate::globe;

/// Where `image` sources and globe textures come from. The core does no file I/O itself.
pub trait Assets {
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>>;
}

/// Assets that never resolve: images draw as placeholders.
pub struct NoAssets;

impl Assets for NoAssets {
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("no asset source for {src}")))
    }
}

/// A rendered frame, plus problems worth telling the agent about (e.g. an image that didn't load).
pub struct Frame {
    pub pixmap: Pixmap,
    pub warnings: Vec<String>,
}

const DEFAULT_LABEL_SIZE: f32 = 16.0;
const EDGE_LABEL_SIZE: f32 = 12.0;
const ARROW_LEN: f32 = 10.0;
const ARROW_HALF: f32 = 5.0;

pub struct Renderer {
    text: TextRenderer,
    assets: Box<dyn Assets>,
    images: HashMap<String, Result<Arc<Pixmap>, String>>,
    svgs: HashMap<u64, Result<Arc<usvg::Tree>, String>>,
    fontdb: Arc<usvg::fontdb::Database>,
}

impl Renderer {
    pub fn new(assets: impl Assets + 'static) -> Self {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(FONT.to_vec());
        db.set_sans_serif_family(FONT_FAMILY);
        db.set_serif_family(FONT_FAMILY);
        db.set_monospace_family(FONT_FAMILY);
        Renderer {
            text: TextRenderer::new(),
            assets: Box::new(assets),
            images: HashMap::new(),
            svgs: HashMap::new(),
            fontdb: Arc::new(db),
        }
    }

    /// The transform from logical canvas coordinates to output pixels.
    pub fn canvas_transform(scene: &Scene, width: u32, height: u32) -> Transform {
        let (cw, ch) = scene.canvas;
        let s = (width as f32 / cw).min(height as f32 / ch);
        let (ox, oy) = ((width as f32 - cw * s) / 2.0, (height as f32 - ch * s) / 2.0);
        Transform::from_row(s, 0.0, 0.0, s, ox, oy)
    }

    pub fn render(&mut self, scene: &Scene, width: u32, height: u32) -> Frame {
        let mut pm = Pixmap::new(width.max(1), height.max(1)).expect("non-zero size");
        let mut warnings = Vec::new();
        if let Paint::Color(c) = scene.background {
            pm.fill(c.to_skia(1.0));
        }
        let ts = Self::canvas_transform(scene, width, height);
        // Edges go above nodes at z <= 0 (so edges between a group's children show over the
        // group's background) and below nodes at z > 0 (overlays).
        let nodes = by_z(&scene.nodes);
        let split = nodes.iter().position(|n| n.z > 0).unwrap_or(nodes.len());
        for n in &nodes[..split] {
            self.draw_node(&mut Ctx { pm: &mut pm, warnings: &mut warnings }, n, ts, 1.0);
        }
        for e in &scene.edges {
            self.draw_edge(&mut pm, scene, e, ts);
        }
        for n in &nodes[split..] {
            self.draw_node(&mut Ctx { pm: &mut pm, warnings: &mut warnings }, n, ts, 1.0);
        }
        Frame { pixmap: pm, warnings }
    }

    fn draw_edge(&mut self, pm: &mut Pixmap, scene: &Scene, e: &Edge, ts: Transform) {
        let Some((a, b)) = edge_endpoints(scene, e) else { return };
        let color = paint_or(e.stroke, "muted");
        let width = e.width.unwrap_or(2.0);
        let Some(color) = color else { return };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.5 {
            return;
        }
        let (ux, uy) = (dx / len, dy / len);
        let shaft_end = if e.arrow && len > ARROW_LEN { (b.0 - ux * ARROW_LEN * 0.8, b.1 - uy * ARROW_LEN * 0.8) } else { b };
        if let Some(p) = line_path(a, shaft_end) {
            stroke_path(pm, &p, color, width, 1.0, ts);
        }
        if e.arrow && len > ARROW_LEN {
            if let Some(p) = arrow_path(b, (ux, uy)) {
                fill_path(pm, &p, color, 1.0, ts);
            }
        }
        if let Some(label) = &e.label {
            let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let (px, py) = map(ts, mx, my);
            let size = EDGE_LABEL_SIZE * uscale(ts);
            let w = self.text.measure(label, size);
            let pad = 3.0 * uscale(ts);
            if let Some(r) = Rect::from_xywh(px - w / 2.0 - pad, py - size * 0.7, w + 2.0 * pad, size * 1.4) {
                pm.fill_rect(r, &solid(Theme::get("bg"), 0.85), Transform::identity(), None);
            }
            self.text.draw(pm, label, px, py, size, Align::Center, Theme::get("muted"), 1.0);
        }
    }

    fn draw_node(&mut self, ctx: &mut Ctx, n: &Node, ts: Transform, parent_opacity: f32) {
        let s = &n.spec;
        let op = n.opacity * parent_opacity;
        if op <= 0.0 {
            return;
        }
        let ts = node_transform(n, ts);
        let (x, y) = (s.x.unwrap_or(0.0), s.y.unwrap_or(0.0));
        match n.kind {
            Kind::Rect => {
                let (w, h) = (s.w.unwrap_or(0.0), s.h.unwrap_or(0.0));
                if let Some(p) = rounded_rect(x, y, w, h, s.r.unwrap_or(6.0)) {
                    self.fill_and_stroke(ctx.pm, n, &p, "surface", "muted", op, ts);
                }
                if let Some(label) = n.caption() {
                    self.label(ctx.pm, label, x + w / 2.0, y + h / 2.0, s.size.unwrap_or(DEFAULT_LABEL_SIZE), n.fill, op, ts);
                }
            }
            Kind::Circle => {
                let r = s.r.unwrap_or(0.0);
                if let Some(p) = PathBuilder::from_circle(x, y, r) {
                    self.fill_and_stroke(ctx.pm, n, &p, "surface", "muted", op, ts);
                }
                if let Some(label) = n.caption() {
                    self.label(ctx.pm, label, x, y, s.size.unwrap_or(DEFAULT_LABEL_SIZE), n.fill, op, ts);
                }
            }
            Kind::Line => {
                let (a, b) = ((x, y), (s.x2.unwrap_or(x), s.y2.unwrap_or(y)));
                let Some(color) = paint_or(n.stroke, "fg") else { return };
                let width = s.width.unwrap_or(2.0);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = (dx * dx + dy * dy).sqrt();
                let arrow = s.arrow.unwrap_or(false) && len > ARROW_LEN;
                let (ux, uy) = if len > 0.0 { (dx / len, dy / len) } else { (0.0, 0.0) };
                let end = if arrow { (b.0 - ux * ARROW_LEN * 0.8, b.1 - uy * ARROW_LEN * 0.8) } else { b };
                if let Some(p) = line_path(a, end) {
                    stroke_path(ctx.pm, &p, color, width, op, ts);
                }
                if arrow {
                    if let Some(p) = arrow_path(b, (ux, uy)) {
                        fill_path(ctx.pm, &p, color, op, ts);
                    }
                }
            }
            Kind::Path => {
                if let Some(p) = &n.path {
                    let t = ts.pre_translate(x, y);
                    if let Some(c) = paint_or(n.fill, "none") {
                        fill_path(ctx.pm, p, c, op, t);
                    }
                    if let Some(c) = paint_or(n.stroke, "fg") {
                        stroke_path(ctx.pm, p, c, s.width.unwrap_or(2.0), op, t);
                    }
                }
            }
            Kind::Text => {
                let Some(text) = n.caption() else { return };
                let Some(color) = paint_or(n.fill, "fg") else { return };
                let (px, py) = map(ts, x, y);
                let align = Align::parse(s.align.as_deref(), Align::Left);
                self.text.draw(ctx.pm, text, px, py, s.size.unwrap_or(DEFAULT_LABEL_SIZE) * uscale(ts), align, color, op);
            }
            Kind::Group => {
                let t = ts.pre_translate(x, y);
                for c in by_z(&n.children) {
                    self.draw_node(ctx, c, t, op);
                }
            }
            Kind::Image => {
                let src = s.src.clone().unwrap_or_default();
                match self.image(&src) {
                    Ok(img) => {
                        let (iw, ih) = (img.width() as f32, img.height() as f32);
                        let (w, h) = (s.w.unwrap_or(iw), s.h.unwrap_or(ih));
                        let t = ts.pre_translate(x, y).pre_scale(w / iw, h / ih);
                        let paint = PixmapPaint { opacity: op, quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
                        ctx.pm.draw_pixmap(0, 0, img.as_ref().as_ref(), &paint, t, None);
                    }
                    Err(e) => {
                        ctx.warnings.push(format!("node \"{}\": {e}", n.id()));
                        placeholder(ctx.pm, x, y, s.w.unwrap_or(48.0), s.h.unwrap_or(48.0), ts);
                    }
                }
            }
            Kind::Svg => {
                let markup = s.svg.clone().unwrap_or_default();
                match self.svg(&markup) {
                    Ok(tree) => {
                        let size = tree.size();
                        let (w, h) = (s.w.unwrap_or(size.width()), s.h.unwrap_or(size.height()));
                        let t = ts.pre_translate(x, y).pre_scale(w / size.width(), h / size.height());
                        if op >= 1.0 {
                            resvg::render(&tree, t, &mut ctx.pm.as_mut());
                        } else {
                            let mut layer = Pixmap::new(ctx.pm.width(), ctx.pm.height()).unwrap();
                            resvg::render(&tree, t, &mut layer.as_mut());
                            let paint = PixmapPaint { opacity: op, ..PixmapPaint::default() };
                            ctx.pm.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
                        }
                    }
                    Err(e) => {
                        ctx.warnings.push(format!("node \"{}\": {e}", n.id()));
                        placeholder(ctx.pm, x, y, s.w.unwrap_or(48.0), s.h.unwrap_or(48.0), ts);
                    }
                }
            }
            Kind::Globe => {
                let r = s.r.unwrap_or(0.0);
                let texture = match s.texture.as_deref() {
                    Some(src) => match self.image(src) {
                        Ok(t) => Some(t),
                        Err(e) => {
                            ctx.warnings.push(format!("node \"{}\": texture {e}; using the built-in texture", n.id()));
                            None
                        }
                    },
                    None => None,
                };
                let (cx, cy) = map(ts, x, y);
                globe::draw(ctx.pm, cx, cy, r * uscale(ts), s.lon.unwrap_or(0.0), s.lat.unwrap_or(0.0), texture.as_deref(), op);
                if let Some(c) = paint_or(n.stroke, "none") {
                    if let Some(p) = PathBuilder::from_circle(x, y, r) {
                        stroke_path(ctx.pm, &p, c, s.width.unwrap_or(1.5), op, ts);
                    }
                }
                if let Some(label) = n.caption() {
                    let size = s.size.unwrap_or(DEFAULT_LABEL_SIZE);
                    self.label(ctx.pm, label, x, y + r + size, size, None, op, ts);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_and_stroke(&mut self, pm: &mut Pixmap, n: &Node, p: &Path, fill: &str, stroke: &str, op: f32, ts: Transform) {
        if let Some(c) = paint_or(n.fill, fill) {
            fill_path(pm, p, c, op, ts);
        }
        let width = n.spec.width.unwrap_or(2.0);
        if width > 0.0 {
            if let Some(c) = paint_or(n.stroke, stroke) {
                stroke_path(pm, p, c, width, op, ts);
            }
        }
    }

    /// A centred label in a shape. Text is dark on light fills and light on dark ones.
    #[allow(clippy::too_many_arguments)]
    fn label(&mut self, pm: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, fill: Option<Paint>, op: f32, ts: Transform) {
        // judge the fill as it appears: blended with the background by its alpha and opacity
        let color = match fill {
            Some(Paint::Color(c)) => {
                let a = c.a as f32 / 255.0 * op;
                let seen = luminance(c) * a + luminance(Theme::get("bg")) * (1.0 - a);
                if seen > 0.5 {
                    Theme::get("bg")
                } else {
                    Theme::get("fg")
                }
            }
            _ => Theme::get("fg"),
        };
        let (px, py) = map(ts, x, y);
        self.text.draw(pm, text, px, py, size * uscale(ts), Align::Center, color, op);
    }

    fn image(&mut self, src: &str) -> Result<Arc<Pixmap>, String> {
        let assets = &self.assets;
        self.images
            .entry(src.to_string())
            .or_insert_with(|| {
                let bytes = assets.read(src).map_err(|e| format!("image \"{src}\" not loaded: {e}"))?;
                Pixmap::decode_png(&bytes)
                    .map(Arc::new)
                    .map_err(|e| format!("image \"{src}\" is not a readable PNG: {e}"))
            })
            .clone()
    }

    fn svg(&mut self, markup: &str) -> Result<Arc<usvg::Tree>, String> {
        let mut h = DefaultHasher::new();
        markup.hash(&mut h);
        let fontdb = self.fontdb.clone();
        self.svgs
            .entry(h.finish())
            .or_insert_with(|| {
                let opt = usvg::Options { fontdb, font_family: FONT_FAMILY.to_string(), ..usvg::Options::default() };
                usvg::Tree::from_str(markup, &opt).map(Arc::new).map_err(|e| format!("svg not readable: {e}"))
            })
            .clone()
    }
}

struct Ctx<'a> {
    pm: &'a mut Pixmap,
    warnings: &'a mut Vec<String>,
}

fn by_z(nodes: &[Node]) -> Vec<&Node> {
    let mut v: Vec<&Node> = nodes.iter().collect();
    v.sort_by_key(|n| n.z);
    v
}

/// The uniform scale of a transform (rotation removed): sizes text and globes.
fn uscale(ts: Transform) -> f32 {
    (ts.sx * ts.sx + ts.ky * ts.ky).sqrt()
}

/// Apply a node's `rotate` and `scale` about its centre (or origin for paths, groups and text).
fn node_transform(n: &Node, ts: Transform) -> Transform {
    let s = &n.spec;
    let (rot, sc) = (s.rotate.unwrap_or(0.0), s.scale.unwrap_or(1.0));
    if rot == 0.0 && sc == 1.0 {
        return ts;
    }
    let (x, y) = (s.x.unwrap_or(0.0), s.y.unwrap_or(0.0));
    let (px, py) = match n.kind {
        Kind::Rect | Kind::Image | Kind::Svg => (x + s.w.unwrap_or(0.0) / 2.0, y + s.h.unwrap_or(0.0) / 2.0),
        Kind::Line => ((x + s.x2.unwrap_or(x)) / 2.0, (y + s.y2.unwrap_or(y)) / 2.0),
        _ => (x, y),
    };
    ts.pre_translate(px, py).pre_rotate(rot).pre_scale(sc, sc).pre_translate(-px, -py)
}

fn map(ts: Transform, x: f32, y: f32) -> (f32, f32) {
    (uscale(ts) * x + ts.kx * y + ts.tx, ts.ky * x + ts.sy * y + ts.ty)
}

/// The node's paint, or the theme default when it was left out. `None` means don't paint.
fn paint_or(p: Option<Paint>, default: &str) -> Option<Rgba> {
    match p {
        Some(Paint::None) => None,
        Some(Paint::Color(c)) => Some(c),
        None if default == "none" => None,
        None => Some(Theme::get(default)),
    }
}

fn luminance(c: Rgba) -> f32 {
    (0.2126 * c.r as f32 + 0.7152 * c.g as f32 + 0.0722 * c.b as f32) / 255.0
}

fn solid(c: Rgba, op: f32) -> tiny_skia::Paint<'static> {
    let mut p = tiny_skia::Paint::default();
    p.set_color(c.to_skia(op));
    p.anti_alias = true;
    p
}

fn fill_path(pm: &mut Pixmap, p: &Path, c: Rgba, op: f32, ts: Transform) {
    pm.fill_path(p, &solid(c, op), FillRule::Winding, ts, None);
}

fn stroke_path(pm: &mut Pixmap, p: &Path, c: Rgba, width: f32, op: f32, ts: Transform) {
    if width <= 0.0 {
        return;
    }
    let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    pm.stroke_path(p, &solid(c, op), &stroke, ts, None);
}

fn line_path(a: (f32, f32), b: (f32, f32)) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(a.0, a.1);
    pb.line_to(b.0, b.1);
    pb.finish()
}

fn arrow_path(tip: (f32, f32), dir: (f32, f32)) -> Option<Path> {
    let (ux, uy) = dir;
    let base = (tip.0 - ux * ARROW_LEN, tip.1 - uy * ARROW_LEN);
    let mut pb = PathBuilder::new();
    pb.move_to(tip.0, tip.1);
    pb.line_to(base.0 - uy * ARROW_HALF, base.1 + ux * ARROW_HALF);
    pb.line_to(base.0 + uy * ARROW_HALF, base.1 - ux * ARROW_HALF);
    pb.close();
    pb.finish()
}

pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Drawn where an image or SVG failed to load: a red box with a cross.
fn placeholder(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, ts: Transform) {
    let bad = Theme::get("bad");
    if let Some(p) = rounded_rect(x, y, w, h, 0.0) {
        stroke_path(pm, &p, bad, 2.0, 1.0, ts);
    }
    for (a, b) in [((x, y), (x + w, y + h)), ((x + w, y), (x, y + h))] {
        if let Some(p) = line_path(a, b) {
            stroke_path(pm, &p, bad, 1.5, 1.0, ts);
        }
    }
}

