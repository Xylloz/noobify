// Captures the two immutable visual proof artifacts into OUT:
//   1) all-7-themes-sheet.png : 7 themes x 3 views (landing, duet, room)
//   2) stage-viz-lyrics-10s.mp4 : 10-second real-browser capture of visualizer presets + synced lyrics
//      plus 1:1 first/mid/last inspection frames (frame-first.png, frame-mid.png, frame-last.png)
//
// Usage:
//   PLAYWRIGHT=/path/to/playwright-core CHROMIUM=/path/to/chrome OUT=/tmp/proof node site/tools/capture-look-proof.mjs

import http from "node:http";
import { mkdirSync, readFileSync, writeFileSync, existsSync, rmSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { extname, join } from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { IDS, THEMES } from "../../relay/src/brand.js";

const HERE = fileURLToPath(new URL("./", import.meta.url));
const PUB = join(HERE, "../public");
const OUT = process.env.OUT || "/tmp/noobify-look-proof";
mkdirSync(OUT, { recursive: true });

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

const LYRICS = {
  "midnight drive": {
    synced: [
      { t: 0, text: "City lights hum low across the quiet avenue tonight" },
      { t: 2500, text: "We keep the headlights steady while the bassline opens wide" },
      { t: 5000, text: "Every window catches colour from the midnight sky" },
      { t: 7500, text: "Hold the tempo steady till the morning rolls back in" },
      { t: 10000, text: "Farther down the boulevard the second chorus lifts" },
      { t: 13000, text: "Quiet static fades into a warmer radio signal" },
    ],
    plain: false,
    source: "lrclib",
  },
  "seoul to cairo": {
    synced: [
      { t: 0, text: "ليلة هادئة والموسيقى تجمعنا من بعيد" },
      { t: 2200, text: "밤하늘 아래 같은 노래가 천천히 흐르고 있어" },
      { t: 4400, text: "静かな夜に同じリズムが響いている" },
      { t: 6600, text: "في كل مدينة نبض واحد يمشي معنا" },
    ],
    plain: false,
    source: "lrclib",
  },
};

// Lightweight loopback mock relay so /live/duet and /live/rooms render their real live UI.
function startMockRelay() {
  const srv = http.createServer((req, res) => {
    const u = new URL(req.url, "http://127.0.0.1");
    res.setHeader("access-control-allow-origin", "*");
    res.setHeader("access-control-allow-headers", "content-type, x-noobify-work");
    if (req.method === "OPTIONS") {
      res.writeHead(204);
      return res.end();
    }
    if (u.pathname === "/api/rooms") {
      res.writeHead(200, { "content-type": "application/json" });
      return res.end(JSON.stringify({
        rooms: [
          {
            door: "pub_synth_01",
            title: "Late Night Synth",
            tag: "club",
            tier: "room",
            listeners: 14,
            cap: 50,
            playing: true,
            momentum: 14,
            track_name: "Nightvision",
            track_artist: "Daft Punk",
            track_art: null,
            created_at: Date.now() - 1200000,
          },
          {
            door: "pub_lofi_02",
            title: "Rainy Desk Lo-Fi",
            tag: "study",
            tier: "room",
            listeners: 9,
            cap: 50,
            playing: true,
            momentum: 9,
            track_name: "Porcelain",
            track_artist: "Moby",
            track_art: null,
            created_at: Date.now() - 800000,
          },
          {
            door: "pub_soul_03",
            title: "Afterhours Soul",
            tag: "afterhours",
            tier: "room",
            listeners: 6,
            cap: 50,
            playing: true,
            momentum: 6,
            track_name: "Glory Box",
            track_artist: "Portishead",
            track_art: null,
            created_at: Date.now() - 400000,
          },
        ],
      }));
    }
    if (u.pathname === "/api/stations") {
      res.writeHead(200, { "content-type": "application/json" });
      return res.end(JSON.stringify({ stations: [] }));
    }
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ ok: true }));
  });
  return new Promise((resolve) => srv.listen(0, "127.0.0.1", () => resolve(srv)));
}

function startSiteServer(relayOrigin) {
  const srv = http.createServer((req, res) => {
    const u = new URL(req.url, "http://127.0.0.1");
    const p = u.pathname;
    if (p === "/api/lyrics") {
      const title = (u.searchParams.get("title") || "").trim().toLowerCase();
      res.writeHead(200, { "content-type": "application/json" });
      return res.end(JSON.stringify(LYRICS[title] || { synced: null, plain: false, source: null }));
    }
    let filePath = null;
    if (p.startsWith("/tools/")) {
      const rel = p.slice("/tools/".length);
      if (!rel.includes("..")) filePath = join(HERE, rel);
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
    let body = readFileSync(filePath);
    // Inject staging relay meta + themes.css preview link on /live/* for local sheet capture.
    if (ext === ".html" && p.startsWith("/live")) {
      let html = body.toString("utf8");
      html = html.replace(
        "</head>",
        `<meta name="noobify-staging-relay" content="${relayOrigin}">\n<link rel="stylesheet" href="/css/themes.css">\n</head>`,
      );
      body = Buffer.from(html, "utf8");
    }
    res.writeHead(200, { "content-type": MIME[ext] || "application/octet-stream" });
    res.end(body);
  });
  return new Promise((resolve) => srv.listen(0, "127.0.0.1", () => resolve(srv)));
}

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT || "playwright-core");

const relaySrv = await startMockRelay();
const relayOrigin = `http://127.0.0.1:${relaySrv.address().port}`;
const siteSrv = await startSiteServer(relayOrigin);
const origin = `http://127.0.0.1:${siteSrv.address().port}`;
const browser = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});

const SHEET_ONLY = process.argv.includes("--sheet-only");
const VIDEO_ONLY = process.argv.includes("--video-only");

// ---- 1. Capture 7-theme contact sheet (Landing, Public Rooms, Strangers) ----
if (!VIDEO_ONLY) {
const cellsDir = join(OUT, "cells");
mkdirSync(cellsDir, { recursive: true });
const views = [
  { key: "landing", label: "Landing (/)", path: "/" },
  { key: "room", label: "Public Rooms (/live/rooms)", path: "/live/rooms" },
  { key: "duet", label: "Strangers (/live/duet)", path: "/live/duet" },
];

for (const theme of IDS) {
  for (const v of views) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 }, deviceScaleFactor: 1 });
    await ctx.route(/^https?:\/\/(?!127\.0\.0\.1)/, (route) => route.abort());
    await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
    const page = await ctx.newPage();
    await page.goto(origin + v.path, { waitUntil: "networkidle" });
    await page.evaluate(() => document.querySelectorAll(".reveal").forEach((e) => e.classList.add("seen")));
    await page.waitForTimeout(450);
    await page.screenshot({ path: join(cellsDir, `${theme}-${v.key}.png`) });
    await ctx.close();
  }
}

const themeNames = Object.fromEntries(THEMES.map((t) => [t.id, t.name]));
const sheetHtml = `<!doctype html>
<html><head><meta charset="utf-8"><style>
  body { margin: 0; padding: 24px; background: #111318; color: #e8eaef; font: 14px/1.35 system-ui, sans-serif; }
  h1 { margin: 0 0 18px; font-size: 22px; font-weight: 600; }
  .grid { display: grid; grid-template-columns: 110px repeat(3, 440px); gap: 12px; align-items: center; }
  .col-h { font-weight: 600; font-size: 13px; color: #9ea6b8; text-transform: uppercase; letter-spacing: 0.06em; padding-bottom: 4px; }
  .row-h { font-weight: 600; font-size: 15px; }
  .cell img { display: block; width: 440px; height: auto; border-radius: 6px; border: 1px solid #2b303d; }
</style></head><body>
<h1>Noobify Web — All 7 Themes (Landing · Public Rooms · Strangers)</h1>
<div class="grid">
  <div></div>
  ${views.map((v) => `<div class="col-h">${v.label}</div>`).join("")}
  ${IDS.map(
    (id) =>
      `<div class="row-h">${themeNames[id]}</div>` +
      views.map((v) => `<div class="cell"><img src="cells/${id}-${v.key}.png" alt="${themeNames[id]} ${v.label}"></div>`).join(""),
  ).join("\n")}
</div>
</body></html>`;
const sheetHtmlPath = join(OUT, "sheet.html");
writeFileSync(sheetHtmlPath, sheetHtml);

const sheetCtx = await browser.newContext({ viewport: { width: 1520, height: 2400 }, deviceScaleFactor: 1 });
const sheetPage = await sheetCtx.newPage();
await sheetPage.goto(`file://${sheetHtmlPath}`, { waitUntil: "load" });
await sheetPage.waitForTimeout(300);
const sheetPath = join(OUT, "all-7-themes-sheet.png");
await sheetPage.screenshot({ path: sheetPath, fullPage: true });
await sheetCtx.close();
console.log("wrote", sheetPath);
}

// ---- 2. Capture 10-second video with Visualizer presets & Synced Lyrics ----
if (!SHEET_ONLY) {
const videoDir = join(OUT, "raw-video");
mkdirSync(videoDir, { recursive: true });
const vidCtx = await browser.newContext({
  viewport: { width: 1280, height: 720 },
  deviceScaleFactor: 1,
  recordVideo: { dir: videoDir, size: { width: 1280, height: 720 } },
});
const vidPage = await vidCtx.newPage();
await vidPage.goto(`${origin}/tools/stage-demo.html?song=0&mode=visualizer&preset=bars&t=1&play=1`, { waitUntil: "networkidle" });

// 0.0 - 2.3s: Midnight Bars (Midnight theme)
await vidPage.waitForTimeout(2300);
// 2.3 - 4.4s: Radial Halo (Ember theme)
await vidPage.evaluate(() => {
  document.documentElement.dataset.theme = "ember";
  window.dispatchEvent(new CustomEvent("noobify-theme", { detail: "ember" }));
  window.__stageDemo.setPreset("halo");
});
await vidPage.waitForTimeout(2100);
// 4.4 - 6.2s: Waveform (Sakura theme) + Ambient Glow (Light theme)
await vidPage.evaluate(() => {
  document.documentElement.dataset.theme = "sakura";
  window.dispatchEvent(new CustomEvent("noobify-theme", { detail: "sakura" }));
  window.__stageDemo.setPreset("waveform");
});
await vidPage.waitForTimeout(1100);
await vidPage.evaluate(() => {
  document.documentElement.dataset.theme = "light";
  window.dispatchEvent(new CustomEvent("noobify-theme", { detail: "light" }));
  window.__stageDemo.setPreset("ambient");
});
await vidPage.waitForTimeout(900);
// 6.4 - 8.6s: Lyrics mode — English synced (Dusk theme)
await vidPage.evaluate(() => {
  document.documentElement.dataset.theme = "dusk";
  window.dispatchEvent(new CustomEvent("noobify-theme", { detail: "dusk" }));
  window.__stageDemo.setMode("lyrics");
  window.__stageDemo.setTime(2.6);
});
await vidPage.waitForTimeout(2200);
// 8.6 - 10.6s: Lyrics mode — Arabic RTL + Korean + Japanese (Midnight theme)
await vidPage.evaluate(() => {
  document.documentElement.dataset.theme = "midnight";
  window.dispatchEvent(new CustomEvent("noobify-theme", { detail: "midnight" }));
  window.__stageDemo.pickSong(window.__stageDemo.tracks[1], true, 1.6);
});
await vidPage.waitForTimeout(2200);

const rawWebm = await vidPage.video().path();
await vidCtx.close();

const mp4Path = join(OUT, "stage-viz-lyrics-10s.mp4");
execFileSync("ffmpeg", [
  "-y",
  "-i", rawWebm,
  "-t", "10",
  "-c:v", "libx264",
  "-pix_fmt", "yuv420p",
  "-movflags", "+faststart",
  "-crf", "22",
  mp4Path,
], { stdio: "pipe", windowsHide: true });

// Extract 1:1 first (0.8s), mid (5.0s), and last (9.4s) frames for visual inspection.
for (const [label, ts] of [["first", "00:00:00.8"], ["mid", "00:00:04.8"], ["last", "00:00:09.2"]]) {
  execFileSync("ffmpeg", ["-y", "-ss", ts, "-i", mp4Path, "-frames:v", "1", join(OUT, `frame-${label}.png`)], { stdio: "pipe", windowsHide: true });
}
rmSync(videoDir, { recursive: true, force: true });
console.log("wrote", mp4Path);
}

await browser.close();
siteSrv.close();
relaySrv.close();
