//! # easel-term
//!
//! Show [`easel_gfx::Canvas`] frames in a terminal.
//!
//! * [`Terminal::open`] switches to the alternate screen, reads keys raw, and asks the
//!   terminal what it can draw ([`Caps`]).
//! * [`Terminal::draw`] sends a frame with the best backend: Kitty graphics, Sixel, or
//!   true-colour half-blocks (works almost everywhere; only changed cells are sent).
//! * Dropping the [`Terminal`] restores the screen.
//!
//! On Windows, Windows Terminal 1.22+ shows Sixel; other hosts fall back to half-blocks.

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use easel_gfx::Canvas;

mod console;
pub mod encode;

const ESC: &str = "\x1b";
const SYNC_ON: &str = "\x1b[?2026h";
const SYNC_OFF: &str = "\x1b[?2026l";

/// How frames are drawn.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Kitty graphics protocol (kitty, Ghostty, WezTerm on Unix, Rex).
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

/// What the terminal said it supports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caps {
    /// Kitty graphics answered.
    pub kitty: bool,
    /// Sixel advertised (DA1 attribute 4).
    pub sixel: bool,
    /// Size of one cell in pixels, if reported.
    pub cell_px: Option<(u32, u32)>,
    /// Size of the whole text area in pixels when asked, if reported.
    pub area_px: Option<(u32, u32)>,
    /// Exact cell size in pixels, from the text area and the cell count when asked (cells
    /// can be a fraction of a pixel). Stays right after a resize.
    pub cell_exact: Option<(f32, f32)>,
    /// The terminal answered at all (DA1) before the timeout.
    pub answered: bool,
}

impl Caps {
    /// The best backend these capabilities allow.
    pub fn best(&self) -> Backend {
        if self.kitty {
            Backend::Kitty
        } else if self.sixel {
            Backend::Sixel
        } else {
            Backend::HalfBlock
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

    /// Ask what the terminal supports. Ends with DA1, which every terminal answers.
    fn probe(&mut self) -> io::Result<Caps> {
        let q = concat!(
            "\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\", // kitty graphics query
            "\x1b[16t",                                   // cell size in pixels
            "\x1b[14t",                                   // text area size in pixels
            "\x1b[c",                                     // DA1
        );
        self.out.write_all(q.as_bytes())?;
        self.out.flush()?;
        let deadline = Instant::now() + Duration::from_millis(1500);
        let mut bytes = Vec::new();
        let mut caps = Caps::default();
        while let Ok(b) = self.input.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            bytes.push(b);
            let s = String::from_utf8_lossy(&bytes);
            if let Some(da) = find_da1(&s) {
                caps.answered = true;
                caps.sixel = da.trim_start_matches("\x1b[?").trim_end_matches('c').split(';').any(|x| x == "4");
                break;
            }
        }
        let s = String::from_utf8_lossy(&bytes);
        caps.kitty = s.contains("_Gi=31;OK");
        caps.cell_px = find_t(&s, "6;").map(|(h, w)| (w, h)).filter(|(w, h)| *w > 0 && *h > 0);
        caps.area_px = find_t(&s, "4;").map(|(h, w)| (w, h)).filter(|(w, h)| *w > 0 && *h > 0);
        if let (Some((aw, ah)), Ok((cols, rows))) = (caps.area_px, crossterm::terminal::size()) {
            if cols > 0 && rows > 0 {
                caps.cell_exact = Some((aw as f32 / cols as f32, ah as f32 / rows as f32));
            }
        }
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

    /// Draw a frame at the top-left, and `status` on the last row.
    pub fn draw(&mut self, frame: &Canvas, status: &str) -> io::Result<usize> {
        let rgba = frame.to_rgba();
        let (w, h) = (frame.width(), frame.height());
        let body = match self.backend {
            Backend::Kitty => {
                self.kitty_used = true;
                format!("{ESC}[H{}", encode::kitty(&rgba, w, h))
            }
            Backend::Sixel => format!("{ESC}[H{}", encode::sixel(&rgba, w, h)),
            Backend::HalfBlock => {
                let hb = self.halfblock.get_or_insert_with(|| encode::HalfBlock::new(w, h / 2));
                if hb.cols != w || hb.rows != h / 2 {
                    *hb = encode::HalfBlock::new(w, h / 2);
                }
                hb.frame(&rgba, 1)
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

/// Find the DA1 reply ("ESC [ ? digits;... c") among other replies with the same prefix.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_replies() {
        assert_eq!(find_da1("\x1b[6;20;10t\x1b[?61;4;6c").as_deref(), Some("\x1b[?61;4;6c"));
        assert_eq!(find_t("\x1b[6;20;10t", "6;"), Some((20, 10)));
        assert_eq!(Caps { sixel: true, ..Default::default() }.best(), Backend::Sixel);
    }
}
