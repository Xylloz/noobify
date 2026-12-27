// /live/: the front door. Match with a stranger, or tune in to a station or a room.
// Inert without staging mode (bootStagingPage returns null and does zero network work).

import { liveHref, TRUST_BADGE, TRUST_SHORT, TRUST_LONG, REGION_LINE } from "./config.js";
import { el, clear, formatArtists, vibeTitle } from "./safe.js";
import { getRooms, getStations, getStationNow } from "./relay.js";
import { bootStagingPage } from "./ui.js";
import { setView, cover } from "./frame.js";
import { icon } from "./icons.js";
import { mountLiveVisualizer } from "./stageviz.js";

const boot = bootStagingPage("hub");
if (boot) {
  const { cfg, setBannerState } = boot;
  const app = document.getElementById("live-app");
  setView("front");

  let activeViz = null;
  let liveState = {
    loaded: false,
    offline: false,
    regionClosed: false,
    totalListeners: 0,
    publicRooms: [],
    stations: [],
    stationCount: 0,
    featured: null,
  };

  function buildStageBox(captionEl, overlayCopyEl) {
    const vizHost = el("div", { className: "hub-viz-canvas" });
    const stageBtn = el("button", { type: "button", className: "hub-viz-btn", "aria-pressed": "true", dataset: { vlook: "stage" }, text: "Stage" });
    const auroraBtn = el("button", { type: "button", className: "hub-viz-btn", "aria-pressed": "false", dataset: { vlook: "aurora" }, text: "Aurora" });
    const vizToggle = el("div", { className: "hub-viz-pick", role: "group", "aria-label": "Visualizer style" }, stageBtn, auroraBtn);
    const vizArea = el("div", { className: "hub-viz-area" }, vizHost, vizToggle);
    const stageBody = el("div", { className: "hub-stage-top" }, vizArea, overlayCopyEl);
    const box = el("div", { className: "hub-stage tile" }, stageBody, captionEl);

    if (activeViz) {
      activeViz.destroy();
      activeViz = null;
    }
    activeViz = mountLiveVisualizer(vizHost, {
      onLookChange(vlook) {
        stageBtn.setAttribute("aria-pressed", String(vlook === "stage"));
        auroraBtn.setAttribute("aria-pressed", String(vlook === "aurora"));
      },
    });
    if (activeViz) {
      const cur = activeViz.getLook();
      stageBtn.setAttribute("aria-pressed", String(cur === "stage"));
      auroraBtn.setAttribute("aria-pressed", String(cur === "aurora"));
      const anyPlaying = Boolean(liveState.featured?.track || liveState.publicRooms.some((r) => r.playing));
      activeViz.setMusic({ playing: anyPlaying });
    } else {
      vizToggle.hidden = true;
    }
    vizToggle.addEventListener("click", (ev) => {
      const btn = ev.target.closest("button[data-vlook]");
      if (!btn || !activeViz) return;
      activeViz.setLook(btn.dataset.vlook);
    });
    return box;
  }

  function makeEntry(href, ico, title, line, meta = "") {
    return el(
      "a",
      { className: "entry is-slim", href: liveHref(href, cfg) },
      el("span", { className: "entry-i", "aria-hidden": "true" }, icon(ico)),
      el("span", { className: "entry-t", text: title }),
      el("span", { className: "entry-s dim", text: line }),
      meta ? el("span", { className: "entry-m", text: meta }) : null,
    );
  }

  function makeHeadline() {
    return el(
      "h1",
      { className: "big" },
      el("span", { className: "hl-1", text: "Listen together," }),
      el("br"),
      el("em", { className: "hl-2", text: "right now." }),
    );
  }

  function makeFeaturedRibbon() {
    const feat = liveState.featured;
    if (!feat) {
      return el(
        "div",
        { className: "hub-onair is-idle" },
        el("span", { className: "hub-onair-dot", "aria-hidden": "true" }),
        el(
          "div",
          { className: "hub-onair-txt" },
          el("span", { className: "hub-onair-k", text: "On air right now" }),
          el("strong", { className: "hub-onair-t ell", text: "House Radio · 6 stations ready" }),
          el("span", { className: "hub-onair-s dim ell", text: "Six 24/7 stations, always playing" }),
        ),
        el("a", { className: "qbtn hub-onair-go", href: liveHref("/live/radio", cfg), text: "Tune in" }),
      );
    }
    const artTrack = feat.track || (feat.art ? { art: feat.art } : null);
    return el(
      "div",
      { className: "hub-onair" },
      cover(artTrack),
      el(
        "div",
        { className: "hub-onair-txt" },
        el("span", { className: "hub-onair-k", text: feat.kicker }),
        el("strong", { className: "hub-onair-t ell", text: feat.title }),
        el("span", { className: "hub-onair-s dim ell", text: feat.sub }),
      ),
      el("a", { className: "qbtn hub-onair-go", href: liveHref(feat.href, cfg), text: feat.cta }),
    );
  }

  function makeLiveShelf(maxItems = 4) {
    const items = [];
    for (const r of liveState.publicRooms.slice(0, maxItems)) {
      const n = Number(r.listeners) || 0;
      items.push({
        href: `/live/rooms?door=${encodeURIComponent(r.door)}`,
        kind: r.playing ? "Live room" : "Open room",
        isLive: r.playing === true,
        name: r.title || "Public Room",
        song: r.track_name ? `${r.track_name}${r.track_artist ? ` · ${r.track_artist}` : ""}` : vibeTitle(r.tag || "anything"),
        meta: `${n} listening`,
        track: r.track_art ? { art: r.track_art } : null,
        cta: "Join",
      });
    }
    for (const st of liveState.stations) {
      if (items.length >= maxItems) break;
      const tr = st.now?.track;
      items.push({
        href: `/live/radio?station=${encodeURIComponent(st.station.id)}`,
        kind: "House Radio",
        isLive: true,
        name: st.station.title || vibeTitle(st.station.id),
        song: tr?.name ? `${tr.name}${tr.artists ? ` · ${formatArtists(tr.artists)}` : ""}` : "24/7 station on air",
        meta: st.listeners > 0 ? `${st.listeners} listening` : "On air",
        track: tr || null,
        cta: "Tune in",
      });
    }

    const head = el(
      "div",
      { className: "hub-shelf-head" },
      el("h2", { text: liveState.publicRooms.length > 0 ? "Playing right now" : "On air right now" }),
      el("a", { className: "hub-shelf-more", href: liveHref(liveState.publicRooms.length > 0 ? "/live/rooms" : "/live/radio", cfg), text: liveState.publicRooms.length > 0 ? "Browse all rooms" : "All 6 stations" }),
    );

    if (items.length === 0) {
      return el(
        "section",
        { className: "hub-shelf", "aria-label": "Playing right now" },
        head,
        el(
          "div",
          { className: "hub-shelf-empty tile" },
          el("p", { text: liveState.offline ? "Preview server is offline." : "No rooms open yet — start a party or drop into House Radio." }),
          el(
            "div",
            { className: "hub-shelf-empty-acts" },
            el("a", { className: "btn", href: liveHref("/live/rooms?create=1", cfg), text: "Start a party" }),
            el("a", { className: "qbtn", href: liveHref("/live/radio", cfg), text: "House Radio" }),
          ),
        ),
      );
    }

    const grid = el("div", { className: "hub-live-grid" });
    for (const it of items) {
      grid.appendChild(
        el(
          "a",
          { className: "hub-live-card tile", href: liveHref(it.href, cfg) },
          cover(it.track),
          el(
            "div",
            { className: "hub-live-body" },
            el("span", { className: `hub-live-kind${it.isLive ? " is-live" : ""}`, text: it.kind }),
            el("strong", { className: "hub-live-name ell", text: it.name }),
            el("span", { className: "hub-live-song dim ell", text: it.song }),
          ),
          el(
            "div",
            { className: "hub-live-end" },
            el("span", { className: "hub-live-meta dim", text: it.meta }),
            el("span", { className: "hub-live-cta", text: it.cta }),
          ),
        ),
      );
    }
    return el("section", { className: "hub-shelf", "aria-label": "Playing right now" }, head, grid);
  }

  function makeTrust() {
    return el(
      "details",
      { className: "trust" },
      el("summary", { className: "trust-badge" }, icon("lock"), el("span", { text: TRUST_BADGE })),
      el("p", { className: "trust-short", text: TRUST_SHORT }),
      el("p", { className: "trust-long dim", text: TRUST_LONG }),
    );
  }

  function makeKick() {
    const kickText = el("span");
    if (liveState.regionClosed) {
      kickText.textContent = REGION_LINE;
    } else if (!liveState.loaded) {
      kickText.textContent = "Noobify Live";
    } else if (liveState.totalListeners > 0) {
      kickText.append(
        el("b", { className: "strong", text: `${liveState.totalListeners} ${liveState.totalListeners === 1 ? "person" : "people"}` }),
        " listening right now",
      );
    } else {
      kickText.textContent = "Stations are on air. Be the first in a room.";
    }
    const kick = el("p", { className: "kick" }, el("i", { "aria-hidden": "true" }), kickText);
    if (liveState.offline) kick.hidden = true;
    return kick;
  }

  function makeErrorBox() {
    if (!liveState.offline) return null;
    return el(
      "div",
      { className: "status-box is-error", role: "alert" },
      el("h2", { text: "Can't reach the preview server" }),
      el("p", { text: "Check that it's running, then try again." }),
      el("div", { className: "status-actions" }, el("button", { type: "button", className: "qbtn", text: "Try again", onClick: () => location.reload() })),
    );
  }

  function render() {
    clear(app);
    const stCount = liveState.stationCount || liveState.stations.length || 6;
    const radioMeta = `${stCount} stations on air`;
    const primaryCtas = el(
      "div",
      { className: "hub-cta" },
      el("a", { className: "btn lg hub-primary-btn", href: liveHref("/live/rooms", cfg) }, icon("people"), el("span", { text: "Join a room" })),
      el("a", { className: "qbtn lg", href: liveHref("/live/rooms?create=1", cfg) }, icon("plus"), el("span", { text: "Start a party" })),
    );

    const copy = el(
      "div",
      { className: "copy hub-copy" },
      makeKick(),
      makeHeadline(),
      el("p", { className: "lede", text: "Drop into a live room or 24/7 radio and hear every song in sync." }),
      primaryCtas,
      makeErrorBox(),
    );
    const hero = el("section", { className: "hub-hero" }, buildStageBox(makeFeaturedRibbon(), copy));
    const entries = el(
      "div",
      { className: "entries hub-slim-row" },
      makeEntry("/live/radio", "vol", "House Radio", "Six 24/7 stations, always playing.", radioMeta),
      makeEntry("/live/duet", "chat", "Meet a stranger", "Pair up, chat, and trade songs.", "1-on-1 aux"),
    );
    const foot = el("div", { className: "hub-foot" }, makeTrust());
    const main = el("main", { className: "hub", id: "main" }, hero, entries, makeLiveShelf(4), foot);
    app.appendChild(main);
  }

  render();

  // Only real numbers from the relay: people in rooms and stations right now + what is playing on air.
  Promise.all([getRooms(cfg.relay, { limit: 50 }), getStations(cfg.relay)]).then(async ([roomsRes, stRes]) => {
    if (roomsRes.status === 451) {
      setBannerState(true);
      liveState.loaded = true;
      liveState.regionClosed = true;
      render();
      return;
    }
    if (!roomsRes.ok) {
      setBannerState(false, "Local preview · Server offline");
      liveState.loaded = true;
      liveState.offline = true;
      render();
      return;
    }
    setBannerState(true);
    const rooms = Array.isArray(roomsRes.data?.rooms) ? roomsRes.data.rooms : [];
    const total = rooms.reduce((sum, r) => sum + (Number(r.listeners) || 0), 0);
    const listenersByTag = new Map();
    const publicRooms = [];
    for (const r of rooms) {
      if (r.tier === "radio") {
        if (r.tag) listenersByTag.set(r.tag, (listenersByTag.get(r.tag) || 0) + (Number(r.listeners) || 0));
      } else {
        publicRooms.push(r);
      }
    }
    publicRooms.sort((a, b) => Number(b.playing === true) - Number(a.playing === true) || (Number(b.listeners) || 0) - (Number(a.listeners) || 0));

    const readyStations = stRes.ok && Array.isArray(stRes.data?.stations)
      ? stRes.data.stations.filter((s) => s.ready)
      : [];
    const stationDetails = await Promise.all(
      readyStations.slice(0, 4).map(async (st) => {
        const nowRes = await getStationNow(cfg.relay, st.id);
        return { station: st, now: nowRes.ok ? nowRes.data?.now : null, listeners: listenersByTag.get(st.id) || 0 };
      }),
    );

    let featured = null;
    const playingRoom = publicRooms.find((r) => r.playing && r.track_name);
    if (playingRoom) {
      featured = {
        kicker: `Live room · ${playingRoom.listeners || 1} listening`,
        title: playingRoom.track_name,
        sub: `${playingRoom.title}${playingRoom.track_artist ? ` · ${playingRoom.track_artist}` : ""}`,
        art: playingRoom.track_art || "",
        href: `/live/rooms?door=${encodeURIComponent(playingRoom.door)}`,
        cta: "Join room",
      };
    } else {
      const liveSt = stationDetails.find((s) => s.now?.track?.name) || stationDetails[0];
      if (liveSt) {
        const tr = liveSt.now?.track;
        featured = {
          kicker: `House Radio · ${liveSt.station.title || vibeTitle(liveSt.station.id)}`,
          title: tr?.name || liveSt.station.title || "On air",
          sub: tr?.artists ? formatArtists(tr.artists) : "24/7 station on air",
          track: tr || null,
          href: `/live/radio?station=${encodeURIComponent(liveSt.station.id)}`,
          cta: "Tune in",
        };
      }
    }

    liveState = {
      loaded: true,
      offline: false,
      regionClosed: false,
      totalListeners: total,
      publicRooms,
      stations: stationDetails,
      stationCount: readyStations.length,
      featured,
    };
    render();
  });
}
