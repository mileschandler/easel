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
