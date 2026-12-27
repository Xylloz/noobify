// A phone keeps every way to react, down to 320 wide: the reactions button stays in the bar, opens the panel, and a
// reaction (and, in stranger matching, a quick-signal chip) really goes out. Also: the bar's title keeps 72px or more
// from 320 up, the bar never runs past the window at 900, 912 and 1099, and the lyric rail is at least 220px wide
// at 900x600 and 900x680 with the sidebar open. Needs PLAYWRIGHT and CHROMIUM.
import { createRequire } from "node:module";
import fs from "node:fs";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";

const pw = createRequire(import.meta.url)(process.env.PLAYWRIGHT || "playwright");
let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) (passed++, console.log("ok  ", what));
  else (failed++, console.error("FAIL", what));
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const STILLS = process.env.STILLS_DIR || "";
if (STILLS) fs.mkdirSync(STILLS, { recursive: true });
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const stack = await startStack();

async function open(w, h, url, { relay = false } = {}) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, hasTouch: w < 600, isMobile: w < 600 });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  const sent = [];
  page.on("websocket", (ws) => ws.on("framesent", (f) => sent.push(String(f.payload))));
  await page.goto(stack.site + url + (relay ? `?relay=${encodeURIComponent(stack.second)}` : ""), { waitUntil: "load" });
  return { ctx, page, sent };
}
const shot = async (page, name) => STILLS && (await page.screenshot({ path: `${STILLS}/${name}.png` }));
const play = async (page) => {
  await page.waitForSelector(".station-card", { timeout: 10000 });
  await page.locator(".station-card").first().locator("button").click();
  await page.waitForSelector(".now-track", { timeout: 12000 });
  await wait(600);
};
async function react(v, tag, { chips = false, shotName = "" } = {}) {
  const { page, sent } = v;
  const btn = page.locator("#live-bar .react-open");
  const here = await btn.count() && (await btn.isVisible());
  check(here, `${tag}: the reactions button is in the bar`);
  if (!here) return;
  const box = await btn.boundingBox();
  check(box && box.width >= 43.5 && box.height >= 43.5 && box.x >= 0 && box.x + box.width <= page.viewportSize().width, `${tag}: it is a 44px target and fully on screen (${box && Math.round(box.width)}x${box && Math.round(box.height)})`);
  await btn.click();
  await page.waitForSelector(".react-pop-in", { state: "visible", timeout: 4000 });
  if (shotName) await shot(page, shotName);
  const before = sent.length;
  await page.locator('.react-pop-in .react-bar [data-react]').nth(4).click();
  await wait(500);
  check(sent.slice(before).some((p) => /"react"/.test(p)), `${tag}: a reaction goes out`);
  if (chips) {
    await page.waitForSelector(".quick-chips .chip-btn", { state: "visible", timeout: 6000 });
    const n = await page.locator(".quick-chips .chip-btn").count();
    const b2 = sent.length;
    await page.locator(".quick-chips .chip-btn").first().click();
    await wait(500);
    check(n === 9 && sent.slice(b2).some((p) => /"chip"/.test(p)), `${tag}: a quick-signal chip goes out (${n} chips)`);
  }
  await page.keyboard.press("Escape");
}

try {
  for (const w of [320, 340, 360, 375]) {
    const h = w === 320 ? 568 : 812;
    // a station
    {
      const v = await open(w, h, "/live/radio");
      await play(v.page);
      await react(v, `${w} House Radio`, { shotName: w === 320 || w === 360 || w === 375 ? `${w}x${h}-reactions-open` : "" });
      await shot(v.page, `${w}x${h}-bar`);
      await v.page.locator('.phone-btn[data-tab="chat"]').click().catch(() => {});
      await wait(500);
      await shot(v.page, `${w}x${h}-chat-sheet`);
      await v.ctx.close();
    }
    // a public room
    {
      const v = await open(w, h, "/live/rooms");
      await v.page.click(".lobby-host");
      await v.page.fill("#create-room-title", "Reaction Room");
      await v.page.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
      await v.page.locator(".room-topbar h1").waitFor({ state: "visible" });
      await wait(600);
      await react(v, `${w} public room`);
      await v.ctx.close();
    }
  }

  // stranger matching: one match, the phone window resized through each width
  {
    const a = await open(375, 812, "/live/duet");
    const b = await open(1280, 800, "/live/duet", { relay: true });
    await a.page.waitForSelector(".start-btn");
    await b.page.waitForSelector(".start-btn");
    await a.page.click(".start-btn");
    await wait(300);
    await b.page.click(".start-btn");
    await a.page.waitForSelector(".chat-panel", { state: "attached", timeout: 20000 });
    await wait(800);
    for (const w of [375, 360, 340, 320]) {
      await a.page.setViewportSize({ width: w, height: w === 320 ? 568 : 812 });
      await wait(500);
      await react(a, `${w} stranger matching`, { chips: true });
    }
    await a.ctx.close();
    await b.ctx.close();
  }

  // the bar's title from 320 to 375 (an empty room has no cover and no sound pill)
  for (const w of [320, 341, 355, 360, 369, 375]) {
    const v = await open(w, 700, "/live/rooms");
    await v.page.click(".lobby-host");
    await v.page.fill("#create-room-title", "Bar Room");
    await v.page.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await v.page.locator(".room-topbar h1").waitFor({ state: "visible" });
    await wait(500);
    const tw = await v.page.evaluate(() => document.querySelector("#live-bar .now-track").getBoundingClientRect().width);
    check(tw >= 72, `${w}: the bar title is ${Math.round(tw)}px (72 or more)`);
    await v.ctx.close();
  }

  // the bar never runs past the window at 900, 912 and 1099
  for (const w of [900, 912, 1099]) {
    const v = await open(w, 760, "/live/rooms");
    await v.page.click(".lobby-host");
    await v.page.fill("#create-room-title", "Wide Bar");
    await v.page.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await v.page.locator(".room-topbar h1").waitFor({ state: "visible" });
    await wait(500);
    const m = await v.page.evaluate(() => {
      const bar = document.querySelector("#live-bar").getBoundingClientRect();
      const over = [...document.querySelectorAll("#live-bar button, #live-bar input")].filter((e) => e.offsetParent && e.getBoundingClientRect().right > bar.right + 0.5).map((e) => e.className.split(" ")[0] || e.tagName);
      return { over, sw: document.documentElement.scrollWidth - innerWidth, vol: !!document.querySelector(".volume-wrap > span:last-child") && getComputedStyle(document.querySelector(".volume-wrap > span:last-child")).display };
    });
    check(m.over.length === 0 && m.sw <= 0, `${w}: nothing in the bar runs past it (${m.over.join(",") || "ok"}, scroll ${m.sw})`);
    await v.ctx.close();
  }

  // the lyric rail with the sidebar open on a short window
  for (const [w, h] of [[900, 600], [900, 680]]) {
    const v = await open(w, h, "/live/radio");
    await play(v.page);
    await v.page.click('.stage-mode-btn[data-mode="lyrics"]');
    await v.page.waitForSelector(".lyr-line", { timeout: 8000 });
    await wait(1200);
    const m = await v.page.evaluate(() => { const r = document.querySelector(".stage-lyrics-layer").getBoundingClientRect(); const s = document.querySelector(".stage-player-slot").getBoundingClientRect(); return { rw: r.width, rh: r.height, sw: s.width, sh: s.height }; });
    check(m.rw >= 220 && m.rh >= 160, `${w}x${h}: the lyric rail is ${Math.round(m.rw)}x${Math.round(m.rh)} (220 wide and 160 high or more)`);
    check(Math.abs(m.sw / m.sh / (16 / 9) - 1) <= 0.05 && m.sh >= 199, `${w}x${h}: the video is still 16:9 and 200 high (${Math.round(m.sw)}x${Math.round(m.sh)})`);
    await shot(v.page, `${w}x${h}-sidebar-open-lyrics`);
    await v.ctx.close();
  }
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`test-live-reactions: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
