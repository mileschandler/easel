# Proposal: an engine layer that makes easel cheap to write

**Status:** built (2026-12-06) as `crates/easel-engine`. The runnable version of the mock-up is
[`examples/explainer-engine.jsonl`](../../examples/explainer-engine.jsonl); see also `examples/earth.jsonl`.
Differences from the mock: copy numbers in strings are `$#` (ids still take `#`), `null` drops a prop,
and `focus` also takes a world box `[x, y, w, h]`.
**Rule (DECISIONS, 2026-12-06):** the engine only helps agents write easel JSON. It knows no domain
nouns (service, worker, packet...) and no named effects (flash, pulse, spin...). Those live in the
scene the agent writes, as its own `defs` and `let` values.

## The experiment

[`explainer.engine.jsonl`](explainer.engine.jsonl) is [`examples/explainer.jsonl`](../../examples/explainer.jsonl)
(the hand-written WebSocket and row-lock explainer) rewritten as if the mechanisms below existed.
It tells the same story, beat for beat. Measured with comments and whitespace removed:

| | today | with the engine | change |
|---|---|---|---|
| size | 18,471 bytes, about 5,100 tokens | 6,219 bytes, about 1,700 tokens | **3x smaller** |
| numbers written by hand (coordinates, sizes, times) | 861 | 147 | **6x fewer** |
| absolute times (`"at": 13.7`) | 87 | 0 | gone |
| path strings copied between nodes | 33 | 0 | gone |

The size win is 3x, not the 10x hoped for. What is left is mostly the story itself: captions,
labels and the order of events, which no engine can write for the agent. The bigger win is the
second row: almost every number an agent could get wrong is gone. Wrong numbers are what caused the
render-and-fix rounds, so the real saving is in iterations, not just in first-draft tokens.

## The mechanisms, ranked by what they removed

1. **Links and travel**: `"links": [{"from": "gw", "to": "q"}]` routes a connector between two
   nodes. `{"travel": X, "along": "gw>q", "for": 0.9}` moves X along it; adding `"rate"` makes it a
   stream. This removed all 33 copied path strings and every follow/spawn block.
2. **Sequencing**: a `story` of `beats`, each with `steps` that run in order. `"with": "prev"` runs
   a step alongside the previous one, `"start": "+0.8"` adds a delay, and `each` + `stagger`
   repeats steps over a list. This removed all 87 absolute times, and the agent can now insert a
   step without retiming everything after it.
3. **Layout**: `"layout": "row" | "column"`, `gap`, `pad`, `align`. This removed nearly every
   coordinate. Sizes stay the agent's choice.
4. **Definitions**: `"defs": {"box": {"args": {...}, ...}}`, then `{"use": "box", ...}`. Copies get
   `#` in ids and labels (`"id": "w#", "copies": 3` makes w1, w2, w3). This removed the repeated
   styles: 8 database rows, 5 slots and 6 boxes become one line each.
5. **Named values**: `"let"` holds any value, including a keyframe animation (`"flash"`, `"pop"`),
   used as `"$flash"`. This is how a scene gets its own effects without easel naming any.
6. **Anchors**: `"at": "@r101.right"`, `"to": "@s1"`, plus `dx`, `dy`. Things placed relative to
   other things, so layout changes don't break them.
7. **Camera**: `"focus": ["q", "w1", "w2", "w3"]` frames those nodes, replacing hand-computed camera
   x, y and scale (and the formula comment the original needed to explain them).

Small supporting pieces: `"screen": true` (stays put while the camera moves), `"chars"` (how much of
a text is shown, animatable, for typing effects), `"text_to"` (which node a beat's `text` goes to),
and percentages in sizes (`"w": "90%"` of the parent).

## How it fits the layers

The engine is a **compiler from this richer JSON to today's scene ops**. It runs before the
animator, so `easel-gfx` and the live viewer don't change, and the output can always be inspected as
plain scene JSON (`easel expand file.jsonl` would print it). Agents can mix both levels in one
file: anything the mechanisms can't say, they write as raw nodes and ops, as today.

## Open questions

- **Link routing:** straight, curved or orthogonal by default? The original used S-curves between
  columns. A simple rule (horizontal S-curve between side anchors) covers it; the agent can override.
- **What "focus" frames:** the nodes' bounding box plus a margin, fitted to the view, is the obvious
  rule. Does the caption bar need to be excluded from the view (the original reserved 56 px)?
- **Steps that wait on state:** `"each"` covers today's needs. Real branching (if, loops on data) is
  out of scope until a scene needs it.

## Suggested build order

1. **Sequencing** (`story`, `beats`, `steps`, `with`, `start`, `each`, `stagger`): pure timing, no
   geometry, easy to test, and it removes the most error-prone numbers.
2. **Definitions and named values** (`defs`, `use`, `args`, `#` copies, `let`): pure text expansion.
3. **Layout and anchors** (`row`, `column`, `gap`, `pad`, `@id.side`): needs node bounds.
4. **Links, travel and camera focus**: build on anchors.

After each step, rewrite this explainer for real (not as a mock) and record the numbers above.
