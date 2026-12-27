// /live/rooms: Public Rooms directory (vibe filter, Quick Join, Create) + live room.
// Unified Vote to skip + Host Leave room live in ui.js createRoomControls().

import { liveHref, CONSENT_SEND_NOTE, REGION_LINE } from "./config.js";
import { hasConsent, giveConsent } from "./consent.js";
import { createRoomGuard } from "./guard.js";
import {
  el,
  clear,
  MATCH_VIBES,
  vibeTitle,
  modeLabel,
  formatArtists,
  formatTime,
  isValidDoor,
  safeInviteUrl,
  safeArtUrl,
  friendlyError,
} from "./safe.js";
import {
  getRooms,
  getStations,
  quickJoinRoom,
  createPublicRoom,
  joinPublicRoom,
  RoomSocket,
} from "./relay.js";
import { SyncPlayer, preloadYouTubeApi } from "./player.js";
import { setView, $, cover, avatar, setName, getName, closeSheet, isPhone, motionOk } from "./frame.js";
import { icon } from "./icons.js";
import { createRoomFrame } from "./roomframe.js";
import {
  bootStagingPage,
  renderFacts,
  createReactionsPanel,
  createChatPanel,
  isFromSelf,
  createRoomControls,
  createReconnectBanner,
  createDialog,
} from "./ui.js";
import { createOmnibox } from "./omnibox.js";
import { createSignalSender, createSignalBoard } from "./typing.js";

const boot = bootStagingPage("rooms");
if (boot) {
  const { cfg, setBannerState } = boot;
  const app = document.getElementById("live-app");

  const guard = createRoomGuard();
  const liveAnnouncer = el("div", { className: "sr", role: "status", "aria-live": "polite" });
  document.body.appendChild(liveAnnouncer);
  function announce(text) {
    if (!text) return;
    liveAnnouncer.textContent = "";
    setTimeout(() => {
      liveAnnouncer.textContent = text;
    }, 30);
  }
  let activeSocket = null;
  let activePlayer = null;
  let activeReactionsPanel = null;
  let activeOmnibox = null;
  let activeBoards = [];
  let activeFrame = null;
  let activeCleanups = [];
  let dirRefreshCleanups = [];
  let reconnectTimer = null;
  let metaTimers = [];
  let activeHostKey = null; // Memory only — never put in URL or logs.
  let filterTag = "";
  let sortBy = "momentum";
  let displayName = "Listener";
  const ROOM_META_KEY = "noobify-room-meta";
  const ACTIVE_ROOM_KEY = "noobify-active-room";

  function readActiveRoomSession() {
    try {
      const raw = JSON.parse(sessionStorage.getItem(ACTIVE_ROOM_KEY) || "null");
      if (raw && typeof raw === "object" && isValidDoor(raw.door)) return raw;
      return null;
    } catch {
      return null;
    }
  }

  function saveActiveRoomSession(info) {
    if (!info || !isValidDoor(info.door)) return;
    try {
      sessionStorage.setItem(
        ACTIVE_ROOM_KEY,
        JSON.stringify({
          door: info.door,
          title: info.title || "",
          tag: info.tag || "",
          listed: info.listed === true,
        }),
      );
    } catch {}
  }

  function clearActiveRoomSession() {
    try {
      sessionStorage.removeItem(ACTIVE_ROOM_KEY);
    } catch {}
  }

  // Clicking top navigation tabs leaves the active room intentionally (unlike page reload).
  document.getElementById("live-nav-mount")?.addEventListener("click", (ev) => {
    if (ev.target?.closest?.("a")) clearActiveRoomSession();
  });

  function readSavedRoomMeta(door) {
    try {
      const map = JSON.parse(sessionStorage.getItem(ROOM_META_KEY) || "{}");
      return map && typeof map[door] === "object" ? map[door] : null;
    } catch {
      return null;
    }
  }

  function saveRoomMeta(door, title, tag) {
    if (!door || (!title && !tag)) return;
    try {
      const map = JSON.parse(sessionStorage.getItem(ROOM_META_KEY) || "{}");
      const prev = map && typeof map[door] === "object" ? map[door] : {};
      map[door] = { title: title || prev.title || "", tag: tag || prev.tag || "" };
      const keys = Object.keys(map);
      if (keys.length > 20) delete map[keys[0]];
      sessionStorage.setItem(ROOM_META_KEY, JSON.stringify(map));
    } catch {}
  }

  async function lookupRoomInDirectory(door) {
    for (const sort of ["fresh", "momentum"]) {
      const res = await getRooms(cfg.relay, { sort, limit: 50 });
      if (res.ok && Array.isArray(res.data?.rooms)) {
        const hit = res.data.rooms.find((r) => r.door === door);
        if (hit) return hit;
      }
    }
    return null;
  }
  try {
    displayName = sessionStorage.getItem("noobify-live-name") || "Listener";
  } catch {}

  // The name has one home (the profile button, sessionStorage). Every value goes straight there, empty too
  // (a cleared name is gone everywhere); "Listener" is shown to others as a stand-in and never stored.
  let nameField = null;
  function saveName(val) {
    setName(val);
  }
  window.addEventListener("live-name", (ev) => {
    displayName = (ev.detail || "").trim() || "Listener";
    if (nameField && nameField.value.trim() !== (ev.detail || "").trim() && !(ev.detail === "" && document.activeElement === nameField)) nameField.value = ev.detail || "";
  });

  function cleanupDirectory() {
    for (const fn of dirRefreshCleanups) {
      try { fn(); } catch {}
    }
    dirRefreshCleanups = [];
  }

  function cleanupActive() {
    document.body.classList.remove("is-lost");
    cleanupDirectory();
    for (const fn of activeCleanups) {
      try { fn(); } catch {}
    }
    activeCleanups = [];
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    for (const t of metaTimers) clearTimeout(t);
    metaTimers = [];
    if (activeSocket) {
      activeSocket.close(1000, "leave");
      activeSocket = null;
    }
    if (activePlayer) {
      activePlayer.destroy();
      activePlayer = null;
    }
    if (activeReactionsPanel) {
      activeReactionsPanel.destroy();
      activeReactionsPanel = null;
    }
    activeOmnibox?.destroy();
    activeOmnibox = null;
    for (const b of activeBoards) b.destroy();
    activeBoards = [];
    if (activeFrame) {
      activeFrame.destroy();
      activeFrame = null;
    }
    activeHostKey = null;
  }

  window.addEventListener("pagehide", () => {
    guard.next();
    cleanupActive();
  });

  // A page of the app: one tile in the frame, scrolling inside itself, with the calm living background behind it.
  function listShell() {
    cleanupActive();
    setView("list");
    clear(app);
    const aurora = el("div", { className: "front-aurora", "aria-hidden": "true" });
    const page = el("main", { className: "tile page has-ambient", id: "main" }, aurora);
    app.appendChild(page);
    import("../bgviz.js")
      .then((mod) => {
        if (aurora.isConnected) mod.startBackground?.("calm", { host: aurora });
      })
      .catch(() => {});
    return page;
  }

  // Closed for this visitor's country: one calm line (the plain player still works; the radio joins are closed too).
  function showClosed() {
    createDlg?.destroy();
    createDlg = null;
    guard.next();
    clearActiveRoomSession();
    const page = listShell();
    page.appendChild(
      el(
        "div",
        { className: "status-box region-closed", role: "status" },
        el("h2", { text: "Not here yet" }),
        el("p", { text: REGION_LINE }),
        el("div", { className: "status-actions" }, el("a", { className: "btn", href: liveHref("/live/", cfg), text: "Back to Start" })),
      ),
    );
  }

  let createDlg = null;
  async function showDirectory(noticeText = "", noticeKind = "warn", { recovery = false } = {}) {
    const dirGen = guard.next();
    clearActiveRoomSession();
    cleanupActive();
    const page = listShell();
    if (new URLSearchParams(location.search).has("door")) {
      history.replaceState(null, "", liveHref("/live/rooms", cfg));
    }
    if (noticeText) announce(noticeText);


    const dirNotice = el("p", {
      className: noticeText ? `inline-msg is-${noticeKind} top-notice` : "inline-msg top-notice",
      role: noticeKind === "error" ? "alert" : "status",
      "aria-live": "polite",
      hidden: !noticeText || recovery,
      text: noticeText || "",
    });
    const recoveryBar = noticeText && recovery
      ? el(
          "div",
          {
            className: `recovery-bar is-${noticeKind}`,
            role: noticeKind === "error" ? "alert" : "status",
            "aria-live": "polite",
          },
          el("p", { className: "recovery-copy", text: noticeText }),
          el(
            "div",
            { className: "recovery-actions" },
            el("button", { type: "button", className: "qbtn", text: "Quick Join", onClick: () => quickJoinBtn.click() }),
            el("button", {
              type: "button",
              className: "recovery-close",
              "aria-label": "Dismiss notice",
              text: "×",
              onClick: () => {
                recoveryBar.hidden = true;
              },
            }),
          ),
        )
      : null;
    const nameInput = el("input", {
      type: "text",
      id: "room-user-name",
      maxlength: "32",
      value: getName(""),
      placeholder: "Listener",
      onInput: () => saveName(nameInput.value),
    });
    nameField = nameInput;
    const titleInput = el("input", {
      type: "text",
      id: "create-room-title",
      maxlength: "48",
      placeholder: "Late night synth session",
      required: true,
    });
    const vibeSelect = el(
      "select",
      { id: "create-room-vibe" },
      MATCH_VIBES.map((v) => el("option", { value: v.id, text: v.title })),
    );
    const listedCheck = el("input", { type: "checkbox", id: "create-room-listed", checked: true });
    const createErr = el("p", { className: "inline-msg is-error", hidden: true, role: "alert" });

    const createBtn = el("button", { type: "submit", className: "btn", text: "Create room" });
    const quickJoinBtn = el("button", {
      type: "button",
      className: "qbtn",
      text: "Quick Join",
      onClick: async () => {
        dirNotice.hidden = true;
        if (recoveryBar) recoveryBar.hidden = true;
        preloadYouTubeApi();
        await guard.runExclusive(
          async (myGen) => {
            const q = await quickJoinRoom(cfg.relay, { tag: filterTag });
            if (!guard.isCurrent(myGen)) return;
            if (q.status === 451) return showClosed();
            if (!q.ok || !q.data?.found || !q.data?.room?.door) {
              dirNotice.textContent = friendlyError(q.data?.error || "no_matching_room");
              dirNotice.className = "inline-msg is-warn top-notice";
              dirNotice.hidden = false;
              return;
            }
            const rm = q.data.room;
            if (rm.tier === "radio" && rm.tag) {
              location.href = liveHref(`/live/radio?station=${encodeURIComponent(rm.tag)}`, cfg);
              return;
            }
            await performJoinByDoor(myGen, rm.door, rm.title, rm.tag, { listed: true, withSound: true });
          },
          { disable: [createBtn, quickJoinBtn] },
        );
      },
    });

    const createForm = el(
      "form",
      {
        className: "form-panel",
        "aria-label": "Create a public room",
        onSubmit: async (ev) => {
          ev.preventDefault();
          createErr.hidden = true;
          const title = titleInput.value.trim();
          if (!title) {
            createErr.textContent = "Give your room a title first.";
            createErr.hidden = false;
            return;
          }
          saveName(nameInput.value);
          preloadYouTubeApi();
          const listed = listedCheck.checked;
          const tag = vibeSelect.value;
          await guard.runExclusive(
            async (myGen) => {
              const res = await createPublicRoom(cfg.relay, {
                title,
                tag,
                name: displayName,
                listed,
              });
              if (!guard.isCurrent(myGen)) return;
              if (res.status === 451) return showClosed();
              if (!res.ok || !res.data?.door || !res.data?.ticket) {
                createErr.textContent = friendlyError(res.data?.error || "network_error");
                createErr.hidden = false;
                return;
              }
              enterRoom({
                door: res.data.door,
                ticket: res.data.ticket,
                title,
                tag,
                role: "host",
                listed,
                hostKey: res.data.host_key || null,
                withSound: true,
              });
            },
            { disable: [createBtn, quickJoinBtn] },
          );
        },
      },
      el("div", { className: "label" }, el("span", { className: "dim", text: "Up to 50 listeners" })),
      el(
        "div",
        { className: "form-row cols-3" },
        el("div", { className: "field" }, el("label", { for: "create-room-title", text: "Room title" }), titleInput),
        el("div", { className: "field" }, el("label", { for: "create-room-vibe", text: "Vibe" }), vibeSelect),
        el("div", { className: "field" }, el("label", { for: "room-user-name", text: "Your name" }), nameInput),
      ),
      el("label", { className: "field-check" }, listedCheck, el("span", { text: "Show in open rooms" })),
      el("div", { className: "action-grid-2" }, createBtn),
      createErr,
    );

    // ---- the lobby: a top bar (pulse, search, kind, sort, Quick Join, Host a Party), vibe pills, then the cards ----
    let kind = "all"; // all | community | radio
    let query = "";
    const filterRow = el("div", { className: "chip-row chip-scroll", role: "group", "aria-label": "Filter rooms by vibe" });
    const listMount = el("div");
    const pulseEl = el("p", { className: "lobby-pulse", role: "status", "aria-live": "polite", text: "Looking for rooms…" });
    let loaded = { rooms: [], radios: [] };

    const searchInput = el("input", {
      type: "search",
      className: "lobby-search",
      "aria-label": "Search rooms, songs and vibes",
      placeholder: "Search rooms, songs, vibes",
      maxlength: "60",
      onInput: () => {
        query = searchInput.value.trim().toLowerCase();
        renderCards();
      },
    });
    const kindRow = el("div", { className: "lobby-kinds", role: "group", "aria-label": "Show" });
    const sortSel = el(
      "select",
      {
        className: "lobby-sort",
        "aria-label": "Sort rooms",
        onChange: () => {
          sortBy = sortSel.value;
          loadRoomsList();
        },
      },
      el("option", { value: "listeners", text: "Most listeners" }),
      el("option", { value: "fresh", text: "Just started" }),
      el("option", { value: "momentum", text: "Most active" }),
    );
    sortSel.value = sortBy;
    const hostBtn = el("button", {
      type: "button",
      className: "btn lobby-host",
      text: "+ Host a Party",
      onClick: () => createDlg.open(hostBtn),
    });
    // Host a Party opens the create form as a dialog: Escape and the backdrop close it, focus stays inside and comes back
    createDlg?.destroy();
    createDlg = createDialog({ title: "Host a party", contentEl: createForm });
    createDlg.el.classList.add("create-dialog");
    const sortWrap = el("span", { className: "lobby-sort-wrap" }, sortSel, icon("down"));
    const bar = el(
      "header",
      { className: "lobby-bar" },
      el("div", { className: "lobby-head" }, el("h1", { text: "Rooms" }), pulseEl, hostBtn),
      recoveryBar,
      dirNotice,
      el("div", { className: "lobby-tools" }, searchInput, kindRow, sortWrap, quickJoinBtn),
    );

    function scrollActiveVibeIntoView() {
      const activeChip = filterRow.querySelector('[aria-pressed="true"]');
      if (!activeChip || filterRow.scrollWidth <= filterRow.clientWidth) return;
      const target = activeChip.offsetLeft - Math.max(0, (filterRow.clientWidth - activeChip.offsetWidth) / 2);
      filterRow.scrollLeft = Math.max(0, target);
    }

    function renderFilters() {
      clear(filterRow);
      clear(kindRow);
      for (const [id, label] of [["all", "All"], ["community", "Community"], ["radio", "24/7 Radio"]]) {
        kindRow.appendChild(
          el("button", {
            type: "button",
            className: "chip chip-btn",
            "aria-pressed": String(kind === id),
            text: label,
            onClick: () => {
              kind = id;
              renderFilters();
              renderCards();
            },
          }),
        );
      }
      for (const v of [{ id: "", title: "All vibes" }, ...MATCH_VIBES]) {
        filterRow.appendChild(
          el("button", {
            type: "button",
            className: "chip chip-btn",
            "aria-pressed": String(filterTag === v.id),
            text: v.title,
            onClick: () => {
              filterTag = v.id;
              renderFilters();
              loadRoomsList();
            },
          }),
        );
      }
      requestAnimationFrame(scrollActiveVibeIntoView);
    }

    function minutesSince(ms) {
      const m = Math.max(0, Math.round((Date.now() - Number(ms || 0)) / 60000));
      return m < 1 ? "just started" : m < 60 ? `live ${m}m` : `live ${Math.floor(m / 60)}h ${m % 60}m`;
    }
    function cardKeyOf(item) {
      return item.kind === "radio" ? `radio:${item.tag || item.id}` : `room:${item.door}`;
    }

    function createLobbyCard(item) {
      const key = cardKeyOf(item);
      const artBars = el(
        "span",
        { className: "lc-art", "aria-hidden": "true" },
        Array.from({ length: 12 }, () => el("i")),
      );
      const artImg = el("img", { alt: "", referrerPolicy: "no-referrer", loading: "lazy", decoding: "async", hidden: true });
      const bannerEl = el("span", { className: "lc-banner is-themed", "aria-hidden": "true" }, artBars, artImg);
      artImg.addEventListener("error", () => {
        artImg.hidden = true;
        bannerEl.classList.add("is-themed");
      });
      artImg.addEventListener("load", () => {
        if (artImg.naturalWidth > 0) bannerEl.classList.remove("is-themed");
      });
      const nameEl = el("h3", { className: "rc-name lc-name" });
      const statusSlot = el("span");
      const songEl = el("p", { className: "lc-song" });
      const metaEl = el("div", { className: "lc-meta" });
      const avatarsEl = el("span", { className: "lc-avatars", "aria-hidden": "true", hidden: true });
      const countSlot = el("span");
      let currentItem = item;
      const actionBtn = el("button", {
        type: "button",
        onClick: (ev) => {
          const it = currentItem;
          if (it.kind === "radio") {
            location.href = liveHref(`/live/radio?station=${encodeURIComponent(it.tag || it.id)}`, cfg);
            return;
          }
          preloadYouTubeApi();
          joinByDoor(it.door, it.title, it.tag, { listed: true, withSound: true, disable: [ev.currentTarget] });
        },
      });
      const root = el(
        "article",
        { className: "lobby-card", dataset: { cardKey: key } },
        el("span", { className: "lc-rail", "aria-hidden": "true" }),
        bannerEl,
        el(
          "div",
          { className: "lc-body" },
          el("div", { className: "lc-top" }, nameEl, statusSlot),
          songEl,
          metaEl,
          avatarsEl,
          el("div", { className: "lc-foot" }, countSlot, actionBtn),
        ),
      );
      let prevSig = "";
      function update(nextItem) {
        currentItem = nextItem;
        const radio = nextItem.kind === "radio";
        const cap = Number(nextItem.cap) || 50;
        const listeners = Number(nextItem.listeners) || 0;
        const isFull = !radio && listeners >= cap;
        const rail = radio ? "rail-radio" : nextItem.playing ? "rail-live" : "rail-aux";
        const song = nextItem.track_name ? [nextItem.track_name, nextItem.track_artist].filter(Boolean).join(" · ") : radio ? "Always on" : nextItem.playing ? "Playing now" : "Nothing playing yet";
        const art = nextItem.track_art ? safeArtUrl(nextItem.track_art) : null;
        const sinceText = radio ? "" : minutesSince(nextItem.started_at || nextItem.created_at);
        const initChars = !radio && typeof nextItem.initials === "string" && nextItem.initials ? Array.from(nextItem.initials).slice(0, 5) : [];
        const extraPeople = !radio && initChars.length > 0 && listeners > initChars.length ? listeners - initChars.length : 0;
        const sig = JSON.stringify([nextItem.title, nextItem.tag, rail, isFull, song, art, sinceText, nextItem.queue_count, nextItem.aux_mode, listeners, cap, initChars, extraPeople]);
        if (sig === prevSig) return;
        prevSig = sig;

        root.className = `lobby-card ${rail} ring-${nextItem.tag || "anything"}${isFull ? " is-full" : ""}`;
        root.dataset.door = nextItem.door || "";
        root.dataset.station = radio ? nextItem.tag || nextItem.id : "";
        if (art) {
          if (artImg.getAttribute("src") !== art) {
            bannerEl.classList.add("is-themed");
            artImg.src = art;
          } else if (artImg.complete && artImg.naturalWidth > 0) {
            bannerEl.classList.remove("is-themed");
          }
          artImg.hidden = false;
        } else {
          artImg.hidden = true;
          bannerEl.classList.add("is-themed");
        }
        nameEl.textContent = nextItem.title || "Public Room";
        clear(statusSlot);
        statusSlot.appendChild(
          radio
            ? el("span", { className: "lc-badge is-radio", text: "24/7 LIVE" })
            : nextItem.playing
              ? el("span", { className: "lc-eq", "aria-label": "Live" }, el("i"), el("i"), el("i"))
              : el("span", { className: "lc-badge", text: "Open" }),
        );
        songEl.textContent = song;
        clear(metaEl);
        const vibeLabel = vibeTitle(nextItem.tag);
        const sameAsTitle = vibeLabel.trim().toLowerCase() === (nextItem.title || "").trim().toLowerCase();
        metaEl.append(
          el(
            "span",
            { className: "rc-mood" },
            el("span", { className: `ring-dot ring-${nextItem.tag || "anything"}`, "aria-hidden": "true" }),
            el("span", { text: sameAsTitle ? (radio ? "House Radio" : "Open room") : vibeLabel }),
          ),
        );
        if (!radio) metaEl.appendChild(el("span", { className: "lc-chip", text: sinceText }));
        if (!radio && Number(nextItem.queue_count) > 0) metaEl.appendChild(el("span", { className: "lc-chip", text: `${nextItem.queue_count} queued` }));
        if (!radio && nextItem.aux_mode) metaEl.appendChild(el("span", { className: "lc-chip", text: "Anyone can add songs" }));

        clear(avatarsEl);
        if (initChars.length) {
          avatarsEl.hidden = false;
          for (const c of initChars) avatarsEl.appendChild(el("i", { text: c }));
          if (extraPeople > 0) avatarsEl.appendChild(el("i", { className: "lc-more", text: `+${extraPeople}` }));
        } else {
          avatarsEl.hidden = true;
        }

        clear(countSlot);
        countSlot.appendChild(
          radio
            ? listeners > 0
              ? el("span", { className: "rc-count" }, icon("people"), el("span", { text: `${listeners} listening` }))
              : el("span", { className: "dim", text: "On air" })
            : el(
                "span",
                { className: isFull ? "rc-count is-full" : "rc-count" },
                icon("people"),
                el("span", { text: isFull ? `Full · ${listeners}/${cap}` : `${listeners}/${cap}` }),
                el("span", { className: "lc-meter", "aria-hidden": "true" }, el("i", { style: { width: `${Math.min(100, Math.round((listeners / cap) * 100))}%` } })),
              ),
        );

        const wasFocused = document.activeElement === actionBtn;
        actionBtn.className = isFull ? "qbtn" : "btn";
        actionBtn.disabled = isFull;
        actionBtn.setAttribute("aria-label", isFull ? `${nextItem.title || "Room"} is full` : radio ? `Tune in to ${nextItem.title}` : `Join ${nextItem.title || "room"}`);
        actionBtn.textContent = isFull ? "Full" : radio ? "Tune in" : "Join";
        if (wasFocused && isFull) {
          root.tabIndex = -1;
          root.focus({ preventScroll: true });
        }
      }
      update(item);
      return { el: root, btn: actionBtn, update };
    }

    let siteTotals = null;
    let cardsGrid = null;
    const cardMap = new Map();

    function renderCards() {
      const match = (it) => !query || [it.title, it.track_name, it.track_artist, vibeTitle(it.tag)].filter(Boolean).join(" ").toLowerCase().includes(query);
      const communityRaw = kind === "radio" ? [] : loaded.rooms.filter(match);
      const isFullRoom = (r) => (Number(r.listeners) || 0) >= (Number(r.cap) || 50);
      const isPlayingRoom = (r) => !isFullRoom(r) && r.playing === true;
      // Playing rooms first, then quiet open rooms, then full rooms last — keeping the chosen sort order inside each group.
      const community = [
        ...communityRaw.filter(isPlayingRoom),
        ...communityRaw.filter((r) => !isFullRoom(r) && !isPlayingRoom(r)),
        ...communityRaw.filter(isFullRoom),
      ];
      const radios = kind === "community" ? [] : loaded.radios.filter((r) => (!filterTag || r.tag === filterTag) && match(r));
      const items = [...community, ...radios];
      const filtered = Boolean(query || filterTag || kind !== "all");
      const stationCount = loaded.radios.length;
      if (!filtered) {
        const live = loaded.rooms.length;
        const listening = [...loaded.rooms, ...loaded.radios].reduce((n, r) => n + (Number(r.listeners) || 0), 0);
        siteTotals = { rooms: live, radios: stationCount, listening };
        if (listening === 0 && live === 0) {
          pulseEl.textContent = stationCount > 0
            ? `${stationCount} ${stationCount === 1 ? "station" : "stations"} on air · Start the first party`
            : "No rooms open yet · Start the first party";
        } else if (listening === 0) {
          pulseEl.textContent = `${live} open ${live === 1 ? "party" : "parties"} · ${stationCount} ${stationCount === 1 ? "station" : "stations"} on air`;
        } else {
          pulseEl.textContent = `${listening} listening now · ${live} ${live === 1 ? "party" : "parties"} · ${stationCount} ${stationCount === 1 ? "station" : "stations"}`;
        }
      } else {
        const shownParties = community.length;
        const shownStations = radios.length;
        const shownListening = items.reduce((n, r) => n + (Number(r.listeners) || 0), 0);
        const sitePart = siteTotals
          ? `${siteTotals.rooms} ${siteTotals.rooms === 1 ? "party" : "parties"} and ${siteTotals.radios} stations site-wide`
          : `${stationCount} 24/7 Radio ${stationCount === 1 ? "station" : "stations"} site-wide`;
        pulseEl.textContent = items.length === 0
          ? `0 matching · ${sitePart}`
          : `Showing ${shownParties} ${shownParties === 1 ? "party" : "parties"} and ${shownStations} ${shownStations === 1 ? "station" : "stations"} (${shownListening} listening) · ${sitePart}`;
      }
      pulseEl.classList.toggle("is-empty", items.length === 0);
      if (items.length === 0) {
        cardsGrid = null;
        cardMap.clear();
        clear(listMount);
        const resetBtn = filtered
          ? el("button", {
              type: "button",
              className: "btn",
              text: "Show all rooms",
              onClick: () => {
                query = "";
                searchInput.value = "";
                filterTag = "";
                kind = "all";
                renderFilters();
                loadRoomsList();
              },
            })
          : null;
        const emptyHostBtn = el("button", {
          type: "button",
          className: filtered ? "qbtn" : "btn",
          text: "+ Host a Party",
          onClick: () => createDlg.open(emptyHostBtn),
        });
        listMount.appendChild(
          el(
            "div",
            { className: "status-box" },
            el("h2", { text: query ? "Nothing matches that search" : filterTag ? `No open rooms in ${vibeTitle(filterTag)}` : "No public rooms open yet" }),
            el("p", { text: "Start one with Host a Party, or switch to 24/7 Radio." }),
            el("div", { className: "status-actions" }, resetBtn, emptyHostBtn),
          ),
        );
        return;
      }

      // Update cards in place so 15s silent refreshes never steal keyboard focus from a Join button.
      const focusedKey = document.activeElement?.closest?.(".lobby-card")?.dataset?.cardKey || null;
      if (!cardsGrid || !cardsGrid.isConnected) {
        clear(listMount);
        cardsGrid = el("section", { className: "room-cards lobby-cards", "aria-label": "Open rooms and radios" });
        listMount.appendChild(cardsGrid);
      }
      const wantedKeys = new Set();
      const ordered = [];
      for (const it of items) {
        const key = cardKeyOf(it);
        wantedKeys.add(key);
        let entry = cardMap.get(key);
        if (entry) {
          entry.update(it);
        } else {
          entry = createLobbyCard(it);
          cardMap.set(key, entry);
        }
        ordered.push(entry);
      }
      for (const [key, entry] of cardMap) {
        if (!wantedKeys.has(key)) {
          entry.el.remove();
          cardMap.delete(key);
        }
      }
      for (let i = 0; i < ordered.length; i++) {
        const wantNode = ordered[i].el;
        const curNode = cardsGrid.children[i] || null;
        if (curNode !== wantNode) {
          cardsGrid.insertBefore(wantNode, curNode);
        }
      }
      if (focusedKey && cardMap.has(focusedKey)) {
        const entry = cardMap.get(focusedKey);
        if (document.activeElement !== entry.btn && !entry.btn.disabled) {
          entry.btn.focus({ preventScroll: true });
        }
      }
    }

    let hasLoadedOnce = false;
    let refreshing = false;
    let loadSeq = 0;
    async function loadRoomsList({ silent = false } = {}) {
      if (!guard.isCurrent(dirGen)) return;
      // Silent background refresh yields to an in-flight load; user-initiated filter/sort always wins.
      if (silent && refreshing) return;
      const mySeq = ++loadSeq;
      refreshing = true;
      if (!silent || !hasLoadedOnce) {
        cardsGrid = null;
        cardMap.clear();
        clear(listMount);
        listMount.appendChild(el("div", { className: "status-box", role: "status" }, el("p", { text: "Loading open rooms..." })));
      }
      const [res, stations] = await Promise.all([getRooms(cfg.relay, { tag: filterTag, sort: sortBy, limit: 30 }), getStations(cfg.relay)]);
      if (mySeq === loadSeq) refreshing = false;
      if (!guard.isCurrent(dirGen) || mySeq !== loadSeq) return;
      if (res.status === 451) return showClosed();
      if (!res.ok) {
        setBannerState(false, "Local preview · Server offline");
        if (!silent || !hasLoadedOnce) {
          cardsGrid = null;
          cardMap.clear();
          clear(listMount);
          listMount.appendChild(
            el(
              "div",
              { className: "status-box is-error", role: "alert" },
              el("h2", { text: "Couldn't load open rooms" }),
              el("p", { text: friendlyError(res.data?.error || "network_error") }),
              el("div", { className: "status-actions" }, el("button", { type: "button", className: "btn", text: "Try again", onClick: () => loadRoomsList() })),
            ),
          );
        }
        return;
      }
      hasLoadedOnce = true;
      setBannerState(true);
      const all = Array.isArray(res.data?.rooms) ? res.data.rooms : [];
      const listed = all.filter((r) => r.tier === "room");
      // the six House Radio stations always show: from the list when it carries them, else from the station list
      const radioRows = all.filter((r) => r.tier === "radio").map((r) => ({ ...r, kind: "radio", id: r.tag }));
      const known = new Set(radioRows.map((r) => r.tag));
      const stationList = Array.isArray(stations.data?.stations) ? stations.data.stations : [];
      for (const st of stationList) if (st?.id && !known.has(st.id)) radioRows.push({ kind: "radio", id: st.id, tag: st.id, title: st.title || vibeTitle(st.id), listeners: 0, track_name: st.now_playing?.name || "", track_artist: st.now_playing?.artists || "", track_art: st.now_playing?.art || "" });
      loaded = { rooms: listed, radios: radioRows };
      renderCards();
    }

    renderFilters();
    const chipBar = el("div", { className: "chip-bar" }, filterRow);
    page.appendChild(el("div", { className: "lobby-wrap" }, bar, chipBar, listMount));
    loadRoomsList();

    // Keep directory fresh while visible and immediately refresh stale tabs waking up after hours.
    const pollId = setInterval(() => {
      if (!document.hidden && guard.isCurrent(dirGen)) loadRoomsList({ silent: true });
    }, 15_000);
    const onDirWake = () => {
      if (!document.hidden && guard.isCurrent(dirGen)) loadRoomsList({ silent: true });
    };
    document.addEventListener("visibilitychange", onDirWake);
    window.addEventListener("online", onDirWake);
    dirRefreshCleanups.push(
      () => clearInterval(pollId),
      () => document.removeEventListener("visibilitychange", onDirWake),
      () => window.removeEventListener("online", onDirWake),
    );
    if (new URLSearchParams(location.search).get("create") === "1") createDlg.open(hostBtn);
  }

  async function performJoinByDoor(myGen, door, titleHint = "", tagHint = "", { listed = null, withSound = false } = {}) {
    if (!isValidDoor(door)) {
      if (guard.isCurrent(myGen)) showDirectory("That invite link isn't valid.", "error", { recovery: true });
      return;
    }
    cleanupActive();
    listShell().appendChild(
      el(
        "div",
        { className: "status-box", role: "status", "aria-live": "polite" },
        el("h2", { text: `Joining ${titleHint || "room"}...` }),
        el("p", { text: "Connecting to the room." }),
        el(
          "div",
          { className: "status-actions" },
          el("button", { type: "button", className: "qbtn", text: "Cancel", onClick: () => showDirectory() }),
        ),
      ),
    );
    const cached = readSavedRoomMeta(door);
    const seedTitle = titleHint || cached?.title || "";
    const seedTag = tagHint || cached?.tag || "";
    // Start YouTube API warm-up in parallel with /join so playback begins as soon as the snapshot lands.
    preloadYouTubeApi();
    const res = await joinPublicRoom(cfg.relay, door, { name: displayName });
    if (!guard.isCurrent(myGen)) return;
    if (res.status === 451) return showClosed();
    if (!res.ok || !res.data?.ticket) {
      const code = res.data?.error || "network_error";
      const knownTitle = res.data?.title || seedTitle || "";
      const needsRecovery = ["room_full", "room_not_found", "room_ended", "duet_join_forbidden"].includes(code) || res.status === 404 || res.status === 410 || res.status === 429;
      let msg = friendlyError(code);
      if (knownTitle && code === "room_full") msg = `"${knownTitle}" is full right now.`;
      else if (knownTitle && (code === "room_not_found" || code === "room_ended" || res.status === 404 || res.status === 410)) msg = `"${knownTitle}" is no longer open.`;
      showDirectory(msg, "error", { recovery: needsRecovery });
      return;
    }
    const resolvedTitle = res.data.title || seedTitle || "Public Room";
    const resolvedTag = res.data.tag || seedTag || "";
    // Never infer listed from tag (relay always returns a tag); missing listed stays unlisted to keep invite doors out of URL history.
    const resolvedListed = listed === true || res.data.listed === true;
    saveRoomMeta(door, resolvedTitle, resolvedTag);
    enterRoom({
      door,
      ticket: res.data.ticket,
      title: resolvedTitle,
      tag: resolvedTag,
      role: res.data.role || "listener",
      listed: resolvedListed,
      initialNow: res.data.now || null,
      initialMode: res.data.mode || "host-dj",
      withSound,
    });
  }

  async function joinByDoor(door, titleHint = "", tagHint = "", { listed = null, withSound = false, disable = [] } = {}) {
    return guard.runExclusive(
      (myGen) => performJoinByDoor(myGen, door, titleHint, tagHint, { listed, withSound }),
      { disable },
    );
  }

  function enterRoom({ door, ticket, title, tag, role, listed = false, hostKey = null, initialNow = null, initialMode = "host-dj", withSound = false }) {
    const roomGen = guard.next();
    cleanupActive();
    createDlg?.destroy();
    createDlg = null;
    activeHostKey = hostKey || null;

    let selfMember = { id: "", name: displayName, role };
    let currentMode = initialMode || "host-dj";
    let currentTitle = title || "Public Room";
    let currentTag = tag || "";
    let isListed = Boolean(listed);
    let listenerCount = 1;
    let reconnectAttempts = 0;
    let isReconnecting = false;
    let rejoinInFlight = false;
    let handedOffToDesktop = false;
    let hasTrack = Boolean(initialNow?.track);
    let lastRoster = [];
    let lastQueue = [];
    let lastHiddenAt = 0;

    function syncRoomUrlAndSession() {
      saveRoomMeta(door, currentTitle, currentTag);
      saveActiveRoomSession({ door, title: currentTitle, tag: currentTag, listed: isListed });
      if (isListed) {
        const urlPath = `/live/rooms?door=${encodeURIComponent(door)}`;
        history.replaceState(null, "", liveHref(urlPath, cfg));
      } else {
        // Keep unlisted door codes out of the address bar; reload uses sessionStorage and Copy invite link reads door from memory.
        history.replaceState(null, "", liveHref("/live/rooms", cfg));
      }
    }
    syncRoomUrlAndSession();

    const queueList = el("ul", { className: "queue-list", "aria-label": "Up next queue" });
    const rosterList = el("ul", { className: "roster-list", "aria-label": "Listeners in room" });
    const queueCountEl = el("span", { className: "dim", text: "0 up next" });
    const rosterCountEl = el("span", { className: "dim", text: "0 listening" });
    const queueNotice = el("p", { className: "inline-msg", hidden: true, role: "status", "aria-live": "polite" });

    function updateFacts() {
      const parts = [];
      if (currentTag) parts.push(vibeTitle(currentTag));
      parts.push(`${listenerCount} listening`);
      parts.push(modeLabel(currentMode));
      renderFacts(factsEl, parts);
      if (selfMember.role === "host") {
        roleMark.textContent = "Host";
        roleMark.hidden = false;
      } else if (selfMember.role === "cohost") {
        roleMark.textContent = "Co-host";
        roleMark.hidden = false;
      } else {
        roleMark.hidden = true;
      }
    }

    async function hydrateRoomMeta() {
      if (!guard.isCurrent(roomGen) || (currentTag && isListed)) return;
      const hit = await lookupRoomInDirectory(door);
      if (!guard.isCurrent(roomGen) || !hit) return;
      if (hit.tag && !currentTag) currentTag = hit.tag;
      if (hit.title && (!currentTitle || currentTitle === "Public Room")) {
        currentTitle = hit.title;
        titleEl.textContent = currentTitle;
      }
      isListed = true;
      syncRoomUrlAndSession();
      updateFacts();
    }

    const reconnectBanner = createReconnectBanner();

    const currentPlayRef = () => {
      const n = activePlayer?.now;
      const yt_id = n?.track?.yt_id || "";
      const start = Number(n?.start);
      return yt_id && Number.isFinite(start) ? { yt_id, start } : null;
    };
    const sendVoteSkip = () => {
      const ref = currentPlayRef();
      activeSocket?.send(ref ? { vote_skip: ref } : { vote_skip: true });
    };
    const inviteUrl = safeInviteUrl(door, location.origin);
    const controls = createRoomControls({
      allowVoteSkip: true,
      isHost: role === "host",
      mode: currentMode,
      inviteUrl,
      onVoteSkip: sendVoteSkip,
      onLeave: () => showDirectory(),
      onModeChange: (newMode) => activeSocket?.send({ mod: { action: "mode", mode: newMode } }),
      onHandoff: () => activeSocket?.send({ handoff_mint: true }),
    });

    const reactionsPanel = createReactionsPanel({
      onReact: (word) => activeSocket?.send({ react: { e: { [word]: 1 } } }),
    });
    activeReactionsPanel = reactionsPanel;

    const typingOut = createSignalSender((on) => activeSocket?.send({ typing: on }));
    const names = new Map(); // member id -> name, for "Sam is typing"
    const typingIn = createSignalBoard((ids) => chatPanel.setTyping([...ids].filter((id) => id !== selfMember.id).map((id) => names.get(id) || "Someone")));
    const pickingIn = createSignalBoard(() => renderRoster(lastRoster));
    activeBoards.push(typingIn, pickingIn);
    const chatPanel = createChatPanel({
      maxChars: 240,
      onSend: (text) => (activeSocket?.send({ chat: { text } }) ? undefined : false),
      onTyping: (on, opts) => (on ? typingOut.poke() : typingOut.stop(opts)),
      consent: { needed: () => !hasConsent(), note: CONSENT_SEND_NOTE, given: giveConsent },
    });

    // Queue panel: one search box, and the songs waiting below it.
    function submitTrack(track) {
      queueNotice.hidden = true;
      const sent = activeSocket?.send({ queue_add: { track } }) ? true : false;
      if (sent && isPhone()) setTimeout(closeSheet, 700); // on a phone the sheet covers the stage: let "Added" be read, then show it
      return sent;
    }
    const pickingOut = createSignalSender((on) => activeSocket?.send({ picking: on }), { refreshMs: 5000, idleMs: 12000 });
    const omnibox = createOmnibox({ relay: cfg.relay, idPrefix: "room", onPick: submitTrack, onPicking: (on) => (on ? pickingOut.poke() : pickingOut.stop()), onDesktop: () => activeSocket?.send({ handoff_mint: true }) });
    activeOmnibox = omnibox;

    const queueModeNote = el("p", { className: "queue-mode-note", hidden: true, text: "Host picks the songs in this room." });
    const queuePanel = el(
      "section",
      { className: "side-sec col", "aria-label": "Room queue" },
      el("div", { className: "label" }, el("h2", { text: "Up next" }), queueCountEl),
      queueModeNote,
      el("div", { className: "omni-slot" }, omnibox.el),
      queueNotice,
      queueList,
    );

    const reportBtn = role === "host"
      ? null
      : el("button", {
          type: "button",
          className: "qbtn danger",
          onClick: () => activeSocket?.send({ report: {} }),
        }, icon("flag"), el("span", { text: "Report room" }));
    const rosterPanel = el(
      "section",
      { className: "side-sec col", "aria-label": "Listeners" },
      el("div", { className: "label" }, el("h2", { text: "People" }), rosterCountEl),
      rosterList,
    );

    const isStaffRole = () => selfMember.role === "host" || selfMember.role === "cohost";
    const canQueueNow = () => currentMode !== "host-dj" || isStaffRole();

    const frame = createRoomFrame({
      tabs: [
        { id: "chat", label: "Chat", icon: "chat", panel: chatPanel.el },
        { id: "queue", label: "Queue", icon: "queue", panel: queuePanel },
        { id: "people", label: "People", icon: "people", panel: rosterPanel },
      ],
      menu: [controls.el, reportBtn],
      reactions: reactionsPanel,
      leave: controls.leaveBtn,
      skip: controls.skipBtn,
      headTitle: "Public room",
      relay: cfg.relay,
      onStarter: (track) => {
        if (!submitTrack(track)) queueNotice.textContent = "Couldn't add that right now.";
      },
      canStart: () => canQueueNow(),
    });
    activeFrame = frame;
    const { titleEl, roleMark, factsEl } = frame.stage;
    titleEl.textContent = currentTitle;
    frame.stage.banner.appendChild(reconnectBanner.el);
    frame.stage.note.appendChild(controls.statusEl);
    renderFacts(factsEl, ["Connecting..."]);

    activePlayer = new SyncPlayer(frame.mounts, {
      onEmbedFailed: (code, meta) => activeSocket?.send({
        embed_failed: {
          code,
          ...(meta?.yt_id ? { yt_id: meta.yt_id } : {}),
          ...(Number.isFinite(meta?.start) ? { start: meta.start } : {}),
        },
      }),
      onFallbackActions: () => {
        const btns = [];
        if (canQueueNow()) {
          btns.push(
            el("button", {
              type: "button",
              className: "btn sm",
              text: isStaffRole() ? "Skip song" : "Vote to skip",
              onClick: sendVoteSkip,
            }),
          );
        }
        btns.push(
          el("button", {
            type: "button",
            className: "qbtn sm",
            text: "Open in Noobify Desktop",
            onClick: () => activeSocket?.send({ handoff_mint: true }),
          }),
        );
        return btns;
      },
    });
    frame.watch(activePlayer);
    if (withSound) activePlayer.startWithSound();

    function syncPermissions() {
      const canAdd = canQueueNow();
      queueModeNote.hidden = canAdd;
      omnibox.input.disabled = isReconnecting || !canAdd;
      omnibox.input.placeholder = canAdd ? "Add a song or YouTube link" : "Host picks songs right now";
      const canSkip = canAdd && hasTrack;
      const reason = !canAdd ? "Vote to skip (off while host picks)" : !hasTrack ? "Vote to skip (nothing playing)" : "";
      controls.setSkipAllowed(canSkip, reason);
      frame.syncCanStart?.();
      if (lastQueue.length === 0) renderQueue(lastQueue);
    }

    function renderQueue(items) {
      const list = Array.isArray(items) ? items : [];
      lastQueue = list;
      queueCountEl.textContent = `${list.length} up next`;
      frame.side.badge("queue", list.length || null);
      clear(queueList);
      if (list.length === 0) {
        queueList.appendChild(
          el("li", {
            className: "host-note",
            text: canQueueNow() ? "Nothing queued yet. Add a song to put one next." : "Nothing queued yet. Waiting for the host to pick.",
          }),
        );
        return;
      }
      for (const item of list) {
        const tr = item.track || {};
        queueList.appendChild(
          el(
            "li",
            { className: "row queue-item" },
            cover(tr),
            el(
              "div",
              { className: "queue-item-main" },
              el("p", { className: "t ell queue-item-title", text: tr.name || "Untitled" }),
              el("p", {
                className: "s ell queue-item-sub",
                text: `${formatArtists(tr.artists) ? `${formatArtists(tr.artists)} · ` : ""}Added by ${item.byName || "Listener"}`,
              }),
            ),
            el("span", { className: "m queue-item-dur", text: tr.duration_ms ? formatTime(tr.duration_ms / 1000) : "" }),
          ),
        );
      }
    }

    function renderRoster(members) {
      const list = Array.isArray(members) ? members : [];
      lastRoster = list;
      listenerCount = list.length;
      const selfHit = selfMember.id ? list.find((m) => m.id === selfMember.id) : null;
      if (selfHit && selfHit.role && selfHit.role !== selfMember.role) {
        const prevRole = selfMember.role;
        selfMember = { ...selfMember, role: selfHit.role };
        if (selfHit.role === "cohost" && prevRole !== "cohost") {
          chatPanel.addSystem("You were made a co-host. You can add songs and skip.");
          announce("You were made a co-host.");
        } else if (selfHit.role === "listener" && prevRole === "cohost") {
          chatPanel.addSystem("Your co-host role was removed.");
          announce("Your co-host role was removed.");
        }
        syncPermissions();
      }
      updateFacts();
      rosterCountEl.textContent = `${list.length} listening`;
      frame.side.badge("people", list.length || null);
      clear(rosterList);
      for (const m of list) names.set(m.id, m.name || "Listener");
      const isHost = selfMember.role === "host";
      const isStaff = isStaffRole();
      for (const m of list) {
        const actions = el("div", { className: "roster-actions" });
        if (isStaff && m.id !== selfMember.id && m.role !== "host") {
          if (isHost) {
            const isCo = m.role === "cohost";
            actions.appendChild(
              el("button", {
                type: "button",
                className: "qbtn sm",
                text: isCo ? "Remove co-host" : "Co-host",
                onClick: () => activeSocket?.send({ mod: { action: "cohost", targetId: m.id, enabled: !isCo } }),
              }),
            );
          }
          actions.appendChild(el("button", { type: "button", className: "qbtn sm", text: "Mute", onClick: () => activeSocket?.send({ mod: { action: "mute", targetId: m.id } }) }));
          actions.appendChild(el("button", { type: "button", className: "qbtn danger sm", text: "Ban", onClick: () => activeSocket?.send({ mod: { action: "ban", targetId: m.id } }) }));
        }
        const mood = m.mood || currentTag || "anything";
        const marks = [];
        if (m.role === "host") marks.push(el("span", { className: "roster-role is-host" }, icon("crown"), el("span", { text: "Host" })));
        else if (m.role === "cohost") marks.push(el("span", { className: "roster-role is-host" }, icon("crown"), el("span", { text: "Co-host" })));
        else if (m.dj) marks.push(el("span", { className: "roster-role" }, icon("note"), el("span", { text: "DJ" })));
        if (pickingIn.has(m.id)) marks.push(el("span", { className: "roster-state", text: "picking now" }));
        else if (typingIn.has(m.id)) marks.push(el("span", { className: "roster-state", text: "typing…" }));
        rosterList.appendChild(
          el(
            "li",
            { className: "row roster-row" },
            el("span", { className: `ring ring-${mood}`, title: vibeTitle(mood) }, avatar(m.name)),
            el("span", { className: "roster-name" }, el("span", { className: "t ell", text: m.id === selfMember.id ? `${m.name} (you)` : m.name || "Listener" }), marks.length ? el("span", { className: "roster-marks" }, ...marks) : null),
            actions.childNodes.length ? actions : null,
          ),
        );
      }
    }

    // Start loading & syncing the current song immediately from the /join snapshot while the WebSocket connects.
    syncPermissions();
    if (initialNow?.track) {
      activePlayer.setNow(initialNow);
      chatPanel.setSong(initialNow);
    }

    function connectSocket(connTicket, isReconnect = false) {
      if (!guard.isCurrent(roomGen)) return;
      if (activeSocket) {
        activeSocket.close(1000, "replace");
        activeSocket = null;
      }
      const sock = new RoomSocket({
        relayOrigin: cfg.relay,
        door,
        ticket: connTicket,
        onEvent: ({ type, msg, roster }) => {
          if (!guard.isCurrent(roomGen)) {
            sock.close(1000, "stale");
            return;
          }
          if (type !== "frame") return;
          if (msg.authed) {
            selfMember = msg.self || selfMember;
            reconnectAttempts = 0;
            isReconnecting = false;
            rejoinInFlight = false;
            document.body.classList.remove("is-lost");
            reconnectBanner.hide();
            setBannerState(true);
            chatPanel.setReconnecting(false);
            reactionsPanel.setDisabled(false);
            controls.setReconnecting(false);
            currentMode = msg.mode || currentMode;
            controls.setMode(currentMode);
            if (msg.now?.party?.title) {
              currentTitle = msg.now.party.title;
              titleEl.textContent = currentTitle;
              syncRoomUrlAndSession();
            }
            if (!currentTag) {
              hydrateRoomMeta();
              metaTimers.push(setTimeout(hydrateRoomMeta, 2200));
              metaTimers.push(setTimeout(hydrateRoomMeta, 5500));
            }
            frame.side.lock("chat", msg.chat_enabled !== true);
            chatPanel.setEnabled(msg.chat_enabled === true, "Chat off", {
              noticeText: "Chat is off right now.",
            });
            hasTrack = Boolean(msg.now?.track);
            activePlayer?.setNow(msg.now || null);
            chatPanel.setSong(msg.now || null);
            syncPermissions();
            renderQueue(msg.queue || []);
            for (const id of Array.isArray(msg.picking) ? msg.picking : []) pickingIn.set(id, true);
            renderRoster(roster);
            const joinNote = isReconnect ? "Reconnected to the room." : `Joined as ${selfMember.name}.`;
            chatPanel.addSystem(joinNote);
            announce(isReconnect ? "Reconnected to the room." : `Joined ${currentTitle}.`);
            return;
          }
          if (msg.roster) renderRoster(roster);
          if (msg.now !== undefined) {
            if (msg.now?.party?.title) {
              currentTitle = msg.now.party.title;
              titleEl.textContent = currentTitle;
              syncRoomUrlAndSession();
            }
            if (!currentTag) {
              hydrateRoomMeta();
              metaTimers.push(setTimeout(hydrateRoomMeta, 2200));
              metaTimers.push(setTimeout(hydrateRoomMeta, 5500));
            }
            hasTrack = Boolean(msg.now?.track);
            activePlayer?.setNow(msg.now);
            chatPanel.setSong(msg.now);
            controls.setSkipVotes(0, 0);
            syncPermissions();
          }
          if (Array.isArray(msg.queue)) renderQueue(msg.queue);
          if (msg.host_away) {
            const line = msg.has_staff
              ? "The host stepped away. Co-hosts can keep running the queue."
              : "The host stepped away. Anyone can add songs and vote to skip while they're gone.";
            chatPanel.addSystem(line);
            announce(line);
          }
          if (msg.host_back) {
            chatPanel.addSystem("The host is back.");
            announce("The host is back.");
          }
          if (msg.mode) {
            currentMode = msg.mode;
            updateFacts();
            controls.setMode(currentMode);
            syncPermissions();
            const modeMsg = `Queue set to ${modeLabel(currentMode).toLowerCase()}.`;
            chatPanel.addSystem(modeMsg);
            announce(modeMsg);
          }
          if (msg.vote_skip) {
            controls.setSkipVotes(msg.vote_skip.votes, msg.vote_skip.needed);
            const voteMsg = `Skip votes: ${msg.vote_skip.votes} of ${msg.vote_skip.needed}.`;
            controls.setStatus(voteMsg);
            announce(voteMsg);
          }
          if (msg.skip) {
            controls.setSkipVotes(0, 0);
            if (msg.skip.reason === "vote_skip") {
              chatPanel.addSystem("Skipped by vote.");
              announce("Skipped by vote.");
            } else if (msg.skip.reason === "embed_failed") {
              chatPanel.addSystem("Skipped a song YouTube couldn't play in the browser.");
              announce("Skipped a song that couldn't play in the browser.");
            }
          }
          if (msg.reacts?.e) {
            reactionsPanel.applyBatch(msg.reacts.e);
            frame.react(msg.reacts.e);
          }
          if (msg.typing && msg.typing.id !== selfMember.id) {
            if (msg.typing.name) names.set(msg.typing.id, msg.typing.name);
            typingIn.set(msg.typing.id, msg.typing.active === true);
          }
          if (msg.picking && msg.picking.id !== selfMember.id) pickingIn.set(msg.picking.id, msg.picking.active === true);
          if (msg.chat) {
            if (msg.chat.enabled === false) {
              frame.side.lock("chat", true);
              chatPanel.setEnabled(false, "Chat off", { noticeText: "Chat was turned off." });
            } else if (typeof msg.chat.text === "string") {
              if (msg.chat.from) typingIn.set(msg.chat.from, false);
              const isOwn = isFromSelf(msg.chat, selfMember.id);
              chatPanel.addMessage(msg.chat, { self: isOwn });
              if (!isOwn && frame.side.picked !== "chat") frame.side.badge("chat", "•");
            }
          }
          if (msg.reported) {
            controls.setStatus("Report sent. Thanks for letting us know.", "ok");
          }
          if (msg.delisted) {
            chatPanel.addSystem("This room was hidden from the open list for review.");
          }
          if (msg.handoff?.code) controls.triggerHandoff(msg.handoff.code);
          if (msg.handoff?.pending) controls.setStatus("Noobify Desktop is connecting to take over your seat...", "ok");
          if (msg.handoff_complete) controls.setStatus("Moved to Noobify Desktop.", "ok");
          if (msg.banned) {
            showDirectory("You were removed from this room.", "error");
            return;
          }
          if (msg.ended) {
            const closedMsg = currentTitle && currentTitle !== "Public Room" ? `"${currentTitle}" has closed.` : "This room has closed.";
            showDirectory(closedMsg, "warn", { recovery: true });
            return;
          }
          if (msg.error) {
            const text = friendlyError(msg.error, msg.scope);
            if (["host_dj_only", "duration_required", "track_too_long", "queue_full", "queue_quota", "queue_address_quota", "invalid_yt_id", "invalid_sc_url", "blocked_text", "media_url_forbidden"].includes(msg.error)) {
              queueNotice.textContent = text;
              queueNotice.className = "inline-msg is-error";
              queueNotice.hidden = false;
            } else if (msg.error === "vote_skip_disabled" || msg.error === "report_too_soon") {
              controls.setStatus(text, "warn");
            } else if (msg.error === "rate_limited" && msg.scope === "react") {
              reactionsPanel.setNotice(text, true);
            } else {
              chatPanel.showError(msg.error, msg.scope);
            }
          }
        },
        onClose: ({ code, byUser }) => {
          if (byUser || !guard.isCurrent(roomGen)) return;
          rejoinInFlight = false;
          if (code === 4010) {
            handedOffToDesktop = true;
            activeSocket = null;
            clearActiveRoomSession();
            controls.setStatus("Moved to Noobify Desktop.", "ok");
            return;
          }
          if (code === 4001) {
            const closedMsg = currentTitle && currentTitle !== "Public Room" ? `"${currentTitle}" has closed.` : "This room has closed.";
            showDirectory(closedMsg, "warn", { recovery: true });
            return;
          }
          if (code === 4003) {
            showDirectory("You were disconnected from this room. Join again to keep listening.", "error", { recovery: true });
            return;
          }
          attemptReconnect();
        },
      });
      activeSocket = sock;
      sock.connect();
    }

    async function attemptReconnect() {
      if (!guard.isCurrent(roomGen) || handedOffToDesktop || rejoinInFlight) return;
      isReconnecting = true;
      document.body.classList.add("is-lost");
      chatPanel.setReconnecting(true);
      reactionsPanel.setDisabled(true);
      controls.setReconnecting(true);
      syncPermissions();
      renderFacts(factsEl, [currentTag ? vibeTitle(currentTag) : null, "Offline"].filter(Boolean));
      if (reconnectAttempts >= 3) {
        reconnectBanner.show("Connection lost.", {
          onRetry: () => {
            if (!guard.isCurrent(roomGen) || handedOffToDesktop || rejoinInFlight) return;
            reconnectAttempts = 0;
            attemptReconnect();
          },
          onBack: () => showDirectory(),
        });
        announce("Connection lost.");
        return;
      }
      reconnectAttempts += 1;
      const delayMs = reconnectAttempts * 1200;
      reconnectBanner.show("Reconnecting to the room...", {
        onBack: () => showDirectory(),
      });
      if (reconnectTimer) clearTimeout(reconnectTimer);
      reconnectTimer = setTimeout(async () => {
        reconnectTimer = null;
        if (!guard.isCurrent(roomGen) || handedOffToDesktop || rejoinInFlight) return;
        rejoinInFlight = true;
        const res = await joinPublicRoom(cfg.relay, door, { name: displayName, hostKey: activeHostKey });
        if (!guard.isCurrent(roomGen) || handedOffToDesktop) {
          rejoinInFlight = false;
          return;
        }
        if (res.status === 451) {
          rejoinInFlight = false;
          return showClosed();
        }
        if (!res.ok || !res.data?.ticket) {
          rejoinInFlight = false;
          if (res.status === 404 || res.status === 410 || res.data?.error === "room_ended" || res.data?.error === "room_not_found") {
            const closedMsg = currentTitle && currentTitle !== "Public Room" ? `"${currentTitle}" has closed.` : "This room has closed.";
            showDirectory(closedMsg, "warn", { recovery: true });
            return;
          }
          attemptReconnect();
          return;
        }
        connectSocket(res.data.ticket, true);
      }, delayMs);
    }

    // Stale tab after hours / network return: verify socket health and auto-reconnect immediately.
    const onWake = () => {
      if (!guard.isCurrent(roomGen) || handedOffToDesktop) return;
      if (document.hidden) {
        lastHiddenAt = Date.now();
        return;
      }
      const hiddenMs = lastHiddenAt ? Date.now() - lastHiddenAt : 0;
      lastHiddenAt = 0;
      if (!activeSocket || !activeSocket.isOpen()) {
        if (rejoinInFlight) return;
        if (reconnectTimer) {
          clearTimeout(reconnectTimer);
          reconnectTimer = null;
        }
        reconnectAttempts = 0;
        attemptReconnect();
      } else if (hiddenMs >= 30_000) {
        activeSocket.send({ roster_sync: { last_seq: 0 } });
      }
    };
    document.addEventListener("visibilitychange", onWake);
    window.addEventListener("online", onWake);
    activeCleanups.push(
      () => document.removeEventListener("visibilitychange", onWake),
      () => window.removeEventListener("online", onWake),
    );

    connectSocket(ticket, false);
  }

  const startDoor = new URLSearchParams(location.search).get("door");
  const savedRoom = readActiveRoomSession();
  if (startDoor && isValidDoor(startDoor)) {
    joinByDoor(startDoor);
  } else if (savedRoom) {
    joinByDoor(savedRoom.door, savedRoom.title, savedRoom.tag, { listed: savedRoom.listed });
  } else {
    showDirectory();
  }
}
