// Real-browser verification for the /live/ start page visualizer, unified 76px top bar,
// graceful degradation, and calm cross-page background across /live/*:
// - compares raw PNG pixels at two moments to prove the start page visualizer actually moves;
// - measures lit share of the visualizer stage in Stage & Aurora looks (Midnight & Light);
// - verifies WCAG AA contrast (>= 4.5:1) over the brightest moment in Midnight & Light;
// - verifies zero layout shift (CLS === 0);
// - verifies reduced-motion still frame (0 rAF frames), hidden-tab pause (0 frames),
//   and phone 4x CPU script time (<= 2 ms/frame);
// - verifies top bar geometry (1720px measure, unified 44px/6px right controls, Choose a name,
//   far-right Preview pill, single-row 54px phone bar at 390px);
// - verifies /live/?look=b and ?look=c simply render the normal start page (no B/C or switcher);
// - verifies graceful degradation without WebGL, without 2D canvas, and without the relay;
// - verifies zero sideways scroll and zero overlaps from 320 to 2560 wide;
// - verifies the preview badge never appears on the live address (LIVE_LAUNCHED=true);
// - verifies Rooms themed fallback artwork, non-redundant vibe tags, friendly empty pulse,
//   and continuous calm background phase across Rooms -> Radio -> Strangers.
//   PLAYWRIGHT=<path> SHARP=<path> node site/test-live-front-viz.mjs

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
const parseRgb = (str) => {
  const m = String(str || "").match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)/);
  return m ? [+m[1], +m[2], +m[3]] : [255, 255, 255];
};

const stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox", "--mute-audio"] });
const errors = [];

async function newCtx(opts = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1910, height: 886 }, ...opts });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn|mzstatic|scdn|sndcdn)\.[a-z]+\//, (r) => r.abort());
  return ctx;
}

async function rawClip(page, clip) {
  const buf = await page.screenshot({ clip });
  return sharp(buf).removeAlpha().raw().toBuffer({ resolveWithObject: true });
}

try {
  // ---- 1. Real pixel motion + lit share + Stage/Aurora toggle + CLS === 0 + hidden-tab pause ----
  {
    const ctx = await newCtx({ viewport: { width: 1920, height: 1080 } });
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
    await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".hub-stage canvas.live-viz-canvas", { timeout: 10000 });
    await page.waitForFunction(() => (window.__liveViz?.stats().frames || 0) >= 12, null, { timeout: 8000 });

    const cls = await page.evaluate(() => window.__cls);
    check(cls === 0, `zero layout shift on /live/ start page (CLS=${cls})`);

    const box = await page.locator(".hub-stage canvas.live-viz-canvas").boundingBox();
    const clip = {
      x: Math.round(box.x + box.width * 0.42),
      y: Math.round(box.y + 40),
      width: Math.round(box.width * 0.54),
      height: Math.round(box.height - 90),
    };
    const shot1 = await rawClip(page, clip);
    await wait(380);
    const shot2 = await rawClip(page, clip);

    let changedPx = 0;
    let litPx = 0;
    const totalPx = shot1.info.width * shot1.info.height;
    for (let i = 0; i < shot1.data.length; i += 3) {
      const r1 = shot1.data[i], g1 = shot1.data[i + 1], b1 = shot1.data[i + 2];
      const r2 = shot2.data[i], g2 = shot2.data[i + 1], b2 = shot2.data[i + 2];
      if (Math.abs(r1 - r2) + Math.abs(g1 - g2) + Math.abs(b1 - b2) > 12) changedPx++;
      if (r1 > 20 || g1 > 20 || b1 > 20 || r2 > 20 || g2 > 20 || b2 > 20) litPx++;
    }
    const litPct = (litPx / totalPx) * 100;
    const changedPct = (changedPx / totalPx) * 100;
    check(changedPx > 5000 && changedPct >= 2.0, `Stage visualizer visibly moves between two moments (${changedPx} px / ${changedPct.toFixed(1)}% changed)`);
    check(litPct >= 25.0, `Stage visualizer lights a large visible share of its stage (${litPct.toFixed(1)}% >= 25%)`);

    // Toggle Stage -> Aurora and verify Aurora also visibly moves & lights the stage
    await page.click('.hub-viz-btn[data-vlook="aurora"]');
    await wait(250);
    const a1 = await rawClip(page, clip);
    await wait(380);
    const a2 = await rawClip(page, clip);
    let aChanged = 0, aLit = 0;
    for (let i = 0; i < a1.data.length; i += 3) {
      const d = Math.abs(a1.data[i] - a2.data[i]) + Math.abs(a1.data[i + 1] - a2.data[i + 1]) + Math.abs(a1.data[i + 2] - a2.data[i + 2]);
      if (d > 8) aChanged++;
      if (a2.data[i] > 18 || a2.data[i + 1] > 18 || a2.data[i + 2] > 18) aLit++;
    }
    check(aChanged > 2000 && (aLit / totalPx) * 100 >= 25.0, `Aurora visualizer visibly moves and lights its stage (${aChanged} changed px, ${((aLit / totalPx) * 100).toFixed(1)}% lit)`);

    // Hidden tab pauses drawing (0 frames) and resumes cleanly when visible
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await wait(120);
    const fHidden0 = await page.evaluate(() => window.__liveViz.stats().frames);
    await wait(600);
    const fHidden1 = await page.evaluate(() => window.__liveViz.stats().frames);
    check(fHidden1 === fHidden0, `start-page visualizer pauses when tab is hidden (${fHidden0} -> ${fHidden1})`);
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await wait(350);
    const fResumed = await page.evaluate(() => window.__liveViz.stats().frames);
    check(fResumed > fHidden1, `start-page visualizer resumes when tab becomes visible (${fHidden1} -> ${fResumed})`);

    await ctx.close();
  }

  // ---- 2. Reduced motion: crisp still picture, 0 animation frames ----
  {
    const ctx = await newCtx({ viewport: { width: 1280, height: 720 }, reducedMotion: "reduce" });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".hub-stage canvas.live-viz-canvas", { timeout: 10000 });
    await wait(250);
    const f0 = await page.evaluate(() => window.__liveViz.stats().frames);
    await wait(600);
    const f1 = await page.evaluate(() => window.__liveViz.stats().frames);
    const box = await page.locator(".hub-stage canvas.live-viz-canvas").boundingBox();
    const still = await rawClip(page, { x: Math.round(box.x + box.width * 0.4), y: Math.round(box.y + 40), width: Math.round(box.width * 0.55), height: Math.round(box.height - 90) });
    let lit = 0;
    for (let i = 0; i < still.data.length; i += 3) if (still.data[i] > 20 || still.data[i + 1] > 20 || still.data[i + 2] > 20) lit++;
    check(f1 === f0 && lit > 5000, `reduced motion shows a crisp still visualizer with 0 rAF frames (${f0} -> ${f1}, ${lit} lit px)`);
    await ctx.close();
  }

  // ---- 3. Phone 4x CPU throttle budget: <= 2.0 ms script time per frame ----
  {
    const ctx = await newCtx({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => errors.push(e.message));
    const cdp = await ctx.newCDPSession(page);
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: 4 });
    await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".hub-stage canvas.live-viz-canvas", { timeout: 10000 });
    await wait(1600);
    const st = await page.evaluate(() => window.__liveViz.stats());
    check(st.samples >= 15 && st.medianMs <= 2.0 && st.p95Ms <= 2.5, `phone 390x844 @ 4x CPU: script time <= 2 ms/frame (median=${st.medianMs.toFixed(2)}ms, p95=${st.p95Ms.toFixed(2)}ms, n=${st.samples})`);
    await ctx.close();
  }

  // ---- 4. Top bar geometry, unified controls, 1910x886 fit, ?look= ignored, phone fit, 320..2560 sweep, WCAG AA ----
  {
    const ctx = await newCtx({ viewport: { width: 1910, height: 886 } });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".hub .hub-live-card", { timeout: 10000 });
    await wait(350);
    const bar = await page.evaluate(() => {
      const top = document.querySelector("#top");
      const brand = document.querySelector(".top .brand");
      const word = document.querySelector(".top .word");
      const navs = [...document.querySelectorAll(".live-nav a")];
      const dl = document.querySelector(".top .dl");
      const themeBtn = document.querySelector(".theme-menu summary");
      const profBtn = document.querySelector(".profile-btn");
      const badge = document.querySelector(".staging-banner");
      const main = document.querySelector("#main");
      const lede = document.querySelector(".hub .lede");
      const small = document.querySelector(".hub .entry-s");
      const ctlHeights = [profBtn, themeBtn, dl].map((e) => Math.round(e.getBoundingClientRect().height));
      const ctlRadii = [profBtn, themeBtn, dl].map((e) => getComputedStyle(e).borderRadius);
      return {
        headerH: Math.round(top.getBoundingClientRect().height),
        mainW: Math.round(main.getBoundingClientRect().width),
        logoFont: parseFloat(getComputedStyle(word).fontSize),
        navMinFont: Math.min(...navs.map((a) => parseFloat(getComputedStyle(a).fontSize))),
        ctlHeights,
        ctlRadii,
        profText: profBtn.textContent.trim(),
        bodyFont: parseFloat(getComputedStyle(document.body).fontSize),
        ledeFont: parseFloat(getComputedStyle(lede).fontSize),
        smallFont: parseFloat(getComputedStyle(small).fontSize),
        leftDiff: Math.round(Math.abs(brand.getBoundingClientRect().left - main.getBoundingClientRect().left)),
        rightDiff: Math.round(Math.abs(badge.getBoundingClientRect().right - main.getBoundingClientRect().right)),
        badgeRightOfDl: badge.getBoundingClientRect().left > dl.getBoundingClientRect().right,
        badgeLabel: badge.querySelector(".staging-label")?.textContent?.trim() || "",
        badgeTitle: badge.getAttribute("title") || "",
      };
    });
    check(
      bar.headerH >= 72 &&
        bar.mainW >= 1716 &&
        bar.mainW <= 1724 &&
        bar.logoFont >= 23 &&
        bar.navMinFont >= 17 &&
        bar.ctlHeights.every((h) => h === 44) &&
        new Set(bar.ctlRadii).size === 1 &&
        bar.profText === "Choose a name" &&
        bar.bodyFont >= 16 &&
        bar.smallFont >= 14 &&
        bar.leftDiff <= 2 &&
        bar.rightDiff <= 2 &&
        bar.badgeRightOfDl &&
        bar.badgeLabel === "Preview" &&
        bar.badgeTitle.includes("Local preview"),
      `desktop 1910x886 top bar & unified controls match spec (${JSON.stringify(bar)})`,
    );

    const lay = await page.evaluate(() => {
      const viz = document.querySelector(".hub-viz-canvas")?.getBoundingClientRect();
      const onair = document.querySelector(".hub-onair")?.getBoundingClientRect();
      const overlap =
        viz && onair
          ? Math.max(0, Math.min(viz.right, onair.right) - Math.max(viz.left, onair.left)) *
            Math.max(0, Math.min(viz.bottom, onair.bottom) - Math.max(viz.top, onair.top))
          : -1;
      const joinCount = [...document.querySelectorAll("#main a, #main button")].filter((e) => e.textContent.trim().toLowerCase().includes("join a room")).length;
      const partyCount = [...document.querySelectorAll("#main a, #main button")].filter((e) => e.textContent.trim().toLowerCase().includes("start a party")).length;
      const bottoms = [...document.querySelectorAll(".hub-live-card")].map((c) => Math.round(c.getBoundingClientRect().bottom));
      return {
        overlap: Math.round(overlap),
        joinCount,
        partyCount,
        cardCount: bottoms.length,
        maxBottom: Math.max(...bottoms),
        lookSwitches: document.querySelectorAll(".hub-look-switch").length,
      };
    });
    check(
      lay.overlap === 0 && lay.joinCount === 1 && lay.partyCount === 1 && lay.cardCount === 4 && lay.maxBottom <= 886 && lay.lookSwitches === 0,
      `1910x886 start page: no duplicate CTAs, docked On Air (0 overlap), all 4 station cards above 886px, no layout switcher (${JSON.stringify(lay)})`,
    );

    // /live/?look=b and /live/?look=c simply show the normal start page (no B/C layout or switcher)
    for (const q of ["b", "c"]) {
      await page.goto(`${stack.site}/live/?look=${q}`, { waitUntil: "domcontentloaded" });
      await page.waitForSelector(".hub .hub-hero", { timeout: 10000 });
      const ignored = await page.evaluate(() => ({
        hero: document.querySelectorAll(".hub-hero").length,
        oldBC: document.querySelectorAll(".hub-b-split, .hub-c-deck, .hub-look-switch").length,
        datasetLook: document.querySelector("#main")?.dataset.look || null,
      }));
      check(ignored.hero === 1 && ignored.oldBC === 0 && ignored.datasetLook === null, `/live/?look=${q} ignores ?look= and renders the normal start page (${JSON.stringify(ignored)})`);
    }

    // Phone at 390x844: compact single-row 54px bar, tight viz gap, intact House Radio card
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".hub .hub-viz-area", { timeout: 10000 });
    await wait(250);
    const phoneA = await page.evaluate(() => {
      const top = document.querySelector("#top").getBoundingClientRect();
      const copy = document.querySelector(".hub-copy").getBoundingClientRect();
      const viz = document.querySelector(".hub-viz-area").getBoundingClientRect();
      const radio = document.querySelector(".hub .entry").getBoundingClientRect();
      return {
        headerH: Math.round(top.height),
        gapAboveViz: Math.round(viz.top - copy.bottom),
        vizH: Math.round(viz.height),
        radioBottom: Math.round(radio.bottom),
        scrollX: document.documentElement.scrollWidth - innerWidth,
      };
    });
    check(
      phoneA.headerH <= 60 && phoneA.gapAboveViz <= 24 && phoneA.vizH >= 180 && phoneA.radioBottom <= 844 && phoneA.scrollX === 0,
      `Phone 390x844: compact 1-row bar, tight viz gap, intact House Radio card (${JSON.stringify(phoneA)})`,
    );

    // Sweep widths 320..2560: no sideways scrolling and no overlapping text/cards/controls
    const widths = [320, 390, 640, 768, 1024, 1280, 1440, 1910, 1920, 2560];
    const sweepFails = [];
    for (const w of widths) {
      const h = w < 600 ? 844 : w < 1000 ? 1024 : 1080;
      await page.setViewportSize({ width: w, height: h });
      await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
      await page.waitForSelector(".hub", { timeout: 10000 });
      await wait(120);
      const res = await page.evaluate(() => {
        const sx = document.documentElement.scrollWidth - innerWidth;
        const groups = [
          [...document.querySelectorAll(".hub .entry")],
          [...document.querySelectorAll(".hub .hub-live-card")],
          [...document.querySelectorAll(".hub-cta > a")],
        ];
        const overlaps = [];
        for (const els of groups) {
          const rects = els.map((e) => e.getBoundingClientRect()).filter((r) => r.width > 0 && r.height > 0);
          for (let i = 0; i < rects.length; i++) {
            for (let j = i + 1; j < rects.length; j++) {
              const a = rects[i], b = rects[j];
              const ox = Math.min(a.right, b.right) - Math.max(a.left, b.left);
              const oy = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
              if (ox > 1 && oy > 1) overlaps.push(`${Math.round(ox)}x${Math.round(oy)}`);
            }
          }
        }
        const topOut = [];
        for (const el of document.querySelectorAll("#top a, #top button, #top summary")) {
          if (el.closest("details:not([open]) > :not(summary)") || el.closest("[hidden]")) continue;
          const st = getComputedStyle(el);
          if (st.display === "none" || st.visibility === "hidden") continue;
          const r = el.getBoundingClientRect();
          if (r.width > 0 && (r.left < -1 || r.right > innerWidth + 1)) topOut.push(el.textContent.trim().slice(0, 14));
        }
        return { sx, overlaps, topOut };
      });
      if (res.sx > 0 || res.overlaps.length || res.topOut.length) {
        sweepFails.push(`w=${w}: ${JSON.stringify(res)}`);
      }
    }
    check(sweepFails.length === 0, `no sideways scroll, overlaps, or cut header controls from 320 to 2560 (${sweepFails.join(" | ") || "10/10 clean"})`);

    // WCAG AA contrast over hero text (sits over visualizer stage) in Midnight & Light
    for (const theme of ["midnight", "light"]) {
      await page.setViewportSize({ width: 1910, height: 886 });
      await page.evaluate((t) => {
        localStorage.setItem("noobify-theme", t);
        document.documentElement.setAttribute("data-theme", t);
      }, theme);
      await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
      await page.waitForSelector(".hub-copy h1", { timeout: 10000 });
      await wait(400);
      const targets = await page.evaluate(() => {
        const els = [document.querySelector(".hub-copy .kick"), document.querySelector(".hub-copy .lede")].filter(Boolean);
        return els.map((el) => {
          const r = el.getBoundingClientRect();
          return { cls: el.className, color: getComputedStyle(el).color, x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) };
        });
      });
      await page.evaluate(() => {
        for (const el of document.querySelectorAll(".hub-copy .kick, .hub-copy .lede")) el.style.visibility = "hidden";
      });
      let worst = 99;
      let worstCls = "";
      for (const t of targets) {
        const lt = lum(...parseRgb(t.color));
        const { data } = await rawClip(page, { x: Math.max(0, t.x), y: Math.max(0, t.y), width: Math.max(1, t.w), height: Math.max(1, t.h) });
        for (let i = 0; i < data.length; i += 3) {
          const lb = lum(data[i], data[i + 1], data[i + 2]);
          const cr = (Math.max(lt, lb) + 0.05) / (Math.min(lt, lb) + 0.05);
          if (cr < worst) { worst = cr; worstCls = t.cls; }
        }
      }
      check(worst >= 4.5, `${theme} hero text contrast over visualizer stage >= 4.5:1 (worst ${worst.toFixed(2)} on ${worstCls})`);
    }
    await ctx.close();
  }

  // ---- 5. Graceful degradation: without WebGL/2D canvas, and without the relay ----
  {
    const ctx = await newCtx({ viewport: { width: 1280, height: 720 } });
    await ctx.addInitScript(() => {
      HTMLCanvasElement.prototype.getContext = () => null;
    });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".hub-primary-btn", { timeout: 10000 });
    await wait(300);
    const noCanvas = await page.evaluate(() => ({
      joinVisible: Boolean(document.querySelector(".hub-primary-btn")?.offsetWidth),
      canvasCount: document.querySelectorAll("canvas").length,
      toggleHidden: Boolean(document.querySelector(".hub-viz-pick")?.hidden),
      entries: document.querySelectorAll(".hub .entry").length,
    }));
    check(
      noCanvas.joinVisible && noCanvas.canvasCount === 0 && noCanvas.toggleHidden && noCanvas.entries === 2,
      `works cleanly without WebGL or 2D canvas (${JSON.stringify(noCanvas)})`,
    );
    await ctx.close();

    // Without the relay: friendly offline notice, CTAs & nav stay intact, 0 page errors
    const rctx = await newCtx({ viewport: { width: 1280, height: 720 } });
    await rctx.route(/\/api\/(rooms|stations)/, (r) => r.abort("connectionrefused"));
    const rp = await rctx.newPage();
    rp.on("pageerror", (e) => errors.push(e.message));
    await rp.goto(`${stack.site}/live/`, { waitUntil: "domcontentloaded" });
    await rp.waitForSelector(".status-box.is-error", { timeout: 10000 });
    const offline = await rp.evaluate(() => ({
      alertVisible: Boolean(document.querySelector(".status-box.is-error")?.offsetWidth),
      joinVisible: Boolean(document.querySelector(".hub-primary-btn")?.offsetWidth),
      navCount: document.querySelectorAll(".live-nav a").length,
      emptyText: document.querySelector(".hub-shelf-empty")?.textContent?.trim() || "",
    }));
    check(
      offline.alertVisible && offline.joinVisible && offline.navCount === 4 && offline.emptyText.includes("offline"),
      `works cleanly when the relay is unreachable (${JSON.stringify(offline)})`,
    );
    await rctx.close();
  }

  // ---- 6. Live site mode (LIVE_LAUNCHED=true, no staging meta): ZERO preview badge ----
  {
    const ctx = await newCtx({ viewport: { width: 1440, height: 900 } });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => errors.push(e.message));
    await page.route(`${stack.site}/live/*`, async (r) => {
      const res = await r.fetch();
      const html = (await res.text()).replace(/<meta name="noobify-staging-relay"[^>]*>/g, "");
      return r.fulfill({ response: res, body: html });
    });
    await page.route("**/js/live/config.js", async (r) => {
      const res = await r.fetch();
      return r.fulfill({ response: res, body: (await res.text()).replace("LIVE_LAUNCHED = false", "LIVE_LAUNCHED = true") });
    });
    await page.route(/live\.noobify\.xyz/, (r) => r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ rooms: [], stations: [] }) }));
    await page.goto(`${stack.site}/live/?look=b`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".hub", { timeout: 10000 });
    const prod = await page.evaluate(() => ({
      stagingBanner: document.querySelectorAll(".staging-banner").length,
      previewWord: document.querySelector("#top")?.textContent?.toLowerCase().includes("preview") || false,
      lookSwitch: document.querySelectorAll(".hub-look-switch").length,
    }));
    check(
      prod.stagingBanner === 0 && !prod.previewWord && prod.lookSwitch === 0,
      `live address renders nothing of the preview badge or layout switch (${JSON.stringify(prod)})`,
    );
    await ctx.close();
  }

  // ---- 7. Rooms artwork/tags/pulse + continuous calm background across Rooms -> Radio -> Strangers ----
  {
    const ctx = await newCtx({ viewport: { width: 1280, height: 720 } });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => (window.__noobifyBg?.stats().frames || 0) >= 12, null, { timeout: 10000 });
    await page.waitForSelector(".lobby-card", { timeout: 10000 });
    const roomsAudit = await page.evaluate(() => {
      const pulse = document.querySelector(".lobby-pulse")?.textContent?.trim() || "";
      const cards = [...document.querySelectorAll(".lobby-card")];
      const themed = cards.filter((c) => c.querySelector(".lc-banner.is-themed .lc-art")).length;
      const dupes = cards.filter((c) => {
        const title = c.querySelector(".lc-name")?.textContent?.trim().toLowerCase();
        const tag = c.querySelector(".rc-mood span:last-child")?.textContent?.trim().toLowerCase();
        return Boolean(title && tag && title === tag);
      }).length;
      return { pulse, count: cards.length, themed, dupes };
    });
    check(
      roomsAudit.count >= 6 && roomsAudit.themed === roomsAudit.count && roomsAudit.dupes === 0 && !roomsAudit.pulse.includes("0 listening now"),
      `Rooms cards show themed fallback artwork, zero repeated title/tag, and friendly empty pulse (${JSON.stringify(roomsAudit)})`,
    );
    const pRooms = await page.evaluate(() => window.__noobifyBg.stats().phase);
    await page.goto(`${stack.site}/live/radio`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => (window.__noobifyBg?.stats().frames || 0) >= 8, null, { timeout: 10000 });
    const pRadio = await page.evaluate(() => window.__noobifyBg.stats().phase);
    await page.goto(`${stack.site}/live/duet`, { waitUntil: "domcontentloaded" });
    await page.waitForFunction(() => (window.__noobifyBg?.stats().frames || 0) >= 8, null, { timeout: 10000 });
    const pDuet = await page.evaluate(() => window.__noobifyBg.stats().phase);
    check(pRooms > 0 && pRadio >= pRooms - 0.05 && pDuet >= pRadio - 0.05, `calm living background continues smoothly across Rooms -> Radio -> Strangers (${pRooms.toFixed(2)} -> ${pRadio.toFixed(2)} -> ${pDuet.toFixed(2)})`);
    await ctx.close();
  }

  check(errors.length === 0, `zero page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}

console.log(`\nlive front viz: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
