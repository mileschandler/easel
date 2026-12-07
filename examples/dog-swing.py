"""Generates dog-swing.json: a dog on a swing set in a park, swinging forever.

    python examples/dog-swing.py && easel play examples/dog-swing.json

Everything moves by formulas of t, so the scene is one static file that never ends.
"""
import json, os

W, H = 1280, 720
SWING = "20*sin(t*1.8)"          # the dog's swing angle, degrees
FLOP = "sin(t*1.8 - 1.3)"        # ears and feet lag behind the swing

TAN, TAN_DK, CREAM, BROWN, INK = "#d9a066", "#b9824c", "#f4dcb4", "#7a4a26", "#2b1d14"
METAL, METAL_DK, WOOD = "#c8433a", "#9c3029", "#8b5a2b"


def node(id, type, **kw):
    return {"id": id, "type": type, **kw}


def cloud(id, x0, y, s, speed):
    puffs = [(-40, 8, 26), (-10, -6, 34), (26, 4, 28), (52, 12, 20)]
    return node(id, "group", x=f"=mod(t*{speed} + {x0}, 1560) - 140", y=y, scale=s, opacity=0.95, children=[
        node(f"{id}{k}", "circle", x=px, y=py, r=r, fill="#ffffff", stroke="none") for k, (px, py, r) in enumerate(puffs)
    ] + [node(f"{id}b", "rect", x=-40, y=8, w=92, h=24, r=12, fill="#ffffff", stroke="none")])


def tree(id, x, y, s, phase):
    return node(id, "group", x=x, y=y, scale=s, children=[
        node(f"{id}t", "rect", x=-12, y=-10, w=24, h=110, r=4, fill="#7a5230", stroke="none"),
        node(f"{id}c", "group", x=0, y=-10, rotate=f"=2*sin(t*0.9 + {phase})", children=[
            node(f"{id}c1", "circle", x=-38, y=-40, r=48, fill="#3f8f3a", stroke="none"),
            node(f"{id}c2", "circle", x=36, y=-46, r=50, fill="#3f8f3a", stroke="none"),
            node(f"{id}c3", "circle", x=0, y=-92, r=56, fill="#4aa344", stroke="none"),
            node(f"{id}c4", "circle", x=-12, y=-100, r=26, fill="#62bb58", stroke="none"),
        ]),
    ])


def swing_chains(id, seat_w=100, length=250):
    hw = seat_w / 2 - 10
    return [
        node(f"{id}l", "line", x=-hw, y=0, x2=-hw, y2=length, stroke="#6b6f78", width=3, dash=[7, 3]),
        node(f"{id}r", "line", x=hw, y=0, x2=hw, y2=length, stroke="#6b6f78", width=3, dash=[7, 3]),
        node(f"{id}s", "rect", x=-seat_w / 2, y=length - 2, w=seat_w, h=12, r=3, fill=WOOD, stroke="#5e3b1a", width=2),
    ]


def dog():
    """A sitting dog, front-on, in the swing's frame (seat top at y 248)."""
    ear = lambda side: node(f"ear{side}", "group", x=22 * side, y=150, rotate=f"={-14 * side} + 22*{FLOP}", children=[
        node(f"ear{side}e", "ellipse", x=6 * side, y=16, rx=10, ry=20, rotate=-14 * side, fill=BROWN, stroke="none")])
    foot = lambda side: node(f"foot{side}", "group", x=14 * side, y=250, rotate=f"=-30*{FLOP}", children=[
        node(f"foot{side}l", "rect", x=-6, y=0, w=12, h=16, r=5, fill=TAN, stroke="none"),
        node(f"foot{side}p", "ellipse", x=0, y=17, rx=8, ry=5, fill=CREAM, stroke="none")])
    return [
        node("tail", "group", x=24, y=238, rotate="=20*sin(t*9)", children=[
            node("tailp", "path", d="M0 0 Q20 -4 26 -26", fill="none", stroke=TAN_DK, width=8, cap="round")]),
        foot(-1), foot(1),
        node("body", "ellipse", x=0, y=222, rx=31, ry=29, fill=TAN, stroke="none"),
        node("belly", "ellipse", x=0, y=228, rx=17, ry=20, fill=CREAM, stroke="none"),
        node("haunchl", "ellipse", x=-20, y=240, rx=14, ry=10, fill=TAN_DK, stroke="none"),
        node("haunchr", "ellipse", x=20, y=240, rx=14, ry=10, fill=TAN_DK, stroke="none"),
        # front legs up to the chains
        node("arml", "line", x=-18, y=208, x2=-38, y2=196, stroke=TAN, width=10, cap="round"),
        node("armr", "line", x=18, y=208, x2=38, y2=196, stroke=TAN, width=10, cap="round"),
        node("pawl", "circle", x=-40, y=195, r=7, fill=CREAM, stroke="none"),
        node("pawr", "circle", x=40, y=195, r=7, fill=CREAM, stroke="none"),
        node("collar", "rect", x=-19, y=192, w=38, h=7, r=3, fill="#e74c3c", stroke="none"),
        node("tag", "circle", x=0, y=203, r=4, fill="#ffd23f", stroke="#c9a21f", width=1),
        # head
        node("head", "circle", x=0, y=166, r=27, fill=TAN, stroke="none"),
        node("patch", "ellipse", x=-11, y=158, rx=11, ry=9, fill=TAN_DK, stroke="none"),
        ear(-1), ear(1),
        node("snout", "ellipse", x=0, y=180, rx=14, ry=10, fill=CREAM, stroke="none"),
        node("tongue", "ellipse", x=3, y=192, rx=5, ry="=6 + 1.5*sin(t*6)", fill="#ff7a8a", stroke="none"),
        node("mouth", "path", d="M-8 184 Q-4 189 0 185 Q4 189 8 184", fill="none", stroke=INK, width=2, cap="round"),
        node("nose", "ellipse", x=0, y=175, rx=6, ry=4.5, fill=INK, stroke="none"),
        node("eyel", "circle", x=-10, y=160, r=4, fill=INK, stroke="none"),
        node("eyer", "circle", x=10, y=160, r=4, fill=INK, stroke="none"),
        node("shinel", "circle", x=-8.5, y=158.5, r=1.3, fill="#ffffff", stroke="none"),
        node("shiner", "circle", x=11.5, y=158.5, r=1.3, fill="#ffffff", stroke="none"),
        # blink every ~4 s
        node("lidl", "rect", x=-15, y=155, w=10, h="=11*step(0.96, fract(t/4))", r=2, fill=TAN_DK, stroke="none"),
        node("lidr", "rect", x=5, y=155, w=10, h="=11*step(0.96, fract(t/4))", r=2, fill=TAN, stroke="none"),
    ]


nodes = [
    node("sky", "rect", x=0, y=0, w=W, h=H, r=0, fill={"linear": [0, 0, 0, 1], "stops": ["#6fbbe8", "#cdeef6"]}, stroke="none"),
    node("sunglow", "circle", x=1090, y=118, r="=82 + 6*sin(t*1.2)", fill="#ffffff", stroke="none", opacity=0.3),
    node("sun", "circle", x=1090, y=118, r=50, fill="#ffe27a", stroke="none"),
    cloud("cl1", 100, 90, 1.0, 14), cloud("cl2", 700, 150, 0.7, 9), cloud("cl3", 1150, 70, 0.85, 11),
    node("birds", "path", copies=3, d="M-9 0 Q-4 -6 0 0 Q4 -6 9 0", fill="none", stroke="#38404d", width=2.5, cap="round",
         x="=mod(t*45 + i*70, 1500) - 100", y="=120 + i*22 + 8*sin(t*2 + i)", scale_y="=0.5 + 0.5*abs(sin(t*9 + i))"),
    node("hillback", "path", d="M0 470 C200 380 420 400 620 450 C820 380 1060 360 1280 440 L1280 720 L0 720 Z", fill="#9ad27f", stroke="none"),
    node("hillfront", "path", d="M0 520 C260 470 520 500 760 520 C960 490 1140 480 1280 505 L1280 720 L0 720 Z", fill="#79c062", stroke="none"),
    tree("tree1", 170, 470, 1.1, 0), tree("tree2", 1130, 455, 0.9, 1.7), tree("tree3", 1010, 480, 0.6, 0.8),
    node("ground", "rect", x=0, y=560, w=W, h=160, r=0, fill="#62ad4e", stroke="none"),
    node("pathway", "path", d="M300 720 C380 660 520 640 640 630 C800 618 900 600 1000 560 L1060 560 C980 610 860 650 680 670 C540 685 440 700 400 720 Z",
         fill="#e3cf9d", stroke="none"),
    node("tufts", "path", copies=70, d="M0 0 L-5 -11 M0 0 L0 -14 M0 0 L5 -11", fill="none", stroke="#3f8a35", width=2, cap="round",
         x="=rand(i)*1280", y="=575 + rand(i + 7)*140", rotate="=4*sin(t*1.5 + i)"),
    node("flowersy", "circle", copies=14, x="=60 + rand(i + 31)*1160", y="=590 + rand(i + 53)*120", r=5, fill="#ffd23f", stroke="#e0a800", width=1),
    node("flowersp", "circle", copies=12, x="=40 + rand(i + 71)*1200", y="=585 + rand(i + 97)*125", r=5, fill="#ff8fb1", stroke="#e0607f", width=1),
    # falling leaves from the big tree
    node("leaves", "ellipse", spawn={"rate": 0.7, "life": 9}, rx=5, ry=3, fill="#d98b2b", stroke="none",
         x="=150 + life*22 + 18*sin(life*2 + i)", y="=330 + life*26", rotate="=life*120 + i*40", opacity="=1 - life/9"),
    # swing shadow follows the dog
    node("shadow", "ellipse", x=f"=560 - 250*sin(rad({SWING}))", y=612, rx=f"=46 - 10*abs(sin(rad({SWING})))", ry=8, fill="#00000030", stroke="none"),
    node("shadow2", "ellipse", x="=775 - 250*sin(rad(3*sin(t*1.8)))", y=612, rx=40, ry=7, fill="#00000026", stroke="none"),
    # the frame: back legs, then swings, then front legs and bar
    node("legbl", "line", x=480, y=200, x2=430, y2=615, stroke=METAL_DK, width=12, cap="round"),
    node("legbr", "line", x=820, y=200, x2=870, y2=615, stroke=METAL_DK, width=12, cap="round"),
    node("swing2", "group", x=775, y=206, rotate="=3*sin(t*1.8)", children=swing_chains("sw2")),
    node("swing", "group", x=560, y=206, rotate=f"={SWING}", children=swing_chains("sw1") + dog()),
    node("legfl", "line", x=480, y=200, x2=520, y2=625, stroke=METAL, width=12, cap="round"),
    node("legfr", "line", x=820, y=200, x2=780, y2=625, stroke=METAL, width=12, cap="round"),
    node("bar", "rect", x=462, y=192, w=376, h=16, r=8, fill=METAL, stroke=METAL_DK, width=2),
    node("hook1", "circle", x=520, y=206, r=4, fill="#6b6f78", stroke="none"),
    node("hook2", "circle", x=600, y=206, r=4, fill="#6b6f78", stroke="none"),
    node("hook3", "circle", x=735, y=206, r=4, fill="#6b6f78", stroke="none"),
    node("hook4", "circle", x=815, y=206, r=4, fill="#6b6f78", stroke="none"),
    # a butterfly over the flowers
    node("fly", "group", x="=330 + 90*sin(t*0.6)", y="=575 + 30*sin(t*1.4)", children=[
        node("flyw1", "ellipse", x=-5, y=0, rx=6, ry=8, fill="#a78bfa", stroke="none", scale_x="=abs(sin(t*12))"),
        node("flyw2", "ellipse", x=5, y=0, rx=6, ry=8, fill="#a78bfa", stroke="none", scale_x="=abs(sin(t*12))"),
        node("flyb", "rect", x=-1.5, y=-6, w=3, h=12, r=1.5, fill=INK, stroke="none")]),
]

scene = {"op": "scene", "canvas": [W, H], "background": "#6fbbe8", "nodes": nodes}
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "dog-swing.json")
with open(out, "w", encoding="utf-8", newline="\n") as f:
    json.dump(scene, f, separators=(",", ":"))
print(out)
