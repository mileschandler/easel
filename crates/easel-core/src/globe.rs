//! The built-in globe: a textured, lit sphere drawn per pixel.
//!
//! For each pixel inside the disc: find where the view ray hits the unit sphere, undo the
//! tilt (`lat`), turn the hit point into latitude/longitude (plus the spin `lon`), sample an
//! equirectangular texture there, and shade it with a Lambert term.

use resvg::tiny_skia::Pixmap;

use crate::color::Rgba;
use crate::text::blend;

/// Draw a globe centred at (`cx`, `cy`) with radius `r`, all in device pixels.
/// `lon` turns the globe (degrees east at the centre); `lat` tilts it toward the viewer.
#[allow(clippy::too_many_arguments)]
pub fn draw(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, lon: f32, lat: f32, texture: Option<&Pixmap>, opacity: f32) {
    if r < 0.5 {
        return;
    }
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = (((cx - r - 1.0).floor() as i32).max(0), ((cx + r + 1.0).ceil() as i32).min(w));
    let (y0, y1) = (((cy - r - 1.0).floor() as i32).max(0), ((cy + r + 1.0).ceil() as i32).min(h));
    let (st, ct) = lat.to_radians().sin_cos();
    let light = normalize([-0.45, 0.55, 0.70]);
    let pixels = pm.pixels_mut();
    for py in y0..y1 {
        for px in x0..x1 {
            let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
            let dist = (dx * dx + dy * dy).sqrt();
            let coverage = (r - dist + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            // view space: x right, y up, z toward the viewer
            let (nx, ny) = ((dx / r).clamp(-1.0, 1.0), (-dy / r).clamp(-1.0, 1.0));
            let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
            // undo the tilt (rotation about the x axis)
            // (positive lat brings the northern hemisphere toward the viewer)
            let (wy, wz) = (ny * ct + nz * st, -ny * st + nz * ct);
            let la = wy.clamp(-1.0, 1.0).asin().to_degrees();
            let lo = wrap(nx.atan2(wz).to_degrees() + lon);
            let base = match texture {
                Some(t) => sample(t, lo, la),
                None => procedural(lo, la),
            };
            let lambert = (nx * light[0] + ny * light[1] + nz * light[2]).max(0.0);
            let shade = 0.28 + 0.72 * lambert;
            let c = Rgba::rgb(
                (base.r as f32 * shade) as u8,
                (base.g as f32 * shade) as u8,
                (base.b as f32 * shade) as u8,
            );
            let i = (py * w + px) as usize;
            pixels[i] = blend(pixels[i], c, coverage * opacity);
        }
    }
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

fn wrap(lon: f32) -> f32 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// Nearest-pixel sample of an equirectangular texture (lon -180..180 left to right, lat 90..-90 top to bottom).
fn sample(t: &Pixmap, lon: f32, lat: f32) -> Rgba {
    let u = ((lon + 180.0) / 360.0 * t.width() as f32) as u32 % t.width();
    let v = (((90.0 - lat) / 180.0 * t.height() as f32) as u32).min(t.height() - 1);
    let p = t.pixel(u, v).unwrap().demultiply();
    Rgba::rgb(p.red(), p.green(), p.blue())
}

/// Built-in texture until a real earth map is bundled: ocean with a 30° graticule and a bright equator.
fn procedural(lon: f32, lat: f32) -> Rgba {
    let near = |v: f32, step: f32| {
        let m = v.rem_euclid(step);
        m.min(step - m)
    };
    if lat.abs() < 0.9 {
        return Rgba::rgb(0x8f, 0xc8, 0xff);
    }
    if near(lon, 30.0) < 0.9 || near(lat, 30.0) < 0.9 {
        return Rgba::rgb(0x5a, 0x8f, 0xc8);
    }
    let t = 1.0 - lat.abs() / 90.0;
    Rgba::rgb((20.0 + 20.0 * t) as u8, (60.0 + 50.0 * t) as u8, (110.0 + 70.0 * t) as u8)
}
