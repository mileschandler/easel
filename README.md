# easel

Live, animated visuals for AI coding agents, in a terminal pane beside them.

![Isometric trace of GET /orders. After a Redis cache miss, PostgreSQL takes 760 ms of the 840 ms response. A worker handles a queued job on a separate path.](docs/images/orders-request-stack.gif)

Play the trace in your terminal with `easel play examples/gallery/orders-request-stack.json`, or browse the [example gallery](examples/gallery).

An agent can write a JavaScript drawing or stream JSON scene edits with keyframes, formulas and shaders. Easel plays the result as pixel art at 15–30 fps without calling the agent again. Any terminal works: Kitty
graphics, Sixel, or true-colour half-blocks.

Status: rendering, the scene language, live updates, Windows Terminal setup, and sibling
viewers in Rex and Ghostty on macOS work. Decisions are logged in [docs/DECISIONS.md](docs/DECISIONS.md);
the original design is [docs/HANDOFF.md](docs/HANDOFF.md).

## Shaded pixel art

Play a bundled sketch from any directory, or export its source to use as a starting point.

```sh
easel play --example planet
easel example                  # list all eleven sketches
easel example loom > scarf.js  # edit the drawing and play it with easel play scarf.js
```

For a new subject, `easel prompt "your animation request"` prints the drawing API and the pixel-art guidance for a fresh agent. Use `shade(highlight, midtone, shadow, "round")` for a curved surface, a sprite palette for hand-placed accents, or `bitmap` for per-pixel lighting and texture. [See three before-and-after animations](docs/images/shaded-comparison.gif)

## Layout

Each layer only knows the one below it.

| Crate | Role | Knows about |
|---|---|---|
| `crates/easel-gfx` | 2D drawing and animation runtime: a `Stage` of nodes rendered at any moment `t` to RGBA, plus looks (pixel grain, palettes). | pixels only |
| `crates/easel-scene` | The scene language, including JSON scenes, live ops and time-sampled JavaScript drawings compiled to a `Stage`. | easel-gfx |
| `crates/easel-engine` | Shorthand that expands to plain scene ops: `let`, `defs`, `layout`, `"@id.side"` pins, `links`, a `story` of steps, camera `focus`. Knows no domain nouns or named effects; `easel expand` shows its output. | serde_json only |
| `crates/easel-term` | Show frames in a terminal over the TTY: probe what it can draw, encode Kitty / Sixel / half-blocks, keys. Protocols, never terminal brands. | easel-gfx |
| `crates/easel-host` | Integration with specific terminal applications: Windows Terminal profile setup and opening sibling panes in Rex and Ghostty. | nothing |
| `crates/easel` | The `easel` command, including `render`, `play`, `open`, `send` and `setup`. | all of the above |

## Open beside your agent

Install the release CLI from this checkout with `cargo install --locked --path crates/easel`.
In an interactive Ghostty or Rex terminal, try:

```sh
viewer=$(easel open examples/packets.json)
easel send --to "$viewer" '{"op":"patch","id":"q","label":"queue (7)","fill":"#ee3344"}'
```

`open` returns the viewer name once the live channel answers. Run it from the same anchor
again to reuse its viewer and preserve the scene. A file seeds a newly opened viewer.
If you move the viewer to another tab, opening again with the default name creates a
new sibling. An explicitly named viewer reports its placement conflict so you can
choose another name or move it back. Use `--name NAME` to choose a different viewer. Press **q** in the viewer to quit.

* **Rex:** The split opens to the right and leaves focus on the agent. Interactive opens verify the inherited pane. For background
  agents pass `--host rex --session SESSION_ID --block BLOCK_ID` using the task’s
  recorded source pane. Run Easel on the Rex host that owns the pane; `send` uses
  loopback and the local user's session directory.
* **Ghostty 1.3+ on macOS:** The interactive command uses the focused terminal.
  For automation, pass `--host ghostty --surface SURFACE_ID`. To explicitly target
  the current focus, use `--surface focused`. A foreground script can obtain the ID with
  `osascript -e 'tell application "Ghostty" to get id of focused terminal of selected tab of front window'`.
  macOS may ask for Automation access. Both hosts use normal terminal graphics.

## Render as you write

Open a viewer, start one sender, and enter the following objects one at a time.
Each update appears when you finish the object and press Enter.

```sh
viewer=$(easel open --name sketch)
easel send --to "$viewer"
```

```jsonl
{"op":"scene","canvas":[320,180],"nodes":[]}
{"op":"add","id":"api","type":"rect","x":40,"y":60,"w":100,"h":42,"label":"API"}
{"op":"patch","id":"api","label":"API online","fill":"good"}
```

For an agent or script, keep the sender's stdin open. Write and flush an object,
then read one JSON reply line from stdout before writing the next update. A pipe
forwards the object as soon as its closing brace arrives. Multi-line objects
work too. To keep a replayable copy of one-object-per-line output as you draw:

```sh
your-scene-generator | tee sketch.jsonl | easel send --to "$viewer"
```

A viewer error returns `"ok":false` and the stream accepts the next operation.
Malformed JSON stops the sender and reports the operation number. Earlier updates
stay visible. Close stdin to finish the stream and leave the viewer running.
The sender exits nonzero if any operation failed.

## Draw a graph from nodes and edges

Set `"layout":"graph"` on a scene. Easel sizes the cards from their labels,
places connected nodes in layers, and fits the canvas around the result.

```json
{"layout":"graph","nodes":["buoy","broker","archive","alert"],"edges":[["buoy","broker"],["broker","archive"],["broker","alert"]]}
```

Render the [Stormwire example](examples/stormwire-graph.json) with
`easel render examples/stormwire-graph.json`, or stream it to a running viewer
with `easel send --to "$viewer" < examples/stormwire-graph.json`. Send the full
updated graph to lay it out again after adding a service or connection.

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

## From a fresh prompt to an animation

Run `easel prompt "your animation request"` and give its output to a fresh agent. Save the reply as `sketch.js`, then run `easel play sketch.js`. The prompt contains the drawing API. The writer can use ordinary JavaScript loops, coordinates, colors and time, including a function that chooses the color of each pixel.

```sh
easel prompt "A ribbon twisting into a figure eight" | (
  cd "$(mktemp -d)" || exit 1
  codex exec --ignore-user-config --ephemeral --skip-git-repo-check \
    --disable plugins --disable hooks --disable apps --disable shell_tool --disable memories \
    --enable skip_host_skill_discovery -s read-only -c 'project_doc_max_bytes=0' \
    -c 'web_search="disabled"' -m gpt-5.6-luna -c 'model_reasoning_effort="low"' -
) > sketch.js
easel play sketch.js
```

The ten-task benchmark averaged 23.02 seconds from cold prompt to terminal animation across 30 trials. [Results and animated examples](docs/EXPERIMENT-cold.md)

The player embeds QuickJS. Building it from source requires Cargo and a C toolchain. Existing JSON scenes, live updates and the three terminal backends use the same renderer.

## Writing scenes and benchmarking

The scene language, for people and agents: [`docs/LANGUAGE.md`](docs/LANGUAGE.md).
Benchmarks (render speed, and how well an agent makes scenes): [`bench/README.md`](bench/README.md).

```sh
cargo run --release -p easel -- check examples/earth.jsonl --sheet sheet.png   # plain checks + 8 stills
cargo run --release -p easel -- bench                                          # render time and bytes per frame
cargo bench-agent run --tasks planet --runs 1                                 # one agent task, checked and judged
```
