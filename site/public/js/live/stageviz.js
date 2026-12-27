// Live start-page visualizer: the desktop app's own Stage (segmented LED wall with falling peaks
// and floor shine) and Aurora (double silk ribbons with glowing edge and rising sparks), adapted
// directly from site/public/js/hero.js so /live/ wears the exact same visualizers as the app.
// Reads colours from CSS theme variables (--accent, --accent-2, --viz-ink), continues its clock
// across /live/* pages via sessionStorage, pauses when hidden or off-screen, renders one still
// frame with prefers-reduced-motion, and stays under 2 ms script time/frame on phones.

const BANDS = 32;
const HEARD = 96;
const ROW = 7;
const LINE = 2;
const CLOCK_KEY = "noobify-live-viz";
const BG_KEY = "noobify-bg";

const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
const fract = (v) => v - Math.trunc(v);

function parseHex(c, fallback) {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec((c || "").trim());
  return m ? [parseInt(m[1], 16), parseInt(m[2], 16), parseInt(m[3], 16)] : fallback;
}

export function madeUpMusic(t, count, lift = 1, bpm = 120) {
  const bps = Math.max(0.8, Math.min(3.5, bpm / 60));
  const k = Math.exp(-fract(t * bps) * 5.2);
  const snare = Math.exp(-fract(t * bps + 0.5) * 6.5);
  const bars = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const f = i / Math.max(1, count - 1);
    // Multi-band musical energy across the full spectrum so bars peak ~80-85% across the whole stage
    // instead of collapsing monotonically toward the right edge.
    const bass = Math.exp(-((f - 0.14) ** 2) / 0.032) * (0.56 + 0.42 * k);
    const lowMid = Math.exp(-((f - 0.42) ** 2) / 0.048) * (0.52 + 0.34 * Math.sin(t * 2.4 + f * 9.5) * 0.5 + 0.22 * snare);
    const highMid = Math.exp(-((f - 0.7) ** 2) / 0.045) * (0.5 + 0.34 * (0.5 + 0.5 * Math.cos(t * 3.1 - f * 12)));
    const shimmer = Math.exp(-((f - 0.9) ** 2) / 0.03) * (0.42 + 0.32 * (0.5 + 0.5 * Math.sin(t * 4.2 + f * 16)));
    const ripple = 0.14 * Math.sin(t * 3.6 + f * 19) * Math.cos(t * 1.9 + f * 7.5);
    const floorBody = 0.22 + 0.12 * Math.sin(t * 1.7 + f * 11);
    bars[i] = clamp((Math.max(bass, lowMid, highMid, shimmer) + floorBody * 0.35 + ripple) * lift, 0.08, 0.96);
  }
  return [bars, k * lift];
}

function bands(values, count) {
  const out = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const from = Math.floor((i * values.length) / count);
    const to = Math.min(Math.max(Math.floor(((i + 1) * values.length) / count), from + 1), values.length);
    for (let j = from; j < to; j++) out[i] = Math.max(out[i], values[j]);
  }
  return out;
}

const strong = (c, a) => [(c[0] / 255) * a, (c[1] / 255) * a, (c[2] / 255) * a, a];
const times = (c, k) => c.map((v) => v * k);
const lerp = (a, b, k) => a.map((v, i) => v + (b[i] - v) * clamp(k, 0, 1));
const css = (c) =>
  c[3] <= 0
    ? "rgba(0,0,0,0)"
    : `rgba(${c
        .slice(0, 3)
        .map((v) => Math.round(clamp(v / c[3], 0, 1) * 255))
        .join(",")},${c[3].toFixed(4)})`;

function makeInk(accent, accent2, light) {
  // Derive a rich harmonic third tone when accent and accent2 sit close in hue (e.g. Midnight blue+sky),
  // while letting naturally contrasted themes (Dusk, Ember, Sakura, Moss, Light) sweep between accent & accent2.
  const hueDist = Math.abs(accent[0] - accent2[0]) + Math.abs(accent[1] - accent2[1]) + Math.abs(accent[2] - accent2[2]);
  const accent3 =
    !light && hueDist < 120
      ? [clamp(Math.round(accent[0] * 1.65 + 32), 0, 255), clamp(Math.round(accent[1] * 0.64), 0, 255), clamp(Math.round(accent[2] * 1.04), 0, 255)]
      : accent2.map((v, i) => Math.round(accent[i] * 0.45 + v * 0.55));
  const hotCol = light
    ? accent.map((v, i) => Math.round(v * 0.55 + accent2[i] * 0.45))
    : accent2.map((v) => Math.round(v + (255 - v) * 0.58));
  return {
    light,
    accent,
    accent2,
    accent3,
    paint: (a) => strong(accent, a),
    second: (a) => strong(accent2, a),
    third: (a) => strong(accent3, a),
    hot: (a) => strong(hotCol, a),
  };
}

function wallShade(pen, beat, across = 0.5) {
  // Sweep smoothly across the theme's full palette horizontally (accent3 -> accent -> accent2)
  // and vertically (rich deep base -> bright accent -> electric accent2 -> luminous crest).
  const bright = (pen.light ? 0.9 : 0.96) + 0.16 * beat;
  const colLow = across < 0.5 ? lerp(pen.third(1), pen.paint(1), across * 2) : lerp(pen.paint(1), pen.second(1), (across - 0.5) * 2);
  const colHigh = across < 0.5 ? lerp(pen.paint(1), pen.second(1), across * 2) : lerp(pen.second(1), pen.hot(1), (across - 0.5) * 1.4);
  return (at) => {
    const up = clamp(at, 0, 1);
    const alpha = pen.light ? 0.48 + 0.48 * up : 0.54 + 0.46 * up;
    let base;
    if (up < 0.52) {
      base = times(lerp(colLow, colHigh, up / 0.52), alpha);
    } else {
      base = lerp(times(colHigh, 0.96), pen.hot(1), (up - 0.52) / 0.48);
    }
    const kickCol = pen.light ? pen.second(base[3]) : pen.hot(base[3]);
    return times(lerp(base, kickCol, 0.22 * beat * (0.4 + 0.6 * up)), bright);
  };
}

const layerShade = (pen, middle, top, useSecond = false) => (up) => {
  const lo = useSecond ? pen.second(0.08) : pen.third(0.08);
  const mid = useSecond ? pen.second(middle) : pen.paint(middle);
  return up < 0.5 ? lerp(lo, mid, up / 0.5) : lerp(mid, pen.hot(top), (up - 0.5) / 0.5);
};

function silk(values, t) {
  const across = BANDS * 2;
  return Float32Array.from({ length: across }, (_, a) => {
    const v = values[a < BANDS ? a : across - 1 - a];
    return Math.max(v * (1 + 0.18 * Math.sin(t / 0.9 + a * 0.55)) + 0.025 * Math.sin(t / 1.4 + a * 0.9), 0.05);
  });
}

function smooth(p) {
  const n = p.length;
  if (n < 3) return p.slice();
  const mid = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const out = [p[0]];
  for (let c = 1; c < n - 1; c++) {
    const from = c === 1 ? p[0] : mid(p[c - 1], p[c]);
    const to = mid(p[c], p[c + 1]);
    for (let s = 0; s < 5; s++) {
      const t = s / 5;
      const u = 1 - t;
      out.push([
        u * u * from[0] + 2 * u * t * p[c][0] + t * t * to[0],
        u * u * from[1] + 2 * u * t * p[c][1] + t * t * to[1],
      ]);
    }
  }
  out.push(p[n - 1]);
  return out;
}

class Scene {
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
  step(now, dt, look, { lift = 1, bpm = 120 } = {}) {
    const [bars, kick] = madeUpMusic(now, HEARD, lift, bpm);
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
    const per = Math.min(dt * 60, 4);
    const eased = (share) => 1 - (1 - share) ** per;
    this.beat += (kick - this.beat) * eased(0.35);
    this.fine = bands(bars, BANDS);
    this.caps = bands(this.tops, BANDS);
    for (let i = 0; i < BANDS; i++) this.slowly[i] += (this.fine[i] - this.slowly[i]) * eased(0.06);
    if (kick > 0.6 && !this.kicked) {
      this.kicked = true;
      if (look === "aurora") {
        for (let i = 0; i < 7; i++) {
          this.sparks.push({
            x: this.random(),
            y: 0.06 + this.random() * 0.22,
            rise: 0.14 + this.random() * 0.22,
            drift: this.random() - 0.5,
            at: now,
          });
        }
      }
    } else if (kick < 0.35) {
      this.kicked = false;
    }
    this.sparks = this.sparks.filter((s) => now - s.at < 1.6);
  }
}

function shadeGradient(ctx, y0, y1, shade) {
  const g = ctx.createLinearGradient(0, y0, 0, y1);
  for (let i = 0; i <= 8; i++) g.addColorStop(i / 8, css(shade(i / 8)));
  return g;
}

function readClock() {
  try {
    const saved = JSON.parse(sessionStorage.getItem(CLOCK_KEY) || "null");
    if (saved && typeof saved.now === "number" && Number.isFinite(saved.now)) {
      const elapsed = Math.min(8, Math.max(0, (Date.now() - (saved.at || 0)) / 1000));
      return { now: saved.now + elapsed, look: saved.look === "aurora" ? "aurora" : "stage" };
    }
    const bg = JSON.parse(sessionStorage.getItem(BG_KEY) || "null");
    if (bg && typeof bg.phase === "number" && Number.isFinite(bg.phase)) {
      return { now: bg.phase, look: "stage" };
    }
  } catch {}
  return { now: 1.4, look: "stage" };
}

function writeClock(now, look) {
  try {
    sessionStorage.setItem(CLOCK_KEY, JSON.stringify({ now, look, at: Date.now() }));
    const prev = JSON.parse(sessionStorage.getItem(BG_KEY) || "null");
    if (!prev) {
      sessionStorage.setItem(BG_KEY, JSON.stringify({ phase: now, mode: "calm", look: null }));
    }
  } catch {}
}

export function mountLiveVisualizer(host, { initialLook = "stage", onLookChange = null } = {}) {
  if (!host) return null;
  const canvas = document.createElement("canvas");
  canvas.className = "live-viz-canvas";
  canvas.setAttribute("aria-hidden", "true");
  host.prepend(canvas);
  let ctx = null;
  try {
    ctx = canvas.getContext("2d", { alpha: true });
  } catch {}
  if (!ctx) {
    canvas.remove();
    return null;
  }

  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const restored = readClock();
  let look = initialLook === "aurora" ? "aurora" : restored.look || "stage";
  let scene = new Scene();
  let pen = makeInk([96, 110, 245], [122, 162, 255], false);
  let themeKey = "";
  let now = restored.now || 1.4;
  let last = 0;
  let raf = 0;
  let seen = true;
  let frames = 0;
  let savedAt = 0;
  let playing = false;
  let bpm = 120;
  const spent = [];

  // Cached offscreen textures for Stage so each frame only blits (< 0.5 ms on throttled phones).
  let strip = null;
  let stripKey = "";
  let shine = null;
  let shineKey = "";
  let glowBuf = null;
  let glowKey = "";

  function readTheme() {
    const cs = getComputedStyle(document.documentElement);
    const a1 = cs.getPropertyValue("--accent").trim() || "#606ef5";
    const a2 = cs.getPropertyValue("--accent-2").trim() || a1;
    const light = cs.getPropertyValue("--viz-ink").trim() === "1";
    const k = `${a1}|${a2}|${light ? 1 : 0}`;
    if (k === themeKey) return;
    themeKey = k;
    pen = makeInk(parseHex(a1, [96, 110, 245]), parseHex(a2, [122, 162, 255]), light);
    stripKey = "";
    shineKey = "";
    glowKey = "";
  }

  function drawStage(w, h, dpr) {
    // Cached multi-tone luminous wash behind the LED wall (rebuilt only on size/theme change).
    const gKey = `${themeKey}|${w}|${h}`;
    if (gKey !== glowKey) {
      glowKey = gKey;
      glowBuf ||= document.createElement("canvas");
      glowBuf.width = Math.max(1, Math.min(256, Math.round(w / 4)));
      glowBuf.height = Math.max(1, Math.min(160, Math.round(h / 4)));
      const gctx = glowBuf.getContext("2d");
      const gw = glowBuf.width;
      const gh = glowBuf.height;
      gctx.clearRect(0, 0, gw, gh);
      const leftGlow = gctx.createRadialGradient(gw * 0.28, gh * 0.78, 0, gw * 0.28, gh * 0.78, gw * 0.52);
      leftGlow.addColorStop(0, css(pen.third(pen.light ? 0.16 : 0.34)));
      leftGlow.addColorStop(0.55, css(pen.paint(pen.light ? 0.09 : 0.18)));
      leftGlow.addColorStop(1, "rgba(0,0,0,0)");
      gctx.fillStyle = leftGlow;
      gctx.fillRect(0, 0, gw, gh);
      const rightGlow = gctx.createRadialGradient(gw * 0.72, gh * 0.74, 0, gw * 0.72, gh * 0.74, gw * 0.56);
      rightGlow.addColorStop(0, css(pen.second(pen.light ? 0.18 : 0.38)));
      rightGlow.addColorStop(0.55, css(pen.paint(pen.light ? 0.08 : 0.16)));
      rightGlow.addColorStop(1, "rgba(0,0,0,0)");
      gctx.fillStyle = rightGlow;
      gctx.fillRect(0, 0, gw, gh);
    }
    ctx.globalAlpha = 0.88 + 0.2 * scene.beat;
    ctx.drawImage(glowBuf, 0, 0, glowBuf.width, glowBuf.height, 0, 0, w, h);
    ctx.globalAlpha = 1;

    // 20 crisp columns on phones (>= 12-16 columns), 56 panoramic columns on wide desktop stages.
    const all = w < 440 ? 20 : w < 760 ? 32 : 56;
    const gap = w < 440 ? 3 : 4;
    const padX = w < 440 ? 8 : 14;
    const usableW = Math.max(40, w - padX * 2);
    const width = Math.max(3, (usableW - gap * (all - 1)) / all);
    const floor = Math.round(h * 0.88);
    const wall = Math.max(48, h * 0.84);
    const sKey = `${themeKey}|${all}|${Math.ceil(wall * dpr)}`;
    if (sKey !== stripKey) {
      stripKey = sKey;
      strip ||= document.createElement("canvas");
      const tall = Math.ceil(wall * dpr);
      strip.width = all;
      strip.height = tall;
      const s = strip.getContext("2d");
      s.setTransform(1, 0, 0, dpr, 0, 0);
      s.clearRect(0, 0, all, wall + 1);
      for (let col = 0; col < all; col++) {
        const across = all > 1 ? col / (all - 1) : 0.5;
        const shade = wallShade(pen, 0.6, across);
        for (let k = 0; k * ROW < wall; k++) {
          const foot = wall - k * ROW;
          const g = s.createLinearGradient(0, foot - ROW + LINE, 0, foot);
          g.addColorStop(0, css(shade((k * ROW + ROW - LINE) / wall)));
          g.addColorStop(1, css(shade((k * ROW) / wall)));
          s.fillStyle = g;
          s.fillRect(col, foot - ROW + LINE, 1, ROW - LINE);
        }
      }
    }
    const shKey = `${themeKey}|${all}`;
    if (shKey !== shineKey) {
      shineKey = shKey;
      shine ||= document.createElement("canvas");
      shine.width = all;
      shine.height = 48;
      const m = shine.getContext("2d");
      m.clearRect(0, 0, all, 48);
      for (let col = 0; col < all; col++) {
        const across = all > 1 ? col / (all - 1) : 0.5;
        const colBase = across < 0.5 ? lerp(pen.third(1), pen.paint(1), across * 2) : lerp(pen.paint(1), pen.second(1), (across - 0.5) * 2);
        const alpha = pen.light ? 0.28 : 0.42;
        m.fillStyle = shadeGradient(m, 48, 0, (up) => lerp([0, 0, 0, 0], times(colBase, alpha), up));
        m.fillRect(col, 0, 1, 48);
      }
    }

    const tall = strip.height;
    const room = h - floor;
    ctx.fillStyle = css(pen.hot(0.98));
    for (let n = 0; n < all; n++) {
      // Spread bands evenly across the full stage width (no dead right edge).
      const pos = (n / Math.max(1, all - 1)) * (BANDS - 1);
      const lo = Math.floor(pos);
      const hi = Math.min(BANDS - 1, lo + 1);
      const frac = pos - lo;
      const val = scene.fine[lo] * (1 - frac) + scene.fine[hi] * frac;
      const capVal = scene.caps[lo] * (1 - frac) + scene.caps[hi] * frac;
      const x = padX + n * (width + gap);
      const lit = Math.min(Math.max(val * wall, 6), wall);
      ctx.drawImage(strip, n, tall - lit * dpr, 1, lit * dpr, x, floor - lit, width, lit);
      const capY = Math.max(6, floor - Math.min(capVal * wall, wall) - 4);
      ctx.fillRect(x, capY, width, 2.5);
      const mirror = Math.max(Math.min(val * room * 1.9, room - 1), 0);
      if (mirror > 0) ctx.drawImage(shine, n, 0, 1, 48, x, floor + 1, width, mirror);
    }
  }

  function drawAurora(w, h) {
    const trace = (edge) => {
      ctx.beginPath();
      for (const [x, y] of edge) ctx.lineTo(x, y);
    };
    // Twin luminous horizon glows spanning accent + accent2
    const g1 = ctx.createRadialGradient(w * 0.3, h * 0.8, 0, w * 0.3, h * 0.8, w * 0.56);
    g1.addColorStop(0, css(pen.third(pen.light ? 0.16 : 0.32)));
    g1.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = g1;
    ctx.fillRect(0, 0, w, h);
    const g2 = ctx.createRadialGradient(w * 0.72, h * 0.76, 0, w * 0.72, h * 0.76, w * 0.58);
    g2.addColorStop(0, css(pen.second(pen.light ? 0.18 : 0.34)));
    g2.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = g2;
    ctx.fillRect(0, 0, w, h);

    let front = [];
    for (const [values, room, middle, top, useSecond] of [
      [scene.slowly, h * 0.8, pen.light ? 0.24 : 0.28, pen.light ? 0.4 : 0.42, false],
      [scene.fine, h * 0.68, pen.light ? 0.36 : 0.42, pen.light ? 0.64 : 0.74, true],
    ]) {
      front = smooth(Array.from(silk(values, now), (v, a) => [(a / (BANDS * 2 - 1)) * w, h - v * room]));
      trace(front);
      ctx.lineTo(w, h);
      ctx.lineTo(0, h);
      ctx.closePath();
      ctx.fillStyle = shadeGradient(ctx, h, h - room, layerShade(pen, middle, top, useSecond));
      ctx.fill();
    }
    const spread = 3 + 6 * scene.beat;
    ctx.lineJoin = "round";
    for (const [wide, c] of [
      [1.5 + spread * 2.2, times(pen.second(0.95), 0.18)],
      [1.5 + spread, times(pen.paint(0.95), 0.32)],
      [2, pen.hot(0.96)],
    ]) {
      trace(front);
      ctx.lineWidth = wide;
      ctx.strokeStyle = css(c);
      ctx.stroke();
    }
    for (const s of scene.sparks) {
      const life = (now - s.at) / 1.6;
      ctx.fillStyle = css(times(pen.hot(1), (1 - life) * 0.95));
      ctx.beginPath();
      ctx.arc((s.x + s.drift * 0.06 * life) * w, h - (s.y + s.rise * life * (2 - life)) * h, Math.max(0.6, 2 - life), 0, Math.PI * 2);
      ctx.fill();
    }
  }

  function draw() {
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (!w || !h) return;
    const dpr = w < 600 ? 1 : Math.min(window.devicePixelRatio || 1, 2);
    const pw = Math.round(w * dpr);
    const ph = Math.round(h * dpr);
    if (canvas.width !== pw || canvas.height !== ph) {
      canvas.width = pw;
      canvas.height = ph;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.globalAlpha = 1;
    if (look === "stage") drawStage(w, h, dpr);
    else drawAurora(w, h);
    ctx.globalAlpha = 1;
    frames++;
  }

  function warmHold() {
    scene = new Scene();
    const startT = Math.max(0, now - 1.4);
    for (let t = startT; t <= now; t += 1 / 60) {
      scene.step(t, 1 / 60, look, { lift: playing ? 1 : 0.92, bpm });
    }
    draw();
  }

  function tick(at) {
    raf = 0;
    if (!seen || document.hidden || still.matches || !canvas.isConnected) return;
    const t0 = performance.now();
    const dt = last ? Math.min((at - last) / 1000, 0.1) : 1 / 60;
    last = at;
    now += dt;
    scene.step(now, dt, look, { lift: playing ? 1.05 : 0.9, bpm });
    draw();
    spent.push(performance.now() - t0);
    if (spent.length > 300) spent.shift();
    if (at - savedAt > 1200) {
      savedAt = at;
      writeClock(now, look);
    }
    raf = requestAnimationFrame(tick);
  }

  const play = () => {
    if (raf || !seen || document.hidden || still.matches || !canvas.isConnected) return;
    last = 0;
    raf = requestAnimationFrame(tick);
  };
  const pause = () => {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
  };

  readTheme();
  warmHold();

  const io = new IntersectionObserver((list) => {
    seen = list[list.length - 1].isIntersecting;
    if (seen) play();
    else pause();
  });
  io.observe(host);

  const ro = new ResizeObserver(() => {
    if (!raf) draw();
  });
  ro.observe(canvas);

  const mo = new MutationObserver(() => {
    readTheme();
    if (!raf) draw();
  });
  mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

  const onVis = () => (document.hidden ? pause() : play());
  const onMotion = () => {
    pause();
    if (still.matches) warmHold();
    else play();
  };
  const onHide = () => writeClock(now, look);
  document.addEventListener("visibilitychange", onVis);
  still.addEventListener("change", onMotion);
  window.addEventListener("pagehide", onHide);

  if (!still.matches) play();

  const api = {
    canvas,
    setLook(next) {
      const target = next === "aurora" ? "aurora" : "stage";
      if (target === look) return;
      look = target;
      scene.sparks = [];
      writeClock(now, look);
      onLookChange?.(look);
      if (still.matches) warmHold();
      else if (!raf) draw();
    },
    getLook: () => look,
    setMusic({ playing: p = false, bpm: b = 120 } = {}) {
      playing = Boolean(p);
      if (Number.isFinite(b) && b > 50 && b < 220) bpm = b;
    },
    stats() {
      const s = [...spent].sort((a, b) => a - b);
      const at = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))] ?? 0;
      return {
        look,
        frames,
        now,
        seen,
        running: raf !== 0,
        reduced: still.matches,
        samples: s.length,
        medianMs: at(0.5),
        p95Ms: at(0.95),
        maxMs: s[s.length - 1] ?? 0,
      };
    },
    destroy() {
      pause();
      writeClock(now, look);
      io.disconnect();
      ro.disconnect();
      mo.disconnect();
      document.removeEventListener("visibilitychange", onVis);
      still.removeEventListener("change", onMotion);
      window.removeEventListener("pagehide", onHide);
      canvas.remove();
    },
  };
  window.__liveViz = api;
  return api;
}
