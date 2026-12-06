# rexviz

Live, animated visuals for AI coding agents, in a terminal pane beside them.

An agent describes a scene once (nodes, edges, behaviors) in a small declarative
JSON protocol; rexviz animates it at 30–60 fps without the agent in the frame
loop. Works in any modern terminal via Kitty graphics, Sixel or half-blocks, with
Rex as the best-supported host.

Status: **M2 done** — scenes parse, validate, animate (spin, pulse, tween, follow, emit, flash) and render to PNG or animated PNG. No terminal output or socket yet. The full design and milestones are in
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

Requires a recent stable Rust (developed on 1.100) (edition 2021, workspace inheritance).

```sh
cargo build
cargo test
cargo run -p rexviz -- render examples/packets.json        # writes examples/packets.png
cargo run -p rexviz -- render examples/packets.json --summary
cargo run -p rexviz -- render examples/packets-live.jsonl --at 667          # one moment of a script
cargo run -p rexviz -- render examples/packets-live.jsonl --frames 90 --size 640x360  # animated PNG
```

Golden images live in `crates/rexviz-core/tests/golden/`. After an intended rendering
change, regenerate them with `REXVIZ_BLESS=1 cargo test -p rexviz-core --test golden`
and look at the diffs before committing.
