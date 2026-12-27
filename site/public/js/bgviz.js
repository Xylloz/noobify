// Soft light ribbons (an aurora) inside one box of the page, and nowhere else: the stage tile of a live room. The caller names the box (its host); the canvas is made once, fills that box, takes no
// clicks, takes its colours from the theme's --viz-* tokens, and has one look:
//   playing    follows the music's clock (its beat), around the video and the lyrics
// Pages are separate documents, so where it was (its phase, look and brightness) is saved for the session and the
// next page takes it up from there instead of starting over. While its box is scrolled out of view, gone from the
// page, or the tab is hidden, it asks for no frames at all. With reduced motion it rests at one still frame. It costs
// about a millisecond a frame (it draws at half size, scaled up).

const KEY = "noobify-bg";
const LOOKS = {
  //            brightness  swell  mirrored  horizon (share of the height)  speed
  playing: { op: 0.78, amp: 0.28, mirror: 0.35, y: 0.68, speed: 1.2 },
  calm: { op: 0.64, amp: 0.22, mirror: 0.78, y: 0.74, speed: 0.6 },
  strangers: { op: 0.88, amp: 0.34, mirror: 0.82, y: 0.56, speed: 0.62 },
};
const RIBBONS = 5;

let single = null;

function readSaved() {
  try {
    const v = JSON.parse(sessionStorage.getItem(KEY) || "null");
    if (v && typeof v.phase === "number" && LOOKS[v.mode]) return v;
  } catch {}
  return null;
}

function parseHex(c) {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(c);
  return m ? [parseInt(m[1], 16), parseInt(m[2], 16), parseInt(m[3], 16)] : [96, 110, 245];
}

export function startBackground(mode, { host } = {}) {
  if (!LOOKS[mode] || !host) return single; // never without a box of its own
  if (single) {
    single.moveTo(host);
    single.setMode(mode);
    return single;
  }
  const saved = readSaved();
  const canvas = document.createElement("canvas");
  canvas.className = "bg-aurora";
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
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  let reduced = motion.matches;
  let seen = false; // is any of the box on the screen? (the observer says)
  let savedAt = 0;

  const look = { ...LOOKS[saved?.mode || mode] };
  if (saved?.look) Object.assign(look, saved.look);
  let want = LOOKS[mode];
  let phase = saved?.phase || 0;
  let energy = 0.2;
  let flow = 0.3; // how fast time runs: eases down to a crawl while the music is paused
  let playing = false;
  let bpm = 110;
  let beatAt = 0;
  let last = 0;
  let raf = 0;
  let W = 0;
  let H = 0;
  let cssW = 1280;
  let cssH = 720;
  let step = 4;
  let colors = ["#606ef5", "#7aa2ff", "#6d88fa"];
  let rgb = colors.map(parseHex);
  let ribbonGrads = null;
  let gradKey = "";
  const times = [];
  const stats = { frames: 0, hidden: false, mode, drawing: false };

  let lightTheme = false;
  function readColors() {
    const cs = getComputedStyle(document.documentElement);
    lightTheme = cs.getPropertyValue("--viz-ink").trim() === "1";
    const c = ["--viz-1", "--viz-2", "--viz-3"].map((n) => cs.getPropertyValue(n).trim());
    if (c.every(Boolean)) {
      colors = c;
      rgb = c.map(parseHex);
      ribbonGrads = null;
    }
  }
  function resize() {
    const cw = canvas.clientWidth;
    const ch = canvas.clientHeight;
    if (cw > 0) cssW = cw;
    if (ch > 0) cssH = ch;
    const div = cw < 600 ? 3 : 2;
    const w = Math.max(2, Math.min(640, Math.floor(cw / div)));
    const h = Math.max(2, Math.min(400, Math.floor(ch / div)));
    if (w === W && h === H) return;
    W = canvas.width = w;
    H = canvas.height = h;
    step = w < 260 ? 4 : 5;
    ribbonGrads = null;
  }

  function ensureGrads() {
    const key = `${W}|${colors.join(",")}|${stats.mode}`;
    if (ribbonGrads && gradKey === key) return ribbonGrads;
    gradKey = key;
    ribbonGrads = [];
    for (let i = 0; i < RIBBONS; i++) {
      // Blend smoothly across the theme's full palette (--viz-1, --viz-2, --viz-3).
      const a = rgb[i % 3];
      const b = rgb[(i + 1) % 3];
      const alpha = stats.mode === "strangers" ? 0.66 : 0.58;
      const grad = ctx.createLinearGradient(0, 0, W, 0);
      grad.addColorStop(0, `rgba(${a[0]},${a[1]},${a[2]},0)`);
      grad.addColorStop(0.22, `rgba(${a[0]},${a[1]},${a[2]},${alpha})`);
      grad.addColorStop(0.78, `rgba(${b[0]},${b[1]},${b[2]},${alpha})`);
      grad.addColorStop(1, `rgba(${b[0]},${b[1]},${b[2]},0)`);
      ribbonGrads.push(grad);
    }
    return ribbonGrads;
  }

  // Scale spatial wavelength smoothly with CSS width so narrow viewports show 1-2 gentle crests, never zigzags or V-spikes.
  function cycles() {
    return 0.3 + 0.7 * Math.min(1, cssW / 1150);
  }
  function ribbonY(i, x01, t, k) {
    const f = cycles();
    // Smooth continuous asymmetric harmonics (no x=0.5 mirror cusp/seam); edges taper softly to 0.
    const a = Math.sin(x01 * f * (2.0 + i * 0.38) * Math.PI + t * (0.46 + i * 0.11) + i * 1.65);
    const b = Math.sin(x01 * f * (3.4 - i * 0.24) * Math.PI - t * (0.29 + i * 0.08) + i * 0.75);
    const edge = Math.pow(Math.sin(Math.PI * x01), 0.9);
    const sym = look.mirror * edge + (1 - look.mirror) * (0.55 + 0.45 * Math.sin(x01 * 2 + t * 0.2));
    const wave = a * 0.68 + b * 0.32;
    const isShortStrangers = stats.mode === "strangers" && cssH <= 620;
    const baseY = isShortStrangers ? 0.88 : stats.mode === "strangers" && cssW < 600 ? 0.68 : look.y;
    // Cap vertical wave excursion relative to width so portrait rooms (390x844, 768x1024) stay silky rather than V-shaped.
    const spanH = Math.min(H, W * 0.84);
    const spread = stats.mode === "strangers" ? 0.068 : 0.048;
    return baseY * H + (i - (RIBBONS - 1) / 2) * spanH * spread - wave * look.amp * spanH * (0.64 + energy * 0.85) * sym * (0.76 + 0.14 * k);
  }

  function frame(now) {
    raf = 0;
    if (document.hidden || !seen) return; // start() takes it up again
    if (now - savedAt > 1500) {
      savedAt = now;
      save();
    }
    const t0 = performance.now();
    const dt = Math.min(0.1, last ? (now - last) / 1000 : 0.016);
    last = now;
    // ease the look toward the one wanted
    const ease = 1 - Math.exp(-dt * 2.2);
    for (const k of ["op", "amp", "mirror", "y", "speed"]) look[k] += (want[k] - look[k]) * ease;
    flow += ((playing ? 1 : 0.28) - flow) * (1 - Math.exp(-dt * 1.6));
    phase += dt * look.speed * flow;
    // the beat: a pulse on the music's clock while it plays, a slow breath when it is paused
    let target = 0.18 + 0.1 * Math.sin(phase * 0.7);
    if (playing) {
      const beat = (now / 1000 - beatAt) * (bpm / 60);
      const pulse = Math.pow(Math.max(0, Math.cos(beat * Math.PI * 2)), 6);
      target = 0.45 + 0.4 * pulse;
    }
    energy += (target - energy) * (1 - Math.exp(-dt * (playing ? 7 : 1.5)));
    draw();
    stats.frames++;
    times.push(performance.now() - t0);
    if (times.length > 300) times.shift();
    raf = requestAnimationFrame(frame);
  }

  function draw() {
    if (W <= 0 || H <= 0) return;
    ctx.clearRect(0, 0, W, H);
    // words stay readable over it: gentle on light themes and narrow screens while still clearly visible
    const isStrangers = stats.mode === "strangers";
    const isCalm = isStrangers || stats.mode === "calm";
    const isShortStrangers = isStrangers && cssH <= 620;
    const calm = (isShortStrangers ? 0.5 : cssW < 500 ? 0.86 : 1) * (lightTheme ? (isCalm ? 0.48 : 0.72) : 1);
    canvas.style.opacity = String(Math.max(0, Math.min(1, look.op * calm)));
    ctx.globalCompositeOperation = lightTheme || isCalm ? "source-over" : "lighter";
    // Twin luminous blooms spanning the page width so Strangers feels immediately alive across wide screens
    const c0 = rgb[0];
    const c1 = rgb[1] || rgb[0];
    const baseY = isShortStrangers ? 0.88 : isStrangers && cssW < 600 ? 0.68 : look.y;
    const gA = ctx.createRadialGradient(W * 0.32, H * baseY, 0, W * 0.32, H * baseY, W * (isStrangers ? 0.52 : 0.44));
    gA.addColorStop(0, `rgba(${c0[0]},${c0[1]},${c0[2]},${((isStrangers ? 0.34 : 0.26) + 0.18 * energy).toFixed(3)})`);
    gA.addColorStop(1, `rgba(${c0[0]},${c0[1]},${c0[2]},0)`);
    ctx.fillStyle = gA;
    ctx.fillRect(0, 0, W, H);
    if (isStrangers) {
      const gB = ctx.createRadialGradient(W * 0.68, H * Math.max(0.35, baseY - 0.04), 0, W * 0.68, H * Math.max(0.35, baseY - 0.04), W * 0.5);
      gB.addColorStop(0, `rgba(${c1[0]},${c1[1]},${c1[2]},${(0.3 + 0.16 * energy).toFixed(3)})`);
      gB.addColorStop(1, `rgba(${c1[0]},${c1[1]},${c1[2]},0)`);
      ctx.fillStyle = gB;
      ctx.fillRect(0, 0, W, H);
    }
    const grads = ensureGrads();
    const spanH = Math.min(H, W * 0.84);
    const thick = spanH * ((isStrangers ? 0.072 : 0.056) + 0.028 * energy);
    for (let i = 0; i < RIBBONS; i++) {
      ctx.fillStyle = grads[i];
      ctx.beginPath();
      for (let x = 0; x <= W + step; x += step) ctx.lineTo(x, ribbonY(i, Math.min(1, x / W), phase, i % 2) - thick);
      for (let x = W; x >= -step; x -= step) ctx.lineTo(x, ribbonY(i, Math.max(0, x / W), phase, i % 2) + thick);
      ctx.closePath();
      ctx.fill();
      // Luminous crest lines on the front ribbons so it carries the app Aurora's signature silk highlight
      if (i >= RIBBONS - 2) {
        const hi = i === RIBBONS - 1 ? rgb[1] || rgb[0] : rgb[0];
        ctx.strokeStyle = `rgba(${hi[0]},${hi[1]},${hi[2]},${lightTheme ? 0.34 : i === RIBBONS - 1 ? 0.64 : 0.42})`;
        ctx.lineWidth = i === RIBBONS - 1 ? 1.5 : 1;
        ctx.beginPath();
        for (let x = 0; x <= W + step; x += step) {
          const y = ribbonY(i, Math.min(1, x / W), phase, i % 2) - thick * 0.62;
          if (x === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();
      }
    }
    ctx.globalCompositeOperation = "source-over";
  }

  function start() {
    if (reduced) {
      // one still frame, redrawn when the size or the theme changes
      look.op = want.op;
      look.mirror = want.mirror;
      look.y = want.y;
      look.amp = want.amp;
      draw();
      return;
    }
    if (!raf && seen && !document.hidden) {
      last = 0;
      stats.hidden = false;
      raf = requestAnimationFrame(frame);
    }
  }
  function stop() {
    if (!raf) return;
    cancelAnimationFrame(raf);
    raf = 0;
    save();
  }
  function save() {
    try {
      sessionStorage.setItem(KEY, JSON.stringify({ phase, mode: stats.mode, look }));
    } catch {}
  }

  readColors();
  resize();
  new ResizeObserver(() => {
    resize();
    if (!raf) draw(); // a canvas is blank after a new size
  }).observe(canvas);
  new IntersectionObserver((list) => {
    seen = list[list.length - 1].isIntersecting;
    if (seen) start();
    else stop();
  }).observe(canvas);
  motion.addEventListener("change", () => {
    reduced = motion.matches;
    stop();
    start();
  });
  new MutationObserver(() => {
    readColors();
    if (!raf) draw();
  }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  document.addEventListener("visibilitychange", () => {
    stats.hidden = document.hidden;
    if (document.hidden) {
      stop();
    } else {
      start();
    }
  });
  addEventListener("pagehide", save);
  start();

  single = {
    // another room on the same page: the same canvas goes to its stage
    moveTo(next) {
      if (canvas.parentNode !== next) {
        next.prepend(canvas);
        resize();
        if (!raf) draw();
      }
    },
    setMode(m) {
      if (!LOOKS[m]) return;
      want = LOOKS[m];
      stats.mode = m;
      if (reduced) {
        start();
      }
    },
    // what plays now: the beat is kept on the playback clock (bpm, and a moment that was on the beat)
    setPlaying(on, { bpm: b, beatAtSec } = {}) {
      playing = Boolean(on);
      if (Number.isFinite(b) && b > 40 && b < 220) bpm = b;
      if (Number.isFinite(beatAtSec)) beatAt = beatAtSec;
      else if (on) beatAt = performance.now() / 1000;
    },
    stats() {
      const s = [...times].sort((a, b) => a - b);
      const q = (p) => (s.length ? s[Math.min(s.length - 1, Math.floor(p * s.length))] : 0);
      return { phase, energy, frames: stats.frames, hidden: stats.hidden, seen, running: raf !== 0, mode: stats.mode, median: q(0.5), p95: q(0.95), samples: s.length, reduced, canvas };
    },
  };
  window.__noobifyBg = single;
  return single;
}
