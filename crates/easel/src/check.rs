//! `easel check`: plain, repeatable checks on a scene, and a contact sheet of stills.
//!
//! Used by the agent benchmark (bench/agent) and by agents themselves before showing
//! work. Every check is a measurement, not an opinion: does it load, does it render
//! without warnings, does it move, is any frame blank, is it fast enough.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;

use easel_scene::Animator;
use serde_json::{json, Value};

use crate::{load, FsAssets};

const USAGE: &str = "easel check <file> [--json] [--sheet out.png] [--seconds N] [--staged]";

/// Stills on the contact sheet (2 columns).
const STILLS: usize = 8;
/// Frame budget at 800x450, in milliseconds (a 30 fps viewer).
const BUDGET_MS: f64 = 33.0;
/// Share of pixels that change over one of [`WINDOWS`] for a moment to count as moving
/// (about 90 pixels of a 400x225 probe: a few small dots in flight are enough).
const MOVING: f64 = 0.001;
/// Seconds between the frames compared: a short gap for fast loops (which can repeat
/// exactly over a longer one), a long gap so slow, gentle motion still counts.
const WINDOWS: [f64; 2] = [0.1, 0.5];

pub fn run(args: &[String]) -> Result<bool, String> {
    let (mut file, mut as_json, mut sheet) = (None, false, None);
    let mut sample_span = None;
    let mut staged = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--staged" => staged = true,
            "--seconds" => {
                sample_span = Some(it.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.5).ok_or("--seconds needs a finite duration of at least 0.5 seconds")?);
            }
            "--json" => as_json = true,
            "--sheet" => sheet = Some(PathBuf::from(it.next().ok_or("--sheet needs a path")?)),
            s if file.is_none() && !s.starts_with('-') => file = Some(PathBuf::from(s)),
            s => return Err(format!("unexpected argument \"{s}\"\n{USAGE}")),
        }
    }
    let file = file.ok_or(format!("check needs a file\n{USAGE}"))?;
    let report = check(&file, sheet.as_deref(), sample_span, staged);
    let ok = report["ok"].as_bool() == Some(true);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report).expect("json"));
    } else {
        for (k, v) in report["checks"].as_object().into_iter().flatten() {
            println!("{} {k}", if v.as_bool() == Some(true) { "pass" } else { "FAIL" });
        }
        for e in report["errors"].as_array().into_iter().flatten().chain(report["warnings"].as_array().into_iter().flatten()) {
            println!("  {}", e.as_str().unwrap_or_default());
        }
        for k in ["seconds", "frame_ms", "motion", "moving_share"] {
            println!("{k}: {}", report[k]);
        }
    }
    Ok(ok)
}

/// Check one file; the report always comes back, failures included.
fn check(path: &Path, sheet: Option<&Path>, sample_span: Option<f64>, staged: bool) -> Value {
    let mut errors: Vec<String> = Vec::new();
    let fail = |errors: Vec<String>, checks: Value| json!({"file": path.display().to_string(), "ok": false, "errors": errors, "warnings": [], "checks": checks});
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return fail(vec![format!("{}: {e}", path.display())], json!({"loads": false})),
    };
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let start = Instant::now();
    let (mut script, _) = match load(&text) {
        Ok(s) => s,
        Err(e) => return fail(vec![e], json!({"loads": false})),
    };
    let seconds = script.end();
    let span = sample_span.unwrap_or_else(|| seconds.max(6.0));
    let first = 0.5_f64.min(span / STILLS as f64);
    let times: Vec<f64> = (0..STILLS).map(|k| first + k as f64 * (span - first) / (STILLS - 1) as f64).collect();

    let mut anim = Animator::new(FsAssets { base: base.clone() });
    let mut stills = Vec::new();
    let mut frame_ms = Vec::new();
    let mut first_frame_ms = None;
    let mut warnings = Vec::new();
    for &t in &times {
        let s = Instant::now();
        if let Err(e) = script.run_to(&mut anim, t) {
            errors.push(e.to_string());
            break;
        }
        let f = anim.frame(800, 450);
        frame_ms.push(s.elapsed().as_secs_f64() * 1000.0);
        first_frame_ms.get_or_insert(start.elapsed().as_secs_f64() * 1000.0);
        stills.push(f.to_rgba());
        warnings.extend_from_slice(anim.warnings());
    }
    warnings.extend(anim.log.iter().cloned());

    // motion: how much of the picture changes over each window, sampled across the run
    let mut probe = Animator::new(FsAssets { base });
    let (mut pscript, _) = load(&text).expect("loaded above");
    let mut diffs = Vec::new();
    let between_stills = (span - first) / (STILLS - 1) as f64;
    'samples: for &t in &times {
        if let Err(e) = pscript.run_to(&mut probe, t) {
            errors.push(e.to_string());
            break;
        }
        let a = probe.frame(400, 225).to_rgba();
        let mut most = 0.0f64;
        for w in WINDOWS {
            // Keep the forward-only probe at or before the next sample on short clips.
            if let Err(e) = pscript.run_to(&mut probe, t + w.min(between_stills)) {
                errors.push(e.to_string());
                break 'samples;
            }
            warnings.extend_from_slice(probe.warnings());
            most = most.max(diff(&a, &probe.frame(400, 225).to_rgba()));
        }
        diffs.push(most);
    }
    warnings.extend(probe.log);
    warnings.sort();
    warnings.dedup();
    let motion = if diffs.is_empty() { 0.0 } else { diffs.iter().sum::<f64>() / diffs.len() as f64 };
    let moving_share = if diffs.is_empty() { 0.0 } else { diffs.iter().filter(|d| **d > MOVING).count() as f64 / diffs.len() as f64 };
    // A staged reveal may hold still for several seconds between changes.
    // Count visible transitions across the contact sheet as well as short-window motion.
    let transitions = stills.windows(2).filter(|pair| diff(&pair[0], &pair[1]) > MOVING).count();
    let blank = stills.iter().filter(|s| blankness(s) > 0.97).count();
    let mean_ms = if frame_ms.is_empty() { 0.0 } else { frame_ms.iter().sum::<f64>() / frame_ms.len() as f64 };

    if let (Some(p), false) = (sheet, stills.is_empty()) {
        if let Err(e) = write_sheet(p, &stills) {
            errors.push(format!("sheet: {e}"));
        }
    }
    let checks = json!({
        "loads": true,
        "renders": errors.is_empty() && stills.len() == STILLS,
        "no_warnings": warnings.is_empty(),
        "moves": moving_share >= 0.5 || (staged && transitions >= 2),
        "no_blank_frames": blank == 0,
        "fast": mean_ms <= BUDGET_MS,
    });
    let ok = checks.as_object().expect("object").values().all(|v| v.as_bool() == Some(true));
    json!({
        "file": path.display().to_string().replace('\\', "/"),
        "ok": ok,
        "checks": checks,
        "errors": errors,
        "warnings": warnings,
        "seconds": r2(seconds),
        "stills_at": times.iter().map(|t| r2(*t)).collect::<Vec<_>>(),
        "frame_ms": r2(mean_ms),
        "first_frame_ms": r2(first_frame_ms.unwrap_or(0.0)),
        "motion": (motion * 10000.0).round() / 10000.0,
        "moving_share": r2(moving_share),
        "continuous_motion_pass": moving_share >= 0.5,
        "staged": staged,
        "visible_transitions": transitions,
        "blank_frames": blank,
        "bytes": text.len(),
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
    })
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Share of pixels whose colour changed visibly (by more than 8 in any channel).
fn diff(a: &[u8], b: &[u8]) -> f64 {
    let n = a.len().min(b.len()) / 4;
    if n == 0 {
        return 0.0;
    }
    let changed = a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(p, q)| p.iter().zip(q.iter()).take(3).any(|(x, y)| (*x as i32 - *y as i32).abs() > 8)).count();
    changed as f64 / n as f64
}

/// Share of pixels that are (almost) the same colour as the most common corner.
fn blankness(rgba: &[u8]) -> f64 {
    let px: Vec<&[u8]> = rgba.chunks_exact(4).collect();
    let Some(bg) = px.first() else { return 1.0 };
    let same = px.iter().filter(|p| p.iter().zip(bg.iter()).take(3).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 6)).count();
    same as f64 / px.len() as f64
}

/// Stills in a 2-column grid, 800x450 each, with an 8 px gutter.
fn write_sheet(path: &Path, stills: &[Vec<u8>]) -> Result<(), String> {
    const W: usize = 800;
    const H: usize = 450;
    const GAP: usize = 8;
    let rows = stills.len().div_ceil(2);
    let (sw, sh) = (2 * W + 3 * GAP, rows * H + (rows + 1) * GAP);
    let mut buf = vec![0u8; sw * sh * 4];
    for px in buf.chunks_exact_mut(4) {
        px.copy_from_slice(&[0x30, 0x30, 0x36, 0xff]);
    }
    for (k, s) in stills.iter().enumerate() {
        let (ox, oy) = (GAP + (k % 2) * (W + GAP), GAP + (k / 2) * (H + GAP));
        for y in 0..H {
            let src = &s[y * W * 4..(y + 1) * W * 4];
            let at = ((oy + y) * sw + ox) * 4;
            buf[at..at + W * 4].copy_from_slice(src);
        }
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(BufWriter::new(file), sw as u32, sh as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&buf).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_animation_can_hold_between_changes_but_a_static_picture_fails() {
        let file = std::env::temp_dir().join(format!("easel-check-staged-{}.js", std::process::id()));
        let staged = "function draw(t){rect(40,25,210,110,t<5?'#f00':t<12?'#0f0':'#00f')}";
        std::fs::write(&file, staged).unwrap();
        let report = check(&file, None, Some(20.0), true);
        assert_eq!(report["checks"]["moves"], true);
        assert_eq!(report["continuous_motion_pass"], false);
        assert_eq!(report["visible_transitions"], 2);
        std::fs::write(&file, "function draw(t){rect(40,25,210,110,'#f00')}").unwrap();
        assert_eq!(check(&file, None, Some(20.0), true)["checks"]["moves"], false);
        std::fs::remove_file(file).unwrap();
    }
}
