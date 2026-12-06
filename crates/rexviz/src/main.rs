//! rexviz binary: CLI, socket server and skill installer.
//!
//! So far: `render` turns a scene or op script into a PNG at any moment of its animation,
//! or into an animated PNG. The socket server, live updates and the skill come later.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rexviz_core::anim::Script;
use rexviz_core::{Animator, Assets, Pixmap, Renderer, Scene};

const USAGE: &str = "usage:
  rexviz render <file | -> [options]
      <file> is a scene (.json) or a script of ops (.jsonl, each op may have \"at\": ms).
      -o, --out PATH    output PNG (default: <file>.png)
      --size WxH        output size in pixels (default 800x450)
      --frame N         render frame N (default 0)
      --at MS           render the moment MS milliseconds in (instead of --frame)
      --frames N        write an animated PNG of N frames
      --fps F           frames per second for --frame/--frames (default 30)
      --seed S          seed for emitter jitter (default 0); same seed, same frames
      --summary         print the plain-text state at that moment instead of rendering
  rexviz --version";

/// Image sources are paths relative to the scene file's folder (or absolute).
struct FsAssets {
    base: PathBuf,
}

impl Assets for FsAssets {
    fn read(&self, src: &str) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.base.join(src))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("render") => match render(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("rexviz: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--version" | "-V") => {
            println!("rexviz {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("rexviz: unknown command \"{other}\"\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

struct Opts {
    input: String,
    out: Option<PathBuf>,
    size: (u32, u32),
    frame: Option<u32>,
    at: Option<f64>,
    frames: Option<u32>,
    fps: f64,
    seed: u64,
    summary: bool,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { input: String::new(), out: None, size: (800, 450), frame: None, at: None, frames: None, fps: 30.0, seed: 0, summary: false };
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
            "--frame" => o.frame = Some(num(it.next(), "--frame")? as u32),
            "--at" => o.at = Some(num(it.next(), "--at")?),
            "--frames" => o.frames = Some((num(it.next(), "--frames")? as u32).clamp(1, 3600)),
            "--fps" => o.fps = num(it.next(), "--fps")?.clamp(1.0, 240.0),
            "--seed" => o.seed = num(it.next(), "--seed")? as u64,
            "--summary" => o.summary = true,
            s if input.is_none() && (s == "-" || !s.starts_with('-')) => input = Some(s.to_string()),
            s => return Err(format!("unexpected argument \"{s}\"\n{USAGE}")),
        }
    }
    o.input = input.ok_or(format!("render needs a scene or script file\n{USAGE}"))?;
    if o.frame.is_some() && o.at.is_some() {
        return Err("give --frame or --at, not both".into());
    }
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
    let mut script = Script::parse(&text).map_err(|e| format!("{input}: {e}"))?;
    let mut anim = Animator::new(Scene::default(), o.seed);
    let step = 1000.0 / o.fps;

    // move to the requested moment
    script.apply_due(&mut anim).map_err(|e| format!("{input}: {e}"))?;
    match (o.frame, o.at) {
        (_, Some(ms)) => {
            let whole = (ms / step).floor() as u32;
            script.run_to_frame(&mut anim, whole, step).map_err(|e| format!("{input}: {e}"))?;
            anim.advance(ms - whole as f64 * step);
            script.apply_due(&mut anim).map_err(|e| format!("{input}: {e}"))?;
        }
        (Some(n), None) => script.run_to_frame(&mut anim, n, step).map_err(|e| format!("{input}: {e}"))?,
        (None, None) => {}
    }

    if o.summary {
        print!("{}", anim.summary());
        return Ok(());
    }
    let out = o.out.clone().unwrap_or_else(|| {
        if o.input == "-" {
            PathBuf::from("scene.png")
        } else {
            Path::new(&o.input).with_extension("png")
        }
    });
    let mut renderer = Renderer::new(FsAssets { base });
    let mut warned = false;
    let mut draw = |anim: &Animator| {
        let f = renderer.render(&anim.frame(), o.size.0, o.size.1);
        if !warned {
            for w in &f.warnings {
                eprintln!("warning: {w}");
            }
            warned = true;
        }
        f.pixmap
    };

    match o.frames {
        None => {
            draw(&anim).save_png(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        }
        Some(n) => {
            let mut frames = Vec::with_capacity(n as usize);
            for i in 0..n {
                if i > 0 {
                    script.run_to_frame(&mut anim, 1, step).map_err(|e| format!("{input}: {e}"))?;
                }
                frames.push(draw(&anim));
            }
            write_apng(&out, &frames, o.fps).map_err(|e| format!("{}: {e}", out.display()))?;
        }
    }
    println!("{}", out.display());
    Ok(())
}

/// Write frames as an animated PNG that loops forever.
fn write_apng(path: &Path, frames: &[Pixmap], fps: f64) -> Result<(), String> {
    let (w, h) = (frames[0].width(), frames[0].height());
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_animated(frames.len() as u32, 0).map_err(|e| e.to_string())?;
    // delay as a fraction of a second: 1000/fps ms, kept exact for whole-number fps
    let (num, den) = if fps.fract() == 0.0 { (1, fps as u16) } else { ((1000.0 / fps).round() as u16, 1000) };
    enc.set_frame_delay(num, den).map_err(|e| e.to_string())?;
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    for f in frames {
        let mut rgba = Vec::with_capacity(f.data().len());
        for p in f.pixels() {
            let c = p.demultiply();
            rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let bad = || format!("--size must look like 800x450 (got \"{s}\")");
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(bad)?;
    let (w, h) = (w.parse::<u32>().map_err(|_| bad())?, h.parse::<u32>().map_err(|_| bad())?);
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err(bad());
    }
    Ok((w, h))
}
