//! Boxes, anchor points, node extents and the curves links and travel follow.

use serde_json::{Map, Value};

/// An axis-aligned box in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub type P = (f64, f64);

/// The sides and corners `@id.side` may name.
pub const SIDES: &[&str] = &["center", "top", "bottom", "left", "right", "top-left", "top-right", "bottom-left", "bottom-right"];

impl Rect {
    pub fn center(&self) -> P {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// A named point on the box, or `None` for an unknown side.
    pub fn side(&self, side: &str) -> Option<P> {
        let (l, r, t, b) = (self.x, self.x + self.w, self.y, self.y + self.h);
        let (cx, cy) = self.center();
        Some(match side {
            "center" => (cx, cy),
            "top" => (cx, t),
            "bottom" => (cx, b),
            "left" => (l, cy),
            "right" => (r, cy),
            "top-left" => (l, t),
            "top-right" => (r, t),
            "bottom-left" => (l, b),
            "bottom-right" => (r, b),
            _ => return None,
        })
    }

    pub fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect { x, y, w: (self.x + self.w).max(o.x + o.w) - x, h: (self.y + self.h).max(o.y + o.h) - y }
    }
}

/// A number, or for keyframes the largest number among the key values.
pub fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::Object(o) => o.get("keys")?.as_array()?.iter().filter_map(|k| k.as_array()?.get(1)?.as_f64()).reduce(f64::max),
        _ => None,
    }
}

/// Text width estimate (the engine doesn't load fonts): about 0.56 em per character.
fn text_size(p: &Map<String, Value>) -> (f64, f64) {
    let size = num(p.get("size")).unwrap_or(16.0);
    let s = match p.get("text") {
        // a formula's {holes} show numbers: count each as three characters
        Some(Value::String(s)) if s.starts_with('=') => {
            let mut out = String::new();
            let mut depth = 0;
            for c in s[1..].chars() {
                match c {
                    '{' => {
                        if depth == 0 {
                            out.push_str("000");
                        }
                        depth += 1;
                    }
                    '}' => depth -= 1,
                    _ if depth == 0 => out.push(c),
                    _ => {}
                }
            }
            out
        }
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(o)) => o.get("keys").and_then(Value::as_array).and_then(|k| k.last()).and_then(|k| k.get(1)).and_then(Value::as_str).unwrap_or("").to_string(),
        _ => String::new(),
    };
    let lines: Vec<&str> = s.split('\n').collect();
    let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * size * 0.56;
    (w, size * 1.25 * lines.len() as f64)
}

/// Extent of a node relative to its own (x, y): (min x, min y, max x, max y).
/// `None` when it can't be known without drawing (paths, formula sizes).
pub fn extent(kind: &str, p: &Map<String, Value>) -> Option<(f64, f64, f64, f64)> {
    let n = |k: &str| num(p.get(k));
    match kind {
        "rect" | "image" | "svg" => Some((0.0, 0.0, n("w").unwrap_or(0.0), n("h").unwrap_or(0.0))),
        "circle" | "arc" => n("r").map(|r| (-r, -r, r, r)),
        "ellipse" => Some((-n("rx")?, -n("ry")?, n("rx")?, n("ry")?)),
        "shader" => match n("r") {
            Some(r) => Some((-r, -r, r, r)),
            None => Some((0.0, 0.0, n("w")?, n("h")?)),
        },
        "text" => {
            let (w, h) = text_size(p);
            let x0 = match p.get("align").and_then(Value::as_str) {
                Some("center") => -w / 2.0,
                Some("right") => -w,
                _ => 0.0,
            };
            Some((x0, -h / 2.0, x0 + w, h / 2.0))
        }
        "line" => {
            let (x, y, x2, y2) = (n("x")?, n("y")?, n("x2")?, n("y2")?);
            Some(((x2 - x).min(0.0), (y2 - y).min(0.0), (x2 - x).max(0.0), (y2 - y).max(0.0)))
        }
        "sprite" => {
            let px = n("px").unwrap_or(4.0);
            let rows = p.get("pixels")?.as_array()?;
            let w = rows.iter().filter_map(Value::as_str).map(|r| r.chars().count()).max().unwrap_or(0);
            Some((0.0, 0.0, w as f64 * px, rows.len() as f64 * px))
        }
        "polygon" => {
            let pts = p.get("points")?.as_array()?;
            let xy: Vec<P> = pts.iter().filter_map(|q| Some((q.get(0)?.as_f64()?, q.get(1)?.as_f64()?))).collect();
            bounds(&xy)
        }
        "group" => {
            let kids = p.get("children")?.as_array()?;
            let mut acc: Option<(f64, f64, f64, f64)> = None;
            for c in kids {
                let Some(co) = c.as_object() else { continue };
                let Some(k) = co.get("type").and_then(Value::as_str) else { continue };
                let (cx, cy) = (num(co.get("x")).unwrap_or(0.0), num(co.get("y")).unwrap_or(0.0));
                if let Some((a, b, c2, d)) = extent(k, co) {
                    let e = (a + cx, b + cy, c2 + cx, d + cy);
                    acc = Some(match acc {
                        None => e,
                        Some(o) => (o.0.min(e.0), o.1.min(e.1), o.2.max(e.2), o.3.max(e.3)),
                    });
                }
            }
            acc
        }
        _ => None,
    }
}

fn bounds(pts: &[P]) -> Option<(f64, f64, f64, f64)> {
    let first = pts.first()?;
    Some(pts.iter().fold((first.0, first.1, first.0, first.1), |a, p| (a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1))))
}

/// A cubic curve: start, two controls, end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve(pub [P; 4]);

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

impl Curve {
    /// SVG path data.
    pub fn d(&self) -> String {
        let [a, b, c, e] = self.0;
        format!("M{} {} C{} {} {} {} {} {}", r1(a.0), r1(a.1), r1(b.0), r1(b.1), r1(c.0), r1(c.1), r1(e.0), r1(e.1))
    }

    pub fn reversed(&self) -> Curve {
        let [a, b, c, e] = self.0;
        Curve([e, c, b, a])
    }

    pub fn start(&self) -> P {
        self.0[0]
    }

    /// Length, by sampling.
    pub fn length(&self) -> f64 {
        let mut prev = self.at(0.0);
        let mut len = 0.0;
        for i in 1..=24 {
            let q = self.at(i as f64 / 24.0);
            len += ((q.0 - prev.0).powi(2) + (q.1 - prev.1).powi(2)).sqrt();
            prev = q;
        }
        len
    }

    fn at(&self, t: f64) -> P {
        let [a, b, c, e] = self.0;
        let u = 1.0 - t;
        let f = |p: f64, q: f64, r: f64, s: f64| u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s;
        (f(a.0, b.0, c.0, e.0), f(a.1, b.1, c.1, e.1))
    }

    /// An S-curve from `a` to `e`, leaving and arriving along the axis given.
    pub fn s(a: P, e: P, horizontal: bool) -> Curve {
        if horizontal {
            let mx = (a.0 + e.0) / 2.0;
            Curve([a, (mx, a.1), (mx, e.1), e])
        } else {
            let my = (a.1 + e.1) / 2.0;
            Curve([a, (a.0, my), (e.0, my), e])
        }
    }
}

/// Which sides a connector from `a` to `b` leaves and enters by, and whether it runs
/// horizontally: across the larger gap between the boxes.
pub fn facing(a: &Rect, b: &Rect) -> (&'static str, &'static str, bool) {
    let hgap = (b.x - (a.x + a.w)).max(a.x - (b.x + b.w));
    let vgap = (b.y - (a.y + a.h)).max(a.y - (b.y + b.h));
    let (ac, bc) = (a.center(), b.center());
    if hgap >= vgap {
        if bc.0 >= ac.0 { ("right", "left", true) } else { ("left", "right", true) }
    } else if bc.1 >= ac.1 {
        ("bottom", "top", false)
    } else {
        ("top", "bottom", false)
    }
}

/// A point `f` (0..1) of the way along a box's side.
pub fn port(r: &Rect, side: &str, f: f64) -> P {
    match side {
        "left" => (r.x, r.y + r.h * f),
        "right" => (r.x + r.w, r.y + r.h * f),
        "top" => (r.x + r.w * f, r.y),
        _ => (r.x + r.w * f, r.y + r.h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extents() {
        let p = |v: Value| v.as_object().unwrap().clone();
        assert_eq!(extent("rect", &p(json!({"w": 10, "h": 4}))), Some((0.0, 0.0, 10.0, 4.0)));
        assert_eq!(extent("circle", &p(json!({"r": 3}))), Some((-3.0, -3.0, 3.0, 3.0)));
        let g = p(json!({"children": [{"type": "rect", "x": -9, "y": -4, "w": 18, "h": 14}, {"type": "arc", "y": -4, "r": 6}]}));
        assert_eq!(extent("group", &g), Some((-9.0, -10.0, 9.0, 10.0)));
        assert_eq!(num(Some(&json!({"keys": [[0, 0], [1, 80]]}))), Some(80.0));
    }

    #[test]
    fn routes() {
        let a = Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 };
        let b = Rect { x: 50.0, y: 40.0, w: 10.0, h: 10.0 };
        assert_eq!(facing(&a, &b), ("right", "left", true));
        let c = Curve::s((10.0, 5.0), (50.0, 45.0), true);
        assert_eq!(c.d(), "M10 5 C30 5 30 45 50 45");
        assert_eq!(c.reversed().start(), (50.0, 45.0));
    }
}
