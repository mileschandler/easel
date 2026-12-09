//! `easel bench`: how fast scenes render and how many bytes each frame sends to the
//! terminal. No agent and no terminal needed, so anyone can run it and compare commits.

use std::path::{Path, PathBuf};
use std::time::Instant;

use easel_scene::Animator;
use easel_term::encode;
use serde_json::{json, Value};

use crate::{load, FsAssets};

const USAGE: &str = "easel bench [files...] [--frames N] [--repeats N] [--sizes 800x450,1920x1080] [--out report.json] [--against baseline.json]
  With no files, benchmarks every .json and .jsonl in ./examples.
  --against compares with an earlier report: each scene is faster, slower or the same
  (beyond the measured noise), and the command fails if anything got worse.";

/// The smallest change in render time that counts, whatever the measured noise.
const MIN_CHANGE: f64 = 0.05;
/// Frame budget at the first size (30 fps).
const BUDGET_MS: f64 = 33.0;

pub fn run(args: &[String]) -> Result<(), String> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut frames = 24usize;
    let mut repeats = 3usize;
    let mut sizes = vec![(800u32, 450u32), (1920, 1080)];
    let mut out: Option<PathBuf> = None;
    let mut against: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--frames" => frames = it.next().and_then(|v| v.parse().ok()).filter(|n| (2..=600).contains(n)).ok_or("--frames needs 2 to 600")?,
            "--repeats" => repeats = it.next().and_then(|v| v.parse().ok()).filter(|n| (1..=20).contains(n)).ok_or("--repeats needs 1 to 20")?,
            "--against" => against = Some(PathBuf::from(it.next().ok_or("--against needs a report from an earlier `easel bench --out`")?)),
            "--sizes" => {
                sizes = it.next().ok_or("--sizes needs a list like 800x450,1920x1080")?.split(',').map(crate::parse_size).collect::<Result<_, _>>()?;
            }
            "--out" => out = Some(PathBuf::from(it.next().ok_or("--out needs a path")?)),
            s if !s.starts_with('-') => files.push(PathBuf::from(s)),
            s => return Err(format!("unexpected argument \"{s}\"\n{USAGE}")),
        }
    }
    if files.is_empty() {
        let dir = Path::new("examples");
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| format!("examples: {e} (run from the repo root, or name files)"))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("json" | "jsonl")))
            .collect();
        found.sort();
        files = found;
    }

    println!("{:<28} {:>6} {:>9} {:>19} {:>19} {:>10} {:>10} {:>10}", "scene", "ops", "expand", "frame ms (mean/p95)", "frame ms (mean/p95)", "sixel KB", "kitty KB", "half KB");
    println!("{:<28} {:>6} {:>9} {:>19} {:>19} {:>10} {:>10} {:>10}", "", "", "ms", size_name(sizes[0]), sizes.get(1).map(|s| size_name(*s)).unwrap_or_default(), "per frame", "per frame", "per frame");
    let mut rows = Vec::new();
    for f in &files {
        match bench_one(f, frames, repeats, &sizes) {
            Ok(r) => {
                let s = &r["sizes"];
                let cell = |i: usize| s.get(i).map(|x| format!("{:.1} / {:.1}", x["mean_ms"].as_f64().unwrap_or(0.0), x["p95_ms"].as_f64().unwrap_or(0.0))).unwrap_or_default();
                let kb = |k: &str| r["bytes"][k].as_f64().unwrap_or(0.0) / 1024.0;
                println!(
                    "{:<28} {:>6} {:>9.1} {:>19} {:>19} {:>10.0} {:>10.0} {:>10.1}",
                    f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    r["ops"],
                    r["expand_ms"].as_f64().unwrap_or(0.0),
                    cell(0),
                    cell(1),
                    kb("sixel"),
                    kb("kitty"),
                    kb("halfblock")
                );
                rows.push(r);
            }
            Err(e) => {
                println!("{:<28} error: {e}", f.display());
                rows.push(json!({"file": f.display().to_string(), "error": e}));
            }
        }
    }
    let report = json!({
        "easel": env!("CARGO_PKG_VERSION"),
        "commit": git_commit(),
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "os": std::env::consts::OS,
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        "frames": frames,
        "repeats": repeats,
        "scenes": rows,
    });
    if cfg!(debug_assertions) {
        eprintln!("note: this is a debug build; benchmark with `cargo run --release -- bench`");
    }
    if let Some(p) = out {
        if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&p, serde_json::to_string_pretty(&report).expect("json")).map_err(|e| format!("{}: {e}", p.display()))?;
        println!("{}", p.display());
    }
    if let Some(p) = against {
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let base: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
        let worse = compare(&base, &report);
        if worse > 0 {
            return Err(format!("{worse} thing(s) got worse than {}", p.display()));
        }
    }
    Ok(())
}

/// Prints how `now` differs from `base`, scene by scene, and returns how many things got
/// worse. A time counts as changed only beyond the larger of `MIN_CHANGE` and twice the
/// noise either run measured between repeats of the same frame. Bytes are exact.
pub fn compare(base: &Value, now: &Value) -> usize {
    println!();
    println!("against {} ({}), now {}", base["commit"].as_str().unwrap_or("?"), base["profile"].as_str().unwrap_or("?"), now["commit"].as_str().unwrap_or("?"));
    for k in ["os", "cpus", "profile", "frames"] {
        if base[k] != now[k] {
            println!("warning: {k} differs ({} vs {}); times are not comparable", base[k], now[k]);
        }
    }
    let empty = vec![];
    let scenes = |r: &Value| r["scenes"].as_array().unwrap_or(&empty).clone();
    let (bs, ns) = (scenes(base), scenes(now));
    let mut tally = Tally::default();
    println!("{:<28} {:<12} {:>18} {:>8}  verdict (changes only)", "scene", "what", "before -> after", "change");
    for n in &ns {
        let file = n["file"].as_str().unwrap_or("?");
        let short = Path::new(file).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file.into());
        let Some(b) = bs.iter().find(|b| b["file"] == n["file"]) else {
            println!("{short:<28} new scene, nothing to compare");
            continue;
        };
        if n.get("error").is_some() || b.get("error").is_some() {
            println!("{short:<28} error before: {}, now: {}", b.get("error").is_some(), n.get("error").is_some());
            if n.get("error").is_some() && b.get("error").is_none() {
                tally.worse.push(format!("{short} fails to render"));
            }
            continue;
        }
        for (i, ns_) in n["sizes"].as_array().unwrap_or(&empty).iter().enumerate() {
            let size = ns_["size"].as_str().unwrap_or("?");
            let Some(bs_) = b["sizes"].as_array().and_then(|a| a.iter().find(|x| x["size"] == ns_["size"])) else { continue };
            let (before, after) = (bs_["mean_ms"].as_f64().unwrap_or(0.0), ns_["mean_ms"].as_f64().unwrap_or(0.0));
            let noise = bs_["noise"].as_f64().unwrap_or(0.0).max(ns_["noise"].as_f64().unwrap_or(0.0));
            let threshold = MIN_CHANGE.max(2.0 * noise);
            // Paired when both runs timed the same frames: the median of per-frame ratios
            // ignores a slow outlier frame and the frames' own differences.
            let paired = match (bs_["samples"].as_array(), ns_["samples"].as_array()) {
                (Some(x), Some(y)) if x.len() == y.len() && !x.is_empty() => {
                    let mut r: Vec<f64> = x.iter().zip(y).filter_map(|(a, b)| Some(b.as_f64()? / a.as_f64()?.max(1e-6))).collect();
                    r.sort_by(f64::total_cmp);
                    r.get(r.len() / 2).map(|m| before * m)
                }
                _ => None,
            };
            let budget = if i == 0 && before <= BUDGET_MS && after > BUDGET_MS {
                tally.worse.push(format!("{short} over the {BUDGET_MS} ms budget"));
                "  (now over budget)"
            } else {
                ""
            };
            tally.row(&short, size, before, paired.unwrap_or(after), threshold, " ms", budget);
        }
        for k in ["sixel", "kitty", "halfblock"] {
            let (before, after) = (b["bytes"][k].as_f64().unwrap_or(0.0), n["bytes"][k].as_f64().unwrap_or(0.0));
            tally.row(&short, &format!("{k} KB"), before / 1024.0, after / 1024.0, 0.01, "", "");
        }
    }
    let missing = bs.iter().filter(|b| !ns.iter().any(|n| n["file"] == b["file"])).count();
    if missing > 0 {
        println!("({missing} scene(s) in the baseline were not in this run)");
    }
    println!();
    println!("{} better, {} worse, {} the same", tally.better.len(), tally.worse.len(), tally.same);
    for w in &tally.worse {
        println!("  worse: {w}");
    }
    tally.worse.len()
}

#[derive(Default)]
struct Tally {
    better: Vec<String>,
    worse: Vec<String>,
    same: usize,
}

impl Tally {
    /// One line of the comparison; lower is better for everything `easel bench` measures.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, scene: &str, what: &str, before: f64, after: f64, threshold: f64, unit: &str, note: &str) {
        let change = if before > 0.0 { after / before - 1.0 } else { 0.0 };
        let verdict = if change.abs() <= threshold {
            self.same += 1;
            return; // only changes are printed
        } else if change < 0.0 {
            self.better.push(format!("{scene} {what}"));
            "better"
        } else {
            self.worse.push(format!("{scene} {what}"));
            "WORSE"
        };
        println!("{scene:<28} {what:<12} {:>18} {:>+7.1}%  {verdict}{note}", format!("{before:.1} -> {after:.1}{unit}"), change * 100.0);
    }
}

fn size_name((w, h): (u32, u32)) -> String {
    format!("{w}x{h}")
}

fn bench_one(path: &Path, frames: usize, repeats: usize, sizes: &[(u32, u32)]) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let t0 = Instant::now();
    let (script0, _) = load(&text)?;
    let expand_ms = ms(t0);
    let span = script0.end().max(4.0);
    let times: Vec<f64> = (0..frames).map(|k| (k as f64 + 0.5) / frames as f64 * span).collect();

    let mut per_size = Vec::new();
    let (mut sixel, mut kitty, mut half) = (0usize, 0usize, 0usize);
    let mut encode_ms = 0.0;
    for (i, &(w, h)) in sizes.iter().enumerate() {
        let mut anim = Animator::new(FsAssets { base: base.clone() });
        let mut script = script0.clone();
        let mut hb = encode::HalfBlock::new(160, 45);
        let mut update_ms = 0.0;
        let mut samples = Vec::with_capacity(frames);
        let mut spreads = Vec::with_capacity(frames);
        for &t in &times {
            let updating = Instant::now();
            script.run_to(&mut anim, t).map_err(|e| e.to_string())?;
            update_ms += ms(updating);
            // The same frame several times: its fastest time is the steadiest measure, and
            // the spread between repeats is the noise a comparison has to see past.
            let start = Instant::now();
            let frame = anim.frame(w, h);
            let mut times_ = vec![ms(start)];
            for _ in 1..repeats {
                let start = Instant::now();
                std::hint::black_box(anim.frame(w, h));
                times_.push(ms(start));
            }
            let lo = times_.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = times_.iter().copied().fold(0.0, f64::max);
            samples.push(lo);
            spreads.push(if lo > 0.0 { hi / lo - 1.0 } else { 0.0 });
            if i == 0 {
                // bytes for the first size: what a terminal of about that size receives
                let rgba = frame.to_rgba();
                let start = Instant::now();
                sixel += encode::sixel(&rgba, w, h).len();
                kitty += encode::kitty(&rgba, w, h).len();
                encode_ms += ms(start);
                let small = anim.frame(160, 90).to_rgba();
                half += hb.frame(&small, 0).len();
            }
        }
        let in_order: Vec<f64> = samples.iter().map(|&v| round(v)).collect();
        samples.sort_by(f64::total_cmp);
        spreads.sort_by(f64::total_cmp);
        let mean = samples.iter().sum::<f64>() / samples.len() as f64;
        let p95 = samples[((samples.len() as f64 * 0.95).ceil() as usize).min(samples.len()) - 1];
        let noise = if repeats > 1 { spreads[spreads.len() / 2] } else { 0.0 };
        per_size.push(json!({
            "size": size_name((w, h)), "mean_ms": round(mean), "p95_ms": round(p95), "max_ms": round(*samples.last().unwrap()),
            "noise": (noise * 1000.0).round() / 1000.0, "samples": in_order,
            "mean_update_ms": round(update_ms / frames as f64), "mean_update_and_render_ms": round(mean + update_ms / frames as f64),
        }));
    }
    let n = frames as f64;
    Ok(json!({
        "file": path.display().to_string().replace('\\', "/"),
        "ops": script_len(&text),
        "seconds": round(script0.end()),
        "expand_ms": round(expand_ms),
        "sizes": per_size,
        "bytes": {"sixel": (sixel as f64 / n).round(), "kitty": (kitty as f64 / n).round(), "halfblock": (half as f64 / n).round()},
        "encode_ms": round(encode_ms / n),
    }))
}

fn script_len(text: &str) -> usize {
    easel_engine::Engine::new().expand_script(text).map(|o| o.len()).unwrap_or(0)
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn git_commit() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}
