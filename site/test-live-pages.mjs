// Page behaviour in a real browser against the staging relay (through tools/relay-front.mjs):
//  - House Radio chat asks for the 18+ / Terms consent before the first send;
//  - House Radio lyrics come from the relay, and a very long word or a line of Japanese wraps at 375 and 1280;
//  - a closed country (451) is one calm line on /live/, /live/rooms, /live/duet and /live/radio, with no alert and
//    no radio link that would only lead to another 451, also when it begins while waiting for a match.
// Needs PLAYWRIGHT (module path) and CHROMIUM (binary).
import { createRequire } from "node:module";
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
const REGION = "aren't available in your country";
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
let stack = await startStack();
const errors = [];

async function visit(width, url, { storage = true } = {}) {
  const ctx = await browser.newContext({ viewport: { width, height: 800 }, hasTouch: width < 600, isMobile: width < 600 });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  const lyricsAsked = [];
  page.on("request", (r) => /\/api\/lyrics/.test(r.url()) && lyricsAsked.push(r.url()));
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`${stack.site}${url}`, { waitUntil: "domcontentloaded" });
  return { ctx, page, lyricsAsked };
}
async function playStation(page) {
  await page.waitForSelector(".station-card", { timeout: 8000 });
  await page.locator(".station-card").first().locator("button").click();
  await page.waitForSelector(".now-track", { timeout: 10000 });
}

try {
  // ---- House Radio: consent before the first send, lyrics from the relay ----
  {
    const v = await visit(1280, "/live/radio");
    await playStation(v.page);
    await v.page.waitForSelector(".chat-form button", { state: "visible", timeout: 8000 });
    const label = (await v.page.locator(".chat-form button").first().innerText()).trim();
    const note = (await v.page.locator(".chat-caption").innerText()).trim();
    check(label === "Send" && note === "By sending, you confirm you are 18+ and agree to the Terms.", `radio chat, empty storage: a Send button with the 18+ and Terms caption under it (${JSON.stringify(label)}, ${JSON.stringify(note)})`);
    check((await v.page.locator(".chat-caption a").getAttribute("href")) === "/terms" && (await v.page.locator(".chat-legal a").count()) >= 2, "radio chat: Terms is a link in the caption; Terms and Privacy links stand beside it");
    await v.page.fill(".chat-form input", "hello");
    await v.page.press(".chat-form input", "Enter");
    await v.page.waitForFunction(() => document.querySelector(".chat-caption")?.hidden === true, null, { timeout: 5000 }).catch(() => {});
    check(await v.page.evaluate(() => localStorage.getItem("noobify-live-consent") === "1" && document.querySelector(".chat-caption").hidden), "sending records the consent (the same flag) and the caption goes");
    await v.page.click('.stage-mode-btn[data-mode="lyrics"]');
    await v.page.waitForSelector(".lyr-line", { timeout: 8000 }).catch(() => {});
    check(v.lyricsAsked.length > 0 && v.lyricsAsked.every((u) => u.startsWith(stack.relay + "/api/lyrics")), `radio lyrics are asked of the relay (${v.lyricsAsked.length} asked, first ${v.lyricsAsked[0]?.slice(0, 40)})`);
    check((await v.page.locator(".lyr-line").count()) > 0, "radio lyrics show");
    await v.ctx.close();
  }

  // ---- Now Playing: wide windows open split (video left, lyrics rail right); a phone opens on the video ----
  for (const w of [1280, 375]) {
    const v = await visit(w, "/live/radio");
    await playStation(v.page);
    await wait(500);
    const r = await v.page.evaluate(() => {
      const f = document.querySelector(".stage-frame");
      const slot = f?.querySelector(".stage-player-slot")?.getBoundingClientRect();
      const lyr = f?.querySelector(".stage-lyrics-layer");
      const lr = lyr && getComputedStyle(lyr).display !== "none" ? lyr.getBoundingClientRect() : null;
      return { mode: f?.dataset.stageMode, slotW: Math.round(slot?.width || 0), slotRight: Math.round(slot?.right || 0), lyrLeft: lr ? Math.round(lr.left) : null, saved: localStorage.getItem("noobify-live-stage-mode") };
    });
    const fonts = await v.page.evaluate(() => {
      const mono = (e) => /mono|courier|consol/i.test(getComputedStyle(e).fontFamily);
      const bad = [...document.querySelectorAll("#live-shell button, #live-shell label, #live-shell select, #live-shell input")].filter((e) => e.offsetParent && mono(e)).map((e) => `${e.tagName.toLowerCase()}.${e.className}`);
      const nums = [...document.querySelectorAll(".t-num")].every((e) => getComputedStyle(e).fontVariantNumeric.includes("tabular-nums"));
      return { bad: bad.slice(0, 5), nums };
    });
    check(fonts.bad.length === 0 && fonts.nums, `${w}: every button and label is proportional sans; the times keep tabular figures (${JSON.stringify(fonts)})`);
    if (w >= 1100) {
      const deckInfo = await v.page.evaluate(() => {
        const q = (s) => document.querySelector(s)?.getBoundingClientRect();
        const deck = q(".deck"), bar = q("#live-bar"), sc = q(".progress-bar");
        return { deck: !!deck && deck.height > 10, pills: [...document.querySelectorAll(".dock-pill")].map((b) => b.textContent).join("|"), aboveScrub: !!deck && !!sc && deck.bottom <= sc.top + 2, inBar: !!deck && !!bar && deck.top >= bar.top && deck.bottom <= bar.bottom, hasSkip: !!document.querySelector(".deck .skip-btn") || document.querySelectorAll(".deck .react-quick button").length === 3 };
      });
      check(deckInfo.deck && deckInfo.aboveScrub && deckInfo.inBar && deckInfo.pills === "", `1280: the bar's deck sits over the scrubber inside the bar without duplicating side-panel tabs (${JSON.stringify(deckInfo)})`);
    }
    if (w >= 1100) {
      await v.page.click(".now-more");
      const left = await v.page.evaluate(() => ({ heart: !!document.querySelector(".bar-in .now .now-heart")?.offsetParent, more: !!document.querySelector(".bar-in .now .now-more")?.offsetParent, items: [...document.querySelectorAll('.menu[aria-label="More"] button')].filter((b) => b.offsetParent).map((b) => b.textContent.trim()) }));
      await v.page.keyboard.press("Escape");
      check(left.heart && left.more && left.items.includes("Leave room"), `1280: the bar's left zone has a heart and an overflow menu (${JSON.stringify(left)})`);
    }
    if (w >= 1100) check(r.mode === "lyrics" && r.slotW >= 340 && r.lyrLeft !== null && r.lyrLeft >= r.slotRight && r.saved === null, `1280: opens split, video ${r.slotW}px wide on the left, lyrics rail starts right of it, nothing saved as a choice (${JSON.stringify(r)})`);
    else check(r.mode === "video" && r.saved === null, `375: opens on the video, nothing saved (${JSON.stringify(r)})`);
    await v.ctx.close();
  }

  // ---- long words wrap ----
  await stack.mode({ longLyrics: true });
  for (const w of [375, 1280]) {
    const v = await visit(w, "/live/radio");
    await playStation(v.page);
    await v.page.click('.stage-mode-btn[data-mode="lyrics"]');
    await v.page.waitForSelector(".lyr-line", { timeout: 8000 });
    await wait(400);
    const r = await v.page.evaluate(() => {
      const box = document.querySelector(".lyr-scroll").getBoundingClientRect();
      const out = { lines: 0, wide: [], clipped: 0, tallest: 0, scrollsSideways: false };
      const sc = document.querySelector(".lyr-scroll");
      out.scrollsSideways = sc.scrollWidth > sc.clientWidth + 1;
      for (const l of document.querySelectorAll(".lyr-line")) {
        out.lines++;
        const b = l.getBoundingClientRect();
        if (l.scrollWidth > l.clientWidth + 1 || b.right > box.right + 1) out.wide.push(l.textContent.slice(0, 12));
        if (b.left < box.left - 1) out.clipped++;
        out.tallest = Math.max(out.tallest, b.height);
      }
      return out;
    });
    check(r.lines === 4 && r.wide.length === 0 && r.clipped === 0 && !r.scrollsSideways, `${w}px lyrics: a 120-letter word and a line of Japanese wrap inside the box (${JSON.stringify(r)})`);
    check(r.tallest > 40, `${w}px lyrics: the long lines really took more than one row (tallest ${Math.round(r.tallest)} px)`);
    await v.ctx.close();
  }
  await stack.mode({ longLyrics: false });

  // ---- Host a Party: the create form is a dialog (Escape and the backdrop close it, focus is kept inside and comes back) ----
  {
    const v = await visit(1280, "/live/rooms");
    await v.page.waitForSelector(".lobby-host", { timeout: 10000 });
    const visibleBefore = await v.page.locator("#create-room-title").isVisible();
    await v.page.click(".lobby-host");
    await v.page.locator("#create-room-title").waitFor({ state: "visible", timeout: 5000 });
    const inside = await v.page.evaluate(() => !!document.activeElement?.closest("dialog.create-dialog[open]"));
    for (let i = 0; i < 12; i++) await v.page.keyboard.press("Tab");
    const trapped = await v.page.evaluate(() => { const a = document.activeElement; return !a || a === document.body || !!a.closest("dialog.create-dialog[open]"); }); // never a control of the page behind it
    const fields = await v.page.evaluate(() => ({ title: !!document.querySelector("#create-room-title"), vibe: !!document.querySelector("#create-room-vibe"), name: !!document.querySelector("#room-user-name"), listed: !!document.querySelector(".create-dialog .field-check input"), submit: !!document.querySelector('.create-dialog button[type="submit"]') }));
    await v.page.keyboard.press("Escape");
    await v.page.locator("#create-room-title").waitFor({ state: "hidden", timeout: 5000 });
    const back = await v.page.evaluate(() => document.activeElement?.classList.contains("lobby-host"));
    await v.page.click(".lobby-host");
    await v.page.mouse.click(4, 4); // the backdrop
    await v.page.locator("#create-room-title").waitFor({ state: "hidden", timeout: 5000 });
    check(!visibleBefore && inside && trapped && back && Object.values(fields).every(Boolean), `Host a Party: closed until asked, focus goes in and stays in, Escape and the backdrop close it, focus returns to the button, same fields (${JSON.stringify({ visibleBefore, inside, trapped, back, fields })})`);
    await v.ctx.close();
  }

  // ---- the rooms lobby cards ----
  await stack.mode({ rooms: true });
  {
    const v = await visit(1280, "/live/rooms");
    await v.page.waitForSelector(".lobby-card", { timeout: 10000 });
    const info = await v.page.evaluate(() => {
      const card = [...document.querySelectorAll(".lobby-card")].find((c) => /Always Packed/.test(c.textContent));
      const radios = [...document.querySelectorAll(".lobby-card.rail-radio")];
      return {
        avatars: card ? [...card.querySelectorAll(".lc-avatars i:not(.lc-more)")].map((i) => i.textContent).join("") : null,
        more: card?.querySelector(".lc-avatars .lc-more")?.textContent || null,
        queued: !!card && /3 queued/.test(card.textContent),
        aux: !!card && /Anyone can add songs/.test(card.textContent),
        radios: radios.length,
        railW: card ? Math.round(card.querySelector(".lc-rail").getBoundingClientRect().width) : 0,
        banner: !!card?.querySelector(".lc-banner img"),
        kinds: [...document.querySelectorAll(".lobby-kinds button")].map((b) => b.textContent.trim()).join("|"),
      };
    });
    check(info.avatars === "MJKAL" && info.more === "+45" && info.queued && info.aux, `lobby card shows initials, +45 overflow, queue count and plain wording (${JSON.stringify(info)})`);
    check(info.railW === 4 && info.banner && info.radios >= 1 && /All.*Community.*24/.test(info.kinds), "lobby: 4px status rail, blurred cover banner, House Radios blended in, All/Community/24-7 switch");
    await v.ctx.close();
  }
  await stack.mode({ rooms: false });

  // ---- a closed country ----
  await stack.mode({ region: true });
  const calm = async (label, page) => {
    const body = await page.evaluate(() => ({ text: document.body.innerText, alerts: document.querySelectorAll('[role="alert"]').length, radioLink: [...document.querySelectorAll("a")].some((a) => /\/live\/radio/.test(a.getAttribute("href") || "") && a.closest(".region-closed, .status-box")) }));
    check(body.text.includes(REGION) && body.alerts === 0 && !/Can't reach|offline/i.test(body.text) && !body.radioLink, `451 on ${label}: one calm line, no alert, no offline notice, no radio link inside it`);
  };
  {
    const v = await visit(1280, "/live/");
    await v.page.waitForFunction((t) => document.body.innerText.includes(t), REGION, { timeout: 8000 }).catch(() => {});
    await calm("/live/", v.page);
    await v.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await v.page.waitForSelector(".region-closed", { timeout: 8000 });
    await calm("/live/rooms", v.page);
    await v.page.goto(`${stack.site}/live/duet`, { waitUntil: "domcontentloaded" });
    await v.page.waitForSelector(".start-btn");
    await v.page.click(".start-btn");
    await v.page.waitForSelector(".region-closed", { timeout: 8000 });
    await calm("/live/duet", v.page);
    await v.page.goto(`${stack.site}/live/radio`, { waitUntil: "domcontentloaded" });
    await v.page.waitForSelector(".station-card", { timeout: 8000 });
    await v.page.locator(".station-card").first().locator("button").click();
    await v.page.waitForFunction((t) => document.body.innerText.includes(t), REGION, { timeout: 8000 }).catch(() => {});
    await calm("/live/radio (a station's join)", v.page);
    await v.ctx.close();
  }
  // ... and when it begins while someone waits for a match (the status poll answers 451)
  await stack.mode({ region: false });
  {
    const v = await visit(1280, "/live/duet");
    await v.page.waitForSelector(".start-btn");
    await v.page.click(".start-btn");
    await v.page.waitForSelector(".wait-card", { timeout: 8000 });
    await stack.mode({ region: true });
    await v.page.waitForSelector(".region-closed", { timeout: 10000 }).catch(() => {});
    await calm("/live/duet (closed while waiting)", v.page);
    await v.ctx.close();
  }
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`\nlive pages: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
