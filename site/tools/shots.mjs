// The site and the relay's pages, looked at in a real browser (Playwright's Chromium),
// with no network: every theme at a desktop, a tablet and a phone width. Fails when
//   - a page scrolls sideways (scrollWidth > innerWidth),
//   - the browser says anything went wrong (a console error: a script's, or the
//     page's own policy refusing something),
//   - any text drawn reads under 4.5:1 (3:1 for large text) against what is drawn
//     behind it: measured on the pixels, every glyph box's background as painted with
//     the words taken away, over gradients, pictures and the hero's wall too,
//   - a word is broken across two lines (as a narrow table can, mid-word),
//   - an old link no longer leads anywhere,
// and writes every shot, full size, and a contact sheet of them to OUT:
//   PLAYWRIGHT=/path/to/node_modules/playwright OUT=/tmp/shots node site/tools/shots.mjs
// (PLAYWRIGHT: where the playwright package is, when it isn't installed here;
// CHROMIUM: a Chromium to run instead of Playwright's own.)
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRequire } from "node:module";
import { serve } from "./serve.mjs";
import { IDS } from "../../relay/src/brand.js";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const OUT = process.env.OUT || "/tmp/noobify-shots";
mkdirSync(OUT, { recursive: true });
// (Any free port.)
const server = await serve(0);
const ORIGIN = `http://localhost:${server.address().port}`;
const browser = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});
// The pixels are read on a blank page of their own (a page's policy wouldn't load them).
const ruler = await (await browser.newContext()).newPage();

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

// A shared playlist, for its page.
const made = await (await fetch(`${ORIGIN}/api/lists`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ title: "Friday night", ttl: 86400, tracks: [{ u: "youtube:dQw4w9WgXcQ", t: "Never Gonna Give You Up", a: "Rick Astley" }, { u: "youtube:9bZkp7q19f0", t: "Gangnam Style", a: "PSY" }, { u: "youtube:kJQP7kiw5Fk", t: "Despacito", a: "Luis Fonsi" }] }) })).json();

const SITE = ["/", "/privacy", "/nope"];
// (A party's page as it is live, between songs, and with its room not answering: serve.mjs's rooms.)
const PARTY = { live: "/p/LiveParty0123456789ab", idle: "/p/IdleParty0123456789ab", private: "/p/PrivParty0123456789ab" };
const RELAY = ["/releases", "/discord/connect", PARTY.live, PARTY.idle, PARTY.private, `/l/${made.id}`, "/song?u=youtube:dQw4w9WgXcQ&t=Never%20Gonna%20Give%20You%20Up&a=Rick%20Astley"];
// (Every theme at a desktop, a tablet and a phone; Midnight alone at 1024 and 1920 too.)
const SIZES = [[1440, 900], [768, 1024], [390, 844], [1024, 768], [1920, 1080]];
const EVERY_THEME = [1440, 768, 390];
// (The Discord page keeps the relay's old look: Midnight alone.)
const ONE_LOOK = ["/discord/connect"];
const name = (path) => (path === "/" ? "home" : Object.entries(PARTY).find(([, p]) => p === path) ? `p-${Object.entries(PARTY).find(([, p]) => p === path)[0]}` : path.replace(/^\//, "").replace(/[^A-Za-z0-9]+/g, "-").slice(0, 24));

// Every pixel's contrast with the words drawn on it, in the page itself: `shot` is
// the page with every word made see-through, `boxes` where each run of words is.
const MEASURE = async ({ shot, boxes }) => {
  const img = new Image();
  img.src = shot;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = img.width;
  c.height = img.height;
  const g = c.getContext("2d", { willReadFrequently: true });
  g.drawImage(img, 0, 0);
  const lin = (v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  const lum = (r, gg, b) => 0.2126 * lin(r) + 0.7152 * lin(gg) + 0.0722 * lin(b);
  const out = [];
  for (const b of boxes) {
    const x = Math.max(0, Math.floor(b.x)), y = Math.max(0, Math.floor(b.y));
    const w = Math.min(c.width - x, Math.ceil(b.w)), h = Math.min(c.height - y, Math.ceil(b.h));
    if (w < 2 || h < 2) continue;
    const d = g.getImageData(x, y, w, h).data;
    const ratios = [];
    // (Every second pixel each way: plenty, and a quarter of the work.)
    for (let j = 0; j < h; j += 2) for (let i = 0; i < w; i += 2) {
      const k = (j * w + i) * 4;
      const [r, gg, bb] = [d[k], d[k + 1], d[k + 2]];
      // The words' colour as drawn: their own over this pixel, at their alpha.
      const a = b.a;
      const t = [b.r * a + r * (1 - a), b.g * a + gg * (1 - a), b.b * a + bb * (1 - a)];
      const L1 = lum(...t), L2 = lum(r, gg, bb);
      ratios.push((Math.max(L1, L2) + 0.05) / (Math.min(L1, L2) + 0.05));
    }
    ratios.sort((p, q) => p - q);
    // The worst of it, past the odd stray pixel (the 3rd percentile).
    out.push({ ...b, ratio: ratios[Math.floor(ratios.length * 0.03)] });
  }
  return out;
};

// Where the words are, and their colour as drawn (alpha times every ancestor's opacity).
const BOXES = () => {
  const parse = (v) => {
    let m = /rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?\)/.exec(v);
    if (m) return [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : +m[4]];
    m = /color\(srgb ([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+))?\)/.exec(v);
    if (m) return [m[1] * 255, m[2] * 255, m[3] * 255, m[4] === undefined ? 1 : +m[4]];
    return null;
  };
  const boxes = [];
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    if (!n.textContent.trim()) continue;
    const el = n.parentElement;
    if (!el || el.closest("svg, script, style, noscript, .sr, [hidden], option, textarea")) continue;
    const css = getComputedStyle(el);
    if (css.visibility !== "visible") continue;
    // (Inside a closed <details>, or otherwise not drawn: nothing to read.)
    if (el.checkVisibility && !el.checkVisibility({ contentVisibilityAuto: true, visibilityProperty: true })) continue;
    let op = 1;
    for (let e = el; e; e = e.parentElement) op *= +getComputedStyle(e).opacity;
    if (op < 0.05) continue;
    const col = parse(css.color);
    if (!col) continue;
    const size = parseFloat(css.fontSize);
    const bold = +css.fontWeight >= 700;
    const large = size >= 24 || (bold && size >= 18.66);
    // What clips it (a box that scrolls or hides its overflow): words past its edge
    // aren't drawn, so they aren't measured.
    const clips = [];
    for (let e = el; e && e !== document.body; e = e.parentElement) {
      const o = getComputedStyle(e);
      if (o.overflowX !== "visible" || o.overflowY !== "visible") clips.push(e.getBoundingClientRect());
    }
    const r = document.createRange();
    r.selectNodeContents(n);
    for (const raw of r.getClientRects()) {
      let [l, t, rt, bt] = [raw.left, raw.top, raw.right, raw.bottom];
      for (const c of clips) [l, t, rt, bt] = [Math.max(l, c.left), Math.max(t, c.top), Math.min(rt, c.right), Math.min(bt, c.bottom)];
      const q = { left: l, top: t, width: rt - l, height: bt - t };
      if (q.width < 3 || q.height < 3) continue;
      const x = q.left + scrollX, y = q.top + scrollY;
      if (x + q.width < 0 || y < 0) continue;
      boxes.push({ x, y, w: q.width, h: q.height, r: col[0], g: col[1], b: col[2], a: col[3] * op, large, hero: !!el.closest(".hero"), text: n.textContent.trim().slice(0, 40), where: el.tagName.toLowerCase() + (el.className && typeof el.className === "string" ? "." + el.className.split(" ")[0] : "") });
    }
  }
  return boxes;
};

const HIDE = `*, *::before, *::after { color: transparent !important; -webkit-text-fill-color: transparent !important; text-shadow: none !important; text-decoration-color: transparent !important; caret-color: transparent !important; }`;
const CALM = `*, *::before, *::after { transition: none !important; animation-play-state: paused !important; }`;

// Pictures that show nothing: a box whose pixels barely vary (a blank, a black frame)
// is one. `boxes` are every picture and clip that should be seen.
// Words broken across two lines: a run of letters (with any comma or full stop after
// it) whose own glyphs sit on more than one line. Hyphenated and slashed words may break
// where they join; code wraps where it must.
const SPLIT = () => {
  const out = [];
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    const el = n.parentElement;
    if (!el || el.closest("code, pre, kbd, script, style, [hidden], .sr") || !el.getClientRects().length) continue;
    for (const m of n.textContent.matchAll(/[\p{L}\p{N}'’]+[,.;:]?/gu)) {
      if (m[0].length < 2) continue;
      const r = document.createRange();
      r.setStart(n, m.index); r.setEnd(n, m.index + m[0].length);
      const tops = new Set([...r.getClientRects()].filter((q) => q.width > 0).map((q) => Math.round(q.top)));
      if (tops.size > 1) out.push(m[0]);
    }
  }
  return out;
};
const BLANK = async ({ shot, boxes }) => {
  const img = new Image();
  img.src = shot;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = img.width;
  c.height = img.height;
  const g = c.getContext("2d", { willReadFrequently: true });
  g.drawImage(img, 0, 0);
  return boxes.map((b) => {
    const x = Math.max(0, Math.floor(b.x)), y = Math.max(0, Math.floor(b.y));
    const w = Math.min(c.width - x, Math.ceil(b.w)), h = Math.min(c.height - y, Math.ceil(b.h));
    const d = g.getImageData(x, y, w, h).data;
    let n = 0, sum = 0, sq = 0, bare = 0;
    for (let k = 0; k < d.length; k += 16) {
      const v = 0.2126 * d[k] + 0.7152 * d[k + 1] + 0.0722 * d[k + 2];
      n++; sum += v; sq += v * v;
      if (d[k + 3] < 255) bare++;
    }
    const sd = Math.sqrt(Math.max(0, sq / n - (sum / n) ** 2));
    // (unpainted: the share of the box the browser drew nothing in at all, as a busy
    // compositor can leave a playing clip in a window this tall.)
    return { ...b, sd, unpainted: bare / n };
  });
};
// Every picture and clip on the page that is shown, and where.
const MEDIA = () =>
  [...document.querySelectorAll(".clip, .crop, .mini-shot img, .city img, .art img")]
    .filter((e) => e.checkVisibility({ visibilityProperty: true }))
    .map((e) => { const r = e.getBoundingClientRect(); return { x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height, what: e.className || e.tagName.toLowerCase(), clip: e.closest("[data-clip]")?.dataset.clip || "" }; })
    .filter((b) => b.w > 20 && b.h > 20);
// Everything in: each picture loaded and, where a clip plays, its film on a frame of its
// own (a clip shows its film once it plays; until then its still).
const SETTLE = async () => {
  const until = Date.now() + 20000;
  const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  for (;;) {
    const clips = [...document.querySelectorAll(".clip")].filter((c) => c.checkVisibility());
    const pending = clips.filter((c) => {
      const img = c.querySelector("img"), v = c.querySelector("video");
      if (img && !(img.complete && img.naturalWidth > 0)) return true;
      if (!v || still || !window.__js) return false;
      return !(c.classList.contains("live") && v.readyState >= 2 && v.currentTime > 0.2);
    });
    const imgs = [...document.images].filter((i) => i.checkVisibility() && !i.complete);
    if ((!pending.length && !imgs.length) || Date.now() > until) {
      // (Loaded isn't drawn: each picture decoded before the shot.)
      await Promise.all([...document.images].filter((i) => i.checkVisibility()).map((i) => i.decode().catch(() => {})));
      return pending.map((c) => c.dataset.clip || c.className);
    }
    await wait(150);
  }
};
// The face the browser really drew an element's words in (not the one asked for).
async function faceOf(page, selector) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  const { root } = await cdp.send("DOM.getDocument", { depth: -1 });
  const { nodeId } = await cdp.send("DOM.querySelector", { nodeId: root.nodeId, selector });
  const { fonts } = nodeId ? await cdp.send("CSS.getPlatformFontsForNode", { nodeId }) : { fonts: [] };
  await cdp.detach();
  return fonts.map((f) => f.familyName).join(", ") || "none";
}
// Pixels that differ between two shots of one layout, inside each box: where the hero's
// wall lights what sits behind a word.
const DIFF = async ({ a, b, boxes }) => {
  const load = async (src) => {
    const img = new Image();
    img.src = src;
    await img.decode();
    const c = document.createElement("canvas");
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext("2d", { willReadFrequently: true });
    g.drawImage(img, 0, 0);
    return g;
  };
  const [ga, gb] = [await load(a), await load(b)];
  return boxes.map((x) => {
    const da = ga.getImageData(Math.floor(x.x), Math.floor(x.y), Math.ceil(x.w), Math.ceil(x.h)).data;
    const db = gb.getImageData(Math.floor(x.x), Math.floor(x.y), Math.ceil(x.w), Math.ceil(x.h)).data;
    let lit = 0, n = 0;
    for (let k = 0; k < da.length; k += 4) {
      n++;
      if (Math.max(Math.abs(da[k] - db[k]), Math.abs(da[k + 1] - db[k + 1]), Math.abs(da[k + 2] - db[k + 2])) > 10) lit++;
    }
    return { ...x, lit: lit / n };
  });
};
const png = (buf) => `data:image/png;base64,${buf.toString("base64")}`;

// Styles laid on a page without breaking its policy (no inline <style>: a constructed
// sheet, which CSP leaves alone), so its own refusals still show.
const lay = (page, css) => page.evaluate((text) => { const sheet = new CSSStyleSheet(); sheet.replaceSync(text); document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet]; }, css);

async function look(path, theme, [w, h], { motion = true } = {}) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, reducedMotion: motion ? "no-preference" : "reduce", deviceScaleFactor: 1 });
  // Nothing leaves this computer: noobify.xyz's own files (the relay's pages name it in
  // full) come from here, and a cover from elsewhere is the site's own icon.
  await ctx.route(/^https?:\/\/(?!localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "noobify.xyz") {
      const here = await fetch(ORIGIN + url.pathname + url.search);
      return route.fulfill({ status: here.status, headers: Object.fromEntries(here.headers), body: Buffer.from(await here.arrayBuffer()) });
    }
    if (/\.(png|jpe?g|webp)(\?|$)|ytimg|scdn|githubusercontent/.test(url.href)) return route.fulfill({ path: new URL("../public/icon-512.png", import.meta.url).pathname });
    return route.abort();
  });
  if (theme) await ctx.addInitScript((t) => localStorage.setItem("noobify-theme", t), theme);
  await ctx.addInitScript(() => (window.__js = true));
  const page = await ctx.newPage();
  const errors = [];
  // (Two the pages mean: the 404 page's own status, and a song or party page opening
  // noobify by itself on a desktop, which a browser with nobody at it refuses.)
  page.on("console", (m) => m.type() === "error" && !(path === "/nope" && /status of 404/.test(m.text())) && !/Not allowed to launch 'noobify:'/.test(m.text()) && errors.push(m.text()));
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(ORIGIN + path, { waitUntil: "networkidle" });
  // Everything in: what comes as it's reached, and the pictures that wait for it.
  await page.evaluate(async () => {
    document.querySelectorAll(".reveal").forEach((e) => e.classList.add("seen"));
    for (const img of document.querySelectorAll('img[loading="lazy"]')) img.loading = "eager";
    await Promise.all([...document.images].map((i) => (i.complete ? 0 : new Promise((ok) => ((i.onload = i.onerror = ok), setTimeout(ok, 3000))))));
  });
  await lay(page, CALM);
  await page.waitForTimeout(motion ? 900 : 200);
  const [sw, iw] = await page.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
  const wore = await page.evaluate(() => document.documentElement.dataset.theme || "midnight");
  return { ctx, page, errors, sw, iw, wore };
}

const report = [];
const shots = [];
// (ONLY=home,privacy and THEMES=midnight,dusk keep a run short.)
const only = process.env.ONLY ? process.env.ONLY.split(",") : null;
const themes = process.env.THEMES ? process.env.THEMES.split(",") : IDS;
for (const theme of themes) {
  for (const size of SIZES) {
    for (const path of [...SITE, ...RELAY]) {
      if (only && !only.includes(name(path))) continue;
      if (theme !== "midnight" && (ONE_LOOK.includes(path) || !EVERY_THEME.includes(size[0]))) continue;
      const { ctx, page, errors, sw, iw, wore } = await look(path, theme, size);
      const tag = `${name(path)} ${theme} ${size[0]}`;
      check(sw <= iw, `${tag}: no sideways scroll (${sw} <= ${iw})`);
      check(errors.length === 0, `${tag}: no console errors${errors.length ? ": " + errors.join(" | ").slice(0, 300) : ""}`);
      if (!ONE_LOOK.includes(path)) check(wore === theme, `${tag}: wears ${theme}`);
      // The first screen, full size, for the sheet; the whole page too.
      const file = `${name(path)}-${theme}-${size[0]}.png`;
      // The site's words in Selawik, the face it ships, not a system stand-in.
      if (SITE.includes(path)) {
        const face = await faceOf(page, path === "/" ? "h1 > span" : "h1");
        check(/^Selawik$/.test(face), `${tag}: the headline is drawn in Selawik (${face})`);
      }
      await page.screenshot({ path: join(OUT, file) });
      shots.push({ file, path, theme, size });
      // The whole page, in a window as tall as it (so the shot and every box below are
      // of one layout: a full-page shot would grow the window under it), once every
      // picture is in and every clip that plays is on a frame of its own.
      for (let i = 0; i < 3; i++) {
        const tall = await page.evaluate(() => document.documentElement.scrollHeight);
        await page.setViewportSize({ width: size[0], height: Math.min(tall, 30000) });
        await page.waitForTimeout(150);
      }
      const late = await page.evaluate(SETTLE);
      // A box left unpainted is the shot's fault, not the page's: taken again, up to
      // three times, before it counts.
      let whole, media;
      for (let i = 0; i < 3; i++) {
        await page.waitForTimeout(200 + 800 * i);
        whole = await page.screenshot();
        media = await ruler.evaluate(BLANK, { shot: png(whole), boxes: await page.evaluate(MEDIA) });
        if (!media.some((m) => m.unpainted > 0.01)) break;
      }
      if (size[0] !== 768 && (theme === "midnight" || size[0] !== 1440 || path === "/")) writeFileSync(join(OUT, `full-${file}`), whole);
      const blank = media.filter((m) => m.sd < 4 || m.unpainted > 0.01);
      check(late.length === 0 && blank.length === 0, `${tag}: all ${media.length} pictures and clips show something${late.length ? "; still loading: " + late.join(", ") : ""}${blank.length ? "; blank: " + blank.map((m) => `${m.clip || m.what} (sd ${m.sd.toFixed(1)}, ${(m.unpainted * 100).toFixed(0)}% unpainted)`).join(", ") : ""}`);
      const split = await page.evaluate(SPLIT);
      check(split.length === 0, `${tag}: no word broken across two lines${split.length ? ": " + split.slice(0, 8).join(", ") : ""}`);
      const boxes = await page.evaluate(BOXES);
      await lay(page, HIDE);
      await page.waitForTimeout(60);
      // (The window itself, not a full-page shot: that would resize it once more, and a
      // page that grows with its window, as the 404 page's centring does, would move.)
      const bareShot = await page.screenshot();
      const measured = await ruler.evaluate(MEASURE, { shot: png(bareShot), boxes });
      // The hero's words off its wall: with the wall taken away nothing behind a word
      // changes (so no word sits on a lit column).
      if (path === "/") {
        const words = boxes.filter((b) => b.hero);
        await lay(page, ".stage, .stage-still { visibility: hidden !important; }");
        await page.waitForTimeout(60);
        const off = await ruler.evaluate(DIFF, { a: png(bareShot), b: png(await page.screenshot()), boxes: words });
        const on = off.filter((m) => m.lit > 0.005);
        check(words.length > 5 && on.length === 0, `${tag}: no word of the hero's (${words.length}) sits on its wall${on.length ? "; on it: " + on.map((m) => `"${m.text}" ${(m.lit * 100).toFixed(1)}%`).join("; ") : ""}`);
      }
      const low = measured.filter((m) => m.ratio < (m.large ? 3 : 4.5));
      check(measured.length > 5 && low.length === 0, `${tag}: all ${measured.length} runs of text read at 4.5:1 (3:1 large) or more as drawn${low.length ? "; under: " + low.slice(0, 6).map((m) => `${m.ratio.toFixed(2)} "${m.text}" ${m.where}`).join("; ") : ""}`);
      report.push({ tag, worst: Math.min(...measured.map((m) => m.ratio)), n: measured.length, low: low.map((m) => ({ ratio: +m.ratio.toFixed(2), text: m.text, where: m.where })) });
      await ctx.close();
    }
  }
}

// Less motion asked for: the hero stands still (the still wall, no canvas shown), and
// its words still read over it.
{
  const { ctx, page } = await look("/", "midnight", [1440, 900], { motion: false });
  const s = await page.evaluate(() => ({ canvas: document.querySelector("canvas.stage").classList.contains("on"), still: getComputedStyle(document.querySelector(".stage-still")).display }));
  check(!s.canvas && s.still !== "none", "less motion: the hero's wall is the still one, the canvas never shown");
  await page.screenshot({ path: join(OUT, "home-reduced-motion-1440.png") });
  await ctx.close();
}
// The hero plays only while it can be seen, in a tab that's showing.
{
  const { ctx, page } = await look("/", "midnight", [1440, 900]);
  const frames = () => page.evaluate(() => new Promise((ok) => { const c = document.querySelector("canvas.stage"); const before = c.toDataURL(); setTimeout(() => ok(before !== c.toDataURL()), 400); }));
  check(await frames(), "the hero's wall moves while it's on screen");
  await page.evaluate(() => scrollTo(0, 3000));
  await page.waitForTimeout(300);
  check(!(await frames()), "and stops once it's scrolled away");
  await ctx.close();
}
// Without script: whole, in Midnight, the still wall shown, no switcher to press.
{
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, javaScriptEnabled: false });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/", { waitUntil: "networkidle" });
  const s = await page.evaluate(() => ({ bg: getComputedStyle(document.body).backgroundColor, still: getComputedStyle(document.querySelector(".stage-still")).display, menu: getComputedStyle(document.querySelector(".theme-menu")).display, h1: document.querySelector("h1").getBoundingClientRect().height }));
  check(s.bg === "rgb(0, 0, 0)" && s.still !== "none" && s.menu === "none" && s.h1 > 40, `without JavaScript: Midnight, the still wall, no theme menu (${JSON.stringify(s)})`);
  await page.screenshot({ path: join(OUT, "home-no-js-1440.png") });
  await ctx.close();
}
// A first visit, nothing cached, the fonts never seen: the headline comes up in
// Selawik, and nothing jumps when it does (a late font swaps in over a stand-in sized to
// it). Also over a slow connection, where the font is likeliest late.
for (const slow of [false, true]) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await ctx.addInitScript(() => {
    window.__shift = 0;
    new PerformanceObserver((l) => {
      for (const e of l.getEntries()) if (!e.hadRecentInput) window.__shift += e.value;
    }).observe({ type: "layout-shift", buffered: true });
  });
  const page = await ctx.newPage();
  if (slow) {
    const cdp = await ctx.newCDPSession(page);
    await cdp.send("Network.enable");
    await cdp.send("Network.emulateNetworkConditions", { offline: false, latency: 300, downloadThroughput: (1.6 * 1024 * 1024) / 8, uploadThroughput: (750 * 1024) / 8 });
  }
  await page.goto(ORIGIN + "/", { waitUntil: "load", timeout: 120000 });
  const f = await page.evaluate(async () => {
    await document.fonts.ready;
    return { regular: document.fonts.check('400 16px "Selawik"'), semibold: document.fonts.check('600 16px "Selawik"'), mono: document.fonts.check('500 13px "JetBrains Mono"'), shift: window.__shift, preloaded: [...document.querySelectorAll('link[rel="preload"][as="font"]')].length };
  });
  const face = await faceOf(page, "h1 > span");
  const kicker = await faceOf(page, ".kicker span");
  check(f.regular && f.semibold && f.mono && face === "Selawik" && kicker === "JetBrains Mono" && f.preloaded === 3 && f.shift < 0.05, `a cold first visit${slow ? " on a slow connection" : ""} draws the headline in Selawik and the kicker in JetBrains Mono, without a jump (${JSON.stringify({ ...f, shift: +f.shift.toFixed(4), face, kicker })})`);
  if (!slow) await page.screenshot({ path: join(OUT, "home-cold-1440.png") });
  await ctx.close();
}
// Without script, and with less motion: every picture still shows (the stills), none blank.
for (const mode of ["no script", "less motion"]) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, javaScriptEnabled: mode !== "no script", reducedMotion: mode === "less motion" ? "reduce" : "no-preference" });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/", { waitUntil: "networkidle" });
  for (let i = 0; i < 3; i++) {
    const tall = await page.evaluate(() => document.documentElement.scrollHeight);
    await page.setViewportSize({ width: 1440, height: tall });
    await page.waitForTimeout(400);
  }
  await page.waitForLoadState("networkidle");
  const late = await page.evaluate(SETTLE);
  const whole = await page.screenshot();
  const media = await ruler.evaluate(BLANK, { shot: png(whole), boxes: await page.evaluate(MEDIA) });
  const blank = media.filter((m) => m.sd < 4 || m.unpainted > 0.01);
  check(media.length >= 7 && late.length === 0 && blank.length === 0, `${mode}: all ${media.length} pictures show a still${blank.length ? "; blank: " + blank.map((m) => m.clip || m.what).join(", ") : ""}${late.length ? "; not in: " + late.join(", ") : ""}`);
  writeFileSync(join(OUT, `full-home-${mode.replace(" ", "-")}-1440.png`), whole);
  await ctx.close();
}
// No flash: a theme picked before is on <html> before the first paint (set by the
// head's script, before the body is even read).
{
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await ctx.addInitScript(() => {
    localStorage.setItem("noobify-theme", "ember");
    // Whatever the page wears when its body first appears.
    new MutationObserver((_, o) => {
      if (document.body) {
        window.__first = document.documentElement.dataset.theme || "none";
        o.disconnect();
      }
    }).observe(document, { childList: true, subtree: true });
  });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/privacy");
  check((await page.evaluate(() => window.__first)) === "ember", "a picked theme is worn before the body is drawn (no flash of Midnight)");
  await ctx.close();
}
// The switcher, by keyboard alone: Tab to the bar's menu, open it, arrow to a theme,
// Enter; the page wears it, remembers it, and the next page does too.
{
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/", { waitUntil: "networkidle" });
  let found = false;
  for (let i = 0; i < 20 && !found; i++) {
    await page.keyboard.press("Tab");
    found = await page.evaluate(() => document.activeElement?.closest("summary") && document.activeElement.parentElement.classList.contains("theme-menu"));
  }
  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  for (let i = 0; i < 2; i++) await page.keyboard.press("ArrowDown");
  const aimed = await page.evaluate(() => document.activeElement?.dataset.wear);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  const after = await page.evaluate(() => ({ theme: document.documentElement.dataset.theme, kept: localStorage.getItem("noobify-theme"), open: document.querySelector(".theme-menu").open, bg: getComputedStyle(document.body).backgroundColor, focus: document.activeElement?.tagName }));
  check(found && aimed === "ember" && after.theme === "ember" && after.kept === "ember" && !after.open && after.bg === "rgb(15, 10, 8)" && after.focus === "SUMMARY", `the theme menu works by keyboard: Tab, Enter, arrows, Enter (${JSON.stringify({ found, aimed, ...after })})`);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  check(!(await page.evaluate(() => document.querySelector(".theme-menu").open)), "and Escape closes it");
  // The themes section's own buttons too.
  await page.click('.swatches [data-wear="moss"]');
  const moss = await page.evaluate(() => ({ t: document.documentElement.dataset.theme, bg: getComputedStyle(document.body).backgroundColor, pressed: document.querySelector('.swatches [data-wear="moss"]').getAttribute("aria-pressed"), readout: document.querySelector('[data-token="accent"]').textContent }));
  check(moss.t === "moss" && moss.bg === "rgb(10, 14, 11)" && moss.pressed === "true" && moss.readout === "#70d0a2", `the themes section repaints the whole page live (${JSON.stringify(moss)})`);
  await page.goto(ORIGIN + "/privacy", { waitUntil: "networkidle" });
  check((await page.evaluate(() => getComputedStyle(document.body).backgroundColor)) === "rgb(10, 14, 11)", "and the next page wears it too");
  await ctx.close();
}
// Old links: every place the site and others link to still answers.
{
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/", { waitUntil: "networkidle" });
  const ids = await page.evaluate(() => ["top", "cover-h", "features", "memory", "native", "for", "compare", "themes", "privacy", "faq", "download", "platforms", "verify"].filter((id) => !document.getElementById(id)));
  check(ids.length === 0, `the home page's anchors old and new are all there${ids.length ? ": missing " + ids : ""}`);
  const hrefs = await page.evaluate(() => [...new Set([...document.querySelectorAll("a[href^='/'], a[href^='#']")].map((a) => a.getAttribute("href")))]);
  for (const href of hrefs) {
    if (href.startsWith("#")) {
      check(await page.evaluate((id) => !!document.getElementById(id), href.slice(1)), `${href} is on the page`);
      continue;
    }
    const answer = await fetch(ORIGIN + href.split("#")[0], { redirect: "manual" });
    check(answer.status === 200 || answer.status === 302, `${href} answers (${answer.status})`);
  }
  for (const old of ["/privacy", "/privacy.html", "/releases", "/releases/", "/download", "/get", "/llms.txt", "/sitemap.xml", "/robots.txt", "/site.webmanifest", "/favicon.svg", "/og.jpg".replace("/og", "/img/og")]) {
    const answer = await fetch(ORIGIN + old, { redirect: "manual" });
    check(answer.status === 200 || answer.status === 302, `${old} still answers (${answer.status})`);
  }
  await ctx.close();
}

// The home page's measures: no longer than it was (12,300 px at 1440), the FAQ's two
// columns and the three checks beside the download each as tall as the others (2 px).
for (const w of [1440, 1024, 1920]) {
  const ctx = await browser.newContext({ viewport: { width: w, height: 900 } });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/", { waitUntil: "networkidle" });
  await page.evaluate(() => document.querySelectorAll(".reveal").forEach((e) => e.classList.add("seen")));
  await page.waitForTimeout(300);
  const m = await page.evaluate(() => ({
    tall: document.documentElement.scrollHeight,
    faq: [...document.querySelectorAll(".faq-col")].map((e) => e.getBoundingClientRect().height),
    checks: [...document.querySelectorAll(".checks > li")].map((e) => e.getBoundingClientRect().height),
    qs: [...document.querySelectorAll(".faq-col")].map((e) => e.querySelectorAll("details").length),
  }));
  const even = (hs) => hs.length > 1 && Math.max(...hs) - Math.min(...hs) <= 2;
  if (w === 1440) check(m.tall <= 12300, `the home page at 1440 is ${m.tall} px tall (no more than 12,300)`);
  check(m.qs.join() === "7,7" && even(m.faq), `${w}: the FAQ's two columns, 7 questions each, as tall as each other (${m.faq.map(Math.round).join(", ")})`);
  check(m.checks.length === 3 && even(m.checks), `${w}: the three checks beside the download as tall as each other (${m.checks.map(Math.round).join(", ")})`);
  await ctx.close();
}
// The sides' takes switch with no script (radios and CSS), and with one.
for (const js of [false, true]) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, javaScriptEnabled: js });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/", { waitUntil: "networkidle" });
  const shown = () => page.evaluate(() => [...document.querySelectorAll("#side-watch .frames > *")].map((f) => getComputedStyle(f).display !== "none" && getComputedStyle(f).visibility !== "hidden"));
  const before = await shown();
  await page.click('label[for="take-watch-2"]');
  await page.waitForTimeout(100);
  const after = await shown();
  check(before[0] && !before[1] && after[1] && !after[0], `${js ? "with" : "without"} script: a side's takes switch its picture (${before} → ${after})`);
  await ctx.close();
}
// The relay's pages: /releases leads to each version's tag, says when there is no
// checksum; a party's page names it once; their dots paint the page and keep it.
{
  const rel = await (await fetch(ORIGIN + "/releases")).text();
  check(["0.5.5", "0.5.4", "0.5.4-beta.5", "0.5.3"].every((v) => rel.includes(`href="https://github.com/Xylloz/noobify/releases/tag/v${v}"`)) && rel.includes("No SHA-256 was published for this version."), "/releases: every version's GitHub tag, and a version with no checksum says so");
  for (const [state, path] of Object.entries(PARTY)) {
    const html = await (await fetch(ORIGIN + path)).text();
    const live = html.includes('class="pill pill-live"');
    // (In what the page shows: its title and link preview say it too.)
    check((html.slice(html.indexOf("<body")).match(/A listening party/g) || []).length <= 1 && !html.includes("New to noobify?") && live === (state === "live") && html.includes("Listen in your browser") && !/<(a|button)[^>]*>[^<]*Listen in your browser/.test(html), `/p ${state}: named once, live only when it is, the web player only said to be coming`);
  }
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  await page.goto(ORIGIN + "/releases", { waitUntil: "networkidle" });
  await page.click('.dots [data-wear="sakura"]');
  const s = await page.evaluate(() => ({ t: document.documentElement.dataset.theme, kept: localStorage.getItem("noobify-theme"), pressed: document.querySelector('.dots [data-wear="sakura"]').getAttribute("aria-pressed") }));
  await page.goto(ORIGIN + PARTY.live, { waitUntil: "networkidle" });
  const next = await page.evaluate(() => document.documentElement.dataset.theme);
  await page.goto(ORIGIN + "/", { waitUntil: "networkidle" });
  const home = await page.evaluate(() => document.documentElement.dataset.theme);
  check(s.t === "sakura" && s.kept === "sakura" && s.pressed === "true" && next === "sakura" && home === "sakura", `a relay page's dots paint it, and the site and its other pages keep it (${JSON.stringify({ ...s, next, home })})`);
  await ctx.close();
  // Without script: whole, in Midnight, no dots to press, nothing left blank.
  const off = await browser.newContext({ viewport: { width: 390, height: 844 }, javaScriptEnabled: false });
  const p2 = await off.newPage();
  for (const path of [PARTY.live, "/releases", `/l/${made.id}`]) {
    await p2.goto(ORIGIN + path, { waitUntil: "networkidle" });
    const n = await p2.evaluate(() => ({ dots: getComputedStyle(document.querySelector(".dots")).display, sw: document.documentElement.scrollWidth, iw: innerWidth, h1: document.querySelector("h1")?.textContent }));
    check(n.dots === "none" && n.sw <= n.iw && n.h1, `without script, ${path.slice(0, 12)}: whole, no dots to press, no sideways scroll (${JSON.stringify(n)})`);
  }
  await off.close();
}

// The contact sheet: each first screen at its full size, laid out on one page.
{
  const pick = shots.filter((s) => (["midnight", "dusk", "ember", "skyline"].includes(s.theme) && s.size[0] !== 768 && s.path === "/") || (s.theme === "midnight" && s.size[0] !== 768 && s.path !== "/" && s.path !== "/nope"));
  const html = `<!doctype html><body style="margin:0;background:#111;color:#ddd;font:14px system-ui;padding:24px"><h1 style="font-size:20px">noobify.xyz: ${pick.length} first screens</h1><div style="display:flex;flex-wrap:wrap;gap:24px;align-items:flex-start">${pick
    .map((s) => `<figure style="margin:0"><img src="${s.file}" style="width:${s.size[0] === 390 ? 195 : 720}px;display:block;border:1px solid #333"><figcaption>${s.path} · ${s.theme} · ${s.size.join("×")}</figcaption></figure>`)
    .join("")}</div></body>`;
  writeFileSync(join(OUT, "sheet.html"), html);
  const ctx = await browser.newContext({ viewport: { width: 2400, height: 1000 } });
  const page = await ctx.newPage();
  await page.goto(`file://${join(OUT, "sheet.html")}`);
  await page.waitForTimeout(500);
  await page.screenshot({ path: join(OUT, "contact-sheet.png"), fullPage: true });
  await ctx.close();
}
writeFileSync(join(OUT, "contrast.json"), JSON.stringify(report, null, 1));

await browser.close();
server.close();
console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
