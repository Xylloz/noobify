// Spotlight 1's video demos, checked in a real browser (Playwright's Chromium) against
// the site as serve.mjs answers it, with no network:
//   PLAYWRIGHT=/path/to/node_modules/playwright node site/test-demos.mjs
// - the tabs are WAI-ARIA tabs: a tablist of three, each controlling its panel, one
//   chosen, the arrow keys, Home and End moving between them, every target 44 px;
// - nothing of a film is fetched before the spotlight comes near, and then only the
//   chosen tab's (a phone's own 4:3 cut, -p.mp4, under 768 px); a tab left is paused at once;
// - with reduced motion, and with no script, only the poster: no film fetched or shown;
// - the pause button sits on the caption row under the film, not over it, and holds the film (and fetches nothing new while held), and a page
//   out of sight plays nothing;
// - nothing moves: no layout shift as the page loads, the films come in, or tabs change;
// - a browser without VP9 WebM gets the MP4.
// MEDIA=<dir> serves the films and posters from <dir> instead of public/demos (to test
// with stand-ins before the real films are made).
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { createRequire } from "node:module";
import { serve } from "./tools/serve.mjs";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const ENGINE = process.env.ENGINE || "chromium";
const server = await serve(0);
const ORIGIN = `http://localhost:${server.address().port}`;
const browser = await pw[ENGINE].launch(process.env.CHROMIUM && ENGINE === "chromium" ? { executablePath: process.env.CHROMIUM } : {});

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

// A part of the checks: one that throws (an element missing, say) fails, and the rest go on.
async function part(what, fn) {
  try {
    await fn();
  } catch (e) {
    check(false, `${what}: ${String(e.message || e).split("\n")[0]}`);
  }
}

const FILM = /\/demos\/[\w-]+\.(webm|mp4)(\?|$)/;
const TYPES = { webm: "video/webm", mp4: "video/mp4", avif: "image/avif", webp: "image/webp" };

// A page of its own: every film asked for noted, and the console's errors.
async function open({ width = 1440, height = 900, reducedMotion = "no-preference", javaScriptEnabled = true, noWebm = false } = {}) {
  const ctx = await browser.newContext({ viewport: { width, height }, reducedMotion, javaScriptEnabled });
  const page = await ctx.newPage();
  page.setDefaultTimeout(5000);
  const films = [];
  const errors = [];
  page.on("request", (r) => FILM.test(r.url()) && films.push(new URL(r.url()).pathname));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.route(/\/demos\/[\w-]+\.(webm|mp4|avif|webp)(\?.*)?$/, async (route) => {
    const path = new URL(route.request().url()).pathname;
    const ext = path.split(".").pop();
    if (noWebm && ext === "webm") return route.fulfill({ status: 415, body: "" });
    if (!process.env.MEDIA) return route.continue();
    const f = join(process.env.MEDIA, path.split("/").pop());
    if (!existsSync(f)) return route.fulfill({ status: 404, body: "" });
    return route.fulfill({ status: 200, body: readFileSync(f), headers: { "content-type": TYPES[ext] } });
  });
  // Every layout shift, input or not, from the first paint on.
  await page.addInitScript(() => {
    window.__shifts = [];
    try {
      new PerformanceObserver((l) => {
        for (const e of l.getEntries()) window.__shifts.push({ value: e.value, input: e.hadRecentInput, nodes: (e.sources || []).map((s) => s.node?.className || s.node?.nodeName || "?") });
      }).observe({ type: "layout-shift", buffered: true });
    } catch {}
  });
  await page.goto(ORIGIN + "/", { waitUntil: "load" });
  return { ctx, page, films, errors };
}

const fig = (page) => page.locator("#side-watch figure");
const toSpot = async (page) => {
  await page.locator("#side-watch").scrollIntoViewIfNeeded();
  await page.evaluate(() => document.querySelectorAll(".reveal").forEach((e) => e.classList.add("seen")));
  await page.locator("#side-watch figure").evaluate((f) => f.scrollIntoView({ block: "center" }));
  await page.waitForTimeout(1200);
};
const state = (page) =>
  page.evaluate(() => {
    const tabs = [...document.querySelectorAll('#side-watch [role="tab"]')];
    return tabs.map((t) => {
      const p = document.getElementById(t.getAttribute("aria-controls"));
      const v = p?.querySelector("video");
      return { id: t.id, selected: t.getAttribute("aria-selected"), tabindex: t.tabIndex, hidden: p ? p.hidden : null, playing: v ? !v.paused && v.readyState > 2 : false, src: v?.currentSrc || "" };
    });
  });

// ---- The tabs. ----------------------------------------------------------------------
await part("tabs", async () => {
  const { ctx, page, errors } = await open();
  const roles = await page.evaluate(() => {
    const list = document.querySelector('#side-watch [role="tablist"]');
    const tabs = list ? [...list.querySelectorAll('[role="tab"]')] : [];
    return {
      list: !!list,
      label: list?.getAttribute("aria-label") || "",
      tabs: tabs.map((t) => {
        const p = document.getElementById(t.getAttribute("aria-controls") || "");
        const r = t.getBoundingClientRect();
        return { name: t.textContent.trim(), button: t.tagName === "BUTTON", panel: p?.getAttribute("role") === "tabpanel" && p.getAttribute("aria-labelledby") === t.id, w: r.width, h: r.height };
      }),
      selected: tabs.filter((t) => t.getAttribute("aria-selected") === "true").length,
    };
  });
  check(roles.list && roles.label.length > 0, "Spotlight 1 has a labelled tablist");
  check(roles.tabs.length === 3 && roles.tabs.every((t) => t.button && t.panel), `three tab buttons, each controlling its own tabpanel (${roles.tabs.map((t) => t.name).join(" | ")})`);
  check(roles.selected === 1, "exactly one tab is chosen");
  await toSpot(page);
  const sizes = await page.evaluate(() => [...document.querySelectorAll('#side-watch [role="tab"], #side-watch .demo-pause')].map((t) => { const r = t.getBoundingClientRect(); return [t.textContent.trim() || t.getAttribute("aria-label"), Math.round(r.width), Math.round(r.height)]; }));
  check(sizes.length === 4 && sizes.every(([, w, h]) => w >= 44 && h >= 44), `every tab and the pause button is at least 44 by 44 px (${sizes.map(([n, w, h]) => `${n} ${w}x${h}`).join(", ")})`);

  await page.locator('#side-watch [role="tab"]').first().focus();
  await page.keyboard.press("ArrowRight");
  let s = await state(page);
  const focused = () => page.evaluate(() => document.activeElement?.id);
  check(s[1]?.selected === "true" && s[1].tabindex === 0 && !s[1].hidden && s[0].hidden && s[2].hidden && (await focused()) === s[1].id, "ArrowRight chooses and focuses the next tab, showing its panel alone");
  await page.keyboard.press("End");
  s = await state(page);
  check(s[2]?.selected === "true" && !s[2].hidden && (await focused()) === s[2].id, "End goes to the last tab");
  await page.keyboard.press("ArrowRight");
  s = await state(page);
  check(s[0]?.selected === "true" && !s[0].hidden && (await focused()) === s[0].id, "ArrowRight from the last wraps to the first");
  await page.keyboard.press("ArrowLeft");
  s = await state(page);
  check(s[2]?.selected === "true", "ArrowLeft from the first wraps to the last");
  await page.keyboard.press("Home");
  s = await state(page);
  check(s[0]?.selected === "true" && s.filter((t) => t.tabindex === 0).length === 1, "Home goes to the first; one tab in the Tab order");
  await page.keyboard.press("Tab");
  check((await page.evaluate(() => document.activeElement?.getAttribute("role"))) === "tabpanel", "Tab from the tabs goes to the panel shown");
  check(!errors.length, `no console errors (${errors.slice(0, 3).join(" | ")})`);
  await ctx.close();
});

// ---- Lazy: nothing before it comes near, then only the tab shown. -----------------------
await part("lazy loading", async () => {
  const { ctx, page, films, errors } = await open();
  await page.waitForTimeout(1500);
  check(films.length === 0, `no film is fetched while the spotlight is far off (${films.join(", ") || "none"})`);
  const posters = await page.evaluate(() => [...document.querySelectorAll("#side-watch .demo img")].map((i) => i.loading));
  check(posters.length === 3 && posters.every((l) => l === "lazy"), "the posters load lazily");
  await toSpot(page);
  await page.waitForFunction(() => { const v = document.querySelector("#side-watch .demo:not([hidden]) video"); return v && !v.paused && v.readyState > 2; }, null, { timeout: 15000 }).catch(() => {});
  let s = await state(page);
  const first = s[0]?.id ? (await page.evaluate((id) => document.getElementById(document.getElementById(id).getAttribute("aria-controls")).querySelector("[data-clip]").dataset.clip, s[0].id)) : "?";
  check(s[0]?.playing, "near and seen, the chosen tab's film plays");
  check(films.length > 0 && films.every((f) => f.includes(`/${first}.`)), `only the chosen tab's film is fetched (${[...new Set(films)].join(", ")})`);
  check(await page.evaluate(() => [...document.querySelectorAll("#side-watch video")].every((v) => v.muted && v.loop && v.playsInline && v.getAttribute("preload") === "none")), "every film is muted, looping, inline and preload=none");
  const before = films.length;
  await page.locator('#side-watch [role="tab"]').nth(1).click();
  await page.waitForFunction(() => { const v = document.querySelector("#side-watch .demo:not([hidden]) video"); return v && !v.paused && v.readyState > 2; }, null, { timeout: 15000 }).catch(() => {});
  s = await state(page);
  const firstVideoPaused = await page.evaluate(() => document.querySelector("#side-watch .demo[hidden] video")?.paused);
  check(s[1]?.playing && firstVideoPaused, "a tab chosen plays its film; the one left is paused");
  const third = await page.evaluate(() => document.querySelectorAll("#side-watch [data-clip]")[2]?.dataset.clip);
  check(films.slice(before).length > 0 && !films.some((f) => f.includes(`/${third}.`)), `the tab chosen fetches its own film, the third tab's is never fetched (${[...new Set(films.slice(before))].join(", ")})`);
  // Out of sight: scrolled away, and the page hidden.
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(800);
  check(await page.evaluate(() => [...document.querySelectorAll("#side-watch video")].every((v) => v.paused)), "scrolled away, every film is paused");
  await toSpot(page);
  await page.waitForTimeout(500);
  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await page.waitForTimeout(300);
  check(await page.evaluate(() => [...document.querySelectorAll("#side-watch video")].every((v) => v.paused)), "with the page hidden, every film is paused");
  check(!errors.length, `no console errors (${errors.slice(0, 3).join(" | ")})`);
  await ctx.close();
});

// ---- Pause. -----------------------------------------------------------------------------
await part("pause", async () => {
  const { ctx, page, films, errors } = await open();
  await toSpot(page);
  await page.waitForFunction(() => { const v = document.querySelector("#side-watch .demo:not([hidden]) video"); return v && !v.paused; }, null, { timeout: 15000 }).catch(() => {});
  const btn = page.locator("#side-watch .demo-pause");
  check((await btn.count()) === 1 && (await btn.isVisible()) && (await btn.getAttribute("aria-label"))?.length > 0, "a labelled pause button is shown");
  await btn.click();
  await page.waitForTimeout(300);
  check((await btn.getAttribute("aria-pressed")) === "true" && (await page.evaluate(() => document.querySelector("#side-watch .demo:not([hidden]) video").paused)), "pressed, the film stops and the button says so (aria-pressed)");
  const before = films.length;
  await page.locator('#side-watch [role="tab"]').nth(2).click();
  await page.waitForTimeout(1500);
  check(films.length === before && (await page.evaluate(() => document.querySelector("#side-watch .demo:not([hidden]) video").paused)), "held, another tab fetches and plays nothing (its poster shows)");
  await btn.click();
  await page.waitForFunction(() => { const v = document.querySelector("#side-watch .demo:not([hidden]) video"); return v && !v.paused; }, null, { timeout: 15000 }).catch(() => {});
  check((await btn.getAttribute("aria-pressed")) === "false" && (await page.evaluate(() => !document.querySelector("#side-watch .demo:not([hidden]) video").paused)), "pressed again, the chosen tab's film plays");
  check(!errors.length, `no console errors (${errors.slice(0, 3).join(" | ")})`);
  await ctx.close();
});

// ---- Reduced motion, and no script: the poster alone. -----------------------------------
for (const [what, opts] of [["reduced motion", { reducedMotion: "reduce" }], ["no script", { javaScriptEnabled: false }]]) await part(`poster only: ${what}`, async () => {
  const { ctx, page, films, errors } = await open(opts);
  await toSpot(page);
  await page.evaluate(async () => { for (const i of document.querySelectorAll("#side-watch img")) { i.loading = "eager"; try { await i.decode(); } catch {} } });
  const seen = await page.evaluate(() => {
    const shown = document.querySelector("#side-watch .demo:not([hidden])");
    const img = shown?.querySelector("img");
    const r = img?.getBoundingClientRect();
    return {
      poster: !!img && img.complete && img.naturalWidth > 0 && r.width > 100 && getComputedStyle(img).visibility === "visible",
      video: [...document.querySelectorAll("#side-watch video")].some((v) => v.checkVisibility({ opacityProperty: true }) && v.getBoundingClientRect().width > 0),
      pause: !!document.querySelector("#side-watch .demo-pause")?.checkVisibility(),
      tabs: !!document.querySelector('#side-watch [role="tablist"]')?.checkVisibility(),
      panels: document.querySelectorAll("#side-watch .demo:not([hidden])").length,
    };
  });
  check(films.length === 0, `${what}: no film is fetched (${films.join(", ") || "none"})`);
  check(seen.poster && !seen.video && seen.panels === 1, `${what}: the first tab's poster shows, no film (${JSON.stringify(seen)})`);
  check(!seen.pause, `${what}: no pause button (nothing moves)`);
  if (what === "no script") check(!seen.tabs, "no script: the tabs, which could do nothing, are not shown");
  else check(seen.tabs, "reduced motion: the tabs still switch the posters");
  if (what === "reduced motion") {
    await page.locator('#side-watch [role="tab"]').nth(1).click();
    await page.waitForTimeout(800);
    check(films.length === 0, "reduced motion: another tab shows its poster, still fetching no film");
  }
  check(!errors.length, `${what}: no console errors (${errors.slice(0, 3).join(" | ")})`);
  await ctx.close();
});

// ---- Nothing moves. ---------------------------------------------------------------------
for (const [w, h] of [[1440, 900], [390, 844]]) await part(`no shift at ${w}`, async () => {
  const { ctx, page, errors } = await open({ width: w, height: h });
  const box = () => page.evaluate(() => { const f = document.querySelector("#side-watch figure").getBoundingClientRect(); const n = document.querySelector("#side-watch + article, #side-watch ~ article")?.getBoundingClientRect(); return { h: Math.round(f.height * 10) / 10, next: n ? Math.round((n.top + scrollY) * 10) / 10 : null }; });
  const shape = await page.evaluate(() => [...document.querySelectorAll("#side-watch .demo .clip")].map((c) => getComputedStyle(c).aspectRatio));
  const want = w < 768 ? "4/3" : "16/9";
  check(shape.length === 3 && shape.every((a) => a.replace(/\s/g, "") === want), `${w}: every film's box keeps ${want} before anything loads (${shape.join(", ")})`);
  await toSpot(page);
  const at = await box();
  await page.waitForFunction(() => { const v = document.querySelector("#side-watch .demo:not([hidden]) video"); return v && !v.paused && v.readyState > 2; }, null, { timeout: 15000 }).catch(() => {});
  const playing = await box();
  const sizes = [];
  for (const i of [1, 2, 0]) {
    await page.locator('#side-watch [role="tab"]').nth(i).click();
    await page.waitForTimeout(700);
    sizes.push(await box());
  }
  const all = [at, playing, ...sizes];
  check(all.every((b) => b.h === at.h && b.next === at.next), `${w}: the figure and the next spotlight stay put as the film comes in and tabs change (${all.map((b) => `${b.h}/${b.next}`).join(", ")})`);
  const shifts = await page.evaluate(() => window.__shifts.filter((s) => s.value > 0.0001));
  const inDemos = shifts.filter((s) => s.nodes.some((n) => /demo|clip|spot/.test(String(n))));
  check(inDemos.length === 0, `${w}: no layout shift in the spotlight (${inDemos.map((s) => `${s.value.toFixed(4)} ${s.nodes.join("+")}`).join("; ") || "none"})`);
  check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${w}: no sideways scroll`);
  // The pause button: on the caption row under the film, right-aligned, its middle on the
  // theme's line, clear of the film (the app's window) and of the theme's words.
  const row = await page.evaluate(() => {
    const b = document.querySelector("#side-watch .demo-pause").getBoundingClientRect();
    const shown = document.querySelector("#side-watch .demo:not([hidden])");
    const clip = shown.querySelector(".clip").getBoundingClientRect();
    const k = shown.querySelector(".theme-k");
    const r = document.createRange();
    r.selectNodeContents(k);
    const words = r.getBoundingClientRect();
    const line = k.getBoundingClientRect();
    return { top: b.top, bottom: b.bottom, left: b.left, right: b.right, mid: (b.top + b.bottom) / 2, clipBottom: clip.bottom, clipRight: clip.right, lineMid: (line.top + line.bottom) / 2, wordsRight: words.right };
  });
  check(row.top >= row.clipBottom && Math.abs(row.mid - row.lineMid) <= 2 && Math.abs(row.right - row.clipRight) <= 1 && row.left > row.wordsRight, `${w}: the pause button sits on the caption row, right-aligned, clear of the film and the theme's name (${JSON.stringify(Object.fromEntries(Object.entries(row).map(([k, v]) => [k, Math.round(v * 10) / 10])))})`);
  if (w === 390) {
    const src = (await state(page))[0]?.src || "";
    const offered = await page.evaluate(() => [...document.querySelectorAll("#side-watch .demo:not([hidden]) video source")].map((x) => x.type));
    check(/-p\.mp4(\?|$)/.test(src) && offered.join() === "video/mp4", `390: a phone gets its own 4:3 cut, offered as MP4 (H.264) alone (${src.replace(/^.*\/demos\//, "")}; ${offered.join(", ")})`);
  }
  check(!errors.length, `${w}: no console errors (${errors.slice(0, 3).join(" | ")})`);
  await ctx.close();
});

// ---- The fallback: no WebM, the MP4. -------------------------------------------------------
await part("fallback", async () => {
  const { ctx, page, errors } = await open({ noWebm: true });
  await toSpot(page);
  await page.waitForFunction(() => { const v = document.querySelector("#side-watch .demo:not([hidden]) video"); return v && !v.paused && v.readyState > 2; }, null, { timeout: 20000 }).catch(() => {});
  const s = (await state(page))[0];
  check(s?.playing && /\.mp4(\?|$)/.test(s.src), `with WebM refused, the MP4 (H.264) plays (${(s?.src || "nothing").replace(/^.*\/demos\//, "")})`);
  // (The refused WebM is the browser's own console line, not the page's.)
  const own = errors.filter((e) => !/415|Unsupported Media Type|Failed to load resource/.test(e));
  check(!own.length, `no console errors but the refused WebM (${own.slice(0, 3).join(" | ")})`);
  await ctx.close();
});

await browser.close();
server.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
