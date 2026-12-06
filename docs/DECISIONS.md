# Decisions

Log each decision as it is made: date, decision, why, who.

| Date | Decision | Why | By |
|---|---|---|---|
| 2026-12-06 | Start in Rust with the four-crate workspace from the handoff | Handoff recommends Rust; to be confirmed with Miles before M3 | Handoff |
| 2026-12-06 | Windows is the primary dev platform | Rex has no Windows client yet; build and test on Windows from M1 | Handoff |
| 2026-12-06 | Test Kitty graphics on Windows with WezTerm; defer Ghostty | Ghostty has no official Windows build; WSL setup not worth it for M0 | Miles |
| 2026-12-06 | Windows Terminal + Sixel is the Windows pixel path; half-blocks everywhere else on Windows | M0: ConPTY in WezTerm 20240203 drops Kitty and Sixel sequences | M0 spike |
| 2026-12-06 | WezTerm is not a requirement: no WezTerm checks in M0, no WezTerm adapter required in M5 (the spike's split code may stay) | Miles doesn't use it; on Windows it can't show images anyway (ConPTY) | Miles |
| 2026-12-06 | Protocol details the handoff left open (M1): `circle`/`globe` x,y is the centre; `text` y is the vertical centre, `align` left/center/right; `line` runs x,y → x2,y2; `path` d is offset by x,y; `rect` r is the corner radius (default 6); `globe` lat tilts toward the viewer, lon turns it; tokens add `bg`, `surface`, `fg`, `white`, `black`, `none` | Needed to render; easy to change before M6 publishes the skill | Claude (M1) |
| 2026-12-06 | Unknown props, props that don't apply to a type, unknown edge/behavior targets are errors, not ignored | Agents fix what they're told about; silently ignored typos look like rendering bugs | Claude (M1) |
| 2026-12-06 | Edges draw above nodes with z <= 0 and below nodes with z > 0 | Edges between a group's children were hidden under the group's background | Claude (M1) |
| 2026-12-06 | Text uses the bundled Hack font (via the `epaint_default_fonts` crate), including SVG text | Same pixels on every machine for golden tests; monospaced, so text boxes are exact | Claude (M1) |
| 2026-12-06 | Globe uses a procedural graticule texture until a public-domain earth map is chosen; `texture` takes any equirectangular PNG | Bundling an earth image means downloading one: needs Miles's OK | Claude (M1) |
| 2026-12-06 | Behavior parameters and defaults (M2): `spin {rate: deg/s=30}`; `pulse {period: ms=1200, min: opacity=0.35, scale: 0}`; `tween {prop, to, from?, ms=400, ease=in-out}`; `follow {path: "edge:a->b" or SVG path data, ms=1000, ease=linear, remove=false, loop=false}`; `emit {rate=2 (max 60), shape: dot/square, color=accent, size=5, speed=220 units/s or ms, jitter=0}`; `flash {color=accent, ms=500}`; eases: linear, in, out, in-out | Needed to run; documented in the skill at M6 | Claude (M2) |
| 2026-12-06 | Nodes gain `rotate` (degrees) and `scale` props; `spin` turns a globe's `lon` and rotates anything else; text can scale but not rotate | Spin and pulse need them; agents can use them directly too | Claude (M2) |
| 2026-12-06 | The op protocol (scene/add/patch/remove/edge/emit/behave/summary/snapshot) lives in rexviz-core; M4 only adds the socket and CLI around it | Ops are pure state changes; testing them without I/O is simpler | Claude (M2) |
| 2026-12-06 | A new behavior of the same kind on the same target replaces the old one (tweens: same prop), and a replacing tween starts from what's on screen | No stacking surprises; no visual jumps | Claude (M2) |
| 2026-12-06 | `emit` ops take `then: {flash: {node?, color?, ms?}}` and/or `{patch: {id, ...}}`, checked when sent | Lets an agent say "when it arrives, update the counter" in one op | Claude (M2) |
| 2026-12-06 | After a long gap (paused, hidden pane), emitters skip particles that would already have landed instead of bursting | Matches "resume from timestamps so nothing is lost" without a flood of particles | Claude (M2) |
| 2026-12-06 | Particle limit (2000) is checked when an emitter is attached, from its steady-state count, and for each one-shot emit | Errors instead of slowdowns, as the handoff asks | Claude (M2) |
| 2026-12-06 | Scripts for `rexviz render`: a stream of JSON ops (may span lines, `//` comments), each with optional `"at"` ms; a bare scene document counts as a scene op | Deterministic replays for tests and demos | Claude (M2) |
| 2026-12-06 | Replies are written with `"ok"` first: `{"ok":true}`, `{"ok":false,"error":"..."}`, plus `summary`/`snapshot` fields | Matches the handoff's examples | Claude (M2) |
| 2026-12-06 | **Direction change:** rexviz is three layers: (1) a general Rust terminal graphics runtime that can draw and animate anything 2D and output to any terminal; (2) a scene language compiled to layer-1 calls; (3) an agent layer that turns instructions into scene language (a skill/prompt first; a custom-trained model possibly later) | Miles wants a general primitive, not a diagram tool with baked-in features | Miles |
| 2026-12-06 | No baked-in high-level primitives in the engine: `globe` and the named behaviors (`spin`, `pulse`, `flash`, etc.) go; animation becomes general (keyframes, easing, formulas of time on any property). Any convenience presets live in the scene language, not engine code | Supersedes the M1/M2 behavior and globe decisions above | Miles |
| 2026-12-06 | 2D only; no 3D. Per-pixel shading is a general runtime feature (a lit sphere becomes something built with it) | Keeps layer 1 focused; 3D could later sit on top of the same runtime if ever needed | Miles |
