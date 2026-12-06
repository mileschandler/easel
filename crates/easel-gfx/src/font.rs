//! Fonts and text layout. Text becomes ordinary [`Path`]s, so it can be filled with
//! gradients, stroked, rotated, scaled, trimmed, morphed or used as a clip.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::geom::{pt, Rect, Transform};
use crate::path::{Path, PathBuilder};

/// Horizontal alignment of each line relative to the anchor point.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Align {
    /// The anchor is the left edge.
    #[default]
    Start,
    /// The anchor is the centre.
    Center,
    /// The anchor is the right edge.
    End,
}

/// Vertical placement of the text block relative to the anchor point.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Baseline {
    /// The anchor is the top of the first line.
    Top,
    /// The anchor is the middle of the block.
    #[default]
    Middle,
    /// The anchor is the first line's baseline.
    Alphabetic,
    /// The anchor is the bottom of the last line.
    Bottom,
}

/// How to lay out text.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// Font size (the em height) in local units.
    pub size: f32,
    /// Horizontal alignment.
    pub align: Align,
    /// Vertical placement.
    pub baseline: Baseline,
    /// Distance between baselines as a multiple of `size`.
    pub line_height: f32,
    /// Extra space after each character, in local units.
    pub letter_spacing: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle { size: 16.0, align: Align::Start, baseline: Baseline::Middle, line_height: 1.25, letter_spacing: 0.0 }
    }
}

impl TextStyle {
    /// Default style at `size`.
    pub fn new(size: f32) -> TextStyle {
        TextStyle { size, ..Default::default() }
    }
    /// With alignment.
    pub fn align(mut self, a: Align) -> TextStyle {
        self.align = a;
        self
    }
    /// With vertical placement.
    pub fn baseline(mut self, b: Baseline) -> TextStyle {
        self.baseline = b;
        self
    }
}

#[derive(Clone)]
struct Glyph {
    /// Outline in em units, y down, origin on the baseline at the pen position.
    path: Path,
    /// Advance in em units.
    advance: f32,
}

struct FontData {
    bytes: Arc<[u8]>,
    index: u32,
    ascent: f32,
    descent: f32,
    upem: f32,
    glyphs: Mutex<HashMap<char, Glyph>>,
    /// The built-in pixel font instead of `bytes`.
    pixel: bool,
}

/// A TrueType/OpenType font. Cloning is cheap; glyph outlines are cached and shared.
#[derive(Clone)]
pub struct Font(Arc<FontData>);

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Font({} bytes)", self.0.bytes.len())
    }
}

impl PartialEq for Font {
    fn eq(&self, o: &Font) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Default for Font {
    /// The built-in monospace font (Hack).
    fn default() -> Font {
        static DEFAULT: OnceLock<Font> = OnceLock::new();
        DEFAULT
            .get_or_init(|| Font::from_bytes(epaint_default_fonts::HACK_REGULAR.to_vec(), 0).expect("built-in font parses"))
            .clone()
    }
}

impl Font {
    /// Load a font from file bytes; `index` picks a face in a collection (usually 0).
    pub fn from_bytes(bytes: Vec<u8>, index: u32) -> Result<Font, String> {
        let bytes: Arc<[u8]> = bytes.into();
        let face = ttf_parser::Face::parse(&bytes, index).map_err(|e| format!("font: {e}"))?;
        let upem = face.units_per_em() as f32;
        let (ascent, descent) = (face.ascender() as f32 / upem, -(face.descender() as f32) / upem);
        drop(face);
        Ok(Font(Arc::new(FontData { bytes, index, ascent, descent, upem, glyphs: Mutex::new(HashMap::new()), pixel: false })))
    }

    /// The built-in pixel font: 5x7 glyphs on a grid of 1/10 em, so at size 10*k every
    /// font pixel is k units. Glyphs are made of squares and stay crisp at any size.
    pub fn pixel() -> Font {
        static PIXEL: OnceLock<Font> = OnceLock::new();
        PIXEL
            .get_or_init(|| {
                Font(Arc::new(FontData {
                    bytes: Arc::from(Vec::new()),
                    index: 0,
                    ascent: 0.8,
                    descent: 0.2,
                    upem: 10.0,
                    glyphs: Mutex::new(HashMap::new()),
                    pixel: true,
                }))
            })
            .clone()
    }

    /// Whether this is the built-in pixel font.
    pub fn is_pixel(&self) -> bool {
        self.0.pixel
    }

    /// Height above the baseline, as a multiple of the size.
    pub fn ascent(&self) -> f32 {
        self.0.ascent
    }

    /// Depth below the baseline, as a positive multiple of the size.
    pub fn descent(&self) -> f32 {
        self.0.descent
    }

    fn glyph(&self, c: char) -> Glyph {
        let mut cache = self.0.glyphs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(g) = cache.get(&c) {
            return g.clone();
        }
        let g = self.load(c);
        cache.insert(c, g.clone());
        g
    }

    fn load(&self, c: char) -> Glyph {
        if self.0.pixel {
            use crate::pixfont::{glyph, ADVANCE, CAP_ROWS, PIXEL};
            let rows = glyph(c).or_else(|| glyph('?')).unwrap_or("");
            let mut b = PathBuilder::new();
            for (r, row) in rows.split('|').enumerate() {
                let cs: Vec<char> = row.chars().collect();
                let mut x0 = 0;
                while x0 < cs.len() {
                    if cs[x0] != '#' {
                        x0 += 1;
                        continue;
                    }
                    let mut x1 = x0;
                    while x1 < cs.len() && cs[x1] == '#' {
                        x1 += 1;
                    }
                    let y = (r as f32 - CAP_ROWS as f32) * PIXEL;
                    b.push_path(&Path::rect(Rect::new(x0 as f32 * PIXEL, y, (x1 - x0) as f32 * PIXEL, PIXEL)));
                    x0 = x1;
                }
            }
            return Glyph { path: b.finish(), advance: ADVANCE };
        }
        let Ok(face) = ttf_parser::Face::parse(&self.0.bytes, self.0.index) else {
            return Glyph { path: Path::empty(), advance: 0.5 };
        };
        let id = face.glyph_index(c).or_else(|| face.glyph_index('\u{FFFD}')).or_else(|| face.glyph_index('?'));
        let Some(id) = id else {
            return Glyph { path: Path::empty(), advance: 0.5 };
        };
        let k = 1.0 / self.0.upem;
        let advance = face.glyph_hor_advance(id).unwrap_or(0) as f32 * k;
        let mut b = Outline { b: PathBuilder::new(), k };
        face.outline_glyph(id, &mut b);
        Glyph { path: b.b.finish(), advance }
    }

    /// The width of one line of text at `size`, letter spacing excluded.
    pub fn advance(&self, line: &str, size: f32) -> f32 {
        line.chars().map(|c| self.glyph(c).advance).sum::<f32>() * size
    }

    /// The box the laid-out text occupies, relative to the anchor point.
    pub fn measure(&self, text: &str, style: &TextStyle) -> Rect {
        let lines: Vec<&str> = text.split('\n').collect();
        let w = lines.iter().map(|l| self.line_width(l, style)).fold(0.0, f32::max);
        let (top, h) = self.block(lines.len(), style);
        let x = match style.align {
            Align::Start => 0.0,
            Align::Center => -w / 2.0,
            Align::End => -w,
        };
        Rect::new(x, top, w, h)
    }

    fn line_width(&self, line: &str, style: &TextStyle) -> f32 {
        let n = line.chars().count() as f32;
        self.advance(line, style.size) + style.letter_spacing * (n - 1.0).max(0.0)
    }

    /// Top of the block relative to the anchor, and its height.
    fn block(&self, lines: usize, style: &TextStyle) -> (f32, f32) {
        let s = style.size;
        let h = (self.0.ascent + self.0.descent) * s + (lines.max(1) - 1) as f32 * style.line_height * s;
        let top = match style.baseline {
            Baseline::Top => 0.0,
            Baseline::Middle => -h / 2.0,
            Baseline::Alphabetic => -self.0.ascent * s,
            Baseline::Bottom => -h,
        };
        (top, h)
    }

    /// Text as a path, laid out around the origin according to `style`. Lines split on `\n`.
    pub fn text_path(&self, text: &str, style: &TextStyle) -> Path {
        let lines: Vec<&str> = text.split('\n').collect();
        let (top, _) = self.block(lines.len(), style);
        let s = style.size;
        let mut b = PathBuilder::new();
        for (n, line) in lines.iter().enumerate() {
            let w = self.line_width(line, style);
            let mut x = match style.align {
                Align::Start => 0.0,
                Align::Center => -w / 2.0,
                Align::End => -w,
            };
            let y = top + self.0.ascent * s + n as f32 * style.line_height * s;
            for c in line.chars() {
                let g = self.glyph(c);
                if !g.path.is_empty() {
                    b.push_path(&g.path.transform(Transform::scale(s, s).then_translate(x, y)));
                }
                x += g.advance * s + style.letter_spacing;
            }
        }
        b.finish()
    }
}

/// Converts font outlines (y up, font units) to em-unit paths (y down).
struct Outline {
    b: PathBuilder,
    k: f32,
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.b.move_to(pt(x * self.k, -y * self.k));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.b.line_to(pt(x * self.k, -y * self.k));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.b.quad_to(pt(x1 * self.k, -y1 * self.k), pt(x * self.k, -y * self.k));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let k = self.k;
        self.b.cubic_to(pt(x1 * k, -y1 * k), pt(x2 * k, -y2 * k), pt(x * k, -y * k));
    }
    fn close(&mut self) {
        self.b.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_monospace_text() {
        let f = Font::default();
        let one = f.advance("M", 20.0);
        assert!((f.advance("MMMM", 20.0) - 4.0 * one).abs() < 1e-3);
        let st = TextStyle::new(20.0).align(Align::Center);
        let r = f.measure("ab\ncdef", &st);
        assert!((r.w - 4.0 * one).abs() < 1e-3 && (r.x + r.w / 2.0).abs() < 1e-3);
        assert!((r.y + r.h / 2.0).abs() < 1e-3, "middle baseline centres the block");
        let p = f.text_path("Hi", &TextStyle::new(20.0).baseline(Baseline::Alphabetic));
        let b = p.bounds().unwrap();
        assert!(b.bottom() <= 0.5 && b.y < -10.0, "{b:?}");
        assert!(f.text_path(" ", &st).is_empty());
    }
}
