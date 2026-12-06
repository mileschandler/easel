# easel — Agent Handoff: Rich-Display TUI for Rex

Dec 6, 2026 · Miles Chandler

## Mission and scope

Build **easel**: a program that lets AI coding agents show live, animated visuals in a terminal pane beside them, in any modern terminal on macOS, Linux or Windows. Example: packets flowing from a producer through a queue into workers. The agent describes a scene once in a small declarative language. easel animates it at 30–60 fps without the agent in the frame loop.

### Users

- **Agents** (Claude Code, Codex, OpenCode, Pi) emit scenes and live updates.
- **The human** watches on the Rex Mac app or the iOS app, and can pause, scrub and inspect.

### Design principles

1. **Describe, don't draw frames.** Agents send scenes plus behaviors; easel owns time.
2. **Renderer-agnostic core.** Scene → RGBA frames. Output backends are swappable: Kitty graphics now, a native Rex block plugin later.
3. **Cheap for agents.** A useful diagram should take about 10 lines. Static drawings can also come in as SVG, which models already write well.
4. **Readable back.** Every scene has a plain-text summary so agents and logs can inspect state.

**Host-agnostic.** easel is a normal terminal program. Rex is the best host, not a requirement: a thin host adapter handles opening a pane, and everything else works the same in Windows Terminal, WezTerm, kitty or tmux.

### Non-goals (v1)

- Not a general GUI toolkit, web view or game engine.
- No 3D engine. A textured sphere for the globe is the limit; it can be a built-in.
- No dependency on undocumented Rex internals. The block plugin protocol is out of scope until Superlogical documents it.
- No tmux support beyond the half-block fallback.

## Rex context

Rex is Superlogical's terminal plus multiplexer (Mitchell Hashimoto). Its server owns shells and streams the raw PTY bytes to every attached client. Each client (Mac, iOS) runs a full terminal emulator built on libghostty. Consequence for us: any Kitty graphics escape easel writes reaches every attached client, and each client decodes it itself.

### Surfaces easel can use

| Surface | What it gives easel | Status |
|---|---|---|
| Kitty graphics protocol | Real pixels in a terminal block, including over remote connections | Supported (per community reports) |
| CLI: `rex split`, `rex block new`, `rex send`, `rex capture` | Open the viz pane beside the agent | Documented |
| Env: `REX_SESSION`, `REX_BLOCK` | Know which block is "here" | Documented |
| Control API (`rex api call`, JSON `namespace.method`) | `session.new_split`, `session.new_layer` (floating), `session.set_block_label`, `target.resolve`, session event stream | Documented, revision 24 |
| OSC 7501 Program Status | Show idle / working / blocked / done / error in Rex Activity | Documented |
| OSC 7577 Program Resume | Re-run easel after a server restart | Documented, signed with `OSC7577_TOKEN` |
| Lua (`init.lua`, `rex do`) | Keybinding to toggle the viz pane; react to events | Documented, sandboxed |
| Block plugins (`--block-dir`, `--block-plugin-reload`) | A native non-terminal block | Undocumented; protocol may change |

Blocks are pluggable components owned by block creators. Built-in creators include terminal, files and tunnel, so non-terminal blocks already exist. Whether a third-party plugin can render custom pixels on clients is unknown.

## Architecture

The core knows nothing about Rex or terminals; it turns scenes into RGBA frames. Backends turn frames into output, and only the Rex integration layer calls Rex. That split lets the native block backend arrive later without changing the scene language or the agent skill.

### Suggested crate layout

*(Superseded: the current layout is in the README, and changes are logged in DECISIONS.md.)*

- `easel-core`: scene model, validation, animation clock, rasterizer. No I/O.
- `easel-term`: Kitty, half-block and text backends; input handling.
- `easel-rex`: open, labels, OSC 7501/7577, control API calls.
- `easel` (binary): CLI, socket server, skill installer.

## Scene protocol

Newline-delimited JSON over a Unix socket, one op per line. The CLI wraps it, so agents can use either. Coordinates are in a logical canvas (default 800×450, origin top-left), scaled to the pane. Every node has a stable `id`.

**Primitives:** `rect`, `circle`, `line`, `path` (SVG path data), `text`, `group`, `image` (PNG path), `svg` (inline SVG, rasterized once), `globe` (built-in textured sphere).

**Common props:** `x`, `y`, `w`, `h`, `r`, `fill`, `stroke`, `width`, `opacity`, `label`, `z`. Colors are hex or named theme tokens (`accent`, `good`, `warn`, `bad`, `muted`).

### Behaviors (run by easel, not the agent)

| Behavior | Meaning |
|---|---|
| `spin {rate}` | Rotate continuously (globe longitude, loaders) |
| `pulse {period}` | Opacity/scale breathing to show activity |
| `tween {prop, to, ms, ease}` | Animate one prop to a value |
| `follow {path, ms}` | Move a node along an edge or path, then optionally remove it |
| `emit {on, rate, shape}` | Spawn particles along an edge at a rate |
| `flash {color, ms}` | Brief highlight, e.g. a worker receiving a packet |

### Ops

| Op | Purpose |
|---|---|
| `scene` | Replace the whole scene (nodes + edges + behaviors) |
| `add` / `patch` / `remove` | Change single nodes by id |
| `edge` | Connect two nodes; edges are paths that follow/emit can use |
| `emit` | One-shot event: send a labeled particle along an edge |
| `behave` | Attach or clear a behavior on a node |
| `summary` | Return the plain-text description of current state |
| `snapshot` | Write the current frame to a PNG (for tests and agents) |

### Example: packets into workers

```json
{"op":"scene","nodes":[
 {"id":"prod","type":"rect","x":40,"y":200,"w":120,"h":50,"label":"producer"},
 {"id":"q","type":"rect","x":300,"y":200,"w":120,"h":50,"label":"queue (0)"},
 {"id":"w1","type":"rect","x":600,"y":100,"w":120,"h":50,"label":"worker 1"},
 {"id":"w2","type":"rect","x":600,"y":300,"w":120,"h":50,"label":"worker 2"}],
 "edges":[["prod","q"],["q","w1"],["q","w2"]],
 "behaviors":[{"on":"edge:prod->q","emit":{"rate":4,"shape":"dot"}}]}
{"op":"emit","on":"edge:q->w2","label":"pkt#412","then":{"flash":{"node":"w2"}}}
{"op":"patch","id":"q","label":"queue (17)"}
```

CLI equivalents: `easel push scene.json`, `easel emit q->w2 --label pkt#412`, `easel patch q label="queue (17)"`.

**Errors:** every op gets a one-line JSON reply (`{"ok":true}` or `{"ok":false,"error":"unknown node w9"}`) so agents can self-correct.

## Rendering pipeline

Each frame: advance behaviors by elapsed time → rasterize the scene to an RGBA buffer → hand the buffer to the active backend.

### Stack (Rust recommended)

- `tiny-skia` for 2D rasterization; `resvg`/`usvg` for SVG input; `fontdue` or `cosmic-text` for text.
- `crossterm` for raw mode, input and terminal size; no TUI framework needed.
- **Globe:** per-pixel ray–sphere hit → lat/long → sample an equirectangular earth texture (bundled, public domain) → Lambert shading; spin advances longitude.

### Backends (detected at startup, overridable with `--backend`)

1. **Kitty graphics.** Transmit frames as PNG or raw RGBA with a fixed image id, replace in place, delete on exit. Use placement ids so resize and scroll don't leave stale images.
2. **Half-blocks** (`▀` with truecolor fg/bg). Two pixels per cell; works in any truecolor terminal. Diff a cell buffer and write only changed cells.
3. **Text-only.** Print the summary and refresh it, for no-color or non-interactive logs.

**Sixel** is the image path for Windows Terminal, which supports Sixel but not Kitty graphics. Sixel resends the whole image each frame, so cap it like Kitty (10 fps) and use half-blocks for fast motion. Verify support in the M0 spike.

Wrap each frame in synchronized output (DEC mode 2026) to prevent tearing.

### Frame budget

Every PTY byte goes to every attached client, including the phone over Tailscale.

- Default 30 fps for half-blocks; 10 fps cap for full Kitty frames; render only when something changed.
- Idle scenes render 0 fps.
- Hybrid mode: static backgrounds (a textured globe, an SVG) go out once as a Kitty image; fast-moving overlays (packets) use cheaper updates.
- Pause animation when the pane is hidden; resume from timestamps so nothing is lost.
- Expose `--max-fps` and `--max-kbps` flags.

## Host adapters

A host adapter answers one question: how do I open a pane beside the agent? `easel open` uses the first adapter that detects its host; everything else (socket, rendering, skill) is shared.

| Adapter | Detects | Opens a pane with | Default graphics |
|---|---|---|---|
| Rex | `REX_SESSION` | Control API `session.new_split` / `new_layer` | Kitty |
| WezTerm *(optional, not a requirement; see DECISIONS)* | `WEZTERM_PANE` | `wezterm cli split-pane` | Kitty (half-blocks on Windows) |
| Windows Terminal | `WT_SESSION` | `wt -w 0 split-pane` | Sixel |
| kitty | `KITTY_WINDOW_ID` | `kitty @ launch --location=vsplit` (needs remote control on) | Kitty |
| tmux | `TMUX` | `tmux split-window` | Half-blocks |
| Fallback | none of the above | Prints the `easel serve` command for the user to run in a new tab | Auto-detect |

**Windows notes.** Use named pipes for the socket on Windows and Unix sockets elsewhere, behind one abstraction (for example the `interprocess` crate). Build and test on Windows from M1; it is the primary dev platform until Rex ships a Windows client.

The Rex adapter adds extras on top of pane opening (status, resume, Lua, events), described next.

## Rex adapter (optional extras)

**Opening a viz pane.** `easel open [--float] [--label NAME]` does the Rex work so agents don't have to:

1. Read `REX_SESSION` and `REX_BLOCK` to find the calling agent's block.
2. If a block labeled `viz:<agent block id>` already exists (`target.resolve`), reuse it.
3. Otherwise create one: `session.new_split` beside the anchor block (default right, ratio 0.45), or `session.new_layer` with `--float`, running `easel serve --socket <path>`.
4. Label it with `session.set_block_label` and print the socket path.

Use the control API via `rex api call`; fall back to `rex split -- …` if the API call fails. Never write to the agent's own PTY.

**Status (OSC 7501).** `easel serve` reports `working` while animating, `idle` when static, and `error` on a bad scene. Respect the 4,096-byte cap per sequence.

**Resume (OSC 7577).** Register `easel serve --socket <path> --restore <scene file>` so the pane comes back after a server restart. Persist the last full scene to disk on every `scene` op. Document the `resume.trust` rule the user must add to `init.lua`.

**Lua.** Ship an optional `easel.lua` with: a keybinding to toggle or zoom the viz pane, and a `rex.action` to open one beside the focused block.

**Events (stretch).** `easel watch` subscribes to session events (`block_event`, `block_closed`) and can drive a built-in "Rex overview" scene with no agent involved.

**Input.** In the pane: `space` pause, `←`/`→` scrub, `tab` cycle nodes, `enter` show a node's details, `s` save snapshot, `q` quit.

## Agent skill

Ship a skill so any agent in Rex knows easel exists and how to use it. Install with `easel skill install`, which writes to the same places Rex's own skill uses: `~/.claude/skills/easel/` for Claude Code and `~/.agents/skills/easel/` for Codex, OpenCode and Pi.

`SKILL.md` must teach, in under ~150 lines:

- When to visualize: data flow, architecture, queues and workers, progress across many tasks, geography. When not to: anything a sentence or a short table answers.
- The 3-step loop: `easel open` → `easel push` a scene → `easel emit` / `patch` for live updates.
- The primitive and behavior list, with two complete examples (packet flow, and a static SVG diagram).
- Keep scenes under ~50 nodes; prefer behaviors over repeated patches; reuse the existing viz pane.
- Use `easel summary` to check state and `easel snapshot` to look at the frame before telling the user.

Include a `easel --llms` command that prints the full protocol reference as Markdown, mirroring Rex's `/llms.txt` pattern.

## Milestones

Build in this order. Each milestone ends with its acceptance checks passing and a short demo recording.

### M0 — Spike (verify assumptions first)

- [x] On Windows: show a test image with Sixel in Windows Terminal; confirm replace-in-place and cleanup. *(WezTerm dropped as a requirement 2026-12-06; see DECISIONS and m0-spike.md.)*
- [x] Confirm `wt -w 0 split-pane` can launch `easel serve` beside the current pane.
- [ ] Kitty graphics replace-in-place and cleanup on macOS (Ghostty or kitty), since Windows can't show Kitty images.
- [ ] When Rex is available: repeat in a Rex pane on the Mac and iOS apps, and save `rex api call block_creator.list` and `rex server --help` output to `docs/rex-probe.md`.

### M1 — Core renderer

- [x] Scene types, JSON parser and validator with clear errors.
- [x] tiny-skia rasterizer for all primitives, text included. *(Globe texture is procedural until an earth map is bundled.)*
- [x] Golden-image tests: each primitive and the packet example render to PNGs that match checked-in references.

### M2 — Animation engine

- [x] Clock, behaviors (spin, pulse, tween, follow, emit, flash) and easing.
- [x] Deterministic mode (`--seed`, fixed timestep) so tests can snapshot frame N.

### M3 — Terminal backends

- [ ] Half-block backend with cell diffing and synchronized output.
- [ ] Kitty backend with image ids and placement cleanup on resize and exit; Sixel backend for Windows Terminal.
- [ ] Auto-detect plus `--backend` override; the packet demo runs at 30 fps in half-blocks without visible tearing.

### M4 — Socket + CLI

- [ ] `easel serve`, `push`, `emit`, `patch`, `summary`, `snapshot`, with one-line JSON replies.
- [ ] A 200-line scripted session from a fake agent runs with no dropped ops.

### M5 — Host adapters (Windows Terminal first, Rex when available)

- [ ] `easel open` creates or reuses a labeled split or floating layer beside `REX_BLOCK`.
- [ ] OSC 7501 status shows in Rex Activity; OSC 7577 restores the last scene after a server restart.
- [ ] Optional `easel.lua` toggle binding works.

### M6 — Agent skill + demos

- [ ] `easel skill install` and `easel --llms`.
- [ ] Claude Code, given only the skill, produces a working packet-flow visualization from the prompt "show me how jobs move through the worker pool".
- [ ] Demos: packet flow, spinning globe with markers, static SVG architecture diagram.

### M7 (later) — Native block backend

- [ ] Only after Superlogical documents block plugins: a `--block-dir` plugin exposing a `viz` flavor that reuses the same core.

## Open questions and risks

| Item | Why it matters | How to resolve |
|---|---|---|
| Does the Rex iOS app render Kitty images? | Decides whether the phone gets pixels or half-blocks | M0 spike on a real device |
| Bandwidth of animated Kitty frames to remote clients | Every client receives every frame over the PTY stream | Measure kbps in M3; enforce `--max-kbps` |
| Can block plugins draw custom content on clients? | Decides whether M7 is possible at all | Ask in the Rex Discord; watch the "Block Plugins" docs page |
| Block plugin protocol is undocumented | Building on it now risks breakage and empty blocks | Do not build M7 until documented |
| Rex runs inside tmux for some users | Kitty graphics usually break under tmux | Detect `$TMUX`; force half-blocks |
| Control API revision changes | `easel open` could break on upgrade | Pin to the revision from `rex api list`; fall back to the CLI |
| Scene complexity from agents | Huge scenes hurt frame rate | Cap nodes (default 500) and particles (default 2,000); return an error, not a slowdown |

**Preference to confirm with Miles before M3:** Rust is recommended for the stack. Switch only if he asks.

## References

- Rex Server API reference
- Rex CLI commands
- Rex Lua scripts
- Rex custom actions
- Rex docs index
- A deep dive into Rex (Flavio Copes): block creators, OSC 7501/7577, Lua, control API
- Rex use cases (Bitdoze): Kitty graphics support, agents drawing diagrams in panes
- cmod issue on Rex block plugins: `--block-dir` flags, undocumented protocol
- Herdr: comparable agent multiplexer; possible future backend

*(Links were not included in the original handoff text; add URLs here as they're collected.)*
