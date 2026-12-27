// The room fits the window: at six sizes, in a House Radio station, a public room and a duet
// (the real staging relay, two browsers for the duet), the page never scrolls, the video is at
// least 200 x 200 with nothing drawn over it, and with a phone keyboard up the message field
// stays on screen. Also the side tile: open on a computer, folds to a rail and remembers it,
// a sheet on a phone.
//   PLAYWRIGHT=/path/to/playwright node site/test-live-frame.mjs
import { spawn } from "node:child_process";
import net from "node:net";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { serve } from "./tools/serve.mjs";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");
const SIZES = [
  [1440, 900],
  [1280, 720],
  [1024, 768],
  [844, 390],
  [390, 844],
  [375, 667],
  [360, 640],
];

let failed = 0;
let passed = 0;
const check = (ok, what) => {
  if (ok) passed++;
  else failed++;
  console.log(ok ? "ok  " : "FAIL", what);
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const pickFreePort = () =>
  new Promise((resolve, reject) => {
    const s = net.createServer();
    s.once("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const p = s.address().port;
      s.close(() => resolve(p));
    });
  });

async function startRelay(origin) {
  const child = spawn(process.execPath, [path.join(process.env.FLOW_RELAY_DIR || path.join(REPO, "relay"), "node", "staging.mjs"), "--port", "0", "--chat", "--second-address", "--origin", origin], { stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
  let out = "";
  const port = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("relay start timeout")), 20_000);
    child.stdout.on("data", (d) => {
      out += d;
      const m = out.match(/staging relay on http:\/\/127\.0\.0\.1:(\d+)/);
      if (m && /second stranger: http:\/\/127\.0\.0\.2:/.test(out)) {
        clearTimeout(timer);
        resolve(Number(m[1]));
      }
    });
    child.once("exit", (c) => reject(new Error(`relay exited ${c}`)));
  });
  return { port, stop: () => child.kill("SIGTERM") };
}

async function waitFor(page, fn, ms = 20_000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await page.evaluate(fn).catch(() => false)) return true;
    await wait(120);
  }
  throw new Error("timed out waiting");
}

// What the window shows of the room: scroll, the video's size, whatever is on top of the video.
const MEASURE = () => {
  // the stage frame is the video area (the player sits inside it, or the starter songs do while nothing plays)
  const stage = document.querySelector(".stage-frame") || document.querySelector(".player-stage");
  const v = stage?.getBoundingClientRect();
  const out = { scrollY: document.documentElement.scrollHeight - innerHeight, scrollX: document.documentElement.scrollWidth - innerWidth, bodyScroll: document.body.scrollHeight - innerHeight };
  const top = document.querySelector("header.top");
  const cut = [];
  if (top) {
    if (top.scrollWidth > top.clientWidth + 1) cut.push("header scrolls");
    for (const c of top.querySelectorAll("a, button, summary, .staging-banner, .brand")) {
      if (c.closest("details:not([open]) > :not(summary)")) continue;
      const r = c.getBoundingClientRect();
      if (r.width && (r.left < -0.5 || r.right > innerWidth + 0.5)) cut.push(`${c.tagName.toLowerCase()}.${String(c.className).split(" ")[0] || c.textContent.trim().slice(0, 12)}`);
    }
  }
  out.cut = cut;
  if (!v) return { ...out, video: null };
  out.video = { w: Math.round(v.width), h: Math.round(v.height), top: Math.round(v.top), bottom: Math.round(v.bottom), inside: v.top >= 0 && v.bottom <= innerHeight && v.left >= -1 && v.right <= innerWidth + 1 };
  const over = [];
  for (const [fx, fy] of [[0.1, 0.1], [0.9, 0.1], [0.5, 0.5], [0.1, 0.9], [0.9, 0.9]]) {
    const x = v.left + v.width * fx;
    const y = v.top + v.height * fy;
    const top = document.elementFromPoint(x, y);
    if (top && !stage.contains(top) && !top.closest(".tap-sound-pill")) over.push(`${top.tagName.toLowerCase()}.${String(top.className).split(" ")[0]}`);
  }
  out.over = over;
  return out;
};

async function checkRoom(page, label, [w, h]) {
  await page.setViewportSize({ width: w, height: h });
  await wait(450);
  const m = await page.evaluate(MEASURE);
  check(m.scrollY <= 0 && m.scrollX <= 0 && m.bodyScroll <= 0, `${label} ${w}x${h}: the page does not scroll (${m.scrollY}, ${m.scrollX})`);
  check(m.video && m.video.w >= 200 && m.video.h >= 200 && m.video.inside, `${label} ${w}x${h}: the video is ${m.video?.w}x${m.video?.h} (200x200 or more) and fully on screen`);
  check(m.cut.length === 0, `${label} ${w}x${h}: nothing in the header is cut off (${m.cut.join(", ")})`);
  check(m.over && m.over.length === 0, `${label} ${w}x${h}: nothing is drawn over the video (${(m.over || []).join(", ")})`);
}

const sitePort = await pickFreePort();
const SITE = `http://127.0.0.1:${sitePort}`;
const relay = await startRelay(SITE);
const R1 = `http://127.0.0.1:${relay.port}`;
const R2 = `http://127.0.0.2:${relay.port}`;
const siteSrv = await serve(sitePort, { stagingRelay: R1 });
const browser = await pw.chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});
const noYouTube = (ctx) => ctx.route(/youtube\.com\/iframe_api/, (r) => r.abort());

try {
  // ---- a station, a public room
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await noYouTube(ctx);
    const page = await ctx.newPage();
    await page.goto(`${SITE}/live/radio`, { waitUntil: "domcontentloaded" });
    await page.locator(".station-card button").first().click();
    await page.locator(".room-topbar h1").waitFor({ state: "visible" });
    await waitFor(page, () => (document.querySelector(".now-track")?.textContent || "").length > 0 && document.querySelector(".now-track").textContent !== "Waiting for music");
    for (const size of SIZES) await checkRoom(page, "House Radio", size);

    // the side tile: open, folds to a rail, remembers; a sheet on a phone
    await page.setViewportSize({ width: 1440, height: 900 });
    await wait(300);
    const open = await page.evaluate(() => ({ side: Math.round(document.querySelector(".side").getBoundingClientRect().width), folded: document.querySelector(".side").classList.contains("is-folded") }));
    check(!open.folded && open.side >= 300, `side tile is open on a computer by default (${open.side}px)`);
    await page.locator(".fold-btn").click();
    await wait(200);
    const folded = await page.evaluate(() => ({ side: Math.round(document.querySelector(".side").getBoundingClientRect().width), saved: localStorage.getItem("noobify-live-side") }));
    check(folded.side <= 64 && folded.saved === "folded", `side tile folds to a rail and the choice is saved (${folded.side}px, ${folded.saved})`);
    await page.reload({ waitUntil: "domcontentloaded" });
    await page.locator(".station-card button").first().click();
    await page.locator(".room-topbar h1").waitFor({ state: "visible" });
    const kept = await page.evaluate(() => document.querySelector(".side").classList.contains("is-folded"));
    check(kept, "the folded side tile is remembered in the next room");
    await page.locator('.side-rail button[data-tab="chat"]').click();
    const reopened = await page.evaluate(() => !document.querySelector(".side").classList.contains("is-folded"));
    check(reopened, "a rail button opens the side tile on its tab");
    await page.evaluate(() => localStorage.removeItem("noobify-live-side"));
    await ctx.close();
  }
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await noYouTube(ctx);
    const page = await ctx.newPage();
    await page.goto(`${SITE}/live/rooms`, { waitUntil: "domcontentloaded" });
    await page.click(".lobby-host");
    await page.fill("#create-room-title", "Frame Proof Room");
    await page.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await page.locator(".room-topbar h1").waitFor({ state: "visible" });
    for (const size of SIZES) await checkRoom(page, "Public room", size);

    // a phone keyboard: the layout viewport gets shorter and the message field stays in view
    await page.setViewportSize({ width: 390, height: 844 });
    await wait(300);
    await page.locator('.phone-btn[data-tab="chat"]').click();
    await page.setViewportSize({ width: 390, height: 844 - 330 });
    await page.locator(".chat-form input").focus().catch(() => {});
    await wait(500);
    const kb = await page.evaluate(() => {
      const f = document.querySelector(".chat-form input")?.getBoundingClientRect();
      return f ? { ok: f.top >= 0 && f.bottom <= innerHeight, bottom: Math.round(f.bottom), h: innerHeight, scroll: document.documentElement.scrollHeight - innerHeight } : null;
    });
    check(kb && kb.ok && kb.scroll <= 0, `phone keyboard open: the message field stays on screen (${JSON.stringify(kb)})`);
    await ctx.close();
  }
  // ---- the front pages: the header is whole at every size
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await noYouTube(ctx);
    const page = await ctx.newPage();
    for (const route of ["/live/", "/live/duet", "/live/radio", "/live/rooms"]) {
      await page.goto(`${SITE}${route}`, { waitUntil: "domcontentloaded" });
      await page.locator("#live-app").waitFor({ state: "visible" });
      for (const [w, h] of SIZES) {
        await page.setViewportSize({ width: w, height: h });
        await wait(250);
        const m = await page.evaluate(MEASURE);
        check(m.cut.length === 0 && m.scrollX <= 0, `${route} ${w}x${h}: header whole, no sideways scroll (${m.cut.join(", ")})`);
      }
    }
    await ctx.close();
  }
  // ---- a duet
  {
    const ca = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const cb = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await noYouTube(ca);
    await noYouTube(cb);
    const A = await ca.newPage();
    const B = await cb.newPage();
    await A.goto(`${SITE}/live/duet`, { waitUntil: "domcontentloaded" });
    await B.goto(`${SITE}/live/duet?relay=${encodeURIComponent(R2)}`, { waitUntil: "domcontentloaded" });
    await A.locator(".start-btn").click();
    await B.locator(".start-btn").click();
    await A.locator(".room-topbar h1").waitFor({ state: "attached", timeout: 25_000 });
    await A.locator(".chat-panel").waitFor({ state: "visible", timeout: 25_000 });
    // a song on, so there is a video (the one search box: type, take the first row)
    await A.locator('button[role="tab"][data-tab="queue"]').click();
    await A.locator(".omni-input").fill("nightvision");
    await A.locator(".omni-row").first().waitFor({ state: "visible", timeout: 8000 });
    await A.locator(".omni-input").press("ArrowDown");
    await A.locator(".omni-input").press("Enter");
    await waitFor(A, () => (document.querySelector(".now-track")?.textContent || "").length > 0 && document.querySelector(".now-track").textContent !== "Waiting for music");
    for (const size of SIZES) await checkRoom(A, "Duet", size);
    const strip = await A.evaluate(() => ({ turn: Boolean(document.querySelector(".turn")), people: document.querySelectorAll(".turn .who2").length, go: Boolean(document.querySelector(".turn .turn-go")) }));
    check(strip.turn && strip.people === 2 && strip.go, "duet room has the one-line turn strip: both people and Pick a song");
    await ca.close();
    await cb.close();
  }
} finally {
  await browser.close();
  siteSrv.close();
  relay.stop();
}
console.log(`\ntest-live-frame: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
