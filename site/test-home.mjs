// The marketing pages and the home page's visualizer (Stage and Aurora), kept apart from the live pages:
//  - marketing pages wear their own CSS and scripts, the live pages theirs, and neither loads the other's;
//  - the hero offers Listen Live beside the download, above the fold;
//  - on the home page the visualizer is in the hero and nowhere else: no pixel of it below, its foot fades to pure black;
//  - scrolled past the hero the page asks for no animation frames at all; back at the top it plays again;
//  - the ground is pure black in Midnight, and the hero's words stay readable (4.5:1) over either look;
//  - "Coming" and "None of this is live yet" show exactly while the link into the live pages does not (one switch);
//  - a live room's Aurora is in the stage tile only, and Midnight's ground and tiles there are pure black too.
// Needs PLAYWRIGHT, CHROMIUM and SHARP (module paths).
import { createRequire } from "node:module";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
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
const read = (f) => readFileSync(new URL(`./public/${f}`, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const bare = (css) => css.replace(/\/\*[\s\S]*?\*\//g, "");

const sum = (t) => createHash("sha256").update(t).digest("hex").slice(0, 16);
const SIGNED_INDEX = [68917, "861b6cd3e0f6b733"];

// ---- the marketing pages' own files are the ones that were signed off, to the byte; work on the live pages cannot
// move them. (A change here is a change to the marketing site: sign it off, then write its new length and sum.) ----
{
  const SIGNED = {
    "404.html": [6932, "b8579002364e1fd1"],
    "css/bench.css": [2901, "8a84f1f23aabf928"],
    "css/clips.css": [1828, "73963301da8005eb"],
    "css/mobile.css": [11259, "f9aff24196c93bda"],
    "css/tokens.css": [3384, "3eb897c4700cf033"],
    "demos/gallery.css": [1584, "ed39712bca71a20c"],
    "demos/index.html": [29315, "477cf06aaee9db94"],
    "js/clips.js": [8701, "3fca2743605db3a0"],
    "js/noobify.js": [15889, "670f1b9171702662"],
    "js/send.js": [2671, "c6d7bb7bc72e7592"],
    "js/theme.js": [711, "d4d931700929870e"],
  };
  const moved = Object.entries(SIGNED).filter(([f, [n, h]]) => read(f).length !== n || sum(read(f)) !== h).map(([f]) => f);
  check(moved.length === 0, `${Object.keys(SIGNED).length} marketing files are the signed-off ones${moved.length ? ": not " + moved.join(", ") : ""}`);
  // noobify.css has the hero's additions after its signed-off part, and nothing in between
  const css = read("css/noobify.css");
  check(sum(css.slice(0, 51062)) === "15e04c7f5a6d1332", "noobify.css: the signed-off sheet, whole, then the hero's additions");
}

// ---- who wears what ----
{
  const css = (html) => [...html.matchAll(/<link rel="stylesheet" href="([^"]+)"/g)].map((m) => m[1]);
  const js = (html) => [...html.matchAll(/<script[^>]*\bsrc="([^"]+)"/g)].map((m) => m[1]);
  const SITE_CSS = ["/css/tokens.css", "/css/noobify.css", "/css/clips.css", "/css/bench.css", "/css/mobile.css"];
  const LIVE_CSS = ["/css/tokens.css", "/css/live-tokens.css", "/css/themes.css", "/css/live.css", "/css/dock.css", "/css/stage.css", "/css/lobby.css"];
  for (const p of ["index.html", "404.html", "privacy.html", "ios/index.html", "ios/support.html", "ios/privacy.html"]) {
    const html = read(p);
    const odd = [...css(html).filter((f) => !SITE_CSS.includes(f)), ...js(html).filter((f) => f.startsWith("/js/live/"))];
    check(css(html).includes("/css/noobify.css") && odd.length === 0, `${p}: only the marketing pages' own CSS and scripts${odd.length ? ": not " + odd.join(", ") : ""}`);
    check(p === "index.html" || !js(html).includes("/js/hero.js"), `${p}: ${p === "index.html" ? "the one page with a hero" : "no Aurora"}`);
  }
  for (const p of readdirSync(new URL("./public/live/", import.meta.url)).filter((f) => f.endsWith(".html"))) {
    const html = read(`live/${p}`);
    const odd = [...css(html).filter((f) => !LIVE_CSS.includes(f)), ...js(html).filter((f) => f.startsWith("/js/") && !f.startsWith("/js/live/"))];
    check(css(html).includes("/css/live.css") && odd.length === 0, `live/${p}: only the live pages' own CSS and scripts${odd.length ? ": not " + odd.join(", ") : ""}`);
  }
  const imports = LIVE_CSS.concat(SITE_CSS).filter((f) => /@import/.test(bare(read(f.slice(1)))));
  check(imports.length === 0, "no stylesheet pulls in another, so the two lists are all there is");
  // index.html is the signed-off page and these changes; undo them and it is that page again, to the byte
  {
    const viz = `  <div class="wrap viz-corner">\n    <div class="viz-pick" role="group" aria-label="Visualizer" hidden><button type="button" data-look="stage" aria-pressed="true">Stage</button><span aria-hidden="true">\u00b7</span><button type="button" data-look="aurora" aria-pressed="false">Aurora</button></div>\n  </div>\n`;
    const CHANGES = [
      // the launch switch, and the link it shows in the bar, the phone's menu and the hero
      [`<script type="module" src="/js/live-switch.js"></script>\n`, ""],
      [`      <a href="/live/" data-live="on" hidden>Listen live</a>\n`, ""],
      [`        <a href="/live/" data-live="on" hidden>Listen live</a>\n`, ""],
      [`      <a class="btn btn-lg btn-listen" href="/live/" data-live="on" hidden><i aria-hidden="true"></i>Listen Live</a>\n      <span class="cta-break" data-live="on" hidden></span>\n`, ""],
      [`<span data-live="off" class="state state-soon">`, `<span class="state state-soon">`],
      [`<p data-live="off" class="state state-soon">`, `<p class="state state-soon">`],
      [`<span data-live="off"> None of this is live yet.</span>`, " None of this is live yet."],
      ...Array(3).fill([`<em data-live="off">Coming</em>`, "<em>Coming</em>"]),
      // the visualizer
      [`<script type="module" src="/js/hero.js"></script>\n`, ""],
      ["played by /js/hero.js", "played by /js/noobify.js"],
      [`  <div class="stage hero-viz" aria-hidden="true"></div>\n`, ""],
      [viz, ""],
      // (the page's own canvas went with them, and one name the site may not use: both are put back by their place)
      ["meeting a stranger over a song", "\u0001"],
      ["Meet a stranger over a song", "\u0002"],
    ];
    let page = read("index.html");
    const missing = CHANGES.filter(([now, was]) => (page.includes(now) ? ((page = page.replace(now, () => was)), false) : true)).map(([now]) => now.trim().slice(0, 50));
    check(missing.length === 0 && page.length === SIGNED_INDEX[0] && sum(page) === SIGNED_INDEX[1], `index.html: the signed-off page and the ${CHANGES.length} listed changes, nothing else (${page.length} ${sum(page)}${missing.length ? ", missing " + missing.join(" | ") : ""})`);
  }
  check(!/bg-aurora/.test(read("css/noobify.css")) && !/bg-aurora|bgviz/.test(read("js/noobify.js") + read("js/hero.js")), "the marketing sheet and scripts know nothing of the live rooms' Aurora");
  check((read("index.html").match(/hero-viz/g) || []).length === 1 && /<section class="[^"]*\bhero\b(?:(?!<\/section>)[\s\S])*hero-viz/.test(read("index.html")), "the home page has one box for the visualizer, inside .hero");
  check(!/document\.body/.test(read("js/bgviz.js")), "the Aurora never goes on the body: its caller names the box");
  const ground = [...bare(read("css/themes.css")).matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter((m) => /(^|[\s,])body(::before)?\s*$/.test(m[1].trim()) && !/data-theme="(?!midnight)/.test(m[1]) && !/:not\(\[data-theme="midnight"\]\)/.test(m[1]));
  check(ground.length === 1 && !/gradient|url\(/.test(ground[0][2]), "themes.css: Midnight's body is a plain colour, with no glow and no grain");
}

const lum = (r, g, b) => {
  const f = (v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
};
const pixels = async (page, clip, fullPage = false) => (await sharp(await page.screenshot({ clip, fullPage })).removeAlpha().raw().toBuffer({ resolveWithObject: true })).data;
const brightest = (d) => d.reduce((a, b) => (b > a ? b : a), 0);

const stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const errors = [];
// every frame anything on the page asks for is counted
const countFrames = () => {
  const real = window.requestAnimationFrame.bind(window);
  window.__frames = 0;
  window.requestAnimationFrame = (f) => (window.__frames++, real(f));
};
async function open(url, { width, height, theme, ...more }) {
  const ctx = await browser.newContext({ viewport: { width, height }, hasTouch: width < 600, isMobile: width < 600, ...more });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  await ctx.addInitScript(countFrames);
  if (theme) await ctx.addInitScript((t) => localStorage.getItem("noobify-theme") || localStorage.setItem("noobify-theme", t), theme);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`${stack.site}${url}`, { waitUntil: "load" });
  return { ctx, page };
}
const scroll = (page, y) => page.evaluate((y) => scrollTo({ top: y, behavior: "instant" }), y);

try {
  for (const [width, height] of [[1440, 900], [375, 812]]) {
    const at = `${width}x${height}`;
    const { ctx, page } = await open("/", { width, height });
    await page.waitForFunction(() => window.__heroViz?.stats().frames > 20, null, { timeout: 8000 });

    // Listen Live: a way in from the hero, next to the download, on the first screen.
    const cta = await page.evaluate(() => {
      const box = (e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height }; };
      const row = document.querySelector(".hero .cta");
      const listen = row.querySelector(".btn-listen");
      const order = [...row.querySelectorAll("a, button")].filter((e) => e.getClientRects().length);
      const at = order.map(box);
      const i = order.indexOf(listen);
      const b = at[i];
      const hit = document.elementFromPoint((b.x + b.r) / 2, (b.y + b.b) / 2);
      return { text: listen.innerText.trim(), href: listen.getAttribute("href"), names: order.map((e) => e.innerText.trim()), i, at, dot: box(listen.querySelector("i")).w, hit: !!hit?.closest(".btn-listen"), filled: order.filter((e) => getComputedStyle(e).borderTopColor !== "rgba(0, 0, 0, 0)" || getComputedStyle(e).backgroundColor !== "rgba(0, 0, 0, 0)").length, wide: document.documentElement.scrollWidth - innerWidth };
    });
    const [dl, li] = [cta.at[0], cta.at[1]];
    check(cta.i === 1 && cta.names[0] === (width >= 768 ? "Download for Windows" : "Send the link to my PC") && cta.text === "Listen Live" && cta.href === "/live/" && cta.dot === 8 && cta.hit && cta.wide <= 0, `${at}: the hero's second button is Listen Live, to /live/, with its dot (${cta.names.join(" | ")})`);
    check(li.b <= height && dl.b <= height && li.y >= 0, `${at}: ${cta.names[0]} and Listen Live are both above the fold (they end at ${Math.round(dl.b)} and ${Math.round(li.b)} of ${height})`);
    check(width >= 768 ? Math.abs(dl.y - li.y) < 1 && Math.abs(dl.h - li.h) < 1 && li.x - dl.r >= 8 && li.x - dl.r <= 24 : Math.abs(dl.x - li.x) < 1 && Math.abs(dl.w - li.w) < 1 && li.y - dl.b >= 8 && li.y - dl.b <= 24 && li.h >= 44, `${at}: the two sit ${width >= 768 ? "side by side, on one line and one height" : "one over the other, at one width"}`);
    check(cta.filled === 2 && cta.at.slice(2).every((r) => r.y >= Math.max(dl.b, li.b)), `${at}: the other ways in are plain links underneath (${cta.filled} buttons drawn)`);

    for (const look of ["stage", "aurora"]) {
    const At = `${at} ${look}`;
    if (look === "aurora") {
      await scroll(page, 0);
      await page.reload({ waitUntil: "load" });
      await page.waitForFunction(() => window.__heroViz?.stats().look === "stage", null, { timeout: 8000 });
      await page.locator('.viz-pick [data-look="aurora"]').click();
    }
    const from = await page.evaluate(() => window.__heroViz.stats().frames);
    await page.waitForFunction((n) => window.__heroViz.stats().frames > n + 20, from, { timeout: 8000 });
    const s = await page.evaluate(() => {
      const hero = document.querySelector(".hero");
      const g = getComputedStyle(hero);
      const c = hero.querySelector(".hero-viz canvas");
      const r = c.getBoundingClientRect();
      const h = hero.getBoundingClientRect();
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let lit = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i] > 8) lit++;
      const m = getComputedStyle(c);
      return { all: document.querySelectorAll("canvas").length, inside: hero.querySelectorAll("canvas").length, look: window.__heroViz.stats().look, pressed: [...document.querySelectorAll(".viz-pick button")].map((b) => b.getAttribute("aria-pressed")).join(), css: [g.position, g.isolation].join(" "), out: [h.left - r.left, h.top - r.top, r.right - h.right, r.bottom - h.bottom], lit: lit / (d.length / 4), mask: m.maskImage || m.webkitMaskImage, still: getComputedStyle(hero.querySelector(".stage-still")).display, ground: getComputedStyle(document.body).backgroundColor, picture: getComputedStyle(document.body).backgroundImage, end: Math.round(r.bottom + scrollY), top: Math.round(r.top + scrollY), heroEnd: Math.round(h.bottom + scrollY), H: document.documentElement.scrollHeight };
    });
    check(s.look === look && s.pressed === (look === "stage" ? "true,false" : "false,true"), `${At}: the toggle shows it and says so (${s.pressed})`);
    check(s.all === 1 && s.inside === 1, `${At}: one canvas on the page, and it is inside .hero`);
    check(s.out.every((v) => v <= 0.5) && Math.abs(s.out[2]) < 1 && s.css === "relative isolate", `${At}: the canvas runs to the right edge and stays inside the hero's box (past it by ${s.out.map((v) => Math.round(v)).join(", ")})`);
    check(s.lit > 0.05 && s.still === "none", `${At}: it draws (${Math.round(s.lit * 100)}% of it lit), and the still steps aside`);
    check(s.ground === "rgb(0, 0, 0)" && s.picture === "none", `${At}: the body is pure black with no picture on it`);

    // The fade: the wall alone (words, shade, the window under it and the room's own floor put away), as painted.
    await page.evaluate(() => { for (const e of document.querySelectorAll(".hero-copy, .hero-shade, .viz-corner, .plate, .bar, .hero .ground")) (e.dataset.away = "", e.style.setProperty("visibility", "hidden", "important")); });
    const peaks = new Uint8Array(s.heroEnd); // a row's brightest value
    const means = new Float64Array(s.heroEnd); // and its mean: a seam is a whole row that is lighter than the next
    for (let n = 0; n < 4; n++) {
      await wait(170);
      const d = await pixels(page, { x: 0, y: 0, width, height: s.heroEnd }, true);
      for (let y = 0; y < s.heroEnd; y++) {
        const line = d.subarray(y * width * 3, (y + 1) * width * 3);
        peaks[y] = Math.max(peaks[y], brightest(line));
        means[y] += line.reduce((a, b) => a + b, 0) / line.length / 4;
      }
    }
    await page.evaluate(() => { for (const e of document.querySelectorAll("[data-away]")) (e.removeAttribute("data-away"), e.style.removeProperty("visibility")); });
    // (the Stage is cells with gaps: a row stands for itself and the cell under it)
    const row = (y) => Math.max(0, ...means.subarray(y, Math.min(y + 9, s.end)));
    let step = 0;
    for (let y = s.end - Math.floor((s.end - s.top) * 0.11); y < s.end; y++) step = Math.max(step, row(y - 1) - row(y));
    const foot = brightest(peaks.subarray(s.end - 2, s.end));
    const after = brightest(peaks.subarray(s.end));
    check(Math.max(...peaks) > 60 && foot <= 8 && step <= 2 && after === 0, `${At}: its foot fades into pure black, no seam (brightest ${Math.max(...peaks)}, last two rows ${foot}, largest step of a row's mean ${step.toFixed(2)}, the hero under it ${after})`);

    // Below the hero: the same pixels with the look as it is and with its canvas one sheet of white (films put away, sections all come in).
    for (let y = 0; y < s.H; y += 500) (await scroll(page, y), await wait(60));
    await page.evaluate(() => { for (const v of document.querySelectorAll("video")) (v.pause(), (v.style.visibility = "hidden")); });
    await wait(900);
    const below = { x: 0, y: s.heroEnd, width, height: s.H - s.heroEnd };
    const above = { x: 0, y: 0, width, height: s.heroEnd };
    let withIt = await pixels(page, below, true);
    let again = await pixels(page, below, true);
    // (a picture still being decoded, a section still coming in: wait until two in a row are the same)
    for (let n = 0; n < 8 && Buffer.compare(withIt, again) !== 0; n++) (await wait(500), (withIt = again), (again = await pixels(page, below, true)));
    const heroWas = await pixels(page, above, true);
    await page.evaluate(() => { const c = document.querySelector(".hero-viz canvas").style; c.background = "#fff"; c.maskImage = c.webkitMaskImage = "none"; });
    const without = await pixels(page, below, true);
    const heroWhite = await pixels(page, above, true);
    let turned = 0;
    for (let i = 0; i < heroWas.length; i++) if (heroWhite[i] - heroWas[i] > 60) turned++;
    await page.evaluate(() => { const c = document.querySelector(".hero-viz canvas").style; c.background = c.maskImage = c.webkitMaskImage = ""; });
    check(turned > heroWas.length / 20, `${At}: the white sheet shows in the hero (${Math.round((100 * turned) / heroWas.length)}% of it), so it would show below`);
    // (a pixel that differs between the two pictures before it is something else that moved, not the visualizer)
    let differ = 0;
    let moved = 0;
    let rounded = 0; // one step of 255, at a round corner painted afresh
    for (let i = 0; i < withIt.length; i++) {
      if (withIt[i] !== again[i]) moved++;
      else if (Math.abs(withIt[i] - without[i]) === 1) rounded++;
      else if (withIt[i] !== without[i]) differ++;
    }
    check(moved < withIt.length / 1000, `${At}: the page below stood still to be compared (${moved} values moved)`);
    check(withIt.length === without.length && differ === 0 && rounded < 100, `${At}: 0 of ${withIt.length / 3} pixels below the hero are the visualizer's (${differ} differ; ${rounded} of their values one step off)`);
    await scroll(page, 0);

    // Past the hero: no frames. Back: frames.
    await scroll(page, s.heroEnd + 40);
    await wait(700);
    const f1 = await page.evaluate(() => [window.__frames, window.__heroViz.stats().frames, window.__heroViz.stats().running]);
    await wait(1500);
    const f2 = await page.evaluate(() => [window.__frames, window.__heroViz.stats().frames, window.__heroViz.stats().running]);
    check(f2[0] === f1[0] && f2[1] === f1[1] && !f2[2], `${At}: past the hero, ${f2[0] - f1[0]} animation frames asked for and ${f2[1] - f1[1]} drawn in 1.5 s`);
    await scroll(page, 0);
    await wait(900);
    const f3 = await page.evaluate(() => window.__heroViz.stats().frames);
    check(f3 > f2[1] + 10, `${At}: back at the top it plays again (${f3 - f2[1]} frames in 0.9 s)`);
    if (look === "stage") continue;

    // The ground itself: every section's own content put away, what is left is what the page paints behind it. The
    // two bands and the footer have always been a shade off it (--bg-alt, #08080a): nothing brighter than that, anywhere.
    const bands = await page.evaluate(() => {
      for (const e of document.querySelectorAll("main > section > *, main > .plate > *, footer.foot > *, .bar")) e.style.setProperty("visibility", "hidden", "important");
      for (const e of document.querySelectorAll("main > section *, main > .plate *, footer.foot *")) e.style.setProperty("visibility", "hidden", "important");
      return [...document.querySelectorAll("main > section:not(.hero), footer.foot")].map((e) => { const r = e.getBoundingClientRect(); return { alt: e.matches(".sec-alt, .foot"), y: Math.ceil(r.top + scrollY), b: Math.floor(r.bottom + scrollY) }; });
    });
    await wait(300);
    const ground = await pixels(page, below, true);
    let peak = 0;
    let altPeak = 0;
    let area = 0;
    for (const b of bands) {
      const part = ground.subarray(Math.max(0, b.y + 1 - s.heroEnd) * width * 3, (b.b - 1 - s.heroEnd) * width * 3);
      if (b.alt) altPeak = Math.max(altPeak, brightest(part));
      else (peak = Math.max(peak, brightest(part))), (area += part.length / 3);
    }
    check(bands.length >= 7 && area > width * 1500 && peak === 0, `${at}: the ground down the page is #000000 (${area} pixels, brightest ${peak})`);
    check(altPeak === 10, `${at}: the compare and privacy bands and the footer are their flat #08080a, no more (brightest ${altPeak})`);
    }
    await scroll(page, 0);
    await page.reload({ waitUntil: "load" });
    await page.waitForFunction(() => window.__heroViz?.stats().frames > 5, null, { timeout: 8000 });
    await page.evaluate(() => { for (const v of document.querySelectorAll("video")) v.pause(); });
    await page.evaluate(() => { Object.defineProperty(document, "hidden", { configurable: true, get: () => true }); document.dispatchEvent(new Event("visibilitychange")); });
    await wait(150);
    const h1 = await page.evaluate(() => window.__frames);
    await wait(800);
    check((await page.evaluate(() => window.__frames)) === h1, `${at}: a hidden tab asks for no frames`);
    await ctx.close();

    // less motion: one still picture of each look
    const r = await open("/", { width, height, reducedMotion: "reduce" });
    await wait(900);
    const still = () => r.page.evaluate(() => { const c = document.querySelector(".hero-viz canvas"); const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data; let lit = 0; let sum = 0; for (let i = 3; i < d.length; i += 4) (sum = (sum * 31 + d[i]) | 0), d[i] > 8 && lit++; return { lit, sum, running: window.__heroViz.stats().running }; });
    const one = await still();
    await wait(600);
    const same = await still();
    await r.page.locator('.viz-pick [data-look="aurora"]').click();
    const two = await still();
    await wait(600);
    const twoSame = await still();
    check(one.lit > 1000 && two.lit > 1000 && one.sum !== two.sum && one.sum === same.sum && two.sum === twoSame.sum && !one.running && !two.running, `${at}: with reduced motion each look is one still picture, and the toggle changes it`);
    await r.ctx.close();
  }

  // ---- what a frame costs: the whole of it on the processor, the drawing read back so none of it is left for later ----
  for (const [width, height] of [[1440, 900], [375, 812]]) {
    for (const look of ["stage", "aurora"]) {
      const { ctx, page } = await open("/", { width, height, deviceScaleFactor: 1 });
      await page.waitForFunction(() => window.__heroViz?.stats().frames > 5, null, { timeout: 8000 });
      if (look === "aurora") await page.locator('.viz-pick [data-look="aurora"]').click();
      const t = await page.evaluate(async () => {
        const c = document.querySelector(".hero-viz canvas").getContext("2d");
        const asked = window.requestAnimationFrame;
        const spent = [];
        window.requestAnimationFrame = (f) => asked((at) => { const t0 = performance.now(); f(at); c.getImageData(0, 0, 1, 1); spent.push(performance.now() - t0); });
        while (spent.length < 240) await new Promise((r) => setTimeout(r, 100));
        spent.splice(0, 60);
        spent.sort((a, b) => a - b);
        return [spent[spent.length >> 1], spent[Math.floor(spent.length * 0.95)], spent[spent.length - 1]];
      });
      check(t[0] < 4, `${width}x${height} ${look}: a frame takes ${t[0].toFixed(1)} ms (median of 180, drawn and read back; p95 ${t[1].toFixed(1)}, longest ${t[2].toFixed(1)}; under 4)`);
      await ctx.close();
    }
  }

  // ---- the hero's words over each look ----
  for (const theme of ["midnight", "dusk", "ember", "sakura", "moss", "nord"]) {
    for (const [width, look] of [[375, "stage"], [375, "aurora"], [1280, "stage"], [1280, "aurora"]]) {
      const { ctx, page } = await open("/", { width, height: 812, theme });
      await page.waitForFunction(() => window.__heroViz?.stats().frames > 20, null, { timeout: 8000 });
      if (look === "aurora") await page.locator('.viz-pick [data-look="aurora"]').click();
      await wait(800);
      const idx = await page.evaluate(() => [...document.querySelectorAll(".lede, .plat, .strip li, .btn-listen, .cta .btn-quiet, .cta .see, .viz-pick button")].filter((e) => e.getClientRects().length).map((e, i) => ((e.dataset.hprobe = String(i)), i)));
      let worst = 99;
      let which = "";
      for (const i of idx) {
        const info = await page.evaluate((i) => {
          const e = document.querySelector(`[data-hprobe="${i}"]`);
          e.scrollIntoView({ block: "center", behavior: "instant" });
          // where the words are: each run of text, not the chip's own edge around it
          const texts = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
          const rects = [];
          while (texts.nextNode()) {
            const range = document.createRange();
            range.selectNodeContents(texts.currentNode);
            for (const r of range.getClientRects()) if (r.width > 2 && r.height > 2) rects.push({ x: r.left, y: r.top, w: r.width, h: r.height });
          }
          const out = { rects, color: getComputedStyle(e).color, cls: e.className || e.tagName };
          for (const n of [e, ...e.querySelectorAll("*")]) n.style.setProperty("color", "transparent", "important");
          return out;
        }, i);
        await wait(100);
        const m = /rgba?\((\d+), (\d+), (\d+)/.exec(info.color);
        const lt = lum(+m[1], +m[2], +m[3]);
        for (const r of info.rects) {
          const x = Math.max(0, Math.floor(r.x));
          const d = await pixels(page, { x, y: Math.max(0, Math.floor(r.y)), width: Math.max(1, Math.min(Math.ceil(r.w), width - x)), height: Math.max(1, Math.ceil(r.h)) });
          for (let p = 0; p < d.length; p += 3) {
            const lb = lum(d[p], d[p + 1], d[p + 2]);
            const c = (Math.max(lt, lb) + 0.05) / (Math.min(lt, lb) + 0.05);
            if (c < worst) (worst = c), (which = info.cls);
          }
        }
        await page.evaluate((i) => { for (const n of document.querySelectorAll(`[data-hprobe="${i}"], [data-hprobe="${i}"] *`)) n.style.removeProperty("color"); }, i);
      }
      check(idx.length > 0 && worst >= 4.5, `${theme} ${width}px ${look}: the lede, Listen Live and the links, the platform line, the strip and the toggle keep >= 4.5:1 (${idx.length} read, worst ${worst.toFixed(2)} on ${JSON.stringify(which)})`);
      await ctx.close();
    }
  }

  // ---- Light, picked on a live page, is not a theme here: Midnight, and the choice is kept ----
  {
    const { ctx, page } = await open("/", { width: 1280, height: 800, theme: "light" });
    const t = await page.evaluate(() => [document.documentElement.dataset.theme || "midnight", localStorage.getItem("noobify-theme"), document.querySelector("[data-theme-name]").textContent, getComputedStyle(document.body).backgroundColor]);
    check(t.join() === "midnight,light,Midnight,rgb(0, 0, 0)", `Light from a live page: the home page wears Midnight and leaves the choice alone (${t.join(", ")})`);
    await ctx.close();
  }

  // ---- the live pages, in Midnight ----
  for (const [width, height] of [[1440, 900], [375, 812]]) {
    const at = `${width}x${height}`;
    for (const url of ["/live/", "/live/rooms", "/live/radio"]) {
      const { ctx, page } = await open(url, { width, height });
      await page.waitForSelector("#live-shell:not([hidden])");
      await wait(900);
      const g = await page.evaluate(() => ({
        n: document.querySelectorAll("canvas").length,
        inApp: Boolean(document.querySelector("#live-app canvas")),
        bg: getComputedStyle(document.body).backgroundColor,
        pic: getComputedStyle(document.body).backgroundImage,
        grain: getComputedStyle(document.body, "::before").content,
        tiles: [...document.querySelectorAll(".tile")].filter((e) => e.offsetWidth).map((e) => getComputedStyle(e).backgroundColor).filter((c) => !["rgb(0, 0, 0)", "rgba(0, 0, 0, 0)"].includes(c)),
      }));
      check(g.n === 1 && g.inApp && g.bg === "rgb(0, 0, 0)" && g.pic === "none" && g.grain === "none" && g.tiles.length === 0, `${url} ${at}: one living visualizer inside #live-app, pure black ground and tiles, no body glow or grain (${JSON.stringify(g)})`);
      await ctx.close();
    }
    // Two Strangers (/live/duet): quiet moving background inside #live-app only, pure black body, tiles & outer edges
    {
      const { ctx, page } = await open("/live/duet", { width, height });
      await page.waitForSelector(".start-btn");
      await wait(900);
      const g = await page.evaluate(() => ({
        allCanvases: document.querySelectorAll("canvas").length,
        aurora: document.querySelectorAll("canvas.bg-aurora").length,
        inApp: Boolean(document.querySelector("#live-app .front-aurora canvas.bg-aurora")),
        bg: getComputedStyle(document.body).backgroundColor,
        pic: getComputedStyle(document.body).backgroundImage,
        grain: getComputedStyle(document.body, "::before").content,
        tiles: [...document.querySelectorAll(".tile")]
          .filter((e) => e.offsetWidth)
          .map((e) => getComputedStyle(e).backgroundColor)
          .filter((c) => !["rgb(0, 0, 0)", "rgba(0, 0, 0, 0)"].includes(c)),
      }));
      const d = await pixels(page, { x: 0, y: 0, width, height });
      let peak = 0;
      for (let y = 0; y < height; y++) for (const x of [0, width - 1]) peak = Math.max(peak, ...d.subarray((y * width + x) * 3, (y * width + x) * 3 + 3));
      check(
        g.allCanvases === 1 && g.aurora === 1 && g.inApp && g.bg === "rgb(0, 0, 0)" && g.pic === "none" && g.grain === "none" && g.tiles.length === 0 && peak === 0,
        `/live/duet ${at}: one quiet Aurora inside #live-app only, pure black ground/tiles and outer edges (${JSON.stringify({ ...g, peak })})`,
      );
      await ctx.close();
    }
    const { ctx, page } = await open("/live/radio", { width, height });
    await page.waitForSelector(".station-card", { timeout: 8000 });
    await page.locator(".station-card").first().locator("button").click();
    await page.waitForFunction(() => window.__noobifyBg?.stats().frames > 20, null, { timeout: 12000 });
    const r = await page.evaluate(() => {
      const c = document.querySelector("canvas.bg-aurora").getBoundingClientRect();
      const t = document.querySelector(".stage-t").getBoundingClientRect();
      return { n: document.querySelectorAll("canvas.bg-aurora").length, inside: !!document.querySelector(".stage-t canvas.bg-aurora"), off: [t.left - c.left, t.top - c.top, c.right - t.right, c.bottom - t.bottom].map(Math.round), w: Math.round(c.width) };
    });
    check(r.n === 1 && r.inside && r.off.every((v) => v <= 0) && r.w > 200, `${at} room: one Aurora, inside the stage tile's edges (${JSON.stringify(r)})`);
    // outside the stage tile: the same pixels with it and without it
    const rest = ["#top", ".side"].map((q) => page.locator(q).first());
    await page.addStyleTag({ content: "* { animation: none !important; transition: none !important; }" }).catch(() => {});
    let differ = 0;
    let n = 0;
    for (const l of rest) {
      const box = await l.boundingBox().catch(() => null);
      if (!box || box.width < 10 || box.height < 10 || box.y >= height) continue;
      const clip = { x: Math.max(0, box.x), y: Math.max(0, box.y), width: Math.min(box.width, width - Math.max(0, box.x)), height: Math.min(box.height, height - Math.max(0, box.y)) };
      const a = await pixels(page, clip);
      await page.evaluate(() => { const c = document.querySelector("canvas.bg-aurora").style; c.background = "#fff"; c.setProperty("opacity", "1", "important"); });
      const b = await pixels(page, clip);
      await page.evaluate(() => { const c = document.querySelector("canvas.bg-aurora").style; c.removeProperty("background"); c.removeProperty("opacity"); });
      const c = await pixels(page, clip);
      for (let i = 0; i < a.length; i++) if (a[i] === c[i] && a[i] !== b[i]) differ++;
      n++;
    }
    check(n > 0 && differ === 0, `${at} room: none of it on the top bar or the side tile (${n} looked at, ${differ} values differ)`);
    await ctx.close();
  }
  // ---- the launch switch: "Coming" and the way in are never on the page together, nor both missing ----
  for (const [width, height] of [[1440, 900], [375, 812]]) {
    const seen = {};
    for (const [state, meta, launched, javaScriptEnabled] of [["closed", false, false, true], ["no script", true, false, false], ["preview", true, false, true], ["launched", false, true, true]]) {
      const ctx = await browser.newContext({ viewport: { width, height }, hasTouch: width < 600, isMobile: width < 600, reducedMotion: "reduce", javaScriptEnabled });
      // the preview's own tag is what its server adds: without it this is the page as production serves it
      await ctx.route(`${stack.site}/`, async (r) => {
        const res = await r.fetch();
        const html = await res.text();
        return r.fulfill({ response: res, body: meta ? html : html.replace(/<meta name="noobify-staging-relay"[^>]*>/, "") });
      });
      if (launched) await ctx.route("**/js/live/config.js", async (r) => {
        const res = await r.fetch();
        return r.fulfill({ response: res, body: (await res.text()).replace("LIVE_LAUNCHED = false", "LIVE_LAUNCHED = true") });
      });
      const page = await ctx.newPage();
      page.on("pageerror", (e) => errors.push(e.message));
      await page.goto(`${stack.site}/`, { waitUntil: "load" });
      if (width < 600 && javaScriptEnabled) await page.locator(".menu summary, summary").first().click();
      const s = await page.evaluate(() => {
        const shown = (e) => e.getClientRects().length > 0;
        const web = [...document.querySelectorAll("article.tile")].find((e) => /noobify on the web/.test(e.textContent));
        return {
          links: [...document.querySelectorAll('a[href^="/live"]')].filter(shown).map((a) => a.getAttribute("href")).join(),
          coming: [...document.querySelectorAll(".state, .soon em")].filter((e) => shown(e) && e.textContent === "Coming").length,
          notYet: /None of this is live yet/.test(document.body.innerText),
          tile: web.innerText.replace(/\s+/g, " "),
          wide: document.documentElement.scrollWidth > innerWidth,
        };
      });
      seen[state] = s;
      const on = state === "preview" || state === "launched";
      check(on ? s.links === "/live/,/live/" && s.coming === 0 && !s.notYet : s.links === "" && s.coming === 5 && s.notYet, `${width}x${height} ${state}: ${on ? "the link shows (the bar or the menu, and the hero), and nothing says Coming or not live yet" : "no link, and the page says Coming and not live yet"} (${JSON.stringify({ links: s.links, coming: s.coming, notYet: s.notYet })})`);
      check(/Music with other people, in a browser\./.test(s.tile) && /Meet a stranger over a song/.test(s.tile) && /House radios/.test(s.tile) && !s.wide, `${width}x${height} ${state}: the rest of the tile stays, and nothing scrolls sideways`);
      if (process.env.SHOTS_DIR && javaScriptEnabled) {
        const name = (p) => `${process.env.SHOTS_DIR}/switch-${width}-${state}-${p}.png`;
        if (width < 600) await page.locator("summary").first().click();
        await page.locator("article.tile", { hasText: "noobify on the web" }).screenshot({ path: name("tile") });
        await page.locator(".spot-soon").evaluate((e) => e.scrollIntoView({ block: "center", behavior: "instant" }));
        await page.screenshot({ path: name("spot") });
      }
      await ctx.close();
    }
    check(seen.preview.tile === seen.launched.tile && seen.closed.tile === seen["no script"].tile, `${width}x${height}: the preview reads as the launched page will`);
  }
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`\nhome: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
