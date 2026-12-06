//! What fills and strokes are made of: solid colours and gradients, stroke styles and
//! blend modes.

use crate::color::Color;
use crate::geom::Point;

/// A colour position in a gradient.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Stop {
    /// Position along the gradient, 0..=1.
    pub offset: f32,
    /// Colour at that position.
    pub color: Color,
}

/// Shorthand for a [`Stop`].
pub fn stop(offset: f32, color: Color) -> Stop {
    Stop { offset, color }
}

/// A fill or stroke source. Gradient coordinates are in the same local space as the
/// path they paint, so they move, rotate and scale with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    /// A repeating two-colour pattern in local units (checker, stripes, dots, ...): the
    /// old way to show shading. Drawn per pixel, so it stays crisp.
    Pattern {
        /// Which pattern.
        kind: PatternKind,
        /// The background colour.
        back: Color,
        /// The ink colour.
        ink: Color,
        /// Cell size in local units.
        size: f32,
    },
    /// One colour.
    Solid(Color),
    /// A linear gradient from `start` to `end`; colours hold beyond the ends.
    Linear {
        /// Where offset 0 is.
        start: Point,
        /// Where offset 1 is.
        end: Point,
        /// Colour stops in increasing offset order.
        stops: Vec<Stop>,
    },
    /// A radial gradient from `center` (offset 0) out to `radius` (offset 1).
    Radial {
        /// Centre.
        center: Point,
        /// Radius at offset 1.
        radius: f32,
        /// Colour stops in increasing offset order.
        stops: Vec<Stop>,
    },
}

impl Default for Paint {
    fn default() -> Self {
        Paint::Solid(Color::BLACK)
    }
}

impl From<Color> for Paint {
    fn from(c: Color) -> Paint {
        Paint::Solid(c)
    }
}

impl Paint {
    /// A two-colour linear gradient.
    pub fn linear(start: Point, end: Point, from: Color, to: Color) -> Paint {
        Paint::Linear { start, end, stops: vec![stop(0.0, from), stop(1.0, to)] }
    }

    /// A two-colour radial gradient.
    pub fn radial(center: Point, radius: f32, inner: Color, outer: Color) -> Paint {
        Paint::Radial { center, radius, stops: vec![stop(0.0, inner), stop(1.0, outer)] }
    }

    /// Whether nothing would be drawn (fully transparent everywhere).
    pub fn is_invisible(&self) -> bool {
        match self {
            Paint::Solid(c) => c.a == 0,
            Paint::Pattern { back, ink, .. } => back.a == 0 && ink.a == 0,
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => stops.iter().all(|s| s.color.a == 0),
        }
    }

    /// The same paint with every colour's alpha multiplied by `f`.
    pub fn with_alpha(&self, f: f32) -> Paint {
        let fade = |s: &Vec<Stop>| s.iter().map(|s| stop(s.offset, s.color.with_alpha(f))).collect();
        match self {
            Paint::Solid(c) => Paint::Solid(c.with_alpha(f)),
            Paint::Pattern { kind, back, ink, size } => Paint::Pattern { kind: *kind, back: back.with_alpha(f), ink: ink.with_alpha(f), size: *size },
            Paint::Linear { start, end, stops } => Paint::Linear { start: *start, end: *end, stops: fade(stops) },
            Paint::Radial { center, radius, stops } => Paint::Radial { center: *center, radius: *radius, stops: fade(stops) },
        }
    }

    /// The colour at gradient offset `t` (for a solid paint, its colour).
    pub fn color_at(&self, t: f32) -> Color {
        let stops = match self {
            Paint::Solid(c) => return *c,
            Paint::Pattern { back, ink, .. } => return back.lerp(*ink, t.clamp(0.0, 1.0)),
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => stops,
        };
        match stops.len() {
            0 => Color::TRANSPARENT,
            _ if t <= stops[0].offset => stops[0].color,
            n if t >= stops[n - 1].offset => stops[n - 1].color,
            _ => {
                let i = stops.partition_point(|s| s.offset <= t).max(1);
                let (a, b) = (stops[i - 1], stops[i]);
                let span = b.offset - a.offset;
                a.color.lerp(b.color, if span > 0.0 { (t - a.offset) / span } else { 1.0 })
            }
        }
    }

    /// Blend towards `other`. Solid colours and gradients of the same kind with the same
    /// number of stops blend smoothly; a solid blends into a gradient by treating it as a
    /// gradient of one colour. Anything else switches at the half-way mark.
    pub fn lerp(&self, other: &Paint, t: f32) -> Paint {
        let blend_stops = |a: &[Stop], b: &[Stop]| -> Vec<Stop> {
            a.iter().zip(b).map(|(x, y)| stop(x.offset + (y.offset - x.offset) * t, x.color.lerp(y.color, t))).collect()
        };
        let as_stops = |c: Color, like: &[Stop]| -> Vec<Stop> { like.iter().map(|s| stop(s.offset, c)).collect() };
        match (self, other) {
            (Paint::Solid(a), Paint::Solid(b)) => Paint::Solid(a.lerp(*b, t)),
            (Paint::Pattern { kind, back: b0, ink: i0, size: s0 }, Paint::Pattern { kind: k1, back: b1, ink: i1, size: s1 }) if kind == k1 => {
                Paint::Pattern { kind: *kind, back: b0.lerp(*b1, t), ink: i0.lerp(*i1, t), size: s0 + (s1 - s0) * t }
            }
            (Paint::Solid(c), Paint::Linear { start, end, stops }) => {
                Paint::Linear { start: *start, end: *end, stops: blend_stops(&as_stops(*c, stops), stops) }
            }
            (Paint::Linear { start, end, stops }, Paint::Solid(c)) => {
                Paint::Linear { start: *start, end: *end, stops: blend_stops(stops, &as_stops(*c, stops)) }
            }
            (Paint::Solid(c), Paint::Radial { center, radius, stops }) => {
                Paint::Radial { center: *center, radius: *radius, stops: blend_stops(&as_stops(*c, stops), stops) }
            }
            (Paint::Radial { center, radius, stops }, Paint::Solid(c)) => {
                Paint::Radial { center: *center, radius: *radius, stops: blend_stops(stops, &as_stops(*c, stops)) }
            }
            (Paint::Linear { start: s0, end: e0, stops: a }, Paint::Linear { start: s1, end: e1, stops: b }) if a.len() == b.len() => {
                Paint::Linear { start: s0.lerp(*s1, t), end: e0.lerp(*e1, t), stops: blend_stops(a, b) }
            }
            (Paint::Radial { center: c0, radius: r0, stops: a }, Paint::Radial { center: c1, radius: r1, stops: b }) if a.len() == b.len() => {
                Paint::Radial { center: c0.lerp(*c1, t), radius: r0 + (r1 - r0) * t, stops: blend_stops(a, b) }
            }
            _ => {
                if t < 0.5 {
                    self.clone()
                } else {
                    other.clone()
                }
            }
        }
    }

    /// The tiny-skia paint for drawing with local-to-device transform `tf`.
    pub(crate) fn to_skia(&self, blend: Blend, anti_alias: bool) -> Option<tiny_skia::Paint<'static>> {
        let gstops = |s: &[Stop]| -> Vec<tiny_skia::GradientStop> {
            s.iter().map(|s| tiny_skia::GradientStop::new(s.offset.clamp(0.0, 1.0), s.color.to_skia())).collect()
        };
        let shader = match self {
            Paint::Solid(c) => tiny_skia::Shader::SolidColor(c.to_skia()),
            // drawn per pixel by the canvas; as a plain paint, its background
            Paint::Pattern { back, .. } => tiny_skia::Shader::SolidColor(back.to_skia()),
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } if stops.len() == 1 => {
                tiny_skia::Shader::SolidColor(stops[0].color.to_skia())
            }
            Paint::Linear { start, end, stops } => {
                let (a, b) = (tiny_skia::Point::from_xy(start.x, start.y), tiny_skia::Point::from_xy(end.x, end.y));
                match tiny_skia::LinearGradient::new(a, b, gstops(stops), tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) {
                    Some(s) => s,
                    // zero-length gradient: the last colour
                    None => tiny_skia::Shader::SolidColor(stops.last()?.color.to_skia()),
                }
            }
            Paint::Radial { center, radius, stops } => {
                let c = tiny_skia::Point::from_xy(center.x, center.y);
                match tiny_skia::RadialGradient::new(c, 0.0, c, radius.max(0.0), gstops(stops), tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) {
                    Some(s) => s,
                    None => tiny_skia::Shader::SolidColor(stops.last()?.color.to_skia()),
                }
            }
        };
        Some(tiny_skia::Paint { shader, blend_mode: blend.to_skia(), anti_alias, ..Default::default() })
    }
}

/// How a line's ends are drawn.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Cap {
    /// Flat at the end point.
    #[default]
    Butt,
    /// A half circle past the end.
    Round,
    /// A half square past the end.
    Square,
}

/// How corners between segments are drawn.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Join {
    /// Sharp (falls back to bevel when very sharp).
    #[default]
    Miter,
    /// Rounded.
    Round,
    /// Cut off.
    Bevel,
}

/// Stroke style.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// Line width in local units.
    pub width: f32,
    /// End caps.
    pub cap: Cap,
    /// Corner joins.
    pub join: Join,
    /// Dash pattern: alternating on/off lengths. Empty for a solid line.
    pub dash: Vec<f32>,
    /// How far into the dash pattern the line starts; animate it for marching ants.
    pub dash_offset: f32,
}

impl Default for Stroke {
    fn default() -> Self {
        Stroke { width: 1.0, cap: Cap::Butt, join: Join::Miter, dash: Vec::new(), dash_offset: 0.0 }
    }
}

impl Stroke {
    /// A solid stroke of `width`.
    pub fn new(width: f32) -> Stroke {
        Stroke { width, ..Default::default() }
    }

    /// With round caps and joins.
    pub fn round(mut self) -> Stroke {
        self.cap = Cap::Round;
        self.join = Join::Round;
        self
    }

    /// With a dash pattern.
    pub fn dashed(mut self, pattern: &[f32], offset: f32) -> Stroke {
        self.dash = pattern.to_vec();
        self.dash_offset = offset;
        self
    }

    pub(crate) fn to_skia(&self) -> tiny_skia::Stroke {
        let mut dash = self.dash.clone();
        if dash.len() % 2 == 1 {
            dash.extend_from_within(..); // SVG rule: odd patterns repeat
        }
        tiny_skia::Stroke {
            width: self.width.max(0.0),
            line_cap: match self.cap {
                Cap::Butt => tiny_skia::LineCap::Butt,
                Cap::Round => tiny_skia::LineCap::Round,
                Cap::Square => tiny_skia::LineCap::Square,
            },
            line_join: match self.join {
                Join::Miter => tiny_skia::LineJoin::Miter,
                Join::Round => tiny_skia::LineJoin::Round,
                Join::Bevel => tiny_skia::LineJoin::Bevel,
            },
            dash: if dash.is_empty() { None } else { tiny_skia::StrokeDash::new(dash, self.dash_offset) },
            ..Default::default()
        }
    }
}

/// How drawn colour combines with what is already there.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Hash)]
pub enum Blend {
    /// Paint over.
    #[default]
    Normal,
    /// Darken by multiplying.
    Multiply,
    /// Lighten (inverse multiply).
    Screen,
    /// Add light: glows and particles.
    Plus,
    /// Multiply darks, screen lights.
    Overlay,
    /// Keep the darker.
    Darken,
    /// Keep the lighter.
    Lighten,
    /// Absolute difference.
    Difference,
    /// Only draw where something already is (masking with what is below).
    SourceAtop,
    /// Cut out: erase where this draws.
    Erase,
}

impl Blend {
    /// Every blend mode with its name, for parsers.
    pub const ALL: [(Blend, &'static str); 10] = [
        (Blend::Normal, "normal"),
        (Blend::Multiply, "multiply"),
        (Blend::Screen, "screen"),
        (Blend::Plus, "plus"),
        (Blend::Overlay, "overlay"),
        (Blend::Darken, "darken"),
        (Blend::Lighten, "lighten"),
        (Blend::Difference, "difference"),
        (Blend::SourceAtop, "atop"),
        (Blend::Erase, "erase"),
    ];

    /// The blend mode named `s` (see [`Blend::ALL`]).
    pub fn from_name(s: &str) -> Option<Blend> {
        Blend::ALL.iter().find(|(_, n)| *n == s).map(|(b, _)| *b)
    }

    /// This mode's name.
    pub fn name(self) -> &'static str {
        Blend::ALL.iter().find(|(b, _)| *b == self).map(|(_, n)| *n).unwrap_or("normal")
    }

    pub(crate) fn to_skia(self) -> tiny_skia::BlendMode {
        use tiny_skia::BlendMode as B;
        match self {
            Blend::Normal => B::SourceOver,
            Blend::Multiply => B::Multiply,
            Blend::Screen => B::Screen,
            Blend::Plus => B::Plus,
            Blend::Overlay => B::Overlay,
            Blend::Darken => B::Darken,
            Blend::Lighten => B::Lighten,
            Blend::Difference => B::Difference,
            Blend::SourceAtop => B::SourceAtop,
            Blend::Erase => B::DestinationOut,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::pt;

    #[test]
    fn gradient_colors_and_lerp() {
        let g = Paint::linear(pt(0.0, 0.0), pt(10.0, 0.0), Color::BLACK, Color::WHITE);
        assert_eq!(g.color_at(-1.0), Color::BLACK);
        assert_eq!(g.color_at(0.5), Color::rgb(128, 128, 128));
        let mid = Paint::Solid(Color::BLACK).lerp(&g, 0.5);
        assert!(matches!(mid, Paint::Linear { .. }));
        assert_eq!(mid.color_at(1.0), Color::rgb(128, 128, 128));
        assert_eq!(Paint::Solid(Color::BLACK).lerp(&Paint::Solid(Color::WHITE), 1.0), Paint::Solid(Color::WHITE));
    }

    #[test]
    fn blend_names() {
        for (b, n) in Blend::ALL {
            assert_eq!(Blend::from_name(n), Some(b));
            assert_eq!(b.name(), n);
        }
    }
}

/// A [`Paint::Pattern`] shape.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PatternKind {
    /// Squares of both colours.
    Checker,
    /// Diagonal stripes, half and half.
    Stripes,
    /// Horizontal lines, one quarter ink.
    Lines,
    /// Thin diagonal lines.
    Hatch,
    /// A dot in each cell.
    Dots,
    /// Grid lines.
    Grid,
}

impl PatternKind {
    /// Every pattern with its name.
    pub const ALL: &'static [(&'static str, PatternKind)] = &[
        ("checker", PatternKind::Checker),
        ("stripes", PatternKind::Stripes),
        ("lines", PatternKind::Lines),
        ("hatch", PatternKind::Hatch),
        ("dots", PatternKind::Dots),
        ("grid", PatternKind::Grid),
    ];

    /// Whether local point (x, y) is ink, for cells of `size`.
    pub fn ink(self, x: f32, y: f32, size: f32) -> bool {
        let s = size.max(1e-3);
        let (cx, cy) = ((x / s).floor() as i64, (y / s).floor() as i64);
        let (fx, fy) = ((x / s).rem_euclid(1.0), (y / s).rem_euclid(1.0));
        match self {
            PatternKind::Checker => (cx + cy).rem_euclid(2) == 1,
            PatternKind::Stripes => (((x + y) / s).floor() as i64).rem_euclid(2) == 1,
            PatternKind::Lines => fy >= 0.75,
            PatternKind::Hatch => ((x + y) / s).rem_euclid(1.0) < 0.25,
            PatternKind::Dots => (0.25..0.75).contains(&fx) && (0.25..0.75).contains(&fy),
            PatternKind::Grid => fx < 0.25 || fy < 0.25,
        }
    }
}
