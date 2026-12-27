// Layout of the live pages in every state at five widths: the boxes of every visible control and text are
// collected and checked for overlap, cut-off, sideways scroll, console errors, and (on phones) touch size.
// Needs a browser: PLAYWRIGHT (module path), CHROMIUM (binary). Run with LAYOUT_WIDTHS=375,1280 to narrow.
import { createRequire } from "node:module";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";
import path from "node:path";

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const SHOTS = process.env.SHOTS_DIR || "";
const WIDTHS = (process.env.LAYOUT_WIDTHS || "375,768,1024,1280,1920").split(",").map(Number);
const HEIGHT = (w) => (w < 600 ? 800 : w < 1100 ? 900 : 800);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) passed++;
  else failed++;
  (ok ? console.log : console.error)(ok ? "ok  " : "FAIL", what);
};

// Runs in the page: boxes of everything the visitor can see and touch.
function collect(phone) {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const issues = [];
  const items = [];
  const label = (e) => `${e.tagName.toLowerCase()}${e.className && typeof e.className === "string" ? "." + e.className.trim().split(/\s+/).slice(0, 2).join(".") : ""}${e.dataset?.tab ? `[${e.dataset.tab}]` : ""} "${(e.innerText || e.getAttribute("aria-label") || "").trim().replace(/\s+/g, " ").slice(0, 24)}"`;
  const clipRect = (e, r) => {
    let box = { l: r.left, t: r.top, r: r.right, b: r.bottom };
    for (let p = e.parentElement; p && p !== document.body; p = p.parentElement) {
      const cs = getComputedStyle(p);
      if (/(auto|scroll|hidden|clip)/.test(cs.overflowX + cs.overflowY)) {
        const pr = p.getBoundingClientRect();
        box = { l: Math.max(box.l, pr.left), t: Math.max(box.t, pr.top), r: Math.min(box.r, pr.right), b: Math.min(box.b, pr.bottom) };
      }
    }
    return box;
  };
  const closedDetails = (e) => {
    for (let p = e.parentElement; p; p = p.parentElement) if (p.tagName === "DETAILS" && !p.open && !(e.tagName === "SUMMARY" && e.parentElement === p) && ![...p.children].some((c) => c.tagName === "SUMMARY" && c.contains(e))) return true;
    return false;
  };
  const visible = (e, cs) => !closedDetails(e) && cs.visibility !== "hidden" && cs.display !== "none" && Number(cs.opacity) > 0.05 && !e.closest("[hidden], .sr, .aux-banner, [aria-hidden='true'], .eq, .backdrop, canvas, iframe, .floater, .player-stage");
  const ellipsed = (e) => {
    for (let p = e; p && p !== document.body; p = p.parentElement) if (getComputedStyle(p).textOverflow === "ellipsis") return true;
    return false;
  };
  const sheetOpen = document.body.classList.contains("sheet-open");
  const all = document.querySelectorAll("body *");
  for (const e of all) {
    const cs = getComputedStyle(e);
    if (!visible(e, cs)) continue;
    const r = e.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) continue;
    const lines = cs.display === "inline" ? [...e.getClientRects()] : [r];
    const control = e.matches("button, a[href], input:not([type=hidden]), select, textarea, [role=tab], summary");
    const hasText = [...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim());
    if (!control && !hasText) continue;
    const c = clipRect(e, r);
    if (c.r - c.l < 1 || c.b - c.t < 1) continue; // scrolled out of its box: not on screen
    if (sheetOpen && !e.closest(".side")) {
      const hit = document.elementFromPoint(Math.min(vw - 1, Math.max(0, (c.l + c.r) / 2)), Math.min(vh - 1, Math.max(0, (c.t + c.b) / 2)));
      if (hit && hit.closest(".side")) continue; // covered by the open chat sheet, as a sheet should
    }
    items.push({ e, r, lines, inline: cs.display === "inline", c, control, name: label(e), scrollsX: !!e.closest(".chip-scroll, .omni-list, .tabs, [role=tablist], .player-fallback, pre") });
    if (control) {
      // a control cut by an ancestor that clips without scrolling is cut
      for (let p = e.parentElement; p && p !== document.body; p = p.parentElement) {
        const pcs = getComputedStyle(p);
        if (/(auto|scroll)/.test(pcs.overflowX + pcs.overflowY)) break; // reachable by scrolling
        if (!/(hidden|clip)/.test(pcs.overflowX + pcs.overflowY)) continue;
        const pr = p.getBoundingClientRect();
        if (r.bottom > pr.bottom + 2 || r.top < pr.top - 2 || r.right > pr.right + 2 || r.left < pr.left - 2) {
          if (!e.closest(".tabs, .more-list")) issues.push(`cut: ${label(e)} is cut by ${p.tagName.toLowerCase()}.${String(p.className).split(" ")[0]}`);
          break;
        }
      }
    }
    const hScroll = (() => { for (let p = e.parentElement; p && p !== document.body; p = p.parentElement) if (/(auto|scroll)/.test(getComputedStyle(p).overflowX)) return true; return false; })();
    if (control && !hScroll && (r.right > vw + 1 || r.left < -1)) issues.push(`cut: ${label(e)} spans ${Math.round(r.left)}..${Math.round(r.right)} of ${vw}`);
    if (!control && (r.right > vw + 1 || r.left < -1) && !e.closest(".chip-scroll") && !ellipsed(e)) issues.push(`cut: text ${label(e)} spans ${Math.round(r.left)}..${Math.round(r.right)} of ${vw}`);
    if (e.scrollWidth > e.clientWidth + 1 && /(hidden|clip)/.test(cs.overflowX) && cs.textOverflow !== "ellipsis" && hasText && !control) issues.push(`cut: text ${label(e)} is clipped without an ellipsis`);
    if (phone && control && !e.closest(".skip, .grab, .legal-links, .start-legal, .chat-legal, .link-row, p, .sheet-close") && !e.matches("input[type=range], input[type=checkbox]")) {
      if (Math.min(r.width, r.height) < 40 - 0.5) issues.push(`touch: ${label(e)} is ${Math.round(r.width)}x${Math.round(r.height)}`);
    }
  }
  if (document.scrollingElement.scrollWidth > vw + 1) issues.push(`sideways scroll: page is ${document.scrollingElement.scrollWidth} wide in ${vw}`);
  for (let i = 0; i < items.length; i++) {
    for (let j = i + 1; j < items.length; j++) {
      const a = items[i];
      const b = items[j];
      if (a.e.contains(b.e) || b.e.contains(a.e)) continue;
      if ((a.e.classList.contains("omni-clear") && b.e.classList.contains("omni-input")) || (b.e.classList.contains("omni-clear") && a.e.classList.contains("omni-input"))) continue; // the clear button sits inside its own box
      if (a.inline && b.inline && a.e.parentElement === b.e.parentElement) continue; // lines of one wrapped heading
      for (const ra of a.lines) {
        for (const rb of b.lines) {
          const w = Math.min(a.c.r, b.c.r, ra.right, rb.right) - Math.max(a.c.l, b.c.l, ra.left, rb.left);
          const h = Math.min(a.c.b, b.c.b, ra.bottom, rb.bottom) - Math.max(a.c.t, b.c.t, ra.top, rb.top);
          if (w > 2 && h > 2) issues.push(`overlap: ${a.name} and ${b.name} (${Math.round(w)}x${Math.round(h)})`);
        }
      }
    }
  }
  // the Meet a Stranger button: nothing, fixed or floating or otherwise, lies over it or cuts a word of it
  const sb = document.querySelector(".start-btn");
  if (sb && sb.getClientRects().length) {
    sb.scrollIntoView({ block: "center" });
    const b = sb.getBoundingClientRect();
    const over = new Set();
    for (const fx of [0.04, 0.25, 0.5, 0.75, 0.96]) {
      for (const fy of [0.12, 0.5, 0.88]) {
        for (const e of document.elementsFromPoint(b.left + b.width * fx, b.top + b.height * fy)) {
          if (sb.contains(e) || e.contains(sb)) break;
          over.add(`${e.tagName.toLowerCase()}.${String(e.className).split(" ")[0]}`);
        }
      }
    }
    for (const e of document.querySelectorAll("body *")) {
      const cs = getComputedStyle(e);
      if (!/^(fixed|sticky)$/.test(cs.position) || sb.contains(e) || e.contains(sb) || cs.visibility === "hidden" || cs.pointerEvents === "none") continue;
      const r = e.getBoundingClientRect();
      if (r.width && r.height && Math.min(r.right, b.right) - Math.max(r.left, b.left) > 1 && Math.min(r.bottom, b.bottom) - Math.max(r.top, b.top) > 1) over.add(`${e.tagName.toLowerCase()}.${String(e.className).split(" ")[0]}(${cs.position})`);
    }
    if (over.size) issues.push(`start button is overlapped by ${[...over].join(", ")}`);
    if (sb.scrollWidth > sb.clientWidth + 1 || sb.scrollHeight > sb.clientHeight + 1) issues.push("start button's own words are cut");
    if (sb.textContent.trim() !== "Meet a Stranger") issues.push(`start button says ${JSON.stringify(sb.textContent.trim())}`);
  }
  return [...new Set(issues)].slice(0, 12);
}

const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const errors = [];
let stack;
async function visitor(w, name, url) {
  const ctx = await browser.newContext({ viewport: { width: w, height: HEIGHT(w) }, hasTouch: w < 600, isMobile: w < 600, deviceScaleFactor: 1 });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${name}: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error" && !/Failed to load resource|ERR_FAILED|net::/.test(m.text())) errors.push(`${name}: ${m.text()}`);
  });
  await page.goto(`${stack.site}${url}`, { waitUntil: "domcontentloaded" });
  return { ctx, page, name };
}
const sep = (u, second) => (second ? `${u}${u.includes("?") ? "&" : "?"}relay=${encodeURIComponent(stack.second)}` : u);

try {
  for (const w of WIDTHS) {
    const phone = w < 600;
    stack = await startStack();
    await stack.mode({ rooms: true });
    const states = [];
    const measure = async (v, state) => {
      await v.page.waitForTimeout(350);
      const found = await v.page.evaluate(collect, phone);
      check(found.length === 0, `${w}px ${state}${found.length ? ": " + found.join(" | ") : ""}`);
      if (SHOTS) await v.page.screenshot({ path: path.join(SHOTS, `${w}-${state.replace(/\W+/g, "-")}.png`) });
      states.push(state);
    };
    const tryClick = async (v, sel) => {
      const l = v.page.locator(sel).first();
      if (await l.isVisible().catch(() => false)) await l.click();
    };

    // pages without a partner
    let v = await visitor(w, "hub", "/live/");
    await v.page.waitForSelector(".entry");
    await measure(v, "hub");
    await v.page.goto(`${stack.site}/live/radio`, { waitUntil: "domcontentloaded" });
    await v.page.waitForSelector(".station-card", { timeout: 8000 });
    await measure(v, "radio stations");
    await v.page.locator(".station-card").first().locator("button").click();
    await v.page.waitForSelector(".now-track", { timeout: 10000 });
    await measure(v, "radio playing");
    await v.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await v.page.waitForSelector(".room-cards .rc-name", { timeout: 8000 });
    await measure(v, "rooms list");
    await v.page.click(".lobby-host");
    await v.page.fill("#create-room-title", "A Room With A Rather Long Name To Test Wrapping");
    await v.page.click("button[type=submit].btn");
    await v.page.waitForSelector(".top-title", { state: "attached", timeout: 10000 });
    await measure(v, "room empty");
    await tryClick(v, ".phone-btn");
    await v.page.waitForSelector(".chat-form", { state: "visible", timeout: 10000 });
    await v.page.fill(".chat-form input", "hello room");
    await v.page.press(".chat-form input", "Enter");
    await measure(v, "room chat");
    await v.ctx.close();

    // strangers
    const A = await visitor(w, "a", "/live/duet");
    const B = await visitor(w, "b", sep("/live/duet", true));
    await A.page.waitForSelector(".start-btn");
    await B.page.waitForSelector(".start-btn");
    await measure(A, "start first visit");
    await A.page.click(".start-btn");
    await measure(A, "searching");
    await wait(300);
    await B.page.click(".start-btn");
    await A.page.waitForSelector(".chat-panel", { state: "visible", timeout: 15000 });
    await B.page.waitForSelector(".chat-panel", { state: "visible", timeout: 15000 });
    await measure(A, "matched");
    await B.page.fill(".chat-form input", "a rather long message that has to wrap onto more than one line in the narrow chat column without overflow");
    await B.page.press(".chat-form input", "Enter");
    await A.page.fill(".chat-form input", "typing...");
    await measure(B, "chat typing seen");
    await A.page.fill(".chat-form input", "");
    await tryClick(A, 'button[role="tab"][data-tab="queue"]');
    await A.page.waitForSelector(".omni-input", { state: "visible" });
    await A.page.fill(".omni-input", "night");
    await A.page.waitForSelector(".omni-row");
    await measure(A, "search results");
    await A.page.fill(".omni-input", "zzzzqqqq");
    await wait(1200);
    await measure(A, "search nothing found");
    await A.page.fill(".omni-input", "");
    await A.page.fill(".omni-input", "night");
    await A.page.waitForSelector(".omni-row");
    await A.page.press(".omni-input", "ArrowDown");
    await A.page.press(".omni-input", "Enter");
    await A.page.waitForFunction(() => window.__noobifyPlayerState?.positionSec > 0.3, null, { timeout: 15000 });
    await wait(1000); // on a phone the sheet closes by itself once a song is added
    await measure(A, "playing video");
    await A.page.click('.stage-mode-btn[data-mode="visualizer"]');
    await measure(A, "playing visualizer");
    await A.page.click('.stage-mode-btn[data-mode="lyrics"]');
    await A.page.waitForSelector(".lyr-line", { timeout: 8000 }).catch(() => {});
    await measure(A, "playing lyrics");
    await A.page.click('.stage-mode-btn[data-mode="video"]');
    await A.page.click(".next-btn");
    await B.page.waitForSelector(".left-card", { timeout: 8000 });
    await measure(B, "other left");
    await A.ctx.close();
    await B.ctx.close();

    // closed region
    await stack.mode({ region: true });
    v = await visitor(w, "r", "/live/duet");
    await v.page.waitForSelector(".start-btn");
    await v.page.click(".start-btn");
    await v.page.waitForSelector(".region-closed");
    await measure(v, "region closed");
    await v.ctx.close();
    await stack.stop();
  }
  check(errors.length === 0, `no console or page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack?.stop();
}
console.log(`\nlive layout: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
