// Public party rooms end-to-end UX test across multiple browser contexts:
// - Lobby shows live track/artist & listener count;
// - Click-to-join starts unmuted quickly (measures join-to-first-sound);
// - Browser-blocked autoplay falls back cleanly to muted + Tap for sound -> 1 tap unlocks;
// - Host-picks mode disables false-affordance add/skip for listeners and unlocks live on mode change;
// - Queue add, Vote to skip, Chat, Leave, Come back, and text-only XSS safety;
// - Host leaving a host-picks room opens the queue & notifies listeners;
// - Video refused by YouTube shows recovery actions and advances on majority/staff refusal;
// - Full room & Room gone show actionable recovery (Quick Join / Host a party);
// - Connection drop + stale tab waking after hours auto-recovers;
// - Keyboard dialog Escape focus restore & screen reader announcements.
//   PLAYWRIGHT=<path> node site/test-rooms-ux.mjs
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

// Mock YT that simulates blocked unmuted autoplay (stays cued state=5 until muted!)
const BLOCKED_AUTOPLAY_MOCK_YT = `
window.YT = {
  PlayerState: { UNSTARTED: -1, ENDED: 0, PLAYING: 1, PAUSED: 2, BUFFERING: 3, CUED: 5 },
  Player: function (el, opts) {
    this._id = opts.videoId || "";
    this._muted = false;
    this._vol = 80;
    this._t = Number(opts.playerVars?.start) || 0;
    this._st = 5;
    this._ev = opts.events || {};
    const f = document.createElement("iframe");
    f.src = "about:blank";
    f.style.width = "100%";
    f.style.height = "100%";
    el.appendChild(f);
    window.__lastMockYt = this;
    setTimeout(() => { this._ev.onReady?.({ target: this }); }, 20);
  }
};
window.YT.Player.prototype = {
  setVolume(v) { this._vol = v; },
  mute() { this._muted = true; },
  unMute() { this._muted = false; },
  isMuted() { return this._muted; },
  setSize() {},
  getCurrentTime() { return this._t; },
  getDuration() { return 180; },
  getVideoData() { return { video_id: this._id, title: "T", author: "A" }; },
  getPlayerState() { return this._st; },
  seekTo(s) { this._t = Number(s) || 0; },
  playVideo() {
    // Refuse unmuted autoplay until user unlocks or player mutes
    if (!this._muted && !window.__userUnlocked) {
      this._st = 5;
      this._ev.onStateChange?.({ data: 5, target: this });
      return;
    }
    this._st = 1;
    this._ev.onStateChange?.({ data: 1, target: this });
  },
  pauseVideo() { this._st = 2; this._ev.onStateChange?.({ data: 2, target: this }); },
  loadVideoById(a) { this._id = typeof a === "string" ? a : a.videoId; this._t = Number(a?.startSeconds) || 0; this.playVideo(); },
  cueVideoById(a) { this._id = typeof a === "string" ? a : a.videoId; this._t = Number(a?.startSeconds) || 0; this._st = 5; },
  destroy() {},
};
if (typeof window.onYouTubeIframeAPIReady === "function") setTimeout(() => window.onYouTubeIframeAPIReady(), 5);
`;

const stack = await startStack();
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox", "--mute-audio"] });
const errors = [];

async function newVisitor(viewport = { width: 1280, height: 720 }, { mockYt = MOCK_YT } = {}) {
  const isMob = viewport.width < 600;
  const ctx = await browser.newContext({ viewport, hasTouch: isMob, isMobile: isMob, deviceScaleFactor: 1 });
  await ctx.addInitScript(() => {
    try {
      localStorage.setItem("noobify-theme", "midnight");
      localStorage.setItem("noobify-live-consent", "1");
    } catch {}
  });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: mockYt }));
  await ctx.route(/(ytimg|dzcdn|mzstatic|scdn|sndcdn)\.[a-z]+\//, (r) => r.abort());
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  return { ctx, page };
}

try {
  // ---- 1. Host creates room (XSS-safe title), plays song, lobby shows playing track at once ----
  const host = await newVisitor();
  await host.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
  await host.page.waitForSelector(".lobby-host", { timeout: 10000 });

  // Keyboard dialog test: open Host a Party, press Escape -> closes & restores focus to .lobby-host
  await host.page.click(".lobby-host");
  await host.page.waitForSelector("#create-room-title", { state: "visible" });
  await host.page.keyboard.press("Escape");
  await wait(100);
  const focusBack = await host.page.evaluate(() => document.activeElement?.classList.contains("lobby-host") && !document.querySelector(".create-dialog")?.open);
  check(focusBack, "Escape closes Host a Party dialog and restores focus");

  await host.page.click(".lobby-host");
  await host.page.fill("#create-room-title", "Friday <img src=x> Synth");
  await host.page.selectOption("#create-room-vibe", "club");
  await host.page.fill("#room-user-name", "Alex");
  await host.page.click('button[type="submit"]:has-text("Create room")');
  await host.page.waitForSelector(".stage-starter", { timeout: 12000 });
  await host.page.locator(".stage-starter").first().click();
  await host.page.waitForFunction(() => window.__noobifyPlayerState?.ytState === 1, null, { timeout: 12000 });
  const door = new URL(host.page.url()).searchParams.get("door");

  // Wait past 5s directory list cache? No: directory hasn't been fetched yet, so first GET /api/rooms gets fresh heartbeat immediately!
  const l1 = await newVisitor();
  await l1.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
  await l1.page.waitForSelector(`.lobby-card[data-door="${door}"]`, { timeout: 10000 });
  const card = await l1.page.evaluate((d) => {
    const c = document.querySelector(`.lobby-card[data-door="${d}"]`);
    return {
      name: c?.querySelector(".lc-name")?.textContent,
      song: c?.querySelector(".lc-song")?.textContent,
      injectedImgs: c?.querySelectorAll(".lc-name img").length ?? 0,
    };
  }, door);
  check(
    card.song?.includes("Nightvision") && card.song?.includes("Daft Punk") && card.injectedImgs === 0,
    `lobby immediately shows playing track & escapes HTML (${JSON.stringify(card)})`,
  );

  // ---- 2. Click-to-join starts UNMUTED quickly (measure join-to-first-sound) ----
  const t0 = Date.now();
  await l1.page.click(`.lobby-card[data-door="${door}"] button`);
  await l1.page.waitForFunction(() => window.__noobifyPlayerState?.ytState === 1, null, { timeout: 12000 });
  const joinToPlayMs = Date.now() - t0;
  await wait(900);
  const joinState = await l1.page.evaluate(() => ({
    st: window.__noobifyPlayerState,
    tapVisible: !document.querySelector(".tap-sound-pill")?.hidden,
  }));
  check(
    joinState.st?.muted === false && joinState.st?.autoplayBlocked === false && !joinState.tapVisible,
    `click-to-join plays unmuted immediately (${joinToPlayMs} ms, muted=${joinState.st?.muted}, tapVisible=${joinState.tapVisible})`,
  );

  // ---- 3. Honest Host-picks mode -> unlocks live when host switches to Anyone can add ----
  await l1.page.click('button[role="tab"][data-tab="queue"]');
  await wait(150);
  const hostDjUi = await l1.page.evaluate(() => ({
    omniDisabled: document.querySelector(".omni-input")?.disabled,
    skipDisabled: document.querySelector(".skip-btn")?.disabled,
    modeNote: document.querySelector(".queue-mode-note")?.textContent || "",
  }));
  check(
    hostDjUi.omniDisabled === true && hostDjUi.skipDisabled === true && /host picks/i.test(hostDjUi.modeNote),
    `Host picks mode disables listener add/skip honestly (${JSON.stringify(hostDjUi)})`,
  );

  // Host switches mode to open -> Listener unlocks live!
  await host.page.click(".more-open");
  await host.page.selectOption('select[aria-label="Queue mode"]', "open");
  await wait(400);
  const openUi = await l1.page.evaluate(() => ({
    omniDisabled: document.querySelector(".omni-input")?.disabled,
    skipDisabled: document.querySelector(".skip-btn")?.disabled,
  }));
  check(openUi.omniDisabled === false && openUi.skipDisabled === false, `switching to Anyone can add unlocks listener queue & skip live (${JSON.stringify(openUi)})`);

  // Listener adds a song to queue, then a 3rd listener joins so vote-to-skip needs 2/3 votes!
  await l1.page.fill(".omni-input", "Porcelain");
  await l1.page.waitForSelector(".omni-row", { timeout: 8000 });
  await l1.page.press(".omni-input", "ArrowDown");
  await l1.page.press(".omni-input", "Enter");
  await l1.page.waitForSelector(".queue-item", { timeout: 8000 });
  check((await host.page.locator(".queue-item").count()) >= 1, "listener song appears in host queue");

  const l2 = await newVisitor();
  await l2.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
  await l2.page.waitForSelector(".stage-t", { timeout: 10000 });
  await wait(400);

  // With 3 listeners, 1 vote shows live (1/2) count; when l2 leaves (2 left), 1/1 skips cleanly to Porcelain!
  await l1.page.click(".skip-btn");
  await l1.page.waitForFunction(() => /1\/2/.test(document.querySelector(".skip-btn")?.textContent || ""), null, { timeout: 6000 });
  check(true, `vote to skip shows live vote count (${await l1.page.locator(".skip-btn").textContent()})`);
  await l2.ctx.close();
  await l1.page.waitForFunction(() => document.querySelector(".now-track")?.textContent?.includes("Porcelain"), null, { timeout: 8000 });
  check(true, "vote to skip advances cleanly to queued song (Porcelain)");

  await l1.page.click('button[role="tab"][data-tab="chat"]');
  await l1.page.fill(".chat-form input", "Hello <b>room</b> & friends!");
  await l1.page.press(".chat-form input", "Enter");
  await wait(300);
  const chatCheck = await host.page.evaluate(() => ({
    text: [...document.querySelectorAll(".chat-text")].map((e) => e.textContent).join(" "),
    boldTags: document.querySelectorAll(".chat-text b").length,
  }));
  check(chatCheck.text.includes("Hello") && chatCheck.text.includes("friends!") && chatCheck.boldTags === 0, `chat displays untrusted strings as text only (${JSON.stringify(chatCheck)})`);

  // ---- 4. Host leaves a host-dj room -> after 5s grace listener notified & queue opens ----
  if (!(await host.page.locator('select[aria-label="Queue mode"]').isVisible())) {
    await host.page.click(".more-open");
  }
  await host.page.selectOption('select[aria-label="Queue mode"]', "host-dj");
  await wait(300);
  await host.page.click(".leave-btn");
  await host.page.waitForSelector(".lobby-cards", { timeout: 10000 });
  await l1.page.waitForSelector('.chat-sys:has-text("stepped away")', { timeout: 10000 });
  const afterHostLeave = await l1.page.evaluate(() => ({
    sys: [...document.querySelectorAll(".chat-sys")].map((e) => e.textContent).join(" | "),
    omniDisabled: document.querySelector(".omni-input")?.disabled,
    facts: [...document.querySelectorAll(".fact-item")].map((e) => e.textContent).join(" | "),
  }));
  check(
    /stepped away/i.test(afterHostLeave.sys) && afterHostLeave.omniDisabled === false,
    `host leaving host-dj room notifies listener after grace and unlocks queue (${JSON.stringify(afterHostLeave)})`,
  );

  // ---- 5. M6: First-click audio refused by browser -> falls back to muted + Tap for sound -> 1 tap unlocks ----
  {
    const blocked = await newVisitor({ width: 390, height: 844 }, { mockYt: BLOCKED_AUTOPLAY_MOCK_YT });
    // Join by clicking the lobby Join button (withSound: true, first-click audio path) so M6 is exercised directly!
    await blocked.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await blocked.page.waitForSelector(`.lobby-card[data-door="${door}"] button`, { timeout: 10000 });
    await blocked.page.click(`.lobby-card[data-door="${door}"] button`);
    await blocked.page.waitForSelector(".stage-t", { timeout: 12000 });
    await blocked.page.waitForSelector(".tap-sound-pill:not([hidden])", { timeout: 6000 });
    const beforeTap = await blocked.page.evaluate(() => {
      const pill = document.querySelector(".tap-sound-pill");
      const label = pill?.querySelector("span");
      return {
        st: window.__noobifyPlayerState,
        labelVisible: Boolean(label && getComputedStyle(label).display !== "none" && label.getBoundingClientRect().width > 30),
        labelText: label?.textContent || "",
      };
    });
    await blocked.page.evaluate(() => (window.__userUnlocked = true));
    await blocked.page.click(".tap-sound-pill");
    await wait(200);
    const afterTap = await blocked.page.evaluate(() => ({
      st: window.__noobifyPlayerState,
      tapHidden: document.querySelector(".tap-sound-pill")?.hidden,
    }));
    check(
      beforeTap.st?.autoplayBlocked === true && beforeTap.labelVisible && /Tap for sound/i.test(beforeTap.labelText) && afterTap.st?.muted === false && afterTap.tapHidden === true,
      `M6: first-click sound refused shows Tap for sound in words on phone and single tap unlocks (${JSON.stringify({ before: beforeTap.st?.autoplayBlocked, labelVisible: beforeTap.labelVisible, afterMuted: afterTap.st?.muted, tapHidden: afterTap.tapHidden })})`,
    );
    await blocked.ctx.close();

    // 320x568 room bar: full song title (not "Ni."), Tap for sound in words, 0 overflow; 768px progress bar >= 160px; 1280px no duplicate dock-pills
    const bar320 = await newVisitor({ width: 320, height: 568 }, { mockYt: BLOCKED_AUTOPLAY_MOCK_YT });
    await bar320.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await bar320.page.waitForSelector(".tap-sound-pill:not([hidden])", { timeout: 6000 });
    const m320 = await bar320.page.evaluate(() => {
      const title = document.querySelector(".now-track");
      const pill = document.querySelector(".tap-sound-pill");
      const span = pill?.querySelector("span");
      const tr = title?.getBoundingClientRect();
      const pr = pill?.getBoundingClientRect();
      return {
        titleW: Math.round(tr?.width || 0),
        clipped: title ? title.scrollWidth > title.clientWidth + 1 : true,
        tapTextVisible: Boolean(span && getComputedStyle(span).display !== "none" && span.getBoundingClientRect().width > 30),
        tapInView: Boolean(pr && pr.right <= 320),
        overflowX: document.documentElement.scrollWidth > 320,
      };
    });
    check(
      m320.titleW >= 180 && !m320.clipped && m320.tapTextVisible && m320.tapInView && !m320.overflowX,
      `320x568 room bar shows full title + Tap for sound words with 0 overflow (${JSON.stringify(m320)})`,
    );
    await bar320.ctx.close();

    const bar768 = await newVisitor({ width: 768, height: 1024 });
    await bar768.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await bar768.page.waitForSelector(".progress-bar", { timeout: 10000 });
    const progW = await bar768.page.evaluate(() => Math.round(document.querySelector(".progress-bar").getBoundingClientRect().width));
    check(progW >= 160, `768x1024 bottom bar gives progress bar generous width (${progW}px >= 160px)`);
    await bar768.ctx.close();
  }

  // ---- 6. Video refused by YouTube -> fallback card shows recovery buttons ----
  {
    await l1.page.evaluate(() => {
      // Trigger embed error 150 on active player
      const st = window.__noobifyPlayerState;
      window.__noobifyPlayerRef?._onYtError?.({ data: 150 }, window.__noobifyPlayerRef?.now?.track);
    });
    // Also verify via direct mock refusal in a fresh room
    const host2 = await newVisitor();
    await host2.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await host2.page.click(".lobby-host");
    await host2.page.fill("#create-room-title", "Refusal Test Room");
    await host2.page.click('button[type="submit"]:has-text("Create room")');
    await host2.page.waitForSelector(".stage-starter", { timeout: 12000 });
    await host2.page.locator(".stage-starter").first().click();
    await host2.page.waitForFunction(() => window.__noobifyPlayerState?.ytState === 1, null, { timeout: 12000 });
    // Now queue a second track, then fire onError(150) on a mock player with refusal
    const refuseMock = MOCK_YT.replace("opts.events?.onReady?.();", "opts.events?.onReady?.(); setTimeout(() => opts.events?.onError?.({ data: 150 }), 40);");
    const refVisitor = await newVisitor({ width: 1280, height: 720 }, { mockYt: refuseMock });
    const door2 = new URL(host2.page.url()).searchParams.get("door");
    await refVisitor.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door2)}`, { waitUntil: "domcontentloaded" });
    await refVisitor.page.waitForFunction(() => window.__noobifyPlayerState?.ytError === 150, null, { timeout: 12000 });
    const fb = await refVisitor.page.evaluate(() => ({
      text: document.querySelector(".player-fallback")?.textContent || "",
      btns: [...document.querySelectorAll(".player-fallback button")].map((b) => b.textContent),
    }));
    check(
      /blocked embedding/i.test(fb.text) && fb.btns.some((b) => /desktop/i.test(b)),
      `YouTube embed refusal fallback offers recovery actions (${JSON.stringify(fb.btns)})`,
    );
    await refVisitor.ctx.close();
    await host2.ctx.close();
  }

  // ---- 7. Room gone & Full room recovery actions + 320x568 bounds & first-screen card ----
  {
    const gone = await newVisitor({ width: 320, height: 568 });
    await gone.page.goto(`${stack.site}/live/rooms?door=pub_nonexistent9999`, { waitUntil: "domcontentloaded" });
    await gone.page.waitForSelector(".recovery-bar:not([hidden])", { timeout: 10000 });
    await gone.page.waitForSelector(".lobby-card", { timeout: 10000 });
    const rec320 = await gone.page.evaluate(() => {
      const bar = document.querySelector(".recovery-bar").getBoundingClientRect();
      const btns = [...document.querySelectorAll(".recovery-bar button")];
      const inside = btns.every((b) => {
        const r = b.getBoundingClientRect();
        return r.left >= bar.left - 1 && r.right <= bar.right + 1 && r.right <= 320;
      });
      return { btns: btns.map((b) => b.getAttribute("aria-label") || b.textContent), inside, barRight: Math.round(bar.right) };
    });
    check(
      rec320.btns.length === 2 && rec320.btns.some((t) => /quick join/i.test(t)) && rec320.btns.some((t) => /dismiss/i.test(t)) && rec320.inside,
      `320x568 room gone recovery bar has Quick Join + Dismiss inside banner (${JSON.stringify(rec320)})`,
    );
    await gone.page.click(".recovery-close");
    const dismissed = await gone.page.evaluate(() => document.querySelector(".recovery-bar")?.hidden === true);
    check(dismissed, "recovery bar Dismiss button hides the notice");
    await gone.ctx.close();

    // 768x1024 header: staging badge shrinks to dot and "Get the app" stays inside viewport
    const tab768 = await newVisitor({ width: 768, height: 1024 });
    await tab768.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await tab768.page.waitForSelector(".lobby-card", { timeout: 10000 });
    const hdr768 = await tab768.page.evaluate(() => {
      const dl = document.querySelector(".top .dl")?.getBoundingClientRect();
      const stText = document.querySelector(".staging-banner .staging-text");
      const stHidden = !stText || getComputedStyle(stText).display === "none";
      return { dlRight: dl ? Math.round(dl.right) : 0, dlWidth: dl ? Math.round(dl.width) : 0, stHidden };
    });
    check(
      hdr768.dlWidth > 40 && hdr768.dlRight <= 768 && hdr768.stHidden,
      `768x1024 header keeps Get the app inside viewport and shrinks preview badge to dot (${JSON.stringify(hdr768)})`,
    );
    await tab768.ctx.close();

    // 320x568 clean lobby: at least one joinable room card visible on first screen (top < 500)
    const mob = await newVisitor({ width: 320, height: 568 });
    await mob.page.route(/\/api\/rooms(\?|$)/, async (r) => {
      const res = await r.fetch();
      const data = await res.json();
      const fakeFull = {
        door: "pub_fullfirst0001",
        tier: "room",
        title: "Packed Warehouse",
        tag: "club",
        listeners: 50,
        cap: 50,
        playing: true,
        track_name: "Packed Track",
        track_artist: "DJ Full",
        started_at: Date.now() - 60000,
      };
      const fakeEnded = {
        door: "pub_endedroom0002",
        tier: "room",
        title: "Ended Track Lounge",
        tag: "club",
        listeners: 12,
        cap: 50,
        playing: false,
        track_name: "Old Finished Song",
        track_artist: "Past Band",
        started_at: Date.now() - 120000,
      };
      data.rooms = [fakeFull, fakeEnded, ...(data.rooms || [])];
      return r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(data) });
    });
    await mob.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await mob.page.waitForSelector(".lobby-card", { timeout: 10000 });
    const mobCheck = await mob.page.evaluate(() => {
      const cards = [...document.querySelectorAll(".lobby-card")];
      const first = cards[0];
      const doors = cards.map((c) => c.dataset.door);
      return {
        top: Math.round(first.getBoundingClientRect().top),
        firstFull: first.classList.contains("is-full"),
        firstTitle: first.querySelector(".lc-name")?.textContent,
        endedIdx: doors.indexOf("pub_endedroom0002"),
        fullIdx: doors.indexOf("pub_fullfirst0001"),
        total: cards.length,
      };
    });
    check(
      mobCheck.top < 500 && !mobCheck.firstFull && mobCheck.firstTitle !== "Ended Track Lounge" && mobCheck.endedIdx > 0 && mobCheck.fullIdx > mobCheck.endedIdx,
      `320x568 lobby ranks truly playing room first, ended-song room after it, full room last (${JSON.stringify(mobCheck)})`,
    );
    // Empty filtered state offers Show all rooms + Host a Party and honest counts
    await mob.page.fill(".lobby-search", "zzzznomatch");
    await mob.page.waitForSelector(".status-box .status-actions button", { timeout: 5000 });
    const emptyState = await mob.page.evaluate(() => ({
      pulse: document.querySelector(".lobby-pulse")?.textContent || "",
      btns: [...document.querySelectorAll(".status-box .status-actions button")].map((b) => b.textContent),
      copy: document.querySelector(".status-box p")?.textContent || "",
    }));
    check(
      emptyState.btns.some((t) => /show all rooms/i.test(t)) &&
        emptyState.btns.some((t) => /host a party/i.test(t)) &&
        /0 matching/i.test(emptyState.pulse) &&
        !/house radio/i.test(emptyState.copy),
      `empty filter card offers Show all rooms + Host a Party with honest counts (${JSON.stringify(emptyState)})`,
    );
    await mob.ctx.close();

    // Full room (429 room_full) names the room when relay provides its title
    const fullV = await newVisitor();
    await fullV.page.route(/\/api\/rooms\/pub_fakefull000001\/join/, (r) =>
      r.fulfill({ status: 429, contentType: "application/json", body: JSON.stringify({ error: "room_full", title: "Midnight Loft", cap: 50 }) }),
    );
    await fullV.page.goto(`${stack.site}/live/rooms?door=pub_fakefull000001`, { waitUntil: "domcontentloaded" });
    await fullV.page.waitForSelector(".recovery-bar:not([hidden])", { timeout: 10000 });
    const fullText = await fullV.page.locator(".recovery-bar").textContent();
    check(/Midnight Loft.*full/i.test(fullText || ""), `full room names the room in recovery banner (${fullText?.slice(0, 80)})`);
    await fullV.ctx.close();

    // Production guard (#24): when LIVE_LAUNCHED=true and staging meta absent, "Local preview" never mounts
    const prod = await newVisitor({ width: 1280, height: 720 });
    await prod.page.route(`${stack.site}/live/rooms*`, async (r) => {
      const res = await r.fetch();
      const html = (await res.text()).replace(/<meta name="noobify-staging-relay"[^>]*>/g, "");
      return r.fulfill({ response: res, body: html });
    });
    await prod.page.route("**/js/live/config.js", async (r) => {
      const res = await r.fetch();
      return r.fulfill({ response: res, body: (await res.text()).replace("LIVE_LAUNCHED = false", "LIVE_LAUNCHED = true") });
    });
    await prod.page.route(/live\.noobify\.xyz/, (r) => r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ rooms: [], stations: [] }) }));
    await prod.page.goto(`${stack.site}/live/rooms?relay=http%3A%2F%2F127.0.0.1%3A8787`, { waitUntil: "domcontentloaded" });
    await prod.page.waitForSelector(".lobby-head", { timeout: 10000 });
    const prodBanner = await prod.page.evaluate(() => ({
      count: document.querySelectorAll(".staging-banner").length,
      text: document.body.textContent.includes("Local preview"),
    }));
    check(prodBanner.count === 0 && !prodBanner.text, `production mode (LIVE_LAUNCHED=true) never mounts Local preview banner (${JSON.stringify(prodBanner)})`);
    await prod.ctx.close();
  }

  // ---- 8. M7/M7b/P2-3/P2-4/P3: real WS drop, wake reconnect, 4010 handoff, lobby focus, mute persistence ----
  {
    // P2-4: Lobby silent refresh updates cards in place without stealing keyboard focus from a Join button
    const lob = await newVisitor();
    await lob.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await lob.page.waitForSelector(`.lobby-card[data-door="${door}"] button`, { timeout: 10000 });
    const focusKept = await lob.page.evaluate(async (d) => {
      const btn = document.querySelector(`.lobby-card[data-door="${d}"] button`);
      btn.focus();
      const before = document.activeElement === btn;
      window.dispatchEvent(new Event("online"));
      await new Promise((r) => setTimeout(r, 500));
      return { before, after: document.activeElement === btn, activeTag: document.activeElement?.tagName };
    }, door);
    check(focusKept.before && focusKept.after, `P2-4: silent lobby refresh keeps keyboard focus on Join button (${JSON.stringify(focusKept)})`);

    // P3 mute persistence + P2-E: mute, leave, rejoin -> stays muted at 0%, then Unmute AND volume slider actually unmute & unlock sound!
    await lob.page.click(`.lobby-card[data-door="${door}"] button`);
    await lob.page.waitForSelector(".mute-btn", { timeout: 12000 });
    await lob.page.click(".mute-btn");
    await wait(150);
    await lob.page.click(".leave-btn");
    await lob.page.waitForSelector(`.lobby-card[data-door="${door}"] button`, { timeout: 10000 });
    await lob.page.click(`.lobby-card[data-door="${door}"] button`);
    await lob.page.waitForSelector(".stage-t", { timeout: 12000 });
    await wait(300);
    const mutedRejoin = await lob.page.evaluate(() => ({
      vol: window.__noobifyPlayerState?.volume,
      muted: window.__noobifyPlayerState?.muted,
      pressed: document.querySelector(".mute-btn")?.getAttribute("aria-pressed"),
    }));
    check(mutedRejoin.vol === 0 && mutedRejoin.muted === true && mutedRejoin.pressed === "true", `P3: volume 0 / mute is remembered when joining another room (${JSON.stringify(mutedRejoin)})`);

    // P2-E (1): pressing Unmute after remembered mute unlocks sound (muted === false, tap pill hidden)
    await lob.page.click(".mute-btn");
    await wait(150);
    const afterUnmute = await lob.page.evaluate(() => ({
      vol: window.__noobifyPlayerState?.volume,
      muted: window.__noobifyPlayerState?.muted,
      tapHidden: document.querySelector(".tap-sound-pill")?.hidden,
    }));
    check(
      afterUnmute.vol > 0 && afterUnmute.muted === false && afterUnmute.tapHidden === true,
      `P2-E: pressing Unmute after remembered mute actually unlocks sound (${JSON.stringify(afterUnmute)})`,
    );

    // P2-E (2): mute again, leave, rejoin, then move the volume slider to 55 -> also unlocks sound!
    await lob.page.click(".mute-btn");
    await wait(120);
    await lob.page.click(".leave-btn");
    await lob.page.waitForSelector(`.lobby-card[data-door="${door}"] button`, { timeout: 10000 });
    await lob.page.click(`.lobby-card[data-door="${door}"] button`);
    await lob.page.waitForSelector(".volume-wrap input[type='range']", { timeout: 12000 });
    await wait(300);
    await lob.page.evaluate(() => {
      const inp = document.querySelector(".volume-wrap input[type='range']");
      inp.value = "55";
      inp.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await wait(150);
    const afterSlider = await lob.page.evaluate(() => ({
      vol: window.__noobifyPlayerState?.volume,
      muted: window.__noobifyPlayerState?.muted,
      tapHidden: document.querySelector(".tap-sound-pill")?.hidden,
    }));
    check(
      afterSlider.vol === 55 && afterSlider.muted === false && afterSlider.tapHidden === true,
      `P2-E: dragging volume slider above 0 after remembered mute unlocks sound (${JSON.stringify(afterSlider)})`,
    );

    // P3 focus when focused room fills up during silent refresh: focus must NOT drop to BODY
    await lob.page.click(".leave-btn");
    await lob.page.waitForSelector(`.lobby-card[data-door="${door}"] button`, { timeout: 10000 });
    await lob.page.route(/\/api\/rooms(\?|$)/, async (r) => {
      const res = await r.fetch();
      const data = await res.json();
      for (const room of data.rooms || []) {
        if (room.door === door) {
          room.listeners = room.cap || 50;
          room.cap = room.cap || 50;
        }
      }
      return r.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(data) });
    });
    const fullFocus = await lob.page.evaluate(async (d) => {
      const btn = document.querySelector(`.lobby-card[data-door="${d}"] button`);
      btn.focus();
      window.dispatchEvent(new Event("online"));
      await new Promise((r) => setTimeout(r, 500));
      return {
        disabled: btn.disabled,
        activeTag: document.activeElement?.tagName,
        inCard: Boolean(document.activeElement?.closest?.(`.lobby-card[data-door="${d}"]`)),
      };
    }, door);
    check(
      fullFocus.disabled && fullFocus.activeTag !== "BODY" && fullFocus.inCard,
      `P3: focused room filling up moves focus to its card instead of BODY (${JSON.stringify(fullFocus)})`,
    );
    await lob.ctx.close();

    // Real WS drop (M7b), stale-tab wake reconnect (M7), and Move to Desktop 4010 no-rejoin (P2-3)
    const rec = await newVisitor();
    await rec.page.addInitScript(() => {
      const OrigWS = window.WebSocket;
      window.__wsList = [];
      window.WebSocket = class extends OrigWS {
        constructor(...args) {
          super(...args);
          window.__wsList.push(this);
        }
        addEventListener(type, listener, opts) {
          if (type === "close" && typeof listener === "function") {
            return super.addEventListener("close", (ev) => {
              if (this.__forceCloseCode) {
                const code = this.__forceCloseCode;
                this.__forceCloseCode = 0;
                listener(new CloseEvent("close", { code, reason: "handoff", wasClean: true }));
                return;
              }
              listener(ev);
            }, opts);
          }
          return super.addEventListener(type, listener, opts);
        }
      };
    });
    await rec.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await rec.page.waitForSelector(".chat-form input:not([disabled])", { timeout: 12000 });

    // M7b: Real unexpected WS close while visible -> enters lost state and automatically reconnects
    const beforeDropCount = await rec.page.evaluate(() => window.__wsList.length);
    await rec.page.evaluate(() => {
      const ws = window.__wsList[window.__wsList.length - 1];
      ws.close(3001, "drop");
    });
    await rec.page.waitForSelector(".reconnect-banner:not([hidden])", { timeout: 5000 });
    const lostUi = await rec.page.evaluate(() => ({
      bodyLost: document.body.classList.contains("is-lost"),
      hasBack: Boolean(document.querySelector(".reconnect-banner button:not([hidden])")),
    }));
    await rec.page.waitForFunction((n) => window.__wsList.length > n && !document.body.classList.contains("is-lost"), beforeDropCount, { timeout: 8000 });
    const afterReconn = await rec.page.evaluate(() => !document.querySelector(".chat-form input")?.disabled);
    check(lostUi.bodyLost && lostUi.hasBack && afterReconn, `M7b: real WS drop shows honest lost state and auto-reconnects (${JSON.stringify({ ...lostUi, afterReconn })})`);

    // M7: Drop WS while hidden + block joins until wake -> wake triggers immediate reconnect
    let blockJoin = true;
    await rec.page.route(/\/api\/rooms\/.*\/join/, (r) => {
      if (blockJoin) return r.fulfill({ status: 503, contentType: "application/json", body: JSON.stringify({ error: "network_error" }) });
      return r.continue();
    });
    await rec.page.evaluate(() => {
      Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
      Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
      document.dispatchEvent(new Event("visibilitychange"));
      const ws = window.__wsList[window.__wsList.length - 1];
      ws.close(3001, "sleep_drop");
    });
    // Wait until reconnect exhausts retries and stops (showing Retry now)
    await rec.page.waitForSelector('.reconnect-banner button:has-text("Retry now"):not([hidden])', { timeout: 12000 });
    const countBeforeWake = await rec.page.evaluate(() => window.__wsList.length);
    // Unblock relay and wake tab -> onWake MUST trigger reconnect immediately!
    blockJoin = false;
    await rec.page.evaluate(() => {
      Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "visible" });
      Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await rec.page.waitForFunction((n) => window.__wsList.length > n && !document.body.classList.contains("is-lost"), countBeforeWake, { timeout: 8000 });
    check(true, "M7: tab waking from hidden after exhausted reconnect immediately rejoins room");

    // P2-3 / M13: After a real socket close with code 4010 (Move to Desktop), readyState is CLOSED and waking tab MUST NOT rejoin
    const countBefore4010 = await rec.page.evaluate(() => window.__wsList.length);
    await rec.page.evaluate(() => {
      const ws = window.__wsList[window.__wsList.length - 1];
      ws.__forceCloseCode = 4010;
      ws.close(1000, "handoff");
    });
    await rec.page.waitForFunction(() => {
      const ws = window.__wsList[window.__wsList.length - 1];
      return ws && ws.readyState === WebSocket.CLOSED;
    }, null, { timeout: 4000 });
    await wait(200);
    await rec.page.evaluate(() => {
      document.dispatchEvent(new Event("visibilitychange"));
      window.dispatchEvent(new Event("online"));
    });
    await wait(1600);
    const countAfter4010 = await rec.page.evaluate(() => window.__wsList.length);
    check(countAfter4010 === countBefore4010, `P2-3/M13: Move to Desktop (real closed 4010 socket) prevents wake/online from rejoining (${countBefore4010} -> ${countAfter4010})`);
    await rec.ctx.close();
  }

  // ---- 9. P2-G browser proof (codes 150 and 101 in host-picks) + K1 phone soft-keyboard proof ----
  for (const errCode of [150, 101]) {
    const refuseFirstOnly = MOCK_YT.replace(
      "opts.events?.onReady?.();",
      `opts.events?.onReady?.(); if (opts.videoId === "NQ-mm1H7uJw") setTimeout(() => opts.events?.onError?.({ data: ${errCode} }), 60);`,
    );
    const hCtx = await newVisitor({ width: 1280, height: 720 }, { mockYt: refuseFirstOnly });
    await hCtx.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await hCtx.page.click(".lobby-host");
    await hCtx.page.fill("#create-room-title", `P2G Browser ${errCode}`);
    await hCtx.page.click('button[type="submit"]:has-text("Create room")');
    await hCtx.page.waitForSelector(".stage-t", { timeout: 12000 });
    const p2gDoor = new URL(hCtx.page.url()).searchParams.get("door");

    const gCtx = await newVisitor({ width: 1280, height: 720 }, { mockYt: refuseFirstOnly });
    await gCtx.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(p2gDoor)}`, { waitUntil: "domcontentloaded" });
    await gCtx.page.waitForSelector(".room-topbar", { timeout: 12000 });

    await hCtx.page.click('button[role="tab"][data-tab="queue"]');
    await hCtx.page.fill(".omni-input", "Nightvision");
    await hCtx.page.waitForSelector(".omni-row", { timeout: 8000 });
    await hCtx.page.click(".omni-row");
    await hCtx.page.waitForFunction((c) => window.__noobifyPlayerState?.ytError === c, errCode, { timeout: 10000 });
    const hasFallback = await hCtx.page.evaluate(() => !document.querySelector(".player-fallback")?.hidden);

    await hCtx.page.fill(".omni-input", "Porcelain");
    await hCtx.page.waitForSelector(".omni-row", { timeout: 8000 });
    await hCtx.page.click(".omni-row");
    await hCtx.page.waitForFunction(() => /Porcelain/i.test(document.querySelector(".now-track")?.textContent || ""), null, { timeout: 6000 });
    await gCtx.page.waitForFunction(() => /Porcelain/i.test(document.querySelector(".now-track")?.textContent || ""), null, { timeout: 6000 });
    check(hasFallback, `P2-G browser (${errCode}, host-picks): empty-queue refusal keeps recovery card, then adding Porcelain advances both host and guest immediately`);
    await gCtx.ctx.close();
    await hCtx.ctx.close();
  }

  // K1: On a phone (390x844 shrunk to 390x500 soft-keyboard height), host menu <select> keeps #live-bar visible, while real text input hides #live-bar and blur restores it
  {
    const kh = await newVisitor({ width: 390, height: 844 });
    await kh.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await kh.page.click(".lobby-host");
    await kh.page.fill("#create-room-title", "K1 Keyboard Room");
    await kh.page.click('button[type="submit"]:has-text("Create room")');
    await kh.page.waitForSelector(".stage-t", { timeout: 12000 });
    await kh.page.setViewportSize({ width: 390, height: 500 });
    await wait(120);
    await kh.page.click(".more-open");
    await wait(140);
    const onSelect = await kh.page.evaluate(() => ({
      activeTag: document.activeElement?.tagName,
      kb: document.body.classList.contains("kb"),
      barDisplay: getComputedStyle(document.querySelector("#live-bar")).display,
    }));
    await kh.page.click(".more-open");
    await wait(100);
    await kh.page.click('.phone-btn[data-tab="chat"]');
    await wait(100);
    await kh.page.focus(".chat-form input");
    await wait(140);
    const onText = await kh.page.evaluate(() => ({
      activeTag: document.activeElement?.tagName,
      kb: document.body.classList.contains("kb"),
      barDisplay: getComputedStyle(document.querySelector("#live-bar")).display,
    }));
    await kh.page.evaluate(() => document.activeElement?.blur());
    await wait(140);
    const afterBlur = await kh.page.evaluate(() => ({
      kb: document.body.classList.contains("kb"),
      barDisplay: getComputedStyle(document.querySelector("#live-bar")).display,
    }));
    check(
      onSelect.activeTag === "SELECT" && !onSelect.kb && onSelect.barDisplay !== "none" && onText.activeTag === "INPUT" && onText.kb && onText.barDisplay === "none" && !afterBlur.kb && afterBlur.barDisplay !== "none",
      `K1: phone keyboard height keeps #live-bar on <select>, hides on real text input, restores on blur (${JSON.stringify({ onSelect, onText, afterBlur })})`,
    );
    await kh.ctx.close();
  }

  // ---- 10. P2-H real-browser proof (host + 2 guests: late X reports never cut off or skip Y) + vote_skip payload + code 5 ----
  {
    const mkRefuseNightvision = (code = 150, delayMs = 60) =>
      MOCK_YT.replace(
        "opts.events?.onReady?.();",
        `opts.events?.onReady?.(); if (opts.videoId === "NQ-mm1H7uJw") setTimeout(() => opts.events?.onError?.({ data: ${code} }), ${delayMs});`,
      );
    const installWsSpy = async (ctx, delayEmbedFailMs = 0) => {
      await ctx.addInitScript((dMs) => {
        window.__sentFrames = [];
        const origSend = WebSocket.prototype.send;
        WebSocket.prototype.send = function (data) {
          let parsed = null;
          try { parsed = JSON.parse(data); } catch {}
          if (parsed) window.__sentFrames.push(parsed);
          if (dMs > 0 && parsed && parsed.embed_failed) {
            const self = this;
            setTimeout(() => { try { origSend.call(self, data); } catch {} }, dMs);
            return;
          }
          return origSend.call(this, data);
        };
      }, delayEmbedFailMs);
    };

    // (a) Empty queue after X->Y, then Z added later; (b) Y and Z both waiting; (c) vote_skip carries yt_id+start
    for (const mode of ["empty-then-z", "yz-waiting"]) {
      const hCtx = await newVisitor({ width: 1280, height: 720 }, { mockYt: mkRefuseNightvision(150, 250) });
      await installWsSpy(hCtx.ctx, 0);
      await hCtx.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
      await hCtx.page.click(".lobby-host");
      await hCtx.page.fill("#create-room-title", `P2H-${mode}`);
      await hCtx.page.click('button[type="submit"]:has-text("Create room")');
      await hCtx.page.waitForSelector(".stage-t", { timeout: 12000 });
      const p2hDoor = new URL(hCtx.page.url()).searchParams.get("door");

      const g1 = await newVisitor({ width: 1280, height: 720 }, { mockYt: mkRefuseNightvision(150, 50) });
      const g2 = await newVisitor({ width: 1280, height: 720 }, { mockYt: mkRefuseNightvision(150, 50) });
      await installWsSpy(g1.ctx, 400);
      await installWsSpy(g2.ctx, 450);
      await g1.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(p2hDoor)}`, { waitUntil: "domcontentloaded" });
      await g2.page.goto(`${stack.site}/live/rooms?door=${encodeURIComponent(p2hDoor)}`, { waitUntil: "domcontentloaded" });
      await g1.page.waitForSelector(".room-topbar", { timeout: 12000 });
      await g2.page.waitForSelector(".room-topbar", { timeout: 12000 });

      await hCtx.page.click('button[role="tab"][data-tab="queue"]');
      const addSong = async (name) => {
        await hCtx.page.fill(".omni-input", name);
        await hCtx.page.waitForSelector(".omni-row", { timeout: 8000 });
        await hCtx.page.click(".omni-row");
      };
      // Queue Nightvision (blocked) + Porcelain (good) [+ Glory Box if yz-waiting]
      await addSong("Nightvision");
      await addSong("Porcelain");
      if (mode === "yz-waiting") await addSong("Glory Box");

      // Host's 60ms refusal advances X -> Y (Porcelain); wait for guests' delayed (300/350ms) X reports to land
      await hCtx.page.waitForFunction(() => /Porcelain/i.test(document.querySelector(".now-track")?.textContent || ""), null, { timeout: 8000 });
      await wait(700);
      if (mode === "empty-then-z") {
        await addSong("Glory Box");
        await wait(700);
      }
      const tracks = await Promise.all([hCtx, g1, g2].map((v) => v.page.locator(".now-track").textContent()));
      const g1Embed = await g1.page.evaluate(() => (window.__sentFrames || []).find((f) => f.embed_failed)?.embed_failed || null);
      check(
        tracks.every((t) => /Porcelain/i.test(t || "")) &&
          g1Embed?.code === 150 &&
          g1Embed?.yt_id === "NQ-mm1H7uJw" &&
          typeof g1Embed?.start === "number",
        `P2-H browser (${mode}): late guest reports for Nightvision carry yt_id+start and never cut off/skip Porcelain (tracks=${JSON.stringify(tracks)}, frame=${JSON.stringify(g1Embed)})`,
      );

      if (mode === "yz-waiting") {
        // Leave g2 so 2 seats remain (ceil(2*0.5)=1 vote), click Skip on host -> verify vote_skip carries Porcelain's yt_id+start and advances to Glory Box
        await g2.ctx.close();
        await wait(250);
        await hCtx.page.click(".skip-btn");
        await hCtx.page.waitForFunction(() => /Glory Box/i.test(document.querySelector(".now-track")?.textContent || ""), null, { timeout: 6000 });
        const skipFrame = await hCtx.page.evaluate(() => (window.__sentFrames || []).find((f) => f.vote_skip)?.vote_skip || null);
        check(
          skipFrame && skipFrame.yt_id === "IJWlBfo5Oj0" && typeof skipFrame.start === "number",
          `vote_skip browser frame carries current song yt_id+start (${JSON.stringify(skipFrame)})`,
        );
      } else {
        await g2.ctx.close();
      }
      await g1.ctx.close();
      await hCtx.ctx.close();
    }

    // (d) Error code 5 in real browser advances Nightvision -> Porcelain
    const c5 = await newVisitor({ width: 1280, height: 720 }, { mockYt: mkRefuseNightvision(5, 60) });
    await c5.page.goto(`${stack.site}/live/rooms`, { waitUntil: "domcontentloaded" });
    await c5.page.click(".lobby-host");
    await c5.page.fill("#create-room-title", "Code5 Browser");
    await c5.page.click('button[type="submit"]:has-text("Create room")');
    await c5.page.waitForSelector(".stage-t", { timeout: 12000 });
    await c5.page.click('button[role="tab"][data-tab="queue"]');
    await c5.page.fill(".omni-input", "Nightvision");
    await c5.page.waitForSelector(".omni-row", { timeout: 8000 });
    await c5.page.click(".omni-row");
    await c5.page.fill(".omni-input", "Porcelain");
    await c5.page.waitForSelector(".omni-row", { timeout: 8000 });
    await c5.page.click(".omni-row");
    await c5.page.waitForFunction(() => /Porcelain/i.test(document.querySelector(".now-track")?.textContent || ""), null, { timeout: 8000 });
    check(true, "error code 5 browser: advances refused Nightvision to Porcelain");
    await c5.ctx.close();
  }

  await l1.ctx.close();
  await host.ctx.close();
  check(errors.length === 0, `zero page errors (${errors.slice(0, 3).join(" | ")})`);
} catch (e) {
  failed++;
  console.error("FAIL threw", e.stack || e);
} finally {
  await browser.close();
  await stack.stop();
}

console.log(`\nrooms ux: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
