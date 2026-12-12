// The site and the relay's pages below 768 px wide, in a real browser (Playwright's
// Chromium) against the site as serve.mjs answers it, with no network:
//   PLAYWRIGHT=/path/to/node_modules/playwright node site/test-phone.mjs
// At 320, 390, 480, 600, 720 and 767 px, and at 768 for the desktop's side of the line:
// - no page scrolls sideways, every section seen and every picture in;
// - below 768, every control is at least 44x44 px (a link inside a sentence is not a
//   control of its own: WCAG 2.5.8's inline exception);
// - every row that scrolls sideways can be reached with the keyboard: each thing in it
//   holds a stop for Tab, or the row is one itself, with a name, and its arrow keys take
//   it to its end; at 768 and wider no row is made a stop (the tab order stays as it is).
import { createRequire } from "node:module";
import { serve } from "./tools/serve.mjs";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const server = await serve(0);
const ORIGIN = `http://localhost:${server.address().port}`;
const browser = await pw.chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};
async function part(what, fn) {
  try {
    await fn();
  } catch (e) {
    check(false, `${what}: ${String(e.message || e).split("\n")[0]}`);
  }
}

// A shared playlist, for its page; a party's page as it is live (serve.mjs's rooms).
const made = await (await fetch(`${ORIGIN}/api/lists`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ title: "Friday night", ttl: 86400, tracks: [{ u: "youtube:dQw4w9WgXcQ", t: "Never Gonna Give You Up", a: "Rick Astley" }, { u: "youtube:9bZkp7q19f0", t: "Gangnam Style", a: "PSY" }] }) })).json();
const PAGES = ["/", "/privacy", "/nope", "/ios/", "/ios/support", "/ios/privacy", "/releases", `/l/${made.id}`, "/p/LiveParty0123456789ab", "/song?u=youtube:dQw4w9WgXcQ&t=Never%20Gonna%20Give%20You%20Up&a=Rick%20Astley"];
const WIDTHS = [320, 390, 480, 600, 720, 767, 768];
const ROWS = ".hero .strip, .stack-pics, .cards, .trio, .checks, .swatches, .readout, .cmds code";

async function open(width, path) {
  const ctx = await browser.newContext({ viewport: { width, height: 844 }, deviceScaleFactor: 1 });
  // Nothing leaves this computer: noobify.xyz's own files from here, anything else refused.
  await ctx.route(/^https?:\/\/(?!localhost)/, async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== "noobify.xyz") {
      // (A cover from elsewhere is the site's own icon, as in shots.mjs.)
      if (/\.(png|jpe?g|webp)(\?|$)|ytimg|scdn|githubusercontent/.test(url.href)) return route.fulfill({ path: new URL("./public/icon-512.png", import.meta.url).pathname });
      return route.abort();
    }
    const here = await fetch(ORIGIN + url.pathname + url.search);
    return route.fulfill({ status: here.status, headers: Object.fromEntries(here.headers), body: Buffer.from(await here.arrayBuffer()) });
  });
  const page = await ctx.newPage();
  page.setDefaultTimeout(15000);
  // (A page's covers and fonts can take their time on a busy machine: it has 30 s to
  // start and 10 more to finish loading, and is looked at as it is then.)
  await page.goto(ORIGIN + path, { waitUntil: "domcontentloaded", timeout: 30000 });
  await page.waitForLoadState("load", { timeout: 10000 }).catch(() => {});
  // Everything in, as a reader who has scrolled the whole page sees it.
  await page.evaluate(async () => {
    for (const img of document.querySelectorAll('img[loading="lazy"]')) img.loading = "eager";
    for (let y = 0; y < document.documentElement.scrollHeight; y += 600) {
      scrollTo(0, y);
      await new Promise((r) => setTimeout(r, 20));
    }
    document.querySelectorAll(".reveal").forEach((e) => e.classList.add("seen"));
    await Promise.all([...document.images].map((i) => (i.complete ? 0 : new Promise((ok) => ((i.onload = i.onerror = ok), setTimeout(ok, 3000))))));
    await document.fonts.ready;
    scrollTo(0, 0);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
  return { ctx, page };
}

// Controls under 44 px: everything a finger can press that shows, but a link in a sentence.
const SMALL = () => {
  const SEL = 'a[href], button, summary, label[for], select, textarea, input:not([type="hidden"]), [role="button"], [role="tab"]';
  const out = [];
  for (const e of document.querySelectorAll(SEL)) {
    if (!e.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
    const cs = getComputedStyle(e);
    if (cs.pointerEvents === "none") continue;
    const r = e.getBoundingClientRect();
    if (r.width <= 2 || r.height <= 2) continue;
    // (A link in running text: inline, among words of its own block.)
    if (e.matches("a") && cs.display === "inline") {
      const block = e.parentElement;
      const words = [...block.childNodes].filter((n) => n !== e).map((n) => n.textContent).join("").trim();
      if (words.length > 0) continue;
    }
    if (r.width < 43.5 || r.height < 43.5) {
      const name = (e.getAttribute("aria-label") || e.textContent || e.getAttribute("title") || "").trim().replace(/\s+/g, " ").slice(0, 30);
      out.push(`${e.tagName.toLowerCase()}${e.className && typeof e.className === "string" ? "." + e.className.trim().split(/\s+/).join(".") : ""} "${name}" ${Math.round(r.width)}x${Math.round(r.height)}`);
    }
  }
  return out;
};

for (const width of WIDTHS) {
  for (const path of PAGES) {
    await part(`${width} ${path}`, async () => {
      const { ctx, page } = await open(width, path);
      const [sw, iw] = await page.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
      check(sw <= iw, `${width} ${path.slice(0, 16)}: no sideways scroll (${sw} <= ${iw})`);
      if (width < 768) {
        const small = await page.evaluate(SMALL);
        check(small.length === 0, `${width} ${path.slice(0, 16)}: every control 44 px or more${small.length ? ": " + small.slice(0, 6).join(", ") : ""}`);
      }
      if (path === "/") {
        const stops = await page.evaluate(() => document.querySelectorAll("[data-kb]").length);
        if (width >= 768) check(stops === 0, `${width} /: no row made a stop for Tab (the desktop's tab order as it was)`);
      }
      await ctx.close();
    });
  }
}

// ---- The keyboard, through the home page's sideways rows. ------------------------------
for (const width of [390, 720, 767]) {
  await part(`keyboard at ${width}`, async () => {
    const { ctx, page } = await open(width, "/");
    // The rows that run past the screen, and what each holds.
    const rows = await page.evaluate((ROWS) => {
      const all = [...document.querySelectorAll(ROWS)].filter((r) => r.scrollWidth > r.clientWidth + 1 && r.checkVisibility());
      all.forEach((r, i) => (r.dataset.testRow = i));
      return all.map((r) => ({ i: +r.dataset.testRow, what: `${r.tagName.toLowerCase()}.${r.className}${r.closest("section")?.id ? " in #" + r.closest("section").id : ""}`, items: r.children.length || 1 }));
    }, ROWS);
    check(rows.length > 0, `${width}: rows that scroll sideways found (${rows.length})`);
    // Tab through the whole page, noting which of each row's things (or the row) take focus.
    await page.evaluate(() => {
      window.__got = {};
      document.addEventListener("focusin", (ev) => {
        const t = ev.target;
        const row = t.closest("[data-test-row]");
        if (!row) return;
        const k = row.dataset.testRow;
        const got = (window.__got[k] ||= { self: false, items: [] });
        if (t === row) got.self = true;
        else {
          const item = [...row.children].findIndex((c) => c.contains(t));
          if (item >= 0 && !got.items.includes(item)) got.items.push(item);
        }
      });
    });
    await page.locator("body").focus();
    let last = null;
    for (let i = 0; i < 400; i++) {
      await page.keyboard.press("Tab");
      const at = await page.evaluate(() => (document.activeElement === document.body ? "body" : document.activeElement.outerHTML.slice(0, 80)));
      if (at === "body" && last !== null) break;
      last = at;
    }
    const got = await page.evaluate(() => window.__got);
    for (const r of rows) {
      const g = got[r.i] || { self: false, items: [] };
      const whole = g.self || g.items.length === r.items;
      check(whole, `${width}: ${r.what}: each of its ${r.items} reached by Tab, or the row itself (${g.self ? "row" : g.items.length + " reached"})`);
      if (g.self) {
        const named = await page.evaluate((i) => { const row = document.querySelector(`[data-test-row="${i}"]`); return row.tagName === "CODE" || !!row.getAttribute("aria-label"); }, r.i);
        check(named, `${width}: ${r.what}: named, as a stop of its own`);
        await page.focus(`[data-test-row="${r.i}"]`);
        // (A key at a time, as a hand presses them: each smooth scroll let finish.)
        const at = (i) => page.evaluate((i) => { const row = document.querySelector(`[data-test-row="${i}"]`); return [row.scrollLeft, row.scrollWidth - row.clientWidth]; }, i);
        let [left, max] = await at(r.i);
        for (let k = 0; k < 40 && left < max - 2; k++) {
          await page.keyboard.press("ArrowRight");
          await page.waitForTimeout(250);
          [left, max] = await at(r.i);
        }
        check(left >= max - 2, `${width}: ${r.what}: its arrow keys take it to its end (${Math.round(left)} of ${max})`);
      }
    }
    await ctx.close();
  });
}

await browser.close();
server.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
