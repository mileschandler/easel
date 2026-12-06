//! Vector paths: build, parse from SVG, measure, walk, trim and morph.

use std::fmt::Write as _;

use crate::geom::{pt, Point, Rect, Transform};

/// One drawing command of a [`Path`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Segment {
    /// Start a new contour.
    MoveTo(Point),
    /// Straight line.
    LineTo(Point),
    /// Quadratic curve: control point, end.
    QuadTo(Point, Point),
    /// Cubic curve: two control points, end.
    CubicTo(Point, Point, Point),
    /// Close the contour back to its start.
    Close,
}

/// An immutable vector path, possibly empty. Cheap to clone relative to drawing it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub(crate) inner: Option<tiny_skia::Path>,
}

/// Builds a [`Path`] command by command.
#[derive(Default)]
pub struct PathBuilder(tiny_skia::PathBuilder);

impl PathBuilder {
    /// An empty builder.
    pub fn new() -> PathBuilder {
        PathBuilder(tiny_skia::PathBuilder::new())
    }
    /// Start a contour at `p`.
    pub fn move_to(&mut self, p: Point) -> &mut Self {
        self.0.move_to(p.x, p.y);
        self
    }
    /// Line to `p`.
    pub fn line_to(&mut self, p: Point) -> &mut Self {
        self.0.line_to(p.x, p.y);
        self
    }
    /// Quadratic curve via control `c` to `p`.
    pub fn quad_to(&mut self, c: Point, p: Point) -> &mut Self {
        self.0.quad_to(c.x, c.y, p.x, p.y);
        self
    }
    /// Cubic curve via controls `c1`, `c2` to `p`.
    pub fn cubic_to(&mut self, c1: Point, c2: Point, p: Point) -> &mut Self {
        self.0.cubic_to(c1.x, c1.y, c2.x, c2.y, p.x, p.y);
        self
    }
    /// Close the current contour.
    pub fn close(&mut self) -> &mut Self {
        self.0.close();
        self
    }
    /// Append one segment.
    pub fn push(&mut self, s: Segment) -> &mut Self {
        match s {
            Segment::MoveTo(p) => self.move_to(p),
            Segment::LineTo(p) => self.line_to(p),
            Segment::QuadTo(c, p) => self.quad_to(c, p),
            Segment::CubicTo(a, b, p) => self.cubic_to(a, b, p),
            Segment::Close => self.close(),
        }
    }
    /// Append every segment of `path`.
    pub fn push_path(&mut self, path: &Path) -> &mut Self {
        for s in path.segments() {
            self.push(s);
        }
        self
    }
    /// Finish. Returns an empty path if nothing drawable was added.
    pub fn finish(self) -> Path {
        Path { inner: self.0.finish() }
    }
}

/// Bezier constant for quarter circles.
const KAPPA: f32 = 0.552_284_8;

impl Path {
    /// A path with nothing in it.
    pub fn empty() -> Path {
        Path { inner: None }
    }

    /// A new [`PathBuilder`].
    pub fn builder() -> PathBuilder {
        PathBuilder::new()
    }

    /// Build from segments.
    pub fn from_segments(segs: impl IntoIterator<Item = Segment>) -> Path {
        let mut b = PathBuilder::new();
        for s in segs {
            b.push(s);
        }
        b.finish()
    }

    /// Parse SVG path data (`M 0 0 L 10 10 A ...`). Arcs become cubic curves.
    pub fn from_svg(d: &str) -> Result<Path, String> {
        use svgtypes::SimplePathSegment as S;
        let mut b = PathBuilder::new();
        for seg in svgtypes::SimplifyingPathParser::from(d) {
            let f = |v: f64| v as f32;
            match seg.map_err(|e| format!("bad path data \"{}\": {e}", short(d)))? {
                S::MoveTo { x, y } => b.move_to(pt(f(x), f(y))),
                S::LineTo { x, y } => b.line_to(pt(f(x), f(y))),
                S::CurveTo { x1, y1, x2, y2, x, y } => b.cubic_to(pt(f(x1), f(y1)), pt(f(x2), f(y2)), pt(f(x), f(y))),
                S::Quadratic { x1, y1, x, y } => b.quad_to(pt(f(x1), f(y1)), pt(f(x), f(y))),
                S::ClosePath => b.close(),
            };
        }
        let p = b.finish();
        if p.is_empty() {
            return Err(format!("bad path data \"{}\": draws nothing", short(d)));
        }
        Ok(p)
    }

    /// A rectangle.
    pub fn rect(r: Rect) -> Path {
        Path::polygon(&[pt(r.x, r.y), pt(r.right(), r.y), pt(r.right(), r.bottom()), pt(r.x, r.bottom())])
    }

    /// A rectangle with rounded corners of radius `radius` (limited to half the short side).
    pub fn rounded_rect(r: Rect, radius: f32) -> Path {
        let rad = radius.min(r.w.abs() / 2.0).min(r.h.abs() / 2.0).max(0.0);
        if rad <= 0.0 {
            return Path::rect(r);
        }
        let k = rad * (1.0 - KAPPA);
        let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
        let mut b = PathBuilder::new();
        b.move_to(pt(x0 + rad, y0))
            .line_to(pt(x1 - rad, y0))
            .cubic_to(pt(x1 - k, y0), pt(x1, y0 + k), pt(x1, y0 + rad))
            .line_to(pt(x1, y1 - rad))
            .cubic_to(pt(x1, y1 - k), pt(x1 - k, y1), pt(x1 - rad, y1))
            .line_to(pt(x0 + rad, y1))
            .cubic_to(pt(x0 + k, y1), pt(x0, y1 - k), pt(x0, y1 - rad))
            .line_to(pt(x0, y0 + rad))
            .cubic_to(pt(x0, y0 + k), pt(x0 + k, y0), pt(x0 + rad, y0))
            .close();
        b.finish()
    }

    /// A circle, starting at its rightmost point and going clockwise.
    pub fn circle(c: Point, r: f32) -> Path {
        Path::ellipse(c, r, r)
    }

    /// An ellipse with radii `rx`, `ry`.
    pub fn ellipse(c: Point, rx: f32, ry: f32) -> Path {
        let mut b = PathBuilder::new();
        push_arc(&mut b, c, rx, ry, 0.0, 360.0, true);
        b.close();
        b.finish()
    }

    /// An open circular arc from `start_deg` sweeping `sweep_deg` (negative sweeps go
    /// anticlockwise). Handy for progress rings and gauges.
    pub fn arc(c: Point, r: f32, start_deg: f32, sweep_deg: f32) -> Path {
        let mut b = PathBuilder::new();
        push_arc(&mut b, c, r, r, start_deg, sweep_deg, true);
        b.finish()
    }

    /// A pie slice: centre, arc, back to centre.
    pub fn sector(c: Point, r: f32, start_deg: f32, sweep_deg: f32) -> Path {
        let mut b = PathBuilder::new();
        b.move_to(c);
        push_arc(&mut b, c, r, r, start_deg, sweep_deg, false);
        b.close();
        b.finish()
    }

    /// A straight line.
    pub fn line(a: Point, b: Point) -> Path {
        Path::polyline(&[a, b])
    }

    /// An open polyline through `pts`.
    pub fn polyline(pts: &[Point]) -> Path {
        let mut b = PathBuilder::new();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                b.move_to(*p);
            } else {
                b.line_to(*p);
            }
        }
        b.finish()
    }

    /// A closed polygon through `pts`.
    pub fn polygon(pts: &[Point]) -> Path {
        let mut b = PathBuilder::new();
        b.push_path(&Path::polyline(pts));
        if pts.len() > 1 {
            b.close();
        }
        b.finish()
    }

    /// A regular polygon with `n` corners on a circle of radius `r`, the first at the top.
    pub fn regular_polygon(c: Point, r: f32, n: u32) -> Path {
        let n = n.max(3);
        let pts: Vec<Point> = (0..n).map(|i| c + Point::polar(r, -90.0 + 360.0 * i as f32 / n as f32)).collect();
        Path::polygon(&pts)
    }

    /// A star with `n` points alternating between radii `outer` and `inner`, first point up.
    pub fn star(c: Point, outer: f32, inner: f32, n: u32) -> Path {
        let n = n.max(2);
        let pts: Vec<Point> = (0..2 * n)
            .map(|i| c + Point::polar(if i % 2 == 0 { outer } else { inner }, -90.0 + 180.0 * i as f32 / n as f32))
            .collect();
        Path::polygon(&pts)
    }

    /// Whether the path draws nothing.
    pub fn is_empty(&self) -> bool {
        self.inner.is_none()
    }

    /// The commands of this path.
    pub fn segments(&self) -> impl Iterator<Item = Segment> + '_ {
        let p = |q: tiny_skia::Point| pt(q.x, q.y);
        self.inner.iter().flat_map(|i| i.segments()).map(move |s| match s {
            tiny_skia::PathSegment::MoveTo(a) => Segment::MoveTo(p(a)),
            tiny_skia::PathSegment::LineTo(a) => Segment::LineTo(p(a)),
            tiny_skia::PathSegment::QuadTo(a, b) => Segment::QuadTo(p(a), p(b)),
            tiny_skia::PathSegment::CubicTo(a, b, c) => Segment::CubicTo(p(a), p(b), p(c)),
            tiny_skia::PathSegment::Close => Segment::Close,
        })
    }

    /// The bounding box of all points, control points included.
    pub fn bounds(&self) -> Option<Rect> {
        self.inner.as_ref().map(|p| {
            let b = p.bounds();
            Rect::new(b.x(), b.y(), b.width(), b.height())
        })
    }

    /// This path moved by `t`.
    pub fn transform(&self, t: Transform) -> Path {
        Path { inner: self.inner.clone().and_then(|p| p.transform(t.0)) }
    }

    /// This path followed by `other`.
    pub fn append(&self, other: &Path) -> Path {
        let mut b = PathBuilder::new();
        b.push_path(self).push_path(other);
        b.finish()
    }

    /// Total length of every contour.
    pub fn length(&self) -> f32 {
        Walk::new(self).total
    }

    /// The point `frac` (0..=1) of the way along by length, and the direction of travel
    /// there in degrees.
    pub fn point_at(&self, frac: f32) -> (Point, f32) {
        Walk::new(self).at(frac.clamp(0.0, 1.0))
    }

    /// The part of the path between `start` and `end`, as fractions of its length: the
    /// "draw-on" effect. If `end < start` the result wraps round, `start..1` then `0..end`,
    /// so a moving window can loop (pass fractions modulo 1).
    pub fn trim(&self, start: f32, end: f32) -> Path {
        let (s, e) = (start.clamp(0.0, 1.0), end.clamp(0.0, 1.0));
        if s <= 0.0 && e >= 1.0 {
            return self.clone();
        }
        let w = Walk::new(self);
        let mut b = PathBuilder::new();
        if e >= s {
            w.trim_into(&mut b, s, e);
        } else {
            w.trim_into(&mut b, s, 1.0);
            w.trim_into(&mut b, 0.0, e);
        }
        b.finish()
    }

    /// Morph towards `other` by `t`. Paths with the same commands blend point by point,
    /// exactly. Otherwise each contour is resampled to evenly spaced points (aligned to
    /// minimise travel) and those blend; if the two have different numbers of contours the
    /// result switches at the half-way mark.
    pub fn lerp(&self, other: &Path, t: f32) -> Path {
        if t <= 0.0 {
            return self.clone();
        }
        if t >= 1.0 {
            return other.clone();
        }
        let (a, b) = (self.segments().collect::<Vec<_>>(), other.segments().collect::<Vec<_>>());
        if a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| std::mem::discriminant(x) == std::mem::discriminant(y)) {
            let l = |p: Point, q: Point| p.lerp(q, t);
            return Path::from_segments(a.iter().zip(&b).map(|(x, y)| match (*x, *y) {
                (Segment::MoveTo(p), Segment::MoveTo(q)) => Segment::MoveTo(l(p, q)),
                (Segment::LineTo(p), Segment::LineTo(q)) => Segment::LineTo(l(p, q)),
                (Segment::QuadTo(p, p2), Segment::QuadTo(q, q2)) => Segment::QuadTo(l(p, q), l(p2, q2)),
                (Segment::CubicTo(p, p2, p3), Segment::CubicTo(q, q2, q3)) => {
                    Segment::CubicTo(l(p, q), l(p2, q2), l(p3, q3))
                }
                _ => Segment::Close,
            }));
        }
        let (ca, cb) = (Walk::new(self).contours, Walk::new(other).contours);
        if ca.len() != cb.len() || ca.is_empty() {
            return if t < 0.5 { self.clone() } else { other.clone() };
        }
        let mut out = PathBuilder::new();
        for (x, y) in ca.iter().zip(&cb) {
            let closed = x.closed && y.closed;
            let pa = x.resample(MORPH_POINTS, closed);
            let mut pb = y.resample(MORPH_POINTS, closed);
            if closed {
                let best = (0..MORPH_POINTS)
                    .min_by(|&i, &j| {
                        let cost = |k: usize| -> f32 { (0..MORPH_POINTS).map(|n| pa[n].distance(pb[(n + k) % MORPH_POINTS])).sum() };
                        cost(i).total_cmp(&cost(j))
                    })
                    .unwrap_or(0);
                pb.rotate_left(best);
            }
            for (n, (p, q)) in pa.iter().zip(&pb).enumerate() {
                if n == 0 {
                    out.move_to(p.lerp(*q, t));
                } else {
                    out.line_to(p.lerp(*q, t));
                }
            }
            if closed {
                out.close();
            }
        }
        out.finish()
    }

    /// SVG path data for this path.
    pub fn to_svg(&self) -> String {
        let mut s = String::new();
        let mut w = |c: &str, ps: &[Point]| {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(c);
            for p in ps {
                let _ = write!(s, " {} {}", fmt_num(p.x), fmt_num(p.y));
            }
        };
        for seg in self.segments() {
            match seg {
                Segment::MoveTo(p) => w("M", &[p]),
                Segment::LineTo(p) => w("L", &[p]),
                Segment::QuadTo(a, b) => w("Q", &[a, b]),
                Segment::CubicTo(a, b, c) => w("C", &[a, b, c]),
                Segment::Close => w("Z", &[]),
            }
        }
        s
    }
}

const MORPH_POINTS: usize = 128;

fn fmt_num(v: f32) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

fn short(s: &str) -> String {
    if s.chars().count() > 40 {
        format!("{}…", s.chars().take(40).collect::<String>())
    } else {
        s.to_string()
    }
}

/// Elliptical arc as cubic pieces of at most 90 degrees. `move_first` starts a contour.
fn push_arc(b: &mut PathBuilder, c: Point, rx: f32, ry: f32, start: f32, sweep: f32, move_first: bool) {
    let sweep = sweep.clamp(-360.0, 360.0);
    let n = ((sweep.abs() / 90.0).ceil() as usize).max(1);
    let step = (sweep / n as f32).to_radians();
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |a: f32| pt(c.x + rx * a.cos(), c.y + ry * a.sin());
    let d = |a: f32| pt(-rx * a.sin(), ry * a.cos());
    let mut a = start.to_radians();
    if move_first {
        b.move_to(at(a));
    } else {
        b.line_to(at(a));
    }
    for _ in 0..n {
        let a2 = a + step;
        b.cubic_to(at(a) + d(a) * k, at(a2) - d(a2) * k, at(a2));
        a = a2;
    }
}

// ------------------------------------------------------------------ measuring

#[derive(Copy, Clone, Debug)]
enum Seg {
    Line(Point, Point),
    Quad(Point, Point, Point),
    Cubic(Point, Point, Point, Point),
}

impl Seg {
    fn eval(&self, t: f32) -> Point {
        let u = 1.0 - t;
        match *self {
            Seg::Line(a, b) => a.lerp(b, t),
            Seg::Quad(a, c, b) => a * (u * u) + c * (2.0 * u * t) + b * (t * t),
            Seg::Cubic(a, c1, c2, b) => a * (u * u * u) + c1 * (3.0 * u * u * t) + c2 * (3.0 * u * t * t) + b * (t * t * t),
        }
    }

    fn tangent(&self, t: f32) -> Point {
        let u = 1.0 - t;
        let d = match *self {
            Seg::Line(a, b) => b - a,
            Seg::Quad(a, c, b) => (c - a) * (2.0 * u) + (b - c) * (2.0 * t),
            Seg::Cubic(a, c1, c2, b) => (c1 - a) * (3.0 * u * u) + (c2 - c1) * (6.0 * u * t) + (b - c2) * (3.0 * t * t),
        };
        if d.length() < 1e-6 {
            // degenerate handle: fall back to the chord
            let (a, b) = (self.eval(0.0), self.eval(1.0));
            return b - a;
        }
        d
    }

    /// The piece between parameters `t0` and `t1`.
    fn split(&self, t0: f32, t1: f32) -> Seg {
        match *self {
            Seg::Line(..) => Seg::Line(self.eval(t0), self.eval(t1)),
            Seg::Quad(..) => {
                let (a, b) = (self.eval(t0), self.eval(t1));
                let c = a + self.tangent(t0) * ((t1 - t0) / 2.0);
                Seg::Quad(a, c, b)
            }
            Seg::Cubic(..) => {
                let (a, b) = (self.eval(t0), self.eval(t1));
                let h = (t1 - t0) / 3.0;
                Seg::Cubic(a, a + self.tangent(t0) * h, b - self.tangent(t1) * h, b)
            }
        }
    }

    fn push(&self, b: &mut PathBuilder) {
        match *self {
            Seg::Line(_, p) => b.line_to(p),
            Seg::Quad(_, c, p) => b.quad_to(c, p),
            Seg::Cubic(_, c1, c2, p) => b.cubic_to(c1, c2, p),
        };
    }
}

const SAMPLES: usize = 16;

/// A segment with an arc-length table: `cum[i]` is the length up to parameter i/SAMPLES.
#[derive(Clone, Debug)]
struct Measured {
    seg: Seg,
    cum: [f32; SAMPLES + 1],
}

impl Measured {
    fn new(seg: Seg) -> Measured {
        let mut cum = [0.0; SAMPLES + 1];
        let steps = if matches!(seg, Seg::Line(..)) { 1 } else { SAMPLES };
        let mut prev = seg.eval(0.0);
        for i in 1..=SAMPLES {
            if steps == 1 {
                cum[i] = seg.eval(0.0).distance(seg.eval(1.0)) * i as f32 / SAMPLES as f32;
                continue;
            }
            let p = seg.eval(i as f32 / SAMPLES as f32);
            cum[i] = cum[i - 1] + prev.distance(p);
            prev = p;
        }
        Measured { seg, cum }
    }

    fn len(&self) -> f32 {
        self.cum[SAMPLES]
    }

    /// Parameter at distance `d` along this segment.
    fn param(&self, d: f32) -> f32 {
        if self.len() <= 0.0 {
            return 0.0;
        }
        let d = d.clamp(0.0, self.len());
        let i = self.cum.partition_point(|&c| c < d).clamp(1, SAMPLES);
        let span = self.cum[i] - self.cum[i - 1];
        let f = if span > 0.0 { (d - self.cum[i - 1]) / span } else { 0.0 };
        (i as f32 - 1.0 + f) / SAMPLES as f32
    }
}

#[derive(Clone, Debug)]
struct Contour {
    segs: Vec<Measured>,
    start: Point,
    closed: bool,
    len: f32,
}

impl Contour {
    /// Point at distance `d` and its tangent.
    fn at(&self, d: f32) -> (Point, Point) {
        let mut acc = 0.0;
        for (n, m) in self.segs.iter().enumerate() {
            if d <= acc + m.len() || n + 1 == self.segs.len() {
                let t = m.param(d - acc);
                return (m.seg.eval(t), m.seg.tangent(t));
            }
            acc += m.len();
        }
        (self.start, pt(1.0, 0.0))
    }

    /// `n` evenly spaced points; for closed contours the last point is not repeated.
    fn resample(&self, n: usize, closed: bool) -> Vec<Point> {
        let div = if closed { n } else { n - 1 } as f32;
        (0..n).map(|i| self.at(self.len * i as f32 / div).0).collect()
    }
}

struct Walk {
    contours: Vec<Contour>,
    total: f32,
}

impl Walk {
    fn new(p: &Path) -> Walk {
        let mut contours: Vec<Contour> = Vec::new();
        let mut cur = Point::ZERO;
        let mut open: Option<Contour> = None;
        let finish = |c: Option<Contour>, contours: &mut Vec<Contour>| {
            if let Some(mut c) = c {
                c.len = c.segs.iter().map(Measured::len).sum();
                if !c.segs.is_empty() {
                    contours.push(c);
                }
            }
        };
        for s in p.segments() {
            match s {
                Segment::MoveTo(q) => {
                    finish(open.take(), &mut contours);
                    open = Some(Contour { segs: Vec::new(), start: q, closed: false, len: 0.0 });
                    cur = q;
                }
                Segment::Close => {
                    if let Some(c) = open.as_mut() {
                        if cur.distance(c.start) > 1e-6 {
                            c.segs.push(Measured::new(Seg::Line(cur, c.start)));
                        }
                        c.closed = true;
                        cur = c.start;
                    }
                    let start = cur;
                    finish(open.take(), &mut contours);
                    // tiny-skia allows drawing after close without a move: continue from start
                    open = Some(Contour { segs: Vec::new(), start, closed: false, len: 0.0 });
                }
                other => {
                    let c = open.get_or_insert_with(|| Contour { segs: Vec::new(), start: cur, closed: false, len: 0.0 });
                    let seg = match other {
                        Segment::LineTo(q) => Seg::Line(cur, q),
                        Segment::QuadTo(a, q) => Seg::Quad(cur, a, q),
                        Segment::CubicTo(a, b, q) => Seg::Cubic(cur, a, b, q),
                        _ => unreachable!(),
                    };
                    c.segs.push(Measured::new(seg));
                    cur = seg.eval(1.0);
                }
            }
        }
        finish(open.take(), &mut contours);
        let total = contours.iter().map(|c| c.len).sum();
        Walk { contours, total }
    }

    fn at(&self, frac: f32) -> (Point, f32) {
        let mut d = frac * self.total;
        for (n, c) in self.contours.iter().enumerate() {
            if d <= c.len || n + 1 == self.contours.len() {
                let (p, tan) = c.at(d);
                return (p, tan.angle());
            }
            d -= c.len;
        }
        (Point::ZERO, 0.0)
    }

    fn trim_into(&self, b: &mut PathBuilder, s: f32, e: f32) {
        let (d0, d1) = (s * self.total, e * self.total);
        if d1 <= d0 {
            return;
        }
        let mut base = 0.0;
        for c in &self.contours {
            let (c0, c1) = (base, base + c.len);
            base = c1;
            if d1 <= c0 || d0 >= c1 {
                continue;
            }
            if d0 <= c0 && d1 >= c1 && c.closed {
                // the whole closed contour: keep it closed
                b.move_to(c.start);
                for m in &c.segs {
                    m.seg.push(b);
                }
                b.close();
                continue;
            }
            let mut started = false;
            let mut acc = c0;
            for m in &c.segs {
                let (s0, s1) = (acc, acc + m.len());
                acc = s1;
                if s1 < d0 || s0 > d1 || m.len() <= 0.0 {
                    continue;
                }
                let t0 = m.param(d0 - s0);
                let t1 = m.param(d1 - s0);
                let piece = m.seg.split(t0, t1);
                if !started {
                    b.move_to(piece_start(&piece));
                    started = true;
                }
                piece.push(b);
            }
        }
    }
}

fn piece_start(s: &Seg) -> Point {
    match *s {
        Seg::Line(a, _) | Seg::Quad(a, _, _) | Seg::Cubic(a, _, _, _) => a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn measures_lines_and_curves() {
        let p = Path::from_svg("M0 0 L100 0 L100 100").unwrap();
        assert_eq!(p.length(), 200.0);
        let (q, ang) = p.point_at(0.75);
        assert!(q.distance(pt(100.0, 50.0)) < 1e-3 && (ang - 90.0).abs() < 1e-3);
        let c = Path::circle(pt(0.0, 0.0), 100.0);
        assert!((c.length() - 2.0 * PI * 100.0).abs() < 1.0, "{}", c.length());
        let semi = Path::from_svg("M -100 0 A 100 100 0 0 1 100 0").unwrap();
        let (top, _) = semi.point_at(0.5);
        assert!(top.distance(pt(0.0, -100.0)) < 1.0, "{top:?}");
    }

    #[test]
    fn trims_by_length_and_wraps() {
        let p = Path::from_svg("M0 0 L100 0 L100 100").unwrap();
        assert!((p.trim(0.25, 0.75).length() - 100.0).abs() < 1e-3);
        assert_eq!(p.trim(0.25, 0.75).to_svg(), "M 50 0 L 100 0 L 100 50");
        assert!((p.trim(0.9, 0.1).length() - 40.0).abs() < 1e-3);
        assert!(p.trim(0.5, 0.5).is_empty());
        let c = Path::circle(pt(0.0, 0.0), 50.0);
        let half = c.trim(0.0, 0.5);
        assert!((half.length() - PI * 50.0).abs() < 0.5, "{}", half.length());
    }

    #[test]
    fn morphs() {
        let a = Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        let b = Path::rect(Rect::new(10.0, 10.0, 10.0, 10.0));
        assert_eq!(a.lerp(&b, 0.5).bounds(), Some(Rect::new(5.0, 5.0, 10.0, 10.0)));
        // different structure: circle to square, still one closed contour between them
        let c = Path::circle(pt(50.0, 50.0), 50.0);
        let s = Path::rect(Rect::new(0.0, 0.0, 100.0, 100.0));
        let m = c.lerp(&s, 0.5);
        let len = m.length();
        assert!(len > c.length() && len < s.length(), "{len}");
        assert_eq!(c.lerp(&s, 0.0), c);
    }

    #[test]
    fn shapes_and_svg() {
        assert_eq!(Path::polygon(&[pt(0.0, 0.0), pt(1.5, 0.0), pt(0.0, 2.0)]).to_svg(), "M 0 0 L 1.5 0 L 0 2 Z");
        assert!((Path::arc(pt(0.0, 0.0), 10.0, 0.0, 90.0).length() - PI * 5.0).abs() < 0.05);
        let r = Path::rounded_rect(Rect::new(0.0, 0.0, 100.0, 40.0), 10.0);
        assert_eq!(r.bounds(), Some(Rect::new(0.0, 0.0, 100.0, 40.0)));
        assert!(Path::from_svg("M 0 0 L").is_err() || Path::from_svg("nonsense").is_err());
        let star = Path::star(pt(0.0, 0.0), 10.0, 5.0, 5);
        assert_eq!(star.segments().count(), 11);
    }
}
