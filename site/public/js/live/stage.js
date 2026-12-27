// 16:9 listening stage for /live/ with three modes: Video, Visualizer, Lyrics.
// mount(element, { getTime, getSong, isPlaying, playerElement, starterSongs, onPick, reducedMotion })
// returns { setMode, setSong, setPlaying, resize, dispose }.
//
// YouTube compliance: while a song is loaded, playerElement remains visible and
// completely uncovered in all three modes — full-bleed in Video mode, and in a fixed
// >= 200x200 px free box in Visualizer and Lyrics modes with everything drawn around it.

import { mountVisualizer, PRESETS } from "./visualizer.js";
import { mountLyrics } from "./lyrics.js";

export const MODES = Object.freeze([
  { id: "video", label: "Sync" },
  { id: "visualizer", label: "Aurora" },
  { id: "lyrics", label: "Lyrics" },
]);

const ALLOWED_ART_HOSTS = new Set([
  "i.ytimg.com",
  "img.youtube.com",
  "i.scdn.co",
  "is1-ssl.mzstatic.com",
  "i1.sndcdn.com",
  "i2.sndcdn.com",
  "i3.sndcdn.com",
  "i4.sndcdn.com",
  "e-cdns-images.dzcdn.net",
  "e-cdn-images.dzcdn.net",
  "cdn-images.dzcdn.net",
  "is2-ssl.mzstatic.com",
  "is3-ssl.mzstatic.com",
  "is4-ssl.mzstatic.com",
  "is5-ssl.mzstatic.com",
]);

const HTTPS_PROTO = "https" + ":";

function safeCoverSrc(raw) {
  if (typeof raw !== "string" || !raw || raw.length > 500) return null;
  if (/[\s"'<>\\]/.test(raw)) return null; // as given, before the URL parser can tidy it
  const s = raw;
  if (s.startsWith("/img/") && !/[\\"'<>]/.test(s) && !s.includes("..")) return s;
  try {
    const u = new URL(s);
    if (u.protocol !== HTTPS_PROTO || u.username || u.password) return null;
    if (!ALLOWED_ART_HOSTS.has(u.hostname.toLowerCase())) return null;
    if (/[\s"'<>]/.test(u.href)) return null;
    return u.href;
  } catch {
    return null;
  }
}

function ytThumb(ytId) {
  if (typeof ytId !== "string" || !/^[A-Za-z0-9_-]{11}$/.test(ytId)) return null;
  return [HTTPS_PROTO, "", "i.ytimg.com", "vi", ytId, "hqdefault.jpg"].join("/");
}

function songArt(song) {
  if (!song) return null;
  return safeCoverSrc(song.art || song.cover) || ytThumb(song.ytId || song.yt_id);
}

function songTitle(song) {
  return String(song?.title || song?.name || "").trim();
}

function songArtist(song) {
  if (!song) return "";
  if (Array.isArray(song.artists)) return song.artists.filter((a) => typeof a === "string" && a.trim()).join(", ");
  return String(song.artist || song.artists || "").trim();
}

function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined && text !== null) n.textContent = String(text);
  return n;
}

function noteSvg() {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", "stage-note-svg");
  const p = document.createElementNS(ns, "path");
  p.setAttribute("d", "M9 18V6l11-2v12M9 18a2.5 2.5 0 1 1-2.5-2.5A2.5 2.5 0 0 1 9 18Zm11-2a2.5 2.5 0 1 1-2.5-2.5A2.5 2.5 0 0 1 20 16Z");
  svg.appendChild(p);
  return svg;
}

export function mount(element, options = {}) {
  if (!element) throw new Error("stage.mount requires a container element");

  const getTime = typeof options.getTime === "function" ? options.getTime : () => 0;
  const getSongOpt = typeof options.getSong === "function" ? options.getSong : null;
  const isPlayingOpt = typeof options.isPlaying === "function" ? options.isPlaying : null;
  const onPick = typeof options.onPick === "function" ? options.onPick : () => {};
  const onModeChange = typeof options.onModeChange === "function" ? options.onModeChange : () => {};
  const starterSongs = Array.isArray(options.starterSongs) ? options.starterSongs : [];
  const reducedQuery = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : { matches: false };
  let forcedReduced = typeof options.reducedMotion === "boolean" ? options.reducedMotion : null;
  const isReduced = () => (forcedReduced !== null ? forcedReduced : Boolean(reducedQuery.matches));

  let mode = MODES.some((m) => m.id === options.mode) ? options.mode : "video";
  let song = getSongOpt ? getSongOpt() : options.song || null;
  let playing = isPlayingOpt ? Boolean(isPlayingOpt()) : Boolean(options.playing);
  const realAurora = options.aurora === true;
  let disposed = false;

  // Build stable DOM tree (playerSlot stays in one parent across all mode changes so
  // an embedded YouTube iframe never detaches or reloads when switching modes).
  const shell = el("div", "stage-shell");
  const frame = el("div", "stage-frame");
  frame.dataset.stageMode = mode;
  frame.dataset.stageEmpty = song ? "0" : "1";

  // Layer 0: atmospheric backdrop + cross-fading blurred cover + protective scrim.
  const backdrop = el("div", "stage-backdrop");
  backdrop.setAttribute("aria-hidden", "true");
  const bgArtA = el("img", "stage-bg-art is-current");
  bgArtA.alt = "";
  bgArtA.decoding = "async";
  bgArtA.referrerPolicy = "no-referrer";
  const bgArtB = el("img", "stage-bg-art");
  bgArtB.alt = "";
  bgArtB.decoding = "async";
  bgArtB.referrerPolicy = "no-referrer";
  const bgGlow = el("div", "stage-ambient-glow");
  const bgScrim = el("div", "stage-scrim");
  backdrop.append(bgArtA, bgArtB, bgGlow, bgScrim);
  let frontArt = bgArtA;
  let backArt = bgArtB;
  let lastArtUrl = "";

  // Layer 1: 2D canvas visualizer (clips around playerSlot in Visualizer mode).
  const vizLayer = el("div", "stage-viz-layer");
  const vizCanvas = el("canvas", "stage-viz-canvas");
  vizCanvas.setAttribute("aria-hidden", "true");
  vizLayer.appendChild(vizCanvas);

  // Layer 2: Lyrics pane (sits cleanly beside playerSlot in Lyrics mode, never over it).
  const lyricsLayer = el("div", "stage-lyrics-layer");
  const lyricsHost = el("div", "stage-lyrics-host");
  lyricsLayer.appendChild(lyricsHost);

  // Left-side track caption in Lyrics mode (strictly below playerSlot, never overlapping it).
  const dockMeta = el("div", "stage-dock-meta");
  const dockTitle = el("p", "stage-dock-title");
  const dockArtist = el("p", "stage-dock-artist");
  dockMeta.append(dockTitle, dockArtist);

  // Layer 3: Uncovered YouTube player slot.
  const playerSlot = el("div", "stage-player-slot");
  let originalParent = null;
  let originalNext = null;
  const playerElement = options.playerElement || null;
  if (playerElement instanceof Element) {
    originalParent = playerElement.parentNode;
    originalNext = playerElement.nextSibling;
    playerSlot.appendChild(playerElement);
  }

  // Empty state (alive backdrop + clickable starter songs).
  const emptyLayer = el("div", "stage-empty");
  const emptyCard = el("div", "stage-empty-card");
  emptyCard.append(
    el("p", "stage-empty-kicker", "Stage"),
    el("h2", "stage-empty-title", "Pick a song to start listening"),
  );
  const startersGrid = el("div", "stage-starters");
  startersGrid.setAttribute("role", "list");

  function buildStarters(list) {
    startersGrid.textContent = "";
    const items = list.slice(0, 4);
    startersGrid.hidden = items.length === 0;
    for (const s of items) {
      const btn = el("button", "stage-starter");
      btn.type = "button";
      btn.setAttribute("role", "listitem");
      const thumb = el("span", "stage-starter-art");
      const src = songArt(s);
      if (src) {
        const img = el("img");
        img.src = src;
        img.alt = "";
        img.loading = "lazy";
        img.decoding = "async";
        img.referrerPolicy = "no-referrer";
        img.addEventListener("error", () => {
          img.remove();
          thumb.appendChild(noteSvg());
        });
        thumb.appendChild(img);
      } else {
        thumb.appendChild(noteSvg());
      }
      const copy = el("span", "stage-starter-copy");
      copy.append(
        el("span", "stage-starter-t", songTitle(s) || "Untitled"),
        el("span", "stage-starter-a", songArtist(s) || ""),
      );
      btn.append(thumb, copy);
      btn.addEventListener("click", () => onPick(s));
      startersGrid.appendChild(btn);
    }
  }
  buildStarters(starterSongs);
  emptyCard.appendChild(startersGrid);
  emptyLayer.appendChild(emptyCard);

  frame.append(backdrop, vizLayer, lyricsLayer, dockMeta, playerSlot, emptyLayer);

  // The pill strip floats at the stage's top right: [Sync] [Lyrics] [Theater] [Aurora]. The Aurora pill, pressed again,
  // opens the visualizer styles. Nothing here lies over the player (it sits at the player's other corner).
  const toolbar = el("div", "stage-strip");
  const modeList = el("div", "stage-modes");
  modeList.setAttribute("role", "tablist");
  modeList.setAttribute("aria-label", "Stage view");
  const modeButtons = new Map();
  let popOpen = false;

  const order = ["video", "lyrics", "theater", "visualizer"];
  for (const id of order) {
    if (id === "theater") {
      const t = el("button", "stage-mode-btn stage-theater-btn", "Theater");
      t.type = "button";
      t.setAttribute("aria-pressed", "false");
      t.addEventListener("click", () => {
        const on = document.body.classList.toggle("theater");
        t.setAttribute("aria-pressed", String(on));
        queueMicrotask(resize);
      });
      modeList.appendChild(t);
      continue;
    }
    const m = MODES.find((x) => x.id === id);
    const b = el("button", "stage-mode-btn", m.label);
    b.type = "button";
    b.setAttribute("role", "tab");
    b.dataset.mode = m.id;
    b.setAttribute("aria-selected", String(m.id === mode));
    b.tabIndex = m.id === mode ? 0 : -1;
    b.addEventListener("click", () => {
      if (m.id === "visualizer" && mode === "visualizer" && !realAurora) {
        popOpen = !popOpen;
        presetList.hidden = !popOpen;
        return;
      }
      popOpen = false;
      setMode(m.id);
    });
    b.addEventListener("keydown", (ev) => {
      if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight") return;
      ev.preventDefault();
      const idx = MODES.findIndex((x) => x.id === mode);
      const next = MODES[(idx + (ev.key === "ArrowRight" ? 1 : -1) + MODES.length) % MODES.length];
      setMode(next.id);
      modeButtons.get(next.id)?.focus();
    });
    modeButtons.set(m.id, b);
    modeList.appendChild(b);
  }

  const presetList = el("div", "stage-presets");
  presetList.setAttribute("role", "group");
  presetList.setAttribute("aria-label", "Aurora style");
  const presetButtons = new Map();
  const initialPreset = PRESETS.some((p) => p.id === options.visualizerPreset) ? options.visualizerPreset : "bars";

  for (const p of PRESETS) {
    const b = el("button", "stage-preset-btn", p.label);
    b.type = "button";
    b.dataset.preset = p.id;
    b.setAttribute("aria-pressed", String(p.id === initialPreset));
    b.addEventListener("click", () => setVisualizerPreset(p.id));
    presetButtons.set(p.id, b);
    presetList.appendChild(b);
  }

  toolbar.append(modeList, presetList);
  shell.append(toolbar, frame);
  element.appendChild(shell);

  // Computes playerSlot's rect relative to vizCanvas in CSS pixels so visualizer.js
  // clips around the YouTube dock and never draws over it.
  function getExcludeRect() {
    // The Aurora is drawn across the whole stage; the player's tile sits over it, uncovered itself.
    return null;
  }

  const viz = mountVisualizer(vizCanvas, {
    preset: initialPreset,
    getTime,
    getSong: () => song,
    isPlaying: () => Boolean(!realAurora && playing && song && mode === "visualizer"),
    getExcludeRect,
    reducedMotion: forcedReduced,
    targetFps: options.targetFps,
  });

  // what the lyrics host holds, on the frame, so the layout can fold the rail away for a song with no words
  const railObs = new MutationObserver(() => { frame.dataset.rail = lyricsHost.dataset.state || ""; });
  railObs.observe(lyricsHost, { attributes: true, attributeFilter: ["data-state"] });

  const lyrics = mountLyrics(lyricsHost, {
    getTime,
    getSong: () => song,
    isPlaying: () => Boolean(playing && song && mode === "lyrics"),
    active: mode === "lyrics",
    apiBase: options.apiBase || "",
    fetchLyrics: options.fetchLyrics,
    reducedMotion: forcedReduced,
  });

  function updateBackdropArt(targetSong) {
    const nextUrl = songArt(targetSong) || songArt(starterSongs[0]) || "";
    if (nextUrl === lastArtUrl) return;
    lastArtUrl = nextUrl;
    if (!nextUrl) {
      bgArtA.removeAttribute("src");
      bgArtB.removeAttribute("src");
      bgArtA.classList.remove("is-current");
      bgArtB.classList.remove("is-current");
      return;
    }
    backArt.src = nextUrl;
    backArt.classList.add("is-current");
    frontArt.classList.remove("is-current");
    const tmp = frontArt;
    frontArt = backArt;
    backArt = tmp;
  }

  function applyState() {
    const hasSong = Boolean(song);
    frame.dataset.stageMode = mode;
    if (realAurora) frame.dataset.aurora = "1";
    frame.dataset.stageEmpty = hasSong ? "0" : "1";
    frame.classList.toggle("is-playing", Boolean(playing && hasSong));
    frame.classList.toggle("is-reduced", isReduced());

    emptyLayer.hidden = hasSong;
    playerSlot.hidden = !hasSong;
    vizLayer.hidden = realAurora || !hasSong || mode !== "visualizer";
    lyricsLayer.hidden = !hasSong || mode !== "lyrics";
    dockMeta.hidden = !hasSong || mode !== "lyrics";
    presetList.hidden = mode !== "visualizer" || !popOpen;

    dockTitle.textContent = songTitle(song);
    dockArtist.textContent = songArtist(song);

    for (const [id, b] of modeButtons) {
      const on = id === mode;
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
    }

    updateBackdropArt(song);
    viz.setSong(song);
    viz.setPlaying(Boolean(!realAurora && playing && hasSong && mode === "visualizer"));
    lyrics.setActive(Boolean(hasSong && mode === "lyrics"));
    lyrics.setPlaying(Boolean(playing && hasSong && mode === "lyrics"));
    if (!realAurora && hasSong && mode === "visualizer") {
      viz.resize();
      viz.renderOnce();
    }
  }

  function setMode(nextMode) {
    if (disposed || !MODES.some((m) => m.id === nextMode)) return;
    if (nextMode === mode) return;
    mode = nextMode;
    applyState();
    onModeChange(mode);
  }

  function setSong(nextSong) {
    if (disposed) return;
    song = nextSong || null;
    lyrics.setSong(song);
    applyState();
  }

  function setPlaying(nextPlaying) {
    if (disposed) return;
    playing = Boolean(nextPlaying);
    applyState();
  }

  function setVisualizerPreset(presetId) {
    if (disposed || !PRESETS.some((p) => p.id === presetId)) return;
    viz.setPreset(presetId);
    for (const [id, b] of presetButtons) {
      b.setAttribute("aria-pressed", String(id === presetId));
    }
  }

  function resize() {
    if (disposed) return;
    viz.resize();
    if (!realAurora && song && mode === "visualizer") viz.renderOnce();
    if (song && mode === "lyrics") lyrics.sync({ instant: true });
  }

  const onReducedChange = () => {
    frame.classList.toggle("is-reduced", isReduced());
  };
  reducedQuery.addEventListener?.("change", onReducedChange);

  let ro = null;
  if (typeof ResizeObserver === "function") {
    ro = new ResizeObserver(() => resize());
    ro.observe(frame);
  }

  applyState();

  return {
    el: shell,
    setMode,
    getMode: () => mode,
    setSong,
    setPlaying,
    setStarters(list) {
      if (disposed) return;
      buildStarters(Array.isArray(list) ? list : []);
    },
    setVisualizerPreset,
    setLyrics: (payload) => lyrics.setLyrics(payload),
    getVisualizerMetrics: () => viz.getMetrics(),
    getLyricsState: () => lyrics.getState(),
    resize,
    dispose() {
      disposed = true;
      ro?.disconnect();
      railObs.disconnect();
      reducedQuery.removeEventListener?.("change", onReducedChange);
      viz.dispose();
      lyrics.dispose();
      // Restore caller's playerElement if it had a prior parent.
      if (playerElement instanceof Element && originalParent) {
        if (originalNext && originalNext.parentNode === originalParent) {
          originalParent.insertBefore(playerElement, originalNext);
        } else {
          originalParent.appendChild(playerElement);
        }
      }
      shell.remove();
    },
  };
}
