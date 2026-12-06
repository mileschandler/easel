//! Colours: 8-bit RGBA with straight (not premultiplied) alpha.

use std::fmt;
use std::str::FromStr;

/// An sRGB colour with straight alpha.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Color {
    /// Red, 0–255.
    pub r: u8,
    /// Green, 0–255.
    pub g: u8,
    /// Blue, 0–255.
    pub b: u8,
    /// Alpha, 0 (clear) to 255 (opaque).
    pub a: u8,
}

impl Color {
    /// Fully transparent black.
    pub const TRANSPARENT: Color = Color::rgba(0, 0, 0, 0);
    /// Opaque black.
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    /// Opaque white.
    pub const WHITE: Color = Color::rgb(255, 255, 255);

    /// An opaque colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 255 }
    }

    /// A colour with alpha.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }

    /// From channels in 0..=1 (clamped).
    pub fn from_f32(r: f32, g: f32, b: f32, a: f32) -> Color {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        Color { r: q(r), g: q(g), b: q(b), a: q(a) }
    }

    /// Channels as 0..=1 floats.
    pub fn to_f32(self) -> [f32; 4] {
        [self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0, self.a as f32 / 255.0]
    }

    /// From hue (degrees), saturation and lightness (0..=1), plus alpha.
    pub fn from_hsl(h: f32, s: f32, l: f32, a: f32) -> Color {
        let h = h.rem_euclid(360.0) / 60.0;
        let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color::from_f32(r + m, g + m, b + m, a)
    }

    /// Parse `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the `#` is optional).
    pub fn from_hex(s: &str) -> Option<Color> {
        let h = s.strip_prefix('#').unwrap_or(s);
        if !h.is_ascii() {
            return None;
        }
        let nib = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        Some(match h.len() {
            3 => Color::rgb(nib(0)?, nib(1)?, nib(2)?),
            4 => Color::rgba(nib(0)?, nib(1)?, nib(2)?, nib(3)?),
            6 => Color::rgb(byte(0)?, byte(2)?, byte(4)?),
            8 => Color::rgba(byte(0)?, byte(2)?, byte(4)?, byte(6)?),
            _ => return None,
        })
    }

    /// `#rrggbb`, or `#rrggbbaa` when not opaque.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    /// The same colour with its alpha multiplied by `f` (0..=1).
    pub fn with_alpha(self, f: f32) -> Color {
        Color { a: (self.a as f32 * f.clamp(0.0, 1.0) + 0.5) as u8, ..self }
    }

    /// Blend towards `other` by `t` (0..=1). Interpolates premultiplied, so fading to
    /// transparent does not darken.
    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let [r0, g0, b0, a0] = self.to_f32();
        let [r1, g1, b1, a1] = other.to_f32();
        let a = a0 + (a1 - a0) * t;
        if a <= 0.0 {
            return Color::TRANSPARENT;
        }
        let ch = |c0: f32, c1: f32| (c0 * a0 + (c1 * a1 - c0 * a0) * t) / a;
        Color::from_f32(ch(r0, r1), ch(g0, g1), ch(b0, b1), a)
    }

    /// Relative luminance (0 dark to 1 light), ignoring alpha.
    pub fn luminance(self) -> f32 {
        let lin = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    pub(crate) fn to_skia(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.r, self.g, self.b, self.a)
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for Color {
    type Err = String;
    fn from_str(s: &str) -> Result<Color, String> {
        Color::from_hex(s).ok_or_else(|| format!("\"{s}\" is not a colour; use #rgb, #rgba, #rrggbb or #rrggbbaa"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        assert_eq!(Color::from_hex("#f80"), Some(Color::rgb(255, 136, 0)));
        assert_eq!(Color::from_hex("12345678"), Some(Color::rgba(0x12, 0x34, 0x56, 0x78)));
        assert_eq!(Color::from_hex("#12345"), None);
        assert_eq!(Color::rgb(1, 2, 3).to_hex(), "#010203");
        assert_eq!("#0a0b0c80".parse::<Color>().unwrap().to_string(), "#0a0b0c80");
    }

    #[test]
    fn lerp_to_transparent_keeps_hue() {
        let c = Color::rgb(255, 0, 0).lerp(Color::TRANSPARENT, 0.5);
        assert_eq!((c.r, c.g, c.b), (255, 0, 0));
        assert!((c.a as i32 - 128).abs() <= 1);
    }

    #[test]
    fn hsl() {
        assert_eq!(Color::from_hsl(120.0, 1.0, 0.5, 1.0), Color::rgb(0, 255, 0));
        assert_eq!(Color::from_hsl(0.0, 0.0, 1.0, 1.0), Color::WHITE);
    }
}
