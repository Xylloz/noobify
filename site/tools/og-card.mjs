// The share card: the picture a link to noobify.xyz unfurls with (og:image, twitter:image),
// 1200x630, an sRGB JPEG under 250 KB. Midnight's black ground; on the left the logo, the
// name and one line; on the right a frame of noobify itself (by default Theater mode in
// Midnight, from the home page's first film); along the bottom the hero's Stage wall,
// drawn by the site's own /js/noobify.js at one fixed moment. Laid out and drawn in
// headless Chromium with the site's own fonts and colours, then encoded by sharp, so the
// same inputs make the same file, byte for byte.
//   PLAYWRIGHT=/path/to/playwright-core SHARP=/path/to/sharp node site/tools/og-card.mjs
//     [--frame demos/theater-midnight.mp4] [--at 1.5]
//     [--box 0.0172,0.1167,0.7422,0.7278 | --focus 0.442,0.486 --span 0.736]
//     [--out site/public/img/v6/og-home.jpg] [--line "All your music.|One native player."]
// --frame  a picture (png, jpg, webp) or a film (mp4, webm), relative to site/public/ or absolute;
//          none for no frame: the logo, the name and the line in the middle (the iPhone
//          pages' card: --frame none --line "For iPhone.|In development." --out site/public/img/v6/og-ios.jpg)
// --line   the line under the name, "|" between its two lines
// --check  only make the frame and look for a cut edge: exit 0 if none, 1 if one (no browser,
//          nothing written; site/test-og-card.mjs runs it on known frames)
// --at     for a film, the moment in seconds
// --box    the part of the frame to show, whole: left, top, width and height as fractions
//          of the frame's; a box wider or taller than 16:10 is laid on black to fill it,
//          so no word at its edge is cut. The default is the player in Theater mode, from
//          its chips to the song's name, with the lyrics beside it.
// --focus  instead of --box, a 16:10 crop around this centre (fractions of width, height)
// --span   with --focus, the crop's height, as a fraction of the frame's
// Nothing may be cut at the edge of the part shown: its outer EDGE_BAND pixels, all round,
// stay as dark as the player's own black (grey at most EDGE_MAX), or the card is not written.
// Everything load-bearing stays inside the 1000x525 safe zone in the middle, since
// X, Discord, iMessage and LinkedIn each crop the edges their own way. A new card is
// written under a new name (og-home-2.jpg, ...), never over one already shared.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";
import { createRequire } from "node:module";
import { serve } from "./serve.mjs";

const require = createRequire(import.meta.url);
const sharp = require(process.env.SHARP || "sharp");

const pub = fileURLToPath(new URL("../public/", import.meta.url));
const args = Object.fromEntries(process.argv.slice(2).reduce((acc, a, i, all) => (a.startsWith("--") ? [...acc, [a.slice(2), all[i + 1]]] : acc), []));
const FRAME = args.frame || "demos/theater-midnight.mp4";
const NO_FRAME = FRAME === "none";
const LINE = (args.line || "All your music.|One native player.").split("|").map((l) => l.replace(/&/g, "&amp;").replace(/</g, "&lt;")).join("<br>");
const AT = Number(args.at ?? 1.5);
const BOX = args.focus ? null : (args.box || "0.0172,0.1167,0.7422,0.7278").split(",").map(Number);
const [FX, FY] = (args.focus || "0.5,0.5").split(",").map(Number);
const SPAN = Number(args.span ?? 1);
const OUT = args.out ? (isAbsolute(args.out) ? args.out : join(process.cwd(), args.out)) : join(pub, "img/v6/og-home.jpg");
const W = 1200;
const H = 630;
const BUDGET = 250_000;
// The frame on the card, 16:10, and the moment of the Stage wall drawn under it.
const FRAME_W = 620;
const FRAME_H = 388;
const STAGE_T = 41.3;
const EDGE_BAND = 2;
const EDGE_MAX = 40;
const badBox = BOX && (BOX.length !== 4 || !BOX.every(Number.isFinite) || BOX[0] < 0 || BOX[1] < 0 || BOX[2] <= 0 || BOX[3] <= 0 || BOX[0] + BOX[2] > 1.0001 || BOX[1] + BOX[3] > 1.0001);
if (badBox || ![FX, FY, SPAN, AT].every(Number.isFinite) || FX < 0 || FX > 1 || FY < 0 || FY > 1 || SPAN <= 0 || SPAN > 1) {
  console.error("og-card: --box wants four fractions (left, top, width, height), --focus two (0..1), --span a fraction (0..1], --at seconds");
  process.exit(2);
}

// The edges of the part shown that something bright touches (a word, the film), by name.
async function cutEdges(part) {
  const { data, info } = await part.clone().greyscale().raw().toBuffer({ resolveWithObject: true });
  const { width: w, height: h } = info;
  const max = { top: 0, bottom: 0, left: 0, right: 0 };
  for (let d = 0; d < EDGE_BAND; d++) {
    for (let x = 0; x < w; x++) {
      max.top = Math.max(max.top, data[d * w + x]);
      max.bottom = Math.max(max.bottom, data[(h - 1 - d) * w + x]);
    }
    for (let y = 0; y < h; y++) {
      max.left = Math.max(max.left, data[y * w + d]);
      max.right = Math.max(max.right, data[y * w + w - 1 - d]);
    }
  }
  return Object.keys(max).filter((k) => max[k] > EDGE_MAX);
}

// The frame: a still of the film (or the picture), cropped 16:10 around its focal point.
async function frame() {
  const src = isAbsolute(FRAME) ? FRAME : join(pub, FRAME);
  let still = src;
  const dir = mkdtempSync(join(tmpdir(), "og-card-"));
  try {
    if (/\.(mp4|webm|mov)$/i.test(src)) {
      still = join(dir, "frame.png");
      execFileSync("ffmpeg", ["-v", "error", "-y", "-ss", String(AT), "-i", src, "-frames:v", "1", "-fflags", "+bitexact", still], { stdio: "inherit", windowsHide: true });
    }
    const img = sharp(readFileSync(still));
    const { width, height } = await img.metadata();
    let part;
    if (BOX) {
      const [l, t, bw, bh] = [Math.round(BOX[0] * width), Math.round(BOX[1] * height), Math.round(BOX[2] * width), Math.round(BOX[3] * height)];
      const box = { left: l, top: t, width: Math.min(bw, width - l), height: Math.min(bh, height - t) };
      // (The box as it is, before "contain" lays it on black bars that would hide a cut edge.)
      await noCut(sharp(await img.clone().extract(box).flatten({ background: "#000000" }).png().toBuffer()));
      part = img.extract(box).resize(FRAME_W * 2, FRAME_H * 2, { fit: "contain", position: "centre", background: { r: 0, g: 0, b: 0, alpha: 1 }, kernel: "lanczos3" });
    } else {
      // A 16:10 crop: as tall as --span asks, or, in a frame narrower than 16:10, as wide as
      // the frame and as tall as 16:10 allows (so the resize below crops nothing more).
      let h = Math.min(height, Math.round(height * SPAN));
      let w = Math.round((h * 16) / 10);
      if (w > width) [w, h] = [width, Math.round((width * 10) / 16)];
      const left = Math.max(0, Math.min(width - w, Math.round(width * FX - w / 2)));
      const top = Math.max(0, Math.min(height - h, Math.round(height * FY - h / 2)));
      part = img.extract({ left, top, width: w, height: h }).resize(FRAME_W * 2, FRAME_H * 2, { fit: "cover", kernel: "lanczos3" });
    }
    // What goes into the card, on black (a see-through edge is the card's black), is what is
    // looked at for anything cut: for --focus, after "cover" has cropped it.
    const png = await part.flatten({ background: "#000000" }).png().toBuffer();
    if (!BOX) await noCut(sharp(png));
    return png;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

async function noCut(part) {
  const cut = await cutEdges(part);
  if (cut.length) {
    console.error(`og-card: the part of the frame shown cuts something at its ${cut.join(", ")} edge: move or widen --box (or --focus/--span)`);
    process.exit(1);
  }
}

// The card, as a page: the site's colours (tokens.css, Midnight), fonts and Stage.
const LOGO = `<svg class="logo" viewBox="0 0 100 100" width="96" height="96" aria-hidden="true"><defs><linearGradient id="lg" x1="0" y1="0" x2="1" y2="1"><stop class="from" offset=".15"/><stop class="to" offset=".85"/></linearGradient><linearGradient id="ll" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".28"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient><clipPath id="lc"><rect width="100" height="50"/></clipPath></defs><rect width="100" height="100" rx="27" fill="url(#lg)"/><rect width="100" height="100" rx="27" fill="url(#ll)"/><g class="n" fill="none" stroke-width="13" stroke-linecap="round"><circle cx="50" cy="50" r="18" clip-path="url(#lc)"/><path d="M32 32.5V70M68 50v20"/></g></svg>`;
const MIDDLE = NO_FRAME ? `.side { left: 0; right: 0; top: 118px; width: auto; text-align: center; } .side .logo { display: block; margin: 0 auto; }
.glow { background: radial-gradient(46% 62% at 50% 40%, color-mix(in srgb, var(--accent) 16%, transparent), transparent 70%); }` : "";
const PAGE = `<!doctype html><html lang="en"><head><meta charset="utf-8">
<link rel="stylesheet" href="/css/tokens.css">
<style>
@font-face { font-family: "Selawik"; src: url("/fonts/selawik-semibold.woff2") format("woff2"); font-weight: 600; }
@font-face { font-family: "JetBrains Mono"; src: url("/fonts/jetbrains-mono.woff2") format("woff2"); font-weight: 100 800; }
html, body { margin: 0; width: ${W}px; height: ${H}px; overflow: hidden; background: #000; }
.card { position: relative; width: ${W}px; height: ${H}px; overflow: hidden; background: #000; }
canvas.stage { position: absolute; left: 0; right: 0; bottom: 0; width: ${W}px; height: 190px; z-index: 0;
  -webkit-mask-image: linear-gradient(0deg, #000 70%, transparent 100%); mask-image: linear-gradient(0deg, #000 70%, transparent 100%); }
.glow { position: absolute; inset: 0; z-index: 0; background: radial-gradient(48% 60% at 74% 44%, color-mix(in srgb, var(--accent) 16%, transparent), transparent 70%); }
.side { position: absolute; left: 100px; top: 128px; width: 420px; z-index: 1; }
.logo .from { stop-color: var(--accent); } .logo .to { stop-color: var(--accent-2); } .logo .n { stroke: var(--on-accent); }
.name { margin: 26px 0 0; font: 600 64px/1 "Selawik", sans-serif; letter-spacing: -0.02em; color: #dddee2; }
.name span { color: var(--accent-ink); }
.line { margin: 22px 0 0; font: 500 26px/1.35 "JetBrains Mono", monospace; color: #80838c; }
.frame { position: absolute; left: ${1100 - FRAME_W}px; top: 92px; width: ${FRAME_W}px; height: ${FRAME_H}px; z-index: 2;
  border-radius: 14px; overflow: hidden; outline: 1px solid rgba(255, 255, 255, 0.1); outline-offset: -1px;
  box-shadow: 0 30px 70px -24px rgba(0, 0, 0, 0.9), 0 0 120px -30px var(--glow); }
.frame img { display: block; width: 100%; height: 100%; }
${MIDDLE}
</style></head><body><div class="card">
<div class="glow"></div>
<canvas class="stage"></canvas>
<div class="side">${LOGO}<p class="name">noob<span>ify</span></p><p class="line">${LINE}</p></div>
${NO_FRAME ? "" : '<div class="frame"><img src="/__og/frame.png" alt=""></div>'}
</div><script src="/js/noobify.js"></script></body></html>`;

const framePng = NO_FRAME ? null : await frame();
if ("check" in args) {
  console.log("og-card: nothing cut at the frame's edges");
  process.exit(0);
}
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const server = await serve(0);
const origin = `http://127.0.0.1:${server.address().port}`;
const browser = await chromium.launch({ headless: true });
let png;
try {
  const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 1, reducedMotion: "no-preference", colorScheme: "dark" });
  // One moment of the Stage, always the same: the clock held still, no frame after the first.
  await ctx.addInitScript((t) => {
    performance.now = () => t * 1000;
    window.requestAnimationFrame = () => 0;
  }, STAGE_T);
  await ctx.route("**/*", (route) => {
    const u = new URL(route.request().url());
    if (u.origin !== origin) return route.abort();
    if (u.pathname === "/__og/card") return route.fulfill({ contentType: "text/html", body: PAGE });
    if (u.pathname === "/__og/frame.png") return route.fulfill({ contentType: "image/png", body: framePng });
    return route.continue();
  });
  const page = await ctx.newPage();
  await page.goto(`${origin}/__og/card`, { waitUntil: "load" });
  await page.evaluate(() => document.fonts.ready);
  const ready = await page.evaluate(() => document.fonts.check('600 64px "Selawik"') && document.fonts.check('500 26px "JetBrains Mono"') && document.querySelector("canvas.stage").width > 0 && (!document.querySelector(".frame img") || document.querySelector(".frame img").complete));
  if (!ready) throw new Error("og-card: fonts, the Stage or the frame did not load");
  png = await page.screenshot({ type: "png", clip: { x: 0, y: 0, width: W, height: H } });
} finally {
  await browser.close();
  server.close();
}

const jpg = await sharp(png).removeAlpha().toColourspace("srgb").withIccProfile("srgb").jpeg({ quality: 82, mozjpeg: true, chromaSubsampling: "4:2:0", progressive: true }).toBuffer();
const meta = await sharp(jpg).metadata();
if (meta.width !== W || meta.height !== H || jpg.length >= BUDGET || meta.space !== "srgb") {
  console.error(`og-card: ${meta.width}x${meta.height} ${meta.space}, ${jpg.length} B: wants ${W}x${H} sRGB under ${BUDGET} B`);
  process.exit(1);
}
writeFileSync(OUT, jpg);
console.log(`${OUT}: ${W}x${H}, ${jpg.length} B, sha256 ${createHash("sha256").update(jpg).digest("hex")}`);
process.exit(0);
