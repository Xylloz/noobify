// /live/radio: House Radio directory (all 6 stations) + live synced station room.

import { createRoomGuard } from "./guard.js";
import { el, clear, formatArtists, vibeTitle, friendlyError } from "./safe.js";
import { getStations, getStationNow, getRooms, joinStation, RoomSocket } from "./relay.js";
import { SyncPlayer } from "./player.js";
import { setView, cover, avatar, quad } from "./frame.js";
import { liveHref, CONSENT_SEND_NOTE } from "./config.js";
import { hasConsent, giveConsent } from "./consent.js";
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
} from "./ui.js";

const boot = bootStagingPage("radio");
if (boot) {
  const { cfg, setBannerState } = boot;
  const app = document.getElementById("live-app");

  const guard = createRoomGuard();
  let activeSocket = null;
  let activePlayer = null;
  let activeReactionsPanel = null;
  let reconnectTimer = null;
  let activeFrame = null;
  let displayName = "";
  try {
    displayName = sessionStorage.getItem("noobify-live-name") || "Listener";
  } catch {
    displayName = "Listener";
  }

  function saveName(val) {
    // One source for the name: the profile button. A stand-in is shown, never stored.
    const v = (val || "").trim().slice(0, 32);
    displayName = v || "Listener";
    try {
      if (v) sessionStorage.setItem("noobify-live-name", v);
      else sessionStorage.removeItem("noobify-live-name");
    } catch {}
  }
  window.addEventListener("live-name", (ev) => saveName(ev.detail));

  function cleanupActive() {
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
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
    if (activeFrame) {
      activeFrame.destroy();
      activeFrame = null;
    }
  }

  function listShell(rail = null) {
    cleanupActive();
    setView("list");
    clear(app);
    const aurora = el("div", { className: "front-aurora", "aria-hidden": "true" });
    const page = el("main", { className: "tile page has-ambient", id: "main" }, aurora);
    if (rail) {
      app.classList.add("with-rail");
      app.appendChild(rail);
    }
    app.appendChild(page);
    import("../bgviz.js")
      .then((mod) => {
        if (aurora.isConnected) mod.startBackground?.("calm", { host: aurora });
      })
      .catch(() => {});
    return page;
  }

  window.addEventListener("pagehide", () => {
    guard.next();
    cleanupActive();
  });

  const WORDS = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];

  // The big title: a mosaic of what is on right now, the name, a line, one Tune in button.
  function buildDirHeader(tracks = [], count = 6, onTune = null) {
    const art = tracks.length ? el("span", { className: "hd-art mosaic" }, quad(tracks.slice(0, 4))) : el("span", { className: "hd-art", "aria-hidden": "true" }, icon("vol"));
    return el(
      "header",
      { className: "hd live-head" },
      art,
      el(
        "div",
        {},
        el("p", { className: "k", text: "Station list" }),
        el("h1", { text: "House Radio" }),
        el("p", { className: "lede", text: `${WORDS[count] || count} stations, always on. Everyone on a station hears the same song at the same moment.` }),
        onTune ? el("button", { type: "button", className: "btn tune-btn", onClick: onTune }, icon("play"), el("span", { text: "Tune in" })) : null,
      ),
    );
  }

  // The left rail: where else to go, then the stations with what is on now. Only what is real.
  function buildRail(details, listenersByTag, publicRooms) {
    const covers = details.map((d) => d.now?.track).filter(Boolean);
    const link = (path, title, sub, current, tracks) =>
      el(
        "a",
        { className: `row big rail-link${current ? " is-current" : ""}`, href: liveHref(path, cfg), "aria-current": current ? "page" : null },
        quad(tracks),
        el("span", { className: "grow" }, el("span", { className: "t ell", text: title }), el("span", { className: "s ell", text: sub })),
      );
    const rail = el(
      "aside",
      { className: "tile rail", "aria-label": "Listen together" },
      el("div", { className: "label" }, icon("list"), el("h2", { text: "Listen together" })),
      el(
        "nav",
        { className: "rail-nav", "aria-label": "Ways to listen" },
        link("/live/duet", "Strangers", "Meet someone new · take turns", false, covers.slice(0, 4)),
        link("/live/radio", "House Radio", `${details.length} stations · always on`, true, covers.slice(0, 4).reverse()),
        link("/live/rooms", "Public rooms", publicRooms > 0 ? `${publicRooms} open now` : "Start one", false, covers.slice(2, 6)),
      ),
      el("div", { className: "label" }, el("h2", { text: "Stations" })),
    );
    const list = el("ul", { className: "rail-stations" });
    for (const { station, now } of details) {
      const n = listenersByTag.get(station.id) || 0;
      list.appendChild(
        el(
          "li",
          {},
          el(
            "button",
            {
              type: "button",
              className: "row rail-station",
              disabled: !station.ready,
              onClick: (ev) => enterStation(station.id, station.title, { disable: [ev.currentTarget] }),
            },
            cover(now?.track || null),
            el("span", { className: "grow" }, el("span", { className: "t ell", text: station.title || vibeTitle(station.id) }), el("span", { className: "s ell", text: n > 0 ? `Station · ${n} listening` : "Station" })),
          ),
        ),
      );
    }
    rail.appendChild(list);
    return rail;
  }

  async function showDirectory(noticeText = "") {
    const dirGen = guard.next();
    let page = listShell();
    page.appendChild(buildDirHeader());
    if (noticeText) {
      page.appendChild(el("p", { className: "inline-msg is-warn top-notice", role: "status", text: noticeText }));
    }
    page.appendChild(
      el(
        "div",
        { className: "status-box", role: "status", "aria-live": "polite" },
        el("h2", { text: "Loading stations..." }),
        el("p", { text: "Checking what's playing on each station." }),
      ),
    );

    const [listRes, roomsRes] = await Promise.all([
      getStations(cfg.relay),
      getRooms(cfg.relay, { limit: 50 }),
    ]);
    if (!guard.isCurrent(dirGen)) return;

    if (!listRes.ok) {
      setBannerState(false, "Local preview · Server offline");
      page = listShell();
      page.appendChild(buildDirHeader());
      page.appendChild(
        el(
          "div",
          { className: "status-box is-error", role: "alert" },
          el("h2", { text: "Couldn't load stations" }),
          el("p", { text: friendlyError(listRes.data?.error || "network_error") }),
          el(
            "div",
            { className: "status-actions" },
            el("button", { type: "button", className: "btn", text: "Try again", onClick: () => showDirectory() }),
          ),
        ),
      );
      return;
    }

    setBannerState(true);
    const stations = Array.isArray(listRes.data?.stations) ? listRes.data.stations : [];
    const dirRooms = Array.isArray(roomsRes.data?.rooms) ? roomsRes.data.rooms : [];
    const listenersByTag = new Map();
    for (const rm of dirRooms) {
      if (rm.tier === "radio" && rm.tag) {
        listenersByTag.set(rm.tag, (listenersByTag.get(rm.tag) || 0) + (Number(rm.listeners) || 0));
      }
    }

    const details = await Promise.all(
      stations.map(async (st) => {
        if (!st.ready) return { station: st, now: null };
        const r = await getStationNow(cfg.relay, st.id);
        return { station: st, now: r.ok ? r.data?.now : null };
      }),
    );
    if (!guard.isCurrent(dirGen)) return;

    const nowTracks = details.map((d) => d.now?.track).filter(Boolean);
    const publicRooms = dirRooms.filter((r) => r.tier !== "radio").length;
    page = listShell(details.length ? buildRail(details, listenersByTag, publicRooms) : null);
    const ready = details.filter((d) => d.station.ready);
    const busiest = ready.slice().sort((x, y) => (listenersByTag.get(y.station.id) || 0) - (listenersByTag.get(x.station.id) || 0))[0];
    page.appendChild(buildDirHeader(nowTracks, details.length, busiest ? () => enterStation(busiest.station.id, busiest.station.title) : null));
    if (noticeText) {
      page.appendChild(el("p", { className: "inline-msg is-warn top-notice", role: "status", text: noticeText }));
    }

    if (details.length === 0) {
      page.appendChild(
        el(
          "div",
          { className: "status-box" },
          el("h2", { text: "No stations on air" }),
          el("p", { text: "House Radio is turned off right now." }),
        ),
      );
      return;
    }

    // A table: number, cover, station, on now (song over artist), listening (only if the relay counts someone), a small button.
    const anyListeners = details.some((d) => (listenersByTag.get(d.station.id) || 0) > 0);
    const grid = el("section", { className: `stbl${anyListeners ? "" : " no-listen"}`, role: "table", "aria-label": "House Radio stations" });
    grid.appendChild(
      el(
        "div",
        { className: "strow sthead", role: "row" },
        el("span", { role: "columnheader", text: "#" }),
        el("span", { role: "columnheader" }, el("span", { className: "sr", text: "Cover" })),
        el("span", { role: "columnheader", text: "Station" }),
        el("span", { role: "columnheader", className: "c-on", text: "On now" }),
        anyListeners ? el("span", { role: "columnheader", className: "c-ls", text: "Listening" }) : null,
        el("span", { role: "columnheader" }, el("span", { className: "sr", text: "Tune in" })),
      ),
    );
    details.forEach(({ station, now }, i) => {
      const listeners = listenersByTag.get(station.id) || 0;
      const tr = now?.track;
      grid.appendChild(
        el(
          "article",
          { className: "strow station-card", role: "row", dataset: { stationId: station.id } },
          el("span", { role: "cell", className: "num", text: String(i + 1) }),
          el("span", { role: "cell", className: "c-cov" }, cover(tr || null)),
          el("div", { role: "cell", className: "nm" }, el("h2", { className: "t", text: station.title || vibeTitle(station.id) }), el("p", { className: "s", text: "Station" })),
          el(
            "div",
            { role: "cell", className: "c-on" },
            el("p", { className: "t ell", text: station.ready ? tr?.name || "Scheduled song" : "Off air" }),
            el("p", { className: "s ell", text: station.ready ? formatArtists(tr?.artists) : "" }),
          ),
          anyListeners ? el("span", { role: "cell", className: "c-ls listener-count", text: listeners > 0 ? String(listeners) : "" }) : null,
          el("span", { role: "cell", className: "c-go" }, el("button", {
            type: "button",
            className: "qbtn",
            disabled: !station.ready,
            "aria-label": `Listen to ${station.title || vibeTitle(station.id)}`,
            text: station.ready ? "Listen" : "Off air",
            onClick: (ev) => enterStation(station.id, station.title, { disable: [ev.currentTarget] }),
          })),
        ),
      );
    });
    page.appendChild(grid);
  }

  async function enterStation(stationId, fallbackTitle, { disable = [] } = {}) {
    return guard.runExclusive(
      async (myGen) => {
        listShell().appendChild(
          el(
            "div",
            { className: "status-box", role: "status", "aria-live": "polite" },
            el("h2", { text: `Tuning into ${fallbackTitle || vibeTitle(stationId)}...` }),
            el("p", { text: "Connecting to the station." }),
            el(
              "div",
              { className: "status-actions" },
              el("button", { type: "button", className: "qbtn", text: "Cancel", onClick: () => showDirectory() }),
            ),
          ),
        );

        const joined = await joinStation(cfg.relay, stationId, displayName);
        if (!guard.isCurrent(myGen)) return;
        if (!joined.ok || !joined.data?.ticket || !joined.data?.door) {
          showDirectory(friendlyError(joined.data?.error || (joined.status === 451 ? "region_unavailable" : "network_error")));
          return;
        }

        const { door, ticket, station, now: initialNow } = joined.data;
        const title = station?.title || fallbackTitle || vibeTitle(stationId);
        const roomGen = myGen;

        let selfId = "";
        let reconnectAttempts = 0;

        const reconnectBanner = createReconnectBanner();
        const controls = createRoomControls({
          allowVoteSkip: false,
          isHost: false,
          onLeave: () => showDirectory(),
          onHandoff: () => activeSocket?.send({ handoff_mint: true }),
        });
        const scheduleNote = el("p", {
          className: "host-note",
          text: "House Radio plays on one shared schedule, so queueing and skipping are off.",
        });

        const reactionsPanel = createReactionsPanel({
          onReact: (word) => activeSocket?.send({ react: { e: { [word]: 1 } } }),
        });
        activeReactionsPanel = reactionsPanel;

        const chatPanel = createChatPanel({
          maxChars: 240,
          onSend: (text) => activeSocket?.send({ chat: { text } }),
          consent: { needed: () => !hasConsent(), note: CONSENT_SEND_NOTE, given: giveConsent },
        });

        const rosterList = el("ul", { className: "roster-list", "aria-label": "Listeners in station" });
        const rosterCountEl = el("span", { className: "dim", text: "0 listening" });
        const rosterPanel = el(
          "section",
          { className: "side-sec col", "aria-label": "Listeners" },
          el("div", { className: "label" }, el("h2", { text: "People" }), rosterCountEl),
          rosterList,
        );

        const frame = createRoomFrame({
          tabs: [
            { id: "chat", label: "Chat", icon: "chat", panel: chatPanel.el },
            { id: "people", label: "People", icon: "people", panel: rosterPanel },
          ],
          menu: [controls.el, scheduleNote],
          reactions: reactionsPanel,
          leave: controls.leaveBtn,
          headTitle: `Radio · ${title}`,
          relay: cfg.relay,
        });
        activeFrame = frame;
        const factsEl = frame.stage.factsEl;
        frame.stage.titleEl.textContent = title;
        frame.stage.banner.appendChild(reconnectBanner.el);
        frame.stage.note.appendChild(controls.statusEl);
        renderFacts(factsEl, ["House Radio", "Connecting..."]);

        activePlayer = new SyncPlayer(frame.mounts, {
          radio: true,
          onEmbedFailed: (code, meta) => activeSocket?.send({
            embed_failed: {
              code,
              ...(meta?.yt_id ? { yt_id: meta.yt_id } : {}),
              ...(Number.isFinite(meta?.start) ? { start: meta.start } : {}),
            },
          }),
        });
        frame.watch(activePlayer);
        if (initialNow) activePlayer.setNow(initialNow);

        function renderRoster(members) {
          const n = members.length;
          renderFacts(factsEl, ["House Radio", `${n} listening`]);
          rosterCountEl.textContent = `${n} listening`;
          frame.side.badge("people", n || null);
          clear(rosterList);
          for (const m of members) {
            const isSelf = Boolean(selfId && m.id === selfId);
            const labelName = isSelf ? `${m.name || "Listener"} (you)` : m.name || "Listener";
            const showRole = m.role && m.role !== "listener";
            rosterList.appendChild(
              el(
                "li",
                { className: "row roster-row" },
                avatar(m.name),
                el("span", { className: "roster-name t ell", text: labelName }),
                showRole ? el("span", { className: "roster-role", text: m.role }) : null,
              ),
            );
          }
        }

        function connectSocket(connDoor, connTicket, isReconnect = false) {
          if (!guard.isCurrent(roomGen)) return;
          if (activeSocket) {
            activeSocket.close(1000, "replace");
            activeSocket = null;
          }
          const sock = new RoomSocket({
            relayOrigin: cfg.relay,
            door: connDoor,
            ticket: connTicket,
            onEvent: ({ type, msg, roster }) => {
              if (!guard.isCurrent(roomGen)) {
                sock.close(1000, "stale");
                return;
              }
              if (type !== "frame") return;
              if (msg.authed) {
                selfId = msg.self?.id || selfId;
                reconnectAttempts = 0;
                reconnectBanner.hide();
                setBannerState(true);
                chatPanel.setReconnecting(false);
                reactionsPanel.setDisabled(false);
                controls.setReconnecting(false);
                frame.side.lock("chat", msg.chat_enabled !== true);
                chatPanel.setEnabled(msg.chat_enabled === true, "Chat off", {
                  noticeText: "Chat is off right now.",
                });
                if (msg.now) activePlayer?.setNow(msg.now);
                chatPanel.setSong(msg.now || null);
                renderRoster(roster);
                chatPanel.addSystem(isReconnect ? "Reconnected to the station." : `Joined ${title}.`);
                return;
              }
              if (msg.roster) renderRoster(roster);
              if (msg.now) activePlayer?.setNow(msg.now);
              if (msg.now) chatPanel.setSong(msg.now);
              if (msg.reacts?.e) {
                reactionsPanel.applyBatch(msg.reacts.e);
                frame.react(msg.reacts.e);
              }
              if (msg.chat) {
                if (msg.chat.enabled === false) {
                  frame.side.lock("chat", true);
                  chatPanel.setEnabled(false, "Chat off", { noticeText: "Chat was turned off." });
                } else if (typeof msg.chat.text === "string") {
                  chatPanel.addMessage(msg.chat, { self: isFromSelf(msg.chat, selfId) });
                }
              }
              if (msg.handoff?.code) controls.triggerHandoff(msg.handoff.code);
              if (msg.handoff?.pending) controls.setStatus("Noobify Desktop is connecting to take over your seat...", "ok");
              if (msg.handoff_complete) controls.setStatus("Moved to Noobify Desktop.", "ok");
              if (msg.ended) {
                showDirectory("This station closed. Pick another station below.");
                return;
              }
              if (msg.error) {
                if (msg.error === "rate_limited" && msg.scope === "react") {
                  reactionsPanel.setNotice(friendlyError(msg.error, msg.scope), true);
                } else {
                  chatPanel.showError(msg.error, msg.scope);
                }
              }
            },
            onClose: ({ code, byUser }) => {
              if (byUser || !guard.isCurrent(roomGen)) return;
              if (code === 4010) {
                controls.setStatus("Moved to Noobify Desktop.", "ok");
                return;
              }
              if (code === 4001) {
                showDirectory("This station closed. Pick another station below.");
                return;
              }
              attemptReconnect();
            },
          });
          activeSocket = sock;
          sock.connect();
        }

        async function attemptReconnect() {
          if (!guard.isCurrent(roomGen)) return;
          chatPanel.setReconnecting(true);
          reactionsPanel.setDisabled(true);
          controls.setReconnecting(true);
          if (reconnectAttempts >= 3) {
            reconnectBanner.show("Connection lost. You can retry or pick another station.", {
              onRetry: () => {
                if (!guard.isCurrent(roomGen)) return;
                reconnectAttempts = 0;
                attemptReconnect();
              },
            });
            return;
          }
          reconnectAttempts += 1;
          const delayMs = reconnectAttempts * 1200;
          reconnectBanner.show(`Reconnecting to ${title}...`);
          renderFacts(factsEl, ["House Radio", "Reconnecting..."]);
          if (reconnectTimer) clearTimeout(reconnectTimer);
          reconnectTimer = setTimeout(async () => {
            if (!guard.isCurrent(roomGen)) return;
            const res = await joinStation(cfg.relay, stationId, displayName);
            if (!guard.isCurrent(roomGen)) return;
            if (res.status === 451) {
              showDirectory(friendlyError("region_unavailable"));
              return;
            }
            if (!res.ok || !res.data?.ticket || !res.data?.door) {
              attemptReconnect();
              return;
            }
            connectSocket(res.data.door, res.data.ticket, true);
          }, delayMs);
        }

        connectSocket(door, ticket, false);
      },
      { disable },
    );
  }

  const initialStation = new URLSearchParams(location.search).get("station");
  if (initialStation && /^[a-z]+$/.test(initialStation)) {
    enterStation(initialStation, vibeTitle(initialStation));
  } else {
    showDirectory();
  }
}
