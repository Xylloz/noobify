// The way in to a stranger match, in a real page against the staging relay: one button, optional interests,
// the line both see when they meet, Escape twice, and the radio while waiting.
//   PLAYWRIGHT=/path/to/playwright CHROMIUM=/path/to/chrome node site/test-live-start.mjs
// (SHOTS_DIR=<folder> also writes a picture of every state at every size.)
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const SHOTS = process.env.SHOTS_DIR || "";
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
const SIZES = [[1440, 900], [900, 600], [375, 812], [320, 568], [844, 390]];
const LABEL = "Add interests (optional — e.g. hip-hop, shoegaze, anime)";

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
async function until(fn, ms = 8000, step = 25) {
  const t0 = Date.now();
  for (;;) {
    if (await fn().catch(() => false)) return Math.max(1, Date.now() - t0);
    if (Date.now() - t0 > ms) return -1;
    await wait(step);
  }
}

let stack = await startStack();
const fresh = async () => {
  await stack.stop();
  stack = await startStack();
};
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const errors = [];
const urls = [];
// Every request of a visitor is kept: what went to the matcher, and every address asked for.
async function visitor(name, second, { w = 1280, h = 800, motion = "reduce", refuseSound = false } = {}) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, reducedMotion: motion });
  // (refuseSound: a browser that will not start a video with its sound on)
  let yt = MOCK_YT.replace("  return api;", "  window.__yt = api;\n  return api;");
  if (refuseSound) yt = yt.replace("state: opts.playerVars?.autoplay ? 1 : 2", "state: -1").replace("const emit = (s) => { st.state = s;", "const emit = (s) => { if (s === 1 && !st.muted) s = -1; st.state = s;");
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: yt }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  const v = { ctx, page, name, joins: [], leaves: 0, sockets: [] };
  page.on("pageerror", (e) => errors.push(`${name}: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error" && !/Failed to load resource|ERR_FAILED|net::/.test(m.text())) errors.push(`${name}: ${m.text()}`);
  });
  page.on("request", (r) => {
    urls.push(r.url());
    if (r.method() !== "POST") return;
    if (/\/api\/match\/[^/]+\/enqueue$/.test(r.url())) v.joins.push({ url: r.url(), at: Date.now(), body: JSON.parse(r.postData() || "{}") });
    if (/\/api\/match\/[^/]+\/leave$/.test(r.url())) v.leaves++;
  });
  page.on("websocket", (s) => {
    const rec = { open: true };
    v.sockets.push(rec);
    s.on("close", () => (rec.open = false));
  });
  await page.goto(`${stack.site}/live/duet${second ? `?relay=${encodeURIComponent(stack.second)}` : ""}`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector(".start-btn");
  return v;
}
const pills = (v) => v.page.locator(".tag-pill .ell").allInnerTexts();
const type = async (v, text, key = "Enter") => {
  await v.page.locator("#duet-tags").pressSequentially(text);
  if (key) await v.page.keyboard.press(key);
};
const inRoom = (v, ms = 15000) => until(() => v.page.locator(".chat-form input").isVisible().then(async (seen) => seen || (await v.page.locator("body[data-view='room']").count()) > 0), ms);
const ice = (v) => v.page.locator(".ice-line").textContent();

// What a size must hold whatever is on the page: no sideways scroll, nothing cut, big enough to press.
const MEASURE = () => {
  const bad = [];
  if (document.documentElement.scrollWidth > innerWidth) bad.push(`scrolls sideways (${document.documentElement.scrollWidth})`);
  for (const e of document.querySelectorAll("#main button, #main input, #main h1, #main p, #main label, .ice-line, .stage-note")) {
    const r = e.getBoundingClientRect();
    if (!r.width || !r.height || e.closest(".sr") || e.classList.contains("sr") || e.closest(".room-topbar.quiet") || getComputedStyle(e).visibility === "hidden") continue;
    if (r.left < -0.5 || r.right > innerWidth + 0.5) bad.push(`${e.className || e.tagName} leaves the page`);
    if (e.tagName !== "INPUT" && e.scrollWidth > e.clientWidth + 1 && !e.classList.contains("ell") && getComputedStyle(e).textOverflow !== "ellipsis") bad.push(`${e.className || e.tagName} is cut`);
  }
  return bad;
};
async function everySize(v, label, extra) {
  for (const [w, h] of SIZES) {
    await v.page.setViewportSize({ width: w, height: h });
    await wait(350);
    const bad = await v.page.evaluate(MEASURE);
    const more = extra ? await extra(w, h) : [];
    check(bad.length === 0 && more.length === 0, `${w}x${h} ${label}: fits (${[...bad, ...more].slice(0, 4).join("; ") || "nothing cut, nothing off the page"})`);
    if (SHOTS) await v.page.screenshot({ path: path.join(SHOTS, `${label.replace(/[^a-z0-9]+/gi, "-")}-${w}x${h}.png`) });
  }
  await v.page.setViewportSize({ width: 1280, height: 800 });
}

try {
  // ---- the start: one button, and nothing that has to be done first ----
  {
    const a = await visitor("start", false);
    const p = a.page;
    check((await p.locator("[data-vibe], .vibes, .card, .any-chip").count()) === 0 && !/mood|genre/i.test(await p.locator("main").innerText()), "there is no mood or genre to pick, in buttons or in words");
    check((await p.locator("main .btn").count()) === 1 && (await p.locator(".start-btn").innerText()).trim() === "Meet a Stranger", "one big button: Meet a Stranger");
    check((await p.locator("label[for='duet-tags']").innerText()) === LABEL, "the field under it says the interests are optional");
    const place = () => p.evaluate(() => {
      const b = document.querySelector(".start-btn").getBoundingClientRect();
      const t = document.querySelector(".tag-input").getBoundingClientRect();
      const out = [];
      if (Math.abs((b.left + b.right) / 2 - innerWidth / 2) > 2) out.push("button off centre");
      if (t.top < b.bottom || t.top - b.bottom > 40) out.push(`interests not right under the button (${Math.round(t.top - b.bottom)})`);
      if (b.top < 0 || b.bottom > innerHeight) out.push("button not on the first screen");
      if (b.height < 44) out.push("button too low");
      const f = document.querySelector("#duet-tags").getBoundingClientRect();
      if (f.bottom > innerHeight && !document.querySelector("#duet-tags").readOnly) out.push("the field is below the first screen");
      for (const x of document.querySelectorAll(".tag-x")) if (innerWidth < 768 && x.getBoundingClientRect().width < 44) out.push("remove too small");
      return out;
    });
    await everySize(a, "start", place);

    // pills
    await type(a, "  Hip-Hop ");
    check((await pills(a)).join("|") === "hip-hop", "Enter adds a pill, trimmed and in small letters");
    check(a.joins.length === 0 && (await p.locator(".wait-card").count()) === 0, "and Enter in the field does not start anything");
    await type(a, "shoegaze,", "");
    check((await pills(a)).join("|") === "hip-hop|shoegaze" && (await p.locator("#duet-tags").inputValue()) === "", "a comma adds one too");
    await type(a, "HIP-HOP");
    check((await pills(a)).length === 2, "the same one twice stays one");
    await type(a, "an interest that is far too long");
    check((await pills(a)).length === 2 && /24 characters/.test(await p.locator(".tag-note").innerText()) && (await p.locator("#duet-tags").inputValue()).length > 24, "one over 24 characters is not added, and stays in the field to be shortened");
    await p.locator("#duet-tags").fill("");
    await p.locator("#duet-tags").fill("anime, city pop, lo-fi, techno, extra");
    check((await pills(a)).join("|") === "hip-hop|shoegaze|anime|city pop|lo-fi", "five at most, also from a pasted list");
    await everySize(a, "start-five-interests", place);
    await p.locator(".tag-pill", { hasText: "anime" }).locator("button").click();
    check((await pills(a)).join("|") === "hip-hop|shoegaze|city pop|lo-fi" && (await p.evaluate(() => document.activeElement.id)) === "duet-tags", "a pill's own button removes it and gives the field back");
    await p.keyboard.press("Backspace");
    check((await pills(a)).length === 3, "Backspace in the empty field takes the last one back");
    await type(a, "<img src=x onerror=1>");
    check((await p.locator(".tag-pill img").count()) === 0 && (await pills(a)).length === 4, "markup typed as an interest is only text");
    await a.ctx.close();
  }

  // ---- no clicks but one: no interests, matched at once ----
  {
    const a = await visitor("plain-a", false);
    const b = await visitor("plain-b", true);
    await a.page.click(".start-btn");
    await until(() => a.page.locator(".wait-card").isVisible());
    await until(async () => /in line/.test(await a.page.locator(".wait-line").first().innerText()));
    check(a.joins.length === 1 && !("tags" in a.joins[0].body), "without interests one click joins the line and sends none");
    const t0 = Date.now();
    await b.page.click(".start-btn");
    const took = await until(async () => b.page.locator(".ice-line").count().then((n) => n > 0), 8000, 10);
    check(took > 0 && Date.now() - t0 < 2500, `two people without interests meet at once (${Date.now() - t0} ms from the click to the room)`);
    await inRoom(a);
    check((await ice(a)) === "Matched with a random stranger" && (await ice(b)) === "Matched with a random stranger", "both read: Matched with a random stranger");
    await everySize(b, "matched-random");
    await a.ctx.close();
    await b.ctx.close();
  }

  // ---- a shared interest; a word still being typed counts ----
  await fresh();
  {
    const a = await visitor("tag-a", false, { motion: "no-preference" });
    const b = await visitor("tag-b", true, { motion: "no-preference" });
    await type(a, "shoegaze");
    await type(a, "city pop");
    await a.page.click(".start-btn");
    check((await until(async () => /First, someone who also likes: shoegaze, city pop/.test(await a.page.locator(".wait-card").innerText()), 3000)) > 0, "while waiting it says the interests come first");
    await type(b, "Shoegaze", "");
    await b.page.click(".start-btn");
    await until(async () => b.joins.length === 1);
    check(JSON.stringify(b.joins[0]?.body.tags) === '["shoegaze"]', "a word still being typed when the button is pressed counts");
    check((await until(async () => /You both like: shoegaze\. Say hi!/.test(await b.page.locator(".centre.moment").innerText()), 4000, 10)) > 0, "the match moment says what both like");
    if (SHOTS) await b.page.screenshot({ path: path.join(SHOTS, "moment-shared-1280x800.png") });
    await inRoom(a);
    await inRoom(b);
    check((await ice(a)) === "You both like: shoegaze" && (await ice(b)) === "You both like: shoegaze", "and in the room both read: You both like: shoegaze (the other's remaining interests are not shown)");
    check((await b.page.locator(".chat-log").textContent()).includes("You both like: shoegaze. Say hi!"), "and the chat opens with it");
    check(!(await b.page.locator("body").innerText()).includes("city pop"), "an interest only one of them has is never shown to the other");
    await everySize(b, "matched-shared", async () => (await b.page.locator(".ice-line").isVisible()) ? [] : ["the line is not visible"]);

    // ---- Escape twice ----
    const p = b.page;
    await p.locator(".chat-form input").click();
    await p.keyboard.type("half a thought");
    await p.keyboard.press("Escape");
    await p.keyboard.press("Escape");
    await wait(300);
    check((await p.locator(".chat-form input").inputValue()) === "half a thought" && b.joins.length === 1, "Escape twice with words in the chat box: nothing happens, the words stay");
    await p.locator(".chat-form input").fill("");
    await p.locator(".chat-form input").focus();
    await p.keyboard.press("Escape");
    check((await p.evaluate(() => document.activeElement.tagName)) !== "INPUT" && b.joins.length === 1, "in an empty box the first Escape only steps out of it");
    check((await p.locator(".stage-note").innerText()).includes("Press Esc again for Next stranger") && (await p.locator(".next-btn.armed").count()) === 1, "and says: Press Esc again for Next stranger, with the Next button lit");
    await p.locator(".chat-form input").focus();
    await p.keyboard.press("Escape");
    check(b.joins.length === 1, "going back into the box starts it over: Next never fires from inside a field");
    await wait(3300);
    check((await p.locator(".next-btn.armed").count()) === 0 && !(await p.locator(".stage-note").innerText()).includes("Esc"), "after three seconds it is off again");
    await p.keyboard.press("Escape");
    check(b.joins.length === 1, "so a late second Escape is a first one");
    for (const [w, h] of [[1440, 900], [900, 600]]) {
      await p.setViewportSize({ width: w, height: h });
      await wait(3300);
      await p.keyboard.press("Escape");
      await wait(250);
      const seen = await p.evaluate(() => {
        const r = [...document.querySelectorAll(".stage-note .inline-msg")].find((x) => x.offsetHeight).getBoundingClientRect();
        return [0.02, 0.1, 0.3].every((f) => document.elementFromPoint(r.left + r.width * f, r.top + r.height / 2)?.closest(".inline-msg"));
      });
      check(seen, `${w}x${h}: nothing lies over the Esc line`);
      if (SHOTS) await p.screenshot({ path: path.join(SHOTS, `esc-hint-${w}x${h}.png`) });
    }
    await p.setViewportSize({ width: 1280, height: 800 });
    await wait(3100);
    await p.keyboard.press("Escape");
    await wait(2500);
    const socketsBefore = b.sockets.filter((s) => s.open).length;
    const t1 = Date.now();
    await p.keyboard.press("Escape");
    check((await until(async () => b.joins.length === 2, 3000, 5)) > 0, `a second Escape 2.5 s later goes on at once (${b.joins[1]?.at - t1} ms to the new place in line)`);
    check(JSON.stringify(b.joins[1]?.body.tags) === '["shoegaze"]', "in line again with the same interests");
    check(socketsBefore === 1 && (await until(async () => b.sockets.every((s) => !s.open), 3000)) > 0, "and the old room's connection is closed");
    check((await until(() => a.page.locator(".left-card").isVisible(), 4000)) > 0, "the other is told kindly");
    check((await p.locator(".summary, .traded").count()) === 0, "no card about traded songs on the way");
    await a.ctx.close();
    await b.ctx.close();
  }

  // ---- different interests: anyone, after six seconds ----
  await fresh();
  {
    const a = await visitor("wide-a", false);
    const b = await visitor("wide-b", true);
    await type(a, "shoegaze");
    await type(b, "phonk");
    await a.page.click(".start-btn");
    await b.page.click(".start-btn");
    await until(async () => b.joins.length === 1);
    const t0 = b.joins[0].at;
    await wait(4500);
    check((await a.page.locator(".wait-card").isVisible()) && (await b.page.locator(".wait-card").isVisible()), "two with nothing in common are still looking for a shared interest at 4.5 s");
    await until(async () => b.page.locator(".ice-line").count().then((n) => n > 0), 8000, 20);
    const took = Date.now() - t0;
    check(took >= 5500 && took < 8500, `and meet when six seconds are up (${took} ms)`);
    await inRoom(a);
    check((await ice(a)) === "Matched with a random stranger" && (await ice(b)) === "Matched with a random stranger", "then both read: Matched with a random stranger");
    await a.ctx.close();
    await b.ctx.close();
  }

  // ---- what may not be shown to a stranger is left out; what the relay sends is only text ----
  await fresh();
  {
    const a = await visitor("bad-a", false);
    await type(a, "shoegaze");
    await type(a, "www.example.com");
    await type(a, "snap coolguy99");
    await a.page.click(".start-btn");
    check((await until(async () => /Some interests can't be used here and were left out/.test(await a.page.locator(".wait-card").innerText()), 4000)) > 0, "a link and a contact handle are left out, and it says so");
    check(/also likes: shoegaze\s*$/m.test(await a.page.locator(".wait-card").innerText()), "the rest still counts");
    await a.page.click("text=Cancel");
    await a.page.waitForSelector(".start-btn");
    check((await pills(a)).join("|") === "shoegaze", "back at the start the pills are what was kept");
    await a.ctx.close();

    const b = await visitor("evil-a", false, { motion: "no-preference" });
    const c = await visitor("evil-b", true);
    await c.page.click(".start-btn");
    await until(async () => c.joins.length === 1);
    await wait(500);
    await b.ctx.route(/\/api\/match\/[^/]+\/enqueue$/, async (r) => {
      if (r.request().method() !== "POST") return r.continue();
      const res = await r.fetch();
      const d = await res.json().catch(() => null);
      if (!d || d.status !== "matched") return r.fulfill({ response: res });
      return r.fulfill({ response: res, json: { ...d, matchKind: "tag", sharedTags: ["<img src=x onerror=window.__x=1>", "<b>bold</b>", { a: 1 }, "ok"] } });
    });
    await b.page.click(".start-btn");
    await inRoom(b);
    const line = await ice(b);
    check(line.startsWith("You both like: ") && line.includes("ok") && (await b.page.locator(".ice-line *").count()) === 0 && (await b.page.evaluate(() => window.__x)) === undefined, `a relay that sends markup gets plain text on the page (${JSON.stringify(line)})`);
    await b.ctx.close();
    await c.ctx.close();
  }

  // ---- the radio while waiting ----
  await fresh();
  {
    const a = await visitor("radio-a", false);
    const p = a.page;
    await type(a, "shoegaze");
    const t0 = Date.now();
    await p.click(".start-btn");
    await until(async () => a.joins.length === 1);
    await everySize(a, "waiting");
    await wait(Math.max(0, 9000 - (Date.now() - t0)));
    check(!(await p.locator(".radio-offer").isVisible()), "nine seconds in, no radio is offered yet");
    check((await until(() => p.locator(".radio-offer").isVisible(), 4000)) > 0 && Date.now() - t0 > 10_000, `after ten seconds it is (${Date.now() - t0} ms)`);
    check((await p.locator(".radio-offer").innerText()).trim() === "Listen to Radio while waiting", "one button: Listen to Radio while waiting");
    await everySize(a, "radio-offer");
    await p.click(".radio-offer");
    check((await until(() => p.locator(".wait-radio .player-frame-host iframe, .wait-radio .player-frame-host > *").count().then((n) => n > 0), 6000)) > 0 && (await p.locator(".wait-radio").isVisible()), "one click and a live House Radio station plays in the page");
    check(/House Radio · \S/.test(await p.locator(".wait-radio").innerText()), `it says which (${(await p.locator(".wait-radio-meta").innerText()).replace(/\s+/g, " ")})`);
    await wait(1800);
    check(!(await p.locator(".wait-radio .tap-sound-pill").isVisible()) && (await p.evaluate(() => window.__yt.isMuted())) === false, "with its sound on: no second press");
    check((await p.locator(".wait-card h1").innerText()) === "Looking for someone…" && a.leaves === 0, "and the place in line is kept");
    await everySize(a, "radio-playing", () => p.evaluate(() => {
      const r = document.querySelector(".wait-radio-stage").getBoundingClientRect();
      const out = r.width >= 200 && r.height >= 199 ? [] : [`video ${r.width}x${r.height}`];
      for (const b of document.querySelectorAll(".wait-card button")) {
        const q = b.getBoundingClientRect();
        if (q.height && q.bottom > innerHeight + 0.5) out.push(`${b.textContent} is below the first screen`);
      }
      return out;
    }));
    await wait(Math.max(0, 47_000 - (Date.now() - t0)));
    check((await p.locator(".wait-radio").isVisible()) && (await p.locator(".empty-stack").count()) === 0, "47 seconds in (the line alone gives up at 30) the radio still plays and nobody was told 'No one yet'");
    check(a.joins.length >= 3 && a.joins.slice(1).every((j) => j.body.queue_token && JSON.stringify(j.body.tags) === '["shoegaze"]'), `the place was renewed with its own token in the request body (${a.joins.length - 1} times)`);
    const b = await visitor("radio-b", true);
    await b.page.click(".start-btn");
    const t1 = Date.now();
    const got = await until(async () => p.locator(".ice-line").count().then((n) => n > 0), 9000, 20);
    check(got > 0, `someone comes: the listener is taken into the duet by itself (${Date.now() - t1} ms)`);
    await inRoom(b);
    check((await p.locator(".wait-radio").count()) === 0 && (await until(async () => a.sockets.filter((s) => s.open).length === 1, 3000)) > 0, "the radio has stopped and its connection is closed: only the duet's is open");
    await b.page.fill(".chat-form input", "hello listener");
    await b.page.press(".chat-form input", "Enter");
    check((await until(async () => (await p.locator(".chat-text", { hasText: "hello listener" }).count()) > 0, 4000)) > 0, "and they can talk");
    await a.ctx.close();
    await b.ctx.close();
  }

  // ---- a relay that restarts under the radio, and a station that cannot be reached ----
  await fresh();
  {
    const a = await visitor("lost-a", false, { refuseSound: true });
    const p = a.page;
    await p.click(".start-btn");
    await p.waitForSelector(".radio-offer:not([hidden])", { timeout: 14_000 });
    await a.ctx.route(/\/api\/radio/, (r) => r.abort());
    await p.click(".radio-offer");
    check((await until(async () => /still in line/.test(await p.locator(".wait-card").innerText()), 6000)) > 0 && (await p.locator(".radio-offer").isEnabled()), "a radio that can't be reached says so, the wait goes on and it can be tried again");
    await a.ctx.unroute(/\/api\/radio/);
    await p.click(".radio-offer");
    await p.waitForSelector(".wait-radio:not([hidden])", { timeout: 6000 });
    check((await until(() => p.locator(".wait-radio .tap-sound-pill").isVisible(), 6000)) > 0 && (await p.evaluate(() => window.__yt.isMuted() && window.__yt.getPlayerState())) === 1, "a browser that refuses sound: it plays muted, with the Tap for sound button");
    const joins = a.joins.length;
    let gone = true;
    await a.ctx.route(/\/api\/match\/[^/]+\/status/, (r) => (gone ? ((gone = false), r.fulfill({ status: 200, contentType: "application/json", headers: { "access-control-allow-origin": "*" }, body: '{"status":"timeout"}' })) : r.continue()));
    check((await until(async () => a.joins.length > joins, 5000)) > 0 && (await p.locator(".wait-radio").isVisible()), "a place in line that was lost is taken again while the radio plays");
    await p.click("text=Stop radio");
    check(!(await p.locator(".wait-radio").isVisible()) && (await p.locator(".wait-card").isVisible()) && (await p.locator(".radio-offer").isVisible()), "Stop radio stops only the radio");
    await p.click("text=Cancel");
    check((await until(() => p.locator(".start-btn").isVisible(), 3000)) > 0 && a.leaves >= 1 && (await until(async () => a.sockets.every((s) => !s.open), 3000)) > 0, "Cancel leaves the line and no connection stays open");
    const kept = await p.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }, document.cookie]));
    check(!/shoegaze|tags|queue_token/i.test(kept), "nothing about interests or the line is stored in the browser");
    await a.ctx.close();
  }

  check(!urls.some((u) => /shoegaze|phonk|city%20pop|queue_token|match_receipt|peer_match_id/i.test(u)), `no interest and no token in any address asked for (${urls.length} requests)`);
  check(errors.length === 0, `no console or page errors (${errors.slice(0, 4).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`\nlive start: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
