//! Golden-image tests: every scene in tests/scenes renders to a PNG that must match
//! tests/golden/<name>.png.
//!
//! To accept new output after an intended change: `REXVIZ_BLESS=1 cargo test -p rexviz-core --test golden`,
//! then look at the changed PNGs before committing them.
//! On a mismatch the actual image and a diff are written to target/golden-out/.

use std::path::{Path, PathBuf};

use rexviz_core::anim::Script;
use rexviz_core::{Animator, Assets, Pixmap, Renderer, Scene};

/// Images the scenes refer to, generated here so the test needs no binary fixtures.
struct TestAssets;

impl Assets for TestAssets {
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>> {
        let pm = match src {
            "checker.png" => checker(),
            "bands.png" => bands(),
            _ => return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "not a test asset")),
        };
        Ok(pm.encode_png().unwrap())
    }
}

/// 128×128 checkerboard with a red top-left cell, so orientation is visible.
fn checker() -> Pixmap {
    let mut pm = Pixmap::new(128, 128).unwrap();
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i % 128 / 16, i / 128 / 16);
        let c = if x == 0 && y == 0 {
            (0xf8, 0x51, 0x49)
        } else if (x + y) % 2 == 0 {
            (0x4f, 0x9d, 0xff)
        } else {
            (0xe6, 0xe8, 0xee)
        };
        *px = resvg_color(c);
    }
    pm
}

/// 360×180 equirectangular test texture: latitude bands and a meridian every 30°.
fn bands() -> Pixmap {
    let mut pm = Pixmap::new(360, 180).unwrap();
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let (lon, lat) = (i % 360, i / 360);
        let c = if lon % 30 == 0 {
            (0xff, 0xff, 0xff)
        } else {
            match lat / 30 {
                0 | 5 => (0xe6, 0xe8, 0xee),
                1 | 4 => (0x3f, 0xb9, 0x50),
                _ => (0xd2, 0x99, 0x22),
            }
        };
        *px = resvg_color(c);
    }
    pm
}

fn resvg_color((r, g, b): (u8, u8, u8)) -> rexviz_core::tiny_skia::PremultipliedColorU8 {
    rexviz_core::tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap()
}

const W: u32 = 800;
const H: u32 = 450;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn render_file(name: &str, w: u32, h: u32) -> (Pixmap, Vec<String>) {
    let json = std::fs::read_to_string(root().join("scenes").join(format!("{name}.json"))).unwrap();
    let scene = Scene::parse(&json).unwrap_or_else(|e| panic!("{name}.json: {e}"));
    let frame = Renderer::new(TestAssets).render(&scene, w, h);
    (frame.pixmap, frame.warnings)
}

/// Compare with the golden PNG. Channels may differ by a little (float rounding across CPUs),
/// and a tiny share of pixels by more (anti-aliasing at edges).
fn check(golden_name: &str, actual: &Pixmap) {
    let golden_path = root().join("golden").join(format!("{golden_name}.png"));
    let bless = std::env::var_os("REXVIZ_BLESS").is_some();
    if bless || !golden_path.exists() {
        actual.save_png(&golden_path).unwrap();
        if !bless {
            panic!("{golden_name}: no golden image yet; wrote {}. Look at it, then commit it.", golden_path.display());
        }
        return;
    }
    let golden = Pixmap::load_png(&golden_path).unwrap();
    assert_eq!((golden.width(), golden.height()), (actual.width(), actual.height()), "{golden_name}: size differs");
    let mut diff = Pixmap::new(actual.width(), actual.height()).unwrap();
    let mut bad = 0usize;
    for (i, (a, g)) in actual.pixels().iter().zip(golden.pixels()).enumerate() {
        let d = [a.red().abs_diff(g.red()), a.green().abs_diff(g.green()), a.blue().abs_diff(g.blue()), a.alpha().abs_diff(g.alpha())];
        if d.iter().any(|&v| v > 3) {
            bad += 1;
            diff.pixels_mut()[i] = resvg_color((255, 0, 255));
        }
    }
    let total = (actual.width() * actual.height()) as usize;
    if bad * 1000 > total {
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/golden-out");
        std::fs::create_dir_all(&out).unwrap();
        actual.save_png(out.join(format!("{golden_name}.actual.png"))).unwrap();
        diff.save_png(out.join(format!("{golden_name}.diff.png"))).unwrap();
        panic!(
            "{golden_name}: {bad} of {total} pixels differ (limit 0.1%). See {}",
            out.display()
        );
    }
}

macro_rules! golden {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let (pm, _) = render_file(stringify!($name), W, H);
                check(stringify!($name), &pm);
            }
        )*
    };
}

golden!(rect, circle, line, path, text, group, svg, globe, edges, packets);

#[test]
fn image() {
    let (pm, warnings) = render_file("image", W, H);
    check("image", &pm);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("node \"missing\": image \"missing.png\" not loaded"), "{}", warnings[0]);
}

/// The canvas scales to the output and letterboxes when the aspect differs.
#[test]
fn packets_scaled() {
    let (pm, _) = render_file("packets", 1280, 720);
    check("packets_1280x720", &pm);
    let (pm, _) = render_file("packets", 400, 400);
    check("packets_400x400", &pm);
}

/// Rendering the same scene twice gives identical pixels.
#[test]
fn deterministic() {
    let (a, _) = render_file("packets", W, H);
    let (b, _) = render_file("packets", W, H);
    assert!(a.data() == b.data());
}

/// Animation frames from a script, at 30 fps with a fixed seed: frame N looks the same every run.
#[test]
fn anim_frames() {
    let text = std::fs::read_to_string(root().join("scenes/anim.jsonl")).unwrap();
    let mut script = Script::parse(&text).unwrap();
    let mut a = Animator::new(Scene::default(), 1);
    let mut renderer = Renderer::new(TestAssets);
    let mut frame = 0;
    for n in [10, 20, 45] {
        script.run_to_frame(&mut a, n - frame, 1000.0 / 30.0).unwrap();
        frame = n;
        let pm = renderer.render(&a.frame(), W, H).pixmap;
        check(&format!("anim_f{n}"), &pm);
    }
}
