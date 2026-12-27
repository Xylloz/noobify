// Local demo harness for stage.js, visualizer.js, and lyrics.js (site/tools, not shipped).
import { mount } from "/js/live/stage.js";

const params = new URLSearchParams(location.search);
const coverOverride = params.get("cover"); // "white" | "black" | null
const defaultArt = (normal) => (coverOverride === "white" ? "/img/test-white.png" : coverOverride === "black" ? "/img/test-black.png" : normal);

export const DEMO_TRACKS = [
  {
    id: "demo:midnight-drive",
    title: "Midnight Drive",
    artist: "Daft Punk",
    durationMs: 214000,
    bpm: 118,
    art: defaultArt("/img/v6/now-midnight-1200.png"),
  },
  {
    id: "demo:seoul-cairo",
    title: "Seoul to Cairo",
    artist: "Yuki & Layla",
    durationMs: 196000,
    bpm: 96,
    art: defaultArt("/img/v6/party-sakura-1200.png"),
  },
  {
    id: "demo:velvet-horizon",
    title: "Velvet Horizon",
    artist: "Portishead",
    durationMs: 205000,
    bpm: 84,
    art: defaultArt("/img/v6/library-moss-1200.png"),
  },
  {
    id: "demo:nightvision",
    title: "Nightvision",
    artist: "Daft Punk",
    durationMs: 105000,
    bpm: null,
    art: defaultArt("/img/hero-ember-1024.png"),
  },
];

// Build simulated YouTube player element.
const ytEl = document.createElement("div");
ytEl.id = "demo-yt-player";
ytEl.className = "demo-yt";
const ytBg = document.createElement("img");
ytBg.className = "demo-yt-bg";
ytBg.alt = "";
const ytInner = document.createElement("div");
ytInner.className = "demo-yt-inner";
const ytBadge = document.createElement("span");
ytBadge.className = "demo-yt-badge";
ytBadge.textContent = "YouTube Player";
const ytTitle = document.createElement("span");
ytTitle.className = "demo-yt-title";
const ytTime = document.createElement("span");
ytTime.className = "demo-yt-time";
ytInner.append(ytBadge, ytTitle, ytTime);
ytEl.append(ytBg, ytInner);

let currentSong = null;
let playing = false;
let timeSec = Number(params.get("t")) || 0;
let lastPerf = performance.now();

function getTime() {
  if (playing) {
    const now = performance.now();
    const dt = (now - lastPerf) / 1000;
    lastPerf = now;
    timeSec += dt;
    const dur = (currentSong?.durationMs || 210000) / 1000;
    if (timeSec >= dur) timeSec = 0;
  } else {
    lastPerf = performance.now();
  }
  return timeSec;
}

function fmt(sec) {
  const s = Math.max(0, Math.floor(sec));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

const initialMode = params.get("mode") || "video";
const initialPreset = params.get("preset") || "bars";
const targetFpsParam = Number(params.get("fps")) || 0;

const stage = mount(document.getElementById("stage-mount"), {
  getTime,
  getSong: () => currentSong,
  isPlaying: () => playing,
  playerElement: ytEl,
  starterSongs: DEMO_TRACKS,
  mode: initialMode,
  visualizerPreset: initialPreset,
  targetFps: targetFpsParam || undefined,
  onPick(song) {
    pickSong(song, true);
  },
});

const playBtn = document.getElementById("btn-play");
const clockEl = document.getElementById("demo-clock");
const songLabel = document.getElementById("demo-song-label");
const trackList = document.getElementById("demo-track-list");

function syncUi() {
  playBtn.textContent = playing ? "Pause" : "Play";
  clockEl.textContent = fmt(timeSec);
  ytTime.textContent = fmt(timeSec);
  ytTitle.textContent = currentSong ? currentSong.title : "Idle";
  if (currentSong?.art) ytBg.src = currentSong.art;
  songLabel.textContent = currentSong ? `${currentSong.title} · ${currentSong.artist}` : "Empty stage";
  for (const b of trackList.querySelectorAll("button")) {
    b.setAttribute("aria-pressed", String(b.dataset.id === currentSong?.id));
  }
}

function pickSong(song, autoPlay = true, atSec = 0) {
  currentSong = song || null;
  timeSec = atSec;
  lastPerf = performance.now();
  playing = Boolean(currentSong && autoPlay);
  stage.setSong(currentSong);
  stage.setPlaying(playing);
  syncUi();
}

for (const tr of DEMO_TRACKS) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "demo-track-btn";
  b.dataset.id = tr.id;
  b.setAttribute("aria-pressed", "false");
  const st = document.createElement("strong");
  st.textContent = tr.title;
  const sp = document.createElement("span");
  sp.textContent = tr.artist;
  b.append(st, sp);
  b.addEventListener("click", () => pickSong(tr, true, 0));
  trackList.appendChild(b);
}

playBtn.addEventListener("click", () => {
  if (!currentSong) return;
  getTime();
  playing = !playing;
  lastPerf = performance.now();
  stage.setPlaying(playing);
  syncUi();
});

document.getElementById("btn-seek-back").addEventListener("click", () => {
  timeSec = Math.max(0, getTime() - 15);
  lastPerf = performance.now();
  syncUi();
});

document.getElementById("btn-seek-fwd").addEventListener("click", () => {
  const dur = (currentSong?.durationMs || 210000) / 1000;
  timeSec = Math.min(dur - 1, getTime() + 15);
  lastPerf = performance.now();
  syncUi();
});

document.getElementById("btn-empty").addEventListener("click", () => {
  pickSong(null, false, 0);
});

setInterval(() => {
  if (playing) {
    getTime();
    clockEl.textContent = fmt(timeSec);
    ytTime.textContent = fmt(timeSec);
  }
}, 250);

// Auto-load track when requested via query param (?song=0..3).
const songParam = params.get("song");
if (songParam !== null && songParam !== "empty") {
  const idx = Number(songParam);
  if (Number.isInteger(idx) && DEMO_TRACKS[idx]) {
    pickSong(DEMO_TRACKS[idx], params.get("play") !== "0", Number(params.get("t")) || 0);
  }
}
syncUi();

// Expose clean controller for Playwright tests and video capture.
window.__stageDemo = {
  stage,
  tracks: DEMO_TRACKS,
  pickSong,
  setTime(sec) {
    timeSec = Math.max(0, Number(sec) || 0);
    lastPerf = performance.now();
    syncUi();
  },
  setPlaying(p) {
    getTime();
    playing = Boolean(p);
    lastPerf = performance.now();
    stage.setPlaying(playing);
    syncUi();
  },
  getTime,
  setMode: (m) => stage.setMode(m),
  setPreset: (p) => stage.setVisualizerPreset(p),
  getMetrics: () => stage.getVisualizerMetrics(),
  getLyricsState: () => stage.getLyricsState(),
};
