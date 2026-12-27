// Two visitors, one stranger each, on this computer: 127.0.0.1 and 127.0.0.2 against the staging relay.
// Matched, chat in under a second, the other's typing and picking seen, a song found and queued with one
// action, both hear the same second, reactions rise, Next stranger, Escape twice, Block.
//   PLAYWRIGHT=/path/to/playwright CHROMIUM=/path/to/chrome node site/test-live-flow.mjs
// (SHOTS_DIR=<folder> also writes a picture of every step; VIDEO_DIR=<folder> films the first visitor.)
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const SHOTS = process.env.SHOTS_DIR || "";
const VIDEO = process.env.VIDEO_DIR || "";
const WIDTH = Number(process.env.FLOW_WIDTH || 1280);
const HEIGHT = Number(process.env.FLOW_HEIGHT || 800);
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
if (VIDEO) fs.mkdirSync(VIDEO, { recursive: true });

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
    const v = await fn().catch(() => false);
    if (v) return Date.now() - t0;
    if (Date.now() - t0 > ms) return -1;
    await wait(step);
  }
}

let stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const errors = [];
async function visitor(name, relayParam, { record = false } = {}) {
  const ctx = await browser.newContext({ viewport: { width: WIDTH, height: HEIGHT }, ...(record && VIDEO ? { recordVideo: { dir: VIDEO, size: { width: WIDTH, height: HEIGHT } } } : {}) });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${name}: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error" && !/Failed to load resource|ERR_FAILED|net::/.test(m.text())) errors.push(`${name}: ${m.text()}`);
  });
  await page.goto(`${stack.site}/live/duet${relayParam ? `?relay=${encodeURIComponent(stack.second)}` : ""}`, { waitUntil: "domcontentloaded" });
  return { ctx, page, name };
}
const snap = async (v, label) => {
  if (!SHOTS) return;
  await v.page.waitForTimeout(250);
  await v.page.screenshot({ path: path.join(SHOTS, `${v.name}-${label}.png`) });
};

async function pairUp(tag) {
  const a = await visitor(`${tag}a`, false);
  const b = await visitor(`${tag}b`, true);
  await a.page.waitForSelector(".start-btn");
  await b.page.waitForSelector(".start-btn");
  await a.page.click(".start-btn");
  await wait(300);
  await b.page.click(".start-btn");
  const r = await Promise.all([until(() => a.page.locator(".chat-panel").isVisible(), 15000), until(() => b.page.locator(".chat-panel").isVisible(), 15000)]);
  check(r[0] > 0 && r[1] > 0, `matched again for the ${tag === "e" ? "Escape" : "Block"} test`);
  return [a, b];
}

try {
  const A = await visitor("a", false, { record: true });
  const B = await visitor("b", true);
  await A.page.waitForSelector(".start-btn");
  check((await A.page.locator(".start-btn").innerText()).trim() === "Meet a Stranger", "first visit: the start button says Meet a Stranger");
  const cap = await A.page.locator(".start-caption").innerText();
  check(cap === "By starting, you confirm you are 18+ and agree to the Terms." && (await A.page.locator(".start-caption a").getAttribute("href")) === "/terms", "a caption under it says 18+ and Terms, with Terms a link");
  check((await A.page.locator(".start-legal a").count()) >= 2, "Terms, Privacy and Report abuse links stand beside it");
  check((await A.page.locator(".vibes, [data-vibe], .any-chip").count()) === 0 && (await A.page.locator(".start-btn").count()) === 1 && (await A.page.locator("#duet-tags").isVisible()), "the start has one button and the optional interests field, no mood to pick");
  await snap(A, "01-start");

  // ---- matched ----
  const t0 = Date.now();
  await A.page.click(".start-btn");
  await snap(A, "02-searching");
  await wait(300);
  await B.page.click(".start-btn");
  const inRoom = await Promise.all([until(() => A.page.locator(".chat-panel").isVisible(), 15000), until(() => B.page.locator(".chat-panel").isVisible(), 15000)]);
  check(inRoom[0] > 0 && inRoom[1] > 0, `matched and in the room (A ${inRoom[0]} ms, B ${inRoom[1]} ms after B pressed start)`);
  check((await A.page.locator(".chat-form input").isEnabled()) && (await B.page.locator(".chat-form input").isEnabled()), "chat is open at once: no song, no opt-in");
  check((await A.page.locator(".unlock-panel, .lock-card").count()) === 0, "no unlock panel or opt-in button any more");
  await snap(A, "03-matched");

  // ---- chat in under a second ----
  await A.page.fill(".chat-form input", "hello from A");
  const sent = Date.now();
  await A.page.press(".chat-form input", "Enter");
  const got = await until(async () => (await B.page.locator(".chat-text", { hasText: "hello from A" }).count()) > 0, 3000, 10);
  check(got > 0 && Date.now() - sent < 1000, `chat arrives in under one second (${Date.now() - sent} ms)`);
  await B.page.fill(".chat-form input", "hi A!");
  await B.page.press(".chat-form input", "Enter");
  check((await until(async () => (await A.page.locator(".chat-text", { hasText: "hi A!" }).count()) > 0, 3000, 10)) > 0, "and the other way");

  // ---- typing is seen ----
  await A.page.click(".chat-form input");
  await A.page.keyboard.type("typing something");
  check((await until(async () => /is typing/.test(await B.page.locator(".typing-line").innerText()), 3000)) > 0, "the other sees 'is typing…' (no words sent)");
  await snap(B, "04-typing");
  await A.page.fill(".chat-form input", "");
  check((await until(async () => !(await B.page.locator(".typing-line").isVisible()), 3000)) > 0, "and it goes when the box is emptied");

  // ---- search: one box, results at once, one action to queue ----
  await A.page.click('button[role="tab"][data-tab="queue"]');
  const box = A.page.locator(".omni-input");
  await box.click();
  await box.type("nightv", { delay: 30 });
  const tFirst = await until(() => A.page.locator(".omni-row").count().then((n) => n > 0), 2000, 10);
  check(tFirst > 0, `results show at once from the bundled list (${tFirst} ms)`);
  check((await A.page.locator(".omni-row").first().innerText()).toLowerCase().includes("nightvision"), "the first row is the song typed for");
  check((await B.page.locator(".turn").innerText()).toLowerCase().includes("picking"), "the other sees 'picking a song'");
  await snap(A, "05-search");
  const rowsBefore = await A.page.locator(".omni-row").evaluateAll((els) => els.map((e) => e.dataset.id));
  await wait(900); // the server's answer joins below, never between
  const rowsAfter = await A.page.locator(".omni-row").evaluateAll((els) => els.map((e) => e.dataset.id));
  check(rowsBefore.every((id, i) => rowsAfter[i] === id), "when the server's results join, the rows already shown do not move");
  await A.page.keyboard.press("ArrowDown");
  check((await A.page.locator('.omni-row[aria-selected="true"]').count()) === 1, "arrow keys move through the rows");
  await A.page.keyboard.press("Enter");
  check((await until(async () => (await B.page.locator(".queue-item, .player-stage iframe").count()) > 0, 6000)) > 0, "one Enter queues the song for both");

  // ---- both play the same second ----
  await until(async () => (await Promise.all([A, B].map((v) => v.page.evaluate(() => window.__noobifyPlayerState?.playing && window.__noobifyPlayerState?.positionSec > 0.5)))).every(Boolean), 12000, 100);
  const pos = await Promise.all([A, B].map((v) => v.page.evaluate(() => window.__noobifyPlayerState?.positionSec)));
  check(pos[0] > 0 && pos[1] > 0 && Math.abs(pos[0] - pos[1]) < 1.0, `both play the same second (A ${pos[0]} s, B ${pos[1]} s)`);
  await snap(A, "06-playing");
  await snap(B, "06-playing");

  // ---- reactions rise ----
  if (await B.page.locator('.react-quick button[data-react="fire"]').isVisible()) await B.page.click('.react-quick button[data-react="fire"]');
  else {
    await B.page.click(".react-open"); // on a phone the three sit behind the smile
    await B.page.click('.react-btn.big[data-react="fire"]');
  }
  check((await until(async () => (await A.page.locator(".floater").count()) > 0, 3000, 25)) > 0, "a reaction rises on the other's page");
  await snap(A, "07-reaction");

  // ---- Visualizer keeps the player visible at its allowed size ----
  await A.page.click('.stage-mode-btn[data-mode="visualizer"]');
  await wait(300);
  const ps = await A.page.locator(".player-stage").boundingBox();
  check(ps && ps.width >= 200 && ps.height >= 200, `in Visualizer the player stays visible at ${Math.round(ps.width)}x${Math.round(ps.height)} (200x200 is the smallest allowed)`);
  const over = await A.page.evaluate(() => {
    const r = document.querySelector(".player-stage").getBoundingClientRect();
    const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return Boolean(hit && hit.closest(".player-stage"));
  });
  check(over, "nothing lies over the player in Visualizer");
  const hosts = await A.page.evaluate(() => window.__ytPlayerHosts || []);
  check(hosts.length >= 1 && hosts.every((h) => h === "https://www.youtube-nocookie.com"), `every YouTube player made carries the no-cookie host (${hosts.length} made)`);
  await snap(A, "08-visualizer");
  await A.page.click('.stage-mode-btn[data-mode="lyrics"]');
  check((await until(async () => (await A.page.locator(".lyr-line").count()) > 0, 4000)) > 0, "Lyrics mode shows the words");
  await snap(A, "09-lyrics");
  await A.page.click('.stage-mode-btn[data-mode="video"]');

  // ---- Next stranger: a kind line and one button on the other side ----
  await A.page.click(".next-btn");
  check((await until(() => B.page.locator(".left-card").isVisible(), 4000)) > 0, "the other sees a kind line and one button when you go");
  check((await B.page.locator(".left-card button").count()) === 1, "with exactly one button");
  await snap(B, "10-left");
  check(await A.page.locator(".wait-card").isVisible(), "Next stranger starts the next search at once");

  await A.ctx.close();
  await B.ctx.close();

  // ---- Escape twice: a fresh relay, since the matcher will not pair the same two again at once ----
  await stack.stop();
  stack = await startStack();
  {
    const [a2, b2] = await pairUp("e");
    await b2.page.click(".chat-form input");
    await b2.page.keyboard.type("keep this");
    await b2.page.keyboard.press("Escape");
    await b2.page.keyboard.press("Escape");
    await wait(300);
    // on a phone the first Escape closes the chat sheet (that is "what is open"); either way nobody is sent away
    const stayed = !(await b2.page.locator(".wait-card").isVisible()) && (WIDTH < 768 || (await b2.page.locator(".chat-panel").isVisible()));
    check(stayed, "Escape twice while typing does nothing (it only closes the sheet on a phone)");
    await wait(3300); // let a hint that the second Escape armed run out
    await b2.page.evaluate(() => { const i = document.querySelector(".chat-form input"); i.value = ""; i.blur(); });
    await b2.page.locator("body").click({ position: { x: 5, y: 300 } });
    await b2.page.keyboard.press("Escape");
    check((await until(async () => /Press Esc again for Next stranger/.test(await b2.page.locator(".stage-note").innerText()), 1500)) > 0, "the first Escape says to press it again");
    await snap(b2, "11-escape-hint");
    await b2.page.keyboard.press("Escape");
    check((await until(() => b2.page.locator(".wait-card").isVisible(), 4000)) > 0, "the second Escape goes to the next stranger");
    check((await until(() => a2.page.locator(".left-card").isVisible(), 4000)) > 0, "and the other is told kindly");
    await a2.ctx.close();
    await b2.ctx.close();
  }

  // ---- Block: one click, one line ----
  await stack.stop();
  stack = await startStack();
  {
    const [a3, b3] = await pairUp("k");
    await a3.page.click(".chat-head button:has-text('Block')");
    check((await until(async () => /Blocked/.test(await a3.page.locator(".wait-card").innerText()), 4000)) > 0, "Block: one click, a short confirmation line, and the search goes on");
    await snap(a3, "12-blocked");
    check((await until(() => b3.page.locator(".status-box").isVisible(), 4000)) > 0, "the other side is told the chat ended");
    await a3.ctx.close();
    await b3.ctx.close();
  }

  // ---- closed region: one calm line, the player stays (the front answers 451 on demand) ----
  {
    const c = await visitor("r", false);
    await stack.mode({ region: true });
    await c.page.waitForSelector(".start-btn");
    await c.page.click(".start-btn");
    check((await until(async () => /aren't available in your country yet/.test(await c.page.locator(".region-closed").innerText()), 4000)) > 0, "closed region: one calm line");
    check((await c.page.locator(".region-closed a").count()) === 1 && (await c.page.locator(".region-closed a[href*='radio']").count()) === 0, "with only the way back (the radio's join is closed too, so no link to it)");
    await snap(c, "13-region");
    await c.ctx.close();
  }

  check(errors.length === 0, `no console or page errors (${errors.slice(0, 4).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`\nlive flow: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
