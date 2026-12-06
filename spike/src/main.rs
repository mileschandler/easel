//! rexviz M0 spike.
//!
//! Answers the M0 questions from docs/HANDOFF.md for whatever terminal it runs in:
//!   probe      what the terminal says it supports (DA1, Kitty graphics, sync output, sizes)
//!   kitty      animate a test image with Kitty graphics, replacing it in place, then delete it
//!   sixel      the same with Sixel
//!   halfblock  the same with truecolor half-blocks, diffing cells
//!   all        probe, then each backend in turn
//!   split      open a pane beside this one (WT, WezTerm, kitty, tmux) running `halfblock`
//!
//! Every mode appends one JSON line of results to --log (default spike-results.jsonl).

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const ESC: &str = "\x1b";
const SYNC_ON: &str = "\x1b[?2026h";
const SYNC_OFF: &str = "\x1b[?2026l";

struct Args {
    mode: String,
    seconds: f64,
    fps: Option<f64>,
    hold: f64,
    width: u32,
    height: u32,
    log: String,
}

fn parse_args() -> Args {
    let mut a = Args {
        mode: "all".into(),
        seconds: 5.0,
        fps: None,
        hold: 4.0,
        width: 480,
        height: 270,
        log: "spike-results.jsonl".into(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| die(&format!("{arg} needs a value")));
        match arg.as_str() {
            "--seconds" => a.seconds = val().parse().unwrap_or_else(|_| die("bad --seconds")),
            "--fps" => a.fps = Some(val().parse().unwrap_or_else(|_| die("bad --fps"))),
            "--hold" => a.hold = val().parse().unwrap_or_else(|_| die("bad --hold")),
            "--width" => a.width = val().parse().unwrap_or_else(|_| die("bad --width")),
            "--height" => a.height = val().parse().unwrap_or_else(|_| die("bad --height")),
            "--log" => a.log = val(),
            "-h" | "--help" => {
                println!("usage: rexviz-spike [probe|kitty|sixel|halfblock|all|split] [--seconds S] [--fps F] [--hold S] [--width PX] [--height PX] [--log FILE]");
                std::process::exit(0);
            }
            m if !m.starts_with('-') => a.mode = m.into(),
            other => die(&format!("unknown flag {other}")),
        }
    }
    a
}

fn die(msg: &str) -> ! {
    eprintln!("rexviz-spike: {msg}");
    std::process::exit(2);
}

fn main() {
    let args = parse_args();
    let _console = console::Guard::enable_vt();
    match args.mode.as_str() {
        "probe" => {
            let p = probe();
            print_probe(&p);
            log(&args, "probe", &p.to_json());
            pause(args.hold);
        }
        "kitty" | "sixel" | "halfblock" => {
            run_backend(&args, &args.mode);
        }
        "all" => {
            let p = probe();
            print_probe(&p);
            log(&args, "probe", &p.to_json());
            pause(args.hold);
            for b in ["halfblock", "kitty", "sixel"] {
                run_backend(&args, b);
            }
        }
        "split" => split(&args),
        m => die(&format!("unknown mode {m}")),
    }
}

fn pause(secs: f64) {
    std::thread::sleep(Duration::from_secs_f64(secs.max(0.0)));
}

// ---------------------------------------------------------------- test image

/// Test pattern: gradient background, a moving circle and a row of "packets" sliding along a line.
fn render(w: u32, h: u32, t: f64) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let (wf, hf) = (w as f64, h as f64);
    let cx = wf * (0.5 + 0.38 * (t * 1.7).sin());
    let cy = hf * 0.40;
    let r = hf * 0.18;
    let line_y = hf * 0.80;
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (x as f64 + 0.5, y as f64 + 0.5);
            let mut c = [
                (40.0 + 120.0 * xf / wf) as u8,
                (30.0 + 90.0 * yf / hf) as u8,
                // static background, like a real diagram: only the circle and packets move
                (90.0 + 60.0 * (xf / wf * 3.0).sin()) as u8,
            ];
            let d = ((xf - cx).powi(2) + (yf - cy).powi(2)).sqrt();
            if d < r {
                c = [245, 245, 240];
            } else if d < r + 3.0 {
                c = [20, 20, 30];
            }
            if (yf - line_y).abs() < 1.5 {
                c = [200, 200, 210];
            }
            // packets: 5 squares moving right along the line
            for k in 0..5 {
                let px_x = ((t * 0.25 + k as f64 / 5.0).fract()) * wf;
                if (xf - px_x).abs() < hf * 0.035 && (yf - line_y).abs() < hf * 0.035 {
                    c = [255, 190, 40];
                }
            }
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    px
}

// ---------------------------------------------------------------- encoders

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// One Kitty graphics frame: raw RGBA, fixed image id 1 and placement id 1, cursor not moved.
/// Re-sending the same i/p pair replaces the image in place.
fn kitty_frame(rgba: &[u8], w: u32, h: u32) -> String {
    let b64 = base64(rgba);
    let chunks: Vec<&[u8]> = b64.as_bytes().chunks(4096).collect();
    let mut out = String::with_capacity(b64.len() + chunks.len() * 16 + 64);
    for (i, c) in chunks.iter().enumerate() {
        let more = (i + 1 < chunks.len()) as u8;
        if i == 0 {
            let _ = write!(out, "{ESC}_Ga=T,f=32,s={w},v={h},i=1,p=1,q=2,C=1,m={more};");
        } else {
            let _ = write!(out, "{ESC}_Gm={more};");
        }
        out.push_str(std::str::from_utf8(c).unwrap());
        out.push_str("\x1b\\");
    }
    out
}

fn kitty_delete() -> String {
    format!("{ESC}_Ga=d,d=I,i=1,q=2{ESC}\\")
}

/// One Sixel frame, quantized to a 6x6x6 colour cube, run-length encoded.
fn sixel_frame(rgba: &[u8], w: u32, h: u32) -> String {
    let (w, h) = (w as usize, h as usize);
    let q = |v: u8| (v as u32 * 5 + 127) / 255;
    let idx: Vec<u8> = rgba
        .chunks(4)
        .map(|p| (q(p[0]) * 36 + q(p[1]) * 6 + q(p[2])) as u8)
        .collect();
    let mut used = [false; 216];
    for &i in &idx {
        used[i as usize] = true;
    }
    let mut out = String::with_capacity(w * h / 2);
    let _ = write!(out, "{ESC}P0;1;0q\"1;1;{w};{h}");
    for (i, _) in used.iter().enumerate().filter(|(_, u)| **u) {
        let (r, g, b) = (i / 36, i / 6 % 6, i % 6);
        let _ = write!(out, "#{i};2;{};{};{}", r * 20, g * 20, b * 20);
    }
    for band in (0..h).step_by(6) {
        let rows = (h - band).min(6);
        let mut in_band = [false; 216];
        for r in 0..rows {
            for &i in &idx[(band + r) * w..(band + r + 1) * w] {
                in_band[i as usize] = true;
            }
        }
        let mut first = true;
        for c in (0..216).filter(|c| in_band[*c]) {
            if !first {
                out.push('$');
            }
            first = false;
            let _ = write!(out, "#{c}");
            let (mut run_ch, mut run) = ('?', 0usize);
            let flush = |out: &mut String, ch: char, n: usize| {
                if n > 3 {
                    let _ = write!(out, "!{n}{ch}");
                } else {
                    for _ in 0..n {
                        out.push(ch);
                    }
                }
            };
            for x in 0..w {
                let mut bits = 0u8;
                for r in 0..rows {
                    if idx[(band + r) * w + x] as usize == c {
                        bits |= 1 << r;
                    }
                }
                let ch = (63 + bits) as char;
                if ch == run_ch {
                    run += 1;
                } else {
                    flush(&mut out, run_ch, run);
                    run_ch = ch;
                    run = 1;
                }
            }
            // trailing empty sixels add nothing; drop them
            if run_ch != '?' {
                flush(&mut out, run_ch, run);
            }
        }
        out.push('-');
    }
    out.push_str("\x1b\\");
    out
}

/// Half-block renderer with a cell diff: only changed cells are written.
struct HalfBlock {
    cols: u32,
    rows: u32,
    prev: Vec<Option<([u8; 3], [u8; 3])>>,
}

impl HalfBlock {
    fn new(cols: u32, rows: u32) -> Self {
        HalfBlock { cols, rows, prev: vec![None; (cols * rows) as usize] }
    }

    fn frame(&mut self, rgba: &[u8], origin_row: u32) -> String {
        let mut out = String::new();
        let mut last_pos: Option<(u32, u32)> = None;
        let mut last_col: Option<([u8; 3], [u8; 3])> = None;
        let w = self.cols;
        for cy in 0..self.rows {
            for cx in 0..self.cols {
                let p = |y: u32| {
                    let i = ((y * w + cx) * 4) as usize;
                    [rgba[i], rgba[i + 1], rgba[i + 2]]
                };
                let cell = (p(cy * 2), p(cy * 2 + 1));
                let k = (cy * self.cols + cx) as usize;
                if self.prev[k] == Some(cell) {
                    continue;
                }
                self.prev[k] = Some(cell);
                if last_pos != Some((cx, cy)) {
                    let _ = write!(out, "{ESC}[{};{}H", origin_row + cy, cx + 1);
                }
                if last_col != Some(cell) {
                    let (t, b) = cell;
                    let _ = write!(
                        out,
                        "{ESC}[38;2;{};{};{};48;2;{};{};{}m",
                        t[0], t[1], t[2], b[0], b[1], b[2]
                    );
                    last_col = Some(cell);
                }
                out.push('▀');
                last_pos = Some((cx + 1, cy));
            }
        }
        if !out.is_empty() {
            out.push_str("\x1b[0m");
        }
        out
    }
}

// ---------------------------------------------------------------- backend runs

fn run_backend(args: &Args, backend: &str) {
    let fps = args.fps.unwrap_or(if backend == "halfblock" { 30.0 } else { 10.0 });
    let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
    let origin_row = 3u32;
    // half-blocks render at cell resolution: one column per pixel, two pixels per row
    let (w, h) = if backend == "halfblock" {
        let c = (cols as u32).min(120);
        let r = (rows as u32).saturating_sub(origin_row + 2).clamp(4, 40);
        (c, r * 2)
    } else {
        (args.width, args.height)
    };
    let mut hb = HalfBlock::new(w, h / 2);

    let mut stdout = io::stdout().lock();
    let _ = write!(stdout, "{ESC}[?25l{ESC}[2J{ESC}[H");
    let _ = write!(stdout, "rexviz-spike {backend}  {w}x{h}px  target {fps} fps  ({cols}x{rows} cells)");
    let _ = write!(stdout, "{ESC}[{origin_row};1H{ESC}7");
    let _ = stdout.flush();

    let start = Instant::now();
    let frame_dt = Duration::from_secs_f64(1.0 / fps);
    let (mut frames, mut bytes, mut encode) = (0u64, 0u64, Duration::ZERO);
    let (mut min_b, mut max_b) = (u64::MAX, 0u64);
    while start.elapsed().as_secs_f64() < args.seconds {
        let tick = Instant::now();
        let t = start.elapsed().as_secs_f64();
        let rgba = render(w, h, t);
        let body = match backend {
            "kitty" => format!("{ESC}8{}", kitty_frame(&rgba, w, h)),
            "sixel" => format!("{ESC}8{}", sixel_frame(&rgba, w, h)),
            _ => hb.frame(&rgba, origin_row),
        };
        encode += tick.elapsed();
        let status = format!(
            "{ESC}[2;1H{ESC}[2Kframe {frames:>4}  {:>7} bytes",
            body.len()
        );
        let frame = format!("{SYNC_ON}{body}{status}{SYNC_OFF}");
        let _ = stdout.write_all(frame.as_bytes());
        let _ = stdout.flush();
        frames += 1;
        let n = frame.len() as u64;
        bytes += n;
        min_b = min_b.min(n);
        max_b = max_b.max(n);
        if let Some(rest) = frame_dt.checked_sub(tick.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let _ = write!(stdout, "{ESC}[2;1H{ESC}[2KHOLD: final frame should be visible once, in place");
    let _ = stdout.flush();
    pause(args.hold);

    // cleanup
    if backend == "kitty" {
        let _ = stdout.write_all(kitty_delete().as_bytes());
    }
    let _ = write!(stdout, "{ESC}[2J{ESC}[H{ESC}[?25h");
    let _ = writeln!(stdout, "rexviz-spike {backend}: cleaned up. Screen should be empty apart from this text.");
    let _ = stdout.flush();
    drop(stdout);

    let fields = format!(
        "\"frames\":{frames},\"seconds\":{elapsed:.2},\"fps\":{:.1},\"target_fps\":{fps},\"w\":{w},\"h\":{h},\"cols\":{cols},\"rows\":{rows},\"bytes\":{bytes},\"bytes_per_frame_avg\":{},\"bytes_per_frame_min\":{min_b},\"bytes_per_frame_max\":{max_b},\"kbps\":{:.0},\"encode_ms_avg\":{:.2}",
        frames as f64 / elapsed,
        bytes / frames.max(1),
        bytes as f64 * 8.0 / 1000.0 / elapsed,
        encode.as_secs_f64() * 1000.0 / frames.max(1) as f64,
    );
    log(args, backend, &fields);
    pause(args.hold);
}

// ---------------------------------------------------------------- probe

#[derive(Default)]
struct Probe {
    raw: String,
    da1: Option<String>,
    sixel: bool,
    kitty: bool,
    sync_2026: Option<u8>,
    px: Option<(u32, u32)>,
    cell_px: Option<(u32, u32)>,
    timed_out: bool,
}

impl Probe {
    fn to_json(&self) -> String {
        let opt = |o: Option<(u32, u32)>| match o {
            Some((h, w)) => format!("[{w},{h}]"),
            None => "null".into(),
        };
        format!(
            "\"da1\":{},\"sixel\":{},\"kitty\":{},\"sync_2026\":{},\"window_px\":{},\"cell_px\":{},\"timed_out\":{},\"raw\":{}",
            self.da1.as_deref().map(json_str).unwrap_or("null".into()),
            self.sixel,
            self.kitty,
            self.sync_2026.map(|v| v.to_string()).unwrap_or("null".into()),
            opt(self.px),
            opt(self.cell_px),
            self.timed_out,
            json_str(&self.raw),
        )
    }
}

/// Send queries, ending with DA1 (which every terminal answers), and read the replies.
fn probe() -> Probe {
    let raw_guard = console::RawInput::enable();
    let queries = concat!(
        "\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\", // kitty graphics query
        "\x1b[?2026$p",                               // DECRQM: synchronized output
        "\x1b[14t",                                   // window size in pixels
        "\x1b[16t",                                   // cell size in pixels
        "\x1b[c",                                     // DA1
    );
    let mut out = io::stdout().lock();
    let _ = out.write_all(queries.as_bytes());
    let _ = out.flush();
    drop(out);

    let (tx, rx) = mpsc::channel::<u8>();
    std::thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut buf = [0u8; 256];
        while let Ok(n) = stdin.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &b in &buf[..n] {
                if tx.send(b).is_err() {
                    return;
                }
            }
        }
    });
    let deadline = Instant::now() + Duration::from_millis(2000);
    let mut bytes = Vec::new();
    let mut p = Probe::default();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(b) => {
                bytes.push(b);
                let s = String::from_utf8_lossy(&bytes);
                if let Some(da) = find_da1(&s) {
                    p.da1 = Some(da);
                    break;
                }
            }
            Err(_) => {
                p.timed_out = true;
                break;
            }
        }
    }
    drop(raw_guard);
    let s = String::from_utf8_lossy(&bytes).to_string();
    p.kitty = s.contains("_Gi=31;OK");
    if let Some(da) = &p.da1 {
        p.sixel = da.trim_start_matches("\x1b[?").trim_end_matches('c').split(';').any(|x| x == "4");
    }
    if let Some(i) = s.find("\x1b[?2026;") {
        p.sync_2026 = s[i + 8..].chars().next().and_then(|c| c.to_digit(10)).map(|d| d as u8);
    }
    p.px = find_t(&s, "4;");
    p.cell_px = find_t(&s, "6;");
    p.raw = s;
    p
}

/// Find the DA1 reply ("ESC [ ? digits/semicolons c") among other replies that share its prefix.
fn find_da1(s: &str) -> Option<String> {
    s.match_indices("\x1b[?").find_map(|(i, _)| {
        let rest = &s[i..];
        let end = rest[3..].find(|c: char| !(c.is_ascii_digit() || c == ';'))? + 3;
        (rest.as_bytes()[end] == b'c').then(|| rest[..=end].to_string())
    })
}

/// Parse an XTWINOPS reply "ESC [ <kind> h ; w t" into (h, w).
fn find_t(s: &str, kind: &str) -> Option<(u32, u32)> {
    let i = s.find(&format!("\x1b[{kind}"))?;
    let rest = &s[i + 2 + kind.len()..];
    let end = rest.find('t')?;
    let mut it = rest[..end].split(';').map(|x| x.parse::<u32>().ok());
    Some((it.next()??, it.next()??))
}

fn print_probe(p: &Probe) {
    let mut out = io::stdout().lock();
    let _ = write!(out, "{ESC}[2J{ESC}[H");
    let _ = writeln!(out, "rexviz-spike probe");
    let _ = writeln!(out, "  host env:     {}", host_env());
    let _ = writeln!(out, "  DA1:          {}", p.da1.as_deref().map(escape).unwrap_or("(no reply)".into()));
    let _ = writeln!(out, "  sixel (DA1 4): {}", p.sixel);
    let _ = writeln!(out, "  kitty gfx:    {}", p.kitty);
    let _ = writeln!(out, "  sync 2026:    {:?}  (1/2 = supported, 0 = unknown, 4 = permanently off)", p.sync_2026);
    let _ = writeln!(out, "  window px:    {:?}   cell px: {:?}", p.px, p.cell_px);
    let _ = writeln!(out, "  timed out:    {}", p.timed_out);
    let _ = writeln!(out, "  raw reply:    {}", escape(&p.raw));
    let _ = out.flush();
}

// ---------------------------------------------------------------- split

fn split(args: &Args) {
    let exe = std::env::current_exe().unwrap_or_else(|e| die(&format!("current_exe: {e}")));
    let exe = exe.to_string_lossy().to_string();
    let cwd = std::env::current_dir().unwrap().to_string_lossy().to_string();
    let child_args = ["halfblock", "--seconds", "8", "--hold", "3", "--log", args.log.as_str()];
    let env = |k: &str| std::env::var_os(k).is_some();
    let (host, mut cmd) = if env("REX_SESSION") {
        die("Rex detected: Rex adapter is not part of the Windows spike yet");
    } else if env("WEZTERM_PANE") {
        let mut c = std::process::Command::new("wezterm");
        c.args(["cli", "split-pane", "--right", "--percent", "45", "--cwd", &cwd, "--"]).arg(&exe);
        ("wezterm", c)
    } else if env("WT_SESSION") {
        let mut c = std::process::Command::new("wt");
        c.args(["-w", "0", "split-pane", "--vertical", "--size", "0.45", "--startingDirectory", &cwd]).arg(&exe);
        ("windows-terminal", c)
    } else if env("KITTY_WINDOW_ID") {
        let mut c = std::process::Command::new("kitty");
        c.args(["@", "launch", "--location=vsplit", "--cwd", &cwd]).arg(&exe);
        ("kitty", c)
    } else if env("TMUX") {
        let mut c = std::process::Command::new("tmux");
        c.args(["split-window", "-h", "-p", "45", "-c", &cwd]).arg(&exe);
        ("tmux", c)
    } else {
        println!("no known host; run this in a new tab:\n  \"{exe}\" {}", child_args.join(" "));
        log(args, "split", "\"host\":\"none\",\"ok\":false");
        return;
    };
    cmd.args(child_args);
    let started = Instant::now();
    let res = cmd.output();
    let (ok, detail) = match res {
        Ok(o) => (
            o.status.success(),
            format!(
                "status {:?}; stdout {:?}; stderr {:?}",
                o.status.code(),
                String::from_utf8_lossy(&o.stdout).trim(),
                String::from_utf8_lossy(&o.stderr).trim()
            ),
        ),
        Err(e) => (false, format!("spawn failed: {e}")),
    };
    println!("split via {host}: ok={ok} in {:?}\n  {detail}", started.elapsed());
    println!("the new pane should animate half-blocks for ~8s and append a \"halfblock\" line to {}", args.log);
    log(
        args,
        "split",
        &format!("\"host\":\"{host}\",\"ok\":{ok},\"ms\":{},\"detail\":{}", started.elapsed().as_millis(), json_str(&detail)),
    );
    pause(args.hold);
}

// ---------------------------------------------------------------- logging

fn host_env() -> String {
    let keys = ["TERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION", "WT_SESSION", "WEZTERM_PANE", "KITTY_WINDOW_ID", "TMUX", "REX_SESSION", "REX_BLOCK", "COLORTERM"];
    keys.iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| format!("{k}={v}")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn log(args: &Args, mode: &str, fields: &str) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!(
        "{{\"ts\":{ts},\"mode\":\"{mode}\",\"env\":{},{fields}}}\n",
        json_str(&host_env())
    );
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&args.log)
        .and_then(|mut f| f.write_all(line.as_bytes()));
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\x1b' => "ESC".to_string(),
            c if (c as u32) < 0x20 => format!("^{}", (c as u8 + 64) as char),
            c => c.to_string(),
        })
        .collect()
}

// ---------------------------------------------------------------- console modes

#[cfg(windows)]
mod console {
    use windows_sys::Win32::System::Console::*;

    fn set(handle: STD_HANDLE, f: impl Fn(u32) -> u32) -> Option<(STD_HANDLE, u32)> {
        unsafe {
            let h = GetStdHandle(handle);
            let mut mode = 0u32;
            if GetConsoleMode(h, &mut mode) == 0 {
                return None;
            }
            SetConsoleMode(h, f(mode));
            Some((handle, mode))
        }
    }

    fn restore(saved: Option<(STD_HANDLE, u32)>) {
        if let Some((handle, mode)) = saved {
            unsafe {
                SetConsoleMode(GetStdHandle(handle), mode);
            }
        }
    }

    /// Turns on VT processing for stdout; restores the old mode on drop.
    pub struct Guard(Option<(STD_HANDLE, u32)>);
    impl Guard {
        pub fn enable_vt() -> Self {
            Guard(set(STD_OUTPUT_HANDLE, |m| {
                m | ENABLE_VIRTUAL_TERMINAL_PROCESSING | ENABLE_PROCESSED_OUTPUT
            }))
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            restore(self.0.take());
        }
    }

    /// Raw VT input: no line buffering or echo, escape sequences delivered as bytes.
    pub struct RawInput(Option<(STD_HANDLE, u32)>);
    impl RawInput {
        pub fn enable() -> Self {
            RawInput(set(STD_INPUT_HANDLE, |_| ENABLE_VIRTUAL_TERMINAL_INPUT))
        }
    }
    impl Drop for RawInput {
        fn drop(&mut self) {
            restore(self.0.take());
        }
    }
}

#[cfg(not(windows))]
mod console {
    pub struct Guard;
    impl Guard {
        pub fn enable_vt() -> Self {
            Guard
        }
    }
    pub struct RawInput(bool);
    impl RawInput {
        pub fn enable() -> Self {
            RawInput(crossterm::terminal::enable_raw_mode().is_ok())
        }
    }
    impl Drop for RawInput {
        fn drop(&mut self) {
            if self.0 {
                let _ = crossterm::terminal::disable_raw_mode();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(&[0, 0, 0]), "AAAA");
    }

    #[test]
    fn da1_and_sixel_flag_parse() {
        let s = "\x1b_Gi=31;OK\x1b\\\x1b[?61;4;6;22c";
        assert_eq!(find_da1(s).as_deref(), Some("\x1b[?61;4;6;22c"));
        // a DECRPM reply shares the "ESC [ ?" prefix and comes first
        assert_eq!(find_da1("\x1b[?2026;0$y\x1b[?61;6;7c").as_deref(), Some("\x1b[?61;6;7c"));
    }

    #[test]
    fn xtwinops_parse() {
        assert_eq!(find_t("\x1b[4;900;1600t\x1b[6;20;10t", "6;"), Some((20, 10)));
        assert_eq!(find_t("\x1b[4;900;1600t", "4;"), Some((900, 1600)));
    }

    #[test]
    fn kitty_frame_chunks_and_terminates() {
        let rgba = vec![7u8; 64 * 64 * 4];
        let f = kitty_frame(&rgba, 64, 64);
        assert!(f.starts_with("\x1b_Ga=T,f=32,s=64,v=64,i=1,p=1,q=2,C=1,m=1;"));
        assert!(f.ends_with("\x1b_Gm=0;") == false && f.ends_with("\x1b\\"));
        assert!(f.matches("\x1b_G").count() > 1);
    }

    #[test]
    fn sixel_frame_has_header_and_bands() {
        let rgba = render(32, 13, 0.0);
        let s = sixel_frame(&rgba, 32, 13);
        assert!(s.starts_with("\x1bP0;1;0q\"1;1;32;13"));
        assert!(s.ends_with("\x1b\\"));
        assert_eq!(s.matches('-').count(), 3); // ceil(13/6) bands
    }

    #[test]
    fn halfblock_diff_writes_nothing_when_unchanged() {
        let rgba = render(20, 10, 1.0);
        let mut hb = HalfBlock::new(20, 5);
        assert!(!hb.frame(&rgba, 3).is_empty());
        assert!(hb.frame(&rgba, 3).is_empty());
    }
}
