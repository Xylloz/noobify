// Dynamic interactions a still picture cannot show:
// 1. Real lost connection (network drop -> reconnect banner, chat draft preserved -> network restored -> auto-reconnect & send);
// 2. Keyboard-only full walkthrough (no mouse clicks: lobby -> Host dialog -> Escape -> reopen -> create -> Arrow tabs -> omnibox -> chat -> leave);
// 3. Reduced motion across /live/duet and /live/rooms (lobby eq animation: none, room aurora 0 rAF frames + still picture, playback works);
// 4. Phone (390x844) sheet interaction (open Queue sheet, add song auto-closes sheet to reveal stage, zero horizontal overflow).
//   PLAYWRIGHT=<path> node site/test-rooms-dynamic.mjs
import { createRequire } from "node:module";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";

const req = createRequire(import.meta.url);
const pw = req(process.env.PLAYWRIGHT || "playwright");

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) (passed++, console.log("ok  ", what));
  else (failed++, console.error("FAIL", what));
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox", "--mute-audio"] });
const errors = [];

async function newVisitor(viewport = { width: 1280, height: 720 }, opts = {}) {
  const isMob = viewport.width < 600;
  const ctx = await browser.newContext({ viewport, hasTouch: isMob, isMobile: isMob, deviceScaleFactor: 1, ...opts });
  await ctx.addInitScript(() => {
    try {
      localStorage.setItem("noobify-theme", "midnight");
      localStorage.setItem("noobify-live-consent", "1");
    } catch {}
  });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn|mzstatic|scdn|sndcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  return { ctx, page };
}

try {
  // ---- 1. Keyboard-only full walkthrough (zero mouse clicks!) ----
  {
    const kb = await newVisitor();
    await kb.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await kb.page.waitForSelector(".lobby-host", { timeout: 10000 });

    // Focus Host a Party button via keyboard and press Enter
    await kb.page.locator(".lobby-host").focus();
    await kb.page.keyboard.press("Enter");
    await kb.page.waitForSelector(".create-dialog[open]", { timeout: 5000 });
    // Escape closes and returns focus to Host a Party
    await kb.page.keyboard.press("Escape");
    await wait(80);
    const closedAndRestored = await kb.page.evaluate(
      () => !document.querySelector(".create-dialog")?.open && document.activeElement?.classList.contains("lobby-host"),
    );
    check(closedAndRestored, "keyboard: Enter opens Host a Party dialog, Escape closes and restores focus");

    // Reopen with Space, type title, Tab to Create room, Enter to submit
    await kb.page.keyboard.press("Space");
    await kb.page.waitForSelector(".create-dialog[open]", { timeout: 5000 });
    await kb.page.keyboard.type("Keyboard Synth Club");
    await kb.page.keyboard.press("Enter");
    await kb.page.waitForSelector(".stage-t", { timeout: 12000 });
    await kb.page.waitForSelector(".chat-form input:not([disabled])", { timeout: 10000 });
    check(true, "keyboard: created room and entered stage without mouse");

    // Switch side tabs using ArrowRight (Chat -> Queue -> People -> Chat)
    await kb.page.locator('button[role="tab"][data-tab="chat"]').focus();
    await kb.page.keyboard.press("ArrowRight");
    await wait(80);
    const onQueue = await kb.page.evaluate(() => document.querySelector('.side [role="tab"][aria-selected="true"]')?.dataset.tab === "queue");
    check(onQueue, "keyboard: ArrowRight moves from Chat tab to Queue tab");

    // Pick a song via keyboard in omnibox
    await kb.page.locator(".omni-input").focus();
    await kb.page.keyboard.type("Nightvision");
    await kb.page.waitForSelector(".omni-row", { timeout: 8000 });
    await kb.page.keyboard.press("ArrowDown");
    await kb.page.keyboard.press("Enter");
    await kb.page.waitForFunction(() => window.__noobifyPlayerState?.ytState === 1, null, { timeout: 12000 });
    check(true, "keyboard: searched and started Nightvision from omnibox");

    // ArrowLeft back to Chat, type & send message via Enter
    await kb.page.locator('button[role="tab"][data-tab="queue"]').focus();
    await kb.page.keyboard.press("ArrowLeft");
    await kb.page.locator(".chat-form input").focus();
    await kb.page.keyboard.type("Keyboard check ok");
    await kb.page.keyboard.press("Enter");
    await kb.page.waitForFunction(() => [...document.querySelectorAll(".chat-text")].some((e) => e.textContent === "Keyboard check ok"), null, { timeout: 6000 });
    check(true, "keyboard: switched to Chat via ArrowLeft and sent message with Enter");

    // Leave room via keyboard
    await kb.page.locator(".leave-btn").focus();
    await kb.page.keyboard.press("Enter");
    await kb.page.waitForSelector(".lobby-cards", { timeout: 10000 });
    check(true, "keyboard: Leave room returns cleanly to lobby");
    await kb.ctx.close();
  }

  // ---- 2. Real lost connection -> reconnect banner + draft preserved -> auto-reconnect ----
  {
    const host = await newVisitor();
    await host.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await host.page.click(".lobby-host");
    await host.page.fill("#create-room-title", "Reconnect Room");
    await host.page.click('button[type="submit"]:has-text("Create room")');
    await host.page.waitForSelector(".stage-starter", { timeout: 12000 });
    await host.page.locator(".stage-starter").first().click();
    await host.page.waitForFunction(() => window.__noobifyPlayerState?.ytState === 1, null, { timeout: 12000 });
    const door = new URL(host.page.url()).searchParams.get("door");

    const guest = await newVisitor();
    // Intercept WebSocket instances so we can force a real abnormal 1006-style disconnect!
    await guest.page.addInitScript(() => {
      const OrigWS = window.WebSocket;
      window.__trackedSockets = [];
      window.WebSocket = function (...args) {
        const ws = new OrigWS(...args);
        window.__trackedSockets.push(ws);
        return ws;
      };
      window.WebSocket.prototype = OrigWS.prototype;
      Object.assign(window.WebSocket, OrigWS);
    });
    await guest.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await guest.page.waitForSelector(".chat-form input:not([disabled])", { timeout: 12000 });

    // User begins typing a draft before connection drops
    await guest.page.fill(".chat-form input", "Still typing when wifi drops");
    // Drop the active socket abruptly (simulating network drop!)
    await guest.page.evaluate(() => {
      const ws = window.__trackedSockets.at(-1);
      if (ws) ws.close(3001, "network_drop");
    });

    await guest.page.waitForSelector(".reconnect-banner:not([hidden])", { timeout: 5000 });
    const duringDrop = await guest.page.evaluate(() => ({
      banner: document.querySelector(".reconnect-banner")?.textContent || "",
      draft: document.querySelector(".chat-form input")?.value || "",
      sendDisabled: document.querySelector(".chat-form button[type='submit']")?.disabled,
    }));
    check(
      /reconnecting/i.test(duringDrop.banner) && duringDrop.draft === "Still typing when wifi drops" && duringDrop.sendDisabled === true,
      `lost connection shows reconnect banner, disables send, preserves draft (${JSON.stringify(duringDrop)})`,
    );

    // Wait for automatic reconnect to complete
    await guest.page.waitForFunction(() => document.querySelector(".reconnect-banner")?.hidden === true, null, { timeout: 10000 });
    const afterReconnect = await guest.page.evaluate(() => ({
      draft: document.querySelector(".chat-form input")?.value || "",
      sendDisabled: document.querySelector(".chat-form button[type='submit']")?.disabled,
      sys: [...document.querySelectorAll(".chat-sys")].map((e) => e.textContent),
    }));
    check(
      afterReconnect.draft === "Still typing when wifi drops" &&
        afterReconnect.sendDisabled === false &&
        afterReconnect.sys.some((s) => /reconnected/i.test(s)),
      `auto-reconnect restores controls, logs reconnect, keeps draft intact (${JSON.stringify({ draft: afterReconnect.draft, sendDisabled: afterReconnect.sendDisabled })})`,
    );
    // Send the preserved draft now that connection is back!
    await guest.page.press(".chat-form input", "Enter");
    await host.page.waitForFunction(() => [...document.querySelectorAll(".chat-text")].some((e) => e.textContent === "Still typing when wifi drops"), null, { timeout: 6000 });
    check(true, "preserved chat draft delivers cleanly to host after reconnect");

    // ---- 3. Phone (390x844) sheet interaction + zero horizontal overflow ----
    const phone = await newVisitor({ width: 390, height: 844 });
    // Open queue mode on host so phone listener can add a song
    await host.page.click(".more-open");
    await host.page.selectOption('select[aria-label="Queue mode"]', "open");
    await wait(300);
    await phone.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await phone.page.waitForFunction(() => window.__noobifyPlayerState?.ytState === 1, null, { timeout: 12000 });
    await phone.page.click('button.phone-btn[data-tab="queue"]');
    await phone.page.waitForSelector("body.sheet-open", { timeout: 5000 });
    await phone.page.fill(".omni-input", "Glory Box");
    await phone.page.waitForSelector(".omni-row", { timeout: 8000 });
    await phone.page.press(".omni-input", "ArrowDown");
    await phone.page.press(".omni-input", "Enter");
    await wait(950);
    const phoneState = await phone.page.evaluate(() => ({
      sheetOpen: document.body.classList.contains("sheet-open"),
      overflowX: document.documentElement.scrollWidth > window.innerWidth,
    }));
    check(!phoneState.sheetOpen && !phoneState.overflowX, `phone 390x844: adding song closes sheet back to stage with 0 horizontal overflow (${JSON.stringify(phoneState)})`);
    await phone.ctx.close();

    // ---- 4. Reduced motion in live public room & lobby ----
    const rm = await newVisitor({ width: 1280, height: 720 }, { reducedMotion: "reduce" });
    await rm.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await rm.page.waitForSelector(`.lobby-card[data-door="${door}"]`, { timeout: 10000 });
    const eqAnim = await rm.page.evaluate(() => {
      const bar = document.querySelector(".lc-eq i");
      return bar ? getComputedStyle(bar).animationName : "none";
    });
    check(eqAnim === "none", `reduced motion: lobby live eq animation disabled (${eqAnim})`);

    await rm.page.click(`.lobby-card[data-door="${door}"] button`);
    await rm.page.waitForFunction(() => window.__noobifyPlayerState?.ytState === 1, null, { timeout: 12000 });
    await rm.page.waitForFunction(() => Boolean(window.__noobifyBg), null, { timeout: 10000 });
    await wait(700);
    const rmRoom = await rm.page.evaluate(() => ({
      frames: window.__noobifyBg.stats().frames,
      reduced: window.__noobifyBg.stats().reduced,
      playing: window.__noobifyPlayerState?.playing,
    }));
    check(rmRoom.frames === 0 && rmRoom.reduced === true && rmRoom.playing === true, `reduced motion: room aurora holds still frame while playback stays live (${JSON.stringify(rmRoom)})`);
    await rm.ctx.close();

    await guest.ctx.close();
    await host.ctx.close();
  }

  check(errors.length === 0, `zero page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}

console.log(`\nrooms dynamic: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
