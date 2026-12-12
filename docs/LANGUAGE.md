# The easel scene language: a reference for agents

easel turns JSON into animated pixel graphics in a terminal. You write a file, check it,
look at stills, fix, repeat. This page is everything you need; `examples/` has full scenes
(`earth.jsonl` and `explainer-engine.jsonl` use every feature below).

## Procedural sketches

A file starting with `function draw(t) {` is a JavaScript sketch. The player samples it at the requested time in seconds. Compute each frame from `t` so seeking, replay, contact sheets and live playback agree. The default canvas is 320×180. `easel prompt` prints the complete drawing API, including sprites, transforms, time-stamped waypoints and per-pixel drawing.

```js
function draw(t) {
  clear("#122037");
  bitmap(32, 26, 128, 64, (x, y) => {
    const wave = Math.sin(x / 9 + t * 3) + Math.cos(y / 7 - t);
    return wave > 0 ? 0x47b8a8 : 0xffab70;
  }, 2);
}
```

`bitmap(x,y,w,h,paint,scale)` samples a packed 24-bit RGB integer or `null` for each transparent pixel. Larger pictures can combine layers. `group(x,y,degrees,paint)` moves a whole assembly around its local origin. `track(t,[[time,x,y],...])` returns interpolated coordinates and holds the endpoints. For directional pixel shading use `shade(highlight,midtone,shadow)` as a shape fill. Add `"round"` as its fourth argument for a highlight on the upper left of a curved surface. Paint coordinates follow the local geometry, including moving groups. Sprites can use separate palette entries for lit, shaded and textured pixels. Sketches render as crisp pixel art at one art pixel per canvas unit, and their `rect` corners are square. `look(value)` takes any scene look: `look("smooth")` gives anti-aliased vectors, and `look({pixel:90})` gives a coarser grain. A sketch runs without Node or browser APIs. Each sample has a 200 ms JavaScript execution budget and the VM has a 16 MiB heap limit.

Use `easel render sketch.js --at 2`, `easel check sketch.js --seconds 12 --sheet sheet.png`, or `easel open sketch.js`. To replace the drawing in a running viewer, pipe `easel expand sketch.js` to `easel send --to NAME`. A successful editing op on an individual sketch node freezes the current frame for further node edits.

## The loop

```sh
easel check scene.jsonl --sheet sheet.png   # pass/fail checks + 8 stills across the run
easel render scene.jsonl --at 3.5           # one still (scene.png) at 3.5 s
easel render scene.jsonl --at 2 --summary   # the scene as text: every node, where it is
easel expand scene.jsonl                    # the plain ops your shorthand became
easel play scene.jsonl                      # live in the terminal (q quits)
```

Errors name the node and the prop and say what is allowed: read them and fix that line.

## Files

A file is a list of JSON documents (a `.jsonl`; documents may span lines; lines starting
with `//` are comments). The first is the scene; later ones are ops, each with an optional
`"at"` (seconds). A single scene can be a `.json`.

```json
{"canvas":[800,450],"background":"bg","nodes":[
  {"id":"sun","type":"circle","x":400,"y":225,"r":"=60 + 8*sin(t*2)","fill":"warn","stroke":"none"}]}
```

Coordinates are in canvas units, origin top-left, y down. The output is scaled to fit.

## Nodes

Every node has an `id` (letters, digits, `_`, `-`; no spaces or `#`) and a `type`.

| type | needs | also |
|---|---|---|
| rect | x y w h (x, y = top-left) | r (corner radius), notch, label |
| circle | x y r (x, y = centre) | label |
| ellipse | x y rx ry | label |
| line | x y x2 y2 | arrow (true) |
| arc | x y r sweep (degrees) | from (start angle) |
| polygon | points `[[x,y],...]` | closed |
| path | d (SVG path data) | |
| text | x y text | size (16), align (left, center, right), font (pixel, mono), chars |
| group | children | clip (`[x,y,w,h]` or path data); children are relative to it |
| image | x y src (PNG path) | w h |
| svg | x y svg (markup) | w h |
| shader | x y, and w h (box) or r (circle) | per-pixel colour, see Shaders |
| sprite | x y pixels (rows of characters) | colors (`{"char": colour}`), px (4) |

- **Paint** (shapes and text): `fill`, `stroke`, `width`, `dash` `[on, off]`, `dash_offset`,
  `cap`, `join`, `trim` (0..1 of the outline drawn, or `[start, end]`), `shadow`, `bevel`.
  Lines and arcs take stroke props only.
- **Any node:** `x y rotate scale scale_x scale_y opacity z blend start end copies spawn follow`.
  `z` orders drawing (higher on top); `start`/`end` are seconds when it appears and goes.
- **`label`** puts centred text on a shape; `size` and `font` style it.
- **Text** `y` is the middle of the line. `chars` (0..1, animatable) shows only that
  fraction of the characters: typing is `"chars":{"keys":[[0,0],[1.5,1]]}`.

## Colours

Theme names: `bg surface fg muted accent good warn bad white black`; or `#rgb`, `#rrggbb`,
`#rrggbbaa`; or `"none"`. Gradients: `{"linear":[x0,y0,x1,y1],"stops":["#123","#456"]}` and
`{"radial":[cx,cy,r],"stops":[[0,"#fff"],[1,"#fff0"]]}`, in 0..1 of the shape's box.

## Values that move

Any number, colour or text prop can be:

- a constant: `100`, `"accent"`;
- a **formula** (a string starting `=`): `"=200 + 80*sin(t*2)"`. Text uses `{...}` holes:
  `"=score {round(t*10)}"`;
- **keyframes**: `{"keys":[[0,0],[0.5,100,"out-cubic"],[1,80]],"repeat":"forever","alternate":true,"delay":0.2}`,
  times in seconds from when the node appears (or from the op that set it); the third item
  eases into that key.

Formula variables: `t` (seconds since the scene started), `life` (seconds since this node
appeared), `i` (copy index from 0), `n` (number of copies). Functions: `sin cos tan asin
acos atan atan2 sqrt abs floor ceil round fract sign exp ln log10 pow mod step min max
clamp lerp smoothstep length2 rand noise pingpong deg rad`; constants `pi tau`; operators
`+ - * / % ^ < > <= >= == != && || ! ?:`. `rand(i)` is a fixed random number per copy,
`noise(x, y)` smooth noise in 0..1, `pingpong(x)` goes 0 to 1 and back.

Eases: `linear hold ease ease-in ease-out ease-in-out in-sine out-sine in-out-sine in-quad
out-quad in-out-quad in-cubic out-cubic in-out-cubic in-expo out-expo in-out-expo in-back
out-back in-out-back out-elastic out-bounce steps(N)`.

## Many things at once

- `"copies": 200` draws the node 200 times; use `i` in its formulas:
  `"x":"=rand(i)*800","y":"=rand(i, 7)*450"` scatters them.
- `"spawn": {"rate": 4, "life": 1.5}` keeps making copies (4 a second, each living 1.5 s);
  `life` and `i` are per copy, so `"y":"=100 + life*80","opacity":"=1 - life/1.5"` falls and fades.
- `"follow": {"path": "M0 0 C...", "duration": 2, "ease": "in-out-sine", "repeat": "forever"}`
  moves a node along a path (or `"progress"`: 0..1, animatable).

## Shaders

A shader colours every pixel of its box or circle with formulas. Variables: `x y` (canvas),
`u v` (0..1 across the box), `cx cy` (-1..1 from the centre), `d` (distance from the
centre, 1 at the edge of a circle), `a` (angle), `t life i`. Give exactly one of
`"rgb":[r,g,b]` (0..1 each), `"hsl":[h,s,l]` (h in degrees) or `"palette":[...]` with
`"value"` (0..1), plus optional `"alpha"`. `"let"` names in-between formulas (up to 24,
in order). A lit sphere:

```json
{"id":"ball","type":"shader","x":400,"y":225,"r":120,
 "let":{"z":"sqrt(max(0.0001, 1 - d*d))","light":"max(0, -0.6*cx - 0.4*cy + 0.7*z)"},
 "hsl":["210","0.6","0.15 + 0.6*light"],"alpha":"clamp((1 - d)*60, 0, 1)"}
```

## Ops (later documents)

```json
{"op":"add","at":2,"id":"b","type":"rect","x":10,"y":10,"w":40,"h":40,"fill":"good"}
{"op":"patch","at":3,"id":"b","fill":"bad","label":"failed"}
{"op":"animate","at":4,"id":"b","x":300,"duration":0.8,"ease":"out-cubic"}
{"op":"remove","at":6,"id":"b"}
```

`add` may take `"parent"` (a group id). `animate` tweens plain values from where they are.

## The look

`"look"` on the scene styles the whole frame: a preset (`retro chunky crt amber handheld
glow pixel`) or `{"pixel": 170, "palette": "retro16" or ["#04050b", ...], "dither": 0.35,
"glow": 0.4, "scanlines": 0.2, "font": "pixel"}`. `pixel` is rows of pixels down the frame
(fewer is chunkier). Text stays sharp on top unless `"text"` says otherwise.

## Shorthand (the engine)

These expand into everything above before drawing (`easel expand` shows the result). Use
them: they remove most of the numbers you would otherwise get wrong.

- **`let`** on the scene names any value; `"$name"` uses it (inside a longer string it is
  pasted as text: `"=20*sin($speed)"`).
- **`defs`** name node templates; `{"use":"box","label":"api"}` makes one. A def's
  `"args"` lists parameters with defaults, used as `$label` in the template; other props at
  the use site override the template's. `null` leaves a prop out.
- **Copies by id:** `{"use":"box","id":"w#","copies":3,"label":"worker $#"}` makes w1, w2, w3.
- **Layout:** `{"layout":"row","gap":40,"children":[...]}` (or `"column"`), with `pad`
  (`12` or `"40 12 12"`), `align` (start, center, end across), `justify` (start, center,
  end, between along). A layout node with no `type` is an invisible frame; with a type
  (a rect) it draws itself and holds its children. A top-level frame with no x, y is centred.
- **Graph layout:** Set `"layout":"graph"` at scene level for left-to-right flow, or
  `"layout":{"type":"graph","direction":"down"}` for top-to-bottom flow. List each
  vertex in `nodes` as an ID string, a card such as `{"id":"q","label":"Queue"}`,
  or a node with a measurable shape. Edges use the ordinary `["a","b"]` or
  `{"from":"a","to":"b",...}` forms. Layers follow dependencies, including branches
  and joins. Feedback edges retain their direction, and disconnected components
  are packed separately. The graph sets top-level positions and derives its canvas
  from the bounds. An explicit canvas sets a minimum size. Edges use the usual
  straight connectors and support labels, styling and `edge:a->b` animation paths.
  Layout runs on each graph scene document. Send a revised graph to reflow it.
- **Pins:** `"at":"@q.top"` puts a node's centre on another node's side (`center top bottom
  left right top-left top-right bottom-left bottom-right`), with `dx`, `dy`.
- **Links:** `"links":[{"from":["a","b"],"to":"c","stroke":"accent"}]` on the scene draws
  curves between nodes (ids `a>c`, `b>c`).
- **Camera:** `"view":[800,450]` on the scene makes `canvas` the world and `view` the
  screen; `"screen":true` nodes stay put on the screen (captions, bars); `"safe":"24 0 56"`
  keeps the world out of bars at the top and bottom.
- **Story:** a document `{"op":"story","text_to":"cap","beats":[...]}`. Each beat may
  `"focus"` (ids, or a box `[x,y,w,h]`: the camera frames them), show `"text"` (into the
  `text_to` node), run `"steps"` in order, and `"hold"` extra seconds. Steps:
  - `{"set":"id","fill":"good"}` (a list of ids, `"for"` to tween, `"stagger"`);
  - `{"add":{node},"at":"@id.side"}`, `{"remove":"id"}`;
  - `{"travel":{node},"along":"a>b","for":1.2}` moves a node between two nodes (along their
    link if there is one); `"to":"@id"` ends somewhere else; `"rate":3` makes a stream;
  - `{"text":"..."}`, `{"focus":"id"}`, `{"wait":1}`;
  - `{"each":[["s1","101"],["s2","102"]],"stagger":0.5,"do":[steps using $1 $2]}`;
  - any plain op (`{"op":"patch",...}`).

  A step starts when the one before ends; `"with":"prev"` starts it with the one before;
  `"start":"+0.5"` waits first. No absolute times needed.
