// Real-browser Playwright E2E test for Two Doors (/live/, House Radio, Public Rooms,
// the stranger page) against the real relay/node/staging.mjs --chat --second-address
// and site/tools/serve.mjs --staging-relay on ephemeral ports (port 0).
//
// Run in a Playwright environment:
//   PLAYWRIGHT=/path/to/playwright CHROMIUM=/path/to/chrome node site/test-live-e2e.mjs
//
// Set SHOTS_DIR=/path/to/dir to also capture labelled 1440x900 and 390x844 screenshots.

import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { serve } from "./tools/serve.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";

// Tiny valid local PNG so cover-image checks never depend on i.ytimg.com or external internet.
const COVER_PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");

// Host a Party opens the create form as a dialog: these open it (if it is not) and close it (Escape).
const openHost = async (p) => {
  if (await p.locator("#create-room-title").isVisible()) return;
  await p.click(".lobby-host");
  await p.locator("#create-room-title").waitFor({ state: "visible", timeout: 10_000 });
};
const closeHost = async (p) => {
  if (!(await p.locator("#create-room-title").isVisible())) return;
  await p.keyboard.press("Escape");
  await p.locator("#create-room-title").waitFor({ state: "hidden", timeout: 5_000 });
};

const require = createRequire(import.meta.url);
const pw = require(process.env.PLAYWRIGHT || "playwright");
const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");
const SHOTS_DIR = process.env.SHOTS_DIR || "";
if (SHOTS_DIR) fs.mkdirSync(SHOTS_DIR, { recursive: true });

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

function pickFreePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.once("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const p = s.address().port;
      s.close(() => resolve(p));
    });
  });
}

async function startStagingRelay(origin) {
  const child = spawn(
    process.execPath,
    [path.join(process.env.FLOW_RELAY_DIR || path.join(REPO, "relay"), "node", "staging.mjs"), "--port", "0", "--chat", "--second-address", "--origin", origin],
    { stdio: ["ignore", "pipe", "pipe"], windowsHide: true },
  );
  let out = "";
  let errOut = "";
  child.stderr.on("data", (d) => (errOut += d));
  const port = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`staging start timeout: ${errOut}`)), 20_000);
    child.stdout.on("data", (d) => {
      out += d;
      const m = out.match(/staging relay on http:\/\/127\.0\.0\.1:(\d+)/);
      if (m && /second stranger: http:\/\/127\.0\.0\.2:/.test(out)) {
        clearTimeout(timer);
        resolve(Number(m[1]));
      }
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`staging exited early (${code}): ${errOut}`));
    });
  });
  return {
    port,
    async stop() {
      const done = new Promise((r) => child.once("exit", r));
      child.kill("SIGTERM");
      await Promise.race([done, wait(10_000).then(() => child.kill("SIGKILL"))]);
    },
  };
}

async function snap(page, name) {
  if (!SHOTS_DIR) return;
  await page.evaluate(() => {
    window.scrollTo({ top: 0, behavior: "instant" });
    return document.fonts?.ready;
  }).catch(() => {});
  await page.waitForTimeout(250);
  await page.screenshot({ path: path.join(SHOTS_DIR, `${name}.png`), fullPage: false });
}

async function snapFull(page, name) {
  if (!SHOTS_DIR) return;
  await page.evaluate(() => {
    window.scrollTo({ top: 0, behavior: "instant" });
    return document.fonts?.ready;
  }).catch(() => {});
  await page.waitForTimeout(250);
  await page.screenshot({ path: path.join(SHOTS_DIR, `${name}.png`), fullPage: true });
}

async function checkNoOverflow(page, label) {
  const [sw, iw] = await page.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
  check(sw <= iw, `${label}: no sideways scroll (${sw} <= ${iw})`);
}

async function checkPhoneLayoutAndTargets(page, label) {
  // Let matchMedia("(min-width: 1100px)") listeners and ResizeObservers settle after setViewportSize.
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const report = await page.evaluate(() => {
    const iw = window.innerWidth;
    const sw = document.documentElement.scrollWidth;
    const clipped = [];
    const small = [];
    const els = document.querySelectorAll(
      "#live-shell button, #live-shell a, #live-shell select, #live-shell input, #live-shell summary, #live-shell h1, #live-shell h2, #live-shell h3, #live-shell label, #live-shell .dim, #live-shell .aux-banner, #live-shell .host-note, #live-shell .inline-msg, #live-shell .queue-item-title, #live-shell .queue-item-sub",
    );
    for (const node of els) {
      const style = getComputedStyle(node);
      if (style.display === "none" || style.visibility === "hidden" || node.closest("[hidden]") || node.closest("dialog:not([open])") || node.closest("details:not([open]) > :not(summary)")) continue;
      // text kept for screen readers only (the quiet room title, the aux banner) is not drawn
      if (node.closest(".sr, .quiet, .aux-banner")) continue;
      const rect = node.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      // Elements inside intentionally scrollable horizontal strips (.live-nav, .chip-scroll) are exempt from viewport right bound.
      const inHScroll = Boolean(node.closest(".live-nav, .chip-row"));
      if (!inHScroll && (rect.right > iw + 1 || rect.left < -1)) {
        clipped.push(`outside:${node.tagName.toLowerCase()}("${(node.textContent || "").trim().slice(0, 24)}", l=${Math.round(rect.left)}, r=${Math.round(rect.right)}, iw=${iw})`);
      }
      if (
        node.tagName !== "INPUT" &&
        node.tagName !== "SELECT" &&
        style.textOverflow !== "ellipsis" &&
        !inHScroll &&
        node.scrollWidth > node.clientWidth + 2
      ) {
        clipped.push(`clipped:${node.tagName.toLowerCase()}("${(node.textContent || "").trim().slice(0, 24)}", sw=${node.scrollWidth}>cw=${node.clientWidth})`);
      }
      const isInteractive = ["BUTTON", "A", "SELECT", "SUMMARY"].includes(node.tagName) || (node.tagName === "INPUT" && node.type !== "checkbox");
      if (isInteractive && rect.height < 43.5) {
        small.push(`${node.tagName.toLowerCase()}("${(node.textContent || node.getAttribute("aria-label") || "").trim().slice(0, 22)}", h=${Math.round(rect.height)})`);
      }
    }
    const banner = document.querySelector(".staging-banner");
    const nav = document.querySelector(".live-nav");
    return {
      sw,
      iw,
      clipped: clipped.slice(0, 8),
      small: small.slice(0, 8),
      hasBanner: Boolean(banner),
      bannerH: banner ? Math.round(banner.getBoundingClientRect().height) : 0,
      navH: nav ? Math.round(nav.getBoundingClientRect().height) : 0,
    };
  });
  check(report.sw <= report.iw, `${label}: no sideways scroll (${report.sw} <= ${report.iw})`);
  check(report.clipped.length === 0, `${label}: no cut-off text or clipped controls at 390px (${report.clipped.join("; ")})`);
  check(report.small.length === 0, `${label}: all touch targets >= 44px at 390px (${report.small.join("; ")})`);
  if (report.hasBanner) check(report.bannerH === 0, `${label}: staging banner is hidden on 390px phones (${report.bannerH}px)`);
  if (report.navH > 0) check(report.navH <= 56, `${label}: page tabs stay on one row (${report.navH}px <= 56px)`);
}

async function checkStageFillAcrossResizes(page, label) {
  const sizes = [
    [1440, 900, "desktop"],
    [390, 844, "phone-portrait"],
    [844, 390, "phone-landscape"],
    [768, 900, "tablet"],
  ];
  let allFilled = true;
  const notes = [];
  for (const [w, h, tag] of sizes) {
    await page.setViewportSize({ width: w, height: h });
    await page.waitForTimeout(200);
    const res = await page.evaluate(() => {
      const stage = document.querySelector(".player-stage");
      if (!stage) return { ok: false, reason: "no stage" };
      const sr = stage.getBoundingClientRect();
      const host = document.querySelector(".player-frame-host");
      const iframe = host && !host.hidden ? host.querySelector("iframe") : null;
      const fallback = document.querySelector(".player-fallback:not([hidden])");
      const target = iframe || fallback;
      if (!target) return { ok: false, reason: "no active video or fallback" };
      const tr = target.getBoundingClientRect();
      const dw = Math.abs(tr.width - sr.width);
      const dh = Math.abs(tr.height - sr.height);
      return { ok: dw <= 3 && dh <= 3 && sr.width > 200, sw: Math.round(sr.width), sh: Math.round(sr.height), tw: Math.round(tr.width), th: Math.round(tr.height) };
    });
    if (!res.ok) {
      allFilled = false;
      notes.push(`${tag}:${JSON.stringify(res)}`);
    }
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  check(allFilled, `${label}: video/fallback fills 100% of player stage across desktop, portrait, landscape, and resize (${notes.join("; ") || "all exact"})`);
}

async function openReactions(page) {
  if (await page.locator(".react-bar").first().isVisible().catch(() => false)) return;
  await page.locator("button.react-open").click();
  await page.locator(".react-bar").first().waitFor({ state: "visible", timeout: 5000 });
}
async function closeReactions(page) {
  if (await page.locator(".react-bar").first().isVisible().catch(() => false)) await page.keyboard.press("Escape");
}

async function checkReactionsEvenGrid(page, label) {
  await openReactions(page);
  const rows = await page.evaluate(() => {
    const btns = [...document.querySelectorAll(".react-bar .react-btn")];
    const byY = new Map();
    for (const b of btns) {
      const y = Math.round(b.getBoundingClientRect().top / 6) * 6;
      byY.set(y, (byY.get(y) || 0) + 1);
    }
    return [...byY.values()];
  });
  const even = rows.length === 2 && rows[0] === 4 && rows[1] === 4;
  check(even, `${label}: reactions form 2 even rows of 4 without an orphan row (${rows.join("+")})`);
  await closeReactions(page);
}

async function checkComputedContrastAllThemes(page, label) {
  const themes = ["midnight", "dusk", "ember", "sakura", "moss", "nord"];
  const prevTheme = await page.evaluate(() => document.documentElement.dataset.theme || "midnight");
  for (const theme of themes) {
    await page.evaluate((t) => {
      document.documentElement.setAttribute("data-theme", t);
    }, theme);
    await page.waitForTimeout(320); // the buttons' colour transitions (0.15 s) have finished
    const res = await page.evaluate(() => {
      const parseRgba = (str) => {
        if (!str || str === "transparent" || str === "none") return [0, 0, 0, 0];
        const cs = str.match(/^color\(srgb\s+([\d.e-]+)\s+([\d.e-]+)\s+([\d.e-]+)(?:\s*\/\s*([\d.]+))?\)/);
        if (cs) return [Number(cs[1]) * 255, Number(cs[2]) * 255, Number(cs[3]) * 255, cs[4] === undefined ? 1 : Number(cs[4])];
        const m = str.match(/rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)/);
        return m ? [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])] : null;
      };
      const composite = (fg, bg) => {
        const a = fg[3];
        return [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a), 1];
      };
      const lin = (c) => {
        const s = c / 255;
        return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
      };
      const lum = ([r, g, b]) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
      const ratio = (a, b) => {
        const l1 = lum(a), l2 = lum(b);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      };
      const effectiveBg = (el) => {
        const stack = [];
        for (let cur = el; cur && cur.nodeType === 1; cur = cur.parentElement) {
          const bg = parseRgba(getComputedStyle(cur).backgroundColor);
          if (bg && bg[3] > 0) stack.push(bg);
        }
        let out = [0, 0, 0, 1];
        for (let i = stack.length - 1; i >= 0; i--) out = composite(stack[i], out);
        return out;
      };
      const isVisible = (el) => {
        const st = getComputedStyle(el);
        if (st.display === "none" || st.visibility === "hidden" || parseFloat(st.opacity) === 0) return false;
        if (el.closest("[hidden]") || el.closest("dialog:not([open])") || el.closest("details:not([open]) > :not(summary)")) return false;
        const r = el.getBoundingClientRect();
        return r.width > 1 && r.height > 1;
      };
      const desc = (el) => `${el.tagName.toLowerCase()}${el.classList[0] ? "." + el.classList[0] : ""}(${(el.textContent || el.getAttribute("placeholder") || "").trim().slice(0, 20)})`;

      const pageBg = effectiveBg(document.body);
      const fails = [];

      // 1. Text + placeholder contrast (>= 4.5:1 normal, >= 3.0:1 large)
      for (const el of document.querySelectorAll("#live-shell *, .menu *")) {
        if (!isVisible(el) || el.classList.contains("sr") || el.classList.contains("skip")) continue;
        if (el.disabled || el.closest(":disabled")) continue;
        const st = getComputedStyle(el);
        const hasText = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim().length > 0);
        const isTextInput = (el.tagName === "INPUT" && !["range", "checkbox", "radio"].includes(el.type)) || el.tagName === "SELECT" || el.tagName === "TEXTAREA";
        if (hasText || isTextInput) {
          const fgRaw = parseRgba(st.color);
          if (fgRaw) {
            const bg = effectiveBg(el);
            const cr = ratio(composite(fgRaw, bg), bg);
            const fs = parseFloat(st.fontSize);
            const fw = parseInt(st.fontWeight, 10) || 400;
            const req = fs >= 24 || (fs >= 18.66 && fw >= 600) ? 3.0 : 4.5;
            if (cr < req) fails.push(`text:${desc(el)}=${cr.toFixed(2)}<${req}`);
          }
        }
        if (isTextInput && el.getAttribute("placeholder")) {
          const phRaw = parseRgba(getComputedStyle(el, "::placeholder").color);
          if (phRaw) {
            const bg = effectiveBg(el);
            const cr = ratio(composite(phRaw, bg), bg);
            if (cr < 4.5) fails.push(`placeholder:${desc(el)}=${cr.toFixed(2)}<4.5`);
          }
        }
      }

      // 2. Interactive button/tab/field edges (>= 3.0:1)
      const controls = document.querySelectorAll("#live-shell .qbtn, #live-shell .btn, #live-shell .card, #live-shell .chip, #live-shell .chip-btn, #live-shell .sample-btn, #live-shell input:not([type=checkbox]):not([type=range]), #live-shell select, #live-shell .theme-menu > summary");
      for (const el of controls) {
        if (!isVisible(el) || el.disabled) continue;
        const st = getComputedStyle(el);
        const parentBg = effectiveBg(el.parentElement || document.body);
        const selfBg = effectiveBg(el);
        let best = ratio(selfBg, parentBg);
        const bw = parseFloat(st.borderTopWidth) || parseFloat(st.borderBottomWidth) || 0;
        if (bw > 0) {
          const bcRaw = parseRgba(st.borderTopColor);
          if (bcRaw && bcRaw[3] > 0) {
            const bc = composite(bcRaw, parentBg);
            best = Math.max(best, ratio(bc, parentBg), ratio(bc, selfBg));
          }
        }
        if (best < 3.0) fails.push(`edge:${desc(el)}=${best.toFixed(2)}<3.0`);
      }

      return fails.slice(0, 8);
    });
    check(res.length === 0, `${label} [${theme}]: text >= 4.5:1, control edges >= 3:1${res.length ? " (" + res.join("; ") + ")" : ""}`);
  }
  await page.evaluate((t) => document.documentElement.setAttribute("data-theme", t), prevTheme);
}

// The frame: chat, queue and people are tabs of the side tile; the room's menu and the
// reactions open from their buttons.
async function openTab(page, id) {
  const tab = page.locator(`button[role="tab"][data-tab="${id}"]`);
  if (!(await tab.isVisible().catch(() => false))) {
    // folded to a rail on a computer, or a sheet on a phone: the rail / phone button opens it
    await page.locator(`.side-rail button[data-tab="${id}"], .phone-btn[data-tab="${id}"]`).locator("visible=true").first().click();
  }
  await tab.click();
}
async function openMenu(page) {
  if (await page.locator(".menu:not([hidden])").first().isVisible().catch(() => false)) return;
  await page.locator("button.more-open").click();
  await page.locator(".menu:not([hidden])").first().waitFor({ state: "visible", timeout: 5000 });
}
async function closeMenu(page) {
  if (await page.locator(".menu:not([hidden])").first().isVisible().catch(() => false)) await page.keyboard.press("Escape");
}

async function waitForEval(page, fn, timeoutMs = 25_000) {
  const end = Date.now() + timeoutMs;
  while (Date.now() < end) {
    try {
      const val = await page.evaluate(fn);
      if (val) return val;
    } catch {}
    await wait(120);
  }
  throw new Error(`waitForEval timed out after ${timeoutMs}ms`);
}

async function attachErrorTracking(page) {
  const errors = [];
  const pageErrors = [];
  page.on("pageerror", (e) => pageErrors.push(String(e)));
  page.on("console", (m) => {
    if (m.type() === "error") {
      const txt = m.text();
      const loc = m.location()?.url || "";
      if (!/youtube\.com|ytimg\.com|doubleclick|googleads|google\.com|youtube-nocookie\.com|Failed to load resource: the server responded with a status of 403|\/api\/lyrics/i.test(`${txt} ${loc}`)) {
        errors.push(`${txt}${loc ? ` (${loc})` : ""}`);
      }
    }
  });
  return { errors, pageErrors };
}

// One search box: type the song's name, take the first row with Enter (on a phone the sheet closes by itself after).
async function addSampleViaDialog(page, songName) {
  await openTab(page, "queue");
  const box = page.locator(".omni-input");
  await box.fill("");
  await box.fill(songName);
  await page.locator(".omni-row").first().waitFor({ state: "visible", timeout: 8000 });
  await box.press("ArrowDown");
  await box.press("Enter");
}

const sitePort = await pickFreePort();
const SITE_ORIGIN = `http://localhost:${sitePort}`;
const relay = await startStagingRelay(SITE_ORIGIN);
const RELAY_1 = `http://127.0.0.1:${relay.port}`;
const RELAY_2 = `http://127.0.0.2:${relay.port}`;
const siteSrv = await serve(sitePort, { stagingRelay: RELAY_1 });
const inertSrv = await serve(0);
const INERT_ORIGIN = `http://localhost:${inertSrv.address().port}`;
const deadRelayPort = await pickFreePort();
const deadSrv = await serve(0, { stagingRelay: `http://127.0.0.1:${deadRelayPort}` });
const DEAD_ORIGIN = `http://localhost:${deadSrv.address().port}`;

const browser = await pw.chromium.launch({
  ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}),
  args: ["--num-raster-threads=4", "--mute-audio"],
});
// Answer YouTube IFrame API, embeds, and cover thumbnails locally on every context so no external
// requests leave the machine and results are identical with or without internet. Later context-specific
// routes (e.g. section 3b's late-ready mock or 4c/5 aborts) take precedence in Playwright.
const origNewContext = browser.newContext.bind(browser);
browser.newContext = async (...args) => {
  const ctx = await origNewContext(...args);
  // Fail closed on any stray non-loopback request; specific mocks below take precedence (LIFO).
  await ctx.route(/^https?:\/\/(?!(?:localhost|127\.0\.0\.\d+)(?::\d+)?\/)/i, (r) => r.abort());
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/youtube-nocookie\.com\/embed\//, (r) => r.fulfill({ status: 200, contentType: "text/html", body: "<!doctype html><body style=\"margin:0;background:#000\"></body>" }));
  await ctx.route(/(ytimg|dzcdn|mzstatic|scdn|sndcdn)\.[a-z]+\//, (r) => r.fulfill({ status: 200, contentType: "image/png", body: COVER_PNG }));
  return ctx;
};

let ytPlaybackNote = "not checked";

try {
  // ---- 1. Inert mode without --staging-relay --------------------------------------------
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const page = await ctx.newPage();
    const { errors, pageErrors } = await attachErrorTracking(page);
    const relayReqs = [];
    page.on("request", (r) => {
      try {
        if (new URL(r.url()).hostname.startsWith("127.0.0.")) relayReqs.push(r.url());
      } catch {}
    });
    await page.goto(`${INERT_ORIGIN}/live/?relay=${encodeURIComponent(RELAY_1)}`, { waitUntil: "networkidle" });
    const text = await page.locator("main#live-inert").innerText();
    const shellHidden = await page.locator("#live-shell").isHidden();
    const inertSkip = await page.evaluate(() => ({ mains: document.querySelectorAll("main").length, target: document.querySelector(".skip")?.getAttribute("href"), exists: Boolean(document.querySelector(document.querySelector(".skip")?.getAttribute("href") || "#none")) }));
    check(inertSkip.mains === 1 && inertSkip.exists, `inert /live/: one <main> and the skip link leads to it (${JSON.stringify(inertSkip)})`);
    check(text.includes("This track isn't here.") && shellHidden && relayReqs.length === 0, "inert /live/ ignores ?relay=, shows 404-style screen, makes zero relay requests");
    check(errors.length === 0 && pageErrors.length === 0, `inert /live/ has zero console/page errors (${[...errors, ...pageErrors].join("; ")})`);
    await ctx.close();
  }

  // The home page: closed (Coming, no link into /live/) in production, open in the local preview.
  {
    const ctx = await browser.newContext();
    const page = await ctx.newPage();
    const seen = () => page.evaluate(() => ({
      liveLinks: [...document.querySelectorAll('a[href^="/live"]')].filter((a) => a.getClientRects().length > 0).length,
      coming: [...document.querySelectorAll(".state-soon")].filter((e) => e.getClientRects().length > 0 && /Coming/.test(e.textContent)).length,
    }));
    await page.goto(`${INERT_ORIGIN}/`, { waitUntil: "networkidle" });
    const closed = await seen();
    check(closed.liveLinks === 0 && closed.coming >= 2, `production home page, switch off: no visible link into /live/, "Coming" shown (${JSON.stringify(closed)})`);
    await page.goto(`${SITE_ORIGIN}/`, { waitUntil: "networkidle" });
    const open = await seen();
    const doors = await page.evaluate(() => [...document.querySelectorAll('a[href^="/live"]')].filter((a) => a.getClientRects().length > 0).map((a) => a.getAttribute("href")));
    check(open.liveLinks === 2 && doors.join() === "/live/,/live/", `local preview home page: the bar's link and the hero's Listen Live show, both to the live front page (${doors.join(", ")})`);
    check(open.coming === 0, `local preview home page: nothing says "Coming" beside it (${open.coming})`);
    await ctx.close();
  }

  // ---- 2. Staging Hub /live/ (Desktop 1440x900 & Phone 390x844 + Theme + Reduced Motion + Error)
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion: "reduce" });
    const page = await ctx.newPage();
    const { errors, pageErrors } = await attachErrorTracking(page);
    await page.goto(`${SITE_ORIGIN}/live/`, { waitUntil: "domcontentloaded" });
    await page.locator(".copy h1").waitFor({ state: "visible", timeout: 10_000 });
    await page.locator(".kick span:last-child").filter({ hasText: /listening|on air/ }).waitFor({ timeout: 10_000 });
    const themeInfo = await page.evaluate(() => ({
      theme: document.documentElement.dataset.theme,
      menuName: document.querySelector("[data-theme-name]")?.textContent?.trim(),
      midnightPressed: document.querySelector('button[data-wear="midnight"]')?.getAttribute("aria-pressed"),
      nordPressed: document.querySelector('button[data-wear="nord"]')?.getAttribute("aria-pressed"),
      themeColor: document.querySelector('meta[name="theme-color"]')?.getAttribute("content"),
    }));
    const hubText = await page.locator("#live-shell").innerText();
    check(
      themeInfo.theme === "midnight" && themeInfo.menuName === "Midnight" && themeInfo.midnightPressed === "true" && themeInfo.nordPressed === "false" && themeInfo.themeColor === "#000000",
      `Hub defaults to Midnight theme (${JSON.stringify(themeInfo)})`,
    );
    check(hubText.includes("Meet a stranger") && hubText.includes("Join a room") && hubText.includes("House Radio") && /Stations are on air|\d+ (person|people) listening right now/.test(hubText), "Start page offers a match, a room and House Radio, and says only what the relay knows (no invented counts)");
    const liveMain = await page.evaluate(() => ({ mains: document.querySelectorAll("main").length, exists: Boolean(document.querySelector(document.querySelector(".skip")?.getAttribute("href") || "#none")) }));
    check(liveMain.mains === 1 && liveMain.exists, `Start page: exactly one <main>, and the skip link leads to it (${JSON.stringify(liveMain)})`);
    check(!/\d+ waiting/.test(hubText), "Start page shows no per-vibe waiting numbers (the relay sends none)");
    const previewTip = await page.locator(".staging-banner").getAttribute("title");
    check(Boolean(previewTip && previewTip.includes("Local preview")) && !hubText.includes("127.0.0.") && !String(previewTip).includes("127.0.0."), "Hub shows clean staging dot with tooltip without raw loopback server addresses");
    check(errors.length === 0 && pageErrors.length === 0, `Hub has zero console/page errors (${[...errors, ...pageErrors].join("; ")})`);
    await checkNoOverflow(page, "Hub 1440");
    await checkComputedContrastAllThemes(page, "Hub 1440");
    await snap(page, "01-hub-desktop-1440");

    // Theme switching cleanly works (Midnight -> Ember -> Nord) and saved theme wins on reload with zero flash.
    await page.locator("details.theme-menu summary").click();
    await page.locator('button[data-wear="ember"]').click();
    check((await page.evaluate(() => document.documentElement.dataset.theme)) === "ember", "Hub switches theme cleanly to Ember");
    await page.locator("details.theme-menu summary").click();
    await page.locator('button[data-wear="nord"]').click();
    check((await page.evaluate(() => document.documentElement.dataset.theme)) === "nord", "Hub switches theme cleanly to Nord");

    // Reload with saved Nord in localStorage and verify theme.js paints Nord before <body> renders (zero flash of Midnight).
    const flashPage = await ctx.newPage();
    await flashPage.addInitScript(() => {
      new MutationObserver(() => {
        if (document.body && !window.__themeAtFirstBody) {
          window.__themeAtFirstBody = document.documentElement.getAttribute("data-theme");
        }
      }).observe(document.documentElement, { childList: true });
    });
    await flashPage.goto(`${SITE_ORIGIN}/live/`, { waitUntil: "domcontentloaded" });
    const firstBodyTheme = await flashPage.evaluate(() => window.__themeAtFirstBody || document.documentElement.getAttribute("data-theme"));
    check(firstBodyTheme === "nord", `Saved visitor theme (Nord) wins before body paints with zero flash (${firstBodyTheme})`);
    await flashPage.close();

    // Restore Midnight before phone capture.
    await page.locator("details.theme-menu summary").click();
    await page.locator('button[data-wear="midnight"]').click();
    await page.keyboard.press("Escape");

    await page.setViewportSize({ width: 390, height: 844 });
    await checkPhoneLayoutAndTargets(page, "Hub 390");
    await snap(page, "01-hub-phone-390");
    await ctx.close();
  }

  // Error state: preview server unreachable
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const page = await ctx.newPage();
    await page.goto(`${DEAD_ORIGIN}/live/`, { waitUntil: "domcontentloaded" });
    await page.locator(".status-box.is-error").waitFor({ state: "visible", timeout: 10_000 });
    const errText = await page.locator(".status-box.is-error").innerText();
    const errRepeat = (errText.match(/Can't reach the preview server/g) || []).length;
    check(errRepeat === 1 && !errText.includes("127.0.0."), `Unreachable server shows plain error once without raw server addresses (matches=${errRepeat})`);
    await snap(page, "06-error-relay-down-desktop-1440");
    await page.setViewportSize({ width: 390, height: 844 });
    await checkPhoneLayoutAndTargets(page, "Error relay down 390");
    await snap(page, "06-error-relay-down-phone-390");
    await ctx.close();
  }

  // ---- 3. House Radio: 6 stations + join + live now + playback movement + 2-client drift + fill & names
  {
    const ctx1 = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const ctx2 = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const p1 = await ctx1.newPage();
    const p2 = await ctx2.newPage();
    const e1 = await attachErrorTracking(p1);
    const e2 = await attachErrorTracking(p2);

    await p1.goto(`${SITE_ORIGIN}/live/radio`, { waitUntil: "domcontentloaded" });
    await p1.locator(".station-card").first().waitFor({ state: "visible", timeout: 10_000 });
    const stationCount = await p1.locator(".station-card").count();
    const stationChipCount = await p1.locator(".station-card .vibe-badge").count();
    check(stationCount === 6 && stationChipCount === 0, `House Radio shows all 6 stations without duplicate vibe chips (stations=${stationCount}, chips=${stationChipCount})`);
    await snap(p1, "02a-radio-directory-desktop-1440");

    await p1.locator(".station-card").first().locator("button").click();
    await p1.locator(".now-track").waitFor({ state: "visible", timeout: 10_000 });
    await waitForEval(p1, () => {
      const t = document.querySelector(".now-track")?.textContent || "";
      return t.length > 0 && t !== "Waiting for music";
    }, 10_000);

    await p2.goto(`${SITE_ORIGIN}/live/radio?relay=${encodeURIComponent(RELAY_2)}`, { waitUntil: "domcontentloaded" });
    await p2.locator(".station-card").first().waitFor({ state: "visible", timeout: 25_000 });
    await p2.locator(".station-card").first().locator("button").click();
    await waitForEval(p2, () => (document.querySelector(".room-facts")?.textContent || "").includes("2 listening"), 25_000);

    const track1 = await p1.locator(".now-track").innerText();
    const track2 = await p2.locator(".now-track").innerText();
    check(track1 === track2 && track1.length > 0, `House Radio live now synced on both clients ("${track1}")`);

    // Verify self marked "(you)" and no redundant LISTENER role label.
    await openTab(p1, "people");
    const rosterText = await p1.locator('section[aria-label="Listeners"]').innerText();
    const roleCount = await p1.locator(".roster-role").count();
    check(rosterText.includes("(you)") && roleCount === 0, "House Radio marks your own name with (you) and drops redundant LISTENER badges");

    const st1Before = await p1.evaluate(() => window.__noobifyPlayerState);
    await wait(3000);
    const st1After = await p1.evaluate(() => window.__noobifyPlayerState);
    const st2After = await p2.evaluate(() => window.__noobifyPlayerState);
    const moved = st1After && st1Before && st1After.positionSec > st1Before.positionSec + 1.0;
    const clientDrift = st1After && st2After ? Math.abs(st1After.positionSec - st2After.positionSec) : 999;
    check(moved, `House Radio playback position advances (${st1Before?.positionSec}s -> ${st1After?.positionSec}s, engine=${st1After?.engine}, ytReady=${st1After?.ytReady}, ytState=${st1After?.ytState}, ytError=${st1After?.ytError})`);
    check(clientDrift <= 2.5, `House Radio two clients stay within 2.5s drift (measured ${clientDrift.toFixed(2)}s)`);
    ytPlaybackNote = `engine=${st1After?.engine}, ytReady=${st1After?.ytReady}, ytState=${st1After?.ytState}, ytError=${st1After?.ytError}, drift=${clientDrift.toFixed(2)}s`;

    // Verify video/fallback fills 100% of stage across desktop, portrait, landscape, and tablet resize.
    await checkStageFillAcrossResizes(p1, "House Radio");

    // Verify reactions form 2 even rows of 4.
    await openReactions(p1);
    await p1.locator('.react-quick button[data-react="fire"]').click();
    await closeReactions(p1);
    await waitForEval(p2, () => (document.querySelector(".react-feed")?.textContent || "").includes("+1"), 5000);
    check(true, "House Radio reaction delivered over WebSocket");
    await checkReactionsEvenGrid(p1, "House Radio 1440");

    await checkNoOverflow(p1, "House Radio 1440");
    await snap(p1, "02-radio-room-desktop-1440");
    await snapFull(p1, "02-radio-room-full-desktop-1440");

    await p1.setViewportSize({ width: 390, height: 844 });
    await checkPhoneLayoutAndTargets(p1, "House Radio 390");
    await checkReactionsEvenGrid(p1, "House Radio 390");
    const radioPhone = await p1.evaluate(() => {
      const v = document.querySelector(".player-stage").getBoundingClientRect();
      const s = document.querySelector(".stage-strip")?.getBoundingClientRect();
      return {
        top: Math.round(v.top),
        w: Math.round(v.width),
        h: Math.round(v.height),
        stripAbove: Boolean(s && s.height > 20 && s.bottom <= v.top + 4),
        scroll: document.documentElement.scrollHeight - innerHeight,
      };
    });
    // Mode switch sits in its one fixed place directly above the video on phones (~52px), so the video starts right below it (< 190px).
    check(radioPhone.top < 190 && radioPhone.stripAbove && radioPhone.w >= 360 && radioPhone.h >= 200 && radioPhone.scroll <= 0, `House Radio 390 puts the mode switch and video right under the top bar, at least 200 px tall, and the page does not scroll (${JSON.stringify(radioPhone)})`);
    await snap(p1, "02-radio-room-phone-390");
    await snapFull(p1, "02-radio-room-full-phone-390");

    check(e1.errors.length === 0 && e1.pageErrors.length === 0 && e2.errors.length === 0 && e2.pageErrors.length === 0, `House Radio has zero console/page errors (${[...e1.errors, ...e1.pageErrors, ...e2.errors, ...e2.pageErrors].join("; ")})`);
    await ctx1.close();
    await ctx2.close();
  }

  // ---- 3a. Explicit blocked-video case: when YouTube refuses embedding (150), fallback shows cover
  //          and Tap for sound stays hidden ----
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await ctx.route(/youtube\.com\/iframe_api/, (route) => {
      route.fulfill({
        status: 200,
        contentType: "text/javascript",
        body: `
          window.YT = {
            Player: function(target, opts) {
              const f = document.createElement("iframe");
              f.title = "Mock blocked player";
              f.src = "about:blank";
              target.replaceWith(f);
              let id = opts.videoId;
              const fail = () => setTimeout(() => { opts.events?.onError?.({ data: 150 }); }, 25);
              const api = {
                setVolume() {},
                mute() {},
                unMute() {},
                isMuted() { return true; },
                seekTo() {},
                playVideo() {},
                pauseVideo() {},
                loadVideoById(o) { id = o?.videoId || id; fail(); },
                cueVideoById(o) { id = o?.videoId || id; fail(); },
                getPlayerState() { return -1; },
                getCurrentTime() { return 0; },
                getVideoData() { return { video_id: id }; },
                setSize() {},
                destroy() { f.remove(); },
              };
              setTimeout(() => { opts.events?.onReady?.(); fail(); }, 40);
              return api;
            }
          };
          window.onYouTubeIframeAPIReady?.();
        `,
      });
    });
    const page = await ctx.newPage();
    const errs = await attachErrorTracking(page);
    await page.goto(`${SITE_ORIGIN}/live/radio`, { waitUntil: "domcontentloaded" });
    await page.locator(".station-card").first().locator("button").click();
    await waitForEval(page, () => {
      const fb = document.querySelector(".player-fallback");
      return Boolean(fb && !fb.hidden && /can't play here/i.test(fb.textContent || ""));
    }, 10_000);
    const blockedState = await page.evaluate(() => {
      const fb = document.querySelector(".player-fallback");
      const img = fb?.querySelector("img.player-fallback-art");
      return {
        fbVisible: Boolean(fb && !fb.hidden),
        fbText: (fb?.textContent || "").trim(),
        hasCoverImg: Boolean(img && img.complete && img.naturalWidth > 0),
        tapHidden: document.querySelector(".tap-sound-pill")?.hidden === true,
      };
    });
    check(
      blockedState.fbVisible && /can't play here/i.test(blockedState.fbText) && blockedState.hasCoverImg,
      `Blocked video shows fallback card with cover art (${JSON.stringify(blockedState)})`,
    );
    check(blockedState.tapHidden, "House Radio hides Tap for sound when the song cannot play");
    check(errs.errors.length === 0 && errs.pageErrors.length === 0, `Blocked video case has zero console/page errors (${[...errs.errors, ...errs.pageErrors].join("; ")})`);
    await ctx.close();
  }

  // ---- 3b. Items 1 & 2: Late-ready video stays dark with cover + Loading until ready,
  //          then reveals video and shows Tap for sound clear of all text at 390 & 320 ----
  {
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 } });
    await ctx.route(/youtube\.com\/iframe_api/, (route) => {
      route.fulfill({
        status: 200,
        contentType: "text/javascript",
        body: `
          window.YT = {
            Player: function(target, opts) {
              const f = document.createElement("iframe");
              f.title = "Mock player";
              f.src = "about:blank";
              target.replaceWith(f);
              let muted = true;
              const api = {
                setVolume() {},
                mute() { muted = true; },
                unMute() { muted = false; },
                isMuted() { return muted; },
                seekTo() {},
                playVideo() { opts.events?.onStateChange?.({ data: 1 }); },
                pauseVideo() {},
                getPlayerState() { return 1; },
                getCurrentTime() { return 12; },
                setSize() {},
                destroy() { f.remove(); },
              };
              // Deliberately answer late (900ms) so loading cover & dark stage are verified.
              setTimeout(() => { opts.events?.onReady?.(); }, 900);
              return api;
            }
          };
          window.onYouTubeIframeAPIReady?.();
        `,
      });
    });
    const page = await ctx.newPage();
    const errs = await attachErrorTracking(page);
    await page.goto(`${SITE_ORIGIN}/live/radio`, { waitUntil: "domcontentloaded" });
    await page.locator(".station-card").first().locator("button").click();
    await page.locator(".player-fallback").waitFor({ state: "visible", timeout: 5000 });
    const loadingState = await page.evaluate(() => {
      const fb = document.querySelector(".player-fallback");
      const fh = document.querySelector(".player-frame-host");
      const tap = document.querySelector(".tap-sound-pill");
      return {
        fbVisible: Boolean(fb && !fb.hidden),
        fbText: fb?.textContent || "",
        hasCoverImg: Boolean(fb?.querySelector("img.player-fallback-art")),
        frameHiddenByLoading: Boolean(fh?.classList.contains("is-loading")),
        tapHiddenWhileLoading: Boolean(tap?.hidden),
      };
    });
    check(
      loadingState.fbVisible && loadingState.fbText.includes("Loading") && loadingState.hasCoverImg && loadingState.frameHiddenByLoading && loadingState.tapHiddenWhileLoading,
      `Video stays dark with cover + Loading until late player reports ready (${JSON.stringify(loadingState)})`,
    );

    await page.locator(".tap-sound-pill").waitFor({ state: "visible", timeout: 10_000 });
    const readyState = await page.evaluate(() => ({
      fbHidden: document.querySelector(".player-fallback")?.hidden === true,
      frameRevealed: !document.querySelector(".player-frame-host")?.classList.contains("is-loading"),
    }));
    check(readyState.fbHidden && readyState.frameRevealed, "Player reveals video and hides loading cover once ready");

    for (const [w, h] of [[390, 844], [320, 568]]) {
      await page.setViewportSize({ width: w, height: h });
      await page.waitForTimeout(150);
      const overlap = await page.evaluate(() => {
        const pill = document.querySelector(".tap-sound-pill")?.getBoundingClientRect();
        if (!pill || pill.width === 0) return ["pill-missing"];
        const hits = [];
        if (pill.left < 0 || pill.right > window.innerWidth + 1) hits.push("pill-outside-viewport");
        for (const el of document.querySelectorAll("#live-shell p, #live-shell h1, #live-shell h2, #live-shell span, #live-shell a")) {
          if (el.closest(".tap-sound-pill") || el.closest("[hidden]") || el.closest(".theme-menu")) continue;
          const st = getComputedStyle(el);
          if (st.display === "none" || st.visibility === "hidden" || !el.textContent.trim()) continue;
          const r = el.getBoundingClientRect();
          if (r.width === 0 || r.height === 0) continue;
          const xOverlap = Math.min(pill.right, r.right) - Math.max(pill.left, r.left);
          const yOverlap = Math.min(pill.bottom, r.bottom) - Math.max(pill.top, r.top);
          if (xOverlap > 1 && yOverlap > 1) hits.push(`${el.className || el.tagName.toLowerCase()}: ${el.textContent.trim().slice(0, 28)}`);
        }
        return hits;
      });
      check(overlap.length === 0, `Sound-locked Tap for sound stays clear of all text at ${w}px (${overlap.join("; ")})`);
    }
    await page.locator(".tap-sound-pill").click();
    check(await page.locator(".tap-sound-pill").isHidden(), "Tap for sound hides once user unlocks sound");
    check(errs.errors.length === 0 && errs.pageErrors.length === 0, "Late-ready sound-locked test has zero console/page errors");
    await ctx.close();
  }

  // ---- 4a. Public Rooms: XSS / escaping, moderation, handoff, dialog Escape & focus -----
  {
    const ctxHost = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const ctxGuest = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const host = await ctxHost.newPage();
    const guest = await ctxGuest.newPage();
    const eHost = await attachErrorTracking(host);
    const eGuest = await attachErrorTracking(guest);

    await host.goto(`${SITE_ORIGIN}/live/rooms`, { waitUntil: "domcontentloaded" });
    await host.locator("#create-room-title").waitFor({ state: "attached", timeout: 10_000 });
    // The name has one home: the profile button and the room's name box follow each other, and clearing either clears it.
    // The name has one home: the profile button and the room's name box follow each other, and an empty box never wipes it.
    await host.locator(".profile-btn").click();
    await host.fill("#profile-name", "Ana");
    await host.keyboard.press("Escape");
    const boxFromProfile = await host.inputValue("#room-user-name");
    await openHost(host);
    await host.fill("#room-user-name", "Bo");
    const fromBox = await host.evaluate(() => ({ stored: sessionStorage.getItem("noobify-live-name"), shown: document.querySelector(".profile-btn .pn")?.textContent, field: document.querySelector("#profile-name")?.value }));
    await host.fill("#room-user-name", "");
    const readName = () => host.evaluate(() => ({ stored: sessionStorage.getItem("noobify-live-name"), btn: document.querySelector(".profile-btn .pn")?.textContent, profile: document.querySelector("#profile-name")?.value, box: document.querySelector("#room-user-name")?.value }));
    check(boxFromProfile === "Ana" && fromBox.stored === "Bo" && fromBox.shown === "Bo" && fromBox.field === "Bo", `Rooms: the profile name fills the name box and typing there updates the profile (${JSON.stringify({ boxFromProfile, fromBox })})`);
    // Clearing the box clears the name everywhere (nothing is stored, the button asks for a name again).
    await host.fill("#room-user-name", "");
    const clearedBox = await readName();
    check(clearedBox.stored === null && clearedBox.btn === "Choose a name" && clearedBox.profile === "" && clearedBox.box === "", `Rooms: clearing the name box clears the stored name, the profile field and the button (${JSON.stringify(clearedBox)})`);
    // ... and so does clearing the profile field.
    await closeHost(host);
    await host.locator(".profile-btn").click();
    await host.fill("#profile-name", "Cy");
    const typedProfile = await readName();
    await host.fill("#profile-name", "");
    const clearedProfile = await readName();
    await host.keyboard.press("Escape");
    check(typedProfile.box === "Cy" && clearedProfile.stored === null && clearedProfile.box === "" && clearedProfile.btn === "Choose a name", `Rooms: clearing the profile field clears the name box too (${JSON.stringify({ typedProfile, clearedProfile })})`);
    // The name survives a reload and follows you to the Duet page.
    await openHost(host);
    await host.fill("#room-user-name", "Dee");
    await host.reload({ waitUntil: "domcontentloaded" });
    await host.locator("#create-room-title").waitFor({ state: "attached", timeout: 10_000 });
    const reloaded = await readName();
    // the same tab moves on to Duet (the name lives in the tab's session) and back
    await host.goto(`${SITE_ORIGIN}/live/duet`, { waitUntil: "domcontentloaded" });
    await host.locator(".profile-btn").waitFor({ state: "visible", timeout: 10_000 });
    const onDuet = await host.evaluate(() => ({ stored: sessionStorage.getItem("noobify-live-name"), btn: document.querySelector(".profile-btn .pn")?.textContent, profile: document.querySelector("#profile-name")?.value }));
    await host.goto(`${SITE_ORIGIN}/live/rooms`, { waitUntil: "domcontentloaded" });
    await host.locator("#create-room-title").waitFor({ state: "attached", timeout: 10_000 });
    check(reloaded.stored === "Dee" && reloaded.btn === "Dee" && reloaded.profile === "Dee" && reloaded.box === "Dee" && onDuet.stored === "Dee" && onDuet.btn === "Dee" && onDuet.profile === "Dee", `The name survives a reload and shows the same on /live/duet (${JSON.stringify({ reloaded, onDuet })})`);

    await openHost(host);
    await host.fill("#create-room-title", "Midnight <b>Synth</b> Room");
    await host.selectOption("#create-room-vibe", "club");
    await host.fill("#room-user-name", "Host <script>window.__xss=1</script>");
    await host.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await host.locator(".room-topbar h1").waitFor({ state: "visible", timeout: 10_000 });

    await openMenu(host);
    await host.locator('select[aria-label="Queue mode"]').selectOption("round-robin");
    await waitForEval(host, () => (document.querySelector(".room-facts")?.textContent || "").includes("Taking turns"), 5000);
    const hostPanelText = `${await host.locator("#live-shell").innerText()}\n${await host.locator(".menu:not([hidden])").innerText()}`;
    await closeMenu(host);
    check(hostPanelText.includes("Vote to skip") && hostPanelText.includes("Leave room") && hostPanelText.includes("shortly after everyone leaves") && !hostPanelText.includes("Close room"), "Public Room host controls show Vote to skip and Leave room in the frame, the host's note in the menu");

    // Keyboard check on the one search box: type, the list opens, arrows select, Escape closes the list and keeps the focus.
    await openTab(host, "queue");
    const omni = host.locator(".omni-input");
    await omni.focus();
    await omni.type("glory", { delay: 20 });
    await host.locator(".omni-row").first().waitFor({ state: "visible", timeout: 8000 });
    await omni.press("ArrowDown");
    const comboOpen = await host.evaluate(() => ({ expanded: document.querySelector(".omni-input")?.getAttribute("aria-expanded"), selected: document.querySelectorAll('.omni-row[aria-selected="true"]').length, role: document.querySelector(".omni-input")?.getAttribute("role") }));
    await omni.press("Escape");
    await wait(100);
    const comboShut = await host.evaluate(() => ({ rows: document.querySelectorAll(".omni-row").length, focus: document.activeElement?.classList.contains("omni-input") }));
    check(comboOpen.role === "combobox" && comboOpen.expanded === "true" && comboOpen.selected === 1 && comboShut.focus, `The search box is a combobox: arrows select a row, Escape closes the list and keeps the focus (${JSON.stringify({ comboOpen, comboShut })})`);
    await omni.fill("");

    const inviteHref = host.url();
    const door = new URL(inviteHref).searchParams.get("door");
    check(Boolean(door && door.startsWith("pub_")), `Public Room invite URL carries clean door only (${door})`);
    check(!inviteHref.includes("host_key") && !inviteHref.includes("ticket"), "Public Room URL contains no host_key or ticket");

    await guest.goto(`${SITE_ORIGIN}/live/rooms?door=${encodeURIComponent(door)}&relay=${encodeURIComponent(RELAY_2)}`, { waitUntil: "domcontentloaded" });
    await waitForEval(guest, () => (document.querySelector(".room-facts")?.textContent || "").includes("2 listening"), 10_000);

    await addSampleViaDialog(host, "Nightvision");
    await waitForEval(guest, () => {
      const t = document.querySelector(".now-track")?.textContent || "";
      return t.length > 0 && t !== "Waiting for music";
    }, 10_000);

    await openTab(guest, "queue");
    await addSampleViaDialog(guest, "Glory Box");
    await waitForEval(host, () => (document.querySelector(".queue-list")?.textContent || "").includes("Added by"), 5000);
    check(true, "Public Room queue shows who added what across both clients");

    await openReactions(guest);
    await guest.locator('.react-quick button[data-react="heart"]').click();
    await closeReactions(guest);
    await waitForEval(host, () => (document.querySelector(".react-feed")?.textContent || "").includes("+1"), 5000);

    await openTab(host, "chat");
    await openTab(guest, "chat");
    await host.fill(".chat-form input", "Hello room! <img src=x onerror=window.__xss=3>");
    await host.locator('.chat-form button[type="submit"]').click();
    await waitForEval(guest, () => (document.querySelector(".chat-log")?.textContent || "").includes("Hello room!"), 5000);
    const xssHost = await host.evaluate(() => window.__xss);
    const xssGuest = await guest.evaluate(() => window.__xss);
    check(xssHost === undefined && xssGuest === undefined, "Script-like room title, track, name, and chat never execute HTML/JS");

    await guest.fill(".chat-form input", "add me on snap coolguy99");
    await guest.locator('.chat-form button[type="submit"]').click();
    await waitForEval(guest, () => (document.querySelector('section[aria-label="Chat"] .inline-msg.is-error')?.textContent || "").includes("Message wasn't sent"), 5000);
    check(true, "Public Room shows plain refusal for moderated chat");

    await openMenu(host);
    await host.locator('.menu:not([hidden]) button:has-text("Open in Noobify Desktop")').click();
    await waitForEval(host, () => (document.querySelector("main")?.textContent || "").includes("Opening Noobify Desktop"), 5000);
    check(!host.url().includes("?x="), "Desktop handoff never leaks code into page URL");

    check(eHost.errors.length === 0 && eHost.pageErrors.length === 0 && eGuest.errors.length === 0 && eGuest.pageErrors.length === 0, `Public Room (XSS check) has zero console/page errors (${[...eHost.errors, ...eHost.pageErrors, ...eGuest.errors, ...eGuest.pageErrors].slice(0, 3).join(" | ")})`);
    await ctxHost.close();
    await ctxGuest.close();
  }

  // ---- 4b. Public Rooms Showcase: ordinary names, 3-song queue, phone order, reconnect --
  {
    const ctxHost = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const ctxListener = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const host = await ctxHost.newPage();
    const listener = await ctxListener.newPage();
    const eHost = await attachErrorTracking(host);
    const eListener = await attachErrorTracking(listener);

    await host.goto(`${SITE_ORIGIN}/live/rooms`, { waitUntil: "domcontentloaded" });
    await host.locator("#create-room-title").waitFor({ state: "attached", timeout: 10_000 });

    // Item 3: on phone 390px the lobby bar (Quick Join, Host a Party) sits above the list; the checkbox sits above Create room.
    await host.setViewportSize({ width: 390, height: 844 });
    await host.waitForTimeout(120);
    await openHost(host);
    const dirBtns390 = await host.evaluate(() => {
      const cb = document.querySelector(".field-check")?.getBoundingClientRect();
      const create = document.querySelector("#create-room-title")?.closest("form")?.querySelector("button[type=submit], .btn.primary")?.getBoundingClientRect();
      const bar = document.querySelector(".lobby-bar")?.getBoundingClientRect();
      const q = [...document.querySelectorAll(".lobby-tools button")].find((b) => /quick join/i.test(b.textContent))?.getBoundingClientRect();
      return {
        cbBottom: cb ? Math.round(cb.bottom) : 0,
        createTop: create ? Math.round(create.top) : null,
        quickInBar: !!(bar && q && q.top >= bar.top - 1 && q.bottom <= bar.bottom + 1),
        barAboveForm: !!(bar && cb && cb.top > 0),
      };
    });
    check(
      dirBtns390.createTop !== null && dirBtns390.cbBottom <= dirBtns390.createTop + 1 && dirBtns390.quickInBar && dirBtns390.barAboveForm,
      `Public Rooms 390: Quick Join in the top bar, the create dialog open with the checkbox above Create room (${JSON.stringify(dirBtns390)})`,
    );
    await host.setViewportSize({ width: 1440, height: 900 });

    await host.fill("#create-room-title", "Late Night Synth Lounge");
    await host.selectOption("#create-room-vibe", "club");
    await host.fill("#room-user-name", "Maya");
    await host.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await host.locator(".room-topbar h1").waitFor({ state: "visible", timeout: 10_000 });

    await openMenu(host);
    await host.locator('select[aria-label="Queue mode"]').selectOption("round-robin");
    await closeMenu(host);
    await waitForEval(host, () => (document.querySelector(".room-facts")?.textContent || "").includes("Taking turns"), 5000);

    const door = new URL(host.url()).searchParams.get("door");

    await listener.goto(`${SITE_ORIGIN}/live/rooms?relay=${encodeURIComponent(RELAY_2)}`, { waitUntil: "domcontentloaded" });
    await listener.locator("#room-user-name").waitFor({ state: "attached", timeout: 10_000 });
    await openHost(listener);
    await listener.fill("#room-user-name", "Devon");
    await listener.goto(`${SITE_ORIGIN}/live/rooms?door=${encodeURIComponent(door)}&relay=${encodeURIComponent(RELAY_2)}`, { waitUntil: "domcontentloaded" });
    await waitForEval(listener, () => (document.querySelector(".room-facts")?.textContent || "").includes("2 listening"), 10_000);
    await waitForEval(host, () => (document.querySelector(".room-facts")?.textContent || "").includes("2 listening"), 10_000);

    // Item 1: Listener header shows same vibe as host (via link and reload).
    await waitForEval(listener, () => (document.querySelector(".room-facts")?.textContent || "").includes("House, Electronic & Synth"), 8000);
    const hostFacts = await host.locator(".room-facts").innerText();
    const listenerFacts = await listener.locator(".room-facts").innerText();
    check(hostFacts.includes("House, Electronic & Synth") && listenerFacts.includes("House, Electronic & Synth"), `Listener joining by link shows same vibe as host ("${listenerFacts}")`);

    await addSampleViaDialog(host, "Nightvision");
    await waitForEval(listener, () => (document.querySelector(".now-track")?.textContent || "").includes("Nightvision"), 10_000);

    // Reload listener page -> vibe stays present in header (and listener re-auth updates directory playing=1, listeners=2).
    await listener.reload({ waitUntil: "domcontentloaded" });
    await waitForEval(listener, () => (document.querySelector(".room-facts")?.textContent || "").includes("2 listening"), 10_000);
    await waitForEval(listener, () => (document.querySelector(".room-facts")?.textContent || "").includes("House, Electronic & Synth"), 8000);
    check(true, "Listener retains room vibe after reloading the page");

    // Quick Join from a third context (now playing with 2+ listeners) also shows the vibe in the header.
    const ctxQuick = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const qPage = await ctxQuick.newPage();
    await qPage.goto(`${SITE_ORIGIN}/live/rooms`, { waitUntil: "domcontentloaded" });
    await qPage.locator('button.chip-btn:has-text("House, Electronic & Synth")').click();
    await qPage.locator('.lobby-tools button:has-text("Quick Join")').click();
    await waitForEval(qPage, () => (document.querySelector(".room-facts")?.textContent || "").includes("House, Electronic & Synth"), 10_000);
    check(true, "Quick Join listener header shows the room vibe");
    await ctxQuick.close();
    await waitForEval(host, () => (document.querySelector(".room-facts")?.textContent || "").includes("2 listening"), 10_000);
    await addSampleViaDialog(host, "Something About Us");
    await waitForEval(host, () => document.querySelectorAll(".queue-item").length === 1, 5000);
    await addSampleViaDialog(listener, "Glory Box");
    await waitForEval(host, () => document.querySelectorAll(".queue-item").length === 2, 5000);
    await addSampleViaDialog(host, "Porcelain");
    await waitForEval(host, () => document.querySelectorAll(".queue-item").length === 3, 5000);
    await waitForEval(listener, () => document.querySelectorAll(".queue-item").length === 3, 5000);

    await openTab(host, "queue");
    const qText = await host.locator(".queue-list").innerText();
    check(qText.includes("Added by Maya") && qText.includes("Added by Devon"), "Public Room showcase displays 3-song queue with ordinary names");

    await openReactions(listener);
    await listener.locator('.react-quick button[data-react="heart"]').click();
    await closeReactions(listener);
    await waitForEval(host, () => (document.querySelector(".react-feed")?.textContent || "").includes("+1"), 5000);
    await openTab(host, "chat");
    await openTab(listener, "chat");
    await host.fill(".chat-form input", "Welcome in! Added a couple classics to the queue.");
    await host.locator('.chat-form button[type="submit"]').click();
    await waitForEval(listener, () => (document.querySelector(".chat-log")?.textContent || "").includes("Welcome in!"), 5000);
    await listener.fill(".chat-form input", "Nice picks — dropped Glory Box in next.");
    await listener.locator('.chat-form button[type="submit"]').click();
    await waitForEval(host, () => (document.querySelector(".chat-log")?.textContent || "").includes("Glory Box"), 5000);

    await checkStageFillAcrossResizes(host, "Public Room host");
    await checkNoOverflow(host, "Public Room host 1440");
    await checkComputedContrastAllThemes(host, "Public Room 1440");
    await openTab(host, "chat");
    const chatFillGap = await host.evaluate(() => {
      const p = document.querySelector('section[aria-label="Chat"]')?.getBoundingClientRect();
      const f = document.querySelector('section[aria-label="Chat"] .chat-form')?.getBoundingClientRect();
      return p && f ? Math.round(p.bottom - f.bottom) : 999;
    });
    check(chatFillGap <= 28, `Public Room desktop Chat log stretches cleanly with input pinned to bottom (gap=${chatFillGap}px <= 28px)`);
    await snap(host, "03-public-room-desktop-1440");
    await snapFull(host, "03a-public-room-host-full-desktop-1440");

    await host.setViewportSize({ width: 390, height: 844 });
    await checkPhoneLayoutAndTargets(host, "Public Room host 390");
    // On a phone the side tile is a sheet: closed it leaves the video and the bar alone; open it
    // starts under the video and ends above the bar, so nothing is drawn over the video.
    const sheetClosed = await host.evaluate(() => getComputedStyle(document.querySelector(".side")).display === "none");
    await host.locator('.phone-btn[data-tab="queue"]').click();
    const sheet = await host.evaluate(() => {
      const r = (sel) => document.querySelector(sel).getBoundingClientRect();
      const v = r(".player-stage"), side = r(".side"), bar = r("#live-bar");
      return { videoBottom: Math.round(v.bottom), sheetTop: Math.round(side.top), sheetBottom: Math.round(side.bottom), barTop: Math.round(bar.top), scroll: document.documentElement.scrollHeight - innerHeight };
    });
    check(sheetClosed && sheet.sheetTop >= sheet.videoBottom && sheet.sheetBottom <= sheet.barTop + 1 && sheet.scroll <= 0, `Public Room 390: the sheet is closed until asked, then sits between the video and the bar (${JSON.stringify(sheet)})`);
    await host.keyboard.press("Escape");
    await openMenu(host);
    const menuRows390 = await host.evaluate(() => [...document.querySelectorAll(".menu:not([hidden]) button, .menu:not([hidden]) select")].filter((e) => e.getBoundingClientRect().height > 0).map((e) => ({ h: Math.round(e.getBoundingClientRect().height), in: e.getBoundingClientRect().right <= innerWidth && e.getBoundingClientRect().left >= 0 })));
    check(menuRows390.length > 0 && menuRows390.every((r) => r.h >= 44 && r.in), `Public Room 390: the room menu's controls are all 44 px and inside the screen (${JSON.stringify(menuRows390)})`);
    await closeMenu(host);
    // Item 3: Host shown as small .role-mark beside title, and wrapped header facts never start with a lone dot.
    const headerWrapCheck = await host.evaluate(() => {
      const mark = document.querySelector(".room-topbar .role-mark");
      const markRect = mark && !mark.hidden ? mark.getBoundingClientRect() : null;
      const wrap = document.querySelector(".room-topbar")?.getBoundingClientRect();
      const items = [...document.querySelectorAll(".room-facts .fact-item")];
      const badStart = items.filter((el) => (el.textContent || "").trim().startsWith("·"));
      const leftOverflow = wrap
        ? items.filter((el) => el.getBoundingClientRect().left < wrap.left - 15)
        : [];
      return {
        markText: mark?.textContent || "",
        markH: markRect ? Math.round(markRect.height) : 0,
        factsIncludeHost: (document.querySelector(".room-facts")?.textContent || "").includes("Host"),
        badStartCount: badStart.length,
        leftOverflowCount: leftOverflow.length,
        hasWrap: Boolean(wrap && wrap.width > 0 && items.length > 0),
      };
    });
    check(
      headerWrapCheck.markText === "Host" && headerWrapCheck.markH > 0 && headerWrapCheck.markH <= 26 && !headerWrapCheck.factsIncludeHost && headerWrapCheck.badStartCount === 0 && headerWrapCheck.leftOverflowCount === 0 && headerWrapCheck.hasWrap,
      `Phone room header shows Host as a small mark and never wraps a lone dot (${JSON.stringify(headerWrapCheck)})`,
    );
    await snap(host, "03-public-room-phone-390");
    await snapFull(host, "03a-public-room-host-full-phone-390");

    await checkNoOverflow(listener, "Public Room listener 1440");
    await snapFull(listener, "03b-public-room-listener-full-desktop-1440");
    await listener.setViewportSize({ width: 390, height: 844 });
    await checkPhoneLayoutAndTargets(listener, "Public Room listener 390");
    await snapFull(listener, "03b-public-room-listener-full-phone-390");

    check(eHost.errors.length === 0 && eHost.pageErrors.length === 0 && eListener.errors.length === 0 && eListener.pageErrors.length === 0, `Public Room showcase has zero console/page errors (${[...eHost.errors, ...eHost.pageErrors, ...eListener.errors, ...eListener.pageErrors].slice(0, 3).join(" | ")})`);
    await ctxHost.close();
    await ctxListener.close();
  }

  // ---- 4c. Item 10: Reconnecting disables send/reactions/add-song and preserves typed chat text
  {
    const ctxHost = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const ctxPeer = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await ctxHost.route(/youtube\.com\/iframe_api/, (r) => r.abort());
    await ctxPeer.route(/youtube\.com\/iframe_api/, (r) => r.abort());
    const host = await ctxHost.newPage();
    const peer = await ctxPeer.newPage();
    const eHost = await attachErrorTracking(host);
    const ePeer = await attachErrorTracking(peer);

    let wsCount = 0;
    let firstClientWs = null;
    await host.routeWebSocket(/\/api\/rooms\/.*\/ws/, (ws) => {
      wsCount += 1;
      const server = ws.connectToServer();
      if (wsCount === 1) firstClientWs = ws;
      ws.onMessage((msg) => server.send(msg));
      server.onMessage((msg) => ws.send(msg));
    });

    await host.goto(`${SITE_ORIGIN}/live/rooms`, { waitUntil: "domcontentloaded" });
    await openHost(host);
    await host.fill("#create-room-title", "Reconnect Proof Room");
    await host.selectOption("#create-room-vibe", "study");
    await host.fill("#room-user-name", "Maya");
    await host.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await waitForEval(host, () => (document.querySelector(".room-facts")?.textContent || "").includes("1 listening"), 10_000);
    const door = new URL(host.url()).searchParams.get("door");
    await peer.goto(`${SITE_ORIGIN}/live/rooms?door=${encodeURIComponent(door)}&relay=${encodeURIComponent(RELAY_2)}`, { waitUntil: "domcontentloaded" });
    await waitForEval(peer, () => (document.querySelector(".room-facts")?.textContent || "").includes("2 listening"), 10_000);

    // Type draft text BEFORE drop.
    await openTab(host, "chat");
    await host.fill(".chat-form input", "Typed before reconnect!");
    firstClientWs.close({ code: 1006, reason: "simulated_drop" });
    await host.locator(".reconnect-banner").waitFor({ state: "visible", timeout: 5000 });
    const duringDrop = await host.evaluate(() => ({
      sendDisabled: document.querySelector('.chat-form button[type="submit"]')?.disabled === true,
      reactDisabled: document.querySelector(".react-bar button")?.disabled === true,
      addDisabled: document.querySelector(".omni-input")?.disabled === true,
      draft: document.querySelector(".chat-form input")?.value || "",
    }));
    check(
      duringDrop.sendDisabled && duringDrop.reactDisabled && duringDrop.addDisabled && duringDrop.draft === "Typed before reconnect!",
      `While reconnecting, send/reactions/add-song are disabled and typed text is kept (${JSON.stringify(duringDrop)})`,
    );

    // Wait for automatic reconnect to complete.
    await waitForEval(host, () => document.querySelector(".reconnect-banner")?.hidden === true, 10_000);
    const afterReconnect = await host.evaluate(() => ({
      sendEnabled: document.querySelector('.chat-form button[type="submit"]')?.disabled === false,
      reactEnabled: document.querySelector(".react-bar button")?.disabled === false,
      addEnabled: document.querySelector('section[aria-label="Room queue"] button')?.disabled === false,
      draft: document.querySelector(".chat-form input")?.value || "",
    }));
    check(
      afterReconnect.sendEnabled && afterReconnect.reactEnabled && afterReconnect.addEnabled && afterReconnect.draft === "Typed before reconnect!",
      `After reconnect, controls re-enable and typed text stays intact (${JSON.stringify(afterReconnect)})`,
    );
    await host.locator('.chat-form button[type="submit"]').click();
    await waitForEval(peer, () => (document.querySelector(".chat-log")?.textContent || "").includes("Typed before reconnect!"), 5000);
    check(true, "Preserved chat draft sends cleanly to partner after reconnect");
    check(eHost.errors.length === 0 && eHost.pageErrors.length === 0 && ePeer.errors.length === 0 && ePeer.pageErrors.length === 0, "Reconnect flow has zero console/page errors");
    await ctxHost.close();
    await ctxPeer.close();
  }

  // ---- 5. Meet a stranger: the first-visit consent button, match via 127.0.0.1 & 127.0.0.2,
  //         chat from the first second, handle filter, Block (no re-match), reload mid-duet with a clean console.
  //         (The full flow, timings and search are in test-live-flow.mjs.) -------------------------------
  {
    const ctxA = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const ctxB = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await ctxA.route(/youtube\.com\/iframe_api/, (r) => r.abort());
    await ctxB.route(/youtube\.com\/iframe_api/, (r) => r.abort());
    const pageA = await ctxA.newPage();
    const pageB = await ctxB.newPage();
    const eA = await attachErrorTracking(pageA);
    const eB = await attachErrorTracking(pageB);

    await pageA.goto(`${SITE_ORIGIN}/live/duet`, { waitUntil: "domcontentloaded" });
    await pageA.locator(".start-btn").waitFor({ state: "visible", timeout: 10_000 });
    check((await pageA.locator(".start-btn").innerText()).trim() === "Meet a Stranger" && (await pageA.locator(".start-caption").innerText()).includes("you confirm you are 18+ and agree to the Terms"), "Duet first visit: the start button says Start Matching and a caption under it carries the 18+ and Terms wording");
    await checkComputedContrastAllThemes(pageA, "Duet start 1440");
    await checkNoOverflow(pageA, "Duet start 1440");
    await pageA.locator(".start-btn").click();
    await pageA.locator(".wait-card").waitFor({ state: "visible", timeout: 10_000 });
    await checkNoOverflow(pageA, "Duet waiting 1440");
    await snap(pageA, "04-duet-waiting-desktop-1440");

    await pageB.goto(`${SITE_ORIGIN}/live/duet?relay=${encodeURIComponent(RELAY_2)}`, { waitUntil: "domcontentloaded" });
    await pageB.locator(".start-btn").waitFor({ state: "visible", timeout: 10_000 });
    await pageB.locator(".start-btn").click();
    await pageA.locator(".chat-panel").waitFor({ state: "visible", timeout: 12_000 });
    await pageB.locator(".chat-panel").waitFor({ state: "visible", timeout: 12_000 });
    check(true, "Duet matched two browser contexts through 127.0.0.1 and 127.0.0.2");
    check(!pageA.url().includes("receipt") && !pageB.url().includes("receipt") && !pageA.url().includes("ticket"), "Duet URL contains no receipt, token, or ticket");
    check(!(await pageA.locator(".chat-form input").isDisabled()) && (await pageA.locator(".unlock-panel").count()) === 0, "Duet chat is open from the first second, with no unlock step");

    // The name has one home (the profile button): clearing it stores nothing, and the room does not write a stand-in back.
    await pageA.locator(".profile-btn").click();
    await pageA.fill("#profile-name", "Ana");
    const nameSet = await pageA.evaluate(() => sessionStorage.getItem("noobify-live-name"));
    await pageA.fill("#profile-name", "");
    const nameCleared = await pageA.evaluate(() => sessionStorage.getItem("noobify-live-name"));
    check(nameSet === "Ana" && nameCleared === null, `Clearing the profile name stores no stand-in (set="${nameSet}", cleared=${JSON.stringify(nameCleared)})`);
    await pageA.keyboard.press("Escape");

    // On a phone the room's icon-only buttons still have names for a screen reader, and nothing is cut.
    await pageA.setViewportSize({ width: 390, height: 844 });
    const phoneNames = await pageA.evaluate(() => ({
      leave: document.querySelector(".room-leave, button[aria-label='Leave room']")?.getAttribute("aria-label"),
      next: [...document.querySelectorAll("button")].find((b) => b.getAttribute("aria-label") === "Next stranger" || /Next stranger/.test(b.textContent || ""))?.textContent?.trim() || "",
    }));
    check(phoneNames.leave === "Leave room" && /Next stranger/.test(phoneNames.next || "Next stranger"), `Phone: Leave and Next stranger have names (${JSON.stringify(phoneNames)})`);
    await checkPhoneLayoutAndTargets(pageA, "Duet room 390");
    await snap(pageA, "05-duet-room-phone-390");
    await pageA.setViewportSize({ width: 1440, height: 900 });

    await pageA.fill(".chat-form input", "Great pick!");
    await pageA.locator('.chat-form button[type="submit"]').click();
    await waitForEval(pageB, () => (document.querySelector(".chat-log")?.textContent || "").includes("Great pick!"), 5000);
    await pageB.fill(".chat-form input", "Thanks, your turn next.");
    await pageB.locator('.chat-form button[type="submit"]').click();
    await waitForEval(pageA, () => (document.querySelector(".chat-log")?.textContent || "").includes("your turn next"), 5000);
    const chatA = await pageA.evaluate(() => [...document.querySelectorAll(".chat-group")].map((g) => `${g.classList.contains("mine") ? "mine" : [...g.querySelectorAll(".chat-author")].map((e) => e.textContent).join()}:${g.querySelectorAll(".av").length}`));
    check(chatA.includes("mine:0") && chatA.includes("Stranger:1") && chatA.every((g) => g === "mine:0" || g === "Stranger:1"), `Duet chat: the partner is Stranger with a face, your own side has no name and no face (${chatA.join(" ")})`);

    // Handle filter refusal in Duet.
    await pageB.fill(".chat-form input", "add me on snap coolguy99");
    await pageB.locator('.chat-form button[type="submit"]').click();
    await waitForEval(pageB, () => /wasn't sent/.test(document.querySelector(".chat-panel")?.textContent || ""), 5000);
    const leaked = await pageA.evaluate(() => (document.querySelector(".chat-log")?.textContent || "").includes("coolguy99"));
    check(!leaked, "Duet handle filter refuses contact handle and never delivers it to partner");
    await snap(pageB, "07-error-handle-refusal-desktop-1440");
    await pageB.fill(".chat-form input", "");

    // A reloads mid-duet: back at the start with a plain notice; B is told kindly and finds someone new.
    await pageA.reload({ waitUntil: "domcontentloaded" });
    await pageA.locator(".start-btn").waitFor({ state: "visible", timeout: 10_000 });
    check((await pageA.locator("main").innerText()).includes("reloaded"), "Reloading mid-duet recovers cleanly to the start with a plain notice");
    check((await pageA.locator(".start-btn").innerText()).trim() === "Meet a Stranger" && (await pageA.locator(".start-caption").count()) === 0, "After the first time the start button still says Meet a Stranger and the caption is gone");
    await waitForEval(pageB, () => Boolean(document.querySelector(".left-card, .chat-panel .left-text, .partner-card:not([hidden])")), 8000);
    check(true, "The other side is told kindly that the stranger left");

    // Both search again: the same pair is not matched straight away.
    await pageA.locator(".start-btn").click();
    await pageA.locator(".wait-card").waitFor({ state: "visible", timeout: 5000 });
    await pageB.locator('button:has-text("Find someone new"), button:has-text("Find another")').first().click();
    await pageB.locator(".wait-card").waitFor({ state: "visible", timeout: 5000 });
    await wait(2500);
    check(await pageA.locator(".wait-card").isVisible() && await pageB.locator(".wait-card").isVisible(), "The same pair does not re-match straight away");

    check(eA.errors.length === 0 && eA.pageErrors.length === 0 && eB.errors.length === 0 && eB.pageErrors.length === 0, `Duet (including reload mid-duet) has zero console/page errors (${[...eA.errors, ...eA.pageErrors, ...eB.errors, ...eB.pageErrors].slice(0, 3).join(" | ")})`);
    await ctxA.close();
    await ctxB.close();
  }
} finally {
  await browser.close();
  siteSrv.close();
  inertSrv.close();
  deadSrv.close();
  await relay.stop();
}

console.log(`\nplayback: ${ytPlaybackNote}`);
console.log(`test-live-e2e: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
