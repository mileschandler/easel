# M0 spike results (Windows)

> WezTerm was dropped as a requirement after this run (see DECISIONS.md). Its results are kept for reference.

Date: 2026-12-06 · Machine: Windows 11 Pro 10.0.26300

How to reproduce: `cargo run --release -p rexviz-spike -- all --log out.jsonl` inside the
terminal under test, and `... -- split` to test pane opening. Source: [spike/src/main.rs](../spike/src/main.rs).
Raw results: [spike/results/](../spike/results/). Each item below was checked with screenshots
taken during the run as well as the log.

Test image: 480×270 px gradient, a moving circle and five "packets" sliding along a line.
The background is static (only the circle and packets move), like a real diagram.

## Summary

| Check | WezTerm 20240203 (local pane) | Windows Terminal 1.25.3131 |
|---|---|---|
| Kitty graphics query answered | ❌ no reply, even with `enable_kitty_graphics=true` | ❌ no reply (expected) |
| Kitty image visible | ❌ nothing drawn | ❌ nothing drawn (expected) |
| Sixel advertised in DA1 | ❌ | ✅ (`4` in DA1) |
| Sixel image visible | ❌ nothing drawn | ✅ drawn |
| Sixel replace-in-place | n/a | ✅ one image, no stacking or scroll |
| Sixel cleanup (clear screen) | n/a | ✅ screen empty afterwards |
| Half-blocks, 30 fps target | ✅ 29.7–29.8 fps | ✅ 29.8 fps |
| Sync output (DEC 2026) | ⚠️ DECRQM reply `0` (not recognised) | ✅ `2` (supported, reset) |
| Window/cell pixel size (XTWINOPS 14t/16t) | ✅ 800×528, cell 10×22 (first run) | ✅ 1000×600, cell 10×20 |
| Open a pane beside the caller | ✅ `wezterm cli split-pane --right --percent 45`, 229 ms, lands beside the calling pane | ⚠️ `wt -w 0 split-pane -V -s 0.45`, 54 ms, but landed in a *different* WT window (see below) |

## Findings

### 1. ConPTY decides what reaches the terminal on Windows

Every local pane on Windows sits behind ConPTY. Replies to DA1 and DECRQM come from
ConPTY (the DA1 `61;6;7;22;23;24;28;32;42` in WezTerm is a conhost reply, not WezTerm's),
and ConPTY drops sequences it doesn't pass through. WezTerm 20240203 bundles its own
`conpty.dll` / `OpenConsole.exe` from early 2024, which passes neither Kitty APC nor Sixel
DCS. Windows Terminal 1.25 ships a newer ConPTY with Sixel passthrough.

Consequences:
- **On Windows, Windows Terminal + Sixel is the only working pixel path today.**
- WezTerm on Windows is half-blocks only for local panes. It may still show Kitty images when
  the program runs on a remote host (`wezterm ssh`, a mux domain), since that skips ConPTY. Not tested.
- Capability detection must trust the probe reply, not `TERM_PROGRAM`: WezTerm says
  `TERM_PROGRAM=WezTerm` but cannot show Kitty images here.
- Kitty graphics still need verifying in a terminal that receives the bytes directly
  (WezTerm/kitty/Ghostty on macOS or Linux, and Rex). The Ghostty check was deferred.

### 2. Frame sizes and bandwidth

| Backend | Bytes/frame (avg) | Rate | Notes |
|---|---|---|---|
| Half-blocks, 100×30 cells | 3.9 KB (first frame 85 KB) | ~0.9 Mbps at 30 fps | Cell diff works once the background is static |
| Half-blocks, 51×30 split pane | 2.4 KB | ~0.6 Mbps | |
| Sixel 480×270, 216-colour cube | 4.6 KB | ~0.37 Mbps at 10 fps | Small only because the fixed palette makes large flat areas; visible banding |
| Kitty raw RGBA 480×270 | 693 KB | ~55 Mbps at 10 fps | Uncompressed base64. Unusable as-is |

With an animated background (first WezTerm run), half-blocks rose to 40 KB/frame (9.4 Mbps):
the diff only helps when most of the scene is still.

Implications for M3:
- Kitty frames must be compressed (`o=z` zlib, or PNG `f=100`) and should be used for static
  layers only, per the handoff's hybrid mode. Measure again before setting `--max-kbps` defaults.
- Sixel needs a better palette (adaptive and/or dithering) for real images; expect larger
  frames than measured here.
- Half-blocks are the right default for motion.

### 3. `wt -w 0` targets the most recent window, not the caller's

`wt -w 0 split-pane` returned success, and the new pane ran (it logged a 29.8 fps half-block
run with its own `WT_SESSION`), but it opened in another Windows Terminal window that was
the most recently used one, not the window the spike ran in. `WT_SESSION` identifies the
pane but `wt` has no option to target a window by it.

Options for the Windows Terminal adapter (M5):
- Accept MRU behaviour: when an agent runs inside the window the user is working in, that
  window is normally the most recent one.
- Name windows: launch agent sessions with `wt -w <name>` and split with the same name.
- Fall back to printing the `rexviz serve` command when the target is uncertain.

WezTerm has no such problem: `wezterm cli split-pane` uses `WEZTERM_PANE` and split the calling pane.

## M0 checklist status

- [x] ~~Kitty graphics in WezTerm on Windows~~ (no longer required): does not work in local panes (ConPTY).
- [x] Sixel in Windows Terminal: works, replaces in place, cleans up.
- [x] `wt -w 0 split-pane` launches the spike beside a pane (with the window-targeting caveat).
- [x] ~~`wezterm cli split-pane`~~ (no longer required): works, splits the calling pane.
- [ ] Kitty graphics replace-in-place and cleanup in a terminal that receives the bytes directly (macOS/Linux, Ghostty).
- [ ] Rex on the Mac and iOS apps, and `docs/rex-probe.md`.
