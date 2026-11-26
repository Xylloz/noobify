// The visualiser demo: the app's three looks (src/scenes.rs's Stage and Aurora, and
// views.rs's Classic bars) drawn as the app draws them, moved by a made-up beat
// rather than a song, so the page plays no sound. Coloured from the page's accents,
// as the app colours them from the theme's when no song's colours are in play.
import { frames, h, restyled, still, tone } from "../demos.js";

const N = 64; // bands, bass to treble
const BANDS = 32; // each side of a mirrored scene
const LOOKS = ["Stage", "Aurora", "Classic"];

// The made-up song, 112 a minute: a kick on every beat, a snare on two and four, a
// hat between, over a spectrum that drifts as music does.
function signal(t, out) {
  const beat = t / (60 / 112);
  const p = beat % 1;
  const kick = Math.exp(-p * 6);
  const snare = Math.floor(beat) % 2 ? Math.exp(-p * 9) : 0;
  const hat = Math.exp(-((p + 0.5) % 1) * 16);
  const swell = 0.78 + 0.22 * Math.sin(t * 0.21);
  for (let i = 0; i < N; i++) {
    const x = i / (N - 1);
    const wob = 0.5 + 0.5 * Math.sin(t * (1.3 + i * 0.07) + i * 1.7) * Math.sin(t * 0.7 + i * 0.31);
    const v =
      (0.6 * Math.exp(-x * 2.4) + 0.13) * (0.55 + 0.45 * wob) * swell +
      0.5 * kick * Math.exp(-x * 9) +
      0.3 * snare * Math.exp(-((x - 0.35) ** 2) / 0.03) +
      0.24 * hat * Math.exp(-((x - 0.78) ** 2) / 0.02);
    out[i] = Math.min(1, v);
  }
  return kick;
}

const mix = (a, b, k) => a.map((v, i) => v + (b[i] - v) * Math.max(0, Math.min(1, k)));
const rgba = (c, a = 1) => `rgba(${c[0] | 0},${c[1] | 0},${c[2] | 0},${Math.max(0, Math.min(1, a)).toFixed(3)})`;
// `values` shared out into `count` bands, each the loudest of what it covers.
function bands(values, count) {
  const out = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const from = Math.floor((i * values.length) / count);
    const to = Math.max(from + 1, Math.floor(((i + 1) * values.length) / count));
    for (let j = from; j < to; j++) out[i] = Math.max(out[i], values[j]);
  }
  return out;
}
function resample(values, count) {
  const out = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const at = (i / Math.max(1, count - 1)) * (values.length - 1);
    const j = Math.floor(at);
    out[i] = values[j] + (values[Math.min(values.length - 1, j + 1)] - values[j]) * (at - j);
  }
  return out;
}

export function mount(el) {
  const canvas = h("canvas.nd-viz-canvas", { "aria-hidden": "true" });
  const label = h("p.nd-viz-label", { "aria-live": "polite" });
  const toggle = h("button.nd-viz-play", { type: "button" });
  const tabs = LOOKS.map((name, i) => h("button.nd-viz-tab", { type: "button", "aria-pressed": String(i === 0), on: { click: () => pick(i) } }, name));
  el.replaceChildren(
    h(
      "div.nd-viz",
      { role: "group", "aria-label": "Visualiser demo" },
      h("div.nd-viz-bar", null, h("div.nd-viz-tabs", { role: "group", "aria-label": "Visualiser look" }, tabs), toggle),
      h("div.nd-viz-stage", null, canvas),
      label,
    ),
  );
  const g = canvas.getContext("2d");
  const root = el.firstElementChild;

  let look = 0;
  let t = 7.3; // a moment with a kick in it, for the still frame
  let w = 0;
  let ht = 0;
  const level = new Float32Array(N);
  const peak = new Float32Array(N);
  const hold = new Float32Array(N);
  const raw = new Float32Array(N);
  const slowly = new Float32Array(BANDS);
  let beat = 0;
  let kicked = false;
  let sparks = [];
  let seed = 9;

  // The page's colours, and the ones being drawn, which follow them over a moment.
  let want = null;
  let ink = null;
  const read = () => {
    const bg = tone(root, "--nd-bg", "#000");
    const light = bg[0] * 0.3 + bg[1] * 0.59 + bg[2] * 0.11 > 140;
    const text = tone(root, "--nd-text", "#fff");
    want = { a: tone(root, "--nd-accent", "#ff8a40"), b: tone(root, "--nd-accent-2", "#ffca7a"), glint: light ? mix(text, tone(root, "--nd-dim", "#888"), 0.75) : [255, 255, 255] };
    if (!ink || !loop.running) ink = want;
    if (!loop.running) draw();
  };

  // Played by the person (or by the page, unless they'd rather nothing moved).
  let wanted = !still.matches;
  let visible = false;
  const say = () => {
    toggle.textContent = loop.running ? "Pause" : "Play";
    toggle.setAttribute("aria-label", (loop.running ? "Pause" : "Play") + " the visualiser");
    label.textContent = `${LOOKS[look]}, moving to a made-up beat. In noobify it moves to the song.`;
  };
  function pick(i) {
    look = i;
    tabs.forEach((b, k) => b.setAttribute("aria-pressed", String(k === i)));
    sparks = [];
    say();
    if (!loop.running) draw();
  }
  toggle.addEventListener("click", () => {
    wanted = !loop.running;
    wanted ? loop.start() : loop.stop();
    if (!wanted && ink !== want) {
      ink = want;
      draw();
    }
    say();
  });

  function step(dt) {
    t += dt;
    const per = Math.max(1, Math.min(4, dt * 60));
    const eased = (share) => 1 - (1 - share) ** per;
    const kick = signal(t, raw);
    for (let i = 0; i < N; i++) {
      level[i] += (raw[i] - level[i]) * eased(raw[i] > level[i] ? 0.55 : 0.14);
      if (level[i] >= peak[i]) {
        peak[i] = level[i];
        hold[i] = 0.35;
      } else if ((hold[i] -= dt) < 0) peak[i] = Math.max(level[i], peak[i] - 0.7 * dt);
    }
    beat += (kick - beat) * eased(0.35);
    const fine = bands(level.subarray(0, (N * 4) / 5), BANDS);
    for (let i = 0; i < BANDS; i++) slowly[i] += (fine[i] - slowly[i]) * eased(0.06);
    if (kick > 0.6 && !kicked) {
      kicked = true;
      if (look === 1) throwSparks();
    } else if (kick < 0.35) kicked = false;
    sparks = sparks.filter((s) => t - s.at < 1.6);
    if (ink !== want) {
      const k = eased(0.12);
      ink = { a: mix(ink.a, want.a, k), b: mix(ink.b, want.b, k), glint: mix(ink.glint, want.glint, k) };
    }
  }

  function throwSparks() {
    const next = () => {
      seed ^= seed << 13;
      seed ^= seed >>> 7;
      seed ^= seed << 17;
      return ((seed >>> 0) % 10000) / 10000;
    };
    for (let i = 0; i < 7; i++) sparks.push({ x: next(), y: 0.05 + next() * 0.2, rise: 0.12 + next() * 0.22, drift: next() - 0.5, at: t });
  }

  const paint = (a) => rgba(ink.a, a);
  const hot = (a) => rgba(mix(ink.a, ink.glint, 0.55), a);

  // A wall of light in rows like a club's LED screen, on a floor that shines a little
  // of it back; it flares on each kick.
  function stage() {
    const fine = bands(level.subarray(0, (N * 4) / 5), BANDS);
    const caps = bands(peak.subarray(0, (N * 4) / 5), BANDS);
    const all = BANDS * 2;
    const gap = 2;
    const width = (w - gap * (all - 1)) / all;
    const floor = Math.round(ht * 0.88);
    const wall = ht * 0.84;
    const band = (n) => (n < BANDS ? BANDS - 1 - n : n - BANDS);
    const bright = 0.72 + 0.28 * beat;
    const hotC = mix(ink.a, ink.glint, 0.55);
    // Up the wall the light runs from the accent into white-hot; a kick lights it from the floor.
    const shade = (up) => {
      const [c, a] = up < 0.45 ? [ink.a, 0.3 + (0.45 * up) / 0.45] : [mix(ink.a, hotC, (up - 0.45) / 0.55), 0.75 + 0.2 * ((up - 0.45) / 0.55)];
      // (Towards the glint, which is white by night and ink by day, as in the app's hot parts.)
      return rgba(mix(c, ink.glint, 0.22 * beat * (1 - up)), a * bright);
    };
    const wallFill = g.createLinearGradient(0, floor, 0, floor - wall);
    for (const up of [0, 0.225, 0.45, 0.725, 1]) wallFill.addColorStop(up, shade(up));
    const cells = new Path2D();
    const tops = new Path2D();
    const mirror = new Path2D();
    for (let n = 0; n < all; n++) {
      const x = n * (width + gap);
      const v = fine[band(n)];
      const lit = Math.max(2, v * wall);
      for (let y = floor; y > floor - lit; y -= 7) {
        const top = Math.max(y - 5, floor - lit);
        cells.rect(x, top, width, y - top);
      }
      tops.rect(x, floor - caps[band(n)] * wall - 4, width, 2);
      const m = Math.max(0, Math.min(v * (ht - floor) * 1.6, ht - floor - 1));
      mirror.rect(x, floor + 1, width, m);
    }
    g.fillStyle = wallFill;
    g.fill(cells);
    g.fillStyle = hot(0.95);
    g.fill(tops);
    const shine = g.createLinearGradient(0, floor, 0, ht);
    shine.addColorStop(0, paint(0.3));
    shine.addColorStop(1, paint(0));
    g.fillStyle = shine;
    g.fill(mirror);
  }

  // Light rising like an aurora: the song's shape behind, the moment's in front with
  // a glowing edge, never quite still, and sparks thrown up by the kicks.
  function aurora() {
    const fine = bands(level.subarray(0, (N * 4) / 5), BANDS);
    const across = BANDS * 2;
    const wave = (values, room) => {
      const pts = [];
      for (let a = 0; a < across; a++) {
        let v = values[a < BANDS ? a : across - 1 - a];
        v = Math.max(0.04, v * (1 + 0.18 * Math.sin(t / 0.9 + a * 0.55)) + 0.025 * Math.sin(t / 1.4 + a * 0.9));
        pts.push([(a / (across - 1)) * w, Math.max(8, ht - v * room)]);
      }
      return pts;
    };
    // A smooth line through the points: each corner a curve between the midpoints.
    const curve = (path, pts) => {
      path.lineTo(pts[0][0], pts[0][1]);
      for (let c = 1; c < pts.length - 1; c++) {
        path.quadraticCurveTo(pts[c][0], pts[c][1], (pts[c][0] + pts[c + 1][0]) / 2, (pts[c][1] + pts[c + 1][1]) / 2);
      }
      path.lineTo(pts[pts.length - 1][0], pts[pts.length - 1][1]);
    };
    let edge;
    for (const [values, room, middle, top] of [
      // Rooms past the stage's height: the music's level rarely nears its top, and
      // a loud kick reaching the ceiling is held there.
      [slowly, ht * 1.3, 0.14, 0.22],
      [fine, ht * 1.08, 0.24, 0.5],
    ]) {
      const pts = wave(values, room);
      const fill = new Path2D();
      fill.moveTo(0, ht);
      curve(fill, pts);
      fill.lineTo(w, ht);
      fill.closePath();
      const shade = g.createLinearGradient(0, ht, 0, ht - room);
      shade.addColorStop(0, paint(0.04));
      shade.addColorStop(0.5, paint(middle));
      shade.addColorStop(1, hot(top));
      g.fillStyle = shade;
      g.fill(fill);
      edge = pts;
    }
    const line = new Path2D();
    line.moveTo(edge[0][0], edge[0][1]);
    curve(line, edge);
    g.lineJoin = g.lineCap = "round";
    const spread = 3 + 6 * beat;
    for (const [lw, a] of [
      [1.5 + spread * 2, 0.12],
      [1.5 + spread, 0.22],
    ]) {
      g.lineWidth = lw;
      g.strokeStyle = paint(0.9 * a);
      g.stroke(line);
    }
    g.lineWidth = 1.5;
    g.strokeStyle = hot(0.85);
    g.stroke(line);
    for (const s of sparks) {
      const life = (t - s.at) / 1.6;
      g.fillStyle = hot((1 - life) * 0.9);
      g.beginPath();
      g.arc((s.x + s.drift * 0.06 * life) * w, ht - (s.y + s.rise * life * (2 - life)) * ht, Math.max(0.3, 1.8 - life), 0, Math.PI * 2);
      g.fill();
    }
  }

  // The plain bars, bass on the left, each fading from its base to a rounded tip,
  // over their reflection, with the peaks held above them.
  function classic() {
    const floor = Math.round(ht * 0.74);
    const up = floor;
    const down = ht - floor;
    const bar = Math.round(Math.max(6, Math.min(11, w / 120)));
    const gap = Math.round(bar * 0.5);
    const count = Math.max(8, Math.min(160, Math.floor((w + gap) / (bar + gap))));
    const heights = resample(level, count);
    const tops = resample(peak, count);
    const left = w / 2 - (count * (bar + gap) - gap) / 2;
    for (let i = 0; i < count; i++) {
      const v = heights[i];
      const color = mix(ink.a, ink.b, i / (count - 1));
      const x = Math.round(left + i * (bar + gap));
      const top = Math.round(floor - Math.max(2, v * up));
      const halo = g.createLinearGradient(0, top - 6, 0, floor);
      halo.addColorStop(0, rgba(color, 0));
      halo.addColorStop(1, rgba(color, 0.1 + 0.12 * v));
      g.fillStyle = halo;
      g.fillRect(x - 3, top - 6, bar + 6, floor - top + 6);
      const tip = mix(color, ink.glint, 0.15 + 0.35 * v);
      const body = g.createLinearGradient(0, top, 0, floor);
      body.addColorStop(0, rgba(tip));
      body.addColorStop(1, rgba(color, 0.42));
      g.fillStyle = body;
      g.beginPath();
      g.roundRect(x, top, bar, floor - top, [Math.min(bar / 2, (floor - top) / 2), Math.min(bar / 2, (floor - top) / 2), 0, 0]);
      g.fill();
      const back = g.createLinearGradient(0, floor + 2, 0, floor + 2 + Math.max(1, v * down));
      back.addColorStop(0, rgba(color, 0.26));
      back.addColorStop(1, rgba(color, 0));
      g.fillStyle = back;
      g.fillRect(x, floor + 2, bar, Math.max(1, v * down));
      const lift = tops[i] * up - (floor - top);
      if (lift > 3) {
        g.fillStyle = rgba(mix(color, ink.glint, 0.45), Math.max(0.25, Math.min(0.9, lift / 14)));
        g.fillRect(x, Math.round(floor - tops[i] * up - 2), bar, 2);
      }
    }
    g.fillStyle = rgba(ink.a, 0.22);
    g.fillRect(0, floor + 1, w, 1);
  }

  function draw() {
    if (!w || !ink) return;
    g.clearRect(0, 0, w, ht);
    [stage, aurora, classic][look]();
  }

  const loop = frames((dt) => {
    step(dt);
    draw();
  });

  // The canvas is as sharp as the screen, and drawn again when its size changes.
  new ResizeObserver(([e]) => {
    const dpr = Math.min(2, devicePixelRatio || 1);
    w = e.contentRect.width;
    ht = e.contentRect.height;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(ht * dpr);
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    if (!loop.running) draw();
  }).observe(canvas);

  // The still frame shows a beat in full, as if it had been playing a while.
  for (let i = 0; i < 90; i++) step(1 / 60);
  read();
  restyled(read);
  still.addEventListener("change", () => {
    wanted = !still.matches;
    wanted && visible ? loop.start() : loop.stop();
    say();
  });
  say();
  return {
    play() {
      visible = true;
      if (wanted) loop.start();
      say();
    },
    pause() {
      visible = false;
      loop.stop();
      // Stopped part way to new colours, it shows them as they'll be.
      if (ink !== want) {
        ink = want;
        draw();
      }
      say();
    },
  };
}
