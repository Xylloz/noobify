// Sweeps widths 320..1920 in steps of 16 across the lobby, the room in each mode
// (Sync, Lyrics, Aurora), connection-lost state, and host view (people list + menu):
// - nothing wider than the window (scrollWidth <= innerWidth)
// - no visible interactive control cut off by the window edge OR its own column edge
// - no visible labeled button clips its own text
// - mode switch frame height stays tightly matched to its buttons and equal across modes
// - room name is visible and no room-facts chip is clipped mid-word
// - listener names in the people list stay visible (even with host Co-host/Mute/Ban buttons)
// - bottom bar #live-bar stays present in every room view including host menu open/closed
//
// Run: PLAYWRIGHT=... node site/test-width-sweep.mjs

import { createRequire } from "node:module";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");

const WIDTHS = [];
for (let w = 320; w <= 1920; w += 16) WIDTHS.push(w);

function heightFor(w) {
  if (w < 360) return 568;
  if (w < 768) return 844;
  if (w < 1100) return 1024;
  if (w < 1600) return 720;
  return 1080;
}

const SYNCED_LYRICS = {
  synced: [
    { t: 0, text: "Step into the neon light" },
    { t: 5000, text: "Bassline rolling through the night" },
    { t: 10000, text: "Hold the rhythm in the room" },
    { t: 15000, text: "Everybody singing in tune" },
    { t: 25000, text: "Signals glowing soft and clear" },
    { t: 35000, text: "Dancing till the dawn is near" },
  ],
  plain: false,
  source: "lrclib",
};

const AUDIT_JS = (w) => {
  const issues = [];
  const docOverflow = document.documentElement.scrollWidth - window.innerWidth;
  if (docOverflow > 1) issues.push(`doc overflow +${docOverflow}px`);

  const visible = (el) => {
    if (!el || el.hidden || el.closest("[hidden]")) return false;
    if (el.closest("details:not([open])") && !el.closest("summary")) return false;
    const cs = getComputedStyle(el);
    if (cs.display === "none" || cs.visibility === "hidden" || Number(cs.opacity) === 0) return false;
    const r = el.getBoundingClientRect();
    return r.width > 1 && r.height > 1;
  };

  const vh = window.innerHeight;
  // Controls inside fixed chrome (top bar, bottom bar, stage strip, side column, lobby cards, banners, lobby bar)
  const selectors = [
    ".top a, .top button, .top summary",
    ".theme-menu[open] .theme-list button",
    "#live-bar button",
    ".stage-strip button",
    ".side .tabs button",
    ".roster-actions button",
    ".lobby-card button",
    ".reconnect-banner button",
    ".recovery-bar button",
    ".lobby-head button",
    ".lobby-tools input, .lobby-tools select, .lobby-tools button",
  ];
  const seen = new Set();
  for (const sel of selectors) {
    for (const el of document.querySelectorAll(sel)) {
      if (seen.has(el) || !visible(el)) continue;
      seen.add(el);
      // Skip horizontally scrollable containers (like .lobby-kinds on narrow phones)
      const scroller = el.closest(".chip-scroll, .lobby-kinds");
      if (scroller && scroller.scrollWidth > scroller.clientWidth + 1) continue;
      const r = el.getBoundingClientRect();
      if (r.left < -1 || r.right > w + 1) {
        issues.push(`control outside viewport: "${(el.textContent || el.getAttribute("aria-label") || el.className).trim().slice(0, 28)}" [${Math.round(r.left)}..${Math.round(r.right)} vs 0..${w}]`);
      }
      // W3: fixed chrome controls (top bar, bottom bar, stage strip) must also stay vertically inside the viewport
      if (el.closest("#live-bar, .top, .stage-strip")) {
        if (r.top < -1 || r.bottom > vh + 1) {
          issues.push(`control cut vertically by viewport: "${(el.textContent || el.getAttribute("aria-label") || el.className).trim().slice(0, 28)}" [y ${Math.round(r.top)}..${Math.round(r.bottom)} vs 0..${vh}]`);
        }
      }
      // W2 / W5 / column edge: button must sit whole inside its containing column, card, or clipping stage container
      const container = el.closest(".side, .lobby-card, .stage-strip");
      if (container && visible(container)) {
        const cr = container.getBoundingClientRect();
        if (r.left < cr.left - 1 || r.right > cr.right + 1 || r.top < cr.top - 1 || r.bottom > cr.bottom + 1) {
          issues.push(`button cut by container edge: "${(el.textContent || el.getAttribute("aria-label") || el.className).trim().slice(0, 28)}" [${Math.round(r.left)},${Math.round(r.top)}..${Math.round(r.right)},${Math.round(r.bottom)} vs ${Math.round(cr.left)},${Math.round(cr.top)}..${Math.round(cr.right)},${Math.round(cr.bottom)}]`);
        }
      }
      // W2: also check clipping ancestors (overflow hidden/clip) of .stage-strip buttons
      if (el.closest(".stage-strip")) {
        let p = el.parentElement;
        while (p && p !== document.documentElement) {
          const ov = getComputedStyle(p);
          if (/(hidden|clip)/.test(ov.overflowX) || /(hidden|clip)/.test(ov.overflowY)) {
            const pr = p.getBoundingClientRect();
            if (r.left < pr.left - 1 || r.right > pr.right + 1 || r.top < pr.top - 1 || r.bottom > pr.bottom + 1) {
              issues.push(`mode switch cut by ancestor ${p.className}: [${Math.round(r.left)},${Math.round(r.top)}..${Math.round(r.right)},${Math.round(r.bottom)} vs ${Math.round(pr.left)},${Math.round(pr.top)}..${Math.round(pr.right)},${Math.round(pr.bottom)}]`);
              break;
            }
          }
          p = p.parentElement;
        }
      }
      if (el.tagName === "BUTTON" || el.tagName === "A") {
        // Check visible non-icon text isn't clipped inside the button
        const txt = (el.textContent || "").trim();
        if (txt.length >= 2 && el.scrollWidth > el.clientWidth + 2) {
          issues.push(`button text clipped: "${txt.slice(0, 28)}" (scrollW=${el.scrollWidth} > clientW=${el.clientWidth})`);
        }
      }
    }
  }

  // Room-specific structural invariants
  if (document.body.dataset.view === "room") {
    // 1. Bottom bar present and wholly on screen (W3: catches vertically clipped bottom bar)
    const bar = document.querySelector("#live-bar");
    const barRect = bar ? bar.getBoundingClientRect() : null;
    if (!bar || !visible(bar) || !barRect || barRect.height < 50 || barRect.top < -1 || barRect.bottom > vh + 1) {
      issues.push(`bottom bar missing or clipped vertically (${bar ? `${getComputedStyle(bar).display} y=${Math.round(barRect?.top || 0)}..${Math.round(barRect?.bottom || 0)} vs ${vh}` : "none"})`);
    }

    // 2. Mode switch frame height matches its buttons (never stretched into a giant oval)
    const modes = document.querySelector(".stage-modes");
    if (modes && visible(modes)) {
      const mr = modes.getBoundingClientRect();
      const btns = [...modes.querySelectorAll(".stage-mode-btn")].filter(visible);
      const maxBtnH = btns.reduce((m, b) => Math.max(m, b.getBoundingClientRect().height), 0);
      if (maxBtnH > 0 && mr.height > maxBtnH + 14) {
        issues.push(`mode switch frame stretched: ${Math.round(mr.height)}px vs button ${Math.round(maxBtnH)}px`);
      }
    }

    // 3. Room name visible (either in header chip or in room-topbar h1) and no fact-item chip clipped mid-word
    const chipTitle = document.querySelector(".top-title .chip-title");
    const headTitle = document.querySelector(".room-topbar h1");
    const titleOk = (el) => {
      if (!visible(el)) return false;
      const r = el.getBoundingClientRect();
      return r.width >= 40 && r.height >= 12 && r.left >= -1 && r.right <= w + 1;
    };
    if (!titleOk(chipTitle) && !titleOk(headTitle)) {
      const hr = headTitle ? headTitle.getBoundingClientRect() : null;
      issues.push(`room name missing or squeezed (h1 w=${Math.round(hr?.width || 0)})`);
    }
    const head = document.querySelector(".room-topbar");
    if (head && visible(head)) {
      const hr = head.getBoundingClientRect();
      for (const chip of head.querySelectorAll(".fact-item")) {
        if (!visible(chip)) continue;
        const cr = chip.getBoundingClientRect();
        if (cr.right > Math.min(w, hr.right) + 2 || chip.scrollWidth > chip.clientWidth + 2) {
          issues.push(`fact chip clipped: "${chip.textContent.trim().slice(0, 24)}" [${Math.round(cr.left)}..${Math.round(cr.right)} vs ${Math.round(Math.min(w, hr.right))}]`);
        }
      }
    }

    // 4. Listener names visible in People list when People panel is shown
    const peoplePanel = document.querySelector("#panel-people");
    if (peoplePanel && visible(peoplePanel)) {
      const pr = peoplePanel.getBoundingClientRect();
      for (const row of peoplePanel.querySelectorAll(".roster-row")) {
        if (!visible(row)) continue;
        const nameEl = row.querySelector(".roster-name .t");
        const nr = nameEl ? nameEl.getBoundingClientRect() : null;
        if (!nameEl || !visible(nameEl) || !nr || nr.width < 32 || nr.height < 12 || nr.right > pr.right + 1) {
          issues.push(`people list name missing or squeezed: "${(nameEl?.textContent || "").trim()}" (w=${Math.round(nr?.width || 0)})`);
          break;
        }
      }
    }
  }
  return issues;
};

let passed = 0;
let failed = 0;
function check(cond, msg) {
  if (cond) {
    passed++;
    console.log("ok  ", msg);
  } else {
    failed++;
    console.error("FAIL", msg);
  }
}

const stack = await startStack({ live: true });
const browser = await chromium.launch({
  ...(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}),
  args: ["--mute-audio"],
});
try {
  // Seed one playing room so lobby & room states are realistic
  const seedCtx = await browser.newContext({ viewport: { width: 1280, height: 720 } });
  await seedCtx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await seedCtx.route(/\/api\/lyrics/, (r) => r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(SYNCED_LYRICS) }));
  const seedPage = await seedCtx.newPage();
  await seedPage.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
  await seedPage.click(".lobby-host");
  await seedPage.fill("#create-room-title", "Width Sweep Synth Room");
  await seedPage.selectOption("#create-room-vibe", { index: 1 }).catch(() => {});
  await seedPage.click('button[type="submit"]:has-text("Create room")');
  await seedPage.waitForSelector(".stage-t", { timeout: 12000 });
  const door = await seedPage.evaluate(() => new URLSearchParams(location.search).get("door"));
  await seedPage.click('[role="tab"]:has-text("Queue")');
  await seedPage.fill(".omni-input", "Nightvision");
  await seedPage.waitForSelector(".omni-row", { timeout: 8000 });
  await seedPage.click(".omni-row");
  await seedPage.waitForSelector('.stage-frame[data-stage-empty="0"]', { timeout: 10000 });
  await seedPage.fill(".omni-input", "Daft");
  await seedPage.waitForSelector(".omni-row", { timeout: 8000 });
  await seedPage.click(".omni-row");
  await seedPage.waitForTimeout(300);

  async function runSweep(label, setupFn) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 720 } });
    await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
    await ctx.route(/\/api\/lyrics/, (r) => r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(SYNCED_LYRICS) }));
    const page = await ctx.newPage();
    await setupFn(page, ctx);
    const failures = [];
    for (const w of WIDTHS) {
      await page.setViewportSize({ width: w, height: heightFor(w) });
      // Allow ResizeObserver & layout to settle
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      const issues = await page.evaluate(AUDIT_JS, w);
      if (issues.length > 0) failures.push({ w, issues });
    }
    check(
      failures.length === 0,
      `${label}: 0 layout/clip faults across ${WIDTHS.length} widths (320..1920 step 16)${failures.length ? ` -> ${JSON.stringify(failures.slice(0, 4))}` : ""}`,
    );
    await ctx.close();
  }

  // 1. Lobby
  await runSweep("lobby", async (page) => {
    await page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".lobby-card", { timeout: 10000 });
  });

  // 2. Room Sync mode (with Tap for sound visible so worst-case bottom bar is tested!)
  await runSweep("room Sync", async (page) => {
    await page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".now-track", { timeout: 12000 });
    await page.click('.stage-mode-btn[data-mode="video"]');
    await page.evaluate(() => {
      const p = document.querySelector(".tap-sound-pill");
      if (p) p.hidden = false;
    });
  });

  // 3. Room Lyrics mode + verify 320x568 sung line (mid-song line 4) & mode switch & panel end cleanly above bottom bar
  await runSweep("room Lyrics", async (page) => {
    await page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".now-track", { timeout: 12000 });
    // Toggle away and back so user-selected mode persists across the 1100px breakpoint during sweep
    await page.click('.stage-mode-btn[data-mode="video"]');
    await page.click('.stage-mode-btn[data-mode="lyrics"]');
    await page.waitForSelector(".lyr-line", { timeout: 8000 });
    await page.evaluate(() => {
      const p = document.querySelector(".tap-sound-pill");
      if (p) p.hidden = false;
    });
    // Explicitly verify 320x568 with a realistic mid-song sung line (line 4, after 3 prior lines):
    // mode switch visible, lyrics panel ends above the bottom bar, and the ENTIRE active sung line sits above the bar!
    await page.setViewportSize({ width: 320, height: 568 });
    await page.waitForTimeout(500);
    await page.evaluate(() => {
      const lines = [...document.querySelectorAll(".lyr-line")];
      if (lines.length >= 4) {
        lines.forEach((l, i) => {
          l.classList.toggle("is-active", i === 3);
          l.classList.toggle("is-near", i === 2 || i === 4);
          l.classList.toggle("is-past", i < 2);
          l.classList.toggle("is-future", i > 4);
        });
        const sc = document.querySelector(".lyr-scroll");
        const node = lines[3];
        if (sc && node) {
          const h = sc.clientHeight;
          const target = h > 0 && h < 120 ? Math.max(0, node.offsetTop - 8) : Math.max(0, node.offsetTop - h * (h < 150 ? 0.5 : 0.36) + node.offsetHeight * 0.5);
          sc.scrollTop = target;
        }
      }
    });
    await page.waitForTimeout(150);
    const lyr320 = await page.evaluate(() => {
      const strip = document.querySelector(".stage-strip")?.getBoundingClientRect();
      const lyr = document.querySelector(".stage-lyrics-layer")?.getBoundingClientRect();
      const act = document.querySelector(".lyr-line.is-active")?.getBoundingClientRect();
      const bar = document.querySelector("#live-bar")?.getBoundingClientRect();
      const slot = document.querySelector(".stage-player-slot")?.getBoundingClientRect();
      const barTop = bar ? bar.top : 568;
      return {
        mode: document.querySelector(".stage-frame")?.dataset.stageMode,
        stripVis: Boolean(strip && strip.height > 20 && strip.top >= 0 && strip.bottom <= barTop),
        panelAboveBar: Boolean(lyr && lyr.height >= 48 && lyr.bottom <= barTop + 1),
        actWholeAboveBar: Boolean(act && act.height > 10 && lyr && act.top >= lyr.top - 1 && act.bottom <= Math.min(lyr.bottom, barTop) + 1),
        slotIs16x9: Boolean(slot && slot.height >= 170 && Math.abs(slot.width / slot.height / (16 / 9) - 1) <= 0.03),
        slotSize: slot ? `${Math.round(slot.width)}x${Math.round(slot.height)}` : null,
        lyrRect: lyr ? [Math.round(lyr.top), Math.round(lyr.bottom), Math.round(lyr.height)] : null,
        actRect: act ? [Math.round(act.top), Math.round(act.bottom)] : null,
        barTop: Math.round(barTop),
      };
    });
    check(
      lyr320.stripVis && lyr320.panelAboveBar && lyr320.actWholeAboveBar && lyr320.slotIs16x9,
      `320x568 Lyrics keeps 16:9 video, mode switch, whole lyrics panel, and entire sung line above bottom bar (${JSON.stringify(lyr320)})`,
    );
  });

  // 4. Room Aurora mode
  await runSweep("room Aurora", async (page) => {
    await page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".now-track", { timeout: 12000 });
    await page.click('.stage-mode-btn[data-mode="visualizer"]');
    await page.evaluate(() => {
      const p = document.querySelector(".tap-sound-pill");
      if (p) p.hidden = false;
    });
  });

  // 5. Connection lost state (honest amber banner with Retry now + Back to rooms + dimmed bar)
  await runSweep("room lost state", async (page) => {
    await page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".now-track", { timeout: 12000 });
    await page.click('.stage-mode-btn[data-mode="video"]');
    await page.click('.stage-mode-btn[data-mode="lyrics"]');
    await page.waitForSelector(".lyr-line", { timeout: 8000 });
    await page.evaluate(() => {
      document.body.classList.add("is-lost");
      const b = document.querySelector(".reconnect-banner");
      if (b) {
        b.hidden = false;
        const copy = b.querySelector(".reconnect-copy");
        if (copy) copy.textContent = "Connection lost.";
        for (const btn of b.querySelectorAll("button")) btn.hidden = false;
        const acts = b.querySelector(".reconnect-actions");
        if (acts) acts.hidden = false;
      }
    });
    // Verify 320x568 lost state keeps the lyrics panel and sung line on screen above the bar!
    await page.setViewportSize({ width: 320, height: 568 });
    await page.waitForTimeout(300);
    const lost320 = await page.evaluate(() => {
      const lyr = document.querySelector(".stage-lyrics-layer")?.getBoundingClientRect();
      const act = (document.querySelector(".lyr-line.is-active") || document.querySelector(".lyr-line"))?.getBoundingClientRect();
      const bar = document.querySelector("#live-bar")?.getBoundingClientRect();
      const barTop = bar ? bar.top : 568;
      return {
        panelOnScreen: Boolean(lyr && lyr.height >= 40 && lyr.top < barTop - 20 && lyr.bottom <= barTop + 1),
        actAboveBar: Boolean(act && act.height > 10 && lyr && act.top >= lyr.top - 1 && act.bottom <= Math.min(lyr.bottom, barTop) + 1),
        lyrRect: lyr ? [Math.round(lyr.top), Math.round(lyr.bottom), Math.round(lyr.height)] : null,
        actRect: act ? [Math.round(act.top), Math.round(act.bottom)] : null,
        barTop: Math.round(barTop),
      };
    });
    check(
      lost320.panelOnScreen && lost320.actAboveBar,
      `320x568 lost state keeps lyrics panel and sung line above bottom bar (${JSON.stringify(lost320)})`,
    );
  });

  // 6. Mode switch height consistency across Sync, Lyrics, and Aurora at key widths
  {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 720 } });
    await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
    await ctx.route(/\/api\/lyrics/, (r) => r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(SYNCED_LYRICS) }));
    const page = await ctx.newPage();
    await page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await page.waitForSelector(".now-track", { timeout: 12000 });
    const mismatches = [];
    for (const [w, h] of [[320, 568], [390, 844], [768, 1024], [1280, 720], [1920, 1080]]) {
      await page.setViewportSize({ width: w, height: h });
      const heights = {};
      for (const mode of ["video", "lyrics", "visualizer"]) {
        await page.click(`.stage-mode-btn[data-mode="${mode}"]`);
        await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
        heights[mode] = await page.evaluate(() => Math.round(document.querySelector(".stage-modes")?.getBoundingClientRect().height || 0));
      }
      const vals = Object.values(heights);
      if (Math.min(...vals) <= 0 || Math.max(...vals) - Math.min(...vals) > 2) {
        mismatches.push({ w, heights });
      }
    }
    check(mismatches.length === 0, `mode switch frame keeps equal height across Sync, Lyrics, Aurora at all 5 sizes${mismatches.length ? ` -> ${JSON.stringify(mismatches)}` : ""}`);
    await ctx.close();
  }

  // 7. Host view (with a guest joined so People has Co-host/Mute/Ban buttons, plus host menu open & closed!)
  {
    const guestCtx = await browser.newContext({ viewport: { width: 1280, height: 720 } });
    await guestCtx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
    await guestCtx.route(/\/api\/lyrics/, (r) => r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(SYNCED_LYRICS) }));
    const guestPage = await guestCtx.newPage();
    await guestPage.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await guestPage.waitForSelector(".now-track", { timeout: 12000 });
    await seedPage.waitForTimeout(400);

    const hostFails = [];
    for (const [w, h] of [[320, 568], [390, 844], [768, 1024], [1280, 720], [1920, 1080]]) {
      await seedPage.setViewportSize({ width: w, height: h });
      if (w >= 768) {
        await seedPage.click('button[role="tab"][data-tab="people"]');
      }
      await seedPage.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      // Check closed menu first
      const closedIssues = await seedPage.evaluate(AUDIT_JS, w);
      if (closedIssues.length) hostFails.push({ w, state: "menu-closed", issues: closedIssues });
      // Open host menu and wait past the 60ms focusin kb sync timer
      await seedPage.click(".more-open");
      await seedPage.waitForTimeout(140);
      const openIssues = await seedPage.evaluate(AUDIT_JS, w);
      if (openIssues.length) hostFails.push({ w, state: "menu-open", issues: openIssues });
      // Close host menu again and verify bar stays present
      await seedPage.click(".more-open");
      await seedPage.waitForTimeout(100);
      const afterCloseIssues = await seedPage.evaluate(AUDIT_JS, w);
      if (afterCloseIssues.length) hostFails.push({ w, state: "after-close", issues: afterCloseIssues });
      // Also check open theme menu at 320px (no 4px edge trim)
      if (w === 320) {
        await seedPage.click(".theme-menu summary");
        await seedPage.waitForTimeout(80);
        const themeIssues = await seedPage.evaluate(AUDIT_JS, w);
        if (themeIssues.length) hostFails.push({ w, state: "theme-menu-open", issues: themeIssues });
        await seedPage.click(".theme-menu summary");
      }
    }
    check(hostFails.length === 0, `host view (People tab + menu open/closed) passes all invariants at all 5 sizes${hostFails.length ? ` -> ${JSON.stringify(hostFails.slice(0, 4))}` : ""}`);

    // 8. 320x568 Queue sheet: first queued song sits 100% whole inside the sheet (not sliced by bottom edge)
    await seedPage.setViewportSize({ width: 320, height: 568 });
    await seedPage.waitForTimeout(200);
    await seedPage.click('.phone-btn[data-tab="queue"]');
    await seedPage.waitForTimeout(200);
    const q320 = await seedPage.evaluate(() => {
      const side = document.querySelector(".side")?.getBoundingClientRect();
      const list = document.querySelector("#panel-queue .queue-list")?.getBoundingClientRect();
      const item = document.querySelector("#panel-queue .queue-item")?.getBoundingClientRect();
      return {
        whole: Boolean(side && list && item && item.height >= 36 && item.top >= list.top - 1 && item.bottom <= Math.min(list.bottom, side.bottom) + 1),
        itemH: item ? Math.round(item.height) : 0,
        itemBot: item ? Math.round(item.bottom) : 0,
        listH: list ? Math.round(list.height) : 0,
        sideBot: side ? Math.round(side.bottom) : 0,
      };
    });
    check(q320.whole, `320x568 Queue sheet shows first queued song whole inside sheet (${JSON.stringify(q320)})`);
    await seedPage.keyboard.press("Escape");

    await guestCtx.close();
  }

  await seedCtx.close();
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}

console.log(`\nwidth sweep: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
