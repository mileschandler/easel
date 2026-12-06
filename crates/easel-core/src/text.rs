//! Text: glyphs rasterized with fontdue from the bundled Hack font, composited onto the pixmap.
//!
//! The font is compiled in, so text renders the same on every machine (golden tests rely on it).

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};
use resvg::tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::color::Rgba;

/// The bundled font's bytes (Hack Regular, MIT / Bitstream Vera licence).
pub const FONT: &[u8] = epaint_default_fonts::HACK_REGULAR;
/// The family name of [`FONT`], for SVG text.
pub const FONT_FAMILY: &str = "Hack";
/// Advance width of every glyph in [`FONT`] (monospaced), in ems.
pub const ADVANCE_EM: f32 = 1233.0 / 2048.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    pub fn parse(s: Option<&str>, default: Align) -> Align {
        match s {
            Some("left") => Align::Left,
            Some("center") => Align::Center,
            Some("right") => Align::Right,
            _ => default,
        }
    }
}

pub struct TextRenderer {
    font: Font,
    glyphs: HashMap<(char, u32), (Metrics, Vec<u8>)>,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextRenderer {
    pub fn new() -> Self {
        let font = Font::from_bytes(FONT, FontSettings::default()).expect("bundled font parses");
        TextRenderer { font, glyphs: HashMap::new() }
    }

    fn key(px: f32) -> u32 {
        (px * 4.0).round() as u32
    }

    fn glyph(&mut self, c: char, px: f32) -> &(Metrics, Vec<u8>) {
        let font = &self.font;
        self.glyphs
            .entry((c, Self::key(px)))
            .or_insert_with(|| font.rasterize(c, Self::key(px) as f32 / 4.0))
    }

    /// Width of `text` in pixels at size `px`.
    pub fn measure(&mut self, text: &str, px: f32) -> f32 {
        let mut w = 0.0;
        let mut prev = None;
        for c in text.chars() {
            if let Some(p) = prev {
                w += self.font.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            w += self.font.metrics(c, px).advance_width;
            prev = Some(c);
        }
        w
    }

    /// Draw one line of text. `x` is the anchor for `align`; `y` is the line's vertical centre.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, pm: &mut Pixmap, text: &str, x: f32, y: f32, px: f32, align: Align, color: Rgba, opacity: f32) {
        if px < 1.0 || text.is_empty() || opacity <= 0.0 {
            return;
        }
        let width = self.measure(text, px);
        let lm = self.font.horizontal_line_metrics(px);
        let (ascent, descent) = lm.map(|m| (m.ascent, m.descent)).unwrap_or((px * 0.8, -px * 0.2));
        let baseline = (y + (ascent + descent) / 2.0).round();
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        let alpha = color.a as f32 / 255.0 * opacity.clamp(0.0, 1.0);
        let (pw, ph) = (pm.width() as i32, pm.height() as i32);
        let mut prev = None;
        for c in text.chars() {
            if let Some(p) = prev {
                pen += self.font.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            prev = Some(c);
            let (m, bitmap) = self.glyph(c, px).clone();
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = baseline as i32 - (m.ymin + m.height as i32);
            pen += m.advance_width;
            let pixels = pm.pixels_mut();
            for row in 0..m.height as i32 {
                let ty = gy + row;
                if ty < 0 || ty >= ph {
                    continue;
                }
                for col in 0..m.width as i32 {
                    let tx = gx + col;
                    if tx < 0 || tx >= pw {
                        continue;
                    }
                    let cov = bitmap[(row * m.width as i32 + col) as usize];
                    if cov == 0 {
                        continue;
                    }
                    let a = cov as f32 / 255.0 * alpha;
                    let i = (ty * pw + tx) as usize;
                    pixels[i] = blend(pixels[i], color, a);
                }
            }
        }
    }
}

/// Source-over blend of a solid colour with alpha `a` onto a premultiplied pixel.
pub fn blend(dst: PremultipliedColorU8, c: Rgba, a: f32) -> PremultipliedColorU8 {
    let inv = 1.0 - a;
    let ch = |s: u8, d: u8| (s as f32 * a + d as f32 * inv).round().clamp(0.0, 255.0) as u8;
    let out_a = (a * 255.0 + dst.alpha() as f32 * inv).round().clamp(0.0, 255.0) as u8;
    let (r, g, b) = (ch(c.r, dst.red()), ch(c.g, dst.green()), ch(c.b, dst.blue()));
    PremultipliedColorU8::from_rgba(r.min(out_a), g.min(out_a), b.min(out_a), out_a).unwrap_or(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_constant_matches_font() {
        let mut t = TextRenderer::new();
        for s in ["i", "W", "queue (17)", "{}[]#@"] {
            let want = s.chars().count() as f32 * ADVANCE_EM * 20.0;
            assert!((t.measure(s, 20.0) - want).abs() < 0.01, "{s}: {} vs {want}", t.measure(s, 20.0));
        }
    }
}
