//! rexviz binary: CLI, socket server and skill installer.
//!
//! M1 has one command, `render`: turn a scene file into a PNG and print warnings.
//! The socket server, live updates and the skill arrive in later milestones.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rexviz_core::{Assets, Renderer, Scene};

const USAGE: &str = "usage:
  rexviz render <scene.json | -> [-o out.png] [--size WxH] [--summary]
      Render a scene to PNG (default: <scene>.png, 800x450).
      --summary prints the plain-text scene summary instead of rendering.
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

fn render(args: &[String]) -> Result<(), String> {
    let mut input = None;
    let mut out = None;
    let mut size = (800u32, 450u32);
    let mut summary = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--out" => out = Some(PathBuf::from(it.next().ok_or("-o needs a path")?)),
            "--size" => size = parse_size(it.next().ok_or("--size needs WxH")?)?,
            "--summary" => summary = true,
            s if input.is_none() => input = Some(s.to_string()),
            s => return Err(format!("unexpected argument \"{s}\"\n{USAGE}")),
        }
    }
    let input = input.ok_or(format!("render needs a scene file\n{USAGE}"))?;
    let (json, base) = if input == "-" {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut s).map_err(|e| e.to_string())?;
        (s, std::env::current_dir().map_err(|e| e.to_string())?)
    } else {
        let p = Path::new(&input);
        let s = std::fs::read_to_string(p).map_err(|e| format!("{input}: {e}"))?;
        (s, p.parent().map(Path::to_path_buf).unwrap_or_default())
    };
    let scene = Scene::parse(&json).map_err(|e| format!("{input}: {e}"))?;
    if summary {
        print!("{}", scene.summary());
        return Ok(());
    }
    let out = out.unwrap_or_else(|| {
        if input == "-" {
            PathBuf::from("scene.png")
        } else {
            Path::new(&input).with_extension("png")
        }
    });
    let frame = Renderer::new(FsAssets { base }).render(&scene, size.0, size.1);
    for w in &frame.warnings {
        eprintln!("warning: {w}");
    }
    frame.pixmap.save_png(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("{}", out.display());
    Ok(())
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
