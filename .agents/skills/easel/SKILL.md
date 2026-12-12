---
name: easel
description: Paint, animate, and show live Easel scenes in a terminal. Use for requests to visualize something with Easel, draw in a terminal pane, render as you write, or walk through a scene with camera beats.
---

# Easel

Start with the thing the user wants to see. Put a recognizable first frame in their viewer as soon as you have it. Add motion, detail, or explanation to that frame while they watch.

## Draw a new animation

Run `easel prompt "the user's request"` to get the self-contained sketch API and drawing guidance from the installed player. Write a JavaScript `function draw(t)` that computes each frame from elapsed seconds. For illustrated subjects, place a consistent light source, choose highlight, midtone and shadow colors, and carry texture with the moving object. The `shade` fill works for curved and planar surfaces. Use sprite palettes or a `bitmap` callback for hand-placed pixels. Keep diagram text legible against quiet surfaces.

Run `easel example` to list the bundled editable sketches. Choose a relevant reference when the request calls for it: `easel example planet` shows a rotating surface under fixed light, `easel example loom` shows woven stitches, and `easel example ironworks` paints a whole dithered pixel-art scene through one bitmap. `easel play --example NAME` plays a bundled sketch from any directory.

Save the drawing as `sketch.js`. Open a new viewer with `easel open sketch.js`, using the host targeting below where necessary. For an existing viewer, run `easel expand sketch.js | easel send --to "$viewer"`. Check a still at a meaningful time for the requested action, lighting, and material detail.

## Get the first frame on screen

For “show me,” open the viewer yourself. In an interactive Rex or Ghostty pane, run `viewer=$(easel open)`. In background Rex work, pass `--host rex --session SESSION_ID --block BLOCK_ID` using the task’s verified source pane. In Ghostty on macOS, use `--host ghostty --surface SURFACE_ID` for an explicit target. Keep the returned name for later sends. In another terminal, `easel play sketch.jsonl` plays a saved scene in the foreground. For an image deliverable, use `easel render` directly.

For a flow or dependency diagram, the first frame can be one object. From a scratch directory, with the viewer name in `$viewer`, replace these labels and connections with the subject of the request:

```sh
tee sketch.jsonl <<'JSON' | easel send --to "$viewer"
{"layout":"graph","nodes":["input","parse","output"],"edges":[["input","parse"],["parse","output"]]}
JSON
```

The graph engine places and connects the nodes. Send the whole revised graph to reflow it when the topology changes. For a freeform scene, start with a silhouette and animate a property. For example, this single object draws an orbit:

```json
{"canvas":[320,180],"nodes":[{"type":"circle","x":160,"y":90,"r":24,"fill":"warn"},{"id":"moon","type":"circle","x":"=160+70*cos(t)","y":"=90+42*sin(t)","r":6,"fill":"accent"}]}
```

## Build on what is visible

- Give changing elements stable IDs. A single `easel send --to "$viewer" '{"op":"patch","id":"parse","fill":"good"}'` highlights the active stage immediately. For a stream, keep one sender open, flush each complete JSON object, and read its reply before sending the next. Pipe the stream through `tee -a sketch.jsonl` when you want a replayable copy. Give saved updates an `at` time or use a story to preserve their pacing.
- For repeated elements, define a template once with `defs` and instantiate it with `use`. For a detailed illustration, an image layer can carry the artwork while a few named nodes carry the motion. Keep relative image assets alongside the scene and use a viewer rooted in that directory.
- For “walk me through it,” adapt [the playable tour starter](assets/tour.jsonl). The `view` frames the world, a `screen` caption stays readable, and each story beat names its subject with `focus`. A list of IDs makes a wider shot between close-ups. Edit the beats to fit what the viewer should notice.
- Opening a file seeds a **new** sibling viewer. If the viewer is already open, send the scene to its returned name to replace the drawing. For a finished animation, inspect a meaningful moment with `easel render sketch.jsonl --at 2 -o preview.png` or sample the sequence with `easel check sketch.jsonl --sheet sheet.png`. For a still, inspect the render at the intended size.

For less common shapes, paths, formulas, and story steps, consult the [scene language reference](https://github.com/mileschandler/easel/blob/main/docs/LANGUAGE.md) as needed.
