// A picture of every theme on five pages (landing, rooms, a playing room, a stranger match, a closed country),
// at two widths, and one contact sheet per width that lays them side by side. Local only: the staging relay,
// its front and the site start on loopback ports of their own; nothing leaves the computer.
//   PLAYWRIGHT=<module path> CHROMIUM=<binary> SHEET_DIR=<folder> SHARP=<module path> node site/tools/contact-sheet.mjs
//   SHEET_WIDTHS=1280,375  SHEET_THEMES=midnight,light  narrow a run.
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { startStack } from "./flow-stack.mjs";
import { MOCK_YT } from "./mock-yt.mjs";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const sharp = require(process.env.SHARP || "sharp");
const OUT = process.env.SHEET_DIR || "sheet";
const WIDTHS = (process.env.SHEET_WIDTHS || "1280,375").split(",").map(Number);
const THEMES = (process.env.SHEET_THEMES || "midnight,dusk,ember,sakura,moss,nord,light").split(",");
const STATES = ["landing", "rooms", "playing room", "stranger match", "region closed"];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const height = (w) => (w < 600 ? 800 : 800);

const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
let stack;
const errors = [];

async function visitor(w, theme, url) {
  const ctx = await browser.newContext({ viewport: { width: w, height: height(w) }, hasTouch: w < 600, isMobile: w < 600, deviceScaleFactor: 1 });
  await ctx.addInitScript((t) => {
    try {
      localStorage.setItem("noobify-theme", t);
    } catch {}
  }, theme);
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${theme} ${w}: ${e.message}`));
  await page.goto(`${stack.site}${url}`, { waitUntil: "domcontentloaded" });
  return { ctx, page };
}
const shot = async (v, w, theme, state) => {
  await v.page.waitForTimeout(500);
  const file = path.join(OUT, String(w), `${theme}--${state.replace(/\s+/g, "-")}.png`);
  await v.page.screenshot({ path: file });
  return file;
};

fs.mkdirSync(OUT, { recursive: true });
const made = {};
for (const w of WIDTHS) {
  fs.mkdirSync(path.join(OUT, String(w)), { recursive: true });
  for (const theme of THEMES) {
    // a fresh relay for each theme: the matcher will not pair the same two addresses again at once
    stack = await startStack();
    await stack.mode({ rooms: true });
    const files = {};

    let v = await visitor(w, theme, "/");
    files.landing = await shot(v, w, theme, "landing");
    await v.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await v.page.waitForSelector(".room-cards .rc-name", { timeout: 8000 });
    files.rooms = await shot(v, w, theme, "rooms");
    await v.ctx.close();

    const A = await visitor(w, theme, "/live/duet");
    const B = await visitor(w, theme, `/live/duet?relay=${encodeURIComponent(stack.second)}`);
    await A.page.waitForSelector(".start-btn");
    await B.page.waitForSelector(".start-btn");
    await A.page.click(".start-btn");
    await wait(300);
    await B.page.click(".start-btn");
    await A.page.waitForSelector(".chat-panel", { state: "visible", timeout: 15000 });
    await B.page.waitForSelector(".chat-panel", { state: "visible", timeout: 15000 });
    await B.page.fill(".chat-form input", "this one is a good song");
    await B.page.press(".chat-form input", "Enter");
    await A.page.waitForTimeout(300);
    files["stranger match"] = await shot(A, w, theme, "stranger match");
    const tab = A.page.locator('button[role="tab"][data-tab="queue"]');
    if (await tab.isVisible().catch(() => false)) await tab.click();
    await A.page.waitForSelector(".omni-input", { state: "visible" });
    await A.page.fill(".omni-input", "night");
    await A.page.waitForSelector(".omni-row");
    await A.page.press(".omni-input", "ArrowDown");
    await A.page.press(".omni-input", "Enter");
    await A.page.waitForFunction(() => window.__noobifyPlayerState?.positionSec > 0.3, null, { timeout: 15000 });
    await wait(1200);
    await A.page.click('.stage-mode-btn[data-mode="visualizer"]');
    await wait(1200);
    files["playing room"] = await shot(A, w, theme, "playing room");
    await A.ctx.close();
    await B.ctx.close();

    await stack.mode({ region: true });
    v = await visitor(w, theme, "/live/duet");
    await v.page.waitForSelector(".start-btn");
    await v.page.click(".start-btn");
    await v.page.waitForSelector(".region-closed", { timeout: 10000 });
    files["region closed"] = await shot(v, w, theme, "region closed");
    await v.ctx.close();
    await stack.stop();
    made[`${w}/${theme}`] = files;
    console.log("done", w, theme);
  }

  // the sheet: a row for each theme, a column for each page, the theme named at the left
  const cellW = w >= 600 ? 384 : 188;
  const cellH = Math.round((cellW * height(w)) / w);
  const label = 96;
  const gap = 6;
  const head = 28;
  const W = label + STATES.length * (cellW + gap);
  const H = head + THEMES.length * (cellH + gap);
  const text = (x, y, s, size = 14) => `<text x="${x}" y="${y}" font-family="DejaVu Sans, sans-serif" font-size="${size}" fill="#ddd">${s}</text>`;
  const svg = Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}"><rect width="100%" height="100%" fill="#222"/>${STATES.map((s, i) => text(label + i * (cellW + gap) + 4, 19, s)).join("")}${THEMES.map((t, r) => text(6, head + r * (cellH + gap) + 22, t)).join("")}</svg>`);
  const layers = [{ input: svg, top: 0, left: 0 }];
  for (let r = 0; r < THEMES.length; r++) {
    for (let c = 0; c < STATES.length; c++) {
      const f = made[`${w}/${THEMES[r]}`]?.[STATES[c]];
      if (!f) continue;
      layers.push({ input: await sharp(f).resize(cellW, cellH, { fit: "fill" }).toBuffer(), top: head + r * (cellH + gap), left: label + c * (cellW + gap) });
    }
  }
  const sheet = path.join(OUT, `sheet-${w}.png`);
  await sharp({ create: { width: W, height: H, channels: 3, background: "#222" } }).composite(layers).png().toFile(sheet);
  console.log("sheet", sheet, `${W}x${H}`);
}
await browser.close();
if (errors.length) console.log(`page errors: ${errors.length}\n${errors.slice(0, 8).join("\n")}`);
process.exit(errors.length ? 1 : 0);
