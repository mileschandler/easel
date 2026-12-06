//! What the terminal can draw, asked with escape-sequence queries.
//!
//! [`QUERY`] goes out once; the replies are parsed by [`parse`], a pure function, so every
//! terminal's quirks can be tested without that terminal.

use crate::Backend;

/// The queries, in order. DA1 goes last: every terminal answers it, so its reply marks
/// the end of the answers.
pub const QUERY: &str = concat!(
    "\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\", // Kitty graphics: answers "_Gi=31;OK"
    "\x1b[16t",                                   // cell size in pixels
    "\x1b[14t",                                   // text area size in pixels
    "\x1b[c",                                     // DA1: attribute 4 means Sixel
);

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

/// Whether `replies` holds every answer there will be (the DA1 reply has arrived).
pub fn complete(replies: &str) -> bool {
    find_da1(replies).is_some()
}

/// Read the replies to [`QUERY`]. `cells` is the terminal size in cells (columns, rows)
/// at the time of asking, used to work out the exact cell size.
pub fn parse(replies: &str, cells: Option<(u16, u16)>) -> Caps {
    let mut caps = Caps::default();
    if let Some(da) = find_da1(replies) {
        caps.answered = true;
        caps.sixel = da.trim_start_matches("\x1b[?").trim_end_matches('c').split(';').any(|x| x == "4");
    }
    caps.kitty = replies.contains("_Gi=31;OK");
    caps.cell_px = find_t(replies, "6;").map(|(h, w)| (w, h)).filter(|(w, h)| *w > 0 && *h > 0);
    caps.area_px = find_t(replies, "4;").map(|(h, w)| (w, h)).filter(|(w, h)| *w > 0 && *h > 0);
    if let (Some((aw, ah)), Some((cols, rows))) = (caps.area_px, cells) {
        if cols > 0 && rows > 0 {
            caps.cell_exact = Some((aw as f32 / cols as f32, ah as f32 / rows as f32));
        }
    }
    caps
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

    #[test]
    fn windows_terminal_answers() {
        // Windows Terminal with the easel profile: 192x51 cells of 10x20, Sixel, no Kitty
        let r = "\x1b[6;20;10t\x1b[4;1020;1920t\x1b[?61;4;6;7;14;21;22;23;24;28;32;42c";
        assert!(complete(r));
        let c = parse(r, Some((192, 51)));
        assert!(c.answered && c.sixel && !c.kitty);
        assert_eq!(c.cell_px, Some((10, 20)));
        assert_eq!(c.cell_exact, Some((10.0, 20.0)));
        assert_eq!(c.best(), Backend::Sixel);
    }

    #[test]
    fn kitty_answers_win() {
        let r = "\x1b_Gi=31;OK\x1b\\\x1b[6;36;18t\x1b[?62;22c";
        let c = parse(r, None);
        assert!(c.kitty && !c.sixel && c.cell_exact.is_none());
        assert_eq!(c.best(), Backend::Kitty);
        assert!(!complete("\x1b_Gi=31;OK\x1b\\"), "not done until DA1");
    }
}
