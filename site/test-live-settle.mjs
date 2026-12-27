// The match moment settles into the room: the cover and the two names glide to their places.
// This proves it in a real browser: the pieces really have running animations when the match
// settles (and none with reduced motion), and, with OUT=/path set, records the move itself by
// stepping those animations (pause, set currentTime) at 0, 80, 160, 240, 320 and 400 ms,
// computer and phone.
//   PLAYWRIGHT=/path/to/playwright node site/test-live-settle.mjs

import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { serve } from "./tools/serve.mjs";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");
const OUT = process.env.OUT || "";
if (OUT) fs.mkdirSync(OUT, { recursive: true });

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

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

function pickFreePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.once("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const p = s.address().port;
      s.close(() => resolve(p));
    });
  });
}

async function startStagingRelay(origin) {
  const child = spawn(
    process.execPath,
    [path.join(process.env.FLOW_RELAY_DIR || path.join(REPO, "relay"), "node", "staging.mjs"), "--port", "0", "--chat", "--second-address", "--origin", origin],
    { stdio: ["ignore", "pipe", "pipe"], windowsHide: true },
  );
  let out = "";
  let errOut = "";
  child.stderr.on("data", (d) => (errOut += d));
  const port = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`staging start timeout: ${errOut}`)), 20_000);
    child.stdout.on("data", (d) => {
      out += d;
      const m = out.match(/staging relay on http:\/\/127\.0\.0\.1:(\d+)/);
      if (m && /second stranger: http:\/\/127\.0\.0\.2:/.test(out)) {
        clearTimeout(timer);
        resolve(Number(m[1]));
      }
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`staging exited early (${code}): ${errOut}`));
    });
  });
  return {
    port,
    async stop() {
      const done = new Promise((r) => child.once("exit", r));
      child.kill("SIGTERM");
      await Promise.race([done, wait(10_000).then(() => child.kill("SIGKILL"))]);
    },
  };
}


const STEPS = [0, 80, 160, 240, 320, 400];

// Watches for the ghosts the settle adds, and (when asked) holds their animations still so they can be stepped.
const WATCH = (hold) => `(() => {
  window.__settle = { ghosts: 0, anims: 0, running: 0, maxMs: 0 };
  new MutationObserver((list) => {
    for (const m of list) for (const n of m.addedNodes) {
      if (!(n instanceof Element) || !n.classList.contains("ghost")) continue;
      const s = window.__settle;
      s.ghosts++;
      for (const a of n.getAnimations()) {
        s.anims++;
        if (a.playState === "running" || a.playState === "pending") s.running++;
        s.maxMs = Math.max(s.maxMs, Number(a.effect.getComputedTiming().duration));
        ${hold ? "a.pause();" : ""}
      }
    }
  }).observe(document, { childList: true, subtree: true });
})();`;

let runs = 0;
// There is one pool, and it never pairs the same two addresses twice in a row: every run after the first gets a relay of its own.
async function freshRelay() {
  if (runs++ === 0) return;
  await stopAll();
  await startAll();
  runs = 1;
}
async function match(browser, { reduced, hold, vp, label, breakAnimate = false }) {
  await freshRelay();
  const mk = async (name, relayHost) => {
    const ctx = await browser.newContext({ viewport: vp, reducedMotion: reduced ? "reduce" : "no-preference" });
    const page = await ctx.newPage();
    if (name === "A") {
      if (breakAnimate) await page.addInitScript("Element.prototype.animate = function () { throw new Error('animate refused'); };");
      await page.addInitScript(WATCH(hold));
    }
    await page.goto(`${SITE}/live/duet${relayHost ? `?relay=${encodeURIComponent(relayHost)}` : ""}`, { waitUntil: "domcontentloaded" });
    await page.locator(".start-btn").waitFor({ state: "visible", timeout: 10_000 });
    return { ctx, page };
  };
  const A = await mk("A");
  const B = await mk("B", RELAY_2);
  await A.page.locator(".start-btn").click();
  await A.page.locator(".wait-card").waitFor({ state: "visible", timeout: 10_000 });
  await B.page.locator(".start-btn").click();
  const frames = [];
  if (hold && !reduced) {
    await A.page.waitForFunction(() => window.__settle.ghosts > 0, null, { timeout: 20_000 }).catch(() => {});
    for (const t of STEPS) {
      await A.page.evaluate((ms) => { for (const g of document.querySelectorAll(".ghost")) for (const a of g.getAnimations()) { a.pause(); a.currentTime = ms; } }, t);
      await A.page.waitForTimeout(60);
      if (OUT) {
        const file = path.join(OUT, `move-${label}-${String(t).padStart(3, "0")}.png`);
        await A.page.screenshot({ path: file });
        frames.push(file);
      }
    }
    await A.page.evaluate(() => { for (const g of document.querySelectorAll(".ghost")) for (const a of g.getAnimations()) a.play(); });
  }
  await A.page.locator(".room-topbar").waitFor({ state: "attached", timeout: 25_000 });
  await A.page.waitForTimeout(900);
  const seen = await A.page.evaluate(() => ({ ...window.__settle, ghostsLeft: document.querySelectorAll(".ghost").length, hiddenLeft: [...document.querySelectorAll("#live-app [style*='visibility']")].filter((e) => e.style.visibility === "hidden").length }));
  await A.ctx.close();
  await B.ctx.close();
  return seen;
}

// A match whose move is held still part-way, so something can happen to it mid-move.
async function heldMatch(browser, vp) {
  await freshRelay();
  const open = async (relayHost, watch) => {
    const ctx = await browser.newContext({ viewport: vp });
    const page = await ctx.newPage();
    if (watch) await page.addInitScript(WATCH(true));
    await page.goto(`${SITE}/live/duet${relayHost ? `?relay=${encodeURIComponent(relayHost)}` : ""}`, { waitUntil: "domcontentloaded" });
    await page.locator(".start-btn").waitFor({ state: "visible", timeout: 10_000 });
    return { ctx, page };
  };
  const A = await open(null, true);
  const B = await open(RELAY_2, false);
  await A.page.locator(".start-btn").click();
  await A.page.locator(".wait-card").waitFor({ state: "visible", timeout: 10_000 });
  await B.page.locator(".start-btn").click();
  await A.page.waitForFunction(() => window.__settle.ghosts > 0, null, { timeout: 20_000 });
  await A.page.evaluate(() => { for (const g of document.querySelectorAll(".ghost")) for (const a of g.getAnimations()) { a.pause(); a.currentTime = 200; } });
  const state = () => A.page.evaluate(() => ({ ghosts: document.querySelectorAll(".ghost").length, hidden: [...document.querySelectorAll("[style*='visibility']")].filter((e) => e.style.visibility === "hidden").length }));
  return { A, B, state, close: async () => { await A.ctx.close(); await B.ctx.close(); } };
}

let SITE, RELAY_2, relay, siteSrv;
// A fresh relay and site: the relay does not match the same two strangers twice, so each group of runs gets its own.
async function startAll() {
  const sitePort = await pickFreePort();
  SITE = `http://localhost:${sitePort}`;
  relay = await startStagingRelay(SITE);
  RELAY_2 = `http://127.0.0.2:${relay.port}`;
  siteSrv = await serve(sitePort, { stagingRelay: `http://127.0.0.1:${relay.port}` });
  runs = 0;
}
async function stopAll() {
  siteSrv.close();
  await relay.stop();
}
await startAll();
const browser = await pw.chromium.launch({ ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}), args: ["--num-raster-threads=4"] });
try {
  const sizes = [["computer", { width: 1440, height: 900 }], ["phone", { width: 390, height: 844 }]];
  for (const [label, vp] of sizes) {
    const on = await match(browser, { reduced: false, hold: true, vp, label });
    check(on.ghosts >= 2 && on.anims >= 2 && on.running >= 2, `${label}: when the match settles the pieces have running animations (${JSON.stringify(on)})`);
    check(on.maxMs > 0 && on.maxMs < 600, `${label}: the move takes under 600 ms (${on.maxMs} ms)`);
    check(on.ghostsLeft === 0 && on.hiddenLeft === 0, `${label}: after the move nothing is left behind or hidden (${on.ghostsLeft} copies, ${on.hiddenLeft} hidden)`);
    const off = await match(browser, { reduced: true, hold: false, vp, label: label + "-reduced" });
    check(off.ghosts === 0 && off.anims === 0 && off.ghostsLeft === 0 && off.hiddenLeft === 0, `${label}: with reduced motion nothing animates and the room still opens (${JSON.stringify(off)})`);
  }

  // ---- the move can be stopped: nothing is left over the next screen, nothing stays hidden
  await stopAll();
  await startAll();
  {
    const vp = { width: 1440, height: 900 };
    let h = await heldMatch(browser, vp);
    check((await h.state()).ghosts >= 2, "mid-move: the copies are in flight");
    await h.A.page.locator('button[aria-label="Leave room"]').first().click();
    let s = await h.state();
    check(s.ghosts === 0 && s.hidden === 0, `Leave mid-move: the copies are gone and nothing stays hidden (${JSON.stringify(s)})`);
    await h.close();

    h = await heldMatch(browser, vp);
    await h.A.page.locator('button[aria-label="Next stranger"]').first().click();
    s = await h.state();
    check(s.ghosts === 0 && s.hidden === 0, `Next stranger mid-move: the copies are gone and nothing stays hidden (${JSON.stringify(s)})`);
    await h.close();

    h = await heldMatch(browser, vp);
    await h.A.page.evaluate(() => { Object.defineProperty(document, "hidden", { configurable: true, get: () => true }); document.dispatchEvent(new Event("visibilitychange")); });
    s = await h.state();
    check(s.ghosts === 0 && s.hidden === 0, `Tab hidden mid-move: the move ends and nothing stays hidden (${JSON.stringify(s)})`);
    await h.close();

    const thrown = await match(browser, { reduced: false, hold: false, vp, label: "throw", breakAnimate: true });
    check(thrown.ghosts >= 1 && thrown.ghostsLeft === 0 && thrown.hiddenLeft === 0, `animate() throws: no copy stays and the real part is not hidden (${JSON.stringify(thrown)})`);
  }

  // ---- the module itself: two moves in a row, and the player on screen
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const page = await ctx.newPage();
    await page.goto(`${SITE}/live/duet`, { waitUntil: "domcontentloaded" });
    await page.locator(".start-btn").waitFor({ state: "visible", timeout: 10_000 });
    const r = await page.evaluate(async () => {
      const { settle, snapshot, cancelSettle } = await import("/js/live/settle.js");
      const mk = (x) => { const d = document.createElement("div"); d.textContent = "x"; Object.assign(d.style, { position: "fixed", left: x + "px", top: "300px", width: "60px", height: "30px" }); document.body.appendChild(d); return d; };
      const target = mk(700), src = mk(100), src2 = mk(200);
      const first = settle([{ from: snapshot(src), to: target }]);
      const second = settle([{ from: snapshot(src2), to: target }]); // same target, straight away
      await new Promise((r) => setTimeout(r, 250));
      const midHidden = target.style.visibility === "hidden"; // the second move still holds it
      const midGhosts = document.querySelectorAll(".ghost").length;
      await Promise.all([first, second]);
      const out = { midHidden, midGhosts, endHidden: target.style.visibility === "hidden", endGhosts: document.querySelectorAll(".ghost").length };
      // cancel stops one in flight
      settle([{ from: snapshot(src), to: target }]);
      const before = document.querySelectorAll(".ghost").length;
      cancelSettle();
      out.cancel = { before, after: document.querySelectorAll(".ghost").length, hidden: target.style.visibility === "hidden" };
      // the player already showing: no move starts
      const host = document.createElement("div"); host.className = "player-frame-host"; host.style.width = "100px"; host.style.height = "60px"; host.appendChild(document.createElement("iframe")); document.body.appendChild(host);
      await settle([{ from: snapshot(src), to: target }]);
      out.withPlayer = { ghosts: document.querySelectorAll(".ghost").length, hidden: target.style.visibility === "hidden" };
      // the player revealing ends a move in flight
      host.classList.add("is-loading");
      settle([{ from: snapshot(src), to: target }]);
      const { SyncPlayer } = await import("/js/live/player.js");
      const fake = { ytError: false, ytUnavailable: false, now: { track: { yt_id: "x" } }, frameHost: host, fallbackEl: document.createElement("div"), _syncFrameSize() {}, _syncPlay() {}, applyNow() {} };
      try { SyncPlayer.prototype._revealVideoFrame.call(fake); } catch {}
      out.reveal = { ghosts: document.querySelectorAll(".ghost").length, hidden: target.style.visibility === "hidden" };
      return out;
    });
    check(r.midGhosts === 1 && r.midHidden && !r.endHidden && r.endGhosts === 0, `Two moves in a row on one target: one copy, the target stays hidden until the last lands, then shows (${JSON.stringify({ midGhosts: r.midGhosts, midHidden: r.midHidden, endHidden: r.endHidden, endGhosts: r.endGhosts })})`);
    check(r.cancel.before === 1 && r.cancel.after === 0 && !r.cancel.hidden, `cancelSettle(): the copy goes and the target shows (${JSON.stringify(r.cancel)})`);
    check(r.withPlayer.ghosts === 0 && !r.withPlayer.hidden, `With the player already visible no move starts (${JSON.stringify(r.withPlayer)})`);
    check(r.reveal.ghosts === 0 && !r.reveal.hidden, `Revealing the player ends a move in flight (${JSON.stringify(r.reveal)})`);
    await ctx.close();
  }
} finally {
  await browser.close();
  await stopAll();
}
console.log(`test-live-settle: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
