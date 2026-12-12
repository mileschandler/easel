function draw(t) {
  const W = 320, H = 180, B = new Int32Array(W * H), CYC = 8.4, TAU = 6.2832;
  const BY = [0,8,2,10,12,4,14,6,3,11,1,9,15,7,13,5];
  const BZ = BY.map(b => (b + 0.5) / 16), dz = (x, y) => BZ[((y & 3) << 2) | (x & 3)];
  const P = (x, y, c) => { x |= 0; y |= 0; if (x >>> 0 < W && y >>> 0 < H) B[y * W + x] = c; };
  const G = (x, y) => B[(y | 0) * W + (x | 0)];
  const R = (x, y, w, h, c) => { const f = typeof c === "function"; for (let j = y; j < y + h; j++) for (let i = x; i < x + w; i++) P(i, j, f ? c(i, j) : c); };
  const ramp = (a, v, x, y) => { v = (v < 0 ? 0 : v > 0.999 ? 0.999 : v) * (a.length - 1); let i = v | 0; if (v - i > BZ[((y & 3) << 2) | (x & 3)]) i++; return a[i]; };
  const disc = (cx, cy, r, f) => { for (let y = Math.floor(cy - r); y <= cy + r; y++) for (let x = Math.floor(cx - r); x <= cx + r; x++) { const dx = x + 0.5 - cx, dy = y + 0.5 - cy; if (dx * dx + dy * dy <= r * r) P(x, y, f(x, y, dx / r, dy / r)); } };
  const SKY = [0x1b1a3c, 0x2a2452, 0x432c62, 0x6b3769, 0x9c4668, 0xcf6460, 0xf0915a, 0xfbbd6a];
  const BRICK = [0xd98a5e, 0xb8634a, 0x924540, 0x6c3138, 0x47212c];
  const ROOF = [0x9097b0, 0x666d88, 0x474c66, 0x2e3148, 0x1e2034];
  const STEEL = [0xe4e8f0, 0xa9b1c6, 0x737c96, 0x4b516b, 0x2d3047, 0x1b1d2e];
  const HOT = [0xfffff0, 0xfff3a0, 0xffcf52, 0xff9a30, 0xe85a2a, 0xae3328, 0x6e2430];
  const COOL = [0xb8c0d4, 0x7f8aa4, 0x56607c, 0x3a4058, 0x262a3e];
  const SMOKE = [0xd8c6c6, 0xa894a4, 0x7a6c84, 0x564e68, 0x3c374e];
  const LIT = [0xfff3c0, 0xffd27c, 0xf2a04e, 0xbc6a3e, 0x6e3a3a];
  const GROUND = [0x5e4c4e, 0x4a3c44, 0x382e3a, 0x272130, 0x1c1826];

  // sky: dithered dusk gradient, a few twinkling stars, low sun haze
  for (let y = 0; y < 117; y++) { const row = (y & 3) * 4, o = y * W; for (let x = 0; x < W; x++) { const v = (y / 120 + x * 0.000375 - 0.04) * 7; let i = v | 0; if (v - i > (BY[row + (x & 3)] + 0.5) / 16) i++; B[o + x] = SKY[i < 0 ? 0 : i > 7 ? 7 : i]; } }
  for (let i = 0; i < 26; i++) { const x = (i * 97) % W, y = (i * 53) % 48; if (Math.sin(t * TAU * (i % 3 + 1) / CYC + i) > -0.3) P(x, y, i % 4 ? 0x8f86b8 : 0xe8e0ff); }
  // distant hills and mill silhouettes
  const HILL = [0x7a4a6a, 0x5d3b5e, 0x452d50], HILL2 = [0x4f3456, 0x3a2848];
  for (let x = 0; x < W; x++) {
    const h2 = 112 + Math.round(4 * Math.sin(x * 0.05 + 2));
    const h1 = 104 + Math.round(5 * Math.sin(x * 0.03) + 3 * Math.sin(x * 0.083 + 1));
    for (let y = h1; y < h2; y++) B[y * W + x] = ramp(HILL, (y - h1) / 14, x, y);
    for (let y = h2; y < 134; y++) B[y * W + x] = y - h2 > 6 ? 0x3a2848 : ramp(HILL2, (y - h2) / 10, x, y);
  }
  for (const [x, w, h] of [[176, 10, 22], [196, 6, 30], [232, 14, 16], [262, 8, 26], [290, 12, 18]]) {
    R(x, 112 - h, w, h, 0x3a2848); R(x + w - 2, 112 - h, 2, h, 0x2e2140);
    if ((x / 2) % 3 < 2) for (let j = 0; j < h - 6; j += 5) P(x + 2 + (j % 3), 112 - h + 3 + j, 0xf2a04e);
  }
  // ground with gravel texture
  for (let y = 134; y < H; y++) { const row = (y & 3) * 4, v = ((y - 134) / 46 * 0.8 + 0.1) * 4, i0 = v | 0, fr = v - i0; for (let x = 0; x < W; x++) {
    let n = Math.imul(x, 0x9E3779B1) ^ Math.imul(y, 0x85EBCA77); n ^= n >>> 15; n = (Math.imul(n, 0x2C1B3C6D) >>> 22) & 1023;
    B[y * W + x] = n > 1000 ? 0x6e5a58 : n < 30 ? 0x1a1622 : GROUND[fr > (BY[row + (x & 3)] + 0.5) / 16 ? i0 + 1 : i0];
  } }
  for (let x = 0; x < W; x++) { P(x, 134, 0x7a6262); P(x, 135, 0x5e4c4e); }

  // smoke puffs (behind stacks): dithered 4-tone balls lit from the right
  for (const [cx, top, o] of [[30, 20, 0], [60, 32, 0.37]]) for (let i = 9; i >= 0; i--) {
    const p = (t * 3 / CYC + i / 10 + o) % 1;
    const x = cx + p * 64 + 3 * Math.sin(TAU * (2 * t / CYC + i / 5)), y = top - 3 - p * 40, r = 3 + p * 10;
    disc(x, y, r, (px, py, dx, dy) => ramp(SMOKE, 0.15 + p * 0.25 + (-dx * 0.55 + dy * 0.45 + 0.45) * 0.6 - (1 - p) * 0.25, px, py));
  }
  // chimneys: round brick stacks
  for (const [cx, top, w] of [[30, 20, 12], [60, 32, 10]]) {
    for (let y = top; y < 80; y++) for (let x = cx - w / 2; x < cx + w / 2; x++) {
      const u = (x - (cx - w / 2) + 0.5) / w, mortar = (y - top) % 4 === 3 || ((x + (((y - top) >> 2) & 1) * 2) % 5 === 0 && (y - top) % 4 !== 3);
      P(x, y, mortar ? ramp(BRICK, 0.75 + Math.abs(u - 0.7), x, y) : ramp(BRICK, 1 - Math.sin(u * 3.1) * 0.75 + (u < 0.65 ? 0.25 : -0.1), x, y));
    }
    R(cx - w / 2 - 2, top - 3, w + 4, 2, 0x2d3047); R(cx - w / 2 - 2, top - 1, w + 4, 2, 0x4b516b); R(cx + w / 2 - 1, top - 3, 3, 4, 0x737c96);
    R(cx - w / 2 - 1, top + 12, w + 2, 2, 0x4b516b);
  }
  // sawtooth roof: slanted steel, lit glass faces
  for (let i = 0; i < 5; i++) {
    const x0 = 6 + i * 29;
    for (let y = 64; y < 80; y++) {
      const edge = x0 + Math.round((80 - y) * 24 / 16);
      for (let x = x0; x < edge; x++) P(x, y, ramp(ROOF, 0.25 + (x - x0) / 40 + (((x - y) & 3) === 0 ? 0.25 : 0), x, y));
      for (let x = Math.max(edge, x0 + 24); x < x0 + 29 && y >= 64; x++) P(x, y, ramp(LIT, 0.1 + (y - 64) / 20 + 0.15 * Math.sin(TAU * 4 * t / CYC + i), x, y));
    }
    for (let y = 64; y < 80; y += 4) R(x0 + 24, y, 5, 1, 0x2e3148);
    R(x0 + 24, 64, 1, 16, 0x1e2034);
  }
  R(4, 79, 148, 2, 0x2e3148);
  // brick wall with per-brick tone, light from the right (the sunset)
  for (let y = 81; y < 136; y++) {
    const row = (y - 81) >> 2, off = (row & 1) * 4, joint = (y - 81) % 4 === 3, xEnd = y < 98 ? 150 : 116;
    for (let x = 6; x < xEnd; x++) {
      const bx = (x - 6 + off) >> 3, v = 0.55 - (x - 6) / 144 * 0.45 + (y - 81) / 55 * 0.35;
      B[y * W + x] = joint || (x - 6 + off) % 8 === 0 ? ramp(BRICK, v + 0.45, x, y) : ramp(BRICK, v + ((((bx * 37 + row * 91) ^ (bx * row)) & 15) / 15 - 0.5) * 0.35, x, y);
    }
  }
  R(6, 81, 144, 1, 0x47212c); R(148, 81, 2, 55, 0x6c3138);
  // windows with steel mullions and flickering warm light
  for (let i = 0; i < 3; i++) {
    const x0 = 16 + i * 28, f = 0.08 * Math.sin(TAU * 12 * t / CYC + i * 2);
    R(x0 - 1, 87, 18, 17, 0x2d1a22);
    R(x0, 88, 16, 15, (x, y) => ramp(LIT, 0.05 + (y - 88) / 20 + f + ((x - x0) > 10 ? 0.15 : 0), x, y));
    R(x0 + 7, 88, 2, 15, 0x2d3047); R(x0, 94, 16, 2, 0x2d3047); R(x0, 88, 16, 1, 0x4b516b);
    R(x0 - 2, 103, 20, 2, 0xa9b1c6); R(x0 - 2, 104, 20, 1, 0x4b516b);
  }
  // sign plate
  R(14, 112, 86, 13, 0x1b1d2e); R(15, 113, 84, 11, 0x2d3047); R(15, 113, 84, 1, 0x4b516b);
  for (const x of [17, 96]) { P(x, 115, 0xa9b1c6); P(x, 121, 0xa9b1c6); }
  // furnace mouth with steel frame and churning glow
  R(116, 98, 34, 38, (x, y) => ramp(STEEL, 0.45 + (y - 98) / 80 + ((x === 116 || y === 98) ? -0.3 : 0), x, y));
  for (let x = 118; x < 150; x += 5) P(x, 100, 0xe4e8f0);
  for (let y = 104; y < 134; y++) for (let x = 121; x < 150; x++) {
    const swirl = Math.sin(x * 0.4 + TAU * 9 * t / CYC) + Math.sin(y * 0.5 - TAU * 6 * t / CYC) + Math.sin((x + y) * 0.2 + TAU * 4 * t / CYC);
    const d = Math.hypot((x - 140) / 18, (y - 122) / 16);
    P(x, y, ramp(HOT, d * 0.8 + 0.1 + swirl * 0.07, x, y));
  }
  R(121, 104, 29, 2, 0x3a1c26);

  // conveyor: steel frame, legs, spinning rollers, moving treads
  const X0 = 150, SPD = 40, BELT = 2.8, FALL = 0.3, PER = 1.2, BEND = X0 + BELT * SPD + 6, BTOP = 126;
  for (let x = X0 + 8; x < BEND; x += 26) { R(x, 134, 3, 10, 0x2d3047); R(x, 134, 1, 10, 0x737c96); R(x - 2, 143, 7, 2, 0x1b1d2e); }
  R(X0, 131, BEND - X0, 4, (x, y) => ramp(STEEL, 0.4 + (y - 131) * 0.15, x, y));
  for (let x = X0 + 3; x < BEND; x += 9) P(x, 132, 0xe4e8f0);
  const spin = TAU * 18 * t / CYC;
  for (let x = X0 + 4; x < BEND; x += 8) disc(x, 129.5, 2.6, (px, py, dx, dy) => {
    const a = Math.atan2(dy, dx) - spin; return Math.cos(a * 2) > 0.6 ? 0xa9b1c6 : (dx + dy < 0 ? 0x4b516b : 0x2d3047);
  });
  const tread = Math.floor(t * SPD) % 6;
  for (let x = X0; x < BEND; x++) { P(x, BTOP, ((x - tread + 600) % 6) < 2 ? 0x2d3047 : 0x4b516b); P(x, BTOP + 1, 0x1b1d2e); }
  R(BEND - 1, BTOP - 1, 2, 9, 0x737c96);

  // iron bars: trapezoid ingots that glow white-hot and cool to blue steel
  const bar = (x, y, heat) => {
    x = Math.round(x); y = Math.round(y);
    for (let j = 0; j < 5; j++) for (let i = (j === 0 ? 1 : 0); i < (j === 0 ? 19 : 20); i++) {
      const lightV = j === 0 ? 0.0 : j === 4 ? 0.85 : 0.3 + (i / 20) * 0.25;
      const c = heat > 0.4 ? ramp(HOT, (1 - heat) / 0.6 * 0.7 + lightV * 0.3, x + i, y + j) : dz(x + i, y + j) < heat / 0.4 * 0.7 ? HOT[j === 0 ? 4 : 5] : ramp(COOL, lightV, x + i, y + j);
      P(x + i, y + j, c);
    }
    if (heat < 0.3) { P(x + 4, y + 1, 0xe4e8f0); P(x + 5, y + 1, 0xe4e8f0); P(x + 13, y + 2, 0xb8c0d4); }
    if (heat > 0.35) for (let i = -1; i < 21; i++) { const c = G(x + i, y + 5); if (y + 5 === BTOP) P(x + i, BTOP, ramp(HOT, 0.55 + (1 - heat) * 0.3, x + i, BTOP)); }
  };
  const PX = 192;
  // press frame (behind bars)
  for (const x of [176, 205]) { R(x, 62, 4, 64, (px, py) => ramp(STEEL, 0.35 + (px - x) * 0.18, px, py)); for (let y = 66; y < 124; y += 8) P(x + 1, y, 0xe4e8f0); }
  let stroke = 1e9;
  const sparks = [];
  const kNow = Math.floor(t / PER);
  for (let k = kNow - 4; k <= kNow; k++) {
    if (k < 0 || k % 7 >= 5) continue;
    const a = t - k * PER;
    if (a < 0 || a >= BELT + FALL) continue;
    const heat = Math.max(0, 1 - a / (BELT + 0.1));
    if (a < BELT) { bar(X0 + a * SPD - 22, BTOP - 5, heat); stroke = Math.min(stroke, Math.abs(a - (PX + 12 - X0) / SPD)); }
    else { const f = a - BELT; bar(X0 + a * SPD - 22, BTOP - 5 + 0.5 * 490 * f * f, heat); }
  }
  // press beam and ram
  R(172, 56, 38, 8, (x, y) => ramp(STEEL, y === 56 ? 0 : y === 63 ? 0.85 : 0.25 + (x - 172) / 60, x, y));
  for (let x = 175; x < 210; x += 6) P(x, 59, 0x1b1d2e);
  const down = Math.max(0, 1 - stroke / 0.16), ram = 64 + Math.round(down * 52);
  R(PX - 3, 64, 6, ram - 64, (x, y) => ramp(STEEL, 0.1 + (x - PX + 3) * 0.17, x, y));
  R(PX - 9, ram, 18, 6, (x, y) => ramp(STEEL, y === ram ? 0 : 0.3 + (x - PX + 9) / 30 + (y - ram) * 0.05, x, y));
  if (down > 0.5) for (let i = 0; i < 16; i++) {
    const s = (t * 7 + i * 0.37) % 1, ang = Math.PI + (i / 15) * Math.PI;
    P(PX + Math.cos(ang) * s * 22, BTOP - 4 + Math.sin(ang) * s * 14 + s * s * 8, i % 3 ? 0xffcf52 : 0xfffff0);
  }

  // rails and ties
  for (let x = 0; x < W; x += 7) { R(x, 170, 5, 3, 0x3e2820); R(x, 170, 5, 1, 0x5a3a2a); }
  for (let x = 0; x < W; x++) { P(x, 166, 0xa9b1c6); P(x, 167, 0x4b516b); P(x, 171, 0xa9b1c6); P(x, 172, 0x4b516b); }
  // ore cart: riveted steel tub on spoked wheels
  const CX = X0 + (BELT + FALL) * SPD - 11, w = ((t - 8.0) % CYC + CYC) % CYC, cC = Math.floor((t - 8.0) / CYC) + 1;
  const landed = c => { let n = 0; for (let j = 0; j < 5; j++) if (c * CYC + j * PER + BELT + FALL <= t) n++; return n; };
  const cart = (cx, n, c) => {
    cx = Math.round(cx);
    for (let j = 0; j < n; j++) bar(cx - 10 + (j % 2 ? 2 : -2), 155 - j * 4, Math.max(0, 0.25 - (t - (c * CYC + j * PER + BELT + FALL)) * 0.09));
    for (let y = 150; y < 164; y++) { const inset = Math.floor((y - 150) / 5); for (let x = cx - 18 + inset; x < cx + 18 - inset; x++) P(x, y, ramp(STEEL, 0.25 + (x - cx + 18) / 50 + (y - 150) / 40, x, y)); }
    R(cx - 19, 149, 38, 2, 0xa9b1c6); R(cx - 19, 150, 38, 1, 0x4b516b);
    for (let x = cx - 15; x < cx + 16; x += 6) { P(x, 153, 0xe4e8f0); P(x, 160, 0x737c96); }
    const roll = cx * 0.35;
    for (const wx of [cx - 10, cx + 10]) disc(wx, 166.5, 4, (px, py, dx, dy) => {
      const rr = Math.hypot(dx, dy), a = Math.atan2(dy, dx) - roll;
      return rr > 0.7 ? 0x1b1d2e : rr < 0.3 ? 0xa9b1c6 : Math.cos(a * 3) > 0.7 ? 0x737c96 : 0x2d3047;
    });
  };
  if (w < 1.2) cart(CX + w * w * 60, 5, cC - 1);
  else if (w < 2.8) { const k = (w - 1.2) / 1.6, e = 1 - (1 - k) * (1 - k); cart(-30 + (CX + 30) * e, 0, cC); }
  else cart(CX, landed(cC), cC);

  bitmap(0, 0, W, H, (c, r) => B[r * W + c]);
  text(57, 118, "IRONWORKS", 9, "#f2c27a", "center");
}
