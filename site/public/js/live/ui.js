// Shared UI components for /live/ pages: staging bootstrap, compact banner, single-row
// sub-nav, accessible dialogs and menus, reactions, chat, add-song dialog, and unified room controls.

import { icon } from "./icons.js";
import { initProfile, avatar } from "./frame.js";
import { resolveStagingConfig, liveHref } from "./config.js";
import { createAnnouncementThrottler } from "./guard.js";
import { el, clear, REACT_LIST, safeHandoffUri, friendlyError, formatArtists } from "./safe.js";
import { plain } from "./recap.js";
import { legalLinks, consentCaption } from "./consent.js";

export function bootStagingPage(currentRoute) {
  const cfg = resolveStagingConfig();
  const inertEl = document.getElementById("live-inert");
  const shellEl = document.getElementById("live-shell");
  if (!cfg.staging && !cfg.live) {
    if (inertEl) inertEl.hidden = false;
    if (shellEl) shellEl.hidden = true;
    document.querySelector(".skip")?.setAttribute("href", "#live-inert");
    return null;
  }
  // one <main> at a time: the page's own takes over from the 404-style one
  inertEl?.remove();
  if (shellEl) shellEl.hidden = false;

  const bannerMount = document.getElementById("staging-banner-mount");
  let bannerEl = null;
  let statusTextEl = null;
  if (bannerMount && cfg.staging) {
    clear(bannerMount);
    const defaultText = cfg.overrideUsed
      ? "Local preview · Second tab"
      : cfg.overrideRejected
        ? "Local preview · Invalid tab override ignored"
        : "Local preview · Not live on noobify.xyz";
    statusTextEl = el("span", { className: "staging-text sr", text: defaultText });
    bannerEl = el(
      "div",
      { className: "staging-banner", role: "region", "aria-label": defaultText, title: defaultText },
      el("span", { className: "staging-dot", "aria-hidden": "true" }),
      el("span", { className: "staging-label", "aria-hidden": "true", text: "Preview" }),
      statusTextEl,
    );
    bannerMount.appendChild(bannerEl);
  }

  const navMount = document.getElementById("live-nav-mount");
  if (navMount) {
    clear(navMount);
    const links = [
      { id: "hub", label: "Home", href: "/live/" },
      { id: "rooms", label: "Rooms", href: "/live/rooms" },
      { id: "radio", label: "Radio", href: "/live/radio" },
      { id: "duet", label: "Strangers", href: "/live/duet" },
    ];
    const nav = el(
      "nav",
      { className: "live-nav", "aria-label": "Live sections" },
      links.map((item) =>
        el("a", {
          href: liveHref(item.href, cfg),
          "aria-current": item.id === currentRoute ? "page" : null,
        }, item.label),
      ),
    );
    navMount.appendChild(nav);
  }

  initProfile();

  return {
    cfg,
    setBannerState(reachable, note) {
      if (!bannerEl) return;
      bannerEl.classList.toggle("is-down", !reachable);
      const nextText = note
        ? note
        : reachable
          ? cfg.overrideUsed
            ? "Local preview · Second tab"
            : "Local preview · Not live on noobify.xyz"
          : "Local preview · Server offline";
      bannerEl.title = nextText;
      bannerEl.setAttribute("aria-label", nextText);
      if (statusTextEl) statusTextEl.textContent = nextText;
    },
  };
}

// Native accessible <dialog>: moves focus inside on open, closes on Escape / backdrop / X,
// and restores focus to the triggering element on close.
export function createDialog({ title, triggerEl = null, contentEl, onClose } = {}) {
  const headingId = `dlg-${Math.random().toString(36).slice(2, 8)}`;
  const closeBtn = el("button", {
    type: "button",
    className: "dialog-close",
    "aria-label": "Close dialog",
    text: "\u00D7",
    onClick: () => close(),
  });
  const dialog = el(
    "dialog",
    { className: "live-dialog", "aria-labelledby": headingId },
    el("div", { className: "dialog-head" }, el("h2", { id: headingId, text: title || "" }), closeBtn),
    el("div", { className: "dialog-body" }, contentEl),
  );

  let activeTrigger = triggerEl;
  function close() {
    if (dialog.open) dialog.close();
  }

  dialog.addEventListener("close", () => {
    onClose?.();
    if (activeTrigger && typeof activeTrigger.focus === "function" && activeTrigger.isConnected) {
      activeTrigger.focus();
    }
  });
  dialog.addEventListener("click", (ev) => {
    if (ev.target === dialog) close();
  });

  document.body.appendChild(dialog);

  return {
    el: dialog,
    open(newTriggerEl) {
      if (newTriggerEl) activeTrigger = newTriggerEl;
      if (!dialog.open) dialog.showModal();
      const focusable = dialog.querySelector("input:not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not(.dialog-close):not([disabled])");
      (focusable || closeBtn).focus();
    },
    close,
    destroy() {
      if (dialog.open) dialog.close();
      dialog.remove();
    },
  };
}

// Accessible confirmation dialog built on createDialog (2-step safety actions, Escape closes).
export function createConfirmDialog({ title, body, confirmLabel = "Confirm", danger = false, onConfirm } = {}) {
  let dlg = null;
  const cancelBtn = el("button", {
    type: "button",
    className: "qbtn",
    text: "Cancel",
    onClick: () => dlg?.close(),
  });
  const okBtn = el("button", {
    type: "button",
    className: danger ? "qbtn danger" : "btn",
    text: confirmLabel,
    onClick: async () => {
      okBtn.disabled = true;
      try {
        await onConfirm?.();
      } finally {
        okBtn.disabled = false;
        dlg?.close();
      }
    },
  });
  const content = el(
    "div",
    { className: "dialog-stack" },
    el("p", { className: "dialog-copy", text: body }),
    el("div", { className: "dialog-actions" }, cancelBtn, okBtn),
  );
  dlg = createDialog({ title, contentEl: content });
  return dlg;
}

// Accessible dropdown menu matching noobify.js's <details class="theme-menu"> behaviour:
// Escape closes and returns focus to <summary>, outside clicks close, Arrow keys move between items.
export function createMoreMenu({ label = "More", ariaLabel = "More room actions", items = [] } = {}) {
  const summary = el(
    "summary",
    { className: "more-summary", "aria-label": ariaLabel },
    el("span", { text: label }),
    el("span", { className: "more-caret", "aria-hidden": "true", text: "\u25BE" }),
  );
  const list = el("div", { className: "more-list", role: "group", "aria-label": ariaLabel });
  const details = el("details", { className: "more-menu" }, summary, list);

  for (const item of items) {
    const btn = el("button", {
      type: "button",
      className: item.danger ? "more-item is-danger" : "more-item",
      text: item.label,
      onClick: () => {
        details.open = false;
        item.onClick?.(summary);
      },
    });
    list.appendChild(btn);
  }

  details.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && details.open) {
      e.preventDefault();
      details.open = false;
      summary.focus();
    }
    if ((e.key === "ArrowDown" || e.key === "ArrowUp") && details.open) {
      const btns = [...list.querySelectorAll("button:not([disabled])")];
      if (!btns.length) return;
      e.preventDefault();
      const idx = btns.indexOf(document.activeElement);
      const next = idx < 0 ? 0 : (idx + (e.key === "ArrowDown" ? 1 : -1) + btns.length) % btns.length;
      btns[next].focus();
    }
  });
  details.addEventListener("toggle", () => {
    if (details.open) {
      list.querySelector("button:not([disabled])")?.focus();
    }
  });

  const onDocClick = (e) => {
    if (details.open && !details.contains(e.target)) details.open = false;
  };
  document.addEventListener("click", onDocClick);

  return {
    el: details,
    summary,
    destroy() {
      document.removeEventListener("click", onDocClick);
    },
  };
}

export function renderFacts(container, parts) {
  clear(container);
  for (const part of parts) {
    if (!part) continue;
    container.appendChild(el("span", { className: "fact-item", text: part }));
  }
}

export function createReconnectBanner() {
  const dotEl = el("span", { className: "reconnect-dot", "aria-hidden": "true" });
  const textEl = el("span", { className: "reconnect-copy", text: "" });
  const retryBtn = el("button", { type: "button", className: "qbtn sm", text: "Retry now", hidden: true });
  const backBtn = el("button", { type: "button", className: "qbtn sm", text: "Back to rooms", hidden: true });
  const actionsEl = el("div", { className: "reconnect-actions" }, retryBtn, backBtn);
  const root = el(
    "div",
    { className: "reconnect-banner", role: "status", "aria-live": "polite", hidden: true },
    dotEl,
    textEl,
    actionsEl,
  );
  return {
    el: root,
    show(message, { onRetry, onBack } = {}) {
      textEl.textContent = message;
      if (onRetry) {
        retryBtn.hidden = false;
        retryBtn.onclick = onRetry;
      } else {
        retryBtn.hidden = true;
      }
      if (onBack) {
        backBtn.hidden = false;
        backBtn.onclick = onBack;
      } else {
        backBtn.hidden = true;
      }
      actionsEl.hidden = retryBtn.hidden && backBtn.hidden;
      root.hidden = false;
    },
    hide() {
      root.hidden = true;
    },
  };
}

// The three that float up the page (fire, heart, note), then the room's other words.
const MAIN_REACTS = [
  { id: "fire", label: "Fire", icon: "fire" },
  { id: "heart", label: "Love", icon: "heart" },
  { id: "notes", label: "Groove", icon: "note" },
];

export function createReactionsPanel({ onReact, extraChips, onChip, announceIntervalMs = 4000 } = {}) {
  const counts = Object.create(null);
  const countEls = new Map();
  const feedEl = el("p", { className: "react-feed", text: "" });
  const announceEl = el("span", { className: "sr", role: "status", "aria-live": "polite", text: "" });
  const noticeEl = el("p", { className: "inline-msg", hidden: true });
  const throttler = createAnnouncementThrottler({
    intervalMs: announceIntervalMs,
    onAnnounce: (text) => {
      announceEl.textContent = text;
    },
  });

  const mainBtn = (r, cls) =>
    el(
      "button",
      {
        type: "button",
        className: `react-btn react-main ${cls}`.trim(),
        "aria-label": `React ${r.label}`,
        dataset: { react: r.id },
        onClick: () => {
          noticeEl.hidden = true;
          onReact?.(r.id);
        },
      },
      icon(r.icon),
    );
  // the bar's own three (a computer's bar has room for them; a phone opens the panel)
  const quickEl = el("div", { className: "react-quick", role: "group", "aria-label": "Quick reactions" }, MAIN_REACTS.map((r) => mainBtn(r, "q")));

  const reactBar = el(
    "div",
    { className: "react-bar", role: "group", "aria-label": "Send a reaction" },
    MAIN_REACTS.map((r) => mainBtn(r, "big")),
    REACT_LIST.filter((r) => !MAIN_REACTS.some((m) => m.id === r.id)).map((r) => {
      const cnt = el("span", { className: "react-cnt", text: "" });
      countEls.set(r.id, cnt);
      return el(
        "button",
        {
          type: "button",
          className: "react-btn",
          "aria-label": `React ${r.label}`,
          dataset: { react: r.id },
          onClick: () => {
            noticeEl.hidden = true;
            onReact?.(r.id);
          },
        },
        el("span", { className: "react-icon", "aria-hidden": "true", text: r.icon }),
        el("span", { className: "react-label sr", text: r.label }),
        cnt,
      );
    }),
  );

  const chipWrap = el("div", { className: "quick-chips", role: "group", "aria-label": "Quick signals", hidden: true });
  function fillChips(chips) {
    clear(chipWrap);
    if (!Array.isArray(chips) || chips.length === 0) {
      chipWrap.hidden = true;
      return;
    }
    chipWrap.hidden = false;
    for (const ch of chips) {
      chipWrap.appendChild(
        el("button", {
          type: "button",
          className: "chip-btn",
          dataset: { chip: ch.id },
          text: ch.label,
          onClick: () => {
            noticeEl.hidden = true;
            onChip?.(ch.id);
          },
        }),
      );
    }
  }
  fillChips(extraChips);

  const root = el(
    "section",
    { className: "react-pop-in", "aria-label": "Reactions" },
    reactBar,
    chipWrap,
    feedEl,
    announceEl,
    noticeEl,
  );

  return {
    el: root,
    quickEl,
    applyBatch(batch) {
      if (!batch || typeof batch !== "object") return;
      const parts = [];
      for (const [word, n] of Object.entries(batch)) {
        const add = Number(n) || 0;
        if (add <= 0) continue;
        counts[word] = (counts[word] || 0) + add;
        const ce = countEls.get(word);
        if (ce) ce.textContent = String(counts[word]);
        const meta = REACT_LIST.find((r) => r.id === word);
        parts.push(`${meta ? meta.icon : word} +${add}`);
      }
      if (parts.length) {
        const summary = `Room reacted: ${parts.join("  ")}`;
        feedEl.textContent = summary;
        throttler.push(summary);
      }
    },
    showChip(fromName, label) {
      const summary = `${fromName}: ${label}`;
      feedEl.textContent = summary;
      throttler.push(summary);
    },
    setNotice(text, isError = false) {
      noticeEl.textContent = text || "";
      noticeEl.hidden = !text;
      noticeEl.className = isError ? "inline-msg is-error" : "inline-msg";
    },
    setChips(chips) {
      fillChips(chips);
    },
    setDisabled(isDisabled) {
      const off = Boolean(isDisabled);
      for (const b of [...root.querySelectorAll("button"), ...quickEl.querySelectorAll("button")]) {
        b.disabled = off;
      }
    },
    destroy() {
      throttler.destroy();
    },
  };
}

const CHAT_KEPT = 60; // messages and events kept on the page
const BURST_MS = 60_000; // one person's messages this close together are one burst, under one name
const NEAR_BOTTOM = 48; // px: closer than this to the newest message, the chat keeps up by itself
export const WHO_HUES = 12; // --who-0 to --who-11 (relay/src/brand.js)

// Which of the name colours a person gets: from the id the relay gave their seat, so it is the same for everyone in
// the room and two people with one name still look like two people.
export function whoHue(id) {
  let h = 2166136261;
  for (const c of String(id)) h = Math.imul(h ^ c.codePointAt(0), 16777619);
  return ((h ^ (h >>> 15)) >>> 0) % WHO_HUES;
}

// Is this message from this very tab's seat? By the relay's ids only: a name is anyone's to take.
export const isFromSelf = (entry, selfId) => Boolean(entry?.from && selfId && entry.from === selfId);

// consent: { needed(): boolean, note, given() }: while needed, a caption under the form (note + a Terms link) says 18+ and Terms; sending records it.
export function createChatPanel({ maxChars = 240, onSend, onTyping, consent = null } = {}) {
  const statusBadge = el("span", { className: "chat-state", text: "Connecting..." });
  const logEl = el("div", { className: "chat-log", role: "log", "aria-live": "polite", "aria-label": "Room chat", tabindex: "-1" });
  const jumpBtn = el("button", { type: "button", className: "chat-jump", hidden: true, text: "New messages" });
  const logBox = el("div", { className: "chat-view" }, logEl, jumpBtn);
  const noticeEl = el("p", { className: "inline-msg", hidden: true, role: "status", "aria-live": "polite" });
  const inputEl = el("input", {
    type: "text",
    maxlength: String(maxChars),
    placeholder: "Say something…",
    "aria-label": "Chat message",
    autocomplete: "off",
  });
  const sendBtn = el("button", { type: "submit", className: "btn", text: "Send" });
  const typingEl = el("p", { className: "typing-line", role: "status", "aria-live": "off", hidden: true });
  const headSlot = el("div", { className: "chat-head", hidden: true });
  const formEl = el(
    "form",
    {
      className: "chat-form",
      onSubmit: (ev) => {
        ev.preventDefault();
        if (!enabled || reconnecting) return;
        const text = inputEl.value.trim();
        if (!text) return;
        noticeEl.hidden = true;
        if (onSend?.(text) !== false) {
          inputEl.value = "";
          onTyping?.(false, { quiet: true });
          if (consent?.needed()) {
            consent.given();
            syncConsent();
          }
        }
      },
    },
    inputEl,
    sendBtn,
  );
  const consentNote = consent?.note ? consentCaption(consent.note, "chat-caption") : null;
  if (consentNote) consentNote.hidden = true;
  const consentLinks = legalLinks("chat-legal");
  consentLinks.hidden = true;
  function syncConsent() {
    const need = Boolean(consent?.needed());
    if (consentNote) consentNote.hidden = !need;
    consentLinks.hidden = !need;
  }
  inputEl.addEventListener("input", () => onTyping?.(inputEl.value.trim().length > 0));
  inputEl.addEventListener("blur", () => onTyping?.(false));

  const root = el(
    "section",
    { className: "chat-panel col", "aria-label": "Chat" },
    headSlot,
    logBox,
    typingEl,
    noticeEl,
    formEl,
    consentNote,
    consentLinks,
    statusBadge,
  );
  syncConsent();

  let enabled = false;
  let reconnecting = false;
  let burst = null; // the last run of messages: { from, self, at, linesEl }
  let song = null; // what was playing when last told

  // ---- keeping up: the newest message stays in view while the reader is at the end, and only then ----
  let following = true;
  let seenHeight = 0;
  const toEnd = () => {
    logEl.scrollTop = logEl.scrollHeight;
    jumpBtn.hidden = true;
  };
  logEl.addEventListener("scroll", () => {
    if (!logEl.clientHeight || logEl.clientHeight !== seenHeight) return; // hidden or just resized: not the reader
    following = logEl.scrollHeight - logEl.scrollTop - logEl.clientHeight <= NEAR_BOTTOM;
    if (following) jumpBtn.hidden = true;
  });
  // another tab of the panel, the phone's keyboard, a turned phone: the end stays the end
  new ResizeObserver(() => {
    seenHeight = logEl.clientHeight;
    if (seenHeight && following) toEnd();
  }).observe(logEl);
  jumpBtn.addEventListener("click", () => {
    following = true;
    toEnd();
    logEl.focus({ preventScroll: true });
  });
  function added() {
    // the oldest go first; what the reader is looking at stays where it is
    const all = logEl.querySelectorAll(".chat-line, .chat-sys");
    for (let i = 0; i < all.length - CHAT_KEPT; i++) {
      const was = logEl.scrollHeight;
      const group = all[i].closest(".chat-group");
      all[i].remove();
      if (group && !group.querySelector(".chat-line")) group.remove();
      if (!following) logEl.scrollTop -= was - logEl.scrollHeight;
    }
    if (following) toEnd();
    else jumpBtn.hidden = false;
  }
  // One message at a time is in the tab order (the newest); the arrows walk through the others and show their times.
  const lines = () => [...logEl.querySelectorAll(".chat-line")];
  logEl.addEventListener("keydown", (ev) => {
    const list = lines();
    const i = list.indexOf(ev.target);
    const to = { ArrowUp: i - 1, ArrowDown: i + 1, Home: 0, End: list.length - 1 }[ev.key];
    if (i < 0 || !list[to]) return;
    ev.preventDefault();
    list[i].tabIndex = -1;
    list[to].tabIndex = 0;
    list[to].focus();
  });

  function syncFormDisabled() {
    const canSend = enabled && !reconnecting;
    sendBtn.disabled = !canSend;
    root.classList.toggle("off", !enabled);
    // Keep input editable during brief reconnects so typed text is never lost.
    inputEl.disabled = !enabled;
  }

  return {
    el: root,
    inputEl,
    sendBtn,
    // A row of buttons above the messages (Block and Report in a duet).
    setHead(...nodes) {
      clear(headSlot);
      for (const n of nodes) if (n) headSlot.appendChild(n);
      headSlot.hidden = !headSlot.firstChild;
    },
    // "Sam is typing…"; names is the list of people typing now (none hides the line).
    setTyping(names) {
      const list = (names || []).filter(Boolean);
      typingEl.hidden = list.length === 0;
      typingEl.textContent = list.length === 0 ? "" : list.length === 1 ? `${list[0]} is typing…` : list.length === 2 ? `${list[0]} and ${list[1]} are typing…` : "Several people are typing…";
    },
    setEnabled(isOn, badgeText, { showNotice = true, noticeText = "" } = {}) {
      enabled = Boolean(isOn);
      syncFormDisabled();
      statusBadge.textContent = reconnecting ? "Reconnecting..." : enabled ? "Chat on" : badgeText || "Chat off";
      const msg = noticeText || badgeText || "";
      if (!enabled && showNotice && msg) {
        noticeEl.textContent = msg;
        noticeEl.className = "inline-msg is-warn";
        noticeEl.hidden = false;
      } else if (enabled || !showNotice) {
        if (noticeEl.classList.contains("is-warn")) noticeEl.hidden = true;
      }
    },
    setReconnecting(isReconnecting) {
      reconnecting = Boolean(isReconnecting);
      syncFormDisabled();
      if (reconnecting) {
        statusBadge.textContent = "Reconnecting...";
      } else {
        statusBadge.textContent = enabled ? "Chat on" : "Chat off";
      }
    },
    // self: it came from this tab's own seat (isFromSelf). name: what to call the sender instead of their own name.
    addMessage(entry, { self = false, name } = {}) {
      if (!entry || typeof entry.text !== "string") return;
      const at = Number(entry.at) || Date.now();
      const from = String(entry.from || "");
      if (!burst || burst.self !== self || burst.from !== from || at - burst.at > BURST_MS) {
        const who = name || entry.name || "Listener";
        const hue = `who-${whoHue(from || who)}`;
        const linesEl = el("div", { className: "chat-lines" });
        logEl.appendChild(
          self
            ? el("div", { className: "chat-group mine", role: "group", "aria-label": "Your messages" }, linesEl)
            : el(
                "div",
                { className: `chat-group ${hue}`, role: "group", "aria-label": `Messages from ${who}` },
                avatar(who),
                el("div", { className: "chat-said" }, el("span", { className: "chat-author", text: who }), linesEl),
              ),
        );
        burst = { from, self, linesEl };
      }
      burst.at = at;
      const when = new Date(at);
      for (const l of logEl.querySelectorAll('.chat-line[tabindex="0"]')) if (l !== document.activeElement) l.tabIndex = -1;
      burst.linesEl.appendChild(
        el(
          "p",
          { className: "chat-line", tabindex: "0" },
          el("span", { className: "chat-text", text: entry.text }),
          el("time", { className: "chat-time", datetime: when.toISOString(), text: when.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }) }),
        ),
      );
      added();
    },
    addSystem(text) {
      if (!text) return;
      burst = null;
      logEl.appendChild(el("p", { className: "chat-sys", text }));
      added();
    },
    // What is playing, whenever the relay says: a new song is an event in the chat, the one on arrival is not.
    setSong(now) {
      const title = plain(now?.track?.name);
      const by = plain(formatArtists(now?.track?.artists));
      const key = title ? `${title}\n${by}` : "";
      if (song !== null && key && key !== song) this.addSystem(`Now playing: ${title}${by ? ` by ${by}` : ""}`);
      if (key || song === null) song = key;
    },
    showError(code, scope) {
      noticeEl.textContent = friendlyError(code, scope);
      noticeEl.className = "inline-msg is-error";
      noticeEl.hidden = false;
    },
    clearNotice() {
      noticeEl.hidden = true;
    },
  };
}

// Single place for room playback/leave/handoff controls so future host-skip and host-close
// relay actions can be wired in a few lines without scattering controls across pages.
export function createRoomControls({
  allowVoteSkip = true,
  isHost = false,
  mode = "host-dj",
  inviteUrl = null,
  extraMenu = null,
  onVoteSkip,
  onLeave,
  onModeChange,
  onHandoff,
} = {}) {
  const statusEl = el("p", { className: "inline-msg", hidden: true, role: "status", "aria-live": "polite" });
  const modeBar = el("div", { className: "controls-mode" });
  const actionGrid = el("div", { className: "controls-grid" });

  let modeSelect = null;
  if (isHost && onModeChange) {
    modeSelect = el(
      "select",
      {
        "aria-label": "Queue mode",
        onChange: () => onModeChange(modeSelect.value),
      },
      el("option", { value: "host-dj", text: "Queue: Host picks" }),
      el("option", { value: "round-robin", text: "Queue: Taking turns" }),
      el("option", { value: "open", text: "Queue: Anyone can add" }),
    );
    modeSelect.value = mode;
    modeBar.appendChild(el("div", { className: "field mode-field" }, modeSelect));
  }

  let skipBtn = null;
  if (allowVoteSkip) {
    skipBtn = el("button", {
      type: "button",
      className: "qbtn skip-btn",
      "aria-label": "Vote to skip",
      onClick: () => {
        statusEl.hidden = true;
        onVoteSkip?.();
      },
    }, icon("next"), el("span", { text: "Vote to skip" }));
  }

  if (inviteUrl) {
    const copyBtn = el("button", {
      type: "button",
      className: "qbtn",
      text: "Copy invite link",
      onClick: async () => {
        try {
          if (navigator.clipboard?.writeText) {
            await navigator.clipboard.writeText(inviteUrl);
            copyBtn.textContent = "Invite copied";
            setTimeout(() => {
              copyBtn.textContent = "Copy invite link";
            }, 1800);
          } else {
            statusEl.textContent = `Invite link: ${inviteUrl}`;
            statusEl.className = "inline-msg";
            statusEl.hidden = false;
          }
        } catch {
          statusEl.textContent = `Invite link: ${inviteUrl}`;
          statusEl.className = "inline-msg";
          statusEl.hidden = false;
        }
      },
    });
    actionGrid.appendChild(copyBtn);
  }

  if (extraMenu) {
    actionGrid.appendChild(extraMenu);
  }

  if (onHandoff) {
    actionGrid.appendChild(
      el("button", {
        type: "button",
        className: "qbtn",
        text: "Open in Noobify Desktop",
        onClick: () => {
          statusEl.hidden = true;
          onHandoff();
        },
      }),
    );
  }

  const leaveBtn = el("button", {
    type: "button",
    className: "qbtn leave-btn",
    "aria-label": "Leave room",
    onClick: () => onLeave?.(),
  }, icon("leave"), el("span", { text: "Leave room" }));

  const hostNote = isHost
    ? el("p", {
        className: "host-note",
        text: "Leaving keeps the room open while others listen. It closes shortly after everyone leaves.",
      })
    : null;

  const root = el(
    "div",
    { className: "controls-wrap" },
    modeBar.childNodes.length ? modeBar : null,
    actionGrid,
    hostNote,
    statusEl,
  );

  let skipReconnecting = false;
  let skipAllowed = true;
  let skipReason = "";
  function syncSkipBtn() {
    if (!skipBtn) return;
    skipBtn.disabled = skipReconnecting || !skipAllowed;
    if (!skipAllowed && skipReason) {
      skipBtn.setAttribute("aria-label", skipReason);
      skipBtn.title = skipReason;
    } else {
      skipBtn.title = "";
    }
  }

  return {
    el: root,
    skipBtn,
    leaveBtn,
    statusEl,
    setSkipVotes(votes, needed) {
      if (!skipBtn) return;
      const text = votes > 0 && needed > 0 ? `Vote to skip (${votes}/${needed})` : "Vote to skip";
      skipBtn.lastChild.textContent = text;
      skipBtn.setAttribute("aria-label", !skipAllowed && skipReason ? skipReason : text); // the words are hidden on a phone; the name stays
    },
    setSkipAllowed(allowed, reason = "") {
      skipAllowed = Boolean(allowed);
      skipReason = reason || "";
      syncSkipBtn();
    },
    setMode(newMode) {
      if (modeSelect && newMode) modeSelect.value = newMode;
    },
    setReconnecting(isReconnecting) {
      skipReconnecting = Boolean(isReconnecting);
      syncSkipBtn();
      if (modeSelect) modeSelect.disabled = skipReconnecting;
    },
    setStatus(text, kind = "") {
      statusEl.textContent = text || "";
      statusEl.hidden = !text;
      statusEl.className = kind ? `inline-msg is-${kind}` : "inline-msg";
    },
    triggerHandoff(code) {
      const uri = safeHandoffUri(code);
      if (!uri) {
        statusEl.textContent = "Couldn't open Noobify Desktop right now. Try again.";
        statusEl.className = "inline-msg is-error";
        statusEl.hidden = false;
        return;
      }
      statusEl.textContent = "Opening Noobify Desktop — your seat moves over once the app connects.";
      statusEl.className = "inline-msg is-ok";
      statusEl.hidden = false;
      const a = document.createElement("a");
      a.href = uri;
      a.rel = "noopener";
      a.style.display = "none";
      document.body.appendChild(a);
      try {
        a.click();
      } catch {}
      document.body.removeChild(a);
    },
  };
}
