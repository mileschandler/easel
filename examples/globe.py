"""Generate globe.json: a spinning globe with flights between cities.

Everything is built from general easel parts: a per-pixel shader for the globe and
formula-driven copies for the planes and their trails. The route maths (great circles,
rotation, hiding the far side) is baked into the formulas here.

    python examples/globe.py && easel play examples/globe.json
"""
import json
import math
from pathlib import Path

W, H = 800, 450
CX, CY, R = 400, 225, 185
SPIN = 0.18  # radians per second
TILT = 0.0

CITIES = {  # name: (lat, lon) in degrees
    "NYC": (40.6, -73.8), "LON": (51.5, -0.5), "PAR": (49.0, 2.5), "DXB": (25.3, 55.4),
    "SIN": (1.4, 104.0), "HND": (35.6, 139.8), "SYD": (-33.9, 151.2), "LAX": (33.9, -118.4),
    "GRU": (-23.4, -46.5), "JNB": (-26.1, 28.2), "DEL": (28.6, 77.1), "SFO": (37.6, -122.4),
    "MEX": (19.4, -99.1), "CAI": (30.1, 31.4), "HKG": (22.3, 113.9), "ORD": (41.9, -87.9),
}
ROUTES = [  # from, to, seconds per flight, planes in the air
    ("NYC", "LON", 7, 3), ("LON", "DXB", 7, 2), ("DXB", "SIN", 7, 2), ("SIN", "SYD", 7, 2),
    ("LAX", "HND", 9, 2), ("SFO", "HKG", 10, 2), ("NYC", "GRU", 8, 2), ("PAR", "JNB", 8, 2),
    ("DEL", "LON", 8, 2), ("HKG", "HND", 5, 2), ("ORD", "LAX", 5, 2), ("MEX", "NYC", 5, 2),
    ("CAI", "PAR", 5, 2), ("SYD", "LAX", 11, 2), ("JNB", "DXB", 7, 2), ("GRU", "LON", 9, 2),
]
TRAIL = 14  # dots per plane


def vec(lat, lon):
    la, lo = math.radians(lat), math.radians(lon)
    return (math.cos(la) * math.sin(lo), math.sin(la), math.cos(la) * math.cos(lo))


def f(x):
    return f"{x:.5f}"


def project(px, py, pz, h="1"):
    """Formulas for screen x, y and visibility of a point (px,py,pz are formula strings)."""
    th = f"(t*{SPIN})"
    X = f"(({px})*cos({th}) - ({pz})*sin({th}))"
    Z = f"(({px})*sin({th}) + ({pz})*cos({th}))"
    Y = f"({py})"
    sx = f"={CX} + {R}*({h})*{X}"
    sy = f"={CY} - {R}*({h})*{Y}"
    # visible in front, or lifted far enough to clear the limb
    vis = f"({Z} > 0 || ({h})*({h})*({X}*{X} + {Y}*{Y}) > 1 ? 1 : 0)"
    return sx, sy, vis


def great_circle(a, b, s):
    om = math.acos(max(-1.0, min(1.0, sum(p * q for p, q in zip(a, b)))))
    so = math.sin(om)
    ka = f"sin((1-({s}))*{f(om)})/{f(so)}"
    kb = f"sin(({s})*{f(om)})/{f(so)}"
    comps = [f"{ka}*{f(a[k])} + {kb}*{f(b[k])}" for k in range(3)]
    lift = f"(1 + {f(0.06 + 0.10 * om / math.pi)}*sin(pi*({s})))"
    return comps, lift


def globe():
    # `let` names are worked out once per pixel and shared by the colour formulas
    def n(scale, off):  # seamless in longitude: blend with a copy shifted one full turn
        return (f"(noise(lon*{scale}, lat*{scale}+{off})*(tau-lon) + "
                f"noise((lon-tau)*{scale}, lat*{scale}+{off})*lon)/tau")
    return {
        "id": "globe", "type": "shader", "x": CX, "y": CY, "r": R, "z": 0,
        "let": {
            "z": "sqrt(max(0.0001, 1 - d*d))",
            "lon": f"mod(atan2(cx, z) + t*{SPIN}, tau)",
            "lat": "asin(clamp(-cy, -1, 1))",
            "land": f"{n(2.0, 3)}*0.6 + {n(4.6, 9)}*0.3 + {n(9.0, 5)}*0.1 > 0.56 ? 1 : 0",
            "light": "0.25 + 0.85*max(0, -0.42*cx - 0.38*cy + 0.82*z)",
            "grid": "abs(sin(lon*12)) < 0.035 || abs(sin(lat*12)) < 0.035 ? 1 : 0",
        },
        "hsl": ["land ? 135 : 214", "land ? 0.32 : 0.62",
                "(land ? 0.34 : 0.17)*light + 0.06*grid + 0.35*pow(1 - z, 3)"],
        "alpha": "clamp((1 - d)*80, 0, 1)",
    }


def main():
    nodes = [
        {"id": "stars", "type": "circle", "copies": 160, "x": f"=rand(i)*{W}", "y": f"=rand(i, 7)*{H}",
         "r": "=0.4 + rand(i, 3)*1.1", "fill": "white", "stroke": "none",
         "opacity": "=0.25 + 0.5*pingpong(t*0.3 + rand(i, 5))", "z": -2},
        {"id": "halo", "type": "circle", "x": CX, "y": CY, "r": R + 26, "stroke": "none", "z": -1,
         "fill": {"radial": [0.5, 0.5, 0.5], "stops": [[0.82, "#3d7bd955"], [1, "#3d7bd900"]]}},
        globe(),
    ]
    for name, (lat, lon) in CITIES.items():
        p = vec(lat, lon)
        sx, sy, vis = project(f(p[0]), f(p[1]), f(p[2]))
        nodes.append({"id": f"city-{name}", "type": "circle", "x": sx, "y": sy, "r": 2.6,
                      "fill": "warn", "stroke": "none", "opacity": f"={vis}", "z": 1})
    for k, (a, b, dur, planes) in enumerate(ROUTES):
        A, B = vec(*CITIES[a]), vec(*CITIES[b])
        # the route itself: faint dots along the arc
        comps, lift = great_circle(A, B, "i/(n-1)")
        sx, sy, vis = project(*comps, h=lift)
        nodes.append({"id": f"route-{a}-{b}", "type": "circle", "copies": 48, "x": sx, "y": sy, "r": 0.9,
                      "fill": "accent", "stroke": "none", "opacity": f"=0.35*{vis}", "z": 1})
        # planes with fading trails
        raw = f"(fract(t/{dur} + floor(i/{TRAIL})/{planes} + {k*0.37:.2f}) - mod(i, {TRAIL})*0.011)"
        s = f"max(0, {raw})"
        comps, lift = great_circle(A, B, s)
        sx, sy, vis = project(*comps, h=lift)
        fade = f"(1 - mod(i, {TRAIL})/{TRAIL})"
        nodes.append({"id": f"flight-{a}-{b}", "type": "circle", "copies": TRAIL * planes, "x": sx, "y": sy,
                      "r": f"=0.8 + 1.8*{fade}", "fill": "white", "stroke": "none", "z": 2,
                      "opacity": f"=({raw} > 0 ? 1 : 0)*{vis}*{fade}*min(1, {raw}*12, (1-{raw})*12)"})
    nodes.append({"id": "title", "type": "text", "x": 24, "y": 28, "text": "flights", "size": 18,
                  "align": "left", "fill": "fg"})
    nodes.append({"id": "count", "type": "text", "x": 24, "y": 52, "size": 12, "align": "left", "fill": "muted",
                  "text": f"{sum(r[3] for r in ROUTES)} in the air · {len(ROUTES)} routes · {len(CITIES)} cities"})
    out = Path(__file__).with_name("globe.json")
    out.write_text(json.dumps({"op": "scene", "nodes": nodes}) + "\n", encoding="utf-8")
    print(out)


main()
