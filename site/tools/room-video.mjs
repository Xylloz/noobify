// A short film of a playing room: two strangers matched, a song playing, the visualizer, then the lyrics.
// Local only (staging relay, its front and the site on loopback ports). Needs ffmpeg.
//   PLAYWRIGHT=<module path> CHROMIUM=<binary> VIDEO_OUT=<file.mp4> node site/tools/room-video.mjs
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { startStack } from "./flow-stack.mjs";
import { MOCK_YT } from "./mock-yt.mjs";

const pw = createRequire(import.meta.url)(process.env.PLAYWRIGHT || "playwright");
const OUT = process.env.VIDEO_OUT || "room.mp4";
const W = 1280;
const H = 720;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "room-video-"));
const stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
async function visitor(url, record) {
  const ctx = await browser.newContext({ viewport: { width: W, height: H }, ...(record ? { recordVideo: { dir, size: { width: W, height: H } } } : {}) });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  await page.goto(`${stack.site}${url}`, { waitUntil: "domcontentloaded" });
  return { ctx, page };
}
const B = await visitor(`/live/duet?relay=${encodeURIComponent(stack.second)}`, false);
const A = await visitor("/live/duet", true);
await A.page.waitForSelector(".start-btn");
await B.page.waitForSelector(".start-btn");
await A.page.click(".start-btn");
await wait(300);
await B.page.click(".start-btn");
await A.page.waitForSelector(".chat-panel", { state: "visible", timeout: 15000 });
const tab = A.page.locator('button[role="tab"][data-tab="queue"]');
if (await tab.isVisible().catch(() => false)) await tab.click();
await A.page.waitForSelector(".omni-input", { state: "visible" });
await A.page.fill(".omni-input", "night");
await A.page.waitForSelector(".omni-row", { timeout: 8000 });
await A.page.press(".omni-input", "ArrowDown");
await A.page.press(".omni-input", "Enter");
await A.page.waitForFunction(() => window.__noobifyPlayerState?.positionSec > 0.3, null, { timeout: 15000 });
await A.page.click('.stage-mode-btn[data-mode="visualizer"]');
await wait(5000);
await A.page.click('.stage-mode-btn[data-mode="lyrics"]');
await wait(5000);
const video = A.page.video();
await A.ctx.close();
const webm = await video.path();
await B.ctx.close();
await browser.close();
await stack.stop();
execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-sseof", "-10", "-i", webm, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-r", "30", OUT]);
fs.rmSync(dir, { recursive: true, force: true });
console.log("wrote", OUT);
process.exit(0);
