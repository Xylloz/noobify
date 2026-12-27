// The playtest polish, in a real browser against the staging relay:
//  - "No one yet": one centred stack, one Retry button, quiet links;
//  - Now Playing: the video is a 16:9 picture at 1440, 960 and 375 (Theater and Lyrics on and off), never portrait, and
//    never under the title, the bar, the lyrics or a visualizer; the Aurora view draws no box and no bars;
//    "Tap for sound" is a control of the bar; a song with no words folds the empty rail away.
// STILLS_DIR=<folder> also writes the pictures. Needs PLAYWRIGHT and CHROMIUM.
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
const SIZES = [[1440, 900], [960, 700], [375, 812]];
const PHONES = [[320, 568], [375, 812], [390, 844]];

async function open(w, h, url, { lyrics = true } = {}) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, hasTouch: w < 600, isMobile: w < 600 });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  if (!lyrics) await ctx.route(/\/api\/lyrics/, (r) => r.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify({ synced: [], plain: false, source: "test" }) }));
  const page = await ctx.newPage();
  await page.goto(stack.site + url, { waitUntil: "load" });
  return { ctx, page };
}
const shot = async (page, name) => STILLS && (await page.screenshot({ path: `${STILLS}/${name}.png` }));

try {
  // ---- nobody yet ----
  for (const [w, h] of SIZES) {
    const { ctx, page } = await open(w, h, "/live/duet");
    await ctx.route(/\/api\/match\/[^/]+\/status/, (r) => r.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify({ status: "timeout", reason: "no_one" }) }));
    await page.waitForSelector(".start-btn");
    await page.click(".start-btn");
    await page.waitForSelector(".empty-stack", { timeout: 15000 });
    await wait(300);
    const m = await page.evaluate(() => {
      const r = (e) => e.getBoundingClientRect();
      const btns = [...document.querySelectorAll(".empty-actions .empty-btn")].map((b) => ({ t: b.textContent.trim(), h: r(b).height, mid: r(b).top + r(b).height / 2, left: r(b).left, right: r(b).right }));
      const stack = r(document.querySelector(".empty-stack"));
      const lede = document.querySelector(".empty-stack .lede");
      return { btns, links: [...document.querySelectorAll(".empty-links > *")].map((a) => a.textContent.trim()), cx: stack.left + stack.width / 2, vw: innerWidth, balance: getComputedStyle(lede).textWrap, maxw: r(lede).width, sw: document.documentElement.scrollWidth - innerWidth };
    });
    check(m.btns.length === 1 && m.btns[0].t === "Retry", `${w}: empty queue has Retry and no mood to change to (${m.btns.map((b) => b.t)})`);
    check(Math.abs(m.btns[0].h - 44) <= 1, `${w}: the button is 44px high (${m.btns[0].h})`);
    check(Math.abs((m.btns[0].left + m.btns[0].right) / 2 - m.cx) <= 1, `${w}: the button stands on the stack's centre line`);
    check(m.links.join("|") === "Change interests|Jump into House Radio|Back to Start", `${w}: three quiet links (${m.links})`);
    check(Math.abs(m.cx - m.vw / 2) <= 2 && m.balance === "balance" && m.maxw <= 40 * 16 && m.sw <= 0, `${w}: the stack is centred, text balanced, no sideways scroll`);
    await shot(page, `${w}-no-one-yet`);
    if (w === 1440) {
      // Retry queues again, in the one pool
      const asked = [];
      page.on("request", (rq) => /\/api\/match\/[^/]+\/enqueue/.test(rq.url()) && asked.push(rq.url()));
      await page.click(".empty-btn >> text=Retry");
      await wait(1500);
      check(asked.length === 1 && /\/match\/anything\/enqueue/.test(asked[0]), `Retry queues once, in the one pool (${asked.map((u) => u.split("/api/")[1])})`);
    }
    await ctx.close();
  }

  // nobody yet: only Retry, and nothing is queued again by itself
  {
    const { ctx, page } = await open(1280, 800, "/live/duet");
    await ctx.route(/\/api\/match\/[^/]+\/status/, (r) => r.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: JSON.stringify({ status: "timeout", reason: "no_one" }) }));
    const asked = [];
    page.on("request", (rq) => /\/api\/match\/[^/]+\/enqueue/.test(rq.url()) && asked.push(rq.url()));
    await page.waitForSelector(".start-btn");
    await page.click(".start-btn");
    await page.waitForSelector(".empty-stack", { timeout: 15000 });
    await wait(1500);
    const names = await page.$$eval(".empty-actions .empty-btn", (b) => b.map((x) => x.textContent.trim()));
    check(names.length === 1 && names[0] === "Retry" && asked.length === 1, `nobody yet: only Retry shows and nothing is queued again (${names}, ${asked.length} enqueue)`);
    await ctx.close();
  }

  // ---- Now Playing ----
  const play = async (page) => {
    await page.waitForSelector(".station-card", { timeout: 10000 });
    await page.locator(".station-card").first().locator("button").click();
    await page.waitForSelector(".now-track", { timeout: 12000 });
    await wait(700);
  };
  const MEASURE = () => {
    const R = (s) => { const e = document.querySelector(s); if (!e || e.hidden) return null; const b = e.getBoundingClientRect(); return b.width || b.height ? { l: b.left, t: b.top, r: b.right, b: b.bottom, w: b.width, h: b.height } : null; };
    const hit = (a, b) => a && b && a.l < b.r - 0.5 && b.l < a.r - 0.5 && a.t < b.b - 0.5 && b.t < a.b - 0.5;
    const slot = R(".stage-player-slot");
    const vis = [...document.querySelectorAll(".stage-viz-layer, .stage-viz-canvas")].filter((e) => e.offsetWidth > 0 && getComputedStyle(e).display !== "none");
    const ex = {};
    for (const [k, s] of [["title", ".now-track"], ["bar", "#live-bar"], ["lyrics", ".stage-lyrics-layer"], ["tap", ".tap-sound-pill"], ["strip", ".stage-strip"]]) ex[k] = hit(slot, R(s));
    const lyr = document.querySelector(".stage-lyrics-layer");
    return { slot, ex, viz: vis.length, lyrDisplay: lyr ? getComputedStyle(lyr).display : "none", tapInBar: !!document.querySelector("#live-bar .tap-sound-pill, .deck .tap-sound-pill"), tapUnder: !!document.querySelector(".under .tap-sound-pill"), frameBorder: getComputedStyle(document.querySelector(".stage-frame")).borderTopColor, sw: document.documentElement.scrollWidth - innerWidth, meta: (() => { const d = document.querySelector(".stage-dock-meta"); return d && !d.hidden && getComputedStyle(d).display !== "none" ? d.textContent.trim() : ""; })() };
  };
  for (const [w, h] of SIZES) {
    for (const mode of ["lyrics", "visualizer"]) {
      const { ctx, page } = await open(w, h, "/live/radio");
      await play(page);
      await page.click(`.stage-mode-btn[data-mode="${mode}"]`);
      for (const theater of [false, true]) {
        if (theater) await page.click(".stage-theater-btn");
        await wait(1100);
        const m = await page.evaluate(MEASURE);
        const tag = `${w} ${mode === "lyrics" ? "Lyrics" : "Aurora"}${theater ? " + Theater" : ""}`;
        const ratio = m.slot ? m.slot.w / m.slot.h : 0;
        check(m.slot && Math.abs(ratio / (16 / 9) - 1) <= (w === 375 ? 0.01 : 0.05) && m.slot.h >= 199, `${tag}: the video is 16:9 and at least 200 high (${m.slot && Math.round(m.slot.w)}x${m.slot && Math.round(m.slot.h)}, ${ratio.toFixed(3)})`);
        check(!m.ex.title && !m.ex.bar && !m.ex.lyrics && !m.ex.tap && !m.ex.strip && m.viz === 0, `${tag}: nothing overlaps the video: ${JSON.stringify(m.ex)}, visualizer boxes ${m.viz}`);
        check(m.sw <= 0 && !m.tapUnder, `${tag}: no sideways scroll, no Tap for sound block under the stage`);
        if (mode === "visualizer") check(m.frameBorder === "rgba(0, 0, 0, 0)" || /, 0\)$/.test(m.frameBorder) || m.frameBorder === "transparent", `${tag}: the Aurora view draws no bordered box (${m.frameBorder})`);
        await shot(page, `${w}-${mode === "lyrics" ? "matched-lyrics" : "aurora"}${theater ? "-theater" : ""}`);
      }
      await ctx.close();
    }
    // no words: the empty rail folds away, the picture is centred with the name under it
    const { ctx, page } = await open(w, h, "/live/radio", { lyrics: false });
    await play(page);
    await page.click('.stage-mode-btn[data-mode="lyrics"]');
    await wait(1500);
    const m = await page.evaluate(MEASURE);
    check(m.lyrDisplay === "none" && m.meta.length > 0, `${w}: a song without lyrics shows no empty box and names the track under the video (rail ${m.lyrDisplay}, "${m.meta.slice(0, 30)}")`);
    const ratio = m.slot ? m.slot.w / m.slot.h : 0;
    check(m.slot && Math.abs(ratio / (16 / 9) - 1) <= 0.05 && !m.ex.title && !m.ex.bar, `${w}: without lyrics the video is still 16:9 and clear of the title and bar`);
    await shot(page, `${w}-no-lyrics`);
    await ctx.close();
  }
  // the lyric rail reads at 960 and 1099: 160px or more, and no line is cut hard through its letters (the edges fade)
  for (const [w, h] of [[960, 720], [960, 700], [960, 600], [1099, 700], [1100, 700]]) {
    const { ctx, page } = await open(w, h, "/live/radio");
    await play(page);
    await page.click('.stage-mode-btn[data-mode="lyrics"]');
    for (const theater of [false, true]) {
      if (theater) await page.click(".stage-theater-btn");
      await page.waitForSelector(".lyr-line", { timeout: 8000 });
      await wait(900);
      const m = await page.evaluate(() => {
        const sc = document.querySelector(".lyr-scroll");
        const r = sc.getBoundingClientRect();
        const lyr = document.querySelector(".stage-lyrics-layer").getBoundingClientRect();
        const cs = getComputedStyle(sc);
        const hard = [...sc.querySelectorAll(".lyr-line")].filter((l) => { const b = l.getBoundingClientRect(); return (b.top < r.top - 0.5 && b.bottom > r.top + 0.5) || (b.top < r.bottom - 0.5 && b.bottom > r.bottom + 0.5); }).length;
        return { rail: lyr.height, scroll: r.height, mask: cs.maskImage || cs.webkitMaskImage || "", hard };
      });
      const tag = `${w}x${h}${theater ? " + Theater" : ""}`;
      check(m.rail >= 160, `${tag}: the lyric rail is ${Math.round(m.rail)}px (160 or more)`);
      check(/gradient/.test(m.mask), `${tag}: the rail edges fade (${m.hard} line(s) cut by an edge)`);
      await shot(page, `${w}x${h}-matched-lyrics${theater ? "-theater" : ""}`);
    }
    await ctx.close();
  }
  // "Tap for sound" follows the width both ways, any number of times
  {
    const { ctx, page } = await open(960, 700, "/live/radio");
    await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
    await play(page);
    await page.evaluate(() => { const p = document.querySelector(".tap-sound-pill"); if (p) p.hidden = false; });
    for (const [w, want] of [[960, "acts"], [1280, "deck-m"], [960, "acts"], [1280, "deck-m"]]) {
      await page.setViewportSize({ width: w, height: 800 });
      await wait(500);
      const where = await page.evaluate(() => { const p = document.querySelector(".tap-sound-pill"); return p ? (p.closest(".deck-m") ? "deck-m" : p.closest("#live-bar") ? "acts" : p.parentElement.className) : "none"; });
      check(where === want, `Tap for sound at ${w}px is in ${want} (${where})`);
    }
    await ctx.close();
  }
  // phones: the picture and the rail stay inside the tile, video mode is 16:9, the name is centred without lyrics
  for (const [w, h] of PHONES) {
    for (const mode of ["video", "lyrics", "nolyrics"]) {
      const { ctx, page } = await open(w, h, "/live/radio", { lyrics: mode !== "nolyrics" });
      await play(page);
      if (mode !== "video") await page.click('.stage-mode-btn[data-mode="lyrics"]');
      await wait(1300);
      const m = await page.evaluate(() => {
        const R = (s) => { const e = document.querySelector(s); if (!e || e.hidden || getComputedStyle(e).display === "none") return null; return e.getBoundingClientRect(); };
        const t = R(".stage-t"), s = R(".stage-player-slot"), l = R(".stage-lyrics-layer"), d = R(".stage-dock-meta");
        return { t: t && { l: t.left, r: t.right }, s: s && { l: s.left, r: s.right, w: s.width, h: s.height }, l: l && { l: l.left, r: l.right }, d: d && (d.left + d.right) / 2 };
      });
      const tag = `${w} ${mode === "video" ? "video mode" : mode === "lyrics" ? "Lyrics" : "no lyrics"}`;
      check(m.s && m.s.l >= m.t.l - 0.5 && m.s.r <= m.t.r + 0.5 && (!m.l || (m.l.l >= m.t.l - 0.5 && m.l.r <= m.t.r + 0.5)), `${tag}: the video and the rail sit inside the tile (video ${m.s && Math.round(m.s.l)}..${m.s && Math.round(m.s.r)}, tile ${Math.round(m.t.l)}..${Math.round(m.t.r)})`);
      if (w === 320) check(Math.abs(m.s.w / m.s.h / (16 / 9) - 1) <= 0.03 && m.s.h >= 170, `${tag}: 16:9 at 320 (${Math.round(m.s.w)}x${Math.round(m.s.h)})`);
      else check(Math.abs(m.s.w / m.s.h / (16 / 9) - 1) <= 0.02 && m.s.h >= 199, `${tag}: 16:9 within 2% and 200 high (${Math.round(m.s.w)}x${Math.round(m.s.h)})`);
      if (mode === "nolyrics") check(m.d !== null && Math.abs(m.d - (m.t.l + m.t.r) / 2) <= 2, `${tag}: the name is centred (${m.d && Math.round(m.d)} vs ${Math.round((m.t.l + m.t.r) / 2)})`);
      await shot(page, `${w}x${h}-${mode}`);
      await ctx.close();
    }
  }
  // a short window with Theater: the active lyric line shows without scrolling
  {
    const { ctx, page } = await open(960, 600, "/live/radio");
    await play(page);
    await page.click('.stage-mode-btn[data-mode="lyrics"]');
    await page.click(".stage-theater-btn");
    await page.waitForSelector(".lyr-line", { timeout: 8000 });
    await wait(1500);
    const m = await page.evaluate(() => {
      const t = document.querySelector(".stage-t").getBoundingClientRect();
      const sc = document.querySelector(".lyr-scroll").getBoundingClientRect();
      const a = document.querySelector(".lyr-line.is-active, .lyr-line.active, .lyr-line[aria-current]") || document.querySelector(".lyr-line");
      const b = a.getBoundingClientRect();
      const top = Math.max(t.top, sc.top), bot = Math.min(t.bottom, sc.bottom, innerHeight);
      return { ok: b.top >= top - 0.5 && b.bottom <= bot + 0.5, b: [Math.round(b.top), Math.round(b.bottom)], v: [Math.round(top), Math.round(bot)] };
    });
    check(m.ok, `960x600 + Theater: the active lyric line is in view without scrolling (${m.b} in ${m.v})`);
    await shot(page, "960x600-theater-lyrics");
    await ctx.close();
  }
  // an empty room: the starter card is never clipped, and the bar keeps a readable title on a phone
  for (const [w, h] of [[1440, 900], [960, 700], [768, 1024], [375, 812], [320, 568]]) {
    const { ctx, page } = await open(w, h, "/live/rooms");
    await page.click(".lobby-host");
    await page.fill("#create-room-title", "Polish Room");
    await page.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await page.locator(".room-topbar h1").waitFor({ state: "visible" });
    await page.waitForSelector(".stage-empty-card", { timeout: 8000 });
    await wait(700);
    const m = await page.evaluate(() => {
      const f = document.querySelector(".stage-frame").getBoundingClientRect();
      const c = document.querySelector(".stage-empty-card").getBoundingClientRect();
      const cards = [...document.querySelectorAll(".stage-starter")].filter((e) => e.offsetParent !== null).map((e) => { const r = e.getBoundingClientRect(); return r.top >= f.top - 0.5 && r.bottom <= f.bottom + 0.5 && r.left >= f.left - 0.5 && r.right <= f.right + 0.5; });
      const t = document.querySelector("#live-bar .now-track");
      return { inside: c.top >= f.top - 0.5 && c.bottom <= f.bottom + 0.5, cards, n: cards.length, tw: t ? t.getBoundingClientRect().width : 0, clipped: t ? t.scrollWidth > t.clientWidth + 1 : false, text: t ? t.textContent : "" };
    });
    check(m.inside && m.n > 0 && m.cards.every(Boolean), `${w}: the starter card and all ${m.n} starters sit whole inside the stage`);
    check(m.tw >= 72, `${w}: the bar title has room (${Math.round(m.tw)}px, "${m.text}")`);
    await shot(page, `${w}-empty-room`);
    await ctx.close();
  }
  // lobby cards of a full room keep AA text
  {
    await stack.mode({ rooms: true });
    const { ctx, page } = await open(1280, 800, "/live/rooms");
    await page.waitForSelector(".lobby-card");
    const o = await page.evaluate(() => [...document.querySelectorAll(".lobby-card.is-full")].map((c) => { let a = 1; for (let e = c; e; e = e.parentElement) a *= Number(getComputedStyle(e).opacity); return a; }));
    check(o.length > 0 && o.every((a) => a === 1), `full rooms are not dimmed by opacity (${o.length} full card(s))`);
    await ctx.close();
    await stack.mode({});
  }
  // the embed asks for no captions and no annotations
  {
    const { ctx, page } = await open(1280, 800, "/live/radio");
    const src = await page.evaluate(async () => (await fetch("/js/live/player.js")).text());
    check(/cc_load_policy:\s*0/.test(src) && /iv_load_policy:\s*3/.test(src) && /rel:\s*0/.test(src) && src.includes("youtube-nocookie.com"), "the embed sets cc_load_policy=0, iv_load_policy=3, rel=0 on the no-cookie host");
    await ctx.close();
  }
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
