//! Colours: hex values and named theme tokens.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba { r, g, b, a: 255 }
    }

    pub fn to_skia(self, opacity: f32) -> resvg::tiny_skia::Color {
        resvg::tiny_skia::Color::from_rgba8(self.r, self.g, self.b, (self.a as f32 * opacity.clamp(0.0, 1.0)).round() as u8)
    }
}

impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.a == 255 {
            write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            write!(f, "#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

/// The default dark theme. Token names are part of the scene protocol.
pub struct Theme;

impl Theme {
    pub const TOKENS: &'static [(&'static str, Rgba)] = &[
        ("bg", Rgba::rgb(0x0f, 0x11, 0x17)),
        ("surface", Rgba::rgb(0x1c, 0x21, 0x2b)),
        ("fg", Rgba::rgb(0xe6, 0xe8, 0xee)),
        ("muted", Rgba::rgb(0x6b, 0x72, 0x80)),
        ("accent", Rgba::rgb(0x4f, 0x9d, 0xff)),
        ("good", Rgba::rgb(0x3f, 0xb9, 0x50)),
        ("warn", Rgba::rgb(0xd2, 0x99, 0x22)),
        ("bad", Rgba::rgb(0xf8, 0x51, 0x49)),
        ("white", Rgba::rgb(0xff, 0xff, 0xff)),
        ("black", Rgba::rgb(0x00, 0x00, 0x00)),
    ];

    pub fn token(name: &str) -> Option<Rgba> {
        Self::TOKENS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
    }

    pub fn get(name: &str) -> Rgba {
        Self::token(name).expect("theme token")
    }
}

/// A colour as written in a scene: hex or a theme token. `none` means "don't paint".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    None,
    Color(Rgba),
}

pub fn parse_paint(s: &str) -> Result<Paint, String> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Ok(Paint::None);
    }
    if let Some(c) = Theme::token(&s.to_ascii_lowercase()) {
        return Ok(Paint::Color(c));
    }
    parse_hex(s).map(Paint::Color).ok_or_else(|| {
        let names: Vec<&str> = Theme::TOKENS.iter().map(|(n, _)| *n).collect();
        format!(
            "bad color \"{s}\": use #rgb, #rrggbb, #rrggbbaa, none, or one of {}",
            names.join(", ")
        )
    })
}

fn parse_hex(s: &str) -> Option<Rgba> {
    let h = s.strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let nib = |i: usize| u8::from_str_radix(&h[i..=i], 16).ok().map(|v| v * 17);
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    match h.len() {
        3 => Some(Rgba::rgb(nib(0)?, nib(1)?, nib(2)?)),
        4 => Some(Rgba { r: nib(0)?, g: nib(1)?, b: nib(2)?, a: nib(3)? }),
        6 => Some(Rgba::rgb(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(Rgba { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: byte(6)? }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_tokens_and_none() {
        assert_eq!(parse_paint("#fff"), Ok(Paint::Color(Rgba::rgb(255, 255, 255))));
        assert_eq!(parse_paint("#102030"), Ok(Paint::Color(Rgba::rgb(16, 32, 48))));
        assert_eq!(parse_paint("#10203080").unwrap(), Paint::Color(Rgba { r: 16, g: 32, b: 48, a: 128 }));
        assert_eq!(parse_paint("Accent"), Ok(Paint::Color(Theme::get("accent"))));
        assert_eq!(parse_paint("none"), Ok(Paint::None));
        let e = parse_paint("#ggg").unwrap_err();
        assert!(e.starts_with("bad color \"#ggg\""), "{e}");
        assert!(parse_paint("#12345").is_err());
    }
}
