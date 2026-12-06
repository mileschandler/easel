//! Animated values: easing curves, keyframes, and [`Anim`] — a property that is a
//! constant, a keyframe track or any function of time.

use std::fmt;
use std::sync::Arc;

use crate::color::Color;
use crate::geom::Point;
use crate::math;
use crate::paint::Paint;
use crate::path::Path;

/// The moment being drawn, as seen by an animated property.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Ctx {
    /// Stage time in seconds.
    pub t: f64,
    /// Seconds since this node (or this instance) appeared. Keyframes run on this clock.
    pub life: f64,
    /// Instance index (0 for nodes that are not instanced).
    pub i: u32,
    /// Number of instances (1 for nodes that are not instanced).
    pub n: u32,
    /// Seed for [`Ctx::rand`]; the stage seed mixed with the node.
    pub seed: u64,
}

impl Default for Ctx {
    fn default() -> Self {
        Ctx { t: 0.0, life: 0.0, i: 0, n: 1, seed: 0 }
    }
}

impl Ctx {
    /// A context at time `t` (life = t).
    pub fn at(t: f64) -> Ctx {
        Ctx { t, life: t, ..Default::default() }
    }

    /// A random number in 0..1, fixed for this instance and `k`: use different `k`s for
    /// different properties so they vary independently.
    pub fn rand(&self, k: u32) -> f32 {
        math::rand01(self.seed, self.i as u64, k as u64) as f32
    }

    /// A random number in `lo..hi`, fixed for this instance and `k`.
    pub fn rand_range(&self, k: u32, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.rand(k)
    }

    /// `i` as a fraction 0..1 of the instance count (0 when there is one).
    pub fn frac(&self) -> f32 {
        if self.n <= 1 {
            0.0
        } else {
            self.i as f32 / (self.n - 1) as f32
        }
    }
}

/// An easing curve: maps progress 0..1 to eased progress (which may overshoot).
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub enum Ease {
    /// Constant speed.
    #[default]
    Linear,
    /// Stay at the start value, then jump at the end.
    Hold,
    /// Sine ease in.
    InSine,
    /// Sine ease out.
    OutSine,
    /// Sine ease in and out.
    InOutSine,
    /// Quadratic in.
    InQuad,
    /// Quadratic out.
    OutQuad,
    /// Quadratic in-out.
    InOutQuad,
    /// Cubic in.
    InCubic,
    /// Cubic out.
    OutCubic,
    /// Cubic in-out.
    InOutCubic,
    /// Exponential in.
    InExpo,
    /// Exponential out.
    OutExpo,
    /// Exponential in-out.
    InOutExpo,
    /// Pull back, then go.
    InBack,
    /// Overshoot, then settle.
    OutBack,
    /// Both.
    InOutBack,
    /// Springy overshoot.
    OutElastic,
    /// Bounce at the end.
    OutBounce,
    /// A CSS-style cubic Bezier through (0,0), (x1,y1), (x2,y2), (1,1).
    CubicBezier(f32, f32, f32, f32),
    /// `n` equal jumps.
    Steps(u32),
}

impl Ease {
    /// Names accepted by [`Ease::parse`], besides `cubic-bezier(a,b,c,d)` and `steps(n)`.
    pub const NAMES: [&'static str; 23] = [
        "linear", "hold", "ease", "ease-in", "ease-out", "ease-in-out", "in-sine", "out-sine", "in-out-sine", "in-quad",
        "out-quad", "in-out-quad", "in-cubic", "out-cubic", "in-out-cubic", "in-expo", "out-expo", "in-out-expo", "in-back",
        "out-back", "in-out-back", "out-elastic", "out-bounce",
    ];

    /// Parse a name from [`Ease::NAMES`], `cubic-bezier(x1, y1, x2, y2)` or `steps(n)`.
    pub fn parse(s: &str) -> Result<Ease, String> {
        let s = s.trim();
        let args = |inner: &str| -> Option<Vec<f32>> { inner.split(',').map(|a| a.trim().parse::<f32>().ok()).collect() };
        if let Some(inner) = s.strip_prefix("cubic-bezier(").and_then(|r| r.strip_suffix(')')) {
            return match args(inner).as_deref() {
                Some([a, b, c, d]) => Ok(Ease::CubicBezier(a.clamp(0.0, 1.0), *b, c.clamp(0.0, 1.0), *d)),
                _ => Err(format!("\"{s}\": cubic-bezier needs four numbers")),
            };
        }
        if let Some(inner) = s.strip_prefix("steps(").and_then(|r| r.strip_suffix(')')) {
            return match inner.trim().parse::<u32>() {
                Ok(n) if n > 0 => Ok(Ease::Steps(n)),
                _ => Err(format!("\"{s}\": steps needs a whole number above 0")),
            };
        }
        Ok(match s {
            "linear" => Ease::Linear,
            "hold" => Ease::Hold,
            "ease" => Ease::CubicBezier(0.25, 0.1, 0.25, 1.0),
            "ease-in" => Ease::CubicBezier(0.42, 0.0, 1.0, 1.0),
            "ease-out" => Ease::CubicBezier(0.0, 0.0, 0.58, 1.0),
            "ease-in-out" => Ease::CubicBezier(0.42, 0.0, 0.58, 1.0),
            "in-sine" => Ease::InSine,
            "out-sine" => Ease::OutSine,
            "in-out-sine" => Ease::InOutSine,
            "in-quad" => Ease::InQuad,
            "out-quad" => Ease::OutQuad,
            "in-out-quad" => Ease::InOutQuad,
            "in-cubic" => Ease::InCubic,
            "out-cubic" => Ease::OutCubic,
            "in-out-cubic" => Ease::InOutCubic,
            "in-expo" => Ease::InExpo,
            "out-expo" => Ease::OutExpo,
            "in-out-expo" => Ease::InOutExpo,
            "in-back" => Ease::InBack,
            "out-back" => Ease::OutBack,
            "in-out-back" => Ease::InOutBack,
            "out-elastic" => Ease::OutElastic,
            "out-bounce" => Ease::OutBounce,
            _ => {
                return Err(format!(
                    "unknown easing \"{s}\"; use one of {}, cubic-bezier(x1,y1,x2,y2) or steps(n)",
                    Ease::NAMES.join(", ")
                ))
            }
        })
    }

    /// Eased progress for `t` in 0..1.
    pub fn apply(self, t: f32) -> f32 {
        use std::f32::consts::PI;
        let t = t.clamp(0.0, 1.0);
        let out_bounce = |t: f32| {
            let (n, d) = (7.5625, 2.75);
            if t < 1.0 / d {
                n * t * t
            } else if t < 2.0 / d {
                let t = t - 1.5 / d;
                n * t * t + 0.75
            } else if t < 2.5 / d {
                let t = t - 2.25 / d;
                n * t * t + 0.9375
            } else {
                let t = t - 2.625 / d;
                n * t * t + 0.984375
            }
        };
        const C1: f32 = 1.70158;
        const C2: f32 = C1 * 1.525;
        const C3: f32 = C1 + 1.0;
        match self {
            Ease::Linear => t,
            Ease::Hold => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Ease::InSine => 1.0 - (t * PI / 2.0).cos(),
            Ease::OutSine => (t * PI / 2.0).sin(),
            Ease::InOutSine => -((PI * t).cos() - 1.0) / 2.0,
            Ease::InQuad => t * t,
            Ease::OutQuad => 1.0 - (1.0 - t) * (1.0 - t),
            Ease::InOutQuad => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Ease::InCubic => t * t * t,
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::InExpo => {
                if t <= 0.0 {
                    0.0
                } else {
                    2f32.powf(10.0 * t - 10.0)
                }
            }
            Ease::OutExpo => {
                if t >= 1.0 {
                    1.0
                } else {
                    1.0 - 2f32.powf(-10.0 * t)
                }
            }
            Ease::InOutExpo => {
                if t <= 0.0 || t >= 1.0 {
                    t
                } else if t < 0.5 {
                    2f32.powf(20.0 * t - 10.0) / 2.0
                } else {
                    (2.0 - 2f32.powf(-20.0 * t + 10.0)) / 2.0
                }
            }
            Ease::InBack => C3 * t * t * t - C1 * t * t,
            Ease::OutBack => 1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2),
            Ease::InOutBack => {
                if t < 0.5 {
                    (2.0 * t).powi(2) * ((C2 + 1.0) * 2.0 * t - C2) / 2.0
                } else {
                    ((2.0 * t - 2.0).powi(2) * ((C2 + 1.0) * (t * 2.0 - 2.0) + C2) + 2.0) / 2.0
                }
            }
            Ease::OutElastic => {
                if t <= 0.0 || t >= 1.0 {
                    t
                } else {
                    2f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * (2.0 * PI / 3.0)).sin() + 1.0
                }
            }
            Ease::OutBounce => out_bounce(t),
            Ease::CubicBezier(x1, y1, x2, y2) => cubic_bezier(x1, y1, x2, y2, t),
            Ease::Steps(n) => ((t * n as f32).floor() / n as f32).min(1.0),
        }
    }
}

fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let b = |a: f32, c: f32, s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * c + s * s * s;
    let db = |a: f32, c: f32, s: f32| 3.0 * (1.0 - s) * (1.0 - s) * a + 6.0 * (1.0 - s) * s * (c - a) + 3.0 * s * s * (1.0 - c);
    // solve bx(s) = x: Newton, then bisection if it stalls
    let mut s = x;
    for _ in 0..8 {
        let d = db(x1, x2, s);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - (b(x1, x2, s) - x) / d).clamp(0.0, 1.0);
    }
    if (b(x1, x2, s) - x).abs() > 1e-4 {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..30 {
            s = (lo + hi) / 2.0;
            if b(x1, x2, s) < x {
                lo = s;
            } else {
                hi = s;
            }
        }
    }
    b(y1, y2, s)
}

/// Values that can be blended for animation.
pub trait Lerp: Clone {
    /// The value `t` of the way from `self` to `other` (t may overshoot 0..1 with some
    /// easings).
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(&self, o: &f32, t: f32) -> f32 {
        self + (o - self) * t
    }
}

impl Lerp for f64 {
    fn lerp(&self, o: &f64, t: f32) -> f64 {
        self + (o - self) * t as f64
    }
}

impl Lerp for Point {
    fn lerp(&self, o: &Point, t: f32) -> Point {
        Point::lerp(*self, *o, t)
    }
}

impl Lerp for Color {
    fn lerp(&self, o: &Color, t: f32) -> Color {
        Color::lerp(*self, *o, t)
    }
}

impl Lerp for Paint {
    fn lerp(&self, o: &Paint, t: f32) -> Paint {
        Paint::lerp(self, o, t.clamp(0.0, 1.0))
    }
}

impl Lerp for Path {
    fn lerp(&self, o: &Path, t: f32) -> Path {
        Path::lerp(self, o, t)
    }
}

/// Text and other discrete values switch when the next key is reached.
impl Lerp for String {
    fn lerp(&self, o: &String, t: f32) -> String {
        if t >= 1.0 {
            o.clone()
        } else {
            self.clone()
        }
    }
}

impl Lerp for bool {
    fn lerp(&self, o: &bool, t: f32) -> bool {
        if t >= 1.0 {
            *o
        } else {
            *self
        }
    }
}

/// One keyframe.
#[derive(Clone, Debug, PartialEq)]
pub struct Key<T> {
    /// Time in seconds from the start of the track.
    pub at: f64,
    /// Value at that time.
    pub value: T,
    /// Easing used on the way into this key from the previous one.
    pub ease: Ease,
}

/// How many times a keyframe track plays.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Repeat {
    /// Number of plays (may be fractional); `None` repeats forever.
    pub times: Option<f64>,
    /// Play every other cycle backwards (ping-pong).
    pub alternate: bool,
}

impl Default for Repeat {
    fn default() -> Self {
        Repeat { times: Some(1.0), alternate: false }
    }
}

/// A keyframe track. Before the first key it holds the first value; after it ends it
/// holds the final value.
#[derive(Clone, Debug, PartialEq)]
pub struct Keyframes<T> {
    /// Keys in time order.
    pub keys: Vec<Key<T>>,
    /// Seconds to wait before the track starts.
    pub delay: f64,
    /// Looping.
    pub repeat: Repeat,
}

impl<T: Lerp> Keyframes<T> {
    /// A track starting at `value` at time 0.
    pub fn new(value: T) -> Keyframes<T> {
        Keyframes { keys: vec![Key { at: 0.0, value, ease: Ease::Linear }], delay: 0.0, repeat: Repeat::default() }
    }

    /// Add a key at `at` seconds. Keys may be added in any order.
    pub fn key(mut self, at: f64, value: T, ease: Ease) -> Keyframes<T> {
        let i = self.keys.partition_point(|k| k.at <= at);
        self.keys.insert(i, Key { at, value, ease });
        self
    }

    /// Repeat forever.
    pub fn forever(mut self) -> Keyframes<T> {
        self.repeat.times = None;
        self
    }

    /// Play `n` times.
    pub fn times(mut self, n: f64) -> Keyframes<T> {
        self.repeat.times = Some(n.max(0.0));
        self
    }

    /// Ping-pong on alternate plays.
    pub fn alternate(mut self) -> Keyframes<T> {
        self.repeat.alternate = true;
        self
    }

    /// Wait before starting.
    pub fn delay(mut self, s: f64) -> Keyframes<T> {
        self.delay = s;
        self
    }

    /// Length of one play.
    pub fn duration(&self) -> f64 {
        match (self.keys.first(), self.keys.last()) {
            (Some(a), Some(b)) => (b.at - a.at).max(0.0),
            _ => 0.0,
        }
    }

    /// When the track stops changing, if it ever does.
    pub fn end(&self) -> Option<f64> {
        let d = self.duration();
        if d <= 0.0 {
            return Some(self.delay);
        }
        self.repeat.times.map(|n| self.delay + d * n)
    }

    /// The value at time `t` (seconds on the track's clock).
    pub fn sample(&self, t: f64) -> T {
        let first = &self.keys[0];
        let d = self.duration();
        let local = t - self.delay;
        if local <= 0.0 || d <= 0.0 || self.keys.len() == 1 {
            return if d <= 0.0 && local > 0.0 { self.keys[self.keys.len() - 1].value.clone() } else { first.value.clone() };
        }
        let mut cycle = local / d;
        if let Some(n) = self.repeat.times {
            cycle = cycle.min(n);
        }
        let mut k = cycle.floor();
        let mut frac = cycle - k;
        if frac == 0.0 && cycle > 0.0 {
            // exactly at the end of a play: show its end, not the next play's start
            k -= 1.0;
            frac = 1.0;
        }
        if self.repeat.alternate && (k as i64) % 2 == 1 {
            frac = 1.0 - frac;
        }
        let at = first.at + frac * d;
        let i = self.keys.partition_point(|key| key.at < at).clamp(1, self.keys.len() - 1);
        let (a, b) = (&self.keys[i - 1], &self.keys[i]);
        let span = b.at - a.at;
        let u = if span > 0.0 { ((at - a.at) / span) as f32 } else { 1.0 };
        a.value.lerp(&b.value, b.ease.apply(u))
    }
}

/// A property value: constant, keyframed, or computed from the [`Ctx`] each frame.
pub enum Anim<T> {
    /// Never changes.
    Const(T),
    /// A keyframe track on the node's `life` clock.
    Keys(Keyframes<T>),
    /// Any function of the moment: formulas, physics, data, noise.
    Func(Arc<dyn Fn(&Ctx) -> T + Send + Sync>),
}

impl<T: Clone> Clone for Anim<T> {
    fn clone(&self) -> Self {
        match self {
            Anim::Const(v) => Anim::Const(v.clone()),
            Anim::Keys(k) => Anim::Keys(k.clone()),
            Anim::Func(f) => Anim::Func(f.clone()),
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for Anim<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Anim::Const(v) => f.debug_tuple("Const").field(v).finish(),
            Anim::Keys(k) => f.debug_tuple("Keys").field(k).finish(),
            Anim::Func(_) => f.write_str("Func(..)"),
        }
    }
}

impl<T: Default> Default for Anim<T> {
    fn default() -> Self {
        Anim::Const(T::default())
    }
}

impl<T> From<T> for Anim<T> {
    fn from(v: T) -> Anim<T> {
        Anim::Const(v)
    }
}

impl<T> From<Keyframes<T>> for Anim<T> {
    fn from(k: Keyframes<T>) -> Anim<T> {
        Anim::Keys(k)
    }
}

impl From<Color> for Anim<Paint> {
    fn from(c: Color) -> Anim<Paint> {
        Anim::Const(Paint::Solid(c))
    }
}

impl From<&str> for Anim<String> {
    fn from(s: &str) -> Anim<String> {
        Anim::Const(s.to_string())
    }
}

impl From<f64> for Anim<f32> {
    fn from(v: f64) -> Anim<f32> {
        Anim::Const(v as f32)
    }
}

impl<T: Lerp> Anim<T> {
    /// A computed value.
    pub fn func(f: impl Fn(&Ctx) -> T + Send + Sync + 'static) -> Anim<T> {
        Anim::Func(Arc::new(f))
    }

    /// The value at this moment.
    pub fn sample(&self, cx: &Ctx) -> T {
        match self {
            Anim::Const(v) => v.clone(),
            Anim::Keys(k) => k.sample(cx.life),
            Anim::Func(f) => f(cx),
        }
    }

    /// The `life` time after which this value never changes: `Some(0)` for constants,
    /// the end of a finite track, `None` for loops and functions.
    pub fn settles(&self) -> Option<f64> {
        match self {
            Anim::Const(_) => Some(0.0),
            Anim::Keys(k) => k.end(),
            Anim::Func(_) => None,
        }
    }

    /// Whether this is a constant.
    pub fn is_const(&self) -> bool {
        matches!(self, Anim::Const(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn eases() {
        for name in Ease::NAMES {
            let e = Ease::parse(name).unwrap();
            assert!(near(e.apply(0.0), 0.0) && near(e.apply(1.0), 1.0), "{name}");
        }
        assert!(near(Ease::parse("ease-in-out").unwrap().apply(0.5), 0.5));
        assert!(Ease::OutBack.apply(0.7) > 1.0);
        assert_eq!(Ease::parse("steps(4)").unwrap().apply(0.3), 0.25);
        assert!(Ease::parse("wobble").unwrap_err().contains("out-bounce"));
    }

    #[test]
    fn keyframes_loop_and_hold() {
        let k = Keyframes::new(0.0f32).key(1.0, 10.0, Ease::Linear).key(2.0, 0.0, Ease::Linear);
        assert_eq!(k.sample(-1.0), 0.0);
        assert_eq!(k.sample(0.5), 5.0);
        assert_eq!(k.sample(1.5), 5.0);
        assert_eq!(k.sample(99.0), 0.0);
        assert_eq!(k.end(), Some(2.0));
        let l = Keyframes::new(0.0f32).key(1.0, 10.0, Ease::Linear).forever().delay(1.0);
        assert_eq!(l.sample(1.5), 5.0);
        assert_eq!(l.sample(3.25), 2.5);
        assert_eq!(l.end(), None);
        let pp = Keyframes::new(0.0f32).key(1.0, 10.0, Ease::Linear).times(2.0).alternate();
        assert_eq!(pp.sample(1.0), 10.0);
        assert_eq!(pp.sample(1.25), 7.5);
        assert_eq!(pp.sample(5.0), 0.0);
    }

    #[test]
    fn anims_sample_on_life() {
        let a: Anim<f32> = Keyframes::new(0.0).key(1.0, 1.0, Ease::Linear).into();
        let cx = Ctx { t: 10.0, life: 0.5, ..Default::default() };
        assert_eq!(a.sample(&cx), 0.5);
        let f = Anim::func(|c: &Ctx| c.t as f32 * 2.0);
        assert_eq!(f.sample(&cx), 20.0);
        assert_eq!(f.settles(), None);
        let r = Ctx { seed: 9, i: 3, ..Default::default() };
        assert_eq!(r.rand(1), r.rand(1));
        assert_ne!(r.rand(1), r.rand(2));
    }
}
