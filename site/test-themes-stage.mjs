// Unit + real-browser Playwright test suite for:
//   - all 7 themes (depth, glass fallback, no-flash load, pixel contrast >= 4.5:1 including over white/black covers)
//   - stage.js (16:9 geometry, empty state + starter pick, smooth song change, YouTube >= 200x200 uncovered invariant)
//   - visualizer.js (4 presets, deterministic sync, quick rise / slow fall, pause stop, jump resync, pluggable analyser,
//                    <= 3 Hz flash cap, reduced motion still frame, hidden pause, 60fps/30fps frame times)
//   - lyrics.js (GET /api/lyrics contract, ms timestamps, smooth follow, instant jump snap, pause hold, wrapping,
//                RTL Arabic + Korean/Japanese, plain text, "No synced lyrics for this one", LRCLIB source)
//
// Run unit tests only (says so, or the run fails as incomplete):
//   node site/test-themes-stage.mjs --unit-only
// Run unit + Playwright browser tests:
//   PLAYWRIGHT=/path/to/playwright CHROMIUM=/path/to/chrome node site/test-themes-stage.mjs --browser

import http from "node:http";
import zlib from "node:zlib";
import { readFileSync, existsSync } from "node:fs";
import { extname, join } from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { IDS } from "../relay/src/brand.js";
import {
  PRESETS,
  evaluateSongFrame,
  createClockSignalSource,
  createWebAudioSignalSource,
} from "./public/js/live/visualizer.js";
import {
  normalizeSyncedLines,
  findActiveLineIndex,
  formatSourceLabel,
} from "./public/js/live/lyrics.js";

const HERE = fileURLToPath(new URL("./", import.meta.url));
const PUB = join(HERE, "public");
const TOOLS = join(HERE, "tools");
const RUN_BROWSER = process.argv.includes("--browser");

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    console.error("FAIL", what);
  }
};

// =========================================================================
// 1. PURE UNIT TESTS (visualizer.js, lyrics.js, honesty checks)
// =========================================================================
{
  const songA = { id: "catalog:test:1", title: "Midnight Drive", artist: "Daft Punk", durationMs: 210000, bpm: 120 };
  const songB = { id: "catalog:test:2", title: "Slow Drift", artist: "Portishead", durationMs: 240000, bpm: null };

  // Deterministic across two listeners at the same second.
  const f1 = evaluateSongFrame(songA, 42.5);
  const f2 = evaluateSongFrame(songA, 42.5);
  const sameBands = f1.bands.every((v, i) => v === f2.bands[i]);
  const sameWave = f1.waveform.every((v, i) => v === f2.waveform[i]);
  check(sameBands && sameWave && f1.energy === f2.energy && f1.beat === f2.beat, "visualizer: same song and second give identical picture");

  // Two stateful clock sources joining/seeking to the same second match identically.
  const src1 = createClockSignalSource();
  const src2 = createClockSignalSource();
  const s1 = src1.sample({ timeSec: 64.25, song: songA, playing: true, dt: 1 / 60 });
  const s2 = src2.sample({ timeSec: 64.25, song: songA, playing: true, dt: 1 / 60 });
  const maxDiff = s1.bands.reduce((m, v, i) => Math.max(m, Math.abs(v - s2.bands[i])), 0);
  check(maxDiff < 1e-6, `visualizer: two listeners jumping to same second match (max diff ${maxDiff.toExponential(1)})`);

  // Quick rise and slow fall + stops cleanly when music stops.
  const srcRise = createClockSignalSource();
  const atStart = srcRise.sample({ timeSec: 12.0, song: songA, playing: true, dt: 1 / 60 });
  const playingPeak = Math.max(...atStart.bands);
  let pausedAfter3 = 0;
  let pausedAfter90 = 0;
  let settled = false;
  for (let i = 1; i <= 90; i++) {
    const r = srcRise.sample({ timeSec: 12.0, song: songA, playing: false, dt: 1 / 30 });
    if (i === 3) pausedAfter3 = Math.max(...r.bands);
    if (i === 90) {
      pausedAfter90 = Math.max(...r.bands);
      settled = r.settled;
    }
  }
  check(playingPeak > 0.3 && pausedAfter3 < playingPeak && pausedAfter3 > 0.05 && pausedAfter90 < 0.004 && settled, `visualizer: quick rise (${playingPeak.toFixed(2)}), gradual fall (${pausedAfter3.toFixed(2)}), settles to stop (${pausedAfter90.toFixed(4)})`);

  // Flash cap: even at 200 BPM (> 3.33 Hz), visual beat peaks stay <= 3 per second.
  const fastSong = { id: "fast:200", title: "Fast", artist: "Test", durationMs: 180000, bpm: 200 };
  let peaksIn3Sec = 0;
  let prevBeat = 0;
  let rising = false;
  for (let ms = 0; ms <= 3000; ms += 10) {
    const b = evaluateSongFrame(fastSong, 20 + ms / 1000).beat;
    if (b > prevBeat + 0.01) rising = true;
    else if (rising && b < prevBeat - 0.01) {
      peaksIn3Sec++;
      rising = false;
    }
    prevBeat = b;
  }
  const hz = peaksIn3Sec / 3;
  check(hz > 0.5 && hz <= 3.0, `visualizer: 200 BPM track clamps beat pulse to <= 3 Hz (${hz.toFixed(2)} Hz)`);

  // Unknown BPM uses calm internal default cleanly.
  const unknownBpmFrame = evaluateSongFrame(songB, 30);
  check(unknownBpmFrame.energy > 0.1 && unknownBpmFrame.bands.length === 32, "visualizer: unknown BPM uses calm default without error");

  // Pluggable AnalyserNode adapter works with mock Web Audio node.
  const mockAnalyser = {
    frequencyBinCount: 64,
    fftSize: 128,
    getByteFrequencyData(arr) { arr.fill(180); },
    getByteTimeDomainData(arr) { arr.fill(192); },
  };
  const audioSrc = createWebAudioSignalSource(mockAnalyser);
  const audioSample = audioSrc.sample({ playing: true, dt: 1 / 60 });
  check(audioSample.bands[0] > 0.6 && audioSample.waveform[0] > 0.4, "visualizer: pluggable Web Audio signal source works");

  // 4 required presets present.
  check(PRESETS.map((p) => p.id).join(",") === "bars,halo,waveform,ambient", "visualizer: exports Midnight Bars, Radial Halo, Waveform, Ambient Glow");

  // Honesty: no claims of audio/sound analysis in our live modules.
  const liveSources = ["visualizer.js", "stage.js", "lyrics.js"].map((f) => readFileSync(join(PUB, "js/live", f), "utf8")).join("\n");
  check(!/analy[sz](es|ing)\s+(the\s+)?(youtube\s+)?(audio|sound)|real[- ]time\s+audio\s+fft|reads\s+youtube\s+audio/i.test(liveSources), "visualizer/stage/lyrics: never claim to analyse YouTube audio");

  // Lyrics unit checks (ms timestamps per CONTRACT.md).
  const rawSynced = [
    { t: 5000, text: "First line" },
    { t: 12450, text: "Second line" },
    { t: 24000, text: "Third line" },
  ];
  const norm = normalizeSyncedLines(rawSynced);
  check(
    norm.length === 3 &&
      findActiveLineIndex(norm, 2000) === -1 &&
      findActiveLineIndex(norm, 5000) === 0 &&
      findActiveLineIndex(norm, 12449) === 0 &&
      findActiveLineIndex(norm, 12450) === 1 &&
      findActiveLineIndex(norm, 99999) === 2,
    "lyrics: millisecond timestamp normalization and binary search handle before/exact/between/after",
  );
  check(formatSourceLabel("lrclib") === "LRCLIB" && formatSourceLabel(null) === "", "lyrics: formats LRCLIB source label cleanly");
}

// =========================================================================
// 2. SOLID TEST PNG GENERATOR & LOCAL DEMO SERVER (no external network)
// =========================================================================
function solidPng(r, g, b) {
  const W = 8;
  const H = 8;
  const raw = Buffer.alloc((1 + W * 3) * H);
  for (let y = 0; y < H; y++) {
    const row = y * (1 + W * 3);
    raw[row] = 0;
    for (let x = 0; x < W; x++) {
      raw[row + 1 + x * 3] = r;
      raw[row + 2 + x * 3] = g;
      raw[row + 3 + x * 3] = b;
    }
  }
  const crcTable = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[n] = c >>> 0;
  }
  const crc32 = (buf) => {
    let c = 0xffffffff;
    for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const t = Buffer.from(type, "ascii");
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length, 0);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(Buffer.concat([t, data])), 0);
    return Buffer.concat([len, t, data, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(W, 0);
  ihdr.writeUInt32BE(H, 4);
  ihdr[8] = 8;
  ihdr[9] = 2; // RGB
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const WHITE_PNG = solidPng(255, 255, 255);
const BLACK_PNG = solidPng(0, 0, 0);

const LYRICS_FIXTURES = {
  "midnight drive": {
    synced: [
      { t: 0, text: "City lights hum low across the quiet avenue tonight" },
      { t: 4000, text: "We keep the headlights steady while the bassline opens wide across the whole highway without a single rush" },
      { t: 8000, text: "Every window catches colour from the midnight sky" },
      { t: 12000, text: "Hold the tempo steady till the morning rolls back in" },
      { t: 38000, text: "Farther down the boulevard the second chorus lifts" },
      { t: 44000, text: "Quiet static fades into a warmer radio signal" },
    ],
    plain: false,
    source: "lrclib",
  },
  "seoul to cairo": {
    synced: [
      { t: 0, text: "ليلة هادئة والموسيقى تجمعنا من بعيد" },
      { t: 5000, text: "밤하늘 아래 같은 노래가 천천히 흐르고 있어" },
      { t: 10000, text: "静かな夜に同じリズムが響いている" },
      { t: 15000, text: "في كل مدينة نبض واحد يمشي معنا" },
    ],
    plain: false,
    source: "lrclib",
  },
  "velvet horizon": {
    synced: null,
    plain: true,
    plainText: "Soft rain against the windowpane\nA record turning slow\nNo need to hurry through the dark\nJust let the chorus glow",
    source: "lrclib",
  },
  nightvision: {
    synced: null,
    plain: false,
    source: null,
  },
};

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".webp": "image/webp",
  ".avif": "image/avif",
  ".jpg": "image/jpeg",
  ".woff2": "font/woff2",
  ".json": "application/json; charset=utf-8",
  ".ico": "image/x-icon",
};

function startDemoServer() {
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://127.0.0.1");
    const p = url.pathname;

    if (p === "/api/lyrics") {
      const title = (url.searchParams.get("title") || "").trim().toLowerCase();
      const hit = LYRICS_FIXTURES[title] || { synced: null, plain: false, source: null };
      res.writeHead(200, { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" });
      return res.end(JSON.stringify(hit));
    }
    if (p === "/img/test-white.png") {
      res.writeHead(200, { "content-type": "image/png" });
      return res.end(WHITE_PNG);
    }
    if (p === "/img/test-black.png") {
      res.writeHead(200, { "content-type": "image/png" });
      return res.end(BLACK_PNG);
    }

    let filePath = null;
    if (p.startsWith("/tools/")) {
      const rel = p.slice("/tools/".length);
      if (!rel.includes("..")) filePath = join(TOOLS, rel);
    } else {
      const clean = p === "/" ? "/index.html" : p.endsWith("/") ? `${p}index.html` : p;
      if (!clean.includes("..")) {
        const direct = join(PUB, clean);
        filePath = existsSync(direct) ? direct : existsSync(`${direct}.html`) ? `${direct}.html` : null;
      }
    }

    if (!filePath || !existsSync(filePath)) {
      res.writeHead(404, { "content-type": "text/plain" });
      return res.end("not found");
    }
    const ext = extname(filePath);
    res.writeHead(200, {
      "content-type": MIME[ext] || "application/octet-stream",
      "content-security-policy": "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; media-src 'self'; base-uri 'none'",
    });
    res.end(readFileSync(filePath));
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

// =========================================================================
// 3. REAL-BROWSER PLAYWRIGHT TESTS
// =========================================================================
async function runBrowserTests() {
  const require = createRequire(import.meta.url);
  const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
  const server = await startDemoServer();
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});
  const ruler = await (await browser.newContext()).newPage();

  const MEASURE_CONTRAST = async ({ shot, boxes }) => {
    const img = new Image();
    img.src = shot;
    await img.decode();
    const c = document.createElement("canvas");
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext("2d", { willReadFrequently: true });
    g.drawImage(img, 0, 0);
    const lin = (v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
    const lum = (r, gg, b) => 0.2126 * lin(r) + 0.7152 * lin(gg) + 0.0722 * lin(b);
    const out = [];
    for (const b of boxes) {
      const x = Math.max(0, Math.floor(b.x));
      const y = Math.max(0, Math.floor(b.y));
      const w = Math.min(c.width - x, Math.ceil(b.w));
      const h = Math.min(c.height - y, Math.ceil(b.h));
      if (w < 2 || h < 2) continue;
      const d = g.getImageData(x, y, w, h).data;
      const ratios = [];
      for (let j = 0; j < h; j += 2) {
        for (let i = 0; i < w; i += 2) {
          const k = (j * w + i) * 4;
          const r = d[k];
          const gg = d[k + 1];
          const bb = d[k + 2];
          const a = b.a;
          const t = [b.r * a + r * (1 - a), b.g * a + gg * (1 - a), b.b * a + bb * (1 - a)];
          const L1 = lum(...t);
          const L2 = lum(r, gg, bb);
          ratios.push((Math.max(L1, L2) + 0.05) / (Math.min(L1, L2) + 0.05));
        }
      }
      ratios.sort((p, q) => p - q);
      out.push({ ...b, ratio: ratios[Math.floor(ratios.length * 0.03)] });
    }
    return out;
  };

  const COLLECT_TEXT_BOXES = (scopeSel) => {
    const parse = (v) => {
      let m = /rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?\)/.exec(v);
      if (m) return [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : +m[4]];
      m = /color\(srgb ([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+))?\)/.exec(v);
      if (m) return [m[1] * 255, m[2] * 255, m[3] * 255, m[4] === undefined ? 1 : +m[4]];
      return null;
    };
    const root = scopeSel ? document.querySelector(scopeSel) : document.body;
    if (!root) return [];
    const boxes = [];
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      if (!n.textContent.trim()) continue;
      const el = n.parentElement;
      if (!el || el.closest("svg, script, style, .sr, [hidden]")) continue;
      const css = getComputedStyle(el);
      if (css.visibility !== "visible") continue;
      if (el.checkVisibility && !el.checkVisibility({ visibilityProperty: true })) continue;
      let op = 1;
      for (let e = el; e; e = e.parentElement) op *= +getComputedStyle(e).opacity;
      if (op < 0.05) continue;
      const col = parse(css.color);
      if (!col) continue;
      const size = parseFloat(css.fontSize);
      const bold = +css.fontWeight >= 700;
      const large = size >= 24 || (bold && size >= 18.66);
      const r = document.createRange();
      r.selectNodeContents(n);
      for (const rect of r.getClientRects()) {
        if (rect.width < 3 || rect.height < 3 || rect.bottom < 0 || rect.top > innerHeight) continue;
        boxes.push({
          x: rect.left,
          y: rect.top,
          w: rect.width,
          h: rect.height,
          r: col[0],
          g: col[1],
          b: col[2],
          a: col[3] * op,
          large,
          text: n.textContent.trim().slice(0, 32),
          where: el.className || el.tagName.toLowerCase(),
        });
      }
    }
    return boxes;
  };

  const HIDE_TEXT_CSS = `*, *::before, *::after { transition: none !important; animation: none !important; color: transparent !important; -webkit-text-fill-color: transparent !important; text-shadow: none !important; text-decoration-color: transparent !important; }`;
  const addSheet = (page, css) =>
    page.evaluate((t) => {
      const s = new CSSStyleSheet();
      s.replaceSync(t);
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, s];
    }, css);

  async function measurePageContrast(page, scopeSel = null) {
    const boxes = await page.evaluate(COLLECT_TEXT_BOXES, scopeSel);
    await addSheet(page, HIDE_TEXT_CSS);
    await page.waitForTimeout(40);
    const bare = await page.screenshot();
    const measured = await ruler.evaluate(MEASURE_CONTRAST, {
      shot: `data:image/png;base64,${bare.toString("base64")}`,
      boxes,
    });
    await page.evaluate(() => {
      document.adoptedStyleSheets = document.adoptedStyleSheets.slice(0, -1);
    });
    const low = measured.filter((m) => m.ratio < (m.large ? 3.0 : 4.5));
    const worst = measured.length ? Math.min(...measured.map((m) => m.ratio)) : 0;
    return { count: measured.length, worst, low };
  }

  // ---- A. Zero flash of wrong theme on load (Light, Ember, Sakura, Midnight) ----
  // (the live pages wear all eight; the home page has seven, so there Light stays a live page's choice and it wears Midnight)
  for (const [at, t] of [["/live/", "light"], ["/live/", "ember"], ["/live/", "sakura"], ["/live/", "midnight"], ["/", "ember"], ["/", "sakura"], ["/", "midnight"], ["/", "light"]]) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    await ctx.addInitScript((theme) => {
      localStorage.setItem("noobify-theme", theme);
      new MutationObserver((_, o) => {
        if (document.body) {
          window.__firstTheme = document.documentElement.dataset.theme || (location.pathname === "/" ? "midnight" : "none");
          window.__firstScheme = document.querySelector('meta[name="color-scheme"]')?.getAttribute("content") || "";
          o.disconnect();
        }
      }).observe(document, { childList: true, subtree: true });
    }, t);
    const page = await ctx.newPage();
    await page.goto(`${origin}${at}`, { waitUntil: "domcontentloaded" });
    const res = await page.evaluate(() => ({ theme: window.__firstTheme, scheme: window.__firstScheme }));
    const want = at === "/" && t === "light" ? "midnight" : t;
    check(res.theme === want && res.scheme === (want === "light" ? "light" : "dark"), `no-flash load (${at}, ${t}): data-theme=${res.theme}, color-scheme=${res.scheme} before body painted`);
    await ctx.close();
  }

  // ---- B. All 7 themes: pixel-measured contrast >= 4.5:1 on Stage over pure WHITE & pure BLACK covers ----
  const themeSwatches = [];
  for (const theme of IDS) {
    for (const cover of ["white", "black"]) {
      const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
      await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
      const page = await ctx.newPage();
      const errors = [];
      page.on("pageerror", (e) => errors.push(String(e)));
      page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
      await page.goto(`${origin}/tools/stage-demo.html?song=0&mode=lyrics&t=5&play=0&cover=${cover}`, { waitUntil: "networkidle" });
      await page.waitForTimeout(250);
      const res = await measurePageContrast(page, "#stage-mount");
      check(
        errors.length === 0 && res.count >= 6 && res.low.length === 0,
        `${theme} stage over ${cover} cover: all ${res.count} text runs >= 4.5:1 (worst ${res.worst.toFixed(2)})${res.low.length ? " low: " + res.low.slice(0, 3).map((x) => `${x.ratio.toFixed(2)} "${x.text}"`).join("; ") : ""}${errors.length ? " errors: " + errors.join("; ") : ""}`,
      );
      if (cover === "black") {
        const sig = await page.evaluate(() => {
          const s = getComputedStyle(document.documentElement);
          return `${s.getPropertyValue("--bg").trim()}|${s.getPropertyValue("--accent").trim()}|${s.getPropertyValue("--accent-2").trim()}`;
        });
        themeSwatches.push({ theme, sig });
      }
      await ctx.close();
    }
  }
  const uniqueSigs = new Set(themeSwatches.map((x) => x.sig));
  check(uniqueSigs.size === 7, `all 7 themes render visually distinct palettes (${uniqueSigs.size}/7 unique)`);

  // ---- C. YouTube player compliance (>= 200x200 px, visible, 100% uncovered) + Negative Mutation Check ----
  const CHECK_YT_UNCOVERED = () => {
    const yt = document.getElementById("demo-yt-player");
    if (!yt) return { ok: false, reason: "missing" };
    const r = yt.getBoundingClientRect();
    if (r.width < 199.5 || r.height < 199.5) return { ok: false, w: r.width, h: r.height, reason: "too_small" };
    const covered = [];
    for (let gy = 0; gy < 5; gy++) {
      for (let gx = 0; gx < 5; gx++) {
        const px = r.left + r.width * (0.1 + gx * 0.2);
        const py = r.top + r.height * (0.1 + gy * 0.2);
        const stack = document.elementsFromPoint(px, py);
        const top = stack[0];
        if (!top || (top !== yt && !yt.contains(top))) {
          covered.push({ px: Math.round(px), py: Math.round(py), top: top?.className || top?.tagName || "none" });
        }
      }
    }
    return { ok: covered.length === 0, w: Math.round(r.width), h: Math.round(r.height), covered };
  };

  for (const [label, vp] of [["desktop 1280x800", { width: 1280, height: 800 }], ["phone 390x844", { width: 390, height: 844 }]]) {
    const ctx = await browser.newContext({ viewport: vp });
    const page = await ctx.newPage();
    await page.goto(`${origin}/tools/stage-demo.html?song=0&mode=video&t=4&play=1`, { waitUntil: "networkidle" });
    await page.waitForTimeout(200);

    // 16:9 check
    const ar = await page.evaluate(() => {
      const r = document.querySelector(".stage-frame").getBoundingClientRect();
      return { w: r.width, h: r.height, ratio: r.width / r.height };
    });
    check(Math.abs(ar.ratio - 16 / 9) < 0.04, `${label}: stage keeps 16:9 aspect (${ar.w.toFixed(0)}x${ar.h.toFixed(0)}, ${ar.ratio.toFixed(3)})`);

    // Check Video, Visualizer, Lyrics modes keep player >= 200x200 & uncovered AND never detach player node.
    await page.evaluate(() => { window.__origPlayerNode = document.getElementById("demo-yt-player"); });
    for (const m of ["video", "visualizer", "lyrics"]) {
      await page.evaluate((mode) => window.__stageDemo.setMode(mode), m);
      await page.waitForTimeout(150);
      const ytCheck = await page.evaluate(CHECK_YT_UNCOVERED);
      const sameNode = await page.evaluate(() => document.getElementById("demo-yt-player") === window.__origPlayerNode);
      check(ytCheck.ok && sameNode, `${label} [${m}]: YouTube player visible (${ytCheck.w}x${ytCheck.h} >= 200x200), 100% uncovered, DOM node preserved`);
    }

    // Negative mutation test on desktop: covering the player MUST fail CHECK_YT_UNCOVERED!
    if (vp.width === 1280) {
      await page.evaluate(() => {
        const blocker = document.createElement("div");
        blocker.id = "test-blocker";
        blocker.style.position = "fixed";
        blocker.style.inset = "0";
        blocker.style.zIndex = "9999";
        document.body.appendChild(blocker);
      });
      const neg = await page.evaluate(CHECK_YT_UNCOVERED);
      await page.evaluate(() => document.getElementById("test-blocker")?.remove());
      check(!neg.ok && neg.covered.length > 0, "negative mutation check: YouTube-uncovered guard catches an injected overlay");
    }
    await ctx.close();
  }

  // ---- D. Empty state, starter click, song change without layout jump ----
  {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    await ctx.addInitScript(() => {
      window.__cls = 0;
      new PerformanceObserver((list) => {
        for (const e of list.getEntries()) if (!e.hadRecentInput) window.__cls += e.value;
      }).observe({ type: "layout-shift", buffered: true });
    });
    const page = await ctx.newPage();
    await page.goto(`${origin}/tools/stage-demo.html`, { waitUntil: "networkidle" });
    await page.waitForTimeout(200);
    await page.evaluate(() => { window.__cls = 0; });
    const emptyState = await page.evaluate(() => ({
      emptyVisible: !document.querySelector(".stage-empty").hidden,
      starterCount: document.querySelectorAll(".stage-starter").length,
      rect: document.querySelector(".stage-frame").getBoundingClientRect().toJSON(),
    }));
    check(emptyState.emptyVisible && emptyState.starterCount === 4, `empty state alive with ${emptyState.starterCount} clickable starter songs`);
    await page.click(".stage-starter");
    await page.waitForTimeout(200);
    const afterPick = await page.evaluate(() => ({
      emptyVisible: !document.querySelector(".stage-empty").hidden,
      rect: document.querySelector(".stage-frame").getBoundingClientRect().toJSON(),
      cls: window.__cls,
    }));
    // Switch song and measure frame geometry stability.
    await page.evaluate(() => window.__stageDemo.pickSong(window.__stageDemo.tracks[1], true, 6));
    await page.waitForTimeout(200);
    const afterSwitch = await page.evaluate(() => ({
      rect: document.querySelector(".stage-frame").getBoundingClientRect().toJSON(),
      cls: window.__cls,
    }));
    const noJump =
      Math.abs(emptyState.rect.width - afterPick.rect.width) < 1 &&
      Math.abs(emptyState.rect.height - afterPick.rect.height) < 1 &&
      Math.abs(afterPick.rect.height - afterSwitch.rect.height) < 1 &&
      afterSwitch.cls < 0.01;
    check(!afterPick.emptyVisible && noJump, `starter pick & song change without layout jump (CLS=${afterSwitch.cls.toFixed(4)})`);
    await ctx.close();
  }

  // ---- E. Visualizer: 4 presets, reduced motion, hidden pause, measured frame times (60fps & 30fps) ----
  {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await ctx.newPage();
    await page.goto(`${origin}/tools/stage-demo.html?song=0&mode=visualizer&t=20&play=1&fps=60`, { waitUntil: "networkidle" });
    const hashes = new Set();
    for (const p of PRESETS) {
      await page.evaluate((preset) => window.__stageDemo.setPreset(preset), p.id);
      await page.waitForTimeout(260);
      const snap = await page.evaluate(() => {
        const c = document.querySelector(".stage-viz-canvas");
        const g = c.getContext("2d");
        const d = g.getImageData(0, 0, c.width, c.height).data;
        let nonZero = 0;
        for (let i = 3; i < d.length; i += 64) if (d[i] > 5) nonZero++;
        return { nonZero, url: c.toDataURL().slice(0, 200) };
      });
      check(snap.nonZero > 20, `visualizer preset "${p.label}" renders visible frame (${snap.nonZero} lit samples)`);
      hashes.add(snap.url);
    }
    check(hashes.size === 4, `all 4 visualizer presets draw visually distinct canvases (${hashes.size}/4)`);

    // Measure 60fps desktop frame times over ~1.2s.
    await page.evaluate(() => window.__stageDemo.setPreset("bars"));
    await page.waitForTimeout(1200);
    const metrics60 = await page.evaluate(() => window.__stageDemo.getMetrics());
    check(metrics60.frames > 25 && metrics60.p95Ms < 16.7, `visualizer 60fps metrics: ${metrics60.frames} frames, avg=${metrics60.avgMs}ms, p50=${metrics60.p50Ms}ms, p95=${metrics60.p95Ms}ms, max=${metrics60.maxMs}ms`);

    // Offscreen / hidden stops drawing frames.
    const framesBeforeHide = await page.evaluate(() => window.__stageDemo.getMetrics().frames);
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await page.waitForTimeout(350);
    const framesAfterHide = await page.evaluate(() => window.__stageDemo.getMetrics().frames);
    check(framesAfterHide === framesBeforeHide, `visualizer draws nothing while hidden (${framesBeforeHide} -> ${framesAfterHide} frames)`);
    await ctx.close();

    // 30fps weak-phone cap check.
    const ctx30 = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true });
    const page30 = await ctx30.newPage();
    await page30.goto(`${origin}/tools/stage-demo.html?song=0&mode=visualizer&t=20&play=1&fps=30`, { waitUntil: "networkidle" });
    const fStart = await page30.evaluate(() => window.__stageDemo.getMetrics().frames);
    await page30.waitForTimeout(1000);
    const m30 = await page30.evaluate(() => window.__stageDemo.getMetrics());
    const delta30 = m30.frames - fStart;
    check(m30.targetFps === 30 && delta30 >= 12 && delta30 <= 38, `visualizer 30fps phone mode: ${delta30} frames/s, avg=${m30.avgMs}ms, p95=${m30.p95Ms}ms`);
    await ctx30.close();

    // Reduced motion: draws a crisp still frame and runs ZERO animation loop.
    const ctxRm = await browser.newContext({ viewport: { width: 1280, height: 800 }, reducedMotion: "reduce" });
    const pageRm = await ctxRm.newPage();
    await pageRm.goto(`${origin}/tools/stage-demo.html?song=0&mode=visualizer&t=20&play=1`, { waitUntil: "networkidle" });
    await pageRm.waitForTimeout(150);
    const rmA = await pageRm.evaluate(() => window.__stageDemo.getMetrics());
    await pageRm.waitForTimeout(450);
    const rmB = await pageRm.evaluate(() => window.__stageDemo.getMetrics());
    check(!rmB.active && rmB.frames === rmA.frames && rmB.frames >= 1, `visualizer reduced motion: still picture, 0 animated frames (${rmA.frames} -> ${rmB.frames}, active=${rmB.active})`);
    await ctxRm.close();
  }

  // ---- F. Lyrics: active/neighbour, jump snap, pause hold, wrapping, RTL Arabic, Korean/Japanese, plain, none, LRCLIB ----
  {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await ctx.newPage();
    await page.goto(`${origin}/tools/stage-demo.html?song=0&mode=lyrics&t=5&play=1`, { waitUntil: "networkidle" });
    await page.waitForTimeout(250);
    const enState = await page.evaluate(() => {
      const sc = document.querySelector(".lyr-scroll");
      const act = document.querySelector(".lyr-line.is-active");
      const near = document.querySelectorAll(".lyr-line.is-near").length;
      const src = document.querySelector(".lyr-source")?.textContent || "";
      return {
        activeText: act?.textContent || "",
        activeLines: act ? act.getClientRects().length : 0,
        near,
        overflowX: sc.scrollWidth > sc.clientWidth + 1,
        source: src,
      };
    });
    check(
      enState.activeText.includes("headlights steady") && enState.near >= 1 && !enState.overflowX && enState.source.includes("LRCLIB"),
      `lyrics (English synced): active line clear, neighbours quiet (${enState.near}), long line wraps (${enState.activeLines} lines, no overflow), source="${enState.source}"`,
    );

    // Jump to 39s -> snaps immediately to chorus line.
    await page.evaluate(() => window.__stageDemo.setTime(39));
    await page.waitForTimeout(150);
    const afterJump = await page.evaluate(() => document.querySelector(".lyr-line.is-active")?.textContent || "");
    check(afterJump.includes("second chorus lifts"), `lyrics: snaps immediately after jump ("${afterJump.slice(0, 42)}")`);

    // Pause holds steady on exact line.
    await page.evaluate(() => window.__stageDemo.setPlaying(false));
    await page.waitForTimeout(300);
    const afterPause = await page.evaluate(() => document.querySelector(".lyr-line.is-active")?.textContent || "");
    check(afterPause === afterJump, "lyrics: holds steady after pause");

    // Multilingual track: Arabic RTL + Korean + Japanese.
    await page.evaluate(() => window.__stageDemo.pickSong(window.__stageDemo.tracks[1], false, 6));
    await page.waitForTimeout(250);
    const intl = await page.evaluate(() => {
      const lines = [...document.querySelectorAll(".lyr-line")];
      const sc = document.querySelector(".lyr-scroll");
      const ar = lines[0];
      const ko = lines[1];
      const ja = lines[2];
      return {
        arDirAttr: ar?.getAttribute("dir"),
        arComputedDir: ar ? getComputedStyle(ar).direction : "",
        koHeight: ko?.getBoundingClientRect().height || 0,
        jaHeight: ja?.getBoundingClientRect().height || 0,
        overflowX: sc.scrollWidth > sc.clientWidth + 1,
      };
    });
    check(
      intl.arDirAttr === "auto" && intl.arComputedDir === "rtl" && intl.koHeight > 14 && intl.jaHeight > 14 && !intl.overflowX,
      `lyrics (RTL & CJK): Arabic dir=${intl.arComputedDir}, Korean h=${Math.round(intl.koHeight)}px, Japanese h=${Math.round(intl.jaHeight)}px, no overflow`,
    );

    // Plain (unsynced) track renders without pretending it is synced.
    await page.evaluate(() => window.__stageDemo.pickSong(window.__stageDemo.tracks[2], false, 0));
    await page.waitForTimeout(200);
    const plain = await page.evaluate(() => ({
      note: document.querySelector(".lyr-plain-note")?.textContent || "",
      activeCount: document.querySelectorAll(".lyr-line.is-active").length,
      source: document.querySelector(".lyr-source")?.textContent || "",
    }));
    check(plain.note === "Unsynced lyrics" && plain.activeCount === 0 && plain.source.includes("LRCLIB"), `lyrics (plain): shows unsynced text without fake sync, source="${plain.source}"`);

    // No synced lyrics state looks good.
    await page.evaluate(() => window.__stageDemo.pickSong(window.__stageDemo.tracks[3], false, 0));
    await page.waitForTimeout(200);
    const none = await page.evaluate(() => document.querySelector(".lyr-empty-title")?.textContent || "");
    check(none === "No synced lyrics for this one", `lyrics (none): "${none}"`);
    await ctx.close();
  }

  // ---- G. Landing page with Midnight and with Light kept from a live page (link to /live/, desktop preserved, contrast >= 4.5:1) ----
  for (const theme of ["midnight", "light"]) {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
    await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
    const page = await ctx.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    await page.goto(`${origin}/`, { waitUntil: "networkidle" });
    await page.evaluate(() => document.querySelectorAll(".reveal").forEach((e) => e.classList.add("seen")));
    await page.waitForTimeout(300);
    const info = await page.evaluate(() => ({
      sw: document.documentElement.scrollWidth,
      iw: innerWidth,
      tall: document.documentElement.scrollHeight,
      hasLive: Boolean(document.querySelector('a[href="/live/"]')),
      deeper: document.querySelectorAll('a[href^="/live/"]:not([href="/live/"])').length,
      hasDl: Boolean(document.querySelector('a[href="/download"]')),
    }));
    const contrastRes = await measurePageContrast(page);
    check(
      errors.length === 0 &&
        info.sw <= info.iw &&
        info.tall <= 9000 &&
        info.hasLive &&
        info.deeper === 0 &&
        info.hasDl &&
        contrastRes.low.length === 0,
      `landing (${theme}): no errors, no sideways scroll, ${info.tall}px <= 9000px, /live/ (its door alone) + download linked, ${contrastRes.count} text runs >= 4.5:1 (worst ${contrastRes.worst.toFixed(2)})${contrastRes.low.length ? " low: " + contrastRes.low.slice(0, 3).map((x) => `${x.ratio.toFixed(2)} "${x.text}"`).join("; ") : ""}${errors.length ? " errors: " + errors.join("; ") : ""}`,
    );
    await ctx.close();
  }

  await browser.close();
  server.close();
}

let skipped = false;
if (RUN_BROWSER) {
  await runBrowserTests();
} else if (!process.argv.includes("--unit-only")) {
  skipped = true;
  console.error("\n*** SKIPPED: the browser checks did not run (run with --browser, or pass --unit-only to mean it) ***");
}

console.log(`\nthemes & stage: ${passed} ok, ${failed} failed${skipped ? ", BROWSER CHECKS SKIPPED" : ""}`);
process.exit(failed || skipped ? 1 : 0);
