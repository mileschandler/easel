//! Looks: how a finished frame is styled. Pixel art (render small, scale up with hard
//! edges), a limited palette with ordered dithering, glow, and scanlines.
//!
//! A look is applied by [`crate::Stage::frame`]; nothing in the scene has to change.

use crate::canvas::Canvas;
use crate::color::Color;

/// Frame styling. The default changes nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// Pixel art: about this many rows of pixels, scaled up by a whole factor with hard
    /// edges. Drawing is crisp (no smoothing). `None`: native resolution.
    pub pixel_rows: Option<u32>,
    /// Pixel art by size: one pixel is this many scene units. Wins over `pixel_rows`.
    /// Named grains ([`GRAINS`]) set `pixel_rows` instead.
    pub grain: Option<f32>,
    /// Snap every pixel to the nearest of these colours. Empty: keep colours.
    pub palette: Vec<Color>,
    /// Ordered (Bayer) dithering when snapping to the palette, 0..=1.
    pub dither: f32,
    /// Bright areas bleed light, 0..=1.
    pub glow: f32,
    /// Darken every pixel row's last line (or every other line without pixel art), 0..=1.
    pub scanlines: f32,
    /// Draw text sharp at full resolution on top, instead of as pixel art.
    pub crisp_text: bool,
}

const BAYER4: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];

impl Look {
    /// Whether this look changes nothing.
    pub fn is_plain(&self) -> bool {
        !self.is_pixel() && self.palette.is_empty() && self.glow <= 0.0 && self.scanlines <= 0.0
    }

    /// Whether frames are drawn as pixel art (small, crisp, scaled up).
    pub fn is_pixel(&self) -> bool {
        self.grain.is_some() || self.pixel_rows.is_some()
    }

    /// The whole-number scale for a `h`-pixel-high output of a scene `scene_h` units high
    /// (1 without pixel art).
    pub fn factor(&self, h: u32, scene_h: f32) -> u32 {
        let rows = match (self.grain, self.pixel_rows) {
            (Some(g), _) if g > 0.0 && scene_h > 0.0 => scene_h / g,
            (_, Some(r)) => r.max(1) as f32,
            _ => return 1,
        };
        // round down: never coarser than asked for (a small window gets finer pixels, not mush)
        ((h as f32 / rows).floor() as u32).max(1)
    }

    /// Palette, dither and glow: run on the frame at its drawing resolution.
    pub fn apply_small(&self, cv: &mut Canvas) {
        if !self.palette.is_empty() {
            quantize(cv, &self.palette, self.dither);
        }
        if self.glow > 0.0 {
            glow(cv, self.glow);
        }
    }

    /// Scanlines: run on the final frame. `k` is the pixel-art factor.
    pub fn apply_large(&self, cv: &mut Canvas, k: u32) {
        if self.scanlines <= 0.0 {
            return;
        }
        let (w, h) = (cv.width() as usize, cv.height() as usize);
        let keep = (1.0 - self.scanlines.clamp(0.0, 1.0)) * 256.0;
        let keep = keep as u32;
        let period = if k >= 2 { k as usize } else { 2 };
        let d = cv.pixmap_mut().data_mut();
        for y in (0..h).filter(|y| y % period == period - 1) {
            for b in &mut d[y * w * 4..(y + 1) * w * 4].chunks_exact_mut(4) {
                for c in &mut b[..3] {
                    *c = ((*c as u32 * keep) >> 8) as u8;
                }
            }
        }
    }
}

impl Look {
    /// Snap a transparent text layer's colours to the palette, keeping its edges smooth.
    pub fn snap_text(&self, cv: &mut Canvas) {
        if self.palette.is_empty() {
            return;
        }
        let pal: Vec<[f32; 3]> = self.palette.iter().map(|c| [c.r as f32, c.g as f32, c.b as f32]).collect();
        for px in cv.pixmap_mut().data_mut().as_chunks_mut::<4>().0 {
            let a = px[3];
            if a == 0 {
                continue;
            }
            let k = 255.0 / a as f32;
            let c = [px[0] as f32 * k, px[1] as f32 * k, px[2] as f32 * k];
            // prefer the brighter colours: text should stay readable
            let best = pal.iter().filter(|p| p[0] + p[1] + p[2] > 300.0).min_by(|x, y| dist(x, &c).total_cmp(&dist(y, &c))).unwrap_or(&pal[pal.len() - 1]);
            let m = a as f32 / 255.0;
            px[0] = (best[0] * m) as u8;
            px[1] = (best[1] * m) as u8;
            px[2] = (best[2] * m) as u8;
        }
    }
}

fn quantize(cv: &mut Canvas, pal: &[Color], dither: f32) {
    let w = cv.width() as usize;
    let lut = lut(pal);
    let rgb: Vec<[f32; 3]> = pal.iter().map(|c| [c.r as f32, c.g as f32, c.b as f32]).collect();
    let spread = dither.clamp(0.0, 1.0) * 56.0;
    let at = |r: f32, g: f32, b: f32| -> usize {
        let q = |v: f32| (v.clamp(0.0, 255.0) as usize) >> 2;
        lut[(q(r) << 12) | (q(g) << 6) | q(b)] as usize
    };
    for (i, px) in cv.pixmap_mut().data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let raw = [px[0] as f32, px[1] as f32, px[2] as f32];
        let exact = &rgb[at(raw[0], raw[1], raw[2])];
        // flat colours already close to the palette stay flat; only in-between colours dither
        let best = if spread <= 0.0 || dist(exact, &raw) < 9.0 * 12.0 * 12.0 {
            exact
        } else {
            let (x, y) = (i % w, i / w);
            let off = (BAYER4[(y % 4) * 4 + x % 4] / 16.0 - 0.47) * spread;
            &rgb[at(raw[0] + off, raw[1] + off, raw[2] + off)]
        };
        px[0] = best[0] as u8;
        px[1] = best[1] as u8;
        px[2] = best[2] as u8;
        px[3] = 255;
    }
}

/// Nearest palette entry for every colour at 6 bits a channel, matched in OKLab (how
/// different colours look, not how different their numbers are). Built once per palette.
fn lut(pal: &[Color]) -> std::sync::Arc<Vec<u8>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<Vec<u32>, Arc<Vec<u8>>>>> = OnceLock::new();
    let key: Vec<u32> = pal.iter().map(|c| (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32).collect();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(l) = cache.lock().expect("lut cache").get(&key) {
        return l.clone();
    }
    let labs: Vec<[f32; 3]> = pal.iter().map(|c| oklab(c.r, c.g, c.b)).collect();
    let mut out = vec![0u8; 1 << 18];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let chunk = out.len().div_ceil(threads);
    std::thread::scope(|sc| {
        for (ci, part) in out.chunks_mut(chunk).enumerate() {
            let labs = &labs;
            sc.spawn(move || {
                for (j, slot) in part.iter_mut().enumerate() {
                    let i = ci * chunk + j;
                    let ch = |sh: usize| (((i >> sh) & 63) * 4 + 2) as u8;
                    let c = oklab(ch(12), ch(6), ch(0));
                    let d = |p: &[f32; 3]| (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2);
                    *slot = (0..labs.len()).min_by(|&a, &b| d(&labs[a]).total_cmp(&d(&labs[b]))).unwrap_or(0) as u8;
                }
            });
        }
    });
    let l = Arc::new(out);
    cache.lock().expect("lut cache").insert(key, l.clone());
    l
}

fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(c: f32) -> f32 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// sRGB to OKLab.
fn oklab(r: u8, g: u8, b: u8) -> [f32; 3] {
    let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLCH (lightness 0..1, chroma, hue in degrees) to sRGB, lowering chroma until it fits.
fn oklch(l: f32, mut c: f32, h: f32) -> Color {
    loop {
        let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
        let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        let rgb = [
            4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
            -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
            -0.0041960863 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
        ];
        if rgb.iter().all(|v| (-0.0005..=1.0005).contains(v)) || c < 0.002 {
            let q = |v: f32| (from_linear(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
            return Color::rgb(q(rgb[0]), q(rgb[1]), q(rgb[2]));
        }
        c *= 0.94;
    }
}

/// One painted colour ramp, dark to light: `n` steps of hue `h` with peak chroma `c`.
/// Like a pixel artist's ramp, shadows lean towards blue-violet and highlights towards
/// warm yellow, and chroma is strongest in the middle.
pub fn ramp(h: f32, c: f32, n: usize) -> Vec<Color> {
    ramp_between(h, c, n, 0.17, 0.95, 1.0)
}

fn ramp_between(h: f32, c: f32, n: usize, lo: f32, hi: f32, shift: f32) -> Vec<Color> {
    let toward = |from: f32, to: f32, most: f32| {
        let d = ((to - from + 540.0) % 360.0) - 180.0;
        d.clamp(-most, most)
    };
    (0..n)
        .map(|i| {
            let t = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
            let l = lo + t * (hi - lo);
            let hue = h + shift * (toward(h, 285.0, 24.0) * (1.0 - t).powf(1.6) + toward(h, 85.0, 18.0) * t.powf(1.6));
            let chroma = c * (1.0 - (2.0 * t - 1.0).powi(2) * 0.55);
            oklch(l, chroma, hue.rem_euclid(360.0))
        })
        .collect()
}

/// A ramp palette: a tinted neutral ramp (hue, chroma, steps) plus colour ramps (hue, chroma).
struct Ramps {
    neutral: (f32, f32, usize),
    ramps: &'static [(f32, f32)],
    steps: usize,
}

const RAMP_PALETTES: &[(&str, Ramps)] = &[
    // warm, earthy, painterly: parchment and wood, brick, gold, forest, royal blue
    ("ember", Ramps { neutral: (70.0, 0.03, 9), ramps: &[(32.0, 0.15), (58.0, 0.13), (88.0, 0.13), (138.0, 0.11), (258.0, 0.13), (318.0, 0.10)], steps: 6 }),
    // cool sea and slate, with coral and amber to point at things
    ("tide", Ramps { neutral: (245.0, 0.025, 9), ramps: &[(205.0, 0.11), (250.0, 0.14), (175.0, 0.10), (150.0, 0.13), (25.0, 0.15), (75.0, 0.13)], steps: 6 }),
    // twilight: violet shadows, rose and orange light
    ("dusk", Ramps { neutral: (295.0, 0.035, 9), ramps: &[(345.0, 0.15), (48.0, 0.14), (302.0, 0.14), (262.0, 0.13), (168.0, 0.10), (86.0, 0.12)], steps: 6 }),
    // forest floor: greens, bark, rust, a little sky
    ("moss", Ramps { neutral: (100.0, 0.02, 9), ramps: &[(132.0, 0.11), (108.0, 0.09), (62.0, 0.08), (38.0, 0.12), (228.0, 0.07), (92.0, 0.06)], steps: 6 }),
    // near monochrome slate with one amber accent
    ("slate", Ramps { neutral: (250.0, 0.012, 12), ramps: &[(70.0, 0.15)], steps: 7 }),
];

fn ramp_palette(r: &Ramps) -> Vec<Color> {
    // neutrals reach deep enough for dark backgrounds, and drift less in hue
    let mut v = ramp_between(r.neutral.0, r.neutral.1, r.neutral.2, 0.10, 0.97, 0.4);
    for &(h, c) in r.ramps {
        v.extend(ramp(h, c, r.steps));
    }
    v
}

fn dist(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let (dr, dg, db) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    2.0 * dr * dr + 4.0 * dg * dg + 3.0 * db * db
}

/// Add a blurred copy of the bright parts.
fn glow(cv: &mut Canvas, amount: f32) {
    let (w, h) = (cv.width() as usize, cv.height() as usize);
    let r = ((w.max(h) as f32 / 160.0).round() as usize).max(1);
    let d = cv.pixmap_mut().data_mut();
    let mut bright: Vec<[f32; 3]> = d
        .as_chunks::<4>().0.iter()
        .map(|p| {
            let l = (0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32) / 255.0;
            let k = ((l - 0.45) / 0.55).clamp(0.0, 1.0);
            [p[0] as f32 * k, p[1] as f32 * k, p[2] as f32 * k]
        })
        .collect();
    for _ in 0..2 {
        box_blur(&mut bright, w, h, r, true);
        box_blur(&mut bright, w, h, r, false);
    }
    for (p, g) in d.as_chunks_mut::<4>().0.iter_mut().zip(&bright) {
        for c in 0..3 {
            p[c] = (p[c] as f32 + g[c] * amount * 1.4).min(255.0) as u8;
        }
    }
}

fn box_blur(v: &mut [[f32; 3]], w: usize, h: usize, r: usize, horizontal: bool) {
    let (n, lines, step, stride) = if horizontal { (w, h, 1, w) } else { (h, w, w, 1) };
    let mut line = vec![[0.0f32; 3]; n];
    let norm = 1.0 / (2 * r + 1) as f32;
    for l in 0..lines {
        let base = l * stride;
        let mut acc = [0.0f32; 3];
        let at = |i: isize| -> usize { base + (i.clamp(0, n as isize - 1) as usize) * step };
        for i in -(r as isize)..=(r as isize) {
            let p = v[at(i)];
            for c in 0..3 {
                acc[c] += p[c];
            }
        }
        for i in 0..n as isize {
            line[i as usize] = [acc[0] * norm, acc[1] * norm, acc[2] * norm];
            let (add, sub) = (v[at(i + r as isize + 1)], v[at(i - r as isize)]);
            for c in 0..3 {
                acc[c] += add[c] - sub[c];
            }
        }
        for (i, p) in line.iter().enumerate() {
            v[base + i * step] = *p;
        }
    }
}

/// Named palettes (original colour sets).
pub fn palette(name: &str) -> Option<Vec<Color>> {
    let hex = |list: &[u32]| list.iter().map(|&c| Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)).collect();
    Some(match name {
        // a 16-colour set for dark, UI-heavy scenes
        "retro16" => hex(&[
            0x0b0d14, 0x161a26, 0x262c40, 0x3e4763, 0x6b7594, 0xa9b1cc, 0xe8ebf5, 0x3a7bff, 0x45d0e6, 0x3ecf6e,
            0xb6e85a, 0xffd23f, 0xff8a3d, 0xff4d5e, 0xd45cff, 0x8a5a3c,
        ]),
        // green phosphor monochrome
        "phosphor" => hex(&[0x050a06, 0x0b2112, 0x14401f, 0x1f6b31, 0x33a04a, 0x5fd76f, 0xa8ffb0]),
        // amber monochrome
        "amber" => hex(&[0x0a0602, 0x2a1705, 0x55300a, 0x8a4f10, 0xc77a1c, 0xf5a733, 0xffd98a]),
        // four greens, like an old handheld screen
        "handheld" => hex(&[0x0f1f12, 0x2f5a32, 0x7a9e4a, 0xc5d68f]),
        _ => return RAMP_PALETTES.iter().find(|(n, _)| *n == name).map(|(_, r)| ramp_palette(r)),
    })
}

/// Names [`palette`] knows.
pub const PALETTES: &[&str] = &["ember", "tide", "dusk", "moss", "slate", "retro16", "phosphor", "amber", "handheld"];

/// Named grains: rows of pixels down the whole scene, whatever its size. `fine` is the
/// house look.
pub const GRAINS: &[(&str, u32)] = &[("fine", 360), ("medium", 240), ("coarse", 180), ("chunky", 120)];

/// Rows of pixels for a named grain.
pub fn grain(name: &str) -> Option<u32> {
    GRAINS.iter().find(|(n, _)| *n == name).map(|(_, g)| *g)
}

impl Look {
    /// The house look: fine-grained pixel art, colours as drawn, text sharp at full resolution.
    pub fn house() -> Look {
        Look { pixel_rows: grain("fine"), crisp_text: true, ..Look::default() }
    }
}
