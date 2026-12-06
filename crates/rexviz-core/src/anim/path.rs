//! Polylines with arc-length lookup: positions along edges and SVG paths for `follow` and particles.

use resvg::tiny_skia::{Path, PathSegment, Point};

#[derive(Clone, Debug)]
pub struct Polyline {
    pts: Vec<(f32, f32)>,
    /// Cumulative length at each point.
    cum: Vec<f32>,
}

const CURVE_STEPS: usize = 24;

impl Polyline {
    pub fn line(a: (f32, f32), b: (f32, f32)) -> Polyline {
        Self::from_points(vec![a, b])
    }

    /// Flatten a path (curves sampled) into one polyline. Later subpaths join the first.
    pub fn from_path(p: &Path) -> Polyline {
        let mut pts = Vec::new();
        let mut cur = Point::zero();
        let mut start = Point::zero();
        for seg in p.segments() {
            match seg {
                PathSegment::MoveTo(q) => {
                    cur = q;
                    start = q;
                    pts.push((q.x, q.y));
                }
                PathSegment::LineTo(q) => {
                    cur = q;
                    pts.push((q.x, q.y));
                }
                PathSegment::QuadTo(c, q) => {
                    for i in 1..=CURVE_STEPS {
                        let t = i as f32 / CURVE_STEPS as f32;
                        let u = 1.0 - t;
                        pts.push((u * u * cur.x + 2.0 * u * t * c.x + t * t * q.x, u * u * cur.y + 2.0 * u * t * c.y + t * t * q.y));
                    }
                    cur = q;
                }
                PathSegment::CubicTo(c1, c2, q) => {
                    for i in 1..=CURVE_STEPS {
                        let t = i as f32 / CURVE_STEPS as f32;
                        let u = 1.0 - t;
                        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        pts.push((a * cur.x + b * c1.x + c * c2.x + d * q.x, a * cur.y + b * c1.y + c * c2.y + d * q.y));
                    }
                    cur = q;
                }
                PathSegment::Close => {
                    pts.push((start.x, start.y));
                    cur = start;
                }
            }
        }
        Self::from_points(pts)
    }

    fn from_points(pts: Vec<(f32, f32)>) -> Polyline {
        let mut cum = Vec::with_capacity(pts.len());
        let mut total = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                let q = pts[i - 1];
                total += ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            }
            cum.push(total);
        }
        Polyline { pts, cum }
    }

    pub fn len(&self) -> f32 {
        self.cum.last().copied().unwrap_or(0.0)
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// The point `frac` (0..1) of the way along by length.
    pub fn at(&self, frac: f32) -> (f32, f32) {
        match self.pts.len() {
            0 => (0.0, 0.0),
            1 => self.pts[0],
            _ => {
                let d = frac.clamp(0.0, 1.0) * self.len();
                let i = self.cum.partition_point(|&c| c < d).clamp(1, self.pts.len() - 1);
                let (a, b) = (self.pts[i - 1], self.pts[i]);
                let seg = self.cum[i] - self.cum[i - 1];
                let t = if seg > 0.0 { (d - self.cum[i - 1]) / seg } else { 0.0 };
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::parse_path;

    #[test]
    fn walks_lines_by_length() {
        let p = Polyline::from_path(&parse_path("M0 0 L100 0 L100 100").unwrap());
        assert_eq!(p.len(), 200.0);
        assert_eq!(p.at(0.0), (0.0, 0.0));
        assert_eq!(p.at(0.25), (50.0, 0.0));
        assert_eq!(p.at(0.75), (100.0, 50.0));
        assert_eq!(p.at(1.0), (100.0, 100.0));
    }

    #[test]
    fn curves_are_flattened_close_to_true_length() {
        // a semicircle of radius 100 has length pi * 100
        let p = Polyline::from_path(&parse_path("M -100 0 A 100 100 0 0 1 100 0").unwrap());
        assert!((p.len() - std::f32::consts::PI * 100.0).abs() < 1.0, "{}", p.len());
        let (x, y) = p.at(0.5);
        assert!(x.abs() < 1.0 && (y + 100.0).abs() < 1.0, "({x}, {y})");
    }
}
