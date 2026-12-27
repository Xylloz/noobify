// /live/duet: meet a stranger over a song. One button, be matched, chat at once, pick songs together, Next
// stranger whenever you like. Interests are optional. Keeps queue_token, peer_match_id and match_receipt
// strictly in memory (never in a URL or a log).

import { liveHref, CONSENT_START, CONSENT_START_NOTE, REGION_LINE } from "./config.js";
import { hasConsent, giveConsent, legalLinks, consentCaption } from "./consent.js";
import { createRoomGuard } from "./guard.js";
import { el, clear, CHIP_LABELS, formatArtists, formatTime, friendlyError } from "./safe.js";
import { matchEnqueue, matchStatus, matchLeave, matchBlock, RoomSocket } from "./relay.js";
import { SyncPlayer } from "./player.js";
import { setView, cover, avatar, motionOk, isPhone, closeSheet } from "./frame.js";
import { icon } from "./icons.js";
import { createRoomFrame } from "./roomframe.js";
import { settle, snapshot, cancelSettle } from "./settle.js";
import { bootStagingPage, renderFacts, createReactionsPanel, createChatPanel, isFromSelf, createRoomControls } from "./ui.js";
import { createOmnibox } from "./omnibox.js";
import { createSignalSender, createSignalBoard } from "./typing.js";
import { createNextKey } from "./nextkey.js";
import { createRecap, createTrades } from "./recap.js";
import { createTagInput, iceLine, safeTags } from "./tags.js";
import { createWaitRadio } from "./waitradio.js";

const ACTIVE_FLAG_KEY = "noobify-duet-active";
const TAGS_FIRST_S = 6; // the relay looks for a shared interest this long, then for anyone
const RADIO_OFFER_S = 10; // after this long in line the radio is offered
const KEEP_PLACE_MS = 18_000; // with the radio on, the place in line (30 s at the relay) is renewed this often
const boot = bootStagingPage("duet");

if (boot) {
  const { cfg, setBannerState } = boot;
  const app = document.getElementById("live-app");

  // Polite live region for screen readers (announces match found, partner left, etc.).
  const liveAnnouncer = el("div", { className: "sr", role: "status", "aria-live": "polite" });
  document.body.appendChild(liveAnnouncer);
  function announce(text) {
    liveAnnouncer.textContent = "";
    setTimeout(() => {
      liveAnnouncer.textContent = text;
    }, 30);
  }

  let myTags = []; // this visit's interests: kept for every Next, never stored

  let displayName = "Stranger";
  try {
    displayName = sessionStorage.getItem("noobify-live-name") || "Stranger";
  } catch {}

  let reloadedNote = "";
  try {
    if (sessionStorage.getItem(ACTIVE_FLAG_KEY) === "1") {
      sessionStorage.removeItem(ACTIVE_FLAG_KEY);
      reloadedNote = "Your last chat ended when the page reloaded. Meet someone new whenever you're ready.";
    }
  } catch {}

  const guard = createRoomGuard();
  let pollTimer = null;
  let waitTickTimer = null;
  let waitingState = null; // { queueToken, epoch, gen, renewAt }
  let waitRadio = null;
  let activeSocket = null;
  let activePlayer = null;
  let activeReactionsPanel = null;
  let activeOmnibox = null;
  let activeFrame = null;
  let activeNextKey = null;
  let activeBoards = [];
  let momentTimer = null;
  let traded = createTrades(); // songs the two of you played and who picked each, for the ended screen
  let activeMatch = null; // { matchKind, sharedTags, queueToken, peerMatchId, matchReceipt, peerName, door }

  function saveName(val) {
    // One source for the name: the profile button. A stand-in is shown, never stored.
    const v = (val || "").trim().slice(0, 32);
    displayName = v || "Stranger";
    try {
      if (v) sessionStorage.setItem("noobify-live-name", v);
      else sessionStorage.removeItem("noobify-live-name");
    } catch {}
  }
  window.addEventListener("live-name", (ev) => saveName(ev.detail));

  function setActiveFlag(on) {
    try {
      if (on) sessionStorage.setItem(ACTIVE_FLAG_KEY, "1");
      else sessionStorage.removeItem(ACTIVE_FLAG_KEY);
    } catch {}
  }

  function stopWaiting({ notifyRelay = false, keepalive = false } = {}) {
    if (pollTimer) {
      clearTimeout(pollTimer);
      pollTimer = null;
    }
    if (waitTickTimer) {
      clearInterval(waitTickTimer);
      waitTickTimer = null;
    }
    if (notifyRelay && waitingState?.queueToken) matchLeave(cfg.relay, waitingState.queueToken, { keepalive });
    waitingState = null;
    waitRadio?.destroy();
    waitRadio = null;
  }

  function cleanupDuet() {
    cancelSettle();
    if (activeSocket) {
      activeSocket.close(1000, "leave");
      activeSocket = null;
    }
    activePlayer?.destroy();
    activePlayer = null;
    activeReactionsPanel?.destroy();
    activeReactionsPanel = null;
    activeOmnibox?.destroy();
    activeOmnibox = null;
    activeNextKey?.destroy();
    activeNextKey = null;
    for (const b of activeBoards) b.destroy();
    activeBoards = [];
    activeFrame?.destroy();
    activeFrame = null;
    if (momentTimer) {
      clearTimeout(momentTimer);
      momentTimer = null;
    }
    activeMatch = null;
    setActiveFlag(false);
  }

  window.addEventListener("pagehide", () => {
    guard.next();
    stopWaiting({ notifyRelay: true, keepalive: true });
    if (activeSocket) {
      activeSocket.close(1000, "pagehide");
      activeSocket = null;
    }
  });

  // Quiet moving background behind the Two Strangers door: deferred until after first paint so
  // FCP is never delayed, and loaded dynamically so the page works identically if it fails.
  let bgToken = 0;
  function mountQuietBg(host) {
    const token = ++bgToken;
    const go = () => {
      if (token !== bgToken || !host.isConnected) return;
      import("../bgviz.js")
        .then((mod) => {
          if (token !== bgToken || !host.isConnected) return;
          const bg = mod.startBackground?.("strangers", { host });
          bg?.setPlaying(false);
        })
        .catch(() => {});
    };
    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(() => requestAnimationFrame(go));
    } else {
      setTimeout(go, 0);
    }
  }

  // The front-door pages: the website's bar and words in the middle.
  function frontShell(extra = "") {
    setView("front");
    clear(app);
    const aurora = el("div", { className: "front-aurora", "aria-hidden": "true" });
    const centre = el("main", { className: `centre ${extra}`.trim(), id: "main" });
    app.append(aurora, centre);
    mountQuietBg(aurora);
    return centre;
  }

  /* ---------- the start: one button, and interests for whoever wants them ---------- */
  function showStart(noticeText = "", noticeKind = "warn") {
    guard.next();
    stopWaiting({ notifyRelay: false });
    cleanupDuet();
    const centre = frontShell("start");

    const errBox = el("p", {
      className: noticeText ? `inline-msg is-${noticeKind} top-notice` : "inline-msg top-notice",
      role: noticeKind === "error" ? "alert" : "status",
      "aria-live": "polite",
      hidden: !noticeText,
      text: noticeText || "",
    });

    const tagInput = createTagInput({
      tags: myTags,
      label: "Add interests (optional — e.g. hip-hop, shoegaze, anime)",
      onChange: (list) => (myTags = list),
    });
    // The first time a caption carries the 18+ and Terms wording. Pressing the button records it.
    const first = !hasConsent();
    const startBtn = el("button", {
      type: "button",
      className: "btn lg start-btn",
      text: CONSENT_START,
      onClick: async () => {
        errBox.hidden = true;
        giveConsent();
        myTags = tagInput.take(); // a word still being typed counts
        await startMatching({ disable: [startBtn] });
      },
    });
    centre.append(
      el("h1", { text: "Meet a stranger over a song" }),
      el("p", { className: "lede dim", text: "Chat right away and take turns choosing songs." }),
      errBox,
      el("div", { className: "start-choices" }, startBtn, tagInput.el, first ? consentCaption(CONSENT_START_NOTE, "start-caption") : null, legalLinks("start-legal")),
    );
  }

  // Closed for this visitor's country: one calm line (the plain player still works; the radio joins are closed too).
  function showClosed() {
    guard.next();
    stopWaiting({ notifyRelay: false });
    cleanupDuet();
    const centre = frontShell("ended");
    centre.appendChild(
      el(
        "section",
        { className: "status-box centre-in region-closed", role: "status" },
        el("h1", { text: "Not here yet" }),
        el("p", { className: "lede dim", text: REGION_LINE }),
        el("div", { className: "status-actions" }, el("a", { className: "btn lg", href: liveHref("/live/", cfg), text: "Back to Start" })),
      ),
    );
  }

  async function startMatching({ disable = [], notifyNextOnSocket = false, notice = "" } = {}) {
    return guard.runExclusive(
      async (myGen) => {
        if (notifyNextOnSocket) activeSocket?.send({ next_stranger: true });
        stopWaiting({ notifyRelay: true });
        cleanupDuet();

        const waitUi = showWaitingView(myGen, notice);
        const res = await matchEnqueue(cfg.relay, { name: displayName, tags: myTags });

        if (!guard.isCurrent(myGen)) {
          if (res.ok && res.data?.queue_token) matchLeave(cfg.relay, res.data.queue_token);
          return;
        }

        if (!res.ok) {
          if (res.status === 451) return showClosed();
          if (res.status === 0) setBannerState(false, "Local preview · Server offline");
          let msg = friendlyError(res.data?.error || "network_error");
          if (res.data?.error === "match_paused" && Number(res.data.retry_after) > 0) {
            const mins = Math.max(1, Math.ceil(Number(res.data.retry_after) / 60));
            msg = `Matching is paused for a little while. Try again in about ${mins} ${mins === 1 ? "minute" : "minutes"}.`;
          }
          showStart(msg, "error");
          return;
        }

        setBannerState(true);
        const d = res.data;
        // The relay leaves out what may not be shown to someone else; the pills follow it.
        const leftOut = Array.isArray(d.tags) && d.tags.length < myTags.length;
        if (leftOut) myTags = safeTags(d.tags);
        if (d.status === "matched" && d.door && d.ticket) {
          showMatchMoment(matchFrom(d, d.queue_token));
          return;
        }
        if (d.status === "waiting" && d.queue_token) {
          waitingState = { queueToken: d.queue_token, epoch: d.epoch || "", gen: myGen, renewAt: Date.now() + KEEP_PLACE_MS };
          if (leftOut) waitUi.note("Some interests can't be used here and were left out.");
          waitUi.startPolling(d.position || 1);
          return;
        }
        showStart("Couldn't start matching right now. Try again.", "error");
      },
      { disable },
    );
  }

  function matchFrom(d, queueToken) {
    return { matchKind: d.matchKind, sharedTags: safeTags(d.sharedTags), queueToken, peerMatchId: d.peer_match_id, matchReceipt: d.match_receipt, peerName: d.peer_name || "Stranger", door: d.door, ticket: d.ticket };
  }

  function showWaitingView(myGen, notice = "") {
    const centre = frontShell("waiting");
    const startedAt = Date.now();
    const statusLine = el("p", { className: "sr", role: "status", "aria-live": "polite", text: "Looking for someone…" });
    const detailLine = el("p", { className: "dim wait-line", text: "Waiting 0:00" });
    // What the interests do for this wait: first someone who shares one, then whoever is there.
    const tagLine = el("p", { className: "dim wait-line", hidden: !myTags.length });
    const place = (n) => (n <= 1 ? "next in line" : `${n}${n % 100 >= 11 && n % 100 <= 13 ? "th" : ["th", "st", "nd", "rd"][n % 10 < 4 ? n % 10 : 0]} in line`);

    const noteLine = el("p", { className: "inline-msg is-ok", role: "status", hidden: !notice, text: notice });
    const radio = createWaitRadio({ relay: cfg.relay, onToggle: (on) => card.classList.toggle("has-radio", on) });
    waitRadio = radio;

    const card = el(
      "section",
      { className: "wait-card centre-in", "aria-label": "Waiting for a match" },
      noteLine,
      el("span", { className: "art" }, cover(null)),
      el("h1", { text: "Looking for someone…" }),
      detailLine,
      tagLine,
      statusLine,
      radio.el,
      el(
        "div",
        { className: "status-actions" },
        el("button", {
          type: "button",
          className: "qbtn",
          text: "Cancel",
          onClick: () => {
            guard.next();
            stopWaiting({ notifyRelay: true });
            showStart("Search cancelled.", "warn");
          },
        }),
      ),
    );
    centre.appendChild(card);

    let lastPos = null;
    const tick = () => {
      if (!guard.isCurrent(myGen)) return;
      const elapsed = Math.floor((Date.now() - startedAt) / 1000);
      detailLine.textContent = `Waiting ${formatTime(elapsed)}${lastPos ? ` · ${place(lastPos)}` : ""}`;
      tagLine.hidden = !myTags.length;
      tagLine.textContent = elapsed < TAGS_FIRST_S ? `First, someone who also likes: ${myTags.join(", ")}` : "Now matching with anyone";
      if (elapsed >= RADIO_OFFER_S) radio.offer();
    };
    waitTickTimer = setInterval(tick, 1000);

    async function poll() {
      if (!guard.isCurrent(myGen) || !waitingState || waitingState.gen !== myGen) return;
      const cur = waitingState;
      // With the radio on the wait has no end: the place in line is renewed before it runs out, and
      // taken again if it did (a sleeping tab, a relay that restarted).
      const renew = radio.holding && Date.now() >= cur.renewAt;
      const res = renew
        ? await matchEnqueue(cfg.relay, { name: displayName, tags: myTags, queueToken: cur.queueToken })
        : await matchStatus(cfg.relay, { queueToken: cur.queueToken, epoch: cur.epoch });
      if (!guard.isCurrent(myGen) || waitingState !== cur) {
        if (renew && res.ok && res.data?.queue_token && res.data.queue_token !== cur.queueToken) matchLeave(cfg.relay, res.data.queue_token);
        return;
      }
      const lost = res.ok ? res.data.status === "timeout" : res.status === 404 || res.status === 409;
      if (lost && radio.holding) {
        cur.renewAt = 0;
        pollTimer = setTimeout(poll, 250);
        return;
      }
      if (renew) {
        cur.renewAt = Date.now() + (res.ok ? KEEP_PLACE_MS : 3000);
        if (res.ok && res.data.queue_token) {
          cur.queueToken = res.data.queue_token;
          cur.epoch = res.data.epoch || cur.epoch;
        }
      }

      if (!res.ok) {
        if (res.status === 451) {
          stopWaiting({ notifyRelay: false });
          showClosed();
          return;
        }
        if (res.status === 409 && res.data?.error === "matchmaker_restarted") {
          stopWaiting({ notifyRelay: false });
          showEnded("Connection reset", friendlyError("matchmaker_restarted"));
          return;
        }
        if (res.status === 404) {
          stopWaiting({ notifyRelay: false });
          showEnded("Wait timed out", "Your place in line expired. Start matching again whenever you're ready.");
          return;
        }
        if (res.status === 0) {
          setBannerState(false, "Local preview · Server offline");
          stopWaiting({ notifyRelay: false });
          showEnded("Can't reach the server", "Check your connection, then try again.", "error");
          return;
        }
        pollTimer = setTimeout(poll, 1500);
        return;
      }

      const d = res.data;
      if (d.status === "matched" && d.door && d.ticket) {
        stopWaiting({ notifyRelay: false });
        showMatchMoment(matchFrom(d, cur.queueToken));
        return;
      }
      if (d.status === "matching") {
        statusLine.textContent = "Match found — opening your room...";
        pollTimer = setTimeout(poll, 350);
        return;
      }
      if (d.status === "timeout") {
        stopWaiting({ notifyRelay: false });
        showEmpty();
        return;
      }
      if (d.position) lastPos = d.position;
      pollTimer = setTimeout(poll, 900);
    }

    return {
      note(text) {
        noteLine.textContent = text;
        noteLine.className = "inline-msg is-warn";
        noteLine.hidden = false;
      },
      startPolling(initialPos) {
        if (!guard.isCurrent(myGen)) return;
        lastPos = initialPos || 1;
        tick();
        pollTimer = setTimeout(poll, 700);
      },
    };
  }

  // The moment of a match: the cover, the two of you, and the light, for a breath. The room is
  // built behind it and the same pieces settle into the turn strip and the player bar.
  function showMatchMoment(match) {
    guard.next();
    stopWaiting({ notifyRelay: false });
    cleanupDuet();
    announce(`Match found with ${match.peerName || "Stranger"}. ${iceLine(match)}.`);
    if (!motionOk()) {
      openDuetRoom(match);
      return;
    }
    const centre = frontShell("moment");
    const art = el("span", { className: "art" }, cover(null));
    const me = avatar(displayName, { size: "xl", on: true });
    const them = avatar(match.peerName || "Stranger", { size: "xl" });
    me.classList.add("me-av");
    them.classList.add("them-av");
    centre.append(
      el(
        "div",
        { className: "pair" },
        el("span", { className: "who-col" }, me, el("span", { className: "dim", text: "You" })),
        el("i", { className: "link", "aria-hidden": "true" }),
        art,
        el("i", { className: "link", "aria-hidden": "true" }),
        el("span", { className: "who-col" }, them, el("span", { className: "dim", text: match.peerName || "Stranger" })),
      ),
      el("h1", { text: `You and ${match.peerName || "Stranger"}` }),
      el("p", { className: "lede dim", text: `${iceLine(match)}. Say hi!` }),
    );
    momentTimer = setTimeout(() => {
      momentTimer = null;
      // the pieces are copied now: the room replaces this page, and they glide from where they stood
      openDuetRoom(match, { from: { art: snapshot(art), me: snapshot(me), them: snapshot(them) } });
    }, 900);
  }

  // Nobody was waiting yet: one centred stack, Retry first, quiet links under.
  function showEmpty() {
    guard.next();
    stopWaiting({ notifyRelay: false });
    cleanupDuet();
    const centre = frontShell("ended is-empty");
    const retry = el("button", { type: "button", className: "btn empty-btn", text: "Retry", onClick: () => startMatching({ disable: [retry] }) });
    centre.appendChild(
      el(
        "section",
        { className: "status-box centre-in empty-stack", role: "status", "aria-live": "polite" },
        el("h1", { text: "No one yet" }),
        el("p", { className: "lede dim", text: "No one else was waiting right now. Give it another go in a moment." }),
        el("div", { className: "empty-actions" }, retry),
        el(
          "nav",
          { className: "empty-links", "aria-label": "Other ways to go on" },
          el("button", { type: "button", className: "link-btn", text: "Change interests", onClick: () => showStart() }),
          el("a", { href: liveHref("/live/radio", cfg), text: "Jump into House Radio" }),
          el("a", { href: liveHref("/live/", cfg), text: "Back to Start" }),
        ),
      ),
    );
  }

  // The end of a chat, or of waiting: what happened in a plain line, and one button to go on.
  function showEnded(heading, message, kind = "") {
    guard.next();
    stopWaiting({ notifyRelay: false });
    const playedBeforeEnd = traded.list();
    cleanupDuet();
    const centre = frontShell("ended");
    const retryBtn = el("button", {
      type: "button",
      className: "btn lg next-go",
      title: "Next stranger (press Escape twice)",
      onClick: () => startMatching({ disable: [retryBtn] }),
    }, icon("next"), el("span", { text: "Next stranger" }));
    const box = el(
      "section",
      { className: `status-box centre-in${kind ? ` is-${kind}` : ""}`, role: "status", "aria-live": "polite" },
      el("h1", { text: heading }),
      el("p", { className: "lede dim", text: message }),
    );
    const escLine = el("p", { className: "inline-msg is-warn esc-line", hidden: true, role: "status" });
    centre.append(
      box,
      el("div", { className: "status-actions next-row" }, retryBtn),
      escLine,
      el(
        "div",
        { className: "status-actions" },
        el("button", { type: "button", className: "qbtn", text: "Change interests", onClick: () => showStart() }),
        el("a", { className: "qbtn", href: liveHref("/live/", cfg), text: "Back to Start" }),
      ),
    );
    // Only what the page really knows: the songs that played in this room, and who put each on.
    if (playedBeforeEnd.length) centre.appendChild(createRecap(playedBeforeEnd));
    // Escape twice goes on from here too, as in the room.
    activeNextKey = createNextKey({
      onNext: () => startMatching({ disable: [retryBtn] }),
      hint: (t) => {
        escLine.textContent = t;
        escLine.hidden = !t;
      },
    });
  }

  /* ---------- the room ---------- */
  function openDuetRoom(match, { from = null } = {}) {
    const roomGen = guard.next();
    stopWaiting({ notifyRelay: false });
    cleanupDuet();
    activeMatch = match;
    setActiveFlag(true);
    traded = createTrades();

    let selfMember = { id: "", name: displayName, role: "stranger" };
    let partnerName = match.peerName || "Stranger";
    let partnerId = "";
    let seatedCount = 1;
    let bothSeatedEver = false;
    let chatEnabledByRelay = false;
    let currentNow = null;
    let lastPlayedTrack = null;
    let lastPlayedBy = null;
    let partnerPicking = false;
    let ending = false; // this side is already leaving: nothing more is shown


    const leaveToNext = (notice = "") => {
      if (ending) return;
      ending = true;
      startMatching({ notifyNextOnSocket: true, notice });
    };

    const nextBtn = el(
      "button",
      { type: "button", className: "qbtn next-btn", "aria-label": "Next stranger", title: "Next stranger (press Escape twice)", onClick: () => leaveToNext() },
      icon("next"),
      el("span", { text: "Next stranger" }),
      el("span", { className: "keys", "aria-hidden": "true", text: "Esc Esc" }),
    );

    // The one line that says what is going on (left, blocked, a safety answer): never a dialogue chain.
    const partnerCard = el("div", { className: "left-card", hidden: true, role: "status", "aria-live": "polite" });
    const hintLine = el("p", { className: "inline-msg is-warn", hidden: true, role: "status", "aria-live": "polite" });
    const safetyStatus = el("p", { className: "inline-msg", hidden: true, role: "status", "aria-live": "polite" });
    function say(node, text, kind = "") {
      node.textContent = text || "";
      node.className = `inline-msg${kind ? ` is-${kind}` : ""}`;
      node.hidden = !text;
    }

    // Block and Report: one click each. The room ends at once and the next search starts, with a line saying so.
    const blockBtn = el("button", { type: "button", className: "qbtn danger sm", disabled: true, onClick: () => doBlock() }, icon("ban"), el("span", { text: "Block" }));
    const reportBtn = el("button", { type: "button", className: "qbtn danger sm", disabled: true, onClick: () => doReport() }, icon("flag"), el("span", { text: "Report" }));
    async function doBlock() {
      if (ending || !activeMatch) return;
      blockBtn.disabled = reportBtn.disabled = true;
      if (!activeSocket?.send({ block: true })) {
        const res = await matchBlock(cfg.relay, { queueToken: match.queueToken, peerMatchId: match.peerMatchId, matchReceipt: match.matchReceipt });
        if (!guard.isCurrent(roomGen)) return;
        if (!res.ok) {
          say(safetyStatus, friendlyError(res.data?.error || "network_error"), "error");
          blockBtn.disabled = reportBtn.disabled = false;
          return;
        }
        activeSocket?.send({ next_stranger: true });
        ending = true;
        startMatching({ notice: "Blocked. You won't be matched with them again for a day." });
      }
    }
    function doReport() {
      if (ending) return;
      blockBtn.disabled = reportBtn.disabled = true;
      if (!activeSocket?.send({ report: {} })) {
        say(safetyStatus, friendlyError("network_error"), "error");
        blockBtn.disabled = reportBtn.disabled = false;
      }
    }

    const controls = createRoomControls({
      allowVoteSkip: true,
      isHost: false,
      onVoteSkip: () => {
        const n = activePlayer?.now;
        const yt_id = n?.track?.yt_id || "";
        const start = Number(n?.start);
        activeSocket?.send(yt_id && Number.isFinite(start) ? { vote_skip: { yt_id, start } } : { vote_skip: true });
      },
      onLeave: () => {
        activeSocket?.send({ next_stranger: true });
        showEnded("You left the chat", "Match with someone new whenever you're ready.");
      },
      onHandoff: () => activeSocket?.send({ handoff_mint: true }),
    });

    const reactionsPanel = createReactionsPanel({
      onReact: (word) => activeSocket?.send({ react: { e: { [word]: 1 } } }),
      onChip: (id) => activeSocket?.send({ chip: { id } }),
    });
    activeReactionsPanel = reactionsPanel;

    // "typing": what you do is sent (never the words); what the other does is shown above the message box
    const typingOut = createSignalSender((on) => activeSocket?.send({ typing: on }));
    const typingIn = createSignalBoard((ids) => chatPanel.setTyping([...ids].filter((id) => id !== selfMember.id).map(() => partnerName)));
    const pickingIn = createSignalBoard((ids) => {
      partnerPicking = [...ids].some((id) => id !== selfMember.id);
      updateTurn();
    });
    activeBoards.push(typingIn, pickingIn);
    const pickingOut = createSignalSender((on) => activeSocket?.send({ picking: on }), { refreshMs: 5000, idleMs: 12000 });

    const chatPanel = createChatPanel({
      maxChars: 240,
      onSend: (text) => (activeSocket?.send({ chat: { text } }) ? undefined : false),
      onTyping: (on, opts) => (on ? typingOut.poke() : typingOut.stop(opts)),
    });
    chatPanel.setHead(el("span", { className: "dim chat-head-l", text: "If someone is not kind:" }), blockBtn, reportBtn);

    // Aux: one search box, and the songs waiting below it.
    const queueList = el("ul", { className: "queue-list", "aria-label": "Aux queue" });
    const queueCountEl = el("span", { className: "dim", text: "0 up next" });
    const queueNotice = el("p", { className: "inline-msg", hidden: true, role: "status", "aria-live": "polite" });

    function enqueueTrack(track) {
      queueNotice.hidden = true;
      const sent = activeSocket?.send({ queue_add: { track } }) ? true : false;
      if (sent && isPhone()) setTimeout(closeSheet, 700); // on a phone the sheet covers the stage: let "Added" be read, then show it
      return sent;
    }
    const omnibox = createOmnibox({
      relay: cfg.relay,
      idPrefix: "duet",
      onPick: enqueueTrack,
      onPicking: (on) => (on ? pickingOut.poke() : pickingOut.stop()),
      onDesktop: () => activeSocket?.send({ handoff_mint: true }),
    });
    activeOmnibox = omnibox;

    const auxPanel = el(
      "section",
      { className: "side-sec col", "aria-label": "Share the aux" },
      el("div", { className: "label" }, el("h2", { text: "Pass the aux" }), queueCountEl),
      el("div", { className: "omni-slot" }, omnibox.el),
      queueNotice,
      queueList,
    );

    const frame = createRoomFrame({
      tabs: [
        { id: "chat", label: "Chat", icon: "chat", panel: chatPanel.el },
        { id: "queue", label: "Aux", icon: "queue", panel: auxPanel },
      ],
      menu: [controls.el],
      reactions: reactionsPanel,
      leave: controls.leaveBtn,
      skip: controls.skipBtn,
      extraTop: [nextBtn],
      headTitle: "Stranger",
      quietHead: true,
      relay: cfg.relay,
      onStarter: (track) => enqueueTrack(track),
      picked: (now) => (now?.by ? (selfMember.id && now.by === selfMember.id ? "You picked this" : `${partnerName} picked this`) : ""),
    });
    activeFrame = frame;
    frame.side.select("chat");
    const factsEl = frame.stage.factsEl;
    frame.stage.titleEl.textContent = "Meet a stranger over a song";
    renderFacts(factsEl, ["Connecting..."]);
    frame.stage.banner.append(el("p", { className: `ice-line${match.matchKind === "tag" ? " is-tag" : ""}`, text: iceLine(match) }), partnerCard);
    frame.stage.note.append(hintLine, controls.statusEl, safetyStatus);

    // Escape twice: the next stranger (a hint after the first). Never while typing; Escape once still closes what is open.
    activeNextKey = createNextKey({ onNext: () => leaveToNext(), hint: (t) => {
      say(hintLine, t, "warn");
      nextBtn.classList.toggle("armed", Boolean(t));
    } });

    // Whose turn it is, at a glance, in one line: who picked this song, who is next, Add a song.
    const meAv = avatar(displayName, { size: "lg" });
    const themAv = avatar(partnerName, { size: "lg" });
    const turnLabel = el("span", { className: "turn-label sr", text: "" });
    const turnGo = el(
      "button",
      {
        type: "button",
        className: "btn turn-go",
        onClick: () => {
          frame.side.open("queue");
          omnibox.focus();
        },
      },
      icon("search"),
      el("span", { text: "Pick a song" }),
    );
    const meK = el("b", { className: "k" });
    const meS = el("span", { className: "s" });
    const themK = el("b", { className: "k" });
    const themS = el("span", { className: "s" });
    const turnEl = el(
      "div",
      { className: "turn", role: "group", "aria-label": "Whose turn on the aux" },
      el("div", { className: "who2 me", dataset: { who: "me" } }, meAv, el("span", { className: "txt" }, meK, meS)),
      el("span", { className: "arrow", "aria-hidden": "true" }, icon("next")),
      el("div", { className: "who2 them", dataset: { who: "them" } }, themAv, el("span", { className: "txt" }, themK, themS)),
      turnGo,
      turnLabel,
    );
    frame.stage.strip.appendChild(turnEl);
    // a full line for a wide strip, a short one for a phone
    const setK = (node, full, short) => {
      clear(node);
      node.append(el("span", { className: "kl", text: full }), el("span", { className: "ks", text: short }));
      return full;
    };
    let lastTurnKey = "";
    function updateTurn() {
      const playing = Boolean(currentNow?.track && currentNow.playing);
      let owner = null; // who picked the song on screen (or the last one): "me" | "them" | null
      if (playing) owner = currentNow.by ? (currentNow.by === selfMember.id ? "me" : "them") : null;
      else if (lastPlayedBy) owner = lastPlayedBy === selfMember.id ? "me" : "them";
      themAv.textContent = (partnerName.trim()[0] || "?").toUpperCase();
      meAv.textContent = (selfMember.name?.trim()?.[0] || displayName.trim()[0] || "?").toUpperCase();
      const title = (playing ? currentNow.track?.name : lastPlayedTrack?.name) || "";
      const parts = { me: { k: meK, s: meS }, them: { k: themK, s: themS } };
      const other = owner === "me" ? "them" : "me";
      for (const id of ["me", "them"]) {
        const w = turnEl.querySelector(`.who2.${id}`);
        const isThen = owner ? id === owner : id === "me";
        w.classList.toggle("then", isThen && owner !== null);
        w.classList.toggle("next", !isThen || owner === null);
        w.classList.toggle("now", id === owner);
        w.querySelector(".av").classList.toggle("on", id === owner);
        if (id === owner) w.setAttribute("aria-current", "true");
        else w.removeAttribute("aria-current");
      }
      let label;
      let otherLine = "";
      if (owner === null) {
        // nobody has picked yet: the aux is open to both
        turnEl.classList.add("open");
        label = setK(meK, "Aux is open", "Aux is open");
        meS.textContent = "Put a song on";
        setK(themK, partnerName, partnerName);
        themS.textContent = partnerPicking ? "Picking a song…" : "Here too";
      } else {
        turnEl.classList.remove("open");
        const p = parts[owner];
        const q = parts[other];
        const mine = owner === "me";
        label = setK(p.k, mine ? (playing ? "Your song is on" : "Your song ended") : playing ? `${partnerName}'s song is on` : `${partnerName}'s song ended`, mine ? "Your song" : `${partnerName}'s song`);
        p.s.textContent = title;
        otherLine = setK(q.k, other === "me" ? (playing ? "Your turn next" : "Your turn") : playing ? `${partnerName} is next` : `${partnerName}'s turn`, other === "me" ? "Your turn" : playing ? `${partnerName} next` : `${partnerName}'s turn`);
        q.s.textContent = other === "them" && partnerPicking ? "Picking a song…" : other === "me" ? (playing ? "Add one for after" : "Pick the next song") : playing ? "Their pick follows" : "Waiting for their pick";
      }
      turnEl.classList.toggle("is-picking", partnerPicking);
      turnLabel.textContent = partnerPicking ? `${label}. ${partnerName} is picking a song.` : label;
      turnEl.classList.toggle("ended", !playing && owner !== null);
      const key = `${owner}|${playing}`;
      if (key !== lastTurnKey && lastTurnKey !== "") {
        announce(owner === null ? label : `${label}. ${otherLine}.`);
        turnEl.classList.remove("changed");
        void turnEl.offsetWidth;
        if (motionOk()) turnEl.classList.add("changed");
      }
      lastTurnKey = key;
    }

    activePlayer = new SyncPlayer(frame.mounts, {
      onEmbedFailed: (code, meta) => activeSocket?.send({
        embed_failed: {
          code,
          ...(meta?.yt_id ? { yt_id: meta.yt_id } : {}),
          ...(Number.isFinite(meta?.start) ? { start: meta.start } : {}),
        },
      }),
    });
    frame.watch(activePlayer);

    // From the match moment: the cover and the two of you settle into the bar and the strip.
    if (from) {
      settle([
        { from: from.art, to: frame.bar.coverSlot },
        { from: from.me, to: meAv },
        { from: from.them, to: themAv },
      ]);
    }

    function noteTrade(track, by) {
      traded.add(track, by ? (selfMember.id && by === selfMember.id ? "me" : "them") : "", partnerName);
    }

    function updateAuxBanner() {
      updateTurn();
      if (!currentNow?.track || !currentNow.playing) {
        activePlayer?.setAuxLabel(lastPlayedTrack ? (lastPlayedBy && lastPlayedBy === selfMember.id ? `${partnerName}'s turn on the aux — or add another song` : "Your turn on the aux — pick the next song") : "Aux is open — put a song on");
        return;
      }
      if (currentNow.by && selfMember.id && currentNow.by === selfMember.id) activePlayer?.setAuxLabel("Your turn on the aux");
      else if (currentNow.by) activePlayer?.setAuxLabel(`${partnerName}'s turn on the aux`);
      else activePlayer?.setAuxLabel("Listening together");
    }

    function renderQueue(items) {
      const list = Array.isArray(items) ? items : [];
      queueCountEl.textContent = `${list.length} up next`;
      frame.side.badge("queue", list.length || null);
      clear(queueList);
      if (list.length === 0) {
        queueList.appendChild(el("li", { className: "host-note", text: "Nothing queued yet. Search above and tap a song to put it on." }));
        return;
      }
      for (const item of list) {
        const tr = item.track || {};
        const owner = item.by && selfMember.id && item.by === selfMember.id ? "You" : item.byName || partnerName;
        queueList.appendChild(
          el(
            "li",
            { className: "row queue-item" },
            cover(tr),
            el(
              "div",
              { className: "queue-item-main" },
              el("p", { className: "t ell queue-item-title", text: tr.name || "Untitled" }),
              el("p", { className: "s ell queue-item-sub", text: `${formatArtists(tr.artists) ? `${formatArtists(tr.artists)} · ` : ""}Added by ${owner}` }),
            ),
            el("span", { className: "m queue-item-dur", text: tr.duration_ms ? formatTime(tr.duration_ms / 1000) : "" }),
          ),
        );
      }
    }

    function showPartnerLeft() {
      if (ending) return;
      const text = `${partnerName} has left the chat. Thanks for sharing your music with them.`;
      clear(partnerCard);
      partnerCard.append(
        el("span", { className: "left-text", text }),
        el("button", { type: "button", className: "btn", text: "Find someone new", onClick: (ev) => { ev.currentTarget.disabled = true; leaveToNext(); } }),
      );
      partnerCard.hidden = false;
      if (isPhone()) closeSheet(); // nothing left to chat about: the kind line and its button are what to see
      renderFacts(factsEl, [`${partnerName} left`]);
      chatPanel.addSystem(`${partnerName} left.`);
      chatPanel.setEnabled(false, "They left", { showNotice: false });
      blockBtn.disabled = reportBtn.disabled = true;
      announce(`${partnerName} left the chat.`);
    }

    function handleRoster(members) {
      const list = Array.isArray(members) ? members : [];
      seatedCount = list.length;
      const other = list.find((m) => m.id && m.id !== selfMember.id);
      if (other?.name) partnerName = other.name;
      if (other?.id) partnerId = other.id;
      if (seatedCount >= 2) {
        bothSeatedEver = true;
        renderFacts(factsEl, [`With ${partnerName}`]);
        partnerCard.hidden = true;
        blockBtn.disabled = reportBtn.disabled = false;
        if (chatEnabledByRelay) chatPanel.setEnabled(true);
      } else if (bothSeatedEver) {
        showPartnerLeft();
      } else {
        renderFacts(factsEl, ["Waiting for partner"]);
      }
      updateAuxBanner();
    }

    const sock = new RoomSocket({
      relayOrigin: cfg.relay,
      door: match.door,
      ticket: match.ticket,
      onEvent: ({ type, msg, roster }) => {
        if (!guard.isCurrent(roomGen)) {
          sock.close(1000, "stale");
          return;
        }
        if (type !== "frame") return;
        if (msg.authed) {
          selfMember = msg.self || selfMember;
          chatEnabledByRelay = msg.chat_enabled === true;
          if (Array.isArray(msg.chips)) reactionsPanel.setChips(msg.chips.slice(0, 9).map((id) => ({ id, label: CHIP_LABELS[id] || id })));
          currentNow = msg.now || null;
          chatPanel.setSong(currentNow);
          if (currentNow?.track) {
            lastPlayedTrack = currentNow.track;
            lastPlayedBy = currentNow.by || null;
            if (currentNow.playing) noteTrade(currentNow.track, currentNow.by);
          }
          for (const id of Array.isArray(msg.picking) ? msg.picking : []) pickingIn.set(id, true);
          activePlayer?.setNow(currentNow);
          renderQueue(msg.queue || []);
          handleRoster(roster);
          chatPanel.setEnabled(chatEnabledByRelay, "Chat is off right now", { noticeText: "Chat is turned off right now." });
          chatPanel.addSystem(`You're matched with ${partnerName}. ${match.matchKind === "tag" ? `${iceLine(match)}. ` : ""}Say hi!`);
          if (isPhone()) frame.side.open("chat"); // chat at once: the sheet is open under the video
          return;
        }
        if (msg.roster) handleRoster(roster);
        if (msg.typing) {
          if (msg.typing.id !== selfMember.id) typingIn.set(msg.typing.id, msg.typing.active === true);
        }
        if (msg.picking) {
          if (msg.picking.id !== selfMember.id) pickingIn.set(msg.picking.id, msg.picking.active === true);
        }
        if (msg.partner_left) showPartnerLeft();
        let endedByTrackFinish = false;
        if (msg.skip) {
          controls.setSkipVotes(0, 0);
          if (msg.skip.reason === "track_ended") endedByTrackFinish = true;
        }
        if (msg.now !== undefined) {
          currentNow = msg.now;
          chatPanel.setSong(currentNow);
          if (currentNow?.track && currentNow.playing) {
            lastPlayedTrack = currentNow.track;
            lastPlayedBy = currentNow.by || null;
            noteTrade(currentNow.track, currentNow.by);
            activePlayer?.setNow(currentNow);
          } else if (endedByTrackFinish || (currentNow && !currentNow.playing && lastPlayedTrack)) {
            activePlayer?.setEnded({
              title: lastPlayedTrack?.name || currentNow?.track?.name || "",
              artist: formatArtists(lastPlayedTrack?.artists || currentNow?.track?.artists),
              track: lastPlayedTrack || currentNow?.track || null,
              turnText: "", // the turn strip above says whose turn it is; say it once
            });
          } else {
            activePlayer?.setNow(currentNow);
          }
          controls.setSkipVotes(0, 0);
          updateAuxBanner();
        }
        if (Array.isArray(msg.queue)) renderQueue(msg.queue);
        if (msg.vote_skip) {
          controls.setSkipVotes(msg.vote_skip.votes, msg.vote_skip.needed);
          controls.setStatus(`Skip votes: ${msg.vote_skip.votes} of ${msg.vote_skip.needed}.`);
        }
        if (msg.reacts?.e) {
          reactionsPanel.applyBatch(msg.reacts.e);
          frame.react(msg.reacts.e);
        }
        if (msg.chip?.id) {
          const sender = msg.chip.from === selfMember.id ? "You" : partnerName;
          reactionsPanel.showChip(sender, CHIP_LABELS[msg.chip.id] || msg.chip.id);
        }
        if (msg.chat) {
          if (msg.chat.enabled === false) {
            chatEnabledByRelay = false;
            chatPanel.setEnabled(false, "Chat is off right now", { noticeText: "Chat was turned off." });
          } else if (typeof msg.chat.text === "string") {
            const isOwn = isFromSelf(msg.chat, selfMember.id);
            if (!isOwn && partnerId) typingIn.set(partnerId, false);
            chatPanel.addMessage(msg.chat, { self: isOwn, name: partnerName });
            if (!isOwn && frame.side.picked !== "chat") frame.side.badge("chat", "•");
          }
        }
        if (msg.handoff?.code) controls.triggerHandoff(msg.handoff.code);
        if (msg.handoff?.pending) controls.setStatus("Noobify Desktop is connecting to take over your seat...", "ok");
        if (msg.handoff_complete) controls.setStatus("Moved to Noobify Desktop.", "ok");
        if (msg.blocked) {
          ending = true;
          startMatching({ notice: "Blocked. You won't be matched with them again for a day." });
          return;
        }
        if (msg.reported) {
          ending = true;
          startMatching({ notice: "Reported and blocked. Thank you. Looking for someone new." });
          return;
        }
        if (msg.leaving_for_next) return;
        if (msg.duet_ended || msg.ended) {
          if (ending) return;
          showEnded("This chat ended", "The room closed. Match with someone new whenever you're ready.");
          return;
        }
        if (msg.error) {
          const text = friendlyError(msg.error, msg.scope);
          if (["playable_id_required", "duration_required", "track_too_long", "queue_full", "queue_quota", "blocked_text", "media_url_forbidden"].includes(msg.error)) {
            queueNotice.textContent = text;
            queueNotice.className = "inline-msg is-error";
            queueNotice.hidden = false;
          } else if (msg.error === "vote_required_to_override") {
            controls.setStatus(text, "warn");
          } else if (msg.error === "report_too_soon") {
            say(safetyStatus, text, "warn");
            if (seatedCount >= 2) blockBtn.disabled = reportBtn.disabled = false;
          } else if (msg.error === "rate_limited" && msg.scope === "react") {
            reactionsPanel.setNotice(text, true);
          } else {
            chatPanel.showError(msg.error, msg.scope);
          }
        }
      },
      onClose: ({ code, byUser }) => {
        if (byUser || !guard.isCurrent(roomGen) || ending) return;
        if (code === 4010) {
          controls.setStatus("Moved to Noobify Desktop.", "ok");
          return;
        }
        if (code === 4001) {
          showEnded("This chat ended", "The room closed. Match with someone new whenever you're ready.");
          return;
        }
        showEnded("Connection closed", "The connection dropped. Match again whenever you're ready.", "warn");
      },
    });
    activeSocket = sock;
    sock.connect();
  }

  showStart(reloadedNote, "warn");
}
