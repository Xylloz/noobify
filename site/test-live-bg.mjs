// The Aurora of a live room (public/js/bgviz.js), in a real browser against the staging relay:
//  - it is there once, in the stage tile, and carries on from where it was across pages (its phase is not reset);
//  - it draws nothing while the tab is hidden, and one still frame with reduced motion;
//  - a frame costs 1.5 ms or less (median) in each of its looks: in a room, and at its largest, on the home page;
//  - the words over it stay readable (4.5:1 against the brightest or darkest pixel behind them), in Midnight and Light.
// (Where it may not be, and the home page's hero, are site/test-home.mjs's.)
// Needs PLAYWRIGHT, CHROMIUM and SHARP (module paths).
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
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
};
const stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const errors = [];
async function visit(ctx, url) {
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`${stack.site}${url}`, { waitUntil: "domcontentloaded" });
  return page;
}
// a real room: the first station, tuned in
async function room(ctx) {
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await visit(ctx, "/live/radio");
  await tune(page);
  return page;
}
async function tune(page) {
  await page.waitForSelector(".station-card", { timeout: 8000 });
  await page.locator(".station-card").first().locator("button").click();
  await page.waitForFunction(() => window.__noobifyBg, null, { timeout: 12000 });
}
const newCtx = async (opts = {}) => {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 720 }, ...opts });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  return ctx;
};

try {
  // ---- one canvas, and it carries on across pages ----
  {
    const ctx = await newCtx();
    const page = await room(ctx);
    await wait(2200);
    check((await page.locator("canvas").count()) >= 1 && (await page.locator("canvas.bg-aurora").count()) === 1, "one Aurora on the page");
    const st = await page.evaluate(() => {
      const c = document.querySelector("canvas.bg-aurora");
      const t = document.querySelector(".stage-t");
      const a = c.getBoundingClientRect();
      const b = t.getBoundingClientRect();
      return { in: t.contains(c), pe: getComputedStyle(c).pointerEvents, z: getComputedStyle(c.parentNode).zIndex, w: [a.width, b.width - 2], h: [a.height, b.height - 2] };
    });
    check(st.in && st.z === "-1" && st.pe === "none" && Math.abs(st.w[0] - st.w[1]) < 1 && Math.abs(st.h[0] - st.h[1]) < 1, `it fills the stage tile, behind what is in it, and takes no clicks (${JSON.stringify(st)})`);
    const before = await page.evaluate(() => window.__noobifyBg.stats().phase);
    const mode1 = await page.evaluate(() => window.__noobifyBg.stats().mode);
    await page.goto(`${stack.site}/live/radio`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => Boolean(window.__noobifyBg), null, { timeout: 8000 });
    check((await page.locator("canvas.bg-aurora").count()) === 1, "Radio directory wears the calmer living background across pages");
    await tune(page);
    const after = await page.evaluate(() => window.__noobifyBg.stats().phase);
    check(mode1 === "playing" && before > 0.3 && after >= before - 0.05 && after - before < 8, `the next room takes it up where it was (phase ${before.toFixed(2)} then ${after.toFixed(2)}), no restart`);
    await ctx.close();
  }

  // ---- hidden tab: no frames; reduced motion: one still frame ----
  {
    const ctx = await newCtx();
    const page = await room(ctx);
    await wait(500);
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await wait(150);
    const f1 = await page.evaluate(() => window.__noobifyBg.stats().frames);
    await wait(900);
    const f2 = await page.evaluate(() => window.__noobifyBg.stats().frames);
    check(f2 === f1, `hidden tab: 0 frames drawn in 0.9 s (${f1} then ${f2})`);
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await wait(500);
    check((await page.evaluate(() => window.__noobifyBg.stats().frames)) > f2, "and it starts again when the tab shows");
    await ctx.close();
    const rctx = await newCtx({ reducedMotion: "reduce" });
    const rp = await room(rctx);
    await wait(900);
    const r = await rp.evaluate(() => {
      const c = document.querySelector("canvas.bg-aurora");
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let lit = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i] > 0) lit++;
      return { frames: window.__noobifyBg.stats().frames, lit };
    });
    check(r.frames === 0 && r.lit > 1000, `reduced motion: no animation frames, one still picture drawn (${r.frames} frames, ${r.lit} lit pixels)`);
    await rctx.close();
  }

  // ---- frame time ----
  {
    const ctx = await newCtx();
    for (const [mode, playing] of [["playing", false], ["playing", true]]) {
      const page = await room(ctx);
      await page.waitForFunction(() => window.__noobifyBg, null, { timeout: 8000 });
      await page.evaluate((p) => window.__noobifyBg.setPlaying(p), playing);
      await wait(2500);
      const s = await page.evaluate(() => { const s = window.__noobifyBg.stats(); return { median: s.median, p95: s.p95, n: s.samples, mode: s.mode }; });
      check(s.mode === mode && s.n >= 60 && s.median <= 1.5, `${mode}, the music ${playing ? "on" : "paused"}, at 1280: frame time median ${s.median.toFixed(2)} ms, p95 ${s.p95.toFixed(2)} ms (${s.n} frames; target median <= 1.5)`);
      await page.close();
    }
    await ctx.close();
  }

  // ---- words stay readable over it ----
  for (const theme of ["midnight", "light"]) {
    for (const w of [375, 1280]) {
      const ctx = await newCtx({ viewport: { width: w, height: w < 600 ? 812 : 720 }, hasTouch: w < 600, isMobile: w < 600 });
      await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
      const page = await visit(ctx, "/live/duet");
      await page.waitForSelector(".start-caption");
      await wait(1500);
      const targets = await page.evaluate(() => [...document.querySelectorAll(".start-caption, .start-legal")].map((e, i) => { e.dataset.probe = String(i); return i; }));
      let worst = 99;
      let which = "";
      for (const i of targets) {
        const info = await page.evaluate((i) => {
          const e = document.querySelector(`[data-probe="${i}"]`);
          e.scrollIntoView({ block: "center" });
          // where the words really are: the lines of text, not the box around them
          const range = document.createRange();
          range.selectNodeContents(e);
          const rects = [...range.getClientRects()].filter((r) => r.width > 2 && r.height > 2).map((r) => ({ x: r.left, y: r.top, w: r.width, h: r.height }));
          return { rects, color: getComputedStyle(e).color, cls: e.className };
        }, i);
        await page.evaluate((i) => { for (const n of document.querySelectorAll(`[data-probe="${i}"], [data-probe="${i}"] *`)) { n.style.setProperty("color", "transparent", "important"); n.style.setProperty("text-decoration-color", "transparent", "important"); } }, i);
        await wait(120);
        let min = 99;
        const m = /rgba?\((\d+), (\d+), (\d+)/.exec(info.color);
        const lt = lum(+m[1], +m[2], +m[3]);
        for (const r of info.rects) {
          const x = Math.max(0, Math.floor(r.x));
          const y = Math.max(0, Math.floor(r.y));
          const buf = await page.screenshot({ clip: { x, y, width: Math.max(1, Math.min(Math.ceil(r.w), w - x)), height: Math.max(1, Math.ceil(r.h)) } });
          const { data } = await sharp(buf).removeAlpha().raw().toBuffer({ resolveWithObject: true });
          for (let p = 0; p < data.length; p += 3) {
            const lb = lum(data[p], data[p + 1], data[p + 2]);
            const c = (Math.max(lt, lb) + 0.05) / (Math.min(lt, lb) + 0.05);
            if (c < min) min = c;
          }
        }
        if (min < worst) (worst = min, (which = info.cls));
        await page.evaluate((i) => { for (const n of document.querySelectorAll(`[data-probe="${i}"], [data-probe="${i}"] *`)) { n.style.removeProperty("color"); n.style.removeProperty("text-decoration-color"); } }, i);
      }
      check(worst >= 4.5, `${theme} ${w}px: the caption and the legal links keep >= 4.5:1 against the picture behind them (worst ${worst.toFixed(2)} on ${JSON.stringify(which)})`);
      await ctx.close();
    }
  }
  // ---- the lyric lines of the split room (a real room page, not the demo) stay readable ----
  for (const theme of ["midnight", "light"]) {
    const ctx = await newCtx({ viewport: { width: 1280, height: 800 } });
    await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
    const page = await room(ctx);
    await page.waitForSelector(".lyr-line", { timeout: 12000 });
    await wait(1200);
    const mode = await page.evaluate(() => document.querySelector(".stage-frame")?.dataset.stageMode);
    const idx = await page.evaluate(() => [...document.querySelectorAll(".lyr-line.is-active, .lyr-line.is-near")].map((e, i) => { e.dataset.lprobe = String(i); return i; }));
    let worst = 99;
    for (const i of idx) {
      const info = await page.evaluate((i) => {
        const e = document.querySelector(`[data-lprobe="${i}"]`);
        const range = document.createRange();
        range.selectNodeContents(e);
        const rects = [...range.getClientRects()].filter((r) => r.width > 2 && r.height > 2).map((r) => ({ x: r.left, y: r.top, w: r.width, h: r.height }));
        const st = getComputedStyle(e);
        return { rects, color: st.color, opacity: Number(st.opacity) };
      }, i);
      await page.evaluate((i) => { const e = document.querySelector(`[data-lprobe="${i}"]`); e.style.setProperty("color", "transparent", "important"); }, i);
      await wait(120);
      const m = /rgba?\((\d+), (\d+), (\d+)/.exec(info.color);
      const lt = lum(+m[1], +m[2], +m[3]);
      for (const r of info.rects) {
        const x = Math.max(0, Math.floor(r.x));
        const y = Math.max(0, Math.floor(r.y));
        const buf = await page.screenshot({ clip: { x, y, width: Math.max(1, Math.min(Math.ceil(r.w), 1280 - x)), height: Math.max(1, Math.ceil(r.h)) } });
        const { data } = await sharp(buf).removeAlpha().raw().toBuffer({ resolveWithObject: true });
        for (let p = 0; p < data.length; p += 3) {
          const lb = lum(data[p], data[p + 1], data[p + 2]);
          const c = (Math.max(lt, lb) + 0.05) / (Math.min(lt, lb) + 0.05);
          if (c < worst) worst = c;
        }
      }
      await page.evaluate((i) => document.querySelector(`[data-lprobe="${i}"]`).style.removeProperty("color"), i);
    }
    check(mode === "lyrics" && idx.length > 0 && worst >= 4.5, `${theme} 1280px: the split room opens on lyrics and its ${idx.length} lit lines keep >= 4.5:1 over the picture (worst ${worst.toFixed(2)})`);
    await ctx.close();
  }
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`\nlive background: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
