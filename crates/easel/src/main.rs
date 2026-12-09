//! easel binary: the command line.
//!
//! `render` turns a scene or op script into a PNG at any moment, or into an animated PNG;
//! `play` shows it live in the terminal and takes ops from `send` (see `live`); `expand`
//! prints the plain ops the engine's shorthand becomes (see `easel-engine`); `setup`
//! prepares the terminal application (see `easel-host`).

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use easel_scene::gfx::Canvas;
use easel_engine::Engine;
use easel_scene::{Animator, Assets, Reply, Script};
use easel_host::Host;
use easel_term::{Backend, Key, Terminal};

mod bench;
mod check;
mod examples;
mod live;
mod open;

const USAGE: &str = "usage:
  easel render <file | -> [options]
      <file> is a JavaScript drawing (.js), a scene (.json), or timed ops (.jsonl).
      -o, --out PATH    output PNG (default: <file>.png)
      --size WxH        output size in pixels (default 800x450)
      --at S            render the moment S seconds in (default 0)
      --frames N        write an animated PNG of N frames, starting at --at
      --fps F           frames per second for --frames (default 30)
      --summary         print the plain-text state at that moment instead of rendering
  easel open [file] [--name NAME] [--host rex|ghostty]
      Open or reuse a sibling viewer and print its name for send --to.
      Rex: --session SESSION_ID --block BLOCK_ID (interactive defaults require a verified source pane).
      Ghostty/macOS: --surface SURFACE_ID or --surface focused.
  easel prompt [request words...]
      Print the self-contained scene-writing instructions for a fresh agent.
  easel example [name]
      List the bundled shaded sketches or print one as editable JavaScript.
  easel play [file | --example NAME] [options]
      Show a scene or script live in this terminal (Sixel, Kitty graphics, or
      coloured half-blocks), and take ops from `easel send` while it runs.
      With no file, start empty and wait for ops. Keys: q quit, space pause, r restart.
      --frames N        exit after flushing N terminal frames
      --name NAME       session name for `send` (default \"default\")
      --fps F           frames per second (default 15 for images, 30 for half-blocks)
      --backend B       auto, sixel, kitty or halfblock (default auto)
  easel expand <file | ->
      Print the plain ops a file becomes, one per line with its \"at\" time: the
      engine's let, defs, layout, \"@id.side\" pins, links, story and focus expanded.
  easel check <file> [--json] [--sheet out.png] [--seconds N] [--staged]
      Plain checks: it loads, renders without warnings, moves, has no blank frames,
      and renders in under 33 ms at 800x450. --sheet writes 8 stills in a grid.
      Exits non-zero if any check fails.
  easel bench [files...] [--frames N] [--sizes WxH,..] [--out report.json]
      Time rendering and count bytes per frame for each backend (default: the
      scenes in ./examples). Build with --release for real numbers.
  easel send [ops...] [--to NAME]
      Stream JSON objects from stdin (or -) to a running viewer, with one reply per op.
      Each complete object is sent immediately, including multi-line objects.
      Positional ops are checked for valid JSON as a batch. Exits non-zero if any op fails.
  easel setup [--remove]
      Set up the terminal application (or undo it). Windows Terminal: adds an
      \"easel\" profile whose cells are exactly 10x20 pixels, so Sixel frames show
      1:1 instead of being resampled (blurred). Open it with: wt -p easel
  easel --version";

/// Image sources are paths relative to the scene file's folder (or absolute).
pub(crate) struct FsAssets {
    pub(crate) base: PathBuf,
}

impl Assets for FsAssets {
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.base.join(src))
    }
}

/// Set up (or with `--remove`, undo) the terminal application easel draws in.
fn setup(args: &[String]) -> Result<String, String> {
    let remove = match args {
        [] => false,
        [a] if a == "--remove" => true,
        _ => return Err("setup takes no arguments except --remove".into()),
    };
    let host = Host::detect()
        .or_else(Host::default_for_platform)
        .ok_or("this terminal needs no setup (easel only sets up Windows Terminal so far)")?;
    if remove {
        host.remove()
    } else {
        host.setup()
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("prompt") => {
            println!("{}", include_str!("../../../docs/cold-prompt.txt").trim_end());
            if args.len() > 1 { println!("\nRequest: {}", args[1..].join(" ")); }
            ExitCode::SUCCESS
        }
        Some("example") => match examples::print(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => { eprintln!("easel: {e}"); ExitCode::FAILURE }
        },
        Some("render") => match render(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("easel: {e}");
                ExitCode::FAILURE
            }
        },
        Some("open") => match open::open(&args[1..]) {
            Ok(name) => { println!("{name}"); ExitCode::SUCCESS }
            Err(e) => { eprintln!("easel: {e}"); ExitCode::FAILURE }
        },
        Some("play") => match play(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("easel: {e}");
                ExitCode::FAILURE
            }
        },
        Some("setup") => match setup(&args[1..]) {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("easel: {e}");
                ExitCode::FAILURE
            }
        },
        Some("bench") => match bench::run(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("easel: {e}");
                ExitCode::FAILURE
            }
        },
        Some("check") => match check::run(&args[1..]) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("easel: {e}");
                ExitCode::FAILURE
            }
        },
        Some("expand") => match expand(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("easel: {e}");
                ExitCode::FAILURE
            }
        },
        Some("send") => match send(&args[1..]) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("easel: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--version" | "-V") => {
            println!("easel {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("easel: unknown command \"{other}\"\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

struct Opts {
    input: String,
    out: Option<PathBuf>,
    size: (u32, u32),
    at: f64,
    frames: Option<u32>,
    fps: f64,
    summary: bool,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { input: String::new(), out: None, size: (800, 450), at: 0.0, frames: None, fps: 30.0, summary: false };
    let mut input = None;
    let mut it = args.iter();
    let num = |v: Option<&String>, flag: &str| -> Result<f64, String> {
        v.ok_or(format!("{flag} needs a value"))?
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .ok_or(format!("{flag} needs a non-negative number"))
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--out" => o.out = Some(PathBuf::from(it.next().ok_or("-o needs a path")?)),
            "--size" => o.size = parse_size(it.next().ok_or("--size needs WxH")?)?,
            "--at" => o.at = num(it.next(), "--at")?,
            "--frames" => o.frames = Some((num(it.next(), "--frames")? as u32).clamp(1, 3600)),
            "--fps" => o.fps = num(it.next(), "--fps")?.clamp(1.0, 240.0),
            "--summary" => o.summary = true,
            s if input.is_none() && (s == "-" || !s.starts_with('-')) => input = Some(s.to_string()),
            s => return Err(format!("unexpected argument \"{s}\"\n{USAGE}")),
        }
    }
    o.input = input.ok_or(format!("render needs a scene or script file\n{USAGE}"))?;
    Ok(o)
}

fn render(args: &[String]) -> Result<(), String> {
    let o = parse_opts(args)?;
    let (text, base) = if o.input == "-" {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut s).map_err(|e| e.to_string())?;
        (s, std::env::current_dir().map_err(|e| e.to_string())?)
    } else {
        let p = Path::new(&o.input);
        let s = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", o.input))?;
        (s, p.parent().map(Path::to_path_buf).unwrap_or_default())
    };
    let input = &o.input;
    let (mut script, _) = load(&text).map_err(|e| format!("{input}: {e}"))?;
    let mut anim = Animator::new(FsAssets { base });
    script.run_to(&mut anim, o.at).map_err(|e| format!("{input}: {e}"))?;

    if o.summary {
        print!("{}", anim.summary());
        return Ok(());
    }
    for w in anim.warnings() {
        eprintln!("warning: {w}");
    }
    let out = o.out.clone().unwrap_or_else(|| if o.input == "-" { PathBuf::from("scene.png") } else { Path::new(&o.input).with_extension("png") });
    match o.frames {
        None => anim.frame(o.size.0, o.size.1).save_png(&out).map_err(|e| format!("{}: {e}", out.display()))?,
        Some(n) => {
            let mut frames = Vec::with_capacity(n as usize);
            for i in 0..n {
                script.run_to(&mut anim, o.at + i as f64 / o.fps).map_err(|e| format!("{input}: {e}"))?;
                frames.push(anim.frame(o.size.0, o.size.1));
            }
            write_apng(&out, &frames, o.fps).map_err(|e| format!("{}: {e}", out.display()))?;
        }
    }
    for l in &anim.log {
        eprintln!("warning: {l}");
    }
    println!("{}", out.display());
    Ok(())
}

fn play(args: &[String]) -> Result<(), String> {
    let (mut input, mut fps, mut force) = (None, None, None);
    let mut example = None;
    let mut frames_left: Option<u32> = None;
    let mut name = "default".to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--example" if example.is_none() => example = Some(it.next().ok_or("--example needs a name")?),
            "--fps" => {
                let v = it.next().and_then(|v| v.parse::<f64>().ok()).filter(|n| n.is_finite() && *n > 0.0);
                fps = Some(v.ok_or("--fps needs a positive number")?.clamp(1.0, 120.0));
            }
            "--frames" => {
                frames_left = Some(it.next().and_then(|s| s.parse::<u32>().ok()).filter(|&n| n > 0).ok_or("--frames needs a positive integer")?);
            }
            "--backend" => {
                let b = it.next().ok_or("--backend needs a value")?;
                force = match b.as_str() {
                    "auto" => None,
                    s => Some(Backend::parse(s).ok_or(format!("unknown backend \"{s}\" (auto, sixel, kitty, halfblock)"))?),
                };
            }
            "--name" => name = it.next().ok_or("--name needs a value")?.clone(),
            s if input.is_none() && !s.starts_with('-') => input = Some(s.to_string()),
            s => return Err(format!("unexpected argument \"{s}\"
{USAGE}")),
        }
    }
    let (source, base, label) = match (&input, example) {
        (Some(_), Some(_)) => return Err("choose a scene file or a bundled example".into()),
        (None, Some(id)) => (examples::source(id)?.to_string(), PathBuf::new(), id.clone()),
        (Some(input), None) => {
            let path = Path::new(input);
            let text = std::fs::read_to_string(path).map_err(|e| format!("{input}: {e}"))?;
            let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(input.clone());
            (text, path.parent().map(Path::to_path_buf).unwrap_or_default(), label)
        }
        (None, None) => (String::new(), std::env::current_dir().unwrap_or_default(), "live".to_string()),
    };
    let fresh = || seed_viewer(&source, &base).map_err(|e| format!("{label}: {e}"));
    let (mut anim, mut script, mut engine) = fresh()?;
    let server = live::Server::start(&name)?;
    let mut snapshots = 0u32;

    let mut term = Terminal::open(force).map_err(|e| format!("terminal: {e}"))?;
    let fps = fps.unwrap_or(if term.backend() == Backend::HalfBlock { 30.0 } else { 15.0 });
    let tick = Duration::from_secs_f64(1.0 / fps);
    let (mut t, mut paused, mut dirty) = (0.0f64, false, true);
    let mut error: Option<String> = None;
    let mut last = Instant::now();
    let mut frame_ms = 0.0f64;
    loop {
        let frame_start = Instant::now();
        for k in term.keys() {
            match k {
                Key::Quit => return Ok(()),
                Key::Pause => paused = !paused,
                Key::Restart => {
                    (anim, script, engine) = fresh()?;
                    (t, error) = (0.0, None);
                }
                Key::Other(_) => continue,
            }
            dirty = true;
        }
        dirty |= term.poll_resize();
        while let Ok(req) = server.requests.try_recv() {
            let reply = match live_op(&mut engine, &mut anim, &mut script, &req.op) {
                Reply::Snapshot(p) => {
                    snapshots += 1;
                    let path = p.map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("easel-{}-{snapshots}.png", server.name)));
                    match anim.frame(1280, 720).save_png(&path) {
                        Ok(()) => Reply::Snapshot(Some(path.display().to_string())),
                        Err(e) => Reply::Err(format!("{}: {e}", path.display())),
                    }
                }
                r => r,
            };
            let _ = req.reply.send(reply.to_json());
            dirty = true;
        }
        let now = Instant::now();
        if !paused {
            t += now.duration_since(last).as_secs_f64();
        }
        last = now;
        let draw_start = Instant::now();
        let still = anim.is_settled() && script.done();
        if error.is_none() {
            if let Err(e) = script.run_to_with(&mut anim, t, |next| engine = *next) {
                error = Some(e.to_string());
                dirty = true;
            }
        }
        if frames_left.is_some() || dirty || !(still && anim.is_settled() && script.done()) {
            let (w, h) = term.frame_px();
            if let Some(log) = std::env::var_os("EASEL_LOG") {
                use std::io::Write as _;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                    let _ = writeln!(f, "cells={:?} cell_px={:?} area_px={:?} frame={w}x{h} ms={frame_ms:.1}", term.size(), term.caps.cell_px, term.caps.area_px);
                }
            }
            let frame = anim.frame(w, h);
            let state = match (&error, paused) {
                (Some(e), _) => format!("error: {e}"),
                (None, true) => "paused".to_string(),
                (None, false) if anim.is_settled() && script.done() => "settled".to_string(),
                _ => "playing".to_string(),
            };
            let status = format!(" easel · {label} · {t:.1}s · {state} · {} {w}x{h} {frame_ms:.0}ms · send --to {} · q quit  space pause  r restart", term.backend().name(), server.name);
            term.draw(&frame.to_rgba(), frame.width(), frame.height(), &status).map_err(|e| format!("terminal: {e}"))?;
            if let Some(n) = &mut frames_left {
                *n -= 1;
                if *n == 0 { return error.map_or(Ok(()), Err); }
            }
            // render + encode + write, shown on the next frame's status line
            frame_ms = frame_ms * 0.8 + draw_start.elapsed().as_secs_f64() * 1000.0 * 0.2;
            dirty = false;
        }
        if let Some(rest) = tick.checked_sub(frame_start.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

/// Read a script through the engine: its shorthand becomes plain timed ops.
pub(crate) fn load(text: &str) -> Result<(Script, Engine), String> {
    load_script(text)
}

fn load_script<T>(text: &str) -> Result<(Script<T>, Engine), String> {
    let mut engine = Engine::new();
    let ops = engine.expand_script(text)?;
    Ok((Script::with_state(ops).map_err(|e| e.to_string())?, engine))
}

type LiveScript = Script<Box<Engine>>;

fn seed_viewer(source: &str, base: &Path) -> Result<(Animator, LiveScript, Engine), String> {
    let (mut script, engine) = load_script(source)?;
    let mut anim = Animator::new(FsAssets { base: base.to_owned() });
    script.run_to(&mut anim, 0.0).map_err(|e| e.to_string())?;
    Ok((anim, script, engine))
}

/// A live op from `send`: expanded by the engine, applied now, and anything it timed for
/// later (a story's steps) scheduled on the script.
fn live_op(engine: &mut Engine, anim: &mut Animator, script: &mut LiveScript, line: &str) -> Reply {
    let v = match serde_json::from_str::<serde_json::Value>(line) {
        Ok(v) => v,
        Err(_) => return anim.apply(line),
    };
    let now = anim.clock();
    let replaces = v["op"] == "scene" || v["op"] == "sketch" || (v.get("op").is_none() && v.get("nodes").is_some());
    let mut replacement = replaces.then(|| Box::new(engine.for_replacement()));
    let ops = match replacement.as_deref_mut().unwrap_or(engine).expand(v, Some(now)) {
        Ok(ops) => ops,
        Err(e) => return Reply::Err(e),
    };
    let mut reply = Reply::Ok;
    for (at, op) in ops {
        if at <= now + 1e-9 {
            let r = anim.apply_value(op);
            if !r.is_ok() {
                return r;
            }
            if let Some(next) = replacement.take() { *engine = *next; }
            reply = r;
        } else {
            script.push_with(at, op, replacement.take());
        }
    }
    reply
}

fn expand(args: &[String]) -> Result<(), String> {
    let [input] = args else { return Err(format!("expand takes one file (or - for stdin)
{USAGE}")) };
    let text = if input == "-" {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut s).map_err(|e| e.to_string())?;
        s
    } else {
        std::fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?
    };
    let ops = Engine::new().expand_script(&text).map_err(|e| format!("{input}: {e}"))?;
    for op in ops {
        println!("{op}");
    }
    Ok(())
}

fn send(args: &[String]) -> Result<bool, String> {
    let mut to = "default".to_string();
    let mut ops = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--to" => to = it.next().ok_or("--to needs a session name")?.clone(),
            s => ops.push(s.to_string()),
        }
    }
    if ops.is_empty() || ops == ["-"] {
        live::send_stream(&to, std::io::stdin().lock())
    } else {
        live::send_batch(&to, &ops.join("\n"))
    }
}

/// Write frames as an animated PNG that loops forever.
fn write_apng(path: &Path, frames: &[Canvas], fps: f64) -> Result<(), String> {
    let (w, h) = (frames[0].width(), frames[0].height());
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_animated(frames.len() as u32, 0).map_err(|e| e.to_string())?;
    let (num, den) = if fps.fract() == 0.0 { (1, fps as u16) } else { ((1000.0 / fps).round() as u16, 1000) };
    enc.set_frame_delay(num, den).map_err(|e| e.to_string())?;
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    for f in frames {
        writer.write_image_data(&f.to_rgba()).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())
}

pub(crate) fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let bad = || format!("--size must look like 800x450 (got \"{s}\")");
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(bad)?;
    let (w, h) = (w.parse::<u32>().map_err(|_| bad())?, h.parse::<u32>().map_err(|_| bad())?);
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err(bad());
    }
    Ok((w, h))
}

#[cfg(test)]
mod viewer_tests {
    use super::*;

    #[test]
    fn seed_applies_initial_ops_and_reports_failures() {
        let bad = r#"{"op":"patch","id":"missing","fill":"red"}"#;
        assert!(seed_viewer(bad, Path::new(".")).err().unwrap().contains("missing"));
        let (anim, _, _) = seed_viewer(r#"{"layout":"graph","nodes":["broker"]}"#, Path::new(".")).unwrap();
        assert!(anim.summary().contains("broker rect"));
    }

    #[test]
    fn scene_state_commits_when_the_renderer_accepts_the_replacement() {
        let (mut anim, mut script, mut engine) = seed_viewer(r#"{"layout":"graph","nodes":["old"]}"#, Path::new(".")).unwrap();
        let pin = r#"{"op":"add","type":"circle","id":"p","r":2,"at":"@old.top"}"#;
        let invalid = r#"{"layout":"graph","nodes":[{"id":"broken","fill":"not-a-color"}]}"#;
        assert!(!live_op(&mut engine, &mut anim, &mut script, invalid).is_ok());
        let scheduled = r#"{"layout":"graph","at":3,"nodes":["new"]}"#;
        assert!(live_op(&mut engine, &mut anim, &mut script, scheduled).is_ok());
        assert!(live_op(&mut engine, &mut anim, &mut script, pin).is_ok());
        script.run_to_with(&mut anim, 3.0, |next| engine = *next).unwrap();
        assert!(anim.summary().contains("new rect"));
        assert!(live_op(&mut engine, &mut anim, &mut script, &pin.replace("@old", "@new")).is_ok());
    }
}
