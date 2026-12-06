# rexviz

Live, animated visuals for AI coding agents, in a terminal pane beside them.

An agent describes a scene once (nodes, edges, behaviors) in a small declarative
JSON protocol; rexviz animates it at 30–60 fps without the agent in the frame
loop. Works in any modern terminal via Kitty graphics, Sixel or half-blocks, with
Rex as the best-supported host.

Status: **pre-M0** — scaffold only. The full design and milestones are in
[docs/HANDOFF.md](docs/HANDOFF.md); decisions are logged in
[docs/DECISIONS.md](docs/DECISIONS.md).

## Layout

| Crate | Role |
|---|---|
| `crates/rexviz-core` | Scene model, validation, animation clock, rasterizer. No I/O. |
| `crates/rexviz-term` | Kitty, Sixel, half-block and text backends; input handling. |
| `crates/rexviz-rex` | Rex integration: open, labels, OSC 7501/7577, control API. |
| `crates/rexviz` | Binary: CLI, socket server, skill installer. |

## Build

Requires Rust 1.75 or newer (edition 2021, workspace inheritance).

```sh
cargo build
cargo test
```
