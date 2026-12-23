"use strict";
/* Square cells, colours, and what every scene shares. */
const Vela = (() => {
  const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((v) => (v + 0.5) / 16);
  const hex = (text) => [1, 3, 5].map((at) => parseInt(text.slice(at, at + 2), 16));
  const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
  const clamp = (v, low, high) => Math.min(high, Math.max(low, v));
  const chance = (n, salt) => { const s = Math.sin(n * 127.1 + salt * 311.7) * 43758.5453; return s - Math.floor(s); };
  const lit = (x, y, amount) => amount > BAYER[(y & 3) * 4 + (x & 3)];

  class Grid {
    constructor(canvas) { this.canvas = canvas; this.pen = canvas.getContext("2d"); this.w = this.h = 0; }
    fit(width, height, cell) {
      this.w = Math.max(1, Math.ceil(width / cell)); this.h = Math.max(1, Math.ceil(height / cell)); this.cell = cell;
      this.canvas.width = this.w; this.canvas.height = this.h;
      this.canvas.style.width = this.w * cell + "px"; this.canvas.style.height = this.h * cell + "px";
      this.image = this.pen.createImageData(this.w, this.h);
    }
    clear() { this.image.data.fill(0); }
    put(x, y, color, strength = 1) {
      x = Math.round(x); y = Math.round(y);
      if (x < 0 || y < 0 || x >= this.w || y >= this.h) return;
      const at = (y * this.w + x) * 4, data = this.image.data, under = data[at + 3] > 0, keep = under ? 1 - strength : 0;
      for (let i = 0; i < 3; i++) data[at + i] = data[at + i] * keep + color[i] * (1 - keep);
      data[at + 3] = under ? 255 : Math.round(255 * strength);
    }
    box(x, y, w, h, color, strength) { for (let row = 0; row < h; row++) for (let column = 0; column < w; column++) this.put(x + column, y + row, color, strength); }
    art(rows, x, y, colors) { rows.forEach((row, down) => [...row].forEach((code, along) => { if (colors[code]) this.put(x + along, y + down, colors[code]); })); }
    show() { this.pen.putImageData(this.image, 0, 0); }
  }

  const ACCENTS = {
    Ember: ["#ffd23f", "#ff9f1c", "#ff6b1a", "#e0393e", "#8f2d56"],
    Coral: ["#ffe0a3", "#ffb088", "#ff806c", "#d9527a", "#7c3a78"],
    Gold: ["#fff0a8", "#ffd84d", "#f0b840", "#c98a1b", "#7a5a1e"],
    Lagoon: ["#d9f99d", "#6ee7a8", "#40c4b4", "#1e88b5", "#27408b"],
    Iris: ["#f5c2ff", "#c4a1ff", "#9c8cff", "#6a5ae0", "#3b3390"],
    Rose: ["#ffd1dc", "#ff9ebf", "#f478a8", "#c2478f", "#6b2c70"],
  };
  const MATES = [
    ["Duck", 1, "#ffd23f #e0a126 #f07a2b", ".....aaa..|....aakac.|....aaaacc|a....aaa..|aaaaaaaa..|aabbaaaa..|.aabbbaa..|..aaaaa...|...c.c...."],
    ["Crab", 3, "#e8513d #ffa07a #e8513d", "aa......aa|a........a|aa..aa..aa|.aaaaaaaa.|..akaaka..|.aaaaaaaa.|..abbbba..|.a.a..a.a.|a........a"],
    ["Cat", 6, "#e79a4b #b9692b #fff0dc", ".a....a...|.aa..aa...|.aaaaaa...|.akaaka..b|.aaccaa..b|..aaaa...a|.aaccaa.a.|.aaccaaaa.|.aabbaa..."],
    ["Parrot", 10, "#43b66a #e0483e #ffc23c", "...aaaa...|..aawkacc.|..aawwacc.|..aaaaa.c.|.bbaaaa...|.bbbaaa...|..bbbaa...|..bb.c.c..|.bb......."],
    ["Frog", 15, "#6cbf4b #2f6b38 #ddf0a8", ".aaa..aaa.|.aka..aka.|.aaaaaaaa.|aaaaaaaaaa|aabbbbbbaa|.aaccccaa.|aaccccccaa|a.accccaca|aa.a..a.aa"],
    ["Penguin", 21, "#49699a #2f466b #f59a33", "...aaaa...|..aaaaaa..|..wkaakw..|..aaccaa..|.aawwwwaa.|.aawwwwaa.|.a.wwww.a.|..awwwwa..|..cc..cc.."],
    ["Octopus", 28, "#b072e0 #7b46ab #ddb4f7", "...aaaa...|..aaaaaa..|.acaaaaaa.|.awkaawka.|.aaaaaaaa.|..abbbba..|.a.aa.aa.a|a.a..a..a.|.a..a...a."],
    ["Ghost", 40, "#eef3ff #b5c1e0 #f5b5c8", "...aaaa...|..aaaaaa..|.aakaakaa.|.aakaakaa.|.accaacca.|.aaakkaaa.|aaaaaaaaaa|.aaaaaaab.|.a.ab.ab.."],
  ].map(([name, level, colors, art]) => {
    const [a, b, c] = colors.split(" ").map(hex);
    return { name, level, art: art.split("|"), colors: { a, b, c, w: hex("#f8f5ea"), k: hex("#1b1a24") } };
  });

  const month = new Date().getMonth();
  const state = {
    ramp: ACCENTS.Ember.map(hex), mate: MATES[2],
    season: ["Winter", "Winter", "Spring", "Spring", "Spring", "Summer", "Summer", "Summer", "Autumn", "Autumn", "Autumn", "Winter"][month],
  };
  const still = matchMedia("(prefers-reduced-motion: reduce)"), born = performance.now();
  const clock = () => (performance.now() - born) / 1000 + 20;
  return { hex, mix, clamp, chance, lit, Grid, ACCENTS, MATES, state, still, clock, month, CREAM: hex("#f5f1e4") };
})();
