//! Golden-image tests: every scene in tests/scenes renders to a PNG that must match
//! tests/golden/<name>.png.
//!
//! To accept new output after an intended change: `EASEL_BLESS=1 cargo test -p easel-scene --test golden`,
//! then look at the changed PNGs before committing them.
//! On a mismatch the actual image and a diff are written to target/golden-out/.

use std::path::{Path, PathBuf};

use easel_scene::gfx::{Canvas, Color, Image};
use easel_scene::{Animator, Assets, Script};

/// Images the scenes refer to, generated here so the test needs no binary fixtures.
struct TestAssets;

impl Assets for TestAssets {
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>> {
        match src {
            "checker.png" => Ok(checker()),
            _ => Err(std::io::Error::new(std::io::ErrorKind::NotFound, "not a test asset")),
        }
    }
}

/// 128x128 checkerboard with a red top-left cell, so orientation is visible.
fn checker() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(128 * 128 * 4);
    for i in 0..128 * 128 {
        let (x, y) = (i % 128 / 16, i / 128 / 16);
        let c = if x == 0 && y == 0 {
            [0xf8, 0x51, 0x49]
        } else if (x + y) % 2 == 0 {
            [0x4f, 0x9d, 0xff]
        } else {
            [0xe6, 0xe8, 0xee]
        };
        rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
    }
    let img = Image::from_rgba(128, 128, &rgba).unwrap();
    let mut cv = Canvas::new(128, 128);
    cv.image(&img, easel_scene::gfx::Rect::new(0.0, 0.0, 128.0, 128.0), Default::default(), Default::default());
    cv.encode_png().unwrap()
}

const W: u32 = 800;
const H: u32 = 450;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// Load a scene or script and run it to `t` seconds.
fn animator(file: &str, t: f64) -> Animator {
    let text = std::fs::read_to_string(root().join("scenes").join(file)).unwrap();
    let mut script = Script::parse(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
    let mut a = Animator::new(TestAssets);
    script.run_to(&mut a, t).unwrap_or_else(|e| panic!("{file}: {e}"));
    a
}

/// Compare with the golden PNG. Channels may differ by a little (float rounding across CPUs),
/// and a tiny share of pixels by more (anti-aliasing at edges).
fn check(golden_name: &str, actual: &Canvas) {
    let golden_path = root().join("golden").join(format!("{golden_name}.png"));
    let bless = std::env::var_os("EASEL_BLESS").is_some();
    if bless || !golden_path.exists() {
        actual.save_png(&golden_path).unwrap();
        if !bless {
            panic!("{golden_name}: no golden image yet; wrote {}. Look at it, then commit it.", golden_path.display());
        }
        return;
    }
    let golden = Image::decode_png(&std::fs::read(&golden_path).unwrap()).unwrap();
    assert_eq!((golden.width(), golden.height()), (actual.width(), actual.height()), "{golden_name}: size differs");
    let mut diff = Canvas::new(actual.width(), actual.height());
    let mut bad = 0usize;
    let magenta = easel_scene::gfx::Path::rect(easel_scene::gfx::Rect::new(0.0, 0.0, 1.0, 1.0));
    for y in 0..actual.height() {
        for x in 0..actual.width() {
            let (a, g) = (actual.pixel(x, y), golden.pixel(x, y));
            let d = [a.r.abs_diff(g.r), a.g.abs_diff(g.g), a.b.abs_diff(g.b), a.a.abs_diff(g.a)];
            if d.iter().any(|&v| v > 3) {
                bad += 1;
                let tf = easel_scene::gfx::Transform::translate(x as f32, y as f32);
                diff.fill(&magenta, &Color::rgb(255, 0, 255).into(), tf, Default::default());
            }
        }
    }
    let total = (actual.width() * actual.height()) as usize;
    if bad * 1000 > total {
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/golden-out");
        std::fs::create_dir_all(&out).unwrap();
        actual.save_png(out.join(format!("{golden_name}.actual.png"))).unwrap();
        diff.save_png(out.join(format!("{golden_name}.diff.png"))).unwrap();
        panic!("{golden_name}: {bad} of {total} pixels differ (limit 0.1%). See {}", out.display());
    }
}

macro_rules! golden {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let a = animator(concat!(stringify!($name), ".json"), 0.0);
                check(stringify!($name), &a.frame(W, H));
            }
        )*
    };
}

golden!(rect, circle, line, path, text, group, svg, edges, shapes);

#[test]
fn image() {
    let a = animator("image.json", 0.0);
    check("image", &a.frame(W, H));
    let w = a.warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("node \"missing\": image \"missing.png\" not loaded"), "{}", w[0]);
}

/// Shaders are functions of time too.
#[test]
fn shader() {
    let a = animator("shader.json", 0.0);
    check("shader", &a.frame(W, H));
    let a = animator("shader.json", 1.0);
    check("shader_1s", &a.frame(W, H));
}

/// The canvas scales to the output and letterboxes when the aspect differs.
#[test]
fn packets_scaled() {
    let a = animator("packets.json", 2.1);
    check("packets", &a.frame(W, H));
    check("packets_1280x720", &a.frame(1280, 720));
    check("packets_400x400", &a.frame(400, 400));
}

/// The same moment renders the same pixels, however it was reached.
#[test]
fn deterministic() {
    let a = animator("anim.jsonl", 1.0);
    let text = std::fs::read_to_string(root().join("scenes/anim.jsonl")).unwrap();
    let mut script = Script::parse(&text).unwrap();
    let mut b = Animator::new(TestAssets);
    // 1/32 s steps add up to exactly 1 s (1/30 would drift and land just short)
    for k in 1..=32 {
        script.run_to(&mut b, k as f64 / 32.0).unwrap();
    }
    assert_eq!(b.clock(), 1.0);
    assert!(a.frame(W, H).to_rgba() == b.frame(W, H).to_rgba());
}

/// Moments from a script: keyframes, formulas, streams, emits with follow-up ops.
#[test]
fn anim_frames() {
    for (name, t) in [("anim_0.33s", 0.33), ("anim_0.66s", 0.66), ("anim_1.5s", 1.5)] {
        check(name, &animator("anim.jsonl", t).frame(W, H));
    }
}
