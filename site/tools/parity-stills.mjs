// The parity stills: Home, Rooms populated, Rooms with the House Radios only, Now Playing on lyrics and on the Aurora,
// at 1440x900, 1280x720 and 375x812, in Midnight and Light. Local only (staging relay, front and site on loopback).
//   PLAYWRIGHT=<module path> CHROMIUM=<binary> STILLS_DIR=<folder> node site/tools/parity-stills.mjs
import { createRequire } from "node:module";
import fs from "node:fs";
import { startStack } from "./flow-stack.mjs";
import { MOCK_YT } from "./mock-yt.mjs";

const pw = createRequire(import.meta.url)(process.env.PLAYWRIGHT || "playwright");
const OUT = process.env.STILLS_DIR || "stills";
const SIZES = [[1440, 900], [1280, 720], [375, 812]];
const THEMES = ["midnight", "light"];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const stack = await startStack();
fs.mkdirSync(OUT, { recursive: true });
let n = 0;
try {
  for (const theme of THEMES) {
    for (const [w, h] of SIZES) {
      const shoot = async (name, url, prep, { rooms = false } = {}) => {
        await stack.mode({ rooms });
        const ctx = await browser.newContext({ viewport: { width: w, height: h }, hasTouch: w < 600, isMobile: w < 600 });
        await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
        await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
        await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
        const page = await ctx.newPage();
        await page.goto(stack.site + url, { waitUntil: "load" });
        await prep?.(page);
        await wait(1200);
        const file = `${OUT}/${theme}-${w}x${h}-${name}.png`;
        await page.screenshot({ path: file });
        n++;
        console.log(file);
        await ctx.close();
      };
      const play = async (page) => {
        await page.waitForSelector(".station-card", { timeout: 10000 });
        await page.locator(".station-card").first().locator("button").click();
        await page.waitForSelector(".now-track", { timeout: 12000 });
        await wait(800);
      };
      await shoot("home", "/");
      await shoot("rooms-populated", "/live/rooms", (p) => p.waitForSelector(".lobby-card", { timeout: 10000 }), { rooms: true });
      await shoot("rooms-radios-only", "/live/rooms", (p) => p.waitForSelector(".lobby-card", { timeout: 10000 }));
      await shoot("playing-lyrics", "/live/radio", async (p) => { await play(p); await p.click('.stage-mode-btn[data-mode="lyrics"]').catch(() => {}); await p.waitForSelector(".lyr-line", { timeout: 8000 }).catch(() => {}); });
      await shoot("playing-aurora", "/live/radio", async (p) => { await play(p); await p.click('.stage-mode-btn[data-mode="visualizer"]'); });
    }
  }
  console.log(`${n} stills`);
} finally {
  await browser.close();
  await stack.stop();
}
