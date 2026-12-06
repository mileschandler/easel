//! The immediate-mode drawing surface.

use std::sync::Arc;

use crate::color::Color;
use crate::font::{Font, TextStyle};
use crate::geom::{pt, Point, Rect, Transform};
use crate::paint::{Blend, Paint, Stroke};
use crate::path::Path;

/// Options shared by every draw call.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DrawOpts {
    /// Multiplies the alpha of what is drawn, 0..=1.
    pub opacity: f32,
    /// How it combines with what is below.
    pub blend: Blend,
    /// Smooth edges (on by default; turn off for crisp pixel art).
    pub anti_alias: bool,
    /// Fill with the even-odd rule instead of non-zero (affects self-overlapping paths).
    pub even_odd: bool,
}

impl Default for DrawOpts {
    fn default() -> Self {
        DrawOpts { opacity: 1.0, blend: Blend::Normal, anti_alias: true, even_odd: false }
    }
}

impl DrawOpts {
    /// Default options with this opacity.
    pub fn opacity(opacity: f32) -> DrawOpts {
        DrawOpts { opacity, ..Default::default() }
    }
    /// Default options with this blend mode.
    pub fn blend(blend: Blend) -> DrawOpts {
        DrawOpts { blend, ..Default::default() }
    }
    fn rule(&self) -> tiny_skia::FillRule {
        if self.even_odd {
            tiny_skia::FillRule::EvenOdd
        } else {
            tiny_skia::FillRule::Winding
        }
    }
}

/// A raster image. Cloning is cheap.
#[derive(Clone, Debug, PartialEq)]
pub struct Image(Arc<tiny_skia::Pixmap>);

impl Image {
    /// From straight-alpha RGBA bytes, row by row.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Image, String> {
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return Err(format!("image: {} bytes is not {width}x{height} RGBA", rgba.len()));
        }
        let mut px = tiny_skia::Pixmap::new(width, height).ok_or("image: too large")?;
        for (d, s) in px.pixels_mut().iter_mut().zip(rgba.chunks_exact(4)) {
            *d = tiny_skia::ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
        }
        Ok(Image(Arc::new(px)))
    }

    /// Decode a PNG file's bytes.
    pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
        tiny_skia::Pixmap::decode_png(bytes).map(|p| Image(Arc::new(p))).map_err(|e| format!("png: {e}"))
    }

    /// A snapshot of a canvas, to draw elsewhere (feedback trails, caching).
    pub fn from_canvas(c: &Canvas) -> Image {
        Image(Arc::new(c.pix.clone()))
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.0.width()
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.0.height()
    }

    /// The colour of a pixel (straight alpha); transparent outside the image.
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        self.0.pixel(x, y).map(demul).unwrap_or(Color::TRANSPARENT)
    }
}

fn demul(p: tiny_skia::PremultipliedColorU8) -> Color {
    let c = p.demultiply();
    Color::rgba(c.red(), c.green(), c.blue(), c.alpha())
}

/// An RGBA drawing surface. Starts transparent.
#[derive(Clone)]
pub struct Canvas {
    pix: tiny_skia::Pixmap,
    clip: Option<tiny_skia::Mask>,
    /// Smooth edges at all (off makes every draw crisp, for pixel art).
    smooth: bool,
    /// Which shapes a [`crate::Stage`] draws on this canvas.
    pass: Pass,
}

/// Which shapes a stage draws: used to draw text in a separate, sharper pass.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Pass {
    /// Everything.
    #[default]
    All,
    /// Everything except text.
    NoText,
    /// Only text (no background clear).
    TextOnly,
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Canvas({}x{})", self.width(), self.height())
    }
}

impl Canvas {
    /// A transparent canvas. Sizes are clamped to 1..=16384.
    pub fn new(width: u32, height: u32) -> Canvas {
        let (w, h) = (width.clamp(1, 16384), height.clamp(1, 16384));
        Canvas { pix: tiny_skia::Pixmap::new(w, h).expect("non-zero size"), clip: None, smooth: true, pass: Pass::All }
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.pix.width()
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.pix.height()
    }

    /// The whole canvas as a rectangle.
    pub fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width() as f32, self.height() as f32)
    }

    /// Fill everything with `c` (ignores clips).
    pub fn clear(&mut self, c: Color) {
        self.pix.fill(c.to_skia());
    }

    /// Fill `path`, placed by `tf`.
    pub fn fill(&mut self, path: &Path, paint: &Paint, tf: Transform, o: DrawOpts) {
        let Some(p) = &path.inner else { return };
        let Some(sk) = self.skia_paint(paint, o) else { return };
        self.pix.fill_path(p, &sk, o.rule(), tf.0, self.clip.as_ref());
    }

    /// Stroke `path`, placed by `tf`. The width is in local units, so it scales with `tf`.
    pub fn stroke(&mut self, path: &Path, paint: &Paint, stroke: &Stroke, tf: Transform, o: DrawOpts) {
        let Some(p) = &path.inner else { return };
        if stroke.width <= 0.0 {
            return;
        }
        let Some(sk) = self.skia_paint(paint, o) else { return };
        self.pix.stroke_path(p, &sk, &stroke.to_skia(), tf.0, self.clip.as_ref());
    }

    /// Fill text laid out around the origin of `tf`.
    pub fn text(&mut self, text: &str, font: &Font, style: &TextStyle, paint: &Paint, tf: Transform, o: DrawOpts) {
        self.fill(&font.text_path(text, style), paint, tf, o);
    }

    /// Draw `img` stretched into `dst` (local units), placed by `tf`.
    pub fn image(&mut self, img: &Image, dst: Rect, tf: Transform, o: DrawOpts) {
        let Some(r) = dst.to_skia() else { return };
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let place = tiny_skia::Transform::from_row(dst.w / iw, 0.0, 0.0, dst.h / ih, dst.x, dst.y);
        let shader = tiny_skia::Pattern::new(
            img.0.as_ref().as_ref(),
            tiny_skia::SpreadMode::Pad,
            if o.anti_alias && self.smooth { tiny_skia::FilterQuality::Bilinear } else { tiny_skia::FilterQuality::Nearest },
            o.opacity.clamp(0.0, 1.0),
            place,
        );
        let paint = tiny_skia::Paint { shader, blend_mode: o.blend.to_skia(), anti_alias: o.anti_alias && self.smooth, ..Default::default() };
        self.pix.fill_rect(r, &paint, tf.0, self.clip.as_ref());
    }

    /// Per-pixel shading: inside `path` (placed by `tf`), each pixel's colour is `f(p)`,
    /// where `p` is the pixel centre in the path's local coordinates. Edges are
    /// anti-aliased by the path's coverage. Use it for anything a gradient cannot do:
    /// lit spheres, noise, plasma, fields, maps.
    pub fn shade(&mut self, path: &Path, tf: Transform, o: DrawOpts, f: impl Fn(Point) -> Color + Sync) {
        let Some(p) = &path.inner else { return };
        let Some(inv) = tf.invert() else { return };
        let Some(dev) = p.clone().transform(tf.0) else { return };
        let b = dev.bounds();
        let (x0, y0) = (b.left().floor().max(0.0) as i32, b.top().floor().max(0.0) as i32);
        let (x1, y1) = (b.right().ceil().min(self.width() as f32) as i32, b.bottom().ceil().min(self.height() as f32) as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let Some(mut tile) = tiny_skia::Pixmap::new(w, h) else { return };
        let mut mask = match &self.clip {
            Some(m) => m.clone(),
            None => {
                let mut m = tiny_skia::Mask::new(self.width(), self.height()).expect("canvas size");
                m.data_mut().fill(255);
                m
            }
        };
        mask.intersect_path(p, o.rule(), o.anti_alias && self.smooth, tf.0);
        // Shade only covered pixels, a band of rows per CPU core.
        let (cw, md) = (self.width() as usize, mask.data());
        let px = tile.pixels_mut();
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(h as usize).max(1);
        let rows_per = (h as usize).div_ceil(threads);
        let shade_rows = |ty0: usize, band: &mut [tiny_skia::PremultipliedColorU8]| {
            for (k, out) in band.iter_mut().enumerate() {
                let (tx, ty) = ((k % w as usize) as i32, (ty0 + k / w as usize) as i32);
                if md[(y0 + ty) as usize * cw + (x0 + tx) as usize] == 0 {
                    continue;
                }
                let c = f(inv.apply(pt(x0 as f32 + tx as f32 + 0.5, y0 as f32 + ty as f32 + 0.5)));
                *out = tiny_skia::ColorU8::from_rgba(c.r, c.g, c.b, c.a).premultiply();
            }
        };
        if threads == 1 || (w * h) < 4096 {
            shade_rows(0, px);
        } else {
            std::thread::scope(|s| {
                for (n, band) in px.chunks_mut(rows_per * w as usize).enumerate() {
                    let shade_rows = &shade_rows;
                    s.spawn(move || shade_rows(n * rows_per, band));
                }
            });
        }
        let paint = tiny_skia::PixmapPaint {
            opacity: o.opacity.clamp(0.0, 1.0),
            blend_mode: o.blend.to_skia(),
            quality: tiny_skia::FilterQuality::Nearest,
        };
        self.pix.draw_pixmap(x0, y0, tile.as_ref(), &paint, tiny_skia::Transform::identity(), Some(&mask));
    }

    /// Draw into an offscreen layer, then composite it with `opacity` and `blend`. Use it
    /// to fade or blend a group as one (overlaps inside do not show through).
    pub fn layer(&mut self, opacity: f32, blend: Blend, f: impl FnOnce(&mut Canvas)) {
        let mut sub = Canvas { pix: tiny_skia::Pixmap::new(self.width(), self.height()).expect("canvas size"), clip: self.clip.clone(), smooth: self.smooth, pass: self.pass };
        f(&mut sub);
        self.draw_canvas(&sub, 0, 0, DrawOpts { opacity, blend, ..Default::default() });
    }

    /// Draw only inside `path` (placed by `tf`) while `f` runs. Clips nest.
    pub fn clip(&mut self, path: &Path, tf: Transform, f: impl FnOnce(&mut Canvas)) {
        let Some(p) = &path.inner else { return }; // an empty clip hides everything
        let mask = match &self.clip {
            Some(m) => {
                let mut m = m.clone();
                m.intersect_path(p, tiny_skia::FillRule::Winding, true, tf.0);
                m
            }
            None => {
                let mut m = tiny_skia::Mask::new(self.width(), self.height()).expect("canvas size");
                m.fill_path(p, tiny_skia::FillRule::Winding, true, tf.0);
                m
            }
        };
        let saved = self.clip.replace(mask);
        f(self);
        self.clip = saved;
    }

    /// Composite another canvas with its top-left at (x, y).
    pub fn draw_canvas(&mut self, other: &Canvas, x: i32, y: i32, o: DrawOpts) {
        let paint = tiny_skia::PixmapPaint {
            opacity: o.opacity.clamp(0.0, 1.0),
            blend_mode: o.blend.to_skia(),
            quality: tiny_skia::FilterQuality::Nearest,
        };
        self.pix.draw_pixmap(x, y, other.pix.as_ref(), &paint, tiny_skia::Transform::identity(), None);
    }

    /// The colour of a pixel (straight alpha); transparent outside the canvas.
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        self.pix.pixel(x, y).map(demul).unwrap_or(Color::TRANSPARENT)
    }

    /// Straight-alpha RGBA bytes, row by row.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pix.data().len());
        for p in self.pix.pixels() {
            let c = p.demultiply();
            out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        out
    }

    /// PNG file bytes.
    pub fn encode_png(&self) -> Result<Vec<u8>, String> {
        self.pix.encode_png().map_err(|e| e.to_string())
    }

    /// Write a PNG file.
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        self.pix.save_png(path).map_err(|e| e.to_string())
    }

    /// Turn edge smoothing on or off for every later draw (off: crisp pixel art).
    pub fn set_smooth(&mut self, on: bool) {
        self.smooth = on;
    }

    /// Choose which shapes a stage draws on this canvas.
    pub fn set_pass(&mut self, pass: Pass) {
        self.pass = pass;
    }

    /// The current [`Pass`].
    pub fn pass(&self) -> Pass {
        self.pass
    }

    /// Whether edges are smoothed.
    pub fn smooth(&self) -> bool {
        self.smooth
    }

    /// Scale up by a whole factor `k` with hard pixel edges, cropped to `w` x `h`.
    pub fn upscale(&self, k: u32, w: u32, h: u32) -> Canvas {
        let mut out = Canvas::new(w, h);
        let (sw, sh) = (self.width() as usize, self.height() as usize);
        let src = self.pix.data();
        let dst = out.pix.data_mut();
        let row = w as usize * 4;
        for y in 0..h as usize {
            let sy = (y / k as usize).min(sh - 1);
            let line = &mut dst[y * row..(y + 1) * row];
            for x in 0..w as usize {
                let sx = (x / k as usize).min(sw - 1);
                let i = (sy * sw + sx) * 4;
                line[x * 4..x * 4 + 4].copy_from_slice(&src[i..i + 4]);
            }
        }
        out
    }

    /// The underlying tiny-skia pixmap (premultiplied), for interop.
    pub fn pixmap(&self) -> &tiny_skia::Pixmap {
        &self.pix
    }

    /// Mutable access to the pixmap, for drawing with other tiny-skia based renderers.
    /// Clips set with [`Canvas::clip`] do not apply to such drawing.
    pub fn pixmap_mut(&mut self) -> &mut tiny_skia::Pixmap {
        &mut self.pix
    }

    fn skia_paint(&self, paint: &Paint, o: DrawOpts) -> Option<tiny_skia::Paint<'static>> {
        if o.opacity <= 0.0 {
            return None;
        }
        if o.opacity < 1.0 {
            paint.with_alpha(o.opacity).to_skia(o.blend, o.anti_alias && self.smooth)
        } else {
            paint.to_skia(o.blend, o.anti_alias && self.smooth)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::pt;

    #[test]
    fn fills_strokes_and_gradients() {
        let mut c = Canvas::new(40, 20);
        c.clear(Color::WHITE);
        c.fill(&Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)), &Color::rgb(255, 0, 0).into(), Transform::translate(5.0, 5.0), DrawOpts::default());
        assert_eq!(c.pixel(10, 10), Color::rgb(255, 0, 0));
        assert_eq!(c.pixel(2, 2), Color::WHITE);
        // the gradient moves with the path: local x 0..10 maps to device 20..30
        let g = Paint::linear(pt(0.0, 0.0), pt(10.0, 0.0), Color::BLACK, Color::WHITE);
        c.fill(&Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)), &g, Transform::translate(20.0, 0.0), DrawOpts::default());
        assert!(c.pixel(20, 5).r < 20 && c.pixel(29, 5).r > 230, "{:?} {:?}", c.pixel(20, 5), c.pixel(29, 5));
        c.stroke(&Path::line(pt(0.0, 18.0), pt(40.0, 18.0)), &Color::BLACK.into(), &Stroke::new(2.0), Transform::IDENTITY, DrawOpts::opacity(0.5));
        let p = c.pixel(35, 18);
        assert!((p.r as i32 - 128).abs() < 3, "{p:?}");
    }

    #[test]
    fn clips_layers_and_shaders() {
        let mut c = Canvas::new(20, 20);
        c.clip(&Path::rect(Rect::new(0.0, 0.0, 10.0, 20.0)), Transform::IDENTITY, |c| {
            c.fill(&Path::rect(Rect::new(0.0, 0.0, 20.0, 20.0)), &Color::BLACK.into(), Transform::IDENTITY, DrawOpts::default());
        });
        assert_eq!(c.pixel(5, 5).a, 255);
        assert_eq!(c.pixel(15, 5).a, 0);
        // a layer at half opacity: overlapping shapes inside do not double up
        let mut c = Canvas::new(20, 20);
        c.layer(0.5, Blend::Normal, |c| {
            for _ in 0..3 {
                c.fill(&Path::rect(Rect::new(0.0, 0.0, 20.0, 20.0)), &Color::BLACK.into(), Transform::IDENTITY, DrawOpts::default());
            }
        });
        assert!((c.pixel(5, 5).a as i32 - 128).abs() <= 1);
        // shader gets local coordinates
        let mut c = Canvas::new(20, 10);
        c.shade(&Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)), Transform::scale(2.0, 1.0), DrawOpts::default(), |p| {
            if p.x < 5.0 { Color::rgb(255, 0, 0) } else { Color::rgb(0, 0, 255) }
        });
        assert_eq!(c.pixel(5, 5), Color::rgb(255, 0, 0));
        assert_eq!(c.pixel(15, 5), Color::rgb(0, 0, 255));
    }

    #[test]
    fn images_round_trip() {
        let img = Image::from_rgba(2, 1, &[255, 0, 0, 255, 0, 0, 255, 128]).unwrap();
        assert_eq!(img.pixel(1, 0).a, 128);
        let mut c = Canvas::new(4, 2);
        c.image(&img, Rect::new(0.0, 0.0, 4.0, 2.0), Transform::IDENTITY, DrawOpts { anti_alias: false, ..Default::default() });
        assert_eq!(c.pixel(0, 0), Color::rgb(255, 0, 0));
        let back = Image::decode_png(&c.encode_png().unwrap()).unwrap();
        assert_eq!(back.pixel(3, 1).b, 255);
        assert!(Image::from_rgba(2, 2, &[0; 4]).is_err());
    }
}
