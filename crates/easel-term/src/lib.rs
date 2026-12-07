//! # easel-term
//!
//! Show RGBA frames in a terminal. Pixels in, escape codes out: this crate knows nothing
//! about how the pixels were drawn.
//!
//! * [`Terminal::open`] switches to the alternate screen, reads keys raw, and asks the
//!   terminal what it can draw ([`probe`], giving [`Caps`]).
//! * [`Terminal::draw`] sends a frame with the best backend: Kitty graphics, Sixel, or
//!   true-colour half-blocks (works almost everywhere; only changed cells are sent).
//! * Dropping the [`Terminal`] restores the screen.
//!
//! This crate speaks graphics *protocols* over the TTY and never asks which terminal
//! application it is in: Windows Terminal (Sixel), Ghostty and kitty (Kitty graphics) and
//! everything else (half-blocks) all go through the same code. Per-application setup and
//! pane opening live in `easel-host`. Layout: [`probe`] (what can it draw), [`encode`]
//! (frames to escape sequences), `console` (OS console modes), this file (the session).

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};


mod console;
pub mod encode;
pub mod probe;

pub use probe::Caps;

const ESC: &str = "\x1b";
const SYNC_ON: &str = "\x1b[?2026h";
const SYNC_OFF: &str = "\x1b[?2026l";

/// How frames are drawn.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Kitty graphics protocol (kitty, Ghostty, WezTerm on Unix).
    Kitty,
    /// Sixel (Windows Terminal, foot, mlterm, xterm -ti 340, ...).
    Sixel,
    /// Upper-half-block characters in true colour: two pixels per cell.
    HalfBlock,
}

impl Backend {
    /// Parse `kitty`, `sixel` or `halfblock`.
    pub fn parse(s: &str) -> Option<Backend> {
        match s {
            "kitty" => Some(Backend::Kitty),
            "sixel" => Some(Backend::Sixel),
            "halfblock" | "blocks" => Some(Backend::HalfBlock),
            _ => None,
        }
    }

    /// The name.
    pub fn name(self) -> &'static str {
        match self {
            Backend::Kitty => "kitty",
            Backend::Sixel => "sixel",
            Backend::HalfBlock => "halfblock",
        }
    }
}

/// A key the viewer cares about.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// `q` or Ctrl+C.
    Quit,
    /// Space.
    Pause,
    /// `r`.
    Restart,
    /// Anything else.
    Other(u8),
}

/// The terminal in viewer mode. Restores everything on drop.
pub struct Terminal {
    _vt: console::VtGuard,
    _raw: console::RawInput,
    input: mpsc::Receiver<u8>,
    out: io::Stdout,
    /// Probed capabilities.
    pub caps: Caps,
    backend: Backend,
    halfblock: Option<encode::HalfBlock>,
    size: (u16, u16),
    kitty_used: bool,
}

impl Terminal {
    /// Take over the terminal: alternate screen, hidden cursor, raw keys; then probe.
    /// `force` overrides the probed backend.
    pub fn open(force: Option<Backend>) -> io::Result<Terminal> {
        let vt = console::VtGuard::enable();
        let raw = console::RawInput::enable();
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
        let mut out = io::stdout();
        write!(out, "{ESC}[?1049h{ESC}[?25l{ESC}[2J{ESC}[H")?;
        out.flush()?;
        let mut t = Terminal {
            _vt: vt,
            _raw: raw,
            input: rx,
            out,
            caps: Caps::default(),
            backend: Backend::HalfBlock,
            halfblock: None,
            size: crossterm::terminal::size().unwrap_or((80, 24)),
            kitty_used: false,
        };
        t.caps = t.probe()?;
        t.backend = force.unwrap_or_else(|| t.caps.best());
        Ok(t)
    }

    /// The backend in use.
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Ask what the terminal supports (see [`probe`]).
    fn probe(&mut self) -> io::Result<Caps> {
        self.out.write_all(probe::QUERY.as_bytes())?;
        self.out.flush()?;
        let deadline = Instant::now() + Duration::from_millis(1500);
        let mut bytes = Vec::new();
        while let Ok(b) = self.input.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            bytes.push(b);
            if probe::complete(&String::from_utf8_lossy(&bytes)) {
                break;
            }
        }
        let caps = probe::parse(&String::from_utf8_lossy(&bytes), crossterm::terminal::size().ok());
        // clear anything the replies printed
        write!(self.out, "{ESC}[2J{ESC}[H")?;
        Ok(caps)
    }

    /// Terminal size in cells (columns, rows).
    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    /// Check for a resize; returns true (and forgets the last frame) if the size changed.
    pub fn poll_resize(&mut self) -> bool {
        let now = crossterm::terminal::size().unwrap_or(self.size);
        if now != self.size {
            self.size = now;
            self.halfblock = None;
            let _ = write!(self.out, "{ESC}[2J");
            return true;
        }
        false
    }

    /// Pixel size to render at so a frame fills the screen above the status line.
    pub fn frame_px(&self) -> (u32, u32) {
        let (cols, rows) = (self.size.0 as u32, self.size.1.saturating_sub(1).max(1) as u32);
        match self.backend {
            Backend::HalfBlock => (cols.max(1), rows.max(1) * 2),
            _ => {
                // the real cell size: from the text area if the terminal reports it (cells can be
                // a fraction of a pixel, and rounding up would push the image past the status row)
                let (cw, ch) = match (self.caps.cell_exact, self.caps.cell_px) {
                    (Some(c), _) => c,
                    (None, Some((cw, ch))) => (cw as f32, ch as f32),
                    _ => (10.0, 20.0),
                };
                // keep the image short of the status row so nothing scrolls
                let (w, h) = ((cols as f32 * cw).floor() as u32, (rows as f32 * ch).floor() as u32);
                // cap the work per frame (4K); the terminal scales nothing, so this is the real size
                let k = (3840.0 / w as f32).min(2160.0 / h as f32).min(1.0);
                (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32 / 6 * 6).max(6))
            }
        }
    }

    /// Draw a frame of `w` x `h` RGBA pixels (row-major, 4 bytes each) at the top-left, and
    /// `status` on the last row.
    pub fn draw(&mut self, rgba: &[u8], w: u32, h: u32, status: &str) -> io::Result<usize> {
        if rgba.len() != w as usize * h as usize * 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("frame is {} bytes, not {w}x{h} RGBA", rgba.len())));
        }
        let body = match self.backend {
            Backend::Kitty => {
                self.kitty_used = true;
                let area = (self.size.0.max(1), self.size.1.saturating_sub(1).max(1));
                format!("{ESC}[H{}", encode::kitty_frame(rgba, w, h, Some(area)))
            }
            Backend::Sixel => format!("{ESC}[H{}", encode::sixel(rgba, w, h)),
            Backend::HalfBlock => {
                let hb = self.halfblock.get_or_insert_with(|| encode::HalfBlock::new(w, h / 2));
                if hb.cols != w || hb.rows != h / 2 {
                    *hb = encode::HalfBlock::new(w, h / 2);
                }
                hb.frame(rgba, 1)
            }
        };
        let mut s = String::with_capacity(body.len() + 128);
        s.push_str(SYNC_ON);
        s.push_str(&body);
        let cols = self.size.0 as usize;
        let status: String = status.chars().take(cols.saturating_sub(1)).collect();
        let _ = write!(s, "{ESC}[{};1H{ESC}[2K{ESC}[2m{status}{ESC}[0m", self.size.1);
        s.push_str(SYNC_OFF);
        self.out.write_all(s.as_bytes())?;
        self.out.flush()?;
        Ok(s.len())
    }

    /// Keys pressed since the last call.
    pub fn keys(&mut self) -> Vec<Key> {
        let mut keys = Vec::new();
        while let Ok(b) = self.input.try_recv() {
            keys.push(match b {
                b'q' | b'Q' | 0x03 => Key::Quit,
                b' ' => Key::Pause,
                b'r' | b'R' => Key::Restart,
                other => Key::Other(other),
            });
        }
        keys
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.kitty_used {
            let _ = self.out.write_all(encode::kitty_delete().as_bytes());
        }
        let _ = write!(self.out, "{ESC}[0m{ESC}[2J{ESC}[?25h{ESC}[?1049l");
        let _ = self.out.flush();
    }
}
