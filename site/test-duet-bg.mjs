// Quiet moving background on the Two Strangers page (/live/duet):
// - draws inside #live-app (never on document.body or #top), zero layout shift (CLS === 0);
// - follows the active colour theme (tokens --viz-1..3 across themes);
// - breathes slowly when silent and reacts to sound (setPlaying(true));
// - keeps WCAG AA (>= 4.5:1) over its brightest moment behind every visible text line on Midnight & Light;
// - rests on one still frame with prefers-reduced-motion: reduce (0 rAF frames);
// - draws 0 frames when document.hidden is true and resumes on visible;
// - stays under 2 ms script time/frame on a middle-class phone profile (390x844, 4x CPU throttle);
// - page remains fully usable with 0 errors when bgviz.js is blocked or canvas 2D is unavailable.
//   PLAYWRIGHT=<path> SHARP=<path> node site/test-duet-bg.mjs
import { createRequire } from "node:module";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";

const req = createRequire(import.meta.url);
const pw = req(process.env.PLAYWRIGHT || "playwright");
const sharp = req(process.env.SHARP || "sharp");

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) (passed++, console.log("ok  ", what));
  else (failed++, console.error("FAIL", what));
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const lum = (r, g, b) => {
  const f = (v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.7152 * 0 + 0.0722 * f(b);
};

const stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox", "--mute-audio"] });
const errors = [];

async function newCtx(opts = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 720 }, ...opts });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  return ctx;
}

async function openDuet(ctx) {
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript(() => {
    window.__cls = 0;
    try {
      new PerformanceObserver((list) => {
        for (const e of list.getEntries()) if (!e.hadRecentInput) window.__cls += e.value;
      }).observe({ type: "layout-shift", buffered: true });
    } catch {}
  });
  await page.goto(`${stack.site}/live/duet`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector(".start-btn", { timeout: 10000 });
  return page;
}

try {
  // ---- 1. Mounts inside #live-app, follows themes, reacts to sound vs slow breath, CLS = 0 ----
  {
    const ctx = await newCtx();
    const page = await openDuet(ctx);
    await page.waitForFunction(() => window.__noobifyBg?.stats().frames >= 8, null, { timeout: 10000 });
    const info = await page.evaluate(() => {
      const c = document.querySelector("canvas.bg-aurora");
      const app = document.getElementById("live-app");
      const top = document.getElementById("top");
      const st = window.__noobifyBg.stats();
      const cs = c ? getComputedStyle(c) : null;
      return {
        count: document.querySelectorAll("canvas.bg-aurora").length,
        inApp: Boolean(c && app?.contains(c)),
        inBodyDirect: Boolean(c && c.parentNode === document.body),
        inTop: Boolean(c && top?.contains(c)),
        pe: cs?.pointerEvents,
        ariaHidden: c?.getAttribute("aria-hidden"),
        mode: st.mode,
        cls: window.__cls,
      };
    });
    check(
      info.count === 1 && info.inApp && !info.inBodyDirect && !info.inTop && info.pe === "none" && info.ariaHidden === "true" && info.mode === "strangers",
      `quiet background mounted in #live-app (not body/#top) in strangers mode (${JSON.stringify(info)})`,
    );
    check(info.cls === 0, `zero layout shift on /live/duet (CLS=${info.cls})`);

    // Theme following: switch midnight -> ember and verify rendered canvas pixel colour shifts
    const sampleCanvasRgb = () =>
      page.evaluate(() => {
        const c = document.querySelector("canvas.bg-aurora");
        const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
        let r = 0, g = 0, b = 0, n = 0;
        for (let i = 0; i < d.length; i += 4) {
          if (d[i + 3] > 20) {
            r += d[i]; g += d[i + 1]; b += d[i + 2]; n++;
          }
        }
        return n ? [Math.round(r / n), Math.round(g / n), Math.round(b / n), n] : [0, 0, 0, 0];
      });
    const midRgb = await sampleCanvasRgb();
    await page.evaluate(() => document.documentElement.setAttribute("data-theme", "ember"));
    await wait(250);
    const emberRgb = await sampleCanvasRgb();
    check(
      midRgb[3] > 500 && emberRgb[3] > 500 && midRgb[2] > midRgb[0] && emberRgb[0] > emberRgb[2],
      `follows colour theme: midnight blue (${midRgb.slice(0, 3).join(",")}) -> ember warm (${emberRgb.slice(0, 3).join(",")})`,
    );

    // Sound reactivity: silent breathing energy < playing energy
    await page.evaluate(() => document.documentElement.setAttribute("data-theme", "midnight"));
    await page.evaluate(() => window.__noobifyBg.setPlaying(false));
    await wait(1200);
    const silent = await page.evaluate(() => window.__noobifyBg.stats());
    await page.evaluate(() => window.__noobifyBg.setPlaying(true, { bpm: 120, beatAtSec: performance.now() / 1000 }));
    await wait(900);
    const loud = await page.evaluate(() => window.__noobifyBg.stats());
    check(
      silent.energy < 0.35 && loud.energy > silent.energy + 0.15,
      `breathes slowly when silent (energy ${silent.energy?.toFixed(2)}) and reacts when sound plays (${loud.energy?.toFixed(2)})`,
    );
    await ctx.close();
  }

  // ---- 2. Hidden tab pauses (0 frames) & reduced motion renders 1 still frame (0 rAF) ----
  {
    const ctx = await newCtx();
    const page = await openDuet(ctx);
    await page.waitForFunction(() => window.__noobifyBg?.stats().frames >= 5, null, { timeout: 10000 });
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await wait(150);
    const f1 = await page.evaluate(() => window.__noobifyBg.stats().frames);
    await wait(800);
    const f2 = await page.evaluate(() => window.__noobifyBg.stats().frames);
    check(f2 === f1, `paused when tab hidden: 0 frames in 0.8s (${f1} -> ${f2})`);
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await wait(400);
    const f3 = await page.evaluate(() => window.__noobifyBg.stats().frames);
    check(f3 > f2, `resumes when tab becomes visible (${f2} -> ${f3})`);
    await ctx.close();

    const rctx = await newCtx({ reducedMotion: "reduce" });
    const rp = await openDuet(rctx);
    await rp.waitForFunction(() => Boolean(window.__noobifyBg), null, { timeout: 10000 });
    await wait(800);
    const r = await rp.evaluate(() => {
      const c = document.querySelector("canvas.bg-aurora");
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let lit = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i] > 0) lit++;
      return { frames: window.__noobifyBg.stats().frames, lit };
    });
    check(r.frames === 0 && r.lit > 500, `reduced motion: 0 animation frames, 1 still picture (${r.frames} frames, ${r.lit} lit px)`);
    await rctx.close();
  }

  // ---- 3. Middle-class phone profile (390x844, 4x CPU throttle): < 2 ms script time/frame ----
  {
    const ctx = await newCtx({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
    const page = await openDuet(ctx);
    const cdp = await ctx.newCDPSession(page);
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: 4 });
    await page.waitForFunction(() => window.__noobifyBg?.stats().frames >= 10, null, { timeout: 10000 });
    await page.evaluate(() => window.__noobifyBg.setPlaying(true, { bpm: 124, beatAtSec: performance.now() / 1000 }));
    await wait(2200);
    const s = await page.evaluate(() => window.__noobifyBg.stats());
    check(
      s.samples >= 40 && s.median < 2.0,
      `phone 390x844 @ 4x CPU throttle: median ${s.median.toFixed(2)} ms, p95 ${s.p95.toFixed(2)} ms (${s.samples} frames; limit < 2.0 ms)`,
    );
    await ctx.close();
  }

  // ---- 4. WCAG AA contrast (>= 4.5:1) over the BRIGHTEST moment across Midnight & Light (including 320x568!) ----
  for (const theme of ["midnight", "light"]) {
    for (const [w, h] of [[320, 568], [390, 844], [1280, 720]]) {
      const ctx = await newCtx({ viewport: { width: w, height: h }, hasTouch: w < 600, isMobile: w < 600 });
      await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
      const page = await openDuet(ctx);
      await page.waitForFunction(() => window.__noobifyBg?.stats().frames >= 8, null, { timeout: 10000 });
      // Drive to brightest moment (active playing beat at peak)
      await page.evaluate(() => window.__noobifyBg.setPlaying(true, { bpm: 120, beatAtSec: performance.now() / 1000 }));
      await wait(900);
      const selectors = "h1, .lede, .tag-label, .start-caption, .start-legal";
      const ids = await page.evaluate((sel) => [...document.querySelectorAll(sel)].filter((e) => e.offsetWidth > 0).map((e, i) => ((e.dataset.bgprobe = String(i)), i)), selectors);
      let worst = 99;
      let worstCls = "";
      for (const i of ids) {
        const info = await page.evaluate((idx) => {
          const e = document.querySelector(`[data-bgprobe="${idx}"]`);
          const range = document.createRange();
          range.selectNodeContents(e);
          const rects = [...range.getClientRects()].filter((r) => r.width > 2 && r.height > 2).map((r) => ({ x: r.left, y: r.top, w: r.width, h: r.height }));
          return { rects, color: getComputedStyle(e).color, cls: e.className || e.tagName };
        }, i);
        await page.evaluate((idx) => {
          for (const n of document.querySelectorAll(`[data-bgprobe="${idx}"], [data-bgprobe="${idx}"] *`)) {
            n.style.setProperty("color", "transparent", "important");
            n.style.setProperty("text-decoration-color", "transparent", "important");
          }
        }, i);
        await wait(80);
        const m = /rgba?\((\d+), (\d+), (\d+)/.exec(info.color);
        const lt = lum(+m[1], +m[2], +m[3]);
        for (const r of info.rects) {
          const x = Math.max(0, Math.floor(r.x));
          const y = Math.max(0, Math.floor(r.y));
          const cw = Math.max(1, Math.min(Math.ceil(r.w), w - x));
          const ch = Math.max(1, Math.min(Math.ceil(r.h), h - y));
          const buf = await page.screenshot({ clip: { x, y, width: cw, height: ch } });
          const { data } = await sharp(buf).removeAlpha().raw().toBuffer({ resolveWithObject: true });
          for (let p = 0; p < data.length; p += 3) {
            const lb = lum(data[p], data[p + 1], data[p + 2]);
            const c = (Math.max(lt, lb) + 0.05) / (Math.min(lt, lb) + 0.05);
            if (c < worst) (worst = c), (worstCls = info.cls);
          }
        }
        await page.evaluate((idx) => {
          for (const n of document.querySelectorAll(`[data-bgprobe="${idx}"], [data-bgprobe="${idx}"] *`)) {
            n.style.removeProperty("color");
            n.style.removeProperty("text-decoration-color");
          }
        }, i);
      }
      check(worst >= 4.5, `${theme} ${w}x${h} brightest moment: WCAG AA >= 4.5:1 across all text (worst ${worst.toFixed(2)} on ${worstCls})`);
      await ctx.close();
    }
  }

  // ---- 5. Graceful degradation: page works without bgviz.js and without 2D canvas ----
  {
    const ctx = await newCtx();
    await ctx.route(/\/js\/bgviz\.js/, (r) => r.abort());
    const page = await openDuet(ctx);
    await wait(500);
    const btnOk = await page.locator(".start-btn").isVisible();
    await page.click(".start-btn");
    await page.waitForSelector(".wait-card", { timeout: 10000 });
    check(btnOk && (await page.locator("canvas.bg-aurora").count()) === 0, "works cleanly when /js/bgviz.js is blocked");
    await ctx.close();

    const ctx2 = await newCtx();
    await ctx2.addInitScript(() => {
      HTMLCanvasElement.prototype.getContext = () => null;
    });
    const page2 = await openDuet(ctx2);
    await wait(500);
    await page2.click(".start-btn");
    await page2.waitForSelector(".wait-card", { timeout: 10000 });
    check(await page2.locator(".wait-card").isVisible(), "works cleanly when canvas 2D context returns null");
    await ctx2.close();
  }

  check(errors.length === 0, `zero page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}

console.log(`\nduet background: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
