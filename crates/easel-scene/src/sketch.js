// Each sample starts from an empty drawing. A group's children use its local coordinates.
let frame, list, serial;
function size(w, h) { frame.canvas = [w, h]; }
function clear(color) { frame.background = color; }
// Sketches draw as crisp pixel art, one art pixel per canvas unit, unless they ask otherwise:
// look("smooth") for anti-aliased vectors, or any scene look such as "crt" or {pixel:90}.
function look(value) { frame.look = value; }
function shape(type, props) {
    if (++serial > 8192) throw new Error("too many shapes in one frame");
    list.push({id: "s" + serial, type, ...props});
}
// Paint coordinates are relative to each shape, so the light moves with its surface.
function shade(highlight, midtone, shadow, form="plane") {
    const stops = [[0,highlight],[.19,highlight],[.34,midtone],[.60,midtone],[.77,shadow],[1,shadow]];
    return form === "round" ? {radial:[.30,.24,.79],stops} : {linear:[.12,0,.38,1],stops};
}
// Sketch rectangles are square-cornered, unlike scene rects (which default to r: 6).
function rect(x, y, w, h, fill) { shape("rect", {x,y,w,h,r:0,fill,stroke:"none"}); }
function circle(x, y, r, fill) { shape("circle", {x,y,r,fill,stroke:"none"}); }
function ellipse(x, y, rx, ry, fill) { shape("ellipse", {x,y,rx,ry,fill,stroke:"none"}); }
function line(x, y, x2, y2, stroke, width=1) { shape("line", {x,y,x2,y2,stroke,width}); }
function poly(points, fill) { shape("polygon", {points,fill,stroke:"none"}); }
function path(d, fill, stroke="none", width=1) { shape("path", {d,fill,stroke,width}); }
function text(x, y, value, size, fill, align="left") {
    shape("text", {x,y,text:String(value),size,fill,align,font:"pixel"});
}
function sprite(x, y, pixels, colors, px=1) { shape("sprite", {x,y,pixels,colors,px}); }
function group(x, y, rotate, paint) {
    const children = [], parent = list;
    shape("group", {x,y,rotate,children});
    list = children;
    try { paint(); } finally { list = parent; }
}
function sample(t, draw) {
    frame = {canvas:[320,180],background:"#102030",nodes:[]};
    list = frame.nodes;
    serial = 0;
    draw(t);
    if (frame.look === undefined) frame.look = {pixel: Math.max(16, Math.min(2000, Math.round(frame.canvas[1])))};
    return JSON.stringify(frame);
}

function track(t, stops) {
    if (!stops.length) throw new Error("track needs at least one waypoint");
    if (t <= stops[0][0]) return stops[0].slice(1);
    for (let i = 1; i < stops.length; ++i) {
        const a = stops[i-1], b = stops[i];
        if (t <= b[0]) {
            const f = (t-a[0]) / (b[0]-a[0]);
            return a.slice(1).map((v,j) => v + (b[j+1]-v)*f);
        }
    }
    return stops[stops.length-1].slice(1);
}

// A packed RGB layer can paint arbitrary pixels without a separate node per pixel.
function bitmap(x, y, w, h, paint, scale=1) {
    if (!Number.isInteger(w) || !Number.isInteger(h) || w<=0 || h<=0 || w*h>131072)
        throw new RangeError("bitmap needs positive integer dimensions totaling at most 131072 pixels");
    const pixels = [];
    for (let row=0; row<h; ++row)
        for (let col=0; col<w; ++col)
            pixels.push(paint(col,row));
    const layers = frame.bitmaps || (frame.bitmaps = []);
    const src = "bitmap-" + layers.length;
    layers.push([w,h,pixels]);
    shape("image", {x,y,w:w*scale,h:h*scale,src});
}
