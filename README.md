# easel

Live, animated visuals for AI coding agents, in a terminal pane beside them.

An agent describes a scene in a small JSON language (nodes with animatable properties,
keyframes, formulas, shaders) and streams changes to it; easel draws it as fine-grained
pixel art at 15–30 fps without the agent in the frame loop. Any terminal works: Kitty
graphics, Sixel, or true-colour half-blocks.

Status: rendering, the scene language, the live viewer (`easel play` / `easel send`) and
Windows Terminal setup work. Next: opening a pane for the agent (`easel open`), the
agent skill, and Ghostty. Decisions are logged in [docs/DECISIONS.md](docs/DECISIONS.md);
the original design is [docs/HANDOFF.md](docs/HANDOFF.md).

## Layout

Each layer only knows the one below it.

| Crate | Role | Knows about |
|---|---|---|
| `crates/easel-gfx` | 2D drawing and animation runtime: a `Stage` of nodes rendered at any moment `t` to RGBA, plus looks (pixel grain, palettes). | pixels only |
| `crates/easel-scene` | The scene language: JSON scenes and ops compiled to a `Stage`. | easel-gfx |
| `crates/easel-engine` | Shorthand that expands to plain scene ops: `let`, `defs`, `layout`, `"@id.side"` pins, `links`, a `story` of steps, camera `focus`. Knows no domain nouns or named effects; `easel expand` shows its output. | serde_json only |
| `crates/easel-term` | Show frames in a terminal over the TTY: probe what it can draw, encode Kitty / Sixel / half-blocks, keys. Protocols, never terminal brands. | easel-gfx |
| `crates/easel-host` | Integration with specific terminal applications: setup (Windows Terminal profile) and, later, opening panes. | nothing |
| `crates/easel` | The `easel` command: `render`, `play`, `send`, `setup`. | all of the above |

**Adding a terminal (e.g. Ghostty).** Ghostty speaks Kitty graphics, which `easel-term`
already detects and draws. Work that is Ghostty-specific goes in `easel-host` (a `Host`
variant and module: how to open a split; no profile is needed). Protocol work that
benefits every Kitty terminal (shared-memory transmission, HiDPI sizing) goes in
`easel-term` (`encode.rs`, `probe.rs`).

## Build

Requires a recent stable Rust (developed on 1.100) (edition 2021, workspace inheritance).

```sh
cargo build
cargo test
cargo run -p easel -- render examples/packets.json        # writes examples/packets.png
cargo run -p easel -- play examples/gfx-explained.jsonl    # live in this terminal (q quits)
cargo run -p easel -- render examples/packets.json --summary
cargo run -p easel -- render examples/packets-live.jsonl --at 0.66         # one moment of a script (seconds)
cargo run -p easel -- render examples/packets-live.jsonl --frames 90 --size 640x360  # animated PNG
cargo run -p easel-gfx --example showcase -- .                        # the Rust library on its own
```

Golden images live in `crates/easel-scene/tests/golden/`. After an intended rendering
change, regenerate them with `EASEL_BLESS=1 cargo test -p easel-scene --test golden`
and look at the diffs before committing.

## Writing scenes and benchmarking

The scene language, for people and agents: [`docs/LANGUAGE.md`](docs/LANGUAGE.md).
Benchmarks (render speed, and how well an agent makes scenes): [`bench/README.md`](bench/README.md).

```sh
cargo run --release -p easel -- check examples/earth.jsonl --sheet sheet.png   # plain checks + 8 stills
cargo run --release -p easel -- bench                                          # render time and bytes per frame
cargo bench-agent run --tasks planet --runs 1                                 # one agent task, checked and judged
```
