//! Points, rectangles and affine transforms. Y grows downwards, angles are in degrees,
//! clockwise on screen.

use std::ops::{Add, Mul, Neg, Sub};

/// A point or vector.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct Point {
    /// Horizontal position.
    pub x: f32,
    /// Vertical position, growing downwards.
    pub y: f32,
}

/// Shorthand for [`Point::new`].
pub const fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Point {
    /// The origin.
    pub const ZERO: Point = pt(0.0, 0.0);

    /// A point.
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    /// Distance from the origin.
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// Distance to another point.
    pub fn distance(self, o: Point) -> f32 {
        (o - self).length()
    }

    /// Linear interpolation towards `o`.
    pub fn lerp(self, o: Point, t: f32) -> Point {
        self + (o - self) * t
    }

    /// Direction of this vector in degrees (0 = +x, 90 = +y).
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x).to_degrees()
    }

    /// A point `r` away from the origin at `deg` degrees.
    pub fn polar(r: f32, deg: f32) -> Point {
        let a = deg.to_radians();
        pt(r * a.cos(), r * a.sin())
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        pt(self.x + o.x, self.y + o.y)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        pt(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f32> for Point {
    type Output = Point;
    fn mul(self, k: f32) -> Point {
        pt(self.x * k, self.y * k)
    }
}

impl Neg for Point {
    type Output = Point;
    fn neg(self) -> Point {
        pt(-self.x, -self.y)
    }
}

impl From<(f32, f32)> for Point {
    fn from((x, y): (f32, f32)) -> Point {
        pt(x, y)
    }
}

/// An axis-aligned rectangle.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// A rectangle from its top-left corner and size.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// The centre.
    pub fn center(&self) -> Point {
        pt(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Right edge.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    /// Bottom edge.
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    /// Whether `p` lies inside (edges included).
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x <= self.right() && p.y <= self.bottom()
    }

    /// The smallest rectangle holding both.
    pub fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }

    /// Grow on every side by `d` (shrink if negative).
    pub fn inflate(&self, d: f32) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    pub(crate) fn to_skia(self) -> Option<tiny_skia::Rect> {
        tiny_skia::Rect::from_xywh(self.x, self.y, self.w, self.h)
    }
}

/// A 2D affine transform. Build with constructors and `then_*` calls, which apply after
/// the transform so far: `Transform::scale(2.0, 2.0).then_translate(10.0, 0.0)` scales,
/// then moves.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Transform(pub(crate) tiny_skia::Transform);

impl Default for Transform {
    fn default() -> Self {
        Transform::IDENTITY
    }
}

impl Transform {
    /// No change.
    pub const IDENTITY: Transform = Transform(tiny_skia::Transform { sx: 1.0, kx: 0.0, ky: 0.0, sy: 1.0, tx: 0.0, ty: 0.0 });

    /// From matrix entries: x' = sx*x + kx*y + tx, y' = ky*x + sy*y + ty.
    pub fn from_row(sx: f32, ky: f32, kx: f32, sy: f32, tx: f32, ty: f32) -> Transform {
        Transform(tiny_skia::Transform::from_row(sx, ky, kx, sy, tx, ty))
    }

    /// A move.
    pub fn translate(x: f32, y: f32) -> Transform {
        Transform(tiny_skia::Transform::from_translate(x, y))
    }

    /// A scale about the origin.
    pub fn scale(sx: f32, sy: f32) -> Transform {
        Transform(tiny_skia::Transform::from_scale(sx, sy))
    }

    /// A rotation about the origin, clockwise on screen.
    pub fn rotate(deg: f32) -> Transform {
        Transform(tiny_skia::Transform::from_rotate(deg))
    }

    /// A rotation about `c`.
    pub fn rotate_about(deg: f32, c: Point) -> Transform {
        Transform(tiny_skia::Transform::from_rotate_at(deg, c.x, c.y))
    }

    /// A skew by angles in degrees.
    pub fn skew(x_deg: f32, y_deg: f32) -> Transform {
        Transform(tiny_skia::Transform::from_skew(x_deg.to_radians().tan(), y_deg.to_radians().tan()))
    }

    /// Apply `next` after this transform.
    pub fn then(self, next: Transform) -> Transform {
        Transform(self.0.post_concat(next.0))
    }

    /// Apply `before` first, then this transform (useful for nesting: parent.pre(child)).
    pub fn pre(self, before: Transform) -> Transform {
        Transform(self.0.pre_concat(before.0))
    }

    /// Then move.
    pub fn then_translate(self, x: f32, y: f32) -> Transform {
        self.then(Transform::translate(x, y))
    }

    /// Then scale about the origin.
    pub fn then_scale(self, sx: f32, sy: f32) -> Transform {
        self.then(Transform::scale(sx, sy))
    }

    /// Then rotate about the origin.
    pub fn then_rotate(self, deg: f32) -> Transform {
        self.then(Transform::rotate(deg))
    }

    /// Where `p` lands.
    pub fn apply(&self, p: Point) -> Point {
        let t = &self.0;
        pt(t.sx * p.x + t.kx * p.y + t.tx, t.ky * p.x + t.sy * p.y + t.ty)
    }

    /// The inverse, if the transform is not degenerate.
    pub fn invert(&self) -> Option<Transform> {
        self.0.invert().map(Transform)
    }

    /// The average scale factor (square root of the determinant's magnitude): how much a
    /// length changes, for stroke widths and curve detail.
    pub fn mean_scale(&self) -> f32 {
        let t = &self.0;
        (t.sx * t.sy - t.kx * t.ky).abs().sqrt()
    }

    /// Whether this is the identity.
    pub fn is_identity(&self) -> bool {
        self.0.is_identity()
    }
}

impl From<Transform> for tiny_skia::Transform {
    fn from(t: Transform) -> tiny_skia::Transform {
        t.0
    }
}

impl From<tiny_skia::Transform> for Transform {
    fn from(t: tiny_skia::Transform) -> Transform {
        Transform(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        a.distance(b) < 1e-4
    }

    #[test]
    fn then_applies_in_order() {
        let t = Transform::scale(2.0, 2.0).then_translate(10.0, 0.0);
        assert!(close(t.apply(pt(1.0, 1.0)), pt(12.0, 2.0)));
        let r = Transform::rotate(90.0);
        assert!(close(r.apply(pt(1.0, 0.0)), pt(0.0, 1.0)));
        let parent = Transform::translate(100.0, 0.0);
        assert!(close(parent.pre(Transform::scale(2.0, 2.0)).apply(pt(1.0, 0.0)), pt(102.0, 0.0)));
    }

    #[test]
    fn invert_and_scale() {
        let t = Transform::rotate_about(30.0, pt(5.0, 5.0)).then_scale(3.0, 3.0);
        let p = pt(7.0, -2.0);
        assert!(close(t.invert().unwrap().apply(t.apply(p)), p));
        assert!((t.mean_scale() - 3.0).abs() < 1e-4);
    }
}
