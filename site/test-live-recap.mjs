// The end of a chat with a stranger, in a real page against the staging relay: the songs that played, who picked each,
// Copy, Open and Save, and the way on to the next stranger with the same interests (the button, and Escape twice).
// Titles and artists are other people's words: they are only ever text here.
//   PLAYWRIGHT=/path/to/playwright CHROMIUM=/path/to/chrome node site/test-live-recap.mjs
// (SHOTS_DIR=<folder> also writes a picture of the page at every size.)
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";
import { asFile, asText, createTrades, openUrl, pickedBy, plain } from "./public/js/live/recap.js";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const SHOTS = process.env.SHOTS_DIR || "";
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
const SIZES = [[1440, 900], [900, 600], [375, 812], [320, 568], [844, 390]];
let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) (passed++, console.log("ok  ", what));
  else (failed++, console.error("FAIL", what));
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(fn, ms = 8000, step = 25) {
  const t0 = Date.now();
  for (;;) {
    if (await fn().catch(() => false)) return Math.max(1, Date.now() - t0);
    if (Date.now() - t0 > ms) return -1;
    await wait(step);
  }
}

// ---- the parts, without a page ----
{
  const t = createTrades();
  t.add({ name: "One", artists: ["A", "B"] }, "me");
  t.add({ name: "Two", artists: "C" }, "them", "Kay");
  t.add({ name: "One", artists: ["A", "B"] }, "them", "Kay");
  t.add({ name: "  " }, "me");
  t.add({ name: "Three" });
  const l = t.list();
  check(l.map(asText).join("|") === "A, B - One|C - Two|Three", "each song once, in the order it played; a song with no name is left out");
  check(l.map(pickedBy).join("|") === "Picked by you and Kay|Picked by Kay|", "who picked it: you, them, both, or nothing said when the page does not know");
  check(plain("a\r\nb\u202Ec\u0000d\u200b  e") === "a b c d e" && plain("x".repeat(999)).length === 200, "names are one line: no breaks, control or direction characters, and not endless");
  check(openUrl({ yt_id: "dQw4w9WgXcQ" }).href === "https://www.youtube.com/watch?v=dQw4w9WgXcQ" && openUrl({ sc_url: "https://soundcloud.com/a/b" }).href === "https://soundcloud.com/a/b", "Open goes to the song's own page");
  const bad = [{}, null, { yt_id: "javascript:1" }, { yt_id: "https://youtu.be/dQw4w9WgXcQ" }, { yt_id: "dQw4w9WgXcQ&x" }, { yt_id: 5 }, { sc_url: "javascript:alert(1)" }, { sc_url: "https://soundcloud.com.evil.example/a/b" }, { sc_url: "http://soundcloud.com/a/b" }, { url: "https://evil.example/" }];
  check(bad.every((b) => openUrl(b) === null), "and there is no link for anything that is not a checked id or a SoundCloud address");
  check(asFile([{ title: "One", artist: "A", me: true, track: { yt_id: "dQw4w9WgXcQ" } }]) === "A - One\r\n  Picked by you\r\n  https://www.youtube.com/watch?v=dQw4w9WgXcQ\r\n", "the saved list: song, who picked it, link");
}

let stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const errors = [];
const EVIL = '<img src=x onerror="window.__pwned=1">';
const EVIL_BAND = "<b>Bold</b> & Co";
async function visitor(name, second) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, reducedMotion: "reduce", acceptDownloads: true });
  await ctx.grantPermissions(["clipboard-read", "clipboard-write"]);
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  // the room's connection is kept at hand. The relay takes markup out of a title itself; here it is put back on the way
  // in, so the page is tested on its own
  await ctx.addInitScript(([title, artist]) => {
    const Real = window.WebSocket;
    window.WebSocket = class extends Real {
      constructor(...a) {
        super(...a);
        window.__ws = this;
        this.addEventListener("message", (e) => {
          if (typeof e.data !== "string" || !/PlainTitle|PlainBand/.test(e.data)) return;
          e.stopImmediatePropagation();
          const data = e.data.replaceAll('"PlainTitle"', () => JSON.stringify(title)).replaceAll('"PlainBand"', () => JSON.stringify(artist));
          this.dispatchEvent(new MessageEvent("message", { data }));
        });
      }
    };
  }, [EVIL, EVIL_BAND]);
  const page = await ctx.newPage();
  const v = { ctx, page, name, joins: [] };
  page.on("pageerror", (e) => errors.push(`${name}: ${e.message}`));
  page.on("request", (r) => { if (/\/api\/match\/[^/]+\/enqueue$/.test(r.url()) && r.method() === "POST") v.joins.push(JSON.parse(r.postData() || "{}")); });
  await page.goto(`${stack.site}/live/duet${second ? `?relay=${encodeURIComponent(stack.second)}` : ""}`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector(".start-btn");
  return v;
}
const send = (v, msg) => v.page.evaluate((m) => window.__ws.send(JSON.stringify(m)), msg);
const put = (v, track) => send(v, { queue_add: { track } });
const plays = (v, title) => until(() => v.page.locator("#live-bar").innerText().then((t) => t.includes(title)), 9000);
const LONG = "Averyveryverylongtitlewithnospacesinit".repeat(4);

try {
  const a = await visitor("a", false);
  const b = await visitor("b", true);
  for (const v of [a, b]) {
    await v.page.locator("#duet-tags").pressSequentially("shoegaze");
    await v.page.keyboard.press("Enter");
    await v.page.click(".start-btn");
  }
  check((await until(() => a.page.locator(".chat-form input").isVisible(), 15000)) > 0 && (await until(() => b.page.locator(".chat-form input").isVisible(), 15000)) > 0, "two people meet");
  await wait(400);
  await put(a, { name: "First Song", artists: ["Band One", "Guest"], yt_id: "dQw4w9WgXcQ", duration_ms: 200000 });
  check((await plays(a, "First Song")) > 0, "the first song plays");
  await put(b, { name: "PlainTitle", artists: ["PlainBand"], yt_id: "9bZkp7q19f0", duration_ms: 200000 });
  await wait(400);
  await put(a, { name: LONG, artists: ["Third Band"], yt_id: "kJQP7kiw5Fk", duration_ms: 200000 });
  await wait(400);
  // whoever picked the song can skip it alone
  for (const [v, title] of [[a, EVIL.slice(0, 12)], [b, LONG.slice(0, 12)]]) {
    await send(v, { vote_skip: true });
    check((await plays(a, title)) > 0, `then the next one (${title}...)`);
    await wait(400);
  }
  await a.page.locator(".room-leave, button[aria-label='Leave room']").first().click();
  check((await until(() => a.page.locator(".recap").isVisible(), 4000)) > 0, "leaving shows the songs you traded");
  const p = a.page;
  const rows = await p.locator(".traded .row").evaluateAll((els) => els.map((e) => ({ t: e.querySelector(".t").textContent, s: e.querySelector(".s").textContent, by: e.querySelector(".by")?.textContent, href: e.querySelector("a")?.href, target: e.querySelector("a")?.target, rel: e.querySelector("a")?.rel })));
  check(rows.length === 3 && rows[0].t === "First Song" && rows[0].s === "Band One, Guest" && rows[0].by === "Picked by you", "first song: title, artists, picked by you");
  check(rows[1]?.t === EVIL && rows[1].s === "<b>Bold</b> & Co" && /^Picked by (?!you)\S/.test(rows[1].by), `second: the stranger's words as they are, and their name (${rows[1]?.by})`);
  check(rows[2]?.t === LONG && rows[2].by === "Picked by you", "third: in the order they played");
  check((await p.locator(".recap img[src='x'], .recap b, .recap [onerror]").count()) === 0 && (await p.evaluate(() => window.__pwned)) === undefined, "a title that looks like a page is only text");
  check(rows.map((r) => r.href).join() === ["dQw4w9WgXcQ", "9bZkp7q19f0", "kJQP7kiw5Fk"].map((i) => `https://www.youtube.com/watch?v=${i}`).join() && rows.every((r) => r.target === "_blank" && /noopener/.test(r.rel) && /noreferrer/.test(r.rel)), "Open: each song's own page, in a new tab that knows nothing of this one");
  const words = await p.locator("#live-app").innerText();
  check(!/\d+\s*(songs?|tracks?)|traded\s+\d/i.test(words), "no count of songs anywhere");

  await p.locator(".recap-btn.copy").nth(1).click();
  check((await until(() => p.locator(".recap-btn.copy").nth(1).innerText().then((t) => t.includes("Copied")), 2000)) > 0, "Copy says Copied");
  check((await p.evaluate(() => navigator.clipboard.readText())) === `<b>Bold</b> & Co - ${EVIL}`, "and the clipboard holds artist and title, as text");
  check((await p.locator(".recap-status").textContent()).startsWith("Copied: "), "said for a screen reader too");
  check((await until(() => p.locator(".recap-btn.copy").nth(1).innerText().then((t) => t.trim() === "Copy"), 4000)) > 0, "the button is Copy again after a moment");
  await p.evaluate(() => { navigator.clipboard.writeText = () => Promise.reject(new Error("no")); });
  await p.locator(".recap-btn.copy").first().click();
  check((await until(() => p.locator(".recap-status").textContent().then((t) => t.includes("did not allow") && t.includes("Band One, Guest - First Song")), 2000)) > 0, "a browser that refuses: the page says so and shows the song to copy by hand");
  await p.setViewportSize({ width: 375, height: 568 });
  await p.evaluate(() => { document.querySelector("#live-app").scrollTop = 0; });
  await p.locator(".recap").evaluate((e) => e.scrollIntoView());
  await p.locator(".recap-btn.copy").first().click();
  check(await p.evaluate(() => { const r = document.querySelector(".recap-status").getBoundingClientRect(); return r.height > 10 && r.top >= 0 && r.bottom <= innerHeight; }), "on a phone with a long list that line is on the screen, not below it");
  const [dl] = await Promise.all([p.waitForEvent("download"), p.click(".recap-save")]);
  const file = fs.readFileSync(await dl.path(), "utf8");
  check(dl.suggestedFilename() === "noobify-songs.txt" && file.startsWith("Band One, Guest - First Song\r\n  Picked by you\r\n  https://www.youtube.com/watch?v=dQw4w9WgXcQ") && file.includes(EVIL), "Save the list: a plain text file with every song");

  for (const [w, h] of SIZES) {
    await p.setViewportSize({ width: w, height: h });
    await wait(250);
    await p.evaluate(() => { const e = document.querySelector("#live-app"); e.scrollTop = 0; });
    const m = await p.evaluate(() => {
      const bad = [];
      if (document.documentElement.scrollWidth > innerWidth || document.querySelector("#live-app").scrollWidth > document.querySelector("#live-app").clientWidth) bad.push("scrolls sideways");
      const next = document.querySelector(".next-go").getBoundingClientRect();
      if (next.bottom > innerHeight || next.top < 0) bad.push(`Next stranger is off the first screen (${Math.round(next.bottom)})`);
      const others = [...document.querySelectorAll("#live-app button, #live-app a")].filter((e) => !e.matches(".next-go")).map((e) => e.getBoundingClientRect());
      if (others.some((r) => r.width * r.height > next.width * next.height)) bad.push("something is bigger than Next stranger");
      for (const e of document.querySelectorAll(".recap-btn, .recap-save, .next-go")) { const r = e.getBoundingClientRect(); if (r.width < 43.5 || r.height < 43.5) bad.push(`${e.className} ${Math.round(r.width)}x${Math.round(r.height)}`); }
      for (const row of document.querySelectorAll(".traded .row")) {
        const box = row.getBoundingClientRect();
        const acts = row.querySelector(".recap-acts").getBoundingClientRect();
        for (const e of row.querySelectorAll(".t, .s, .by")) { const r = e.getBoundingClientRect(); if (r.right > acts.left + 1 || r.bottom > box.bottom + 1 || e.scrollWidth > e.clientWidth + 1) bad.push(`${e.className} is cut or covered`); }
        for (const e of row.querySelectorAll(".recap-btn")) if (!e.getAttribute("aria-label")) bad.push("a button with no name");
      }
      return bad;
    });
    check(m.length === 0, `${w}x${h}: Next stranger first and biggest, every song whole, buttons big enough (${m.join("; ")})`);
    if (SHOTS) {
      await p.screenshot({ path: path.join(SHOTS, `ended-${w}x${h}.png`) });
      if (h < 850) { await p.evaluate(() => document.querySelector(".recap").scrollIntoView()); await p.screenshot({ path: path.join(SHOTS, `ended-${w}x${h}-list.png`) }); }
    }
  }
  await p.setViewportSize({ width: 1280, height: 800 });

  await p.click(".next-go");
  check((await until(async () => a.joins.length === 2, 4000)) > 0 && JSON.stringify(a.joins[1].tags) === '["shoegaze"]', "Next stranger: one click and in line again, with the same interests");
  check((await until(() => p.locator(".wait-card").isVisible(), 4000)) > 0 && (await p.locator(".recap").count()) === 0, "straight to the waiting screen");

  // the other one, from the same kind of page: Escape twice
  await b.page.locator(".room-leave, button[aria-label='Leave room']").first().click();
  check((await until(() => b.page.locator(".recap").isVisible(), 4000)) > 0, "the other sees the list too");
  const bBy = await b.page.locator(".traded .by").allInnerTexts();
  check(bBy.length === 3 && bBy[1] === "Picked by you" && bBy[0] !== "Picked by you", `with the picks the other way round (${bBy.join(", ")})`);
  await b.page.keyboard.press("Escape");
  await wait(200);
  check(b.joins.length === 1 && (await b.page.locator(".esc-line").innerText()) === "Press Esc again for Next stranger", "Escape once only says what twice does");
  await b.page.keyboard.press("Escape");
  check((await until(async () => b.joins.length === 2, 4000)) > 0 && JSON.stringify(b.joins[1].tags) === '["shoegaze"]', "Escape twice: in line again, with the same interests");
  await b.page.keyboard.press("Escape");
  await b.page.keyboard.press("Escape");
  await wait(500);
  check(b.joins.length === 2, "and not once more from the waiting screen");
  await a.ctx.close();
  await b.ctx.close();

  // nothing played: no list (a new relay: the first one keeps these two apart for a while)
  await stack.stop();
  stack = await startStack();
  const c = await visitor("c", false);
  const d = await visitor("d", true);
  for (const v of [c, d]) await v.page.click(".start-btn");
  await until(() => c.page.locator(".chat-form input").isVisible(), 20000);
  await c.page.locator(".room-leave, button[aria-label='Leave room']").first().click();
  check((await until(() => c.page.locator(".next-go").isVisible(), 4000)) > 0 && (await c.page.locator(".recap, .traded").count()) === 0, "no song played: no list, only the way on");
  await c.ctx.close();
  await d.ctx.close();
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`\nlive recap: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
