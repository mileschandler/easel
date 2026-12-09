//! Scene → [`Stage`]. Every value is checked here; errors name the node and prop.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use easel_gfx::{
    pt, stop, Align, Anim, Baseline, Blend, Cap, Color, Ctx, Ease, Expr, Font, Image, Join, Keyframes, Node, Paint, Path, Point, Rect,
    Shape, Stage, Stroke, Svg, TextStyle, Transform,
};
use serde_json::{Map, Value};

use crate::scene::{Edge, Error, Kind, SNode, Scene};
use crate::theme::{self, token};
use crate::value::{self, map2};

/// Most copies (or stream copies alive at once) a node may draw.
pub const MAX_COPIES: f64 = 2000.0;
/// Default label and text size.
pub const LABEL_SIZE: f32 = 16.0;
const EDGE_LABEL_SIZE: f32 = 12.0;
const ARROW_LEN: f32 = 10.0;
const ARROW_HALF: f32 = 5.0;
/// Gap between an edge's end and the node outline.
pub const EDGE_GAP: f32 = 3.0;

/// Where images come from. The scene crate does no file I/O itself.
pub trait Assets {
    /// The bytes of `src`.
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>>;
}

/// Assets that never resolve: images draw as placeholders.
pub struct NoAssets;

impl Assets for NoAssets {
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("no asset source for {src}")))
    }
}

/// Loaded images and parsed SVGs, kept between compiles.
pub struct AssetCache {
    assets: Box<dyn Assets + Send>,
    images: HashMap<String, Result<Image, String>>,
    svgs: HashMap<u64, Result<Svg, String>>,
}

impl AssetCache {
    /// A cache reading through `assets`.
    pub fn new(assets: impl Assets + Send + 'static) -> AssetCache {
        AssetCache { assets: Box::new(assets), images: HashMap::new(), svgs: HashMap::new() }
    }

    pub(crate) fn insert_image(&mut self, name: String, image: Image) {
        self.images.insert(name, Ok(image));
    }

    fn image(&mut self, src: &str) -> Result<Image, String> {
        let assets = &self.assets;
        self.images
            .entry(src.to_string())
            .or_insert_with(|| {
                let bytes = assets.read(src).map_err(|e| format!("image \"{src}\" not loaded: {e}"))?;
                Image::decode_png(&bytes).map_err(|e| format!("image \"{src}\" is not a readable PNG: {e}"))
            })
            .clone()
    }

    fn svg(&mut self, markup: &str) -> Result<Svg, String> {
        let mut h = DefaultHasher::new();
        markup.hash(&mut h);
        self.svgs.entry(h.finish()).or_insert_with(|| Svg::parse(markup)).clone()
    }
}

/// A compiled scene.
pub struct Compiled {
    /// Ready to render at any scene time.
    pub stage: Stage,
    /// Problems that did not stop the scene (e.g. an image that did not load).
    pub warnings: Vec<String>,
}

/// Compile a scene. Fails on the first bad value.
pub fn compile(scene: &Scene, assets: &mut AssetCache) -> Result<Compiled, Error> {
    let font = match &scene.look {
        Some(l) if crate::scene::look_wants_pixel_font(l) => Font::pixel(),
        _ => Font::default(),
    };
    let mut c = Compiler { assets, warnings: Vec::new(), anchors: HashMap::new(), scene, font };
    let root: Space = Arc::new(|_| Transform::IDENTITY);
    for n in &scene.nodes {
        c.anchor(n, 0.0, root.clone())?;
    }
    let mut stage = Stage::new(scene.canvas.0, scene.canvas.1);
    stage.background = scene.background;
    stage.look = match &scene.look {
        Some(l) => crate::scene::parse_look(l)?,
        None => easel_gfx::Look::house(),
    };
    for n in &scene.nodes {
        let node = c.node(n, 0.0, root.clone())?;
        stage.nodes.push(node);
    }
    for e in &scene.edges {
        let node = c.edge(e)?;
        stage.nodes.push(node);
    }
    Ok(Compiled { stage, warnings: c.warnings })
}

// ------------------------------------------------------------------ anchors

/// The outline an edge attaches to, in canvas coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// A box.
    Rect(Rect),
    /// An ellipse (circles have equal radii).
    Ellipse(Point, f32, f32),
    /// A point.
    Point(Point),
}

impl Anchor {
    /// The centre.
    pub fn center(&self) -> Point {
        match *self {
            Anchor::Rect(r) => r.center(),
            Anchor::Ellipse(c, ..) | Anchor::Point(c) => c,
        }
    }

    fn reach(&self, u: Point) -> f32 {
        match *self {
            Anchor::Rect(r) => {
                let tx = if u.x.abs() > 1e-6 { r.w / 2.0 / u.x.abs() } else { f32::INFINITY };
                let ty = if u.y.abs() > 1e-6 { r.h / 2.0 / u.y.abs() } else { f32::INFINITY };
                tx.min(ty)
            }
            Anchor::Ellipse(_, rx, ry) => {
                if rx <= 0.0 || ry <= 0.0 {
                    return 0.0;
                }
                1.0 / ((u.x / rx).powi(2) + (u.y / ry).powi(2)).sqrt()
            }
            Anchor::Point(_) => 0.0,
        }
    }

    fn in_world(self, transform: Transform) -> Self {
        if transform.is_identity() { return self; }
        let center = self.center();
        let world = transform.apply(center);
        if let Anchor::Point(_) = self { return Anchor::Point(world); }
        let bounds = self.bounds();
        let u = transform.apply(center + pt(bounds.w / 2.0, 0.0)) - world;
        let v = transform.apply(center + pt(0.0, bounds.h / 2.0)) - world;
        match self {
            Anchor::Ellipse(..) => Anchor::Ellipse(world, u.x.hypot(v.x), u.y.hypot(v.y)),
            _ => {
                let (rx, ry) = (u.x.abs() + v.x.abs(), u.y.abs() + v.y.abs());
                Anchor::Rect(Rect::new(world.x - rx, world.y - ry, 2.0 * rx, 2.0 * ry))
            }
        }
    }

    fn bounds(&self) -> Rect {
        match *self {
            Anchor::Rect(r) => r,
            Anchor::Ellipse(c, rx, ry) => Rect::new(c.x - rx, c.y - ry, 2.0 * rx, 2.0 * ry),
            Anchor::Point(p) => Rect::new(p.x, p.y, 0.0, 0.0),
        }
    }
}

/// Start and end of a connector from `a` to `b`, stopping short of both outlines.
pub fn endpoints(a: Anchor, b: Anchor) -> (Point, Point) {
    let (ca, cb) = (a.center(), b.center());
    let d = cb - ca;
    let len = d.length();
    if len < 1e-3 {
        return (ca, cb);
    }
    let u = d * (1.0 / len);
    let (ra, rb) = (a.reach(u) + EDGE_GAP, b.reach(u) + EDGE_GAP);
    if ra + rb >= len {
        return (ca, cb);
    }
    (ca + u * ra, cb - u * rb)
}

type Space = Arc<dyn Fn(f64) -> Transform + Send + Sync>;
type AnchorFn = Arc<dyn Fn(f64) -> Anchor + Send + Sync>;

struct Compiler<'a> {
    assets: &'a mut AssetCache,
    warnings: Vec<String>,
    anchors: HashMap<String, AnchorFn>,
    scene: &'a Scene,
    /// The scene's default font (its look may ask for the pixel font).
    font: Font,
}

/// Typed access to a node's props with errors that name the node.
struct Props<'a> {
    id: &'a str,
    o: &'a Map<String, Value>,
}

impl Props<'_> {
    fn e(&self, m: impl std::fmt::Display) -> Error {
        Error(format!("node \"{}\": {m}", self.id))
    }
    fn get(&self, k: &str) -> Option<&Value> {
        self.o.get(k)
    }
    fn num(&self, k: &str, default: f32) -> Result<Anim<f32>, Error> {
        match self.o.get(k) {
            None => Ok(Anim::Const(default)),
            Some(v) => value::num(v, k).map_err(|m| self.e(m)),
        }
    }
    /// A number that may not be negative when constant.
    fn size(&self, k: &str, default: f32) -> Result<Anim<f32>, Error> {
        let a = self.num(k, default)?;
        if let Anim::Const(v) = a {
            if v < 0.0 {
                return Err(self.e(format!("\"{k}\" must not be negative (got {v})")));
            }
        }
        Ok(a)
    }
    fn fixed(&self, k: &str) -> Result<Option<f32>, Error> {
        self.o.get(k).map(|v| value::number(v, k).map_err(|m| self.e(m))).transpose()
    }
    fn secs(&self, k: &str) -> Result<Option<f64>, Error> {
        self.o.get(k).map(|v| value::seconds(v, k).map_err(|m| self.e(m))).transpose()
    }
    fn boolean(&self, k: &str, default: bool) -> Result<bool, Error> {
        match self.o.get(k) {
            None => Ok(default),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(self.e(format!("\"{k}\" must be true or false"))),
        }
    }
    fn string(&self, k: &str) -> Result<Option<&str>, Error> {
        match self.o.get(k) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(self.e(format!("\"{k}\" must be a string"))),
        }
    }
    fn paint(&self, k: &str, bbox: Rect, default: Option<&str>) -> Result<Option<Anim<Paint>>, Error> {
        match self.o.get(k) {
            None => Ok(default.map(|d| Anim::Const(Paint::Solid(token(d))))),
            Some(v) => value::paint(v, k, bbox).map_err(|m| self.e(m)),
        }
    }
}

/// Sample an animation at scene time `t` for a node that appeared at `born`.
fn at(a: &Anim<f32>, t: f64, born: f64) -> f32 {
    a.sample(&Ctx { t, life: t - born, ..Default::default() })
}

/// The same local-to-parent transform used when drawing a group.
fn group_space(p: &Props, x: &Anim<f32>, y: &Anim<f32>, born: f64, parent: Space) -> Result<Space, Error> {
    let mut group = Node::group(p.id);
    group.x = x.clone();
    group.y = y.clone();
    group.scale = p.num("scale", 1.0)?;
    group.scale_x = p.num("scale_x", 1.0)?;
    group.scale_y = p.num("scale_y", 1.0)?;
    group.rotate = p.num("rotate", 0.0)?;
    Ok(Arc::new(move |t| {
        let local = group.local_transform(&Ctx { t, life: t - born, ..Default::default() });
        parent(t).pre(local)
    }))
}

impl Compiler<'_> {
    /// The font a text or label asks for (`font`: pixel or mono), else the scene's.
    fn font_of(&self, p: &Props) -> Result<Font, Error> {
        match p.string("font")? {
            None => Ok(self.font.clone()),
            Some("pixel") => Ok(Font::pixel()),
            Some("mono") => Ok(Font::default()),
            Some(f) => Err(p.e(format!("\"font\" must be \"pixel\" or \"mono\" (got \"{f}\")"))),
        }
    }

    /// Build the anchor functions for `n` and its children.
    fn anchor(&mut self, n: &SNode, _parent_born: f64, space: Space) -> Result<(), Error> {
        let p = Props { id: &n.id, o: &n.props };
        let born = n.born + p.secs("start")?.unwrap_or(0.0);
        let (x, y) = (p.num("x", 0.0)?, p.num("y", 0.0)?);
        let boxed = matches!(n.kind, Kind::Rect | Kind::Image | Kind::Svg | Kind::Sprite) || (n.kind == Kind::Shader && p.get("r").is_none());
        let kind = if boxed { Kind::Rect } else { n.kind };
        let f: AnchorFn = match kind {
            Kind::Rect | Kind::Image | Kind::Svg | Kind::Sprite => {
                let (w, h) = match n.kind {
                    Kind::Image | Kind::Svg | Kind::Sprite => {
                        let (w, h) = self.natural_size(n)?;
                        (p.num("w", w)?, p.num("h", h)?)
                    }
                    _ => (p.num("w", 0.0)?, p.num("h", 0.0)?),
                };
                Arc::new(move |t| {
                    Anchor::Rect(Rect::new(at(&x, t, born), at(&y, t, born), at(&w, t, born), at(&h, t, born)))
                })
            }
            Kind::Circle | Kind::Arc | Kind::Shader => {
                let r = p.num("r", 0.0)?;
                Arc::new(move |t| {
                    let rr = at(&r, t, born);
                    Anchor::Ellipse(pt(at(&x, t, born), at(&y, t, born)), rr, rr)
                })
            }
            Kind::Ellipse => {
                let (rx, ry) = (p.num("rx", 0.0)?, p.num("ry", 0.0)?);
                Arc::new(move |t| {
                    Anchor::Ellipse(pt(at(&x, t, born), at(&y, t, born)), at(&rx, t, born), at(&ry, t, born))
                })
            }
            Kind::Line => {
                let (x2, y2) = (p.num("x2", 0.0)?, p.num("y2", 0.0)?);
                Arc::new(move |t| {
                    let a = pt(at(&x, t, born), at(&y, t, born));
                    let b = pt(at(&x2, t, born), at(&y2, t, born));
                    Anchor::Point(a.lerp(b, 0.5))
                })
            }
            Kind::Text => {
                let txt = value::text(p.get("text").unwrap_or(&Value::Null), "text").map_err(|m| p.e(m))?;
                let style = text_style(&p)?;
                let font = self.font_of(&p)?;
                Arc::new(move |t| {
                    let s = txt.sample(&Ctx { t, life: t - born, ..Default::default() });
                    let b = font.measure(&s, &style);
                    let at_p = pt(at(&x, t, born), at(&y, t, born));
                    Anchor::Rect(Rect::new(at_p.x + b.x, at_p.y + b.y, b.w, b.h))
                })
            }
            Kind::Polygon | Kind::Path => {
                let path = self.outline(n, &p)?;
                Arc::new(move |t| {
                    let o = pt(at(&x, t, born), at(&y, t, born));
                    match path.sample(&Ctx { t, life: t - born, ..Default::default() }).bounds() {
                        Some(b) => Anchor::Rect(Rect::new(b.x + o.x, b.y + o.y, b.w, b.h)),
                        None => Anchor::Point(o),
                    }
                })
            }
            Kind::Group => {
                let inner = group_space(&p, &x, &y, born, space.clone())?;
                for c in &n.children {
                    self.anchor(c, born, inner.clone())?;
                }
                let kids: Vec<AnchorFn> = n.children.iter().filter_map(|c| self.anchors.get(&c.id).cloned()).collect();
                Arc::new(move |t| {
                    let mut b: Option<Rect> = None;
                    for k in &kids {
                        let r = k(t).bounds();
                        b = Some(b.map_or(r, |b| b.union(&r)));
                    }
                    match b {
                        Some(r) => Anchor::Rect(r),
                        None => Anchor::Point(inner(t).apply(Point::ZERO)),
                    }
                })
            }
        };
        // Group bounds already enclose their children in world space.
        let world: AnchorFn = if kind == Kind::Group { f } else {
            Arc::new(move |t| f(t).in_world(space(t)))
        };
        self.anchors.insert(n.id.clone(), world);
        Ok(())
    }

    fn natural_size(&mut self, n: &SNode) -> Result<(f32, f32), Error> {
        let p = Props { id: &n.id, o: &n.props };
        Ok(match n.kind {
            Kind::Image => match self.assets.image(p.string("src")?.unwrap_or_default()) {
                Ok(img) => (img.width() as f32, img.height() as f32),
                Err(_) => (48.0, 48.0),
            },
            Kind::Svg => match self.assets.svg(p.string("svg")?.unwrap_or_default()) {
                Ok(svg) => svg.size(),
                Err(_) => (48.0, 48.0),
            },
            Kind::Sprite => {
                let (rows, px) = sprite_rows(&p)?;
                let cols = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
                (cols as f32 * px, rows.len() as f32 * px)
            }
            _ => (0.0, 0.0),
        })
    }

    /// The local outline of a polygon or path node (relative to its x, y).
    fn outline(&self, n: &SNode, p: &Props) -> Result<Anim<Path>, Error> {
        match n.kind {
            Kind::Path => value::path(p.get("d").unwrap_or(&Value::Null), "d").map_err(|m| p.e(m)),
            _ => {
                let pts = match p.get("points") {
                    Some(Value::Array(a)) if a.len() >= 2 => a
                        .iter()
                        .map(|q| match q.as_array().map(Vec::as_slice) {
                            Some([x, y]) => match (x.as_f64(), y.as_f64()) {
                                (Some(x), Some(y)) => Some(pt(x as f32, y as f32)),
                                _ => None,
                            },
                            _ => None,
                        })
                        .collect::<Option<Vec<Point>>>(),
                    _ => None,
                };
                let pts = pts.ok_or_else(|| p.e("\"points\" must be a list of at least two [x, y] pairs"))?;
                let closed = p.boolean("closed", true)?;
                Ok(Anim::Const(if closed { Path::polygon(&pts) } else { Path::polyline(&pts) }))
            }
        }
    }

    // -------------------------------------------------------------- nodes

    fn node(&mut self, n: &SNode, parent_born: f64, space: Space) -> Result<Node, Error> {
        let p = Props { id: &n.id, o: &n.props };
        let start = p.secs("start")?.unwrap_or(0.0);
        let born = n.born + start;
        let (x, y) = (p.num("x", 0.0)?, p.num("y", 0.0)?);

        // kind-specific shape; `pos` is where the local origin goes, `bbox` the local box
        let mut paints: Option<(Option<&str>, Option<&str>, f32)> = None; // default fill, stroke, width
        let mut cap = Cap::Butt;
        let mut kids: Vec<Node> = Vec::new();
        let (shape, pos, bbox, label_at): (Shape, (Anim<f32>, Anim<f32>), Rect, Point) = match n.kind {
            Kind::Rect => {
                let (w, h, r) = (p.size("w", 0.0)?, p.size("h", 0.0)?, p.size("r", 6.0)?);
                paints = Some((Some("surface"), Some("muted"), 2.0));
                let notch = p.fixed("notch")?.unwrap_or(0.0).max(0.0);
                let path = match (&w, &h, &r) {
                    _ if notch > 0.0 => {
                        let (w, h) = (w.clone(), h.clone());
                        Anim::func(move |cx: &Ctx| notched_rect(w.sample(cx), h.sample(cx), notch))
                    }
                    (Anim::Const(w), Anim::Const(h), Anim::Const(r)) => Anim::Const(Path::rounded_rect(Rect::new(-w / 2.0, -h / 2.0, *w, *h), *r)),
                    _ => {
                        let (w, h, r) = (w.clone(), h.clone(), r.clone());
                        Anim::func(move |cx: &Ctx| {
                            let (w, h) = (w.sample(cx), h.sample(cx));
                            Path::rounded_rect(Rect::new(-w / 2.0, -h / 2.0, w, h), r.sample(cx))
                        })
                    }
                };
                let bb = box_of(&w, &h);
                (Shape::Path(path), (map2(&x, &w, |x, w| x + w / 2.0), map2(&y, &h, |y, h| y + h / 2.0)), bb, Point::ZERO)
            }
            Kind::Circle | Kind::Ellipse => {
                let (rx, ry) = if n.kind == Kind::Circle {
                    let r = p.size("r", 0.0)?;
                    (r.clone(), r)
                } else {
                    (p.size("rx", 0.0)?, p.size("ry", 0.0)?)
                };
                paints = Some((Some("surface"), Some("muted"), 2.0));
                let bb = match (&rx, &ry) {
                    (Anim::Const(a), Anim::Const(b)) => Rect::new(-a, -b, 2.0 * a, 2.0 * b),
                    _ => Rect::new(-1.0, -1.0, 2.0, 2.0),
                };
                let path = match (&rx, &ry) {
                    (Anim::Const(a), Anim::Const(b)) => Anim::Const(Path::ellipse(Point::ZERO, *a, *b)),
                    _ => {
                        let (a, b) = (rx.clone(), ry.clone());
                        Anim::func(move |cx: &Ctx| Path::ellipse(Point::ZERO, a.sample(cx), b.sample(cx)))
                    }
                };
                (Shape::Path(path), (x.clone(), y.clone()), bb, Point::ZERO)
            }
            Kind::Line => {
                let (x2, y2) = (p.num("x2", 0.0)?, p.num("y2", 0.0)?);
                paints = Some((None, Some("fg"), 2.0));
                cap = Cap::Round;
                let arrow = p.boolean("arrow", false)?;
                let (dx, dy) = (map2(&x2, &x, |b, a| b - a), map2(&y2, &y, |b, a| b - a));
                let (sdx, sdy) = (dx.clone(), dy.clone());
                let path = Anim::func(move |cx: &Ctx| {
                    let d = pt(sdx.sample(cx), sdy.sample(cx));
                    let (a, b) = (d * -0.5, d * 0.5);
                    Path::line(a, if arrow { shaft_end(a, b) } else { b })
                });
                if arrow {
                    let (adx, ady) = (dx.clone(), dy.clone());
                    let stroke = p.paint("stroke", Rect::default(), Some("fg"))?;
                    let head = Anim::func(move |cx: &Ctx| {
                        let d = pt(adx.sample(cx), ady.sample(cx));
                        arrow_head(d * -0.5, d * 0.5)
                    });
                    let mut h = Node::path(format!("{}#arrow", n.id), head);
                    h.fill = stroke;
                    kids.push(h);
                }
                let bb = Rect::new(-1.0, -1.0, 2.0, 2.0);
                (Shape::Path(path), (map2(&x, &x2, |a, b| (a + b) / 2.0), map2(&y, &y2, |a, b| (a + b) / 2.0)), bb, Point::ZERO)
            }
            Kind::Arc => {
                let (r, sweep, from) = (p.size("r", 0.0)?, p.num("sweep", 360.0)?, p.num("from", -90.0)?);
                paints = Some((None, Some("fg"), 2.0));
                cap = Cap::Round;
                let bb = match &r {
                    Anim::Const(r) => Rect::new(-r, -r, 2.0 * r, 2.0 * r),
                    _ => Rect::new(-1.0, -1.0, 2.0, 2.0),
                };
                let path = Anim::func(move |cx: &Ctx| Path::arc(Point::ZERO, r.sample(cx), from.sample(cx), sweep.sample(cx)));
                (Shape::Path(path), (x.clone(), y.clone()), bb, Point::ZERO)
            }
            Kind::Polygon | Kind::Path => {
                let path = self.outline(n, &p)?;
                paints = Some(if n.kind == Kind::Path { (None, Some("fg"), 2.0) } else { (Some("surface"), Some("muted"), 2.0) });
                let bb = path.sample(&Ctx::default()).bounds().unwrap_or_default();
                (Shape::Path(path), (x.clone(), y.clone()), bb, bb.center())
            }
            Kind::Text => {
                let txt = value::text(p.get("text").unwrap_or(&Value::Null), "text").map_err(|m| p.e(m))?;
                let shown = p.get("chars").map(|c| value::num(c, "chars")).transpose().map_err(|m| p.e(m))?;
                let style = text_style(&p)?;
                paints = Some((Some("fg"), None, 1.0));
                let font = self.font_of(&p)?;
                let bb = match &txt {
                    Anim::Const(s) => font.measure(s, &style),
                    _ => Rect::new(0.0, -style.size / 2.0, style.size * 4.0, style.size),
                };
                (Shape::Text { text: txt, font, style, shown }, (x.clone(), y.clone()), bb, Point::ZERO)
            }
            Kind::Group => {
                let inner = group_space(&p, &x, &y, born, space.clone())?;
                for c in &n.children {
                    kids.push(self.node(c, born, inner.clone())?);
                }
                (Shape::Group, (x.clone(), y.clone()), Rect::default(), Point::ZERO)
            }
            Kind::Image => {
                let (nw, nh) = self.natural_size(n)?;
                let (w, h) = (p.fixed("w")?.unwrap_or(nw), p.fixed("h")?.unwrap_or(nh));
                let r = Rect::new(-w / 2.0, -h / 2.0, w, h);
                let src = p.string("src")?.unwrap_or_default();
                let shape = match self.assets.image(src) {
                    Ok(image) => Shape::Image { image, rect: r },
                    Err(e) => {
                        self.warnings.push(format!("node \"{}\": {e}", n.id));
                        kids.push(placeholder(&n.id, r));
                        Shape::Group
                    }
                };
                (shape, (map2(&x, &Anim::Const(w), |x, w| x + w / 2.0), map2(&y, &Anim::Const(h), |y, h| y + h / 2.0)), r, Point::ZERO)
            }
            Kind::Svg => {
                let (nw, nh) = self.natural_size(n)?;
                let (w, h) = (p.fixed("w")?.unwrap_or(nw), p.fixed("h")?.unwrap_or(nh));
                let r = Rect::new(-w / 2.0, -h / 2.0, w, h);
                let markup = p.string("svg")?.unwrap_or_default();
                if !markup.trim_start().starts_with('<') {
                    return Err(p.e("\"svg\" must be inline SVG markup starting with <svg"));
                }
                let shape = match self.assets.svg(markup) {
                    Ok(svg) => {
                        let (sw, sh) = svg.size();
                        let fit = Transform::scale(w / sw, h / sh).then_translate(-w / 2.0, -h / 2.0);
                        Shape::Draw(Arc::new(move |cv, _cx, tf| svg.draw(cv, tf.pre(fit))))
                    }
                    Err(e) => {
                        self.warnings.push(format!("node \"{}\": {e}", n.id));
                        kids.push(placeholder(&n.id, r));
                        Shape::Group
                    }
                };
                (shape, (map2(&x, &Anim::Const(w), |x, w| x + w / 2.0), map2(&y, &Anim::Const(h), |y, h| y + h / 2.0)), r, Point::ZERO)
            }
            Kind::Sprite => {
                let (rows, px) = sprite_rows(&p)?;
                let (nw, nh) = self.natural_size(n)?;
                let r = Rect::new(-nw / 2.0, -nh / 2.0, nw, nh);
                let mut colors: HashMap<char, Option<Color>> = HashMap::new();
                colors.insert(' ', None);
                colors.insert('.', None);
                match p.get("colors") {
                    None => {}
                    Some(Value::Object(m)) => {
                        for (k, v) in m {
                            let mut cs = k.chars();
                            let (Some(c), None) = (cs.next(), cs.next()) else {
                                return Err(p.e(format!("\"colors\": key \"{k}\" must be one character")));
                            };
                            let col = v.as_str().ok_or_else(|| p.e(format!("\"colors\": \"{k}\" must be a colour")))?;
                            colors.insert(c, theme::color(col).map_err(|m| p.e(format!("\"colors\": {m}")))?);
                        }
                    }
                    Some(_) => return Err(p.e("\"colors\" must map single characters to colours, like {\"#\":\"accent\"}")),
                }
                // one rect per run of the same character in a row
                let mut runs: Vec<(Color, Rect)> = Vec::new();
                for (ry, row) in rows.iter().enumerate() {
                    let cs: Vec<char> = row.chars().collect();
                    let mut x0 = 0;
                    while x0 < cs.len() {
                        let c = cs[x0];
                        let mut x1 = x0 + 1;
                        while x1 < cs.len() && cs[x1] == c {
                            x1 += 1;
                        }
                        let col = match colors.get(&c) {
                            Some(col) => *col,
                            None if p.get("colors").is_none() => Some(theme::token("fg")),
                            None => return Err(p.e(format!("\"pixels\" uses \"{c}\" but \"colors\" has no colour for it (\" \" and \".\" are clear)"))),
                        };
                        if let Some(col) = col {
                            runs.push((col, Rect::new(r.x + x0 as f32 * px, r.y + ry as f32 * px, (x1 - x0) as f32 * px, px)));
                        }
                        x0 = x1;
                    }
                }
                let shape = Shape::Draw(Arc::new(move |cv, _cx, tf| {
                    // hard edges: smoothed runs leave faint seams between rows at fractional zoom
                    let o = easel_gfx::DrawOpts { anti_alias: false, ..Default::default() };
                    for (col, rr) in &runs {
                        cv.fill(&Path::rect(*rr), &Paint::Solid(*col), tf, o);
                    }
                }));
                (shape, (map2(&x, &Anim::Const(nw), |x, w| x + w / 2.0), map2(&y, &Anim::Const(nh), |y, h| y + h / 2.0)), r, Point::ZERO)
            }
            Kind::Shader => {
                let (area, bb, pos) = match p.fixed("r")? {
                    Some(r) => (Path::circle(Point::ZERO, r), Rect::new(-r, -r, 2.0 * r, 2.0 * r), (x.clone(), y.clone())),
                    None => {
                        let (w, h) = (p.fixed("w")?.unwrap_or(0.0), p.fixed("h")?.unwrap_or(0.0));
                        let r = Rect::new(-w / 2.0, -h / 2.0, w, h);
                        (Path::rect(r), r, (map2(&x, &Anim::Const(w), |x, w| x + w / 2.0), map2(&y, &Anim::Const(h), |y, h| y + h / 2.0)))
                    }
                };
                let f = shader(&p, bb)?;
                (Shape::Shader { area, f }, pos, bb, Point::ZERO)
            }
        };

        let mut node = Node::new(n.id.clone(), shape);
        node.x = pos.0;
        node.y = pos.1;
        node.rotate = p.num("rotate", 0.0)?;
        node.scale = p.num("scale", 1.0)?;
        node.scale_x = p.num("scale_x", 1.0)?;
        node.scale_y = p.num("scale_y", 1.0)?;
        node.opacity = p.num("opacity", 1.0)?;
        if let Anim::Const(o) = node.opacity {
            if !(0.0..=1.0).contains(&o) {
                return Err(p.e(format!("\"opacity\" must be between 0 and 1 (got {o})")));
            }
        }
        node.z = p.fixed("z")?.unwrap_or(0.0);
        if let Some(b) = p.string("blend")? {
            node.blend = Blend::from_name(b).ok_or_else(|| {
                p.e(format!("unknown blend \"{b}\"; use one of {}", Blend::ALL.iter().map(|(_, n)| *n).collect::<Vec<_>>().join(", ")))
            })?;
        }
        node.start = n.born - parent_born + start;
        node.end = p.secs("end")?.map(|e| n.born - parent_born + e);
        if let Some(e) = node.end {
            if e <= node.start {
                return Err(p.e("\"end\" must be later than \"start\""));
            }
        }

        if let Some((fill, stroke, width)) = paints {
            node.fill = p.paint("fill", bbox, fill)?;
            node.stroke = p.paint("stroke", bbox, stroke)?;
            let w = p.size("width", width)?;
            node.stroke_style = Stroke { width, cap, join: Join::Round, ..Default::default() };
            match w {
                Anim::Const(w) => node.stroke_style.width = w,
                other => node.stroke_width = other,
            }
            if let Some(c) = p.string("cap")? {
                node.stroke_style.cap = match c {
                    "butt" => Cap::Butt,
                    "round" => Cap::Round,
                    "square" => Cap::Square,
                    _ => return Err(p.e(format!("\"cap\" must be butt, round or square (got \"{c}\")"))),
                };
            }
            if let Some(j) = p.string("join")? {
                node.stroke_style.join = match j {
                    "miter" => Join::Miter,
                    "round" => Join::Round,
                    "bevel" => Join::Bevel,
                    _ => return Err(p.e(format!("\"join\" must be miter, round or bevel (got \"{j}\")"))),
                };
            }
            if let Some(d) = p.get("dash") {
                node.stroke_style.dash = dash(d).ok_or_else(|| p.e("\"dash\" must be a list of positive lengths, like [6, 4]"))?;
            }
            node.dash_offset = p.num("dash_offset", 0.0)?;
            match p.get("trim") {
                None => {}
                Some(Value::Array(a)) if a.len() == 2 => {
                    node.trim_start = value::num(&a[0], "trim").map_err(|m| p.e(m))?;
                    node.trim_end = value::num(&a[1], "trim").map_err(|m| p.e(m))?;
                }
                Some(v) => node.trim_end = value::num(v, "trim").map_err(|m| p.e(format!("{m} (or [start, end])")))?,
            }
            node.trim_offset = p.num("trim_offset", 0.0)?;
            node.shadow = shadow(&p)?;
            if let Some(b) = p.get("bevel") {
                let base = value::const_color(&node.fill).unwrap_or(token("surface"));
                let (w, light, dark) = match b {
                    Value::Bool(false) => (0.0, base, base),
                    Value::Bool(true) => (3.0, base.lerp(Color::WHITE, 0.3), base.lerp(Color::BLACK, 0.45)),
                    Value::Number(n) => (n.as_f64().unwrap_or(0.0) as f32, base.lerp(Color::WHITE, 0.3), base.lerp(Color::BLACK, 0.45)),
                    Value::Object(o) => {
                        let c = |k: &str, d: Color| -> Result<Color, Error> {
                            match o.get(k).and_then(Value::as_str) {
                                None => Ok(d),
                                Some(s) => theme::solid(s).map_err(|m| p.e(format!("\"bevel\": {m}"))),
                            }
                        };
                        let w = o.get("width").and_then(Value::as_f64).unwrap_or(3.0) as f32;
                        (w, c("light", base.lerp(Color::WHITE, 0.3))?, c("dark", base.lerp(Color::BLACK, 0.45))?)
                    }
                    _ => return Err(p.e("\"bevel\" must be true, a width, or {width, light, dark}")),
                };
                if w > 0.0 {
                    node.bevel = Some((w, light, dark));
                }
            }
        }

        if let Some(f) = p.get("follow") {
            node.motion = Some(self.follow(f, &p, space.clone())?);
        }
        if let Some(c) = p.get("copies") {
            let k = c.as_u64().filter(|k| *k >= 1 && *k as f64 <= MAX_COPIES);
            node.instances = Some(easel_gfx::Instances::Count(k.ok_or_else(|| p.e(format!("\"copies\" must be a whole number from 1 to {MAX_COPIES}")))? as u32));
        }
        if let Some(s) = p.get("spawn") {
            if node.instances.is_some() {
                return Err(p.e("give \"copies\" or \"spawn\", not both"));
            }
            node.instances = Some(spawn(s).map_err(|m| p.e(m))?);
        }

        // label: centred on the shape, dark on light fills
        if let Some(l) = p.get("label") {
            let txt = value::text(l, "label").map_err(|m| p.e(m))?;
            let size = p.fixed("size")?.unwrap_or(LABEL_SIZE);
            let seen = match value::const_color(&node.fill) {
                Some(c) => {
                    let a = c.a as f32 / 255.0;
                    c.luminance() * a + token("bg").luminance() * (1.0 - a)
                }
                None => 0.0,
            };
            let color = if seen > 0.35 { token("bg") } else { token("fg") };
            let style = TextStyle::new(size).align(Align::Center).baseline(Baseline::Middle);
            let mut t = Node::new(format!("{}#label", n.id), Shape::Text { text: txt, font: self.font_of(&p)?, style, shown: None }).fill(color).at(label_at.x, label_at.y);
            t.z = f32::MAX;
            kids.push(t);
        }
        if n.kind == Kind::Group {
            if let Some(c) = p.get("clip") {
                node.clip = Some(clip(c).ok_or_else(|| p.e("\"clip\" must be [x, y, w, h] or SVG path data"))?);
            }
        }
        node.children = kids;
        Ok(node)
    }

    fn follow(&self, v: &Value, p: &Props, space: Space) -> Result<easel_gfx::Motion, Error> {
        let e = |m: &str| p.e(format!("\"follow\": {m}"));
        let Value::Object(o) = v else {
            return Err(e("must be an object like {\"path\":\"edge:a->b\",\"duration\":1}"));
        };
        for k in o.keys() {
            if !matches!(k.as_str(), "path" | "duration" | "progress" | "ease" | "repeat" | "alternate" | "delay" | "orient") {
                return Err(e(&format!("unknown option \"{k}\"; use path, duration or progress, ease, repeat, alternate, delay, orient")));
            }
        }
        let route = match o.get("path").and_then(Value::as_str) {
            Some(s) if s.starts_with("edge:") => {
                let (a, b) = s["edge:".len()..].split_once("->").ok_or_else(|| e("an edge path is \"edge:from->to\""))?;
                if self.scene.edge(a, b).is_none() {
                    return Err(e(&format!("unknown edge \"{a}->{b}\"")));
                }
                let (fa, fb) = (self.anchors[a].clone(), self.anchors[b].clone());
                Anim::func(move |cx: &Ctx| {
                    let (s, t) = endpoints(fa(cx.t), fb(cx.t));
                    space(cx.t).invert().map_or_else(Path::empty, |local| Path::line(local.apply(s), local.apply(t)))
                })
            }
            Some(d) => value::path(&Value::from(d), "follow.path").map_err(|m| p.e(m))?,
            None => return Err(e("needs \"path\": \"edge:a->b\" or SVG path data")),
        };
        let progress = match (o.get("progress"), o.get("duration")) {
            (Some(pr), None) => value::num(pr, "follow.progress").map_err(|m| p.e(m))?,
            (None, Some(d)) => {
                let d = value::seconds(d, "follow.duration").map_err(|m| p.e(m))?.max(1e-3);
                let ease = match o.get("ease") {
                    Some(Value::String(s)) => Ease::parse(s).map_err(|m| e(&m))?,
                    None => Ease::Linear,
                    Some(_) => return Err(e("\"ease\" must be a name like \"in-out-sine\"")),
                };
                let mut k = Keyframes::new(0.0f32).key(d, 1.0, ease);
                match o.get("repeat") {
                    None => {}
                    Some(Value::String(s)) if s == "forever" => k = k.forever(),
                    Some(r) => k = k.times(r.as_f64().filter(|r| *r > 0.0).ok_or_else(|| e("\"repeat\" must be a positive number or \"forever\""))?),
                }
                if o.get("alternate").and_then(Value::as_bool) == Some(true) {
                    k = k.alternate();
                }
                if let Some(d) = o.get("delay") {
                    k = k.delay(d.as_f64().ok_or_else(|| e("\"delay\" must be seconds"))?);
                }
                Anim::Keys(k)
            }
            _ => return Err(e("give \"duration\" (seconds for one trip) or \"progress\" (0 to 1, may be animated), not both")),
        };
        let orient = o.get("orient").and_then(Value::as_bool).unwrap_or(false);
        Ok(easel_gfx::Motion { path: route, progress, orient })
    }

    // -------------------------------------------------------------- edges

    fn edge(&self, e: &Edge) -> Result<Node, Error> {
        let id = format!("edge:{}", e.id());
        let p = Props { id: &id, o: &e.props };
        let (fa, fb) = (self.anchors[&e.from].clone(), self.anchors[&e.to].clone());
        let arrow = p.boolean("arrow", true)?;
        let ends = move |t: f64| endpoints(fa(t), fb(t));
        let shaft = {
            let ends = ends.clone();
            Anim::func(move |cx: &Ctx| {
                let (a, b) = ends(cx.t);
                if a.distance(b) < 0.5 {
                    return Path::empty();
                }
                Path::line(a, if arrow { shaft_end(a, b) } else { b })
            })
        };
        let stroke = p.paint("stroke", Rect::default(), Some("muted"))?;
        let mut node = Node::path(id.clone(), shaft);
        node.stroke = stroke.clone();
        node.stroke_style = Stroke { width: 2.0, cap: Cap::Round, join: Join::Round, ..Default::default() };
        match p.size("width", 2.0)? {
            Anim::Const(w) => node.stroke_style.width = w,
            w => node.stroke_width = w,
        }
        if let Some(d) = p.get("dash") {
            node.stroke_style.dash = dash(d).ok_or_else(|| p.e("\"dash\" must be a list of positive lengths, like [6, 4]"))?;
        }
        node.dash_offset = p.num("dash_offset", 0.0)?;
        node.opacity = p.num("opacity", 1.0)?;
        node.z = 0.5;
        if arrow {
            let ends = ends.clone();
            let mut h = Node::path(format!("{id}#arrow"), Anim::func(move |cx: &Ctx| {
                let (a, b) = ends(cx.t);
                if a.distance(b) <= ARROW_LEN {
                    return Path::empty();
                }
                arrow_head(a, b)
            }));
            h.fill = stroke;
            node.children.push(h);
        }
        if let Some(l) = p.get("label") {
            let txt = value::text(l, "label").map_err(|m| p.e(m))?;
            let style = TextStyle::new(EDGE_LABEL_SIZE).align(Align::Center).baseline(Baseline::Middle);
            let (mx, my) = {
                let (e1, e2) = (ends.clone(), ends.clone());
                (
                    Anim::func(move |cx: &Ctx| {
                        let (a, b) = e1(cx.t);
                        (a.x + b.x) / 2.0
                    }),
                    Anim::func(move |cx: &Ctx| {
                        let (a, b) = e2(cx.t);
                        (a.y + b.y) / 2.0
                    }),
                )
            };
            let font = self.font.clone();
            let bg = {
                let txt = txt.clone();
                Anim::func(move |cx: &Ctx| {
                    let b = font.measure(&txt.sample(cx), &style).inflate(3.0);
                    Path::rect(Rect::new(b.x, -EDGE_LABEL_SIZE * 0.7, b.w, EDGE_LABEL_SIZE * 1.4))
                })
            };
            let group = Node::group(format!("{id}#label"))
                .at(mx, my)
                .child(Node::path(format!("{id}#labelbg"), bg).fill(token("bg").with_alpha(0.85)))
                .child(Node::text(format!("{id}#labeltext"), txt, style).fill(token("muted")));
            node.children.push(group);
        }
        Ok(node)
    }
}

fn box_of(w: &Anim<f32>, h: &Anim<f32>) -> Rect {
    match (w, h) {
        (Anim::Const(w), Anim::Const(h)) => Rect::new(-w / 2.0, -h / 2.0, *w, *h),
        _ => Rect::new(-1.0, -1.0, 2.0, 2.0),
    }
}

fn text_style(p: &Props) -> Result<TextStyle, Error> {
    let size = p.fixed("size")?.unwrap_or(LABEL_SIZE);
    if size <= 0.0 {
        return Err(p.e("\"size\" must be greater than 0"));
    }
    let align = match p.string("align")? {
        None | Some("left") => Align::Start,
        Some("center") => Align::Center,
        Some("right") => Align::End,
        Some(a) => return Err(p.e(format!("\"align\" must be left, center or right (got \"{a}\")"))),
    };
    Ok(TextStyle::new(size).align(align).baseline(Baseline::Middle))
}

fn dash(v: &Value) -> Option<Vec<f32>> {
    let a = v.as_array()?;
    let d: Option<Vec<f32>> = a.iter().map(|x| x.as_f64().filter(|x| *x > 0.0 && x.is_finite()).map(|x| x as f32)).collect();
    d.filter(|d| !d.is_empty())
}

fn clip(v: &Value) -> Option<Path> {
    match v {
        Value::String(d) => Path::from_svg(d).ok(),
        Value::Array(a) if a.len() == 4 => {
            let n: Option<Vec<f32>> = a.iter().map(|x| x.as_f64().map(|x| x as f32)).collect();
            n.map(|n| Path::rect(Rect::new(n[0], n[1], n[2], n[3])))
        }
        _ => None,
    }
}

fn spawn(v: &Value) -> Result<easel_gfx::Instances, String> {
    let shape = "\"spawn\" must be like {\"rate\": 4, \"life\": 1.5} (copies per second, seconds each lives; optional \"max\" total)";
    let Value::Object(o) = v else { return Err(shape.into()) };
    for k in o.keys() {
        if !matches!(k.as_str(), "rate" | "life" | "max") {
            return Err(format!("\"spawn\": unknown option \"{k}\"; use rate, life, max"));
        }
    }
    let rate = o.get("rate").and_then(Value::as_f64).filter(|r| *r > 0.0 && r.is_finite()).ok_or(shape)?;
    let life = o.get("life").and_then(Value::as_f64).filter(|l| *l > 0.0 && l.is_finite()).ok_or(shape)?;
    let max = match o.get("max") {
        None => None,
        Some(m) => Some(m.as_u64().filter(|m| *m >= 1).ok_or("\"spawn\": \"max\" must be a whole number >= 1")? as u32),
    };
    if rate * life > MAX_COPIES {
        return Err(format!("\"spawn\" would keep about {} copies alive; the limit is {MAX_COPIES}. Lower rate or life", (rate * life).round()));
    }
    Ok(easel_gfx::Instances::Spawn { rate, lifetime: life, max })
}

/// Shader variables, in evaluation order.
pub const SHADER_VARS: [&str; 11] = ["x", "y", "u", "v", "cx", "cy", "d", "a", "t", "life", "i"];
/// Most `let` names one shader may define.
pub const MAX_SHADER_LETS: usize = 24;

fn shader(p: &Props, bb: Rect) -> Result<easel_gfx::stage::ShaderFn, Error> {
    // `let`: named formulas worked out once per pixel, in order; each may use the ones before.
    let mut names: Vec<String> = SHADER_VARS.iter().map(|s| s.to_string()).collect();
    let mut lets: Vec<Expr> = Vec::new();
    match p.get("let") {
        None => {}
        Some(Value::Object(m)) => {
            if m.len() > MAX_SHADER_LETS {
                return Err(p.e(format!("\"let\" may define at most {MAX_SHADER_LETS} names")));
            }
            for (k, v) in m {
                let ok = k.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if !ok || names.contains(k) {
                    return Err(p.e(format!("\"let\": \"{k}\" must be a new name of letters, digits and _ (not one of {})", SHADER_VARS.join(", "))));
                }
                let src = match v {
                    Value::Number(n) => n.to_string(),
                    Value::String(s) => s.trim_start_matches('=').to_string(),
                    _ => return Err(p.e(format!("\"let\": \"{k}\" must be a formula"))),
                };
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                lets.push(Expr::parse(&src, &refs).map_err(|m| p.e(format!("\"let\": \"{k}\": {m}")))?);
                names.push(k.clone());
            }
        }
        Some(_) => return Err(p.e("\"let\" must be an object of name: formula")),
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let ex = |v: &Value, what: &str| -> Result<Expr, Error> {
        match v {
            Value::Number(n) => Ok(Expr::parse(&n.to_string(), &[]).expect("number parses")),
            Value::String(s) => Expr::parse(s.trim_start_matches('='), &refs).map_err(|m| p.e(format!("\"{what}\": {m}"))),
            _ => Err(p.e(format!("\"{what}\" must hold formulas (strings) or numbers"))),
        }
    };
    let three = |k: &str| -> Result<Option<[Expr; 3]>, Error> {
        match p.get(k) {
            None => Ok(None),
            Some(Value::Array(a)) if a.len() == 3 => Ok(Some([ex(&a[0], k)?, ex(&a[1], k)?, ex(&a[2], k)?])),
            Some(_) => Err(p.e(format!("\"{k}\" must be a list of three formulas"))),
        }
    };
    let alpha = match p.get("alpha") {
        None => None,
        Some(v) => Some(ex(v, "alpha")?),
    };
    enum Mode {
        Rgb([Expr; 3]),
        Hsl([Expr; 3]),
        Palette(Paint, Expr),
    }
    let mode = if let Some(c) = three("rgb")? {
        Mode::Rgb(c)
    } else if let Some(c) = three("hsl")? {
        Mode::Hsl(c)
    } else {
        let stops = p.get("palette").and_then(Value::as_array).filter(|a| !a.is_empty()).ok_or_else(|| p.e("\"palette\" must be a list of colours or [offset, colour] pairs"))?;
        let n = stops.len();
        let mut st = Vec::new();
        for (i, s) in stops.iter().enumerate() {
            let even = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
            let (o, c) = match s {
                Value::String(c) => (even, c.as_str()),
                Value::Array(a) if a.len() == 2 => (a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_str().unwrap_or("")),
                _ => return Err(p.e(format!("\"palette\" stop {i} must be a colour or [offset, colour]"))),
            };
            st.push(stop(o, theme::solid(c).map_err(|m| p.e(format!("\"palette\": {m}")))?));
        }
        let v = p.get("value").ok_or_else(|| p.e("a \"palette\" shader needs \"value\": a formula from 0 to 1"))?;
        Mode::Palette(Paint::Linear { start: Point::ZERO, end: pt(1.0, 0.0), stops: st }, ex(v, "value")?)
    };
    let (w, h) = (bb.w.max(1e-6), bb.h.max(1e-6));
    Ok(Arc::new(move |cx: &Ctx, q: Point| {
        let (x, y) = (q.x - bb.x, q.y - bb.y);
        let (ccx, ccy) = (q.x / (w / 2.0), q.y / (h / 2.0));
        let mut vars = [0.0f64; SHADER_VARS.len() + MAX_SHADER_LETS];
        let base = [
            x as f64,
            y as f64,
            (x / w) as f64,
            (y / h) as f64,
            ccx as f64,
            ccy as f64,
            (ccx as f64).hypot(ccy as f64),
            (ccy as f64).atan2(ccx as f64),
            cx.t,
            cx.life,
            cx.i as f64,
        ];
        vars[..base.len()].copy_from_slice(&base);
        for (k, e) in lets.iter().enumerate() {
            vars[base.len() + k] = e.eval(&vars[..base.len() + k]);
        }
        let vars = &vars[..base.len() + lets.len()];
        let a = alpha.as_ref().map(|e| e.eval(vars) as f32).unwrap_or(1.0);
        if !(a > 0.0) {
            return Color::from_f32(0.0, 0.0, 0.0, 0.0);
        }
        let c = match &mode {
            Mode::Rgb([r, g, b]) => Color::from_f32(r.eval(vars) as f32, g.eval(vars) as f32, b.eval(vars) as f32, 1.0),
            Mode::Hsl([hh, s, l]) => Color::from_hsl(hh.eval(vars) as f32, s.eval(vars) as f32, l.eval(vars) as f32, 1.0),
            Mode::Palette(pal, v) => pal.color_at(v.eval(vars) as f32),
        };
        c.with_alpha(if a.is_finite() { a } else { 0.0 })
    }))
}

/// A rect with square-notched corners (a pixel cut of `n` at each corner), centred.
fn notched_rect(w: f32, h: f32, n: f32) -> Path {
    let n = n.min(w / 2.0).min(h / 2.0);
    let (l, t, r, b) = (-w / 2.0, -h / 2.0, w / 2.0, h / 2.0);
    let pts = [
        (l + n, t), (r - n, t), (r - n, t + n), (r, t + n), (r, b - n), (r - n, b - n), (r - n, b), (l + n, b),
        (l + n, b - n), (l, b - n), (l, t + n), (l + n, t + n),
    ];
    Path::polygon(&pts.iter().map(|(x, y)| pt(*x, *y)).collect::<Vec<_>>())
}

/// `shadow`: true, [dx, dy], [dx, dy, colour] or {x, y, color}: a hard, offset copy.
fn shadow(p: &Props) -> Result<Option<(Point, Color)>, Error> {
    let bad = || p.e("\"shadow\" must be true, [dx, dy], [dx, dy, colour] or {\"x\", \"y\", \"color\"}");
    let def = Color::rgb(0x05, 0x06, 0x0a);
    let col = |v: Option<&Value>| -> Result<Color, Error> {
        match v {
            None => Ok(def),
            Some(Value::String(s)) => theme::solid(s).map_err(|m| p.e(format!("\"shadow\": {m}"))),
            Some(_) => Err(bad()),
        }
    };
    Ok(match p.get("shadow") {
        None | Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some((pt(4.0, 4.0), def)),
        Some(Value::Array(a)) if a.len() == 2 || a.len() == 3 => {
            let (Some(x), Some(y)) = (a[0].as_f64(), a[1].as_f64()) else { return Err(bad()) };
            Some((pt(x as f32, y as f32), col(a.get(2))?))
        }
        Some(Value::Object(o)) => {
            let n = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(4.0) as f32;
            Some((pt(n("x"), n("y")), col(o.get("color"))?))
        }
        Some(_) => return Err(bad()),
    })
}

/// A sprite's rows and pixel size.
fn sprite_rows(p: &Props) -> Result<(Vec<String>, f32), Error> {
    let rows = match p.get("pixels") {
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= 256 => a
            .iter()
            .map(|r| r.as_str().map(str::to_string).filter(|r| r.chars().count() <= 256))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| p.e("\"pixels\" rows must be strings of at most 256 characters"))?,
        _ => return Err(p.e("\"pixels\" must be a list of 1 to 256 strings, one per row, like [\".##.\", \"#..#\"]")),
    };
    let px = p.fixed("px")?.unwrap_or(4.0);
    if !(px > 0.0) {
        return Err(p.e("\"px\" must be a positive size"));
    }
    Ok((rows, px))
}

fn shaft_end(a: Point, b: Point) -> Point {
    let len = a.distance(b);
    if len <= ARROW_LEN {
        return b;
    }
    b - (b - a) * (ARROW_LEN * 0.8 / len)
}

fn arrow_head(a: Point, b: Point) -> Path {
    let len = a.distance(b);
    if len <= ARROW_LEN {
        return Path::empty();
    }
    let u = (b - a) * (1.0 / len);
    let base = b - u * ARROW_LEN;
    let n = pt(-u.y, u.x) * ARROW_HALF;
    Path::polygon(&[b, base + n, base - n])
}

/// Drawn where an image or SVG failed to load: a red box with a cross.
fn placeholder(id: &str, r: Rect) -> Node {
    let bad = token("bad");
    let cross = Path::line(pt(r.x, r.y), pt(r.right(), r.bottom())).append(&Path::line(pt(r.right(), r.y), pt(r.x, r.bottom())));
    Node::group(format!("{id}#missing"))
        .child(Node::path(format!("{id}#missingbox"), Path::rect(r)).stroke(bad, Stroke::new(2.0)))
        .child(Node::path(format!("{id}#missingx"), cross).stroke(bad, Stroke::new(1.5)))
}


#[cfg(test)]
mod camera_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn camera_transforms_edges_and_followers_in_the_same_space() {
        let scene = Scene::from_value(&json!({"nodes":[
            {"id":"cam","type":"group","x":10,"y":15,"scale":2,"children":[
                {"type":"rect","id":"a","x":10,"y":10,"w":20,"h":10},
                {"type":"rect","id":"b","x":60,"y":10,"w":20,"h":10},
                {"type":"circle","id":"dot","x":0,"y":0,"r":2,
                 "follow":{"path":"edge:a->b","progress":0.0}}
            ]}],"edges":[{"from":"a","to":"b","arrow":false}]}), 0.0).unwrap();
        let stage = compile(&scene, &mut AssetCache::new(NoAssets)).unwrap().stage;
        let Shape::Path(edge) = &stage.nodes[1].shape else { panic!("expected edge") };
        let cx = Ctx::default();
        let start = edge.sample(&cx).point_at(0.0).0;
        let end = edge.sample(&cx).point_at(1.0).0;
        assert_eq!(start, pt(70.0 + EDGE_GAP, 45.0));
        assert_eq!(end, pt(130.0 - EDGE_GAP, 45.0));
        let camera = &stage.nodes[0];
        let dot = &camera.children[2];
        let local = dot.local_transform(&cx).apply(Point::ZERO);
        assert_eq!(camera.local_transform(&cx).apply(local), start);
    }
}
