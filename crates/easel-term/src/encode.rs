//! Frame encoders: Kitty graphics, Sixel and half-blocks.
#![allow(missing_docs)]

use std::fmt::Write as _;

const ESC: &str = "\x1b";

pub fn base64(data: &[u8]) -> String {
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
pub fn kitty(rgba: &[u8], w: u32, h: u32) -> String {
    kitty_frame(rgba, w, h, None)
}

/// Transmit one image, optionally fitting it to a known area in terminal cells.
pub(crate) fn kitty_frame(rgba: &[u8], w: u32, h: u32, cells: Option<(u16, u16)>) -> String {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    let compressed = encoder.write_all(rgba).and_then(|_| encoder.finish()).ok();
    let (data, compression) = match compressed.as_deref() {
        Some(bytes) if bytes.len() < rgba.len() => (bytes, "o=z,"),
        _ => (rgba, ""),
    };
    let placement = cells.map(|(c, r)| format!("c={c},r={r},")).unwrap_or_default();
    let b64 = base64(data);
    let chunks: Vec<&[u8]> = b64.as_bytes().chunks(4096).collect();
    let mut out = String::with_capacity(b64.len() + chunks.len() * 16 + 64);
    for (i, c) in chunks.iter().enumerate() {
        let more = (i + 1 < chunks.len()) as u8;
        if i == 0 {
            let _ = write!(out, "{ESC}_Ga=T,f=32,s={w},v={h},i=1,p=1,{compression}{placement}q=2,C=1,m={more};");
        } else {
            let _ = write!(out, "{ESC}_Gm={more};");
        }
        out.push_str(std::str::from_utf8(c).unwrap());
        out.push_str("\x1b\\");
    }
    out
}

pub fn kitty_delete() -> String {
    format!("{ESC}_Ga=d,d=I,i=1,q=2{ESC}\\")
}

/// Pick up to 256 colours for a frame (most common first, at 5 bits per channel) and
/// map every pixel to the nearest one. Flat UI colours come out exact.
pub fn quantize(rgba: &[u8]) -> (Vec<[u8; 3]>, Vec<u8>) {
    let key = |p: &[u8]| ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
    let mut count = vec![0u32; 1 << 15];
    let mut sum = vec![[0u32; 3]; 1 << 15];
    for p in rgba.as_chunks::<4>().0 {
        let k = key(p);
        count[k] += 1;
        for c in 0..3 {
            sum[k][c] += p[c] as u32;
        }
    }
    let mut used: Vec<usize> = (0..1 << 15).filter(|&k| count[k] > 0).collect();
    used.sort_by(|a, b| count[*b].cmp(&count[*a]));
    let pal: Vec<[u8; 3]> = used
        .iter()
        .take(256)
        .map(|&k| {
            let n = count[k];
            [(sum[k][0] / n) as u8, (sum[k][1] / n) as u8, (sum[k][2] / n) as u8]
        })
        .collect();
    let mut map = vec![0u8; 1 << 15];
    for (i, &k) in used.iter().enumerate() {
        map[k] = if i < 256 {
            i as u8
        } else {
            let c = [(k >> 10 << 3) as i32 + 4, ((k >> 5 & 31) << 3) as i32 + 4, ((k & 31) << 3) as i32 + 4];
            pal.iter()
                .enumerate()
                .min_by_key(|(_, p)| (0..3).map(|j| (p[j] as i32 - c[j]).pow(2)).sum::<i32>())
                .map(|(j, _)| j as u8)
                .unwrap_or(0)
        };
    }
    let idx = rgba.as_chunks::<4>().0.iter().map(|p| map[key(p)]).collect();
    (pal, idx)
}

/// One Sixel frame with an adaptive palette, run-length encoded.
pub fn sixel(rgba: &[u8], w: u32, h: u32) -> String {
    let (w, h) = (w as usize, h as usize);
    let (pal, idx) = quantize(rgba);
    let n = pal.len();
    let mut out = String::with_capacity(w * h / 2);
    let _ = write!(out, "{ESC}P0;1;0q\"1;1;{w};{h}");
    for (i, c) in pal.iter().enumerate() {
        let pc = |v: u8| (v as u32 * 100 + 127) / 255;
        let _ = write!(out, "#{i};2;{};{};{}", pc(c[0]), pc(c[1]), pc(c[2]));
    }
    let mut in_band = vec![false; n];
    for band in (0..h).step_by(6) {
        let rows = (h - band).min(6);
        in_band.iter_mut().for_each(|b| *b = false);
        for r in 0..rows {
            for &i in &idx[(band + r) * w..(band + r + 1) * w] {
                in_band[i as usize] = true;
            }
        }
        let mut first = true;
        for c in (0..n).filter(|c| in_band[*c]) {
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
pub struct HalfBlock {
    pub cols: u32,
    pub rows: u32,
    prev: Vec<Option<([u8; 3], [u8; 3])>>,
}

impl HalfBlock {
    pub fn new(cols: u32, rows: u32) -> Self {
        HalfBlock { cols, rows, prev: vec![None; (cols * rows) as usize] }
    }

    pub fn frame(&mut self, rgba: &[u8], origin_row: u32) -> String {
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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kitty_fits_the_pane_and_compresses_flat_frames() {
        let pixels = vec![0; 800 * 450 * 4];
        let frame = kitty_frame(&pixels, 800, 450, Some((80, 23)));
        assert!(frame.contains("s=800,v=450,"));
        assert!(frame.contains("o=z,c=80,r=23,"));
        assert!(frame.len() < pixels.len() / 10);
    }

    #[test]
    fn sixel_is_framed_and_exact_for_flat_colours() {
        let mut rgba = Vec::new();
        for i in 0..32 * 13 {
            rgba.extend_from_slice(if i % 2 == 0 { &[15, 17, 23, 255] } else { &[79, 157, 255, 255] });
        }
        let (pal, _) = quantize(&rgba);
        assert_eq!(pal, vec![[15, 17, 23], [79, 157, 255]]);
        let s = sixel(&rgba, 32, 13);
        assert!(s.starts_with("\x1bP0;1;0q\"1;1;32;13") && s.ends_with("\x1b\\"));
        assert_eq!(s.matches('-').count(), 3);
    }

    #[test]
    fn halfblock_diff_writes_nothing_when_unchanged() {
        let rgba = vec![9u8; 20 * 10 * 4];
        let mut hb = HalfBlock::new(20, 5);
        assert!(!hb.frame(&rgba, 1).is_empty());
        assert!(hb.frame(&rgba, 1).is_empty());
    }
}
