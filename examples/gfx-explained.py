"""Generates gfx-explained.jsonl: a walkthrough of how easel-gfx turns a Stage into pixels.

    python examples/gfx-explained.py && easel play examples/gfx-explained.jsonl

Left: the frame pipeline (lit step by step). Right: a live demo per step, drawn by the
very machinery it describes.
"""
import json, math, os

W, H = 1280, 720
BG, PANEL, LINE, FG, MUTED = "#0d0f18", "#141826", "#2a3147", "#e8ebf5", "#8b93b0"
CYAN, YEL, GRN, RED, BLUE, VIO = "#45d0e6", "#ffd23f", "#3ecf6e", "#ff4d5e", "#3a7bff", "#a78bfa"
PX, PY, PW, PH = 440, 110, 800, 510  # demo panel


def T(id, x, y, text, size=16, fill=FG, align=None, **kw):
    n = {"id": id, "type": "text", "x": x, "y": y, "text": text, "size": size, "fill": fill}
    if align:
        n["align"] = align
    n.update(kw)
    return n


def R(id, x, y, w, h, fill=PANEL, stroke=LINE, width=2, r=6, **kw):
    n = {"id": id, "type": "rect", "x": x, "y": y, "w": w, "h": h, "r": r, "fill": fill, "stroke": stroke, "width": width}
    n.update(kw)
    return n


def L(id, x, y, x2, y2, stroke=LINE, width=2, **kw):
    n = {"id": id, "type": "line", "x": x, "y": y, "x2": x2, "y2": y2, "stroke": stroke, "width": width}
    n.update(kw)
    return n


def G(id, children, x=0, y=0, **kw):
    n = {"id": id, "type": "group", "x": x, "y": y, "children": children}
    n.update(kw)
    return n


def chip(id, x, y, w, text, color=CYAN, h=34, size=15):
    return R(id, x, y, w, h, fill="#1b2033", stroke=color, width=2, r=4, label=text, size=size)


# ---------------------------------------------------------------- pipeline (left)
STEPS = [
    ("Stage", "a tree of Nodes, pure in t"),
    ("Anim", "every property sampled at t"),
    ("Transform", "local -> parent -> view"),
    ("Shape", "path, text, image, shader, draw"),
    ("Canvas", "tiny-skia: fill, stroke, shade"),
    ("Look", "grain: render small, scale up xk"),
    ("Output", "RGBA -> easel-term -> terminal"),
]
PIPE_Y0, PIPE_DY, PIPE_H = 110, 74, 54


def pipe_y(i):
    return PIPE_Y0 + i * PIPE_DY


pipeline = []
for i, (name, sub) in enumerate(STEPS):
    y = pipe_y(i)
    pipeline.append(R(f"p{i+1}", 56, y, 344, PIPE_H, fill="#141826", stroke=LINE, width=2, r=6))
    pipeline.append(T(f"p{i+1}n", 76, y + 24, f"{i+1}  {name}", 19, FG))
    pipeline.append(T(f"p{i+1}s", 98, y + 44, sub, 14, MUTED))
    if i < len(STEPS) - 1:
        pipeline.append(L(f"p{i+1}a", 228, y + PIPE_H + 2, 228, y + PIPE_DY - 2, stroke="#3e4763", width=2, arrow=True))
pipeline.append({"id": "tok", "type": "circle", "x": 40, "y": pipe_y(0) + PIPE_H / 2, "r": 7, "fill": CYAN, "stroke": "none", "opacity": 0})

# ---------------------------------------------------------------- demos (right), local panel coords
demos = {}

# d0: where gfx sits
crates = [("easel", "CLI: render,|play, send", MUTED), ("easel-scene", "JSON ops ->|Scene -> Stage", MUTED),
          ("easel-gfx", "Stage + t ->|RGBA pixels", CYAN), ("easel-term", "pixels -> Sixel,|Kitty, blocks", MUTED)]
d0 = [T("d0t", 40, 50, "the crates, and where easel-gfx sits", 20)]
for i, (n, s, c) in enumerate(crates):
    x = 40 + i * 186
    d0.append(R(f"d0c{i}", x, 110, 166, 120, fill="#1b2033" if c == CYAN else PANEL, stroke=c, width=3 if c == CYAN else 2))
    d0.append(T(f"d0n{i}", x + 83, 146, n, 18, FG, "center"))
    for j, part in enumerate(s.split("|")):
        d0.append(T(f"d0s{i}_{j}", x + 83, 180 + j * 22, part, 14, c, "center"))
    if i < 3:
        d0.append(L(f"d0a{i}", x + 168, 170, x + 184, 170, stroke="#3e4763", width=2, arrow=True))
d0 += [
    T("d0y", 40 + 2 * 186 + 83, 96, "you are here", 14, CYAN, "center"),
    R("d0code", 40, 280, 720, 180, fill="#0f1220", stroke=LINE, r=6),
    T("d0k1", 64, 318, "let mut stage = Stage::new(800.0, 450.0);", 16, FG),
    T("d0k2", 64, 348, "stage.add(Node::path(\"dot\", circle).fill(c).at(x_keys, 200.0));", 16, FG),
    T("d0k3", 64, 378, "let frame: Canvas = stage.frame(t, w, h);", 16, YEL),
    T("d0k4", 64, 408, "send(frame.to_rgba())   // any t, any order", 16, MUTED),
    T("d0k5", 64, 440, "~5k lines of Rust over tiny-skia, no global state", 14, MUTED),
]
demos["d0"] = d0

# d1: the stage tree, with render order
tree = [  # id, label, kind, x, y, parent
    ("stage", "Stage", "size, background, look", 400, 40, None),
    ("sky", "sky", "shader  z=-1", 110, 150, "stage"),
    ("cam", "cam", "group", 400, 150, "stage"),
    ("dots", "dots", "path  x400 copies", 690, 150, "stage"),
    ("box", "box", "path", 250, 260, "cam"),
    ("label", "label", "text", 400, 260, "cam"),
    ("logo", "logo", "image", 550, 260, "cam"),
]
order = ["stage", "sky", "cam", "box", "label", "logo", "dots"]
pos = {k: (x, y) for k, _, _, x, y, _ in tree}
d1 = []
for k, name, kind, x, y, par in tree:
    if par:
        px_, py_ = pos[par]
        d1.append(L(f"d1e{k}", px_, py_ + 26, x, y - 26, stroke="#3e4763", width=2))
for k, name, kind, x, y, par in tree:
    w = 280 if k == "stage" else 130
    d1.append(R(f"d1b{k}", x - w / 2, y - 26, w, 52, fill="#1b2033", stroke=LINE, r=6))
    d1.append(T(f"d1n{k}", x, y - 2, name, 17, FG, "center"))
    d1.append(T(f"d1k{k}", x, y + 17, kind, 13, MUTED, "center"))
# a cursor walking the tree in draw order, with the order numbers appearing
walk_x = {"keys": [[0, pos[order[0]][0]]] + [[0.9 * (j + 1), pos[o][0], "in-out-cubic"] for j, o in enumerate(order[1:])] + [[0.9 * len(order) + 1.2, pos[order[-1]][0]]], "repeat": "forever"}
walk_y = {"keys": [[0, pos[order[0]][1]]] + [[0.9 * (j + 1), pos[o][1], "in-out-cubic"] for j, o in enumerate(order[1:])] + [[0.9 * len(order) + 1.2, pos[order[-1]][1]]], "repeat": "forever"}
d1.append({"id": "d1cur", "type": "circle", "x": walk_x, "y": walk_y, "r": 34, "fill": "none", "stroke": YEL, "width": 3})
for j, o in enumerate(order):
    x, y = pos[o]
    w = 280 if o == "stage" else 130
    d1.append({"id": f"d1o{o}", "type": "circle", "x": x + w / 2 - 4, "y": y - 24, "r": 12, "fill": YEL, "stroke": "none",
               "label": str(j), "size": 13,
               "opacity": {"keys": [[0, 0], [0.9 * j + 0.3, 0], [0.9 * j + 0.5, 1], [0.9 * len(order) + 1.2, 1]], "repeat": "forever"}})
d1 += [
    T("d1n1", 40, 350, "Node = id + shape + animatable props:", 16, FG),
    T("d1n2", 40, 376, "x  y  rotate  scale  opacity  ·  fill  stroke  trim  ·  follow", 14, MUTED),
    T("d1n2b", 40, 398, "z  ·  start/end  ·  copies/spawn  ·  clip  ·  blend", 14, MUTED),
    T("d1n3", 40, 432, "draw order: depth first; a parent draws, then its children sorted by z", 16, FG),
    T("d1n4", 40, 456, "start/end windows: a node only exists between them (its clock is `life`)", 14, MUTED),
    T("d1n5", 40, 484, "find / find_mut / remove by id: the scene layer patches the tree between frames", 14, MUTED),
]
demos["d1"] = d1

# d2: Anim tracks with a shared playhead
LX0, LX1 = 180, 600
LW = LX1 - LX0
PER = 4.0
u = f"(mod(t, {PER})/{PER})"
lanes = [  # name, y, formula for 0..1 value given u-string
    ("Const(v)", 105, lambda U: "0.5"),
    ("Keyframes", 225, lambda U: f"((1-step(0.4,{U}))*smoothstep(0,0.4,{U}) + step(0.4,{U})*lerp(1,0.3,({U}-0.4)/0.6))"),
    ("Func(|cx| ..)", 345, lambda U: f"(0.5+0.4*sin({U}*6.2832*2))"),
]
LH = 70


def val_py(i, x):
    if i == 0:
        return 0.5
    if i == 1:
        if x < 0.4:
            s = x / 0.4
            return s * s * (3 - 2 * s)
        return 1 + (0.3 - 1) * (x - 0.4) / 0.6
    return 0.5 + 0.4 * math.sin(x * 6.2832 * 2)


d2 = []
cols = [MUTED, YEL, GRN]
for i, (name, ly, f) in enumerate(lanes):
    d2.append(R(f"d2l{i}", LX0 - 10, ly - LH / 2 - 14, LW + 20, LH + 28, fill="#0f1220", stroke=LINE, r=4))
    d2.append(T(f"d2n{i}", 40, ly + 5, name, 15, cols[i]))
    pts = []
    for s in range(81):
        x = s / 80
        pts.append([round(LX0 + x * LW, 1), round(ly + LH / 2 - val_py(i, x) * LH, 1)])
    d2.append({"id": f"d2c{i}", "type": "polygon", "points": pts, "closed": False, "fill": "none", "stroke": cols[i], "width": 3})
    yexpr = f"={ly + LH / 2} - {f(u)}*{LH}"
    d2.append({"id": f"d2d{i}", "type": "circle", "x": f"={LX0} + {u}*{LW}", "y": yexpr, "r": 8, "fill": FG, "stroke": cols[i], "width": 3})
for kx, kv in [(0, 0), (0.4, 1), (1, 0.3)]:
    d2.append({"id": f"d2k{kx}".replace(".", "_"), "type": "rect", "x": LX0 + kx * LW - 6, "y": 225 + LH / 2 - kv * LH - 6, "w": 12, "h": 12, "r": 0, "rotate": 45, "fill": YEL, "stroke": "none"})
PH_X = f"={LX0} + {u}*{LW}"
d2.append(L("d2ph", PH_X, 50, PH_X, 410, stroke=CYAN, width=2, dash=[6, 5]))
d2.append(T("d2pt", PH_X, 40, "t", 16, CYAN, "center"))
d2 += [
    R("d2ctx", 614, 64, 176, 120, fill="#1b2033", stroke=CYAN, r=6),
    T("d2x1", 628, 92, "Ctx", 17, CYAN),
    T("d2x2", 628, 116, "t     stage clock", 13, FG),
    T("d2x3", 628, 136, "life  node clock", 13, FG),
    T("d2x4", 628, 156, "i, n  copy index", 13, FG),
    T("d2x5", 628, 176, "rand(k) stable", 13, FG),
    T("d2e1", 640, 230, "keys + 19 eases,", 14, MUTED),
    T("d2e2", 640, 250, "bezier, steps,", 14, MUTED),
    T("d2e3", 640, 270, "repeat, delay", 14, MUTED),
    T("d2e4", 640, 330, "\"=sin(t*2)*40\"", 14, GRN),
    T("d2e5", 640, 350, "compiles to Func", 14, MUTED),
    T("d2p1", 40, 450, "frame(t) never reads frame(t - dt): scrub, replay, any order", 16, FG),
    T("d2p2", 40, 476, "settles() = the time after which nothing changes, so a live viewer can stop redrawing", 14, MUTED),
]
demos["d2"] = d2

# d3: transforms
chain = ["- origin", "scale", "rotate", "+ (x, y)", "then parent", "then view"]
d3 = []
cx_ = 40
for i, c in enumerate(chain):
    w = 30 + len(c) * 8.4
    d3.append(chip(f"d3c{i}", cx_, 40, w, c, VIO if i < 4 else CYAN))
    if i < len(chain) - 1:
        d3.append(L(f"d3a{i}", cx_ + w + 2, 57, cx_ + w + 14, 57, stroke="#3e4763", width=2, arrow=True))
    cx_ += w + 16
d3.append(T("d3l", 40, 104, "a node's local transform, then its parent's, then the stage's view onto the canvas", 14, MUTED))
# orbit demo: parent group spinning, child spinning the other way
axes = lambda p, col, n: [L(f"{p}ax", 0, 0, n, 0, stroke=col, width=2, arrow=True), L(f"{p}ay", 0, 0, 0, n, stroke=col, width=2, arrow=True, opacity=0.6)]
d3.append({"id": "d3orb", "type": "circle", "x": 250, "y": 300, "r": 120, "fill": "none", "stroke": "#252b40", "width": 2, "dash": [4, 6]})
d3.append(G("d3par", [
    *axes("d3p", VIO, 70),
    {"id": "d3pd", "type": "circle", "x": 0, "y": 0, "r": 6, "fill": VIO, "stroke": "none"},
    G("d3kid", [
        R("d3ks", -24, -24, 48, 48, fill="#1b2840", stroke=CYAN, width=3, r=4),
        *axes("d3k", CYAN, 44),
    ], x=120, y=0, rotate="=-t*120"),
], x=250, y=300, rotate="=t*40"))
d3.append(T("d3pn", 250, 450, "parent: rotate = t*40", 14, VIO, "center"))
d3.append(T("d3kn", 250, 474, "child at (120, 0) in it: rotate = -t*120", 14, CYAN, "center"))
# letterbox
d3 += [
    R("d3win", 500, 170, 260, 200, fill="#0a0c14", stroke=MUTED, r=2),
    R("d3stg", 500, 197, 260, 146, fill="#1b2033", stroke=YEL, width=2, r=0),
    T("d3s1", 630, 276, "stage 16:9", 15, YEL, "center"),
    T("d3s2", 630, 192, "bar", 12, MUTED, "center"),
    T("d3s3", 630, 362, "bar", 12, MUTED, "center"),
    T("d3s4", 630, 400, "view: one scale, min(w/W, h/H)", 14, FG, "center"),
    T("d3s5", 630, 422, "centred, never stretched", 14, MUTED, "center"),
    T("d3s6", 630, 450, "follow(path, progress) adds", 14, FG, "center"),
    T("d3s7", 630, 472, "a point on a path to x, y", 14, MUTED, "center"),
]
demos["d3"] = d3

# d4: shapes
tiles = [
    ("Group", "children only", BLUE),
    ("Path(Anim<Path>)", "rect, circle, polygon, svg", CYAN),
    ("Text", "glyphs -> outlines -> a Path", YEL),
    ("Image", "pixels stretched to a rect", GRN),
    ("Shader", "a colour for every pixel", VIO),
    ("Draw(fn)", "immediate-mode escape hatch", RED),
]
d4 = []
TW, TH = 236, 170
for k, (name, sub, col) in enumerate(tiles):
    tx, ty = 40 + (k % 3) * (TW + 16), 30 + (k // 3) * (TH + 16)
    d4.append(R(f"d4t{k}", tx, ty, TW, TH, fill="#0f1220", stroke=LINE, r=6))
    d4.append(T(f"d4n{k}", tx + 14, ty + TH - 34, name, 16, col))
    d4.append(T(f"d4s{k}", tx + 14, ty + TH - 14, sub, 13, MUTED))
    c = (tx + TW / 2, ty + 60)
    if k == 0:
        d4.append(R("d4g", c[0] - 60, c[1] - 40, 120, 80, fill="none", stroke=BLUE, width=2, dash=[6, 4], r=4))
        d4.append(G("d4gk", [
            {"id": "d4g1", "type": "circle", "x": -26, "y": 0, "r": 16, "fill": BLUE, "stroke": "none"},
            R("d4g2", 10, -16, 32, 32, fill=CYAN, stroke="none", r=3),
        ], x=c[0], y=c[1], scale="=1 + 0.12*sin(t*3)"))
    elif k == 1:
        star = []
        for j in range(10):
            a = -math.pi / 2 + j * math.pi / 5
            r = 46 if j % 2 == 0 else 20
            star.append([round(c[0] + r * math.cos(a), 1), round(c[1] + r * math.sin(a), 1)])
        d4.append({"id": "d4p", "type": "polygon", "points": star, "fill": "#1b2840", "stroke": CYAN, "width": 3,
                   "trim": [0, {"keys": [[0, 0], [1.6, 1, "in-out-cubic"], [2.6, 1]], "repeat": "forever"}]})
    elif k == 2:
        d4.append(T("d4x", c[0], c[1] + 20, "Aa", 64, YEL, "center", stroke=FG, width=1.5,
                    trim=[0, {"keys": [[0, 0], [2, 1], [3, 1]], "repeat": "forever"}]))
    elif k == 3:
        d4.append({"id": "d4i", "type": "sprite", "x": c[0] - 36, "y": c[1] - 42, "px": 6, "colors": {"g": GRN, "d": "#1f7a3f", "y": YEL, "k": "#0d0f18"},
                   "pixels": ["....gggg....", "..gggggggg..", ".gggggggggg.", ".ggkggggkgg.", "gggkggggkggg", "gggggggggggg",
                              "ggyggggggygg", ".ggyyyyyygg.", ".gggggggggg.", "..dggggggd..", "...dddddd...", "............", "............", "............"]})
    elif k == 4:
        d4.append({"id": "d4h", "type": "shader", "x": c[0], "y": c[1], "r": 48, "palette": ["#0d0f18", VIO, CYAN, FG],
                   "value": "clamp(noise(u*3 + t*0.6, v*3) * (1.2 - d), 0, 1)"})
    else:
        d4.append(T("d4f", c[0], c[1] - 8, "|cv, cx, tf| { .. }", 15, RED, "center"))
        d4.append(T("d4f2", c[0], c[1] + 18, "any Canvas calls", 13, MUTED, "center"))
# instances strip
d4 += [
    R("d4st", 40, 404, 740, 90, fill="#0f1220", stroke=LINE, r=6),
    T("d4in", 56, 430, "copies(n): n copies, each its own i", 14, FG),
    {"id": "d4cp", "type": "circle", "copies": 24, "x": "=70 + i*14", "y": "=468 + 10*sin(t*3 + i*0.5)", "r": 4, "fill": CYAN, "stroke": "none"},
    T("d4sp", 430, 430, "spawn(rate, life): a stream, pure in t", 14, FG),
    {"id": "d4sd", "type": "circle", "spawn": {"rate": 4, "life": 2.5}, "x": "=430 + life*130", "y": "=468 + (rand(i)-0.5)*24",
     "r": 4, "fill": YEL, "stroke": "none", "opacity": "=1 - life/2.5"},
]
demos["d4"] = d4

# d5: canvas & rasterisation
GX, GY, CELL, NC, NR = 40, 40, 26, 12, 12
ccx, ccy, cr = 6.1, 6.3, 4.7  # circle in cell units
d5 = [R("d5bg", GX, GY, NC * CELL, NR * CELL, fill="#0a0c14", stroke=LINE, width=1, r=0)]
for yy in range(NR):
    for xx in range(NC):
        cov = 0
        S = 6
        for sy in range(S):
            for sx in range(S):
                px_ = xx + (sx + 0.5) / S
                py_ = yy + (sy + 0.5) / S
                if (px_ - ccx) ** 2 + (py_ - ccy) ** 2 <= cr * cr:
                    cov += 1
        cov /= S * S
        if cov > 0:
            a = format(round(cov * 255), "02x")
            d5.append(R(f"d5p{xx}_{yy}", GX + xx * CELL + 1, GY + yy * CELL + 1, CELL - 2, CELL - 2, fill=f"#45d0e6{a}", stroke="none", r=0))
d5.append({"id": "d5c", "type": "circle", "x": GX + ccx * CELL, "y": GY + ccy * CELL, "r": cr * CELL, "fill": "none", "stroke": YEL, "width": 2,
           "trim": [0, {"keys": [[0, 0], [2, 1, "in-out-cubic"], [4, 1]], "repeat": "forever"}]})
d5 += [
    T("d5l1", GX, GY + NR * CELL + 28, "path -> coverage per pixel -> blend", 15, FG),
    T("d5l2", GX, GY + NR * CELL + 50, "(anti-aliased edges; off in pixel looks)", 13, MUTED),
]
ops = [("fill(path, paint)", CYAN), ("stroke(path, paint, stroke)", CYAN), ("text(str, font, style)", YEL), ("image(img, rect)", GRN),
       ("shade(area, |p| colour)", VIO), ("layer(opacity, blend, ..)", BLUE), ("clip(path, ..)", BLUE), ("upscale(k) / draw_canvas", MUTED)]
for i, (o, col) in enumerate(ops):
    d5.append(chip(f"d5o{i}", 400, 40 + i * 42, 250, o, col, h=32, size=14))
d5 += [T("d5r", 670, 62, "Canvas", 18, FG), T("d5r2", 670, 84, "RGBA,", 14, MUTED), T("d5r3", 670, 104, "premultiplied", 14, MUTED)]
# layer demo
d5 += [
    T("d5lt", 400, 390, "opacity on a group = one offscreen layer", 15, FG),
    G("d5la", [{"id": "d5a1", "type": "circle", "x": 0, "y": 0, "r": 28, "fill": CYAN, "stroke": "none", "opacity": 0.5},
               {"id": "d5a2", "type": "circle", "x": 30, "y": 0, "r": 28, "fill": CYAN, "stroke": "none", "opacity": 0.5}], x=440, y=444),
    G("d5lb", [{"id": "d5b1", "type": "circle", "x": 0, "y": 0, "r": 28, "fill": CYAN, "stroke": "none"},
               {"id": "d5b2", "type": "circle", "x": 30, "y": 0, "r": 28, "fill": CYAN, "stroke": "none"}], x=600, y=444, opacity=0.5),
    T("d5la2", 455, 496, "each 50%: seam", 13, MUTED, "center"),
    T("d5lb2", 615, 496, "group 50%: flat", 13, MUTED, "center"),
]
demos["d5"] = d5

# d6: look / grain
flow = ["k = floor(shown h / 360)", "Canvas(w/k, h/k)", "render, no AA", "palette, dither", "upscale xk", "glow, scanlines", "text pass on top"]
d6 = []
for i, f in enumerate(flow):
    col = YEL if i in (0, 4) else (MUTED if i in (3, 5) else CYAN)
    d6.append(chip(f"d6f{i}", 40, 30 + i * 44, 250, f, col, h=34, size=14))
    if i < len(flow) - 1:
        d6.append(L(f"d6a{i}", 165, 30 + i * 44 + 35, 165, 30 + i * 44 + 43, stroke="#3e4763", width=2, arrow=True))


def disc_sprite(n):
    rows = []
    c = (n - 1) / 2
    for y in range(n):
        row = ""
        for x in range(n):
            d = math.hypot(x - c, y - c) / (n / 2)
            row += "a" if d < 0.62 else ("b" if d < 0.92 else ".")
        rows.append(row)
    return rows


for i, (nm, n) in enumerate([("fine", 32), ("medium", 20), ("chunky", 10)]):
    sx = 340 + i * 150
    size = 120
    d6.append({"id": f"d6g{i}", "type": "sprite", "x": sx, "y": 60, "px": size / n, "colors": {"a": CYAN, "b": "#1f6f86"}, "pixels": disc_sprite(n)})
    d6.append(T(f"d6gn{i}", sx + 60, 210, nm, 15, FG, "center"))
    d6.append(T(f"d6gr{i}", sx + 60, 230, f"{[360, 240, 120][i]} rows", 13, MUTED, "center"))
d6 += [
    T("d6r1", 340, 290, "pixel-mode rules (Look::is_pixel)", 16, FG),
    T("d6r2", 340, 318, "· strokes never thinner than one device pixel", 14, MUTED),
    T("d6r3", 340, 342, "· outline text gets a thin stroke of its own colour", 14, MUTED),
    T("d6r4", 340, 366, "· sprites drawn hard-edged, exact runs", 14, MUTED),
    T("d6r5", 340, 390, "· k uses the scene's shown height, rounds down", 14, MUTED),
    T("d6r6", 340, 432, "house look: fine grain. \"look\": false = smooth", 15, YEL),
    T("d6r7", 340, 456, "small panes land at k = 1: native and crisp", 14, MUTED),
]
demos["d6"] = d6

# d7: output
d7 = [
    chip("d7a", 40, 40, 170, "Canvas (RGBA)", CYAN),
    L("d7a1", 214, 57, 244, 57, stroke="#3e4763", width=2, arrow=True),
    chip("d7b", 248, 40, 180, "probe terminal", VIO),
    L("d7b1", 432, 57, 462, 57, stroke="#3e4763", width=2, arrow=True),
    chip("d7c", 466, 40, 120, "encode", YEL),
    L("d7c1", 590, 57, 620, 57, stroke="#3e4763", width=2, arrow=True),
    chip("d7d", 624, 40, 140, "write", GRN),
    T("d7bp", 338, 100, "CSI 16t / 14t: cell + area px", 13, MUTED, "center"),
    T("d7bp2", 338, 118, "DA1: sixel? kitty?", 13, MUTED, "center"),
    chip("d7e1", 466, 92, 120, "Sixel", YEL, h=28, size=13),
    chip("d7e2", 466, 124, 120, "Kitty", YEL, h=28, size=13),
    chip("d7e3", 466, 156, 120, "half-blocks", YEL, h=28, size=13),
    # the terminal window, playing a tiny stage
    R("d7w", 40, 220, 380, 250, fill="#0a0c14", stroke=MUTED, r=8),
    R("d7wt", 40, 220, 380, 30, fill="#1b2033", stroke=MUTED, r=8),
    {"id": "d7w1", "type": "circle", "x": 60, "y": 235, "r": 5, "fill": RED, "stroke": "none"},
    {"id": "d7w2", "type": "circle", "x": 78, "y": 235, "r": 5, "fill": YEL, "stroke": "none"},
    {"id": "d7w3", "type": "circle", "x": 96, "y": 235, "r": 5, "fill": GRN, "stroke": "none"},
    T("d7wn", 230, 240, "wt -p easel", 13, MUTED, "center"),
    {"id": "d7ball", "type": "circle", "x": "=230 + 120*sin(t*1.7)", "y": "=350 + 60*sin(t*2.9)", "r": 14, "fill": CYAN, "stroke": "none"},
    {"id": "d7trail", "type": "circle", "copies": 10, "x": "=230 + 120*sin((t - i*0.05)*1.7)", "y": "=350 + 60*sin((t - i*0.05)*2.9)",
     "r": "=10 - i*0.8", "fill": CYAN, "stroke": "none", "opacity": "=0.35 - i*0.03"},
    T("d7ws", 52, 460, "sixel 1920x1020 7ms", 12, MUTED),
    # the loop
    R("d7lp", 460, 220, 320, 250, fill="#0f1220", stroke=LINE, r=8),
    T("d7l0", 480, 252, "easel play: the live loop", 16, FG),
    T("d7l1", 480, 284, "each tick (15 fps images):", 14, MUTED),
    T("d7l2", 496, 310, "t = clock (pause, r restarts)", 14, FG),
    T("d7l3", 496, 334, "apply ops from easel send", 14, FG),
    T("d7l4", 496, 358, "canvas = stage.frame(t, w, h)", 14, YEL),
    T("d7l5", 496, 382, "encode + write, time it", 14, FG),
    T("d7l6", 480, 414, "t > settles(): stop redrawing", 14, GRN),
    T("d7l7", 480, 440, "resize: re-probe, refit, redraw", 14, MUTED),
    {"id": "d7sp", "type": "arc", "x": 750, "y": 252, "r": 10, "sweep": 270, "from": "=t*360", "stroke": CYAN, "width": 3},
]
demos["d7"] = d7

# d8: recap
d8 = [T("d8t", 400, 120, "Stage::frame(t, w, h)", 34, CYAN, "center"),
      T("d8s", 400, 170, "one pure function from (scene, time, size) to pixels", 17, FG, "center")]
for i, (n, _) in enumerate(STEPS):
    x = 70 + i * 110
    d8.append({"id": f"d8n{i}", "type": "circle", "x": x, "y": 280, "r": 30, "fill": "#1b2033", "stroke": CYAN, "width": 3, "label": str(i + 1), "size": 18})
    d8.append(T(f"d8l{i}", x, 340, n, 15, FG, "center"))
    if i < len(STEPS) - 1:
        d8.append(L(f"d8a{i}", x + 33, 280, x + 77, 280, stroke="#3e4763", width=2, arrow=True))
d8 += [
    {"id": "d8dot", "type": "circle", "x": {"keys": [[0, 70], [3, 730, "in-out-sine"], [3.6, 730]], "repeat": "forever"}, "y": 280, "r": 9, "fill": YEL, "stroke": "none", "z": -1},
    T("d8f", 400, 420, "this whole walkthrough is one .jsonl of ops, drawn by that function", 15, MUTED, "center"),
    T("d8g", 400, 446, "r replays · space pauses · q quits", 14, MUTED, "center"),
]
demos["d8"] = d8

# ---------------------------------------------------------------- scene
nodes = [
    T("title", 56, 58, "easel-gfx", 30, FG),
    T("subt", 252, 58, "how one frame is made", 18, MUTED),
    T("step", 1240, 58, "", 18, CYAN, "right"),
    *pipeline,
    R("panel", PX, PY, PW, PH, fill=PANEL, stroke=LINE, r=10),
    T("ptitle", PX + 24, PY - 14, "", 15, MUTED),
]
for k, d in demos.items():
    nodes.append(G(k, d, x=PX, y=PY, opacity=1 if k == "d0" else 0))
nodes.append(T("cap", W / 2, 672, "", 19, FG, "center"))

ops = [{"op": "scene", "canvas": [W, H], "background": BG, "nodes": nodes}]

BEATS = [  # start, pipeline step lit (0 = none), panel heading, caption
    (0.0, 0, "overview", "easel-gfx turns a Stage and a moment t into RGBA pixels"),
    (6.0, 1, "1 · Stage", "a Stage is a tree of Nodes; rendering walks it depth first, parents before children"),
    (17.0, 2, "2 · Anim", "every property is an Anim: a constant, keyframes, or a function of the moment"),
    (28.0, 3, "3 · Transform", "each node's transform is built from its sampled props, then chained to its parent's"),
    (38.0, 4, "4 · Shape", "six kinds of shape; text becomes outlines, so it fills, strokes and trims like a path"),
    (49.0, 5, "5 · Canvas", "the Canvas rasterises paths with tiny-skia, and composites layers and clips"),
    (59.0, 6, "6 · Look", "the Look gives easel its grain: draw small without anti-aliasing, then scale up"),
    (70.0, 7, "7 · Output", "easel-term encodes each frame for the terminal it finds, and the loop repeats"),
    (80.0, 8, "recap", "that's the whole engine: no globals, no effects library, just nodes, time and pixels"),
]
prev = "d0"
for bi, (at, lit, head, cap) in enumerate(BEATS):
    d = f"d{bi}"
    if bi > 0:
        ops.append({"at": at, "op": "animate", "id": prev, "opacity": 0, "duration": 0.35})
        ops.append({"at": at + 0.3, "op": "animate", "id": d, "opacity": 1, "duration": 0.5, "ease": "out-cubic"})
    ops.append({"at": at + 0.3, "op": "patch", "id": "ptitle", "text": head})
    ops.append({"at": at + 0.3, "op": "patch", "id": "cap", "text": cap})
    ops.append({"at": at + 0.3, "op": "patch", "id": "step", "text": f"[{lit}/7]" if 0 < lit < 8 else ""})
    for j in range(1, 8):
        on = lit == 8 or j == lit
        was = BEATS[bi - 1][1] if bi > 0 else 0
        was_on = was == 8 or j == was
        if on != was_on:
            ops.append({"at": at + 0.2, "op": "animate", "id": f"p{j}", "stroke": CYAN if on else LINE, "fill": "#17223a" if on else "#141826", "duration": 0.4})
            ops.append({"at": at + 0.2, "op": "patch", "id": f"p{j}s", "fill": FG if on else MUTED})
    if 0 < lit < 8:
        ops.append({"at": at, "op": "animate", "id": "tok", "y": pipe_y(lit - 1) + PIPE_H / 2, "opacity": 1, "duration": 0.6, "ease": "in-out-cubic"})
    elif lit == 8:
        ops.append({"at": at, "op": "animate", "id": "tok", "opacity": 0, "duration": 0.4})
    prev = d

out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "gfx-explained.jsonl")
with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write("// How easel-gfx works: Stage -> Anim -> Transform -> Shape -> Canvas -> Look -> Output.\n")
    f.write("// Generated by gfx-explained.py. Play it: easel play examples/gfx-explained.jsonl\n")
    for o in ops:
        f.write(json.dumps(o, ensure_ascii=False, separators=(",", ":")) + "\n")
print(out, len(ops), "ops")
