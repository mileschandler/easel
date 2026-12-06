//! Colours as written in scenes: hex, theme tokens, or `none`.

use easel_gfx::Color;

/// The default dark theme. Token names are part of the scene language.
pub const TOKENS: &[(&str, Color)] = &[
    ("bg", Color::rgb(0x0f, 0x11, 0x17)),
    ("surface", Color::rgb(0x1c, 0x21, 0x2b)),
    ("fg", Color::rgb(0xe6, 0xe8, 0xee)),
    ("muted", Color::rgb(0x6b, 0x72, 0x80)),
    ("accent", Color::rgb(0x4f, 0x9d, 0xff)),
    ("good", Color::rgb(0x3f, 0xb9, 0x50)),
    ("warn", Color::rgb(0xd2, 0x99, 0x22)),
    ("bad", Color::rgb(0xf8, 0x51, 0x49)),
    ("white", Color::rgb(0xff, 0xff, 0xff)),
    ("black", Color::rgb(0x00, 0x00, 0x00)),
];

/// A theme colour by name.
pub fn token(name: &str) -> Color {
    TOKENS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c).expect("theme token")
}

/// Parse a colour: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` or a token. `Ok(None)` is `none`.
pub fn color(s: &str) -> Result<Option<Color>, String> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Ok(None);
    }
    let lower = s.to_ascii_lowercase();
    if let Some((_, c)) = TOKENS.iter().find(|(n, _)| *n == lower) {
        return Ok(Some(*c));
    }
    if s.starts_with('#') {
        if let Some(c) = Color::from_hex(s) {
            return Ok(Some(c));
        }
    }
    let names: Vec<&str> = TOKENS.iter().map(|(n, _)| *n).collect();
    Err(format!("bad color \"{s}\": use #rgb, #rrggbb, #rrggbbaa, none, or one of {}", names.join(", ")))
}

/// A colour that must be visible (no `none`).
pub fn solid(s: &str) -> Result<Color, String> {
    color(s)?.ok_or_else(|| format!("\"{s}\" is not allowed here; use a colour such as \"#0000\" for transparent"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_tokens_and_none() {
        assert_eq!(color("#fff"), Ok(Some(Color::WHITE)));
        assert_eq!(color("Accent"), Ok(Some(token("accent"))));
        assert_eq!(color("none"), Ok(None));
        assert!(color("#ggg").unwrap_err().starts_with("bad color \"#ggg\""));
        assert!(color("red").is_err());
    }
}
