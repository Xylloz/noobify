// The hero's visualizer: the app's own Stage and Aurora, drawn in the hero's wall and nowhere else on the page.
// The numbers are the app's (src/scenes.rs, src/views.rs, src/viz.rs), so what moves here is what the app draws:
//   madeUpMusic   views.rs made_up_music, at full lift: what the app's demo plays to its looks, as nothing is heard
//   peaks         viz.rs Viz::bars: each peak held 0.22 s, then dropping faster the longer it falls
//   Scene         scenes.rs Scene: the eased beat, the bands, the slow shape, the sparks
//   stage/aurora  scenes.rs Scene::stage and Scene::aurora: cell by cell, layer by layer
// Colours are the theme's accent and ground (views.rs spectrum_color with no song, theme.rs VizInk on a dark ground).
// It asks for frames only while it can be seen, in a tab that is showing. With less motion asked for it stands still.

const BANDS = 32; // a side, as scenes.rs
const HEARD = 96; // bands heard, as views.rs
const ROW = 7;
const LINE = 2;
const LIFT = 1;

export const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
const fract = (v) => v - Math.trunc(v);

export function madeUpMusic(t, count, lift) {
  const k = Math.exp(-fract(t * 2) * 6);
  const bars = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const f = i / count;
    const wobble = 0.5 + 0.5 * Math.sin(t * 3.1 + f * 17) * Math.cos(t * 1.7 + f * 9);
    bars[i] = clamp(((1 - f) ** 1.3 * (0.35 + 0.4 * wobble) + k * Math.max(1 - f * 4, 0) * 0.45) * lift, 0, 1);
  }
  return [bars, k * lift];
}

// `values` shared out into `count` bands, each the loudest of what it covers.
export function bands(values, count) {
  const out = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const from = Math.floor((i * values.length) / count);
    const to = Math.min(Math.max(Math.floor(((i + 1) * values.length) / count), from + 1), values.length);
    for (let j = from; j < to; j++) out[i] = Math.max(out[i], values[j]);
  }
  return out;
}

// A colour with its strength, premultiplied as the app mixes them: [r, g, b, a], 0 to 1.
const strong = (c, a) => [(c[0] / 255) * a, (c[1] / 255) * a, (c[2] / 255) * a, a];
const times = (c, k) => c.map((v) => v * k);
const lerp = (a, b, k) => a.map((v, i) => v + (b[i] - v) * clamp(k, 0, 1));
const css = (c) => (c[3] <= 0 ? "rgba(0,0,0,0)" : `rgba(${c.slice(0, 3).map((v) => Math.round(clamp(v / c[3], 0, 1) * 255)).join(",")},${c[3].toFixed(4)})`);

export function ink(accent) {
  const bright = accent.map((v) => Math.round(v + (255 - v) * 0.55)); // toward_glint, white on a dark ground
  return { paint: (a) => strong(accent, a), hot: (a) => strong(bright, a) };
}

// Up the wall the light runs from the colour into white-hot; a kick lights it from the floor up.
export function wallShade(pen, beat) {
  const bright = 0.72 + 0.28 * beat;
  return (at) => {
    const up = clamp(at, 0, 1);
    const base = up < 0.45 ? pen.paint(0.3 + (0.45 * up) / 0.45) : lerp(pen.paint(0.75), pen.hot(0.95), (up - 0.45) / 0.55);
    return times(lerp(base, strong([255, 255, 255], base[3]), 0.22 * beat * (1 - up)), bright);
  };
}

// Up a layer of the aurora: from faint, through the colour, into a bright crest.
export const layerShade = (pen, middle, top) => (up) =>
  up < 0.5 ? lerp(pen.paint(0.04), pen.paint(middle), up / 0.5) : lerp(pen.paint(middle), pen.hot(top), (up - 0.5) / 0.5);

// The height of one layer's edge at each of its points, 0 to 1 of its room: the bands mirrored, a slow swell along it.
export function silk(values, t) {
  const across = BANDS * 2;
  return Float32Array.from({ length: across }, (_, a) => {
    const v = values[a < BANDS ? a : across - 1 - a];
    return Math.max(v * (1 + 0.18 * Math.sin(t / 0.9 + a * 0.55)) + 0.025 * Math.sin(t / 1.4 + a * 0.9), 0.04);
  });
}

// A smooth line through `points`: each corner becomes a curve through the midpoints on either side of it.
export function smooth(p) {
  const n = p.length;
  if (n < 3) return p.slice();
  const mid = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const out = [p[0]];
  for (let c = 1; c < n - 1; c++) {
    const from = c === 1 ? p[0] : mid(p[c - 1], p[c]);
    const to = mid(p[c], p[c + 1]);
    for (let s = 0; s < 6; s++) {
      const t = s / 6;
      const u = 1 - t;
      out.push([u * u * from[0] + 2 * u * t * p[c][0] + t * t * to[0], u * u * from[1] + 2 * u * t * p[c][1] + t * t * to[1]]);
    }
  }
  out.push(p[n - 1]);
  return out;
}

// What a look remembers from one frame to the next.
export class Scene {
  constructor(random = Math.random) {
    this.random = random;
    this.beat = 0;
    this.slowly = new Float32Array(BANDS);
    this.fine = new Float32Array(BANDS);
    this.caps = new Float32Array(BANDS);
    this.tops = new Float32Array(HEARD);
    this.hold = new Float32Array(HEARD);
    this.kicked = false;
    this.sparks = [];
  }
  step(now, dt, look) {
    const [bars, kick] = madeUpMusic(now, HEARD, LIFT);
    for (let i = 0; i < HEARD; i++) {
      if (bars[i] >= this.tops[i]) {
        this.tops[i] = bars[i];
        this.hold[i] = 0.22;
      } else {
        const falling = this.hold[i] <= 0;
        this.hold[i] -= dt;
        if (falling) this.tops[i] = Math.max(this.tops[i] - dt * Math.min(0.5 - this.hold[i] * 2.5, 2.2), bars[i]);
      }
    }
    // The easing was worked out at 60 frames a second: `per` is how many of those this frame stands for.
    const per = Math.min(dt * 60, 4);
    const eased = (share) => 1 - (1 - share) ** per;
    this.beat += (kick - this.beat) * eased(0.35);
    // The top fifth is nearly always silent; mirrored it would leave both edges flat.
    const most = Math.floor((HEARD * 4) / 5);
    this.fine = bands(bars.subarray(0, most), BANDS);
    this.caps = bands(this.tops.subarray(0, most), BANDS);
    for (let i = 0; i < BANDS; i++) this.slowly[i] += (this.fine[i] - this.slowly[i]) * eased(0.06);
    if (kick > 0.6 && !this.kicked) {
      this.kicked = true;
      if (look === "aurora") {
        for (let i = 0; i < 7; i++) this.sparks.push({ x: this.random(), y: 0.05 + this.random() * 0.2, rise: 0.12 + this.random() * 0.22, drift: this.random() - 0.5, at: now });
      }
    } else if (kick < 0.35) this.kicked = false;
    this.sparks = this.sparks.filter((s) => now - s.at < 1.6);
  }
}

// ---- drawing: `w` by `h` css pixels, the canvas already scaled to the screen's density ----
const shadeGradient = (ctx, y0, y1, shade) => {
  const g = ctx.createLinearGradient(0, y0, 0, y1);
  for (let i = 0; i <= 8; i++) g.addColorStop(i / 8, css(shade(i / 8)));
  return g;
};

// One column of the wall at its full height, and the floor's shine: every column is a cut of these.
let strip = null;
let shine = null;
function stage(ctx, w, h, scene, pen, dpr) {
  const all = BANDS * 2;
  const gap = 2;
  const width = (w - gap * (all - 1)) / all;
  const floor = Math.round(h * 0.88);
  const wall = h * 0.84;
  const shade = wallShade(pen, scene.beat);
  strip ||= document.createElement("canvas");
  const tall = Math.ceil(wall * dpr);
  if (strip.height !== tall || strip.width !== 4) (strip.width = 4), (strip.height = tall);
  const s = strip.getContext("2d");
  s.setTransform(1, 0, 0, dpr, 0, 0);
  s.clearRect(0, 0, 4, wall + 1);
  for (let k = 0; k * ROW < wall; k++) {
    // (a cell's foot and its top, a dark line between each row)
    const foot = wall - k * ROW;
    const g = s.createLinearGradient(0, foot - ROW + LINE, 0, foot);
    g.addColorStop(0, css(shade((k * ROW + ROW - LINE) / wall)));
    g.addColorStop(1, css(shade((k * ROW) / wall)));
    s.fillStyle = g;
    s.fillRect(0, foot - ROW + LINE, 4, ROW - LINE);
  }
  const room = h - floor;
  shine ||= document.createElement("canvas");
  shine.width = 1;
  shine.height = 64;
  const m = shine.getContext("2d");
  m.fillStyle = shadeGradient(m, 64, 0, (up) => lerp([0, 0, 0, 0], pen.paint(0.3), up));
  m.fillRect(0, 0, 1, 64);
  ctx.fillStyle = css(pen.hot(0.95));
  for (let n = 0; n < all; n++) {
    const b = n < BANDS ? BANDS - 1 - n : n - BANDS;
    const x = n * (width + gap);
    const lit = Math.min(Math.max(scene.fine[b] * wall, 2), wall);
    ctx.drawImage(strip, 0, tall - lit * dpr, 4, lit * dpr, x, floor - lit, width, lit);
    // The peak, held a moment above the light.
    ctx.fillRect(x, floor - scene.caps[b] * wall - 4, width, 2);
    // The floor shines back a little of it.
    const mirror = Math.max(Math.min(scene.fine[b] * room * 1.6, room - 1), 0);
    if (mirror > 0) ctx.drawImage(shine, 0, 0, 1, 64, x, floor + 1, width, mirror);
  }
}

function aurora(ctx, w, h, scene, pen, now) {
  const trace = (edge) => {
    ctx.beginPath();
    for (const [x, y] of edge) ctx.lineTo(x, y);
  };
  let front = [];
  // The song's shape behind, the moment's in front.
  for (const [values, room, middle, top] of [[scene.slowly, h * 0.62, 0.14, 0.22], [scene.fine, h * 0.5, 0.24, 0.5]]) {
    front = smooth(Array.from(silk(values, now), (v, a) => [(a / (BANDS * 2 - 1)) * w, h - v * room]));
    trace(front);
    ctx.lineTo(w, h);
    ctx.lineTo(0, h);
    ctx.closePath();
    ctx.fillStyle = shadeGradient(ctx, h, h - room, layerShade(pen, middle, top));
    ctx.fill();
  }
  // The front one's glowing edge: wide faint strokes under the line itself.
  const spread = 3 + 6 * scene.beat;
  ctx.lineJoin = "round";
  for (const [wide, c] of [[1.5 + spread * 2, times(pen.paint(0.9), 0.12)], [1.5 + spread, times(pen.paint(0.9), 0.22)], [1.5, pen.hot(0.85)]]) {
    trace(front);
    ctx.lineWidth = wide;
    ctx.strokeStyle = css(c);
    ctx.stroke();
  }
  // The sparks rise, slow, drift and fade.
  for (const s of scene.sparks) {
    const life = (now - s.at) / 1.6;
    ctx.fillStyle = css(times(pen.hot(1), (1 - life) * 0.9));
    ctx.beginPath();
    ctx.arc((s.x + s.drift * 0.06 * life) * w, h - (s.y + s.rise * life * (2 - life)) * h, 1.6 - life, 0, Math.PI * 2);
    ctx.fill();
  }
}

function start(box) {
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) return; // the still stays
  box.append(canvas);
  const pick = document.querySelector(".viz-pick");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const spent = [];
  let look = "stage";
  let scene = new Scene();
  let pen = null;
  let now = 0; // the look's own clock: it stands while nothing is drawn, and goes on from there
  let last = 0;
  let raf = 0;
  let seen = false;
  let frames = 0;

  const read = () => {
    const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(getComputedStyle(document.documentElement).getPropertyValue("--accent").trim());
    pen = ink(m ? m.slice(1).map((v) => parseInt(v, 16)) : [128, 128, 128]);
  };
  function draw() {
    const dpr = Math.min(devicePixelRatio || 1, 2);
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (!w || !h) return;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    if (look === "stage") stage(ctx, w, h, scene, pen, dpr);
    else aurora(ctx, w, h, scene, pen, now);
    frames++;
  }
  // One moment of it, for a page that is asked to hold still: a second and a half in, just after a kick.
  function hold() {
    scene = new Scene();
    for (now = 0; now < 1.4; now += 1 / 60) scene.step(now, 1 / 60, look);
    draw();
  }
  function tick(at) {
    raf = 0;
    if (!seen || document.hidden || still.matches) return;
    const t0 = performance.now();
    const dt = last ? Math.min((at - last) / 1000, 0.1) : 1 / 60;
    last = at;
    now += dt;
    scene.step(now, dt, look);
    draw();
    spent.push(performance.now() - t0);
    if (spent.length > 600) spent.shift();
    raf = requestAnimationFrame(tick);
  }
  const play = () => {
    if (raf || !seen || document.hidden || still.matches) return;
    last = 0;
    raf = requestAnimationFrame(tick);
  };
  const pause = () => {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
  };
  const settle = () => {
    pause();
    if (still.matches) hold();
    else play();
  };

  read();
  hold(); // a first picture before it is shown, so the still never gives way to an empty wall
  box.classList.add("on");
  new IntersectionObserver((list) => {
    seen = list[list.length - 1].isIntersecting;
    if (seen) play();
    else pause();
  }).observe(box);
  new ResizeObserver(() => raf || draw()).observe(canvas);
  new MutationObserver(() => {
    read();
    if (!raf) draw();
  }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  document.addEventListener("visibilitychange", () => (document.hidden ? pause() : play()));
  still.addEventListener("change", settle);
  if (pick) {
    pick.hidden = false;
    pick.addEventListener("click", (e) => {
      const b = e.target.closest("button[data-look]");
      if (!b || b.dataset.look === look) return;
      look = b.dataset.look;
      scene.sparks = [];
      for (const other of pick.querySelectorAll("button")) other.setAttribute("aria-pressed", String(other === b));
      if (still.matches) hold();
      else if (!raf) draw();
    });
  }
  window.__heroViz = {
    stats() {
      const s = [...spent].sort((a, b) => a - b);
      const at = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))] ?? 0;
      return { look, frames, seen, running: raf !== 0, samples: s.length, median: at(0.5), p95: at(0.95), max: s[s.length - 1] ?? 0 };
    },
  };
}

if (typeof document !== "undefined") {
  const box = document.querySelector(".hero-viz");
  if (box) start(box);
}
