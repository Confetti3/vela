"use strict";
/* The sea, what the season leaves at its foot, and the sea bed. */
Vela.scenes = (() => {
  const { hex, mix, clamp, chance, lit, Grid, state, still, clock, CREAM } = Vela, by = (id) => document.getElementById(id);

  // Sky and water by the clock, as in the app.
  const KEYS = [
    [0, ["#0b0d15", "#11152b", "#1b1d45", "#33265c", null]], [5, ["#0b0d15", "#11152b", "#1b1d45", "#33265c", null]],
    [6.8, ["#27305e", "#5b4785", "#b8607f", "#f0936a", "#ffd58e"]], [9.5, ["#1f5e96", "#2f78ae", "#4f97c2", "#86bdd2", "#d6e7d3"]],
    [16, ["#1f5e96", "#2f78ae", "#4f97c2", "#86bdd2", "#d6e7d3"]], [18.3, ["#15152f", "#3f245c", "#9a3565", "#e8573c", "#ffb13d"]],
    [20.8, ["#0b0d15", "#11152b", "#1b1d45", "#33265c", null]], [24, ["#0b0d15", "#11152b", "#1b1d45", "#33265c", null]],
  ];
  const asked = Number(new URLSearchParams(location.search).get("hour") ?? NaN);
  const hour = () => { const now = new Date(); return Number.isFinite(asked) ? asked : now.getHours() + now.getMinutes() / 60; };
  function weather() {
    const at = hour() % 24, next = Math.max(1, KEYS.findIndex(([key]) => key > at)), [a, before] = KEYS[next - 1], [b, after] = KEYS[next], t = (at - a) / (b - a);
    const color = (value) => (value ? hex(value) : state.ramp[4]), sky = before.map((value, i) => mix(color(value), color(after[i]), t));
    const day = at >= 6 && at < 19.5, along = day ? (at - 6) / 13.5 : ((at + 4.5) % 24) / 10.5;
    const water = [mix(sky[1], hex("#1c5c8e"), 0.45), mix(sky[0], hex("#17497a"), 0.55), mix(sky[0], hex("#0e2c54"), 0.55)];
    return { sky, day, x: 0.56 + along * 0.36, up: 0.1 + Math.sin(clamp(along, 0, 1) * Math.PI) * 0.62, foam: mix(sky[4], CREAM, 0.45),
      water: [water[0], mix(water[0], water[1], 0.6), water[1], mix(water[1], water[2], 0.6), water[2]], disc: hex(day ? "#ffe9a8" : "#efe9d2") };
  }

  const sea = new Grid(by("sea"));
  const WOOD = { rim: hex("#ecd3a0"), wood: hex("#8a3f2b"), deep: hex("#552a26"), mast: hex("#2a1c20"), shade: hex("#cfc6bd"), flag: hex("#e8503a") };
  const DEPTH = [0, 0.1, 0.26, 0.48, 0.76];
  let boatAt = 0, course = null, hop = -9, touches = [], drops = [], stars = [], swell = 0;
  function level(layer, x, t) {
    const near = layer / 4, tall = (0.8 + near * 1.9) * (1 + swell * 2.2), wide = 1 + near * 1.5;
    let y = sea.line + (sea.h - sea.line) * DEPTH[layer];
    y -= tall * (Math.sin(x / (9 * wide) + t * (0.7 + near * 0.3) + layer * 2.1) + 0.6 * Math.sin(x / (4.3 * wide) - t * 0.9 + layer) + 0.35 * Math.sin(x / (17 * wide) + t * 0.4));
    for (const touch of touches) if (!touch.sky) {
      const age = t - touch.t, away = Math.abs(x - touch.x) - age * 26;
      if (Math.abs(away) < 16) y -= Math.cos(away / 3.2) * Math.exp(-away * away / 60) * 4 * Math.exp(-age * 1.1) * (0.4 + near);
    }
    return y;
  }
  function drawBoat(t) {
    const size = sea.size, x = boatAt * sea.w, y = level(2, x, t) + size * 0.03, ramp = state.ramp;
    const lean = clamp((level(2, x + size * 0.25, t) - level(2, x - size * 0.25, t)) / (size * 0.5), -0.3, 0.3) * 0.7, cos = Math.cos(lean), sin = Math.sin(lean);
    const between = (v, low, high) => v >= low && v <= high;
    for (let row = -Math.ceil(size * 1.1); row < size * 0.25; row++) for (let column = -Math.ceil(size * 0.65); column < size * 0.65; column++) {
      const u = (column * cos + row * sin) / size, v = (column * sin - row * cos) / size, half = 0.3 + (v + 0.1) * 0.62;
      let color = null;
      if (between(v, -0.1, 0.13) && Math.abs(u - 0.01) < half) color = v > 0.1 ? WOOD.rim : v > 0 ? WOOD.wood : WOOD.deep;
      else if (between(v, 0.13, 1) && Math.abs(u) < 0.016) color = WOOD.mast;
      else if (between(v, 0.2, 0.94) && u < -0.016 && u > -0.42 * (1 - (v - 0.2) / 0.74) ** 0.8) color = u > -0.09 * (1 - v) - 0.03 || Math.abs((v * 5) % 1 - 0.1) < 0.07 ? ramp[2] : ramp[1];
      else if (between(v, 0.2, 0.86) && u > 0.03 && u < 0.03 + 0.36 * (1 - (v - 0.2) / 0.66) ** 0.85) color = u < 0.075 ? WOOD.shade : CREAM;
      else if (between(u, 0.014, 0.17) && Math.abs(v - 0.975 - Math.sin(u * 26 - t * 6) * 0.012) < 0.024) color = WOOD.flag;
      if (color) sea.put(x + column, y + row, color);
    }
    const jump = t - hop < 0.7 ? Math.sin((t - hop) / 0.7 * Math.PI) * 7 : 0, left = x + (0.13 * cos + 0.125 * sin) * size, foot = y + (0.13 * sin - 0.125 * cos) * size;
    sea.art(state.mate.art, Math.round(left), Math.round(foot - 9 - jump), state.mate.colors);
    for (let i = 0; i < 14; i++) {
      const along = chance(i, 1), blink = (t * 1.3 + chance(i, 2)) % 1, behind = i % 3 > 0;
      sea.put(x + (behind ? -size * (0.32 + along * 0.4 * blink) : size * (0.36 + along * 0.05)), y + size * 0.05 - (behind ? 0 : blink * 4) + chance(i, 3) * 2, CREAM, 0.7 * (1 - blink));
    }
    sea.boat = [left - 3, foot - 14, left + 13, foot + 3];
  }
  function garland(t, heard) {
    const LAMPS = ["#ffc04a", "#f0503c", "#4fc98a", "#5aa2ff"].map(hex), WIRE = hex("#2f4a3a"), DARK = hex("#14161f");
    for (let x = 0; x < sea.w; x++) {
      const along = (x % 36) / 36, y = Math.round(along * (1 - along) * 9); sea.put(x, y, WIRE);
      if (x % 9 !== 4) continue;
      const lamp = (x - 4) / 9, color = LAMPS[lamp % 4], glow = clamp(0.55 + 0.2 * Math.sin(t * 1.3 + lamp * 2.1) + [heard.low, heard.mid, heard.high][lamp % 3] * 0.6, 0, 1);
      sea.box(x - 1, y + 1, 4, 4, color, 0.25 * glow); sea.box(x, y + 2, 2, 2, mix(mix(color, DARK, 0.5), mix(color, CREAM, 0.25), glow));
    }
  }
  function drawSea(t) {
    const heard = { low: 0.22 + 0.16 * Math.sin(t * 0.7), mid: 0.2 + 0.14 * Math.sin(t * 1.1 + 2), high: 0.12 }, { w, h, line } = sea, { sky, water, foam, disc, day, x, up } = weather();
    swell += (heard.low * 0.75 + heard.mid * 0.35 - swell) * 0.35;
    const sunX = Math.round(w * x), sunR = clamp(h * 0.07, 6, 11), high = Math.round(line * (1 - up)), sunY = sunX - sunR * 2 < sea.text.right ? Math.max(high, Math.min(line, Math.round(sea.text.foot + sunR * 1.4))) : high, halo = sunR * (2 + heard.low * 0.9);
    for (let y = 0; y < line + 8; y++) {
      const depth = clamp(y / line, 0, 0.9999) * 4, step = Math.floor(depth), part = depth - step;
      for (let column = 0; column < w; column++) {
        let color = sky[lit(column, y, part) ? step + 1 : step];
        const far = Math.hypot(column - sunX, y - sunY);
        if (far < sunR + 0.35) color = !day && Math.hypot(column - sunX + sunR * 0.55, y - sunY + 2) < sunR * 0.92 ? mix(color, disc, 0.12) : disc;
        else if (far < halo && lit(column, y, 0.6 * (1 - (far - sunR) / (halo - sunR)))) color = mix(color, disc, 0.35);
        sea.put(column, y, color);
      }
    }
    if (!day) for (const star of stars) {
      const shine = clamp(0.4 + 0.3 * Math.sin(t * star.pace + star.seed * 9) + heard.high * 0.9, 0, 1);
      sea.put(star.x, star.y, CREAM, shine);
      if (star.big && shine > 0.55) for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) sea.put(star.x + dx, star.y + dy, CREAM, shine * 0.35);
    }
    for (const touch of touches) if (touch.sky && t - touch.t < 0.9) {
      const age = t - touch.t;
      if (day) for (let i = 0; i < 3; i++) { const bx = touch.x + age * (30 + i * 6) + i * 5, y = touch.y - age * 14 + i * 3, flap = Math.sin(t * 16 + i) > 0 ? 1 : 0; for (const [dx, dy] of [[-2, -flap], [-1, 0], [0, 1], [1, 0], [2, -flap]]) sea.put(bx + dx, y + dy, WOOD.mast); }
      else for (let i = 0; i < 12; i++) sea.put(touch.x + age * 46 - i, touch.y + age * 20 - i * 0.44, CREAM, (1 - i / 12) * (1 - age / 0.9));
    }
    for (let layer = 0; layer < 5; layer++) {
      const next = water[Math.min(4, layer + 1)], foot = layer < 4 ? line + (h - line) * DEPTH[layer + 1] + 8 : h;
      for (let column = 0; column < w; column++) {
        const top = Math.round(level(layer, column, t));
        for (let y = top; y < Math.min(h, foot + 14); y++) sea.put(column, y, lit(column, y, clamp((y - top) / (foot - top), 0, 1) * 0.8) ? next : water[layer]);
        if (Math.sin(column / (5 + layer * 2.5) + t * 0.6 + layer * 4) + swell > -0.1) sea.put(column, top, foam, 0.75 - layer * 0.12);
        if (Math.abs(column - sunX) < sunR * (0.5 + layer * 0.22)) for (let y = top + 2; y < Math.min(h, foot); y += 3) if (Math.sin(y * 2.3 + column * 0.35 + t * 2.2 + Math.sin(y) * 5) > 0.35) sea.put(column, y, disc, 0.6 - layer * 0.1);
      }
      if (layer === 2) drawBoat(t);
    }
    for (const drop of drops) sea.put(drop.x, drop.y, CREAM, 0.95);
    if (state.season === "Winter" && Vela.month === 11) garland(t, heard);
    sea.show();
  }
  /** Where the greeting is, so nothing large sails or shines behind it. */
  function words() {
    const box = sea.canvas.getBoundingClientRect(), all = document.createRange(), intro = document.querySelector(".intro"), under = intro.getBoundingClientRect();
    const right = Math.max(...[...intro.children].map((line) => { all.selectNodeContents(line); return all.getBoundingClientRect().right; }));
    sea.text = { right: (right - box.left) / sea.cell, foot: (under.bottom - box.top) / sea.cell };
    // Beside the words where there is room, otherwise below them.
    sea.beside = sea.text.right < sea.w * 0.62;
    sea.size = clamp(sea.beside ? sea.h * 0.44 : Math.min(sea.h * 0.44, sea.line + (sea.h - sea.line) * 0.26 - sea.text.foot - 2), 26, 72);
    sea.from = sea.beside ? Math.min(0.8, (sea.text.right + sea.size * 0.62) / sea.w) : 0.14;
  }
  const berth = () => (sea.beside ? Math.max(0.66, sea.from) : 0.36);
  function moveSea(t, dt) {
    boatAt += clamp((course ?? berth()) - boatAt, -0.09 * dt, 0.09 * dt); touches = touches.filter((touch) => t - touch.t < 4);
    for (const drop of drops) { drop.x += drop.vx * dt; drop.y += drop.vy * dt; drop.vy += 70 * dt; }
    drops = drops.filter((drop) => drop.y < drop.end);
  }
  sea.canvas.addEventListener("pointerdown", (event) => {
    const box = sea.canvas.getBoundingClientRect(), x = (event.clientX - box.left) / sea.cell, y = (event.clientY - box.top) / sea.cell, t = clock(), [left, top, right, foot] = sea.boat;
    if (x > left && x < right && y > top && y < foot) hop = t;
    else { course = clamp(x / sea.w, sea.from, 0.86); touches = [...touches.slice(-5), { x, y, t, sky: y < sea.line }]; if (y >= sea.line) for (let i = 0; i < 18; i++) drops.push({ x, y, vx: (Math.random() - 0.5) * 34, vy: -16 - Math.random() * 28, end: y + 2 }); }
    wake();
  });

  // What the season leaves along the foot of the sea, and what is in the air.
  const drift = new Grid(by("drift")), air = new Grid(by("air")), DEEP = 9;
  const RAMPS = { Autumn: ["#ffcf5c", "#f0932b", "#d9572b", "#a8342c", "#5d2230"].map(hex), Petals: ["#f7b7cb", "#fbe3e8", "#f08fb0", "#b9a5f0"].map(hex), Grass: ["#5fae5a", "#3f8a55"].map(hex) };
  const LEAVES = [[".a.", "aba", ".b."], ["aa.", ".bb"], [".aa", "ab."], ["a.a", ".b.", "a.."]];
  const leaf = (grid, x, y, seed) => { const color = RAMPS.Autumn[Math.floor(chance(seed, 5) * 4)]; grid.art(LEAVES[seed % 4], Math.round(x), Math.round(y), { a: color, b: mix(color, RAMPS.Autumn[4], 0.45) }); };
  let brushed = [], puffs = [], pointer = null;
  const outline = (x) => clamp(0.52 + 0.24 * Math.sin(x / 23 + 0.8) + 0.16 * Math.sin(x / 9.1) + 0.08 * Math.sin(x / 4.3) + chance(x >> 1, 301) * 0.12, 0.12, 1);
  const pile = (x) => outline(x) * (0.45 + 0.55 * (1 - Math.exp(-(clock() - 20) / 40))) * DEEP * (1 - (brushed[x] || 0));
  function drawDrift(t) {
    const floor = drift.h; drift.clear();
    for (let x = 0; x < drift.w; x++) {
      const deep = pile(x);
      if (state.season === "Winter") {
        const tall = Math.round(deep + (chance(x, 303) - 0.5) * Math.max(0, 2.4 - deep));
        for (let y = 1; y <= tall; y++) drift.put(x, floor - y, hex(y === tall ? "#ffffff" : y === 1 && tall > 2 || (y === 2 && tall > 4 && (x + tall) % 2 === 0) ? "#a9c1dc" : "#e6eef8"));
      } else if (state.season === "Autumn") {
        for (let y = 1; y <= deep - 1.5; y++) drift.put(x, floor - y, mix(RAMPS.Autumn[2 + Math.floor(chance(x >> 1, y + 331) * 2)], RAMPS.Autumn[4], 0.35));
        if (x % 2 && deep > 0.9 + chance(x, 332) * 1.4) leaf(drift, x, floor - Math.max(2, Math.round(deep)) - 1 + Math.round(chance(x, 3)), x);
      } else if (state.season === "Spring") {
        const grass = Math.round(deep * (0.25 + 0.4 * chance(x, 340)));
        for (let y = 1; y <= grass; y++) drift.put(x, floor - y, RAMPS.Grass[x % 2]);
        if (x % 5 === Math.floor(chance(x, 7) * 2) && deep > 2.6) {
          const stem = Math.round(deep * (0.9 + chance(x, 8) * 0.5)), lean = Math.round(Math.sin(t * 0.8 + x * 0.21) * 0.9), petal = RAMPS.Petals[Math.floor(chance(x, 9) * 4)];
          for (let y = 1; y <= stem; y++) drift.put(x + (y * 2 > stem ? lean : 0), floor - y, RAMPS.Grass[1]);
          for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) drift.put(x + lean + dx, floor - stem - 1 + dy, petal);
          drift.put(x + lean, floor - stem - 1, hex("#f2b53c"));
        }
      } else if (state.season === "Summer") {
        const tall = Math.round(deep * 0.7);
        for (let y = 1; y <= tall; y++) drift.put(x, floor - y, hex(y === tall ? "#f6e3b4" : chance(x, y + 350) > 0.86 ? "#b98f55" : "#e3c688"));
      }
    }
    for (const puff of puffs) drift.put(puff.x, puff.y, puff.color);
    drift.show();
  }
  const loose = (seed) => ({ Winter: hex("#f4f8ff"), Autumn: RAMPS.Autumn[Math.floor(chance(seed, 5) * 4)], Spring: RAMPS.Petals[seed & 3], Summer: hex("#e9cf98") })[state.season];
  addEventListener("pointermove", (event) => {
    const x = Math.floor(event.clientX / 3), before = pointer; pointer = x;
    const edge = drift.canvas.getBoundingClientRect().bottom;
    if (state.season === "Off" || before === null || event.clientY < edge - 33 || event.clientY > edge + 4) return;
    for (let near = x - 6; near <= x + 6; near++) {
      const reach = 1 - Math.abs(near - x) / 7, deep = pile(near);
      if (near >= 0 && reach > 0.4 && deep > 1.5 && puffs.length < 70) puffs.push({ x: near, y: drift.h - deep, vx: clamp(x - before, -24, 24) * 0.9 + (Math.random() - 0.5) * 14, vy: -10 - Math.random() * 16, age: 0, color: loose(near) });
      if (near >= 0) brushed[near] = Math.max(brushed[near] || 0, Math.sqrt(reach));
    }
    wake();
  }, { passive: true });
  function moveDrift(dt) {
    for (const x in brushed) brushed[x] = Math.max(0, brushed[x] - dt / 40);
    for (const puff of puffs) { puff.age += dt; puff.vy += 70 * dt; puff.x += puff.vx * dt; puff.y += puff.vy * dt; }
    puffs = puffs.filter((puff) => puff.age < 0.9 && puff.y < drift.h);
  }
  function drawAir(t) {
    air.clear();
    if (state.season !== "Off" && !still.matches) {
      const [every, speed, sway] = { Winter: [1100, 9, 2], Autumn: [4200, 8, 7], Spring: [3800, 6, 6], Summer: [5200, -3, 5] }[state.season], across = air.w + 12;
      for (let i = 0; i < clamp(across * air.h / every, 4, 90); i++) {
        const swing = t * (0.5 + chance(i, 63) * 0.6) + chance(i, 64) * 6.28, x = (chance(i, 60) * across + t * (1 + chance(i, 65) * 2.5)) % across - 6 + Math.sin(swing) * sway * (0.5 + chance(i, 66));
        const y = (((chance(i, 61) * air.h + t * speed * (0.6 + chance(i, 62) * 0.8)) % air.h) + air.h) % air.h;
        if (state.season === "Autumn") leaf(air, x, y, i * 4 + Math.floor(swing / 1.6) % 4); else air.put(x, y, loose(i), 0.35 + chance(i, 67) * 0.4);
      }
    }
    air.show();
  }

  // The sea bed and its kelpie.
  const bed = new Grid(by("bed"));
  const SAND = ["#12202e", "#1a3440", "#2a4c50"].map(hex), WEED = ["#123a3a", "#1c5a4c", "#2f7d5c"].map(hex);
  const HIDE = { dark: hex("#174a5c"), mid: hex("#2b7f8c"), light: hex("#62bdb9"), eye: hex("#ffd98a"), mane: hex("#3c9a68"), maneDark: hex("#226449") };
  const FAR_LEG = [[[60, 36, 3.2], [69, 38, 2.2], [68, 46, 1.4], [71, 48, 1.5]]];
  const BODY = [
    [[4, 15, 0.8], [9, 25, 2], [18, 33, 3.6], [30, 35, 5.6], [42, 32, 7.6], [54, 32, 7.8], [60, 28, 6.4], [66, 19, 4.6], [70, 11, 3.9]],
    [[70, 11, 4.6], [76, 14.5, 3.5], [82, 18.5, 2.9]], [[56, 38, 3.4], [63, 43, 2.2], [59, 50, 1.4], [62, 52, 1.5]],
    [[4, 15, 1.6], [-1, 9, 1.9], [-3, 3, 0.5]], [[4, 15, 1.6], [9, 9, 1.8], [13, 4, 0.5]], [[69, 8, 1.4], [68, 3, 0.5]],
  ];
  function limb(points, x, y) {
    let best = [9, 0];
    for (let i = 0; i + 1 < points.length; i++) {
      const [ax, ay, ar] = points[i], [bx, by2, br] = points[i + 1], dx = bx - ax, dy = by2 - ay, along = clamp(((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy), 0, 1);
      const thick = ar + (br - ar) * along, far = Math.hypot(x - ax - dx * along, y - ay - dy * along) / thick;
      if (far < best[0]) best = [far, (y - ay - dy * along) / thick];
    }
    return best;
  }
  function drawKelpie(left, top, t) {
    const sway = (x) => Math.sin(x / 15 - t * 1.6) * clamp((62 - x) / 24, 0.25, 2.2);
    for (const [parts, far] of [[FAR_LEG, true], [BODY, false]]) for (let x = -8; x < 90; x++) for (let y = -4; y < 58; y++) {
      let best = [9, 0];
      for (const part of parts) { const found = limb(part, x, y - sway(x)); if (found[0] < best[0]) best = found; }
      if (best[0] <= 1) bed.put(left + x, top + y, !far && lit(x & 3, y & 3, 0.1 - best[1] * 0.9) ? HIDE.light : far || lit(x & 3, y & 3, best[1] * 0.9) ? HIDE.dark : HIDE.mid);
    }
    for (let strand = 0; strand < 11; strand++) {
      const root = strand / 10, x0 = 68 - root * 14, y0 = 7 + root * 17, long = 12 + chance(strand, 4) * 8;
      for (let i = 0; i < long; i++) { const x = x0 - i * 0.95, y = y0 + sway(x0) + i * 0.32 + Math.sin(i / 3.2 - t * 2.1 + strand) * (i / long) * 2.6; bed.put(left + x, top + y, strand % 3 ? HIDE.mane : HIDE.maneDark); if (i < long * 0.6) bed.put(left + x, top + y + 1, HIDE.maneDark); }
    }
    if ((t + 1) % 5.3 > 0.16) for (const x of [73, 74]) bed.put(left + x, top + 9 + sway(73), HIDE.eye);
    bed.put(left + 82, top + 17 + sway(82), HIDE.dark);
  }
  function drawBed(t) {
    const { w, h } = bed, ground = (x) => h - 9 - 3 * Math.sin(x / 31) - 2 * Math.sin(x / 13 + 2); bed.clear();
    const weeds = (front) => { for (let i = 0; i < w / 7; i++) {
      if ((chance(i, 8) > 0.72) !== front) continue;
      const x = chance(i, 5) * w, tall = 10 + chance(i, 6) * (front ? 16 : 30), color = WEED[front ? 2 : Math.floor(chance(i, 7) * 2)];
      for (let up = 0; up < tall; up++) { const bend = Math.sin(up / 7 - t * 1.1 + i) * up / tall * 3.5; bed.put(x + bend, ground(x) + 3 - up, color); if (up % 4 < 2) bed.put(x + bend + (up % 8 < 4 ? 1 : -1), ground(x) + 3 - up, color); }
    } };
    weeds(false);
    const left = Math.round(w > 130 ? w * 0.54 : (w - 82) / 2), top = Math.round(h - 74 + Math.sin(t * 0.8) * 2); drawKelpie(left, top, t);
    for (let x = 0; x < w; x++) for (let y = Math.round(ground(x)); y < h; y++) { const depth = y - ground(x); bed.put(x, y, depth < 1 ? SAND[2] : lit(x, y, 0.5 - depth / 14) ? SAND[1] : SAND[0]); }
    weeds(true);
    for (let i = 0; i < 9; i++) { const age = (t * (0.07 + chance(i, 11) * 0.05) + chance(i, 12)) % 1; bed.put(left + 86 + Math.sin(age * 14 + i) * 2 + i % 3, top + 14 - age * (top + 20), HIDE.light); }
    bed.show();
  }

  // One clock. It rests when nothing moves or nothing can be seen.
  const seen = new Set();
  let running = false, before = 0;
  function frame() {
    const t = clock(), above = seen.has(sea.canvas);
    if (t - before >= 0.045) {
      const dt = Math.min(0.1, t - before); before = t; moveSea(t, dt); moveDrift(dt);
      if (above) { drawSea(t); drawDrift(still.matches ? 20 : t); drawAir(t); }
      if (seen.has(bed.canvas)) drawBed(still.matches ? 20 : t);
    }
    const busy = puffs.length || drops.length || touches.length || t - hop < 0.8 || Math.abs((course ?? berth()) - boatAt) > 0.001;
    running = !document.hidden && seen.size > 0 && (!still.matches || Boolean(busy));
    if (running) requestAnimationFrame(frame);
  }
  function wake() { if (!running) { running = true; requestAnimationFrame(frame); } }
  function redraw() { drawSea(clock()); drawDrift(20); drawAir(clock()); wake(); }
  let shape = "";
  function fit() {
    const box = by("harbour").getBoundingClientRect(), now = [box.width, box.height, innerWidth].join(); if (now === shape) return; shape = now;
    sea.fit(box.width, box.height, box.width < 600 ? 3 : 4); sea.line = Math.round(sea.h * 0.6); words();
    bed.fit(box.width, 440, box.width < 600 ? 4 : 5); drift.fit(box.width, 48, 3); air.fit(box.width, box.height, 3);
    stars = Array.from({ length: Math.round(sea.w * sea.line / 240) }, (_, i) => ({ x: Math.floor(chance(i, 21) * sea.w), y: Math.floor(chance(i, 22) * sea.line * 0.7), seed: chance(i, 23), pace: 0.6 + chance(i, 24) * 1.8, big: i % 9 === 0 }));
    boatAt = course ?? berth(); brushed = []; redraw(); drawBed(20);
  }
  new ResizeObserver(fit).observe(document.documentElement); new ResizeObserver(fit).observe(by("harbour"));
  const watch = new IntersectionObserver((entries) => { for (const entry of entries) entry.isIntersecting ? seen.add(entry.target) : seen.delete(entry.target); wake(); });
  watch.observe(sea.canvas); watch.observe(bed.canvas);
  document.addEventListener("visibilitychange", wake); still.addEventListener("change", redraw); fit();
  document.fonts.ready.then(() => { words(); redraw(); });
  return { redraw, hour, words, hop: () => { hop = clock(); wake(); }, sweep: () => { brushed = []; } };
})();
