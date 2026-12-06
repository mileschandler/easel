# Experiment: a cinematic explainer with today's scene language

**Date:** 2026-12-06. **File:** `examples/explainer.jsonl` (about 150 lines, 45 seconds, 5 beats).
**Question:** can the current language produce a rich "explain my app" visual, with camera moves,
data on wires, workers waking up and row locks? And where does it fight the author?

**Result:** yes. Miles watched it and said it "wasn't bad at all". It took one draft and two fix
passes, all done by hand, by someone who knows the engine well. An agent would struggle at the
points below.

## What worked

- Keyframes, `animate` tweens and eases carried every motion, including the camera.
- `follow` and `spawn` made data on wires and the "everything flowing" finale.
- Vector text stays crisp at any zoom, and the Hack font gives the TUI feel.
- A fixed header and caption bar outside the camera group works as a TUI-style overlay.
- `steps(N)` easing on a sliding cover makes a passable typewriter effect.
- Sixel in Windows Terminal kept up.

## Where it hurt (what layer 2 is missing)

1. **No camera.** I faked one with a group's x, y and scale. Edges and `emit` don't follow group
   transforms, so I couldn't use them: wires became hand-written path strings, and packets
   became `add` + `follow` + `end` with the same path pasted in again.
2. **Camera maths by hand.** Every shot needed `x = 400 - s*Px`, `y = 209 - s*Py`, and I got the
   framing wrong first because the header and caption bars cover part of the screen. Wanted:
   `focus: ["w1", "db"]` with padding, fitted to the visible area automatically.
3. **Absolute timestamps.** There are about 110 ops, each with an `"at"`. Inserting a beat means
   shifting everything after it. Wanted: sequenced beats ("after the last one", "wait 1s",
   "when this packet arrives").
4. **No reusable pieces.** The labelled-packet group appears about 12 times and the padlock
   twice, each a copy with fresh child ids. Wanted: components or templates with parameters.
5. **Layout by hand.** Every box and row position was computed manually. Wanted: rows,
   columns, stacks and graph layout.
6. **Text that doesn't fit goes unnoticed.** Labels overflowed their boxes when zoomed in, and
   queue slot labels overflowed their slots. I only found out by looking at PNGs. Wanted: fit
   warnings in replies, or shrink-to-fit.
7. **Typewriter is a hack.** It's a cover rect sliding right, with the character count worked out
   by hand. Wanted: a real text reveal.
8. **State styling is ad hoc.** Locked, done and waiting were hand-picked hex colours. Wanted:
   semantic tints such as `warn-dim` and `good-dim`, or named states.
9. **Boilerplate ids.** Every child needs a unique id (`m1d`, `m1t`, ...).

## Takeaway

The engine is capable enough for this. The work is in the language: camera, sequencing,
components and layout would cut this file to a fraction of its size and remove most of the
places an agent would go wrong.
