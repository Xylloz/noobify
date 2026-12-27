// Shared synced playback engine: YouTube IFrame Player API + synced timeline clock.
// - Loads YouTube IFrame API dynamically only when a track with yt_id plays in staging.
// - Keeps the video iframe 100% fitted to its stage across initial layout, resizes, and rotation.
// - Shows a calm cover-art/theme placeholder whenever the video cannot load.
// - Detects blocked autoplay and shows a single "Tap for sound" button until unlocked.
// - Runs periodic drift checks and resyncs when drift exceeds DRIFT_RESYNC_THRESHOLD_SEC.
// - Exposes honest getPlaybackState() for diagnostics and Playwright proof tests.

import { resolveStagingConfig } from "./config.js";
import { getClockOffsetMs, reportEmbedRefusal } from "./relay.js";
import { icon } from "./icons.js";
import { cancelSettle } from "./settle.js";
import { el, clear, formatTime, formatArtists, safeArtUrl, safeYtThumbUrl, safeSoundCloudUrl } from "./safe.js";
import { createWaterfall } from "./waterfall.js";
import { targetPositionSec, computeDriftSec, needsResync, trackProgressRatio } from "./sync.js";

// Every embed uses the no-cookie host (the page's policy allows only it as a frame).
export const YT_EMBED_HOST = "https://www.youtube-nocookie.com";
const VOLUME_STORAGE_KEY = "noobify-live-volume";

function readSavedVolume() {
  try {
    const raw = sessionStorage.getItem(VOLUME_STORAGE_KEY);
    if (raw === null) return null;
    const n = Number(raw);
    if (!Number.isFinite(n)) return null;
    return Math.max(0, Math.min(100, Math.round(n)));
  } catch {
    return null;
  }
}

function writeSavedVolume(v) {
  try {
    sessionStorage.setItem(VOLUME_STORAGE_KEY, String(v));
  } catch {}
}
// A YouTube video id is these 11 characters and nothing else; the server checks it, and so does the player.
export const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
const YT_API_SRC = ["https:", "", "www.youtube.com", "iframe_api"].join("/");
let ytApiPromise = null;

export function preloadYouTubeApi() {
  loadYouTubeApi().catch(() => {});
}

function loadYouTubeApi(timeoutMs = 8000) {
  if (typeof window === "undefined") return Promise.reject(new Error("no_window"));
  if (window.YT && typeof window.YT.Player === "function") return Promise.resolve(window.YT);
  if (ytApiPromise) return ytApiPromise;
  ytApiPromise = new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error("yt_api_timeout"));
    }, timeoutMs);
    const prev = window.onYouTubeIframeAPIReady;
    window.onYouTubeIframeAPIReady = () => {
      clearTimeout(timer);
      if (typeof prev === "function") prev();
      resolve(window.YT);
    };
    const script = document.createElement("script");
    script.src = YT_API_SRC;
    script.async = true;
    script.onerror = () => {
      clearTimeout(timer);
      reject(new Error("yt_api_load_error"));
    };
    document.head.appendChild(script);
  });
  return ytApiPromise;
}

// Best-effort read of a YouTube video's length, title and channel when the player API is
// reachable: { seconds, title, author } with seconds in [10, 600], or null quickly when it is not.
export async function probeYouTubeInfo(ytId, timeoutMs = 3500) {
  if (typeof ytId !== "string" || !YT_ID_RE.test(ytId) || typeof document === "undefined") return null;
  if (!window.YT || typeof window.YT.Player !== "function") {
    try {
      await loadYouTubeApi(2000);
    } catch {
      return null;
    }
  }
  return new Promise((resolve) => {
    const host = document.createElement("div");
    host.className = "sr";
    const mount = document.createElement("div");
    host.appendChild(mount);
    document.body.appendChild(host);
    let settled = false;
    let probe = null;
    const finish = (val) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      try {
        probe?.destroy();
      } catch {}
      host.remove();
      resolve(val);
    };
    const timer = setTimeout(() => finish(null), timeoutMs);
    try {
      probe = new window.YT.Player(mount, {
        width: "200",
        height: "200",
        videoId: ytId,
        host: YT_EMBED_HOST,
        playerVars: { autoplay: 0, controls: 0, rel: 0, cc_load_policy: 0, iv_load_policy: 3, origin: location.origin },
        events: {
          onReady: () => {
            try {
              const seconds = Math.round(Number(probe.getDuration()) || 0);
              const data = probe.getVideoData?.() || {};
              finish(seconds >= 10 && seconds <= 600 ? { seconds, title: String(data.title || "").slice(0, 120), author: String(data.author || "").slice(0, 120) } : null);
            } catch {
              finish(null);
            }
          },
          onError: () => finish(null),
        },
      });
    } catch {
      finish(null);
    }
  });
}

export class SyncPlayer {
  constructor(mountEl, { onEmbedFailed, onFallbackActions, onStateChange, previewMode, getClockOffset, radio } = {}) {
    this.mountEl = mountEl;
    this.radio = radio === true; // a House Radio player: nothing it plays is reported
    this.onEmbedFailed = onEmbedFailed || (() => {});
    this.onFallbackActions = typeof onFallbackActions === "function" ? onFallbackActions : null;
    this.onStateChange = onStateChange || (() => {});
    this.previewMode = typeof previewMode === "boolean" ? previewMode : resolveStagingConfig().staging;
    this._getClockOffset = typeof getClockOffset === "function" ? getClockOffset : getClockOffsetMs;

    this.destroyed = false;
    this.now = null;
    this.endedState = null;
    const savedVol = readSavedVolume();
    this.volume = savedVol !== null ? savedVol : 80;
    this.userUnlockedSound = false;
    this.autoplayBlocked = false;
    this.ytPlayer = null;
    this.ytReady = false;
    this.ytState = -1;
    this.ytError = null;
    this.ytUnavailable = false;
    this.currentYtId = null;
    this.loadedYtId = null;
    this.currentTrackKey = "";
    this.reportedEmbedKeys = new Set();
    this._wf = createWaterfall();
    this.lastDriftSec = 0;
    this.lastResyncAt = 0;
    this._ro = null;

    this._buildDom();
    this._bindResize();
    this._bindVisibility();
    this._tickTimer = setInterval(() => this._tick(), 500);
    this._syncTimer = setInterval(() => this._checkDrift(), 2000);
    this._autoplayTimer = null;
  }

  _clockOffset() {
    try {
      const n = Number(this._getClockOffset());
      return Number.isFinite(n) ? n : 0;
    } catch {
      return 0;
    }
  }

  _buildDom() {
    // mountEl is either one element (everything stacked in it) or { stage, meta, progress, controls, status, tap }
    const m = this.mountEl instanceof Element ? null : this.mountEl;
    if (!m) clear(this.mountEl);
    this.frameHost = el("div", { className: "player-frame-host" });
    this.fallbackEl = el("div", { className: "player-fallback", hidden: true });
    this.emptyEl = el("div", { className: "player-empty" });
    this._fillEmpty();
    this.tapPill = el(
      "button",
      {
        type: "button",
        className: "tap-sound-pill",
        hidden: true,
        "aria-label": "Tap for sound",
        onClick: () => this.unlockSound(),
      },
      icon("volOff"),
      el("span", { text: "Tap for sound" }),
    );
    this.stageEl = el("div", { className: "player-stage" }, this.frameHost, this.fallbackEl, this.emptyEl);

    this.trackEl = el("p", { className: "now-track", text: "Waiting for music" });
    this.artistEl = el("p", { className: "now-artist", text: "" });
    this.auxEl = el("p", { className: "aux-banner", hidden: true });
    this.nowMetaEl = el("div", { className: "now-meta" }, this.trackEl, this.artistEl, this.auxEl);

    this.progressFill = el("div", { className: "progress-fill" });
    this.progressBar = el(
      "div",
      {
        className: "progress-bar",
        role: "progressbar",
        "aria-label": "Track progress",
        "aria-valuemin": "0",
        "aria-valuemax": "100",
        "aria-valuenow": "0",
      },
      this.progressFill,
    );
    this.posTimeEl = el("span", { className: "t-num", text: "0:00" });
    // the sync state is for screen readers; the bar shows only the times: 0:15 [===o---] 3:11
    this.syncReadoutEl = el("span", { className: "sr", text: "Ready" });
    this.durTimeEl = el("span", { className: "t-num", text: "0:00" });
    this.progressWrap = el("div", { className: "progress-wrap" }, this.posTimeEl, this.progressBar, this.durTimeEl, this.syncReadoutEl);

    this.volInput = el("input", {
      type: "range",
      min: "0",
      max: "100",
      value: String(this.volume),
      "aria-label": "Volume",
      onInput: () => {
        const next = Number(this.volInput.value);
        this.setVolume(next);
        if (next > 0 && !this.userUnlockedSound) this.unlockSound();
      },
    });
    this.volValEl = el("span", { text: `${this.volume}%` });
    this._preMute = this.volume || 80;
    this.muteBtn = el("button", { type: "button", className: "ibtn sm mute-btn", "aria-label": this.volume === 0 ? "Unmute" : "Mute", "aria-pressed": String(this.volume === 0), onClick: () => this.toggleMute() }, icon("vol"));
    this.resyncBtn = el("button", {
      type: "button",
      className: "qbtn sm",
      hidden: true,
      text: "Resync",
      onClick: () => this.resyncNow(),
    });
    this.statusEl = el("p", { className: "host-note", role: "status", "aria-live": "polite", hidden: true, text: "" });
    this.controlsEl = el(
      "div",
      { className: "player-controls" },
      el("label", { className: "volume-wrap" }, el("span", { text: "Volume" }), this.volInput, this.volValEl),
      this.muteBtn,
      this.resyncBtn,
    );

    if (m) {
      // the sound pill sits in the row under the video (YouTube allows nothing over its player)
      const put = (slot, node) => (m[slot] || m.aux || m.stage.parentNode).appendChild(node);
      m.stage.appendChild(this.stageEl);
      put("tap", this.tapPill);
      put("meta", this.nowMetaEl);
      put("progress", this.progressWrap);
      put("controls", this.controlsEl);
      put("status", this.statusEl);
    } else {
      this.mountEl.append(this.stageEl, this.tapPill, this.nowMetaEl, this.progressWrap, this.controlsEl, this.statusEl);
    }
  }

  // With no song stage.js hides the player's place and draws the empty stage; this line is only for a page that has no stage.
  _fillEmpty() {
    clear(this.emptyEl);
    this.emptyEl.appendChild(el("p", { text: "Nothing playing yet." }));
  }

  _bindResize() {
    this._onWindowResize = () => this._syncFrameSize();
    window.addEventListener("resize", this._onWindowResize, { passive: true });
    window.addEventListener("orientationchange", this._onWindowResize, { passive: true });
    if (typeof ResizeObserver === "function") {
      this._ro = new ResizeObserver(() => this._syncFrameSize());
      this._ro.observe(this.stageEl);
    }
  }

  _bindVisibility() {
    if (typeof document === "undefined") return;
    this._onVisibilityChange = () => {
      if (this.destroyed || document.visibilityState !== "visible") return;
      this._catchUpOnVisible();
    };
    document.addEventListener("visibilitychange", this._onVisibilityChange);
  }

  _catchUpOnVisible() {
    if (this.destroyed) return;
    this._syncFrameSize();
    if (!this.now?.track) return;
    if (this.now.playing && this.ytPlayer && this.ytReady && !this.ytError) {
      const target = targetPositionSec(this.now, Date.now(), this._clockOffset());
      let actual = target;
      let st = -1;
      try {
        st = this.ytPlayer.getPlayerState();
        actual = this.ytPlayer.getCurrentTime();
      } catch {}
      if (st !== 1 || needsResync(actual, this.now, Date.now(), this._clockOffset())) {
        try {
          this.ytPlayer.seekTo(target, true);
          this.ytPlayer.playVideo();
          this.lastResyncAt = Date.now();
          this._setStatus("Caught back up with the room.", 4000);
        } catch {}
      }
    }
    this._tick();
  }

  _syncFrameSize() {
    if (this.destroyed || !this.stageEl) return;
    const rect = this.stageEl.getBoundingClientRect();
    const w = Math.round(rect.width);
    const h = Math.round(rect.height);
    if (w <= 0 || h <= 0) return;
    const iframe = this.frameHost?.querySelector("iframe");
    if (iframe) {
      iframe.setAttribute("width", String(w));
      iframe.setAttribute("height", String(h));
      iframe.style.width = "100%";
      iframe.style.height = "100%";
    }
    if (this.ytPlayer && this.ytReady && typeof this.ytPlayer.setSize === "function") {
      try {
        this.ytPlayer.setSize(w, h);
      } catch {}
    }
  }

  // A short notice: it goes away by itself after a few seconds when `ms` is given.
  _setStatus(text, ms = 0) {
    clearTimeout(this._statusTimer);
    this.statusEl.textContent = text || "";
    this.statusEl.hidden = !text;
    if (text && ms) this._statusTimer = setTimeout(() => this._setStatus(""), ms);
  }

  _canOfferSound() {
    return Boolean(
      this.now?.playing &&
      this.ytPlayer &&
      this.ytReady &&
      !this.ytError &&
      !this.ytUnavailable &&
      !this.frameHost.classList.contains("is-loading") &&
      this.fallbackEl.hidden &&
      this.emptyEl.hidden &&
      !this.userUnlockedSound,
    );
  }

  _updateTapPill() {
    this.tapPill.hidden = !(this.autoplayBlocked && this._canOfferSound());
  }

  _showCoverCard(track, noteText, { keepFrameAlive = false, actions = null } = {}) {
    this.emptyEl.hidden = true;
    this.autoplayBlocked = false;
    this.tapPill.hidden = true;
    if (keepFrameAlive) {
      this.frameHost.hidden = false;
      this.frameHost.classList.add("is-loading");
    } else {
      this.frameHost.classList.remove("is-loading");
      this.frameHost.hidden = true;
    }
    clear(this.fallbackEl);

    const artUrl = safeArtUrl(track?.art) || safeYtThumbUrl(track?.yt_id);
    if (artUrl) {
      const img = el("img", {
        className: "player-fallback-art",
        src: artUrl,
        alt: track?.name ? `Cover for ${track.name}` : "Track cover",
        loading: "eager",
        decoding: "async",
        referrerpolicy: "no-referrer",
      });
      img.addEventListener("error", () => {
        img.remove();
      });
      this.fallbackEl.appendChild(img);
    }

    const copy = el(
      "div",
      { className: "player-fallback-copy" },
      el("p", { className: "player-fallback-title", text: track?.name || "Now playing" }),
      formatArtists(track?.artists)
        ? el("p", { className: "player-fallback-artist", text: formatArtists(track.artists) })
        : null,
      el("p", { className: "player-fallback-note", text: noteText }),
      Array.isArray(actions) && actions.length ? el("div", { className: "player-fallback-actions" }, ...actions) : null,
    );
    this.fallbackEl.appendChild(copy);
    this.fallbackEl.hidden = false;
  }

  _revealVideoFrame() {
    if (this.ytError || this.ytUnavailable || !this.now?.track?.yt_id) return;
    cancelSettle(); // nothing may lie over the video: a move in flight ends before it shows
    this.frameHost.hidden = false;
    this.frameHost.classList.remove("is-loading");
    this.fallbackEl.hidden = true;
    this._syncFrameSize();
    this._updateTapPill();
  }

  _showFallbackCard(track, noteText, actions = null) {
    this._showCoverCard(track, noteText, { keepFrameAlive: false, actions });
  }

  setAuxLabel(text) {
    if (text) {
      this.auxEl.textContent = text;
      this.auxEl.hidden = false;
    } else {
      this.auxEl.textContent = "";
      this.auxEl.hidden = true;
    }
  }

  toggleMute() {
    if (this.volume > 0) {
      this._preMute = this.volume;
      this.setVolume(0);
    } else {
      this.setVolume(this._preMute || 80);
      if (!this.userUnlockedSound) this.unlockSound();
    }
  }

  setVolume(v) {
    this.volume = Math.max(0, Math.min(100, Math.round(Number(v) || 0)));
    writeSavedVolume(this.volume);
    if (this.muteBtn) {
      this.muteBtn.setAttribute("aria-pressed", String(this.volume === 0));
      this.muteBtn.setAttribute("aria-label", this.volume === 0 ? "Unmute" : "Mute");
    }
    this.volInput.value = String(this.volume);
    this.volValEl.textContent = `${this.volume}%`;
    if (this.ytPlayer && this.ytReady) {
      try {
        this.ytPlayer.setVolume(this.volume);
        if (this.volume === 0) {
          this.ytPlayer.mute();
        } else if (this.userUnlockedSound) {
          this.ytPlayer.unMute();
        }
      } catch {}
    }
    this._emitState();
  }

  unlockSound() {
    if (this.destroyed) return;
    if (this.volume === 0) this.setVolume(this._preMute || 80);
    this.userUnlockedSound = true;
    this.autoplayBlocked = false;
    this.tapPill.hidden = true;
    if (this.ytPlayer && this.ytReady) {
      try {
        this.ytPlayer.unMute();
        this.ytPlayer.setVolume(this.volume);
        if (this.now?.playing) {
          const pos = targetPositionSec(this.now, Date.now(), this._clockOffset());
          this.ytPlayer.seekTo(pos, true);
          this.ytPlayer.playVideo();
        }
      } catch {}
    }
    this._emitState();
  }

  resyncNow() {
    if (this.destroyed || !this.now?.track) return;
    const pos = targetPositionSec(this.now, Date.now(), this._clockOffset());
    this.lastResyncAt = Date.now();
    if (this.ytPlayer && this.ytReady) {
      try {
        this.ytPlayer.seekTo(pos, true);
        if (this.now.playing) this.ytPlayer.playVideo();
        else this.ytPlayer.pauseVideo();
      } catch {}
    }
    this._setStatus(`Back in time at ${formatTime(pos)}.`);
    this._tick();
  }

  // Shows a clear between-songs state (e.g., when a duet track finishes and the aux is open).
  setEnded({ title = "", artist = "", track = null, turnText = "Aux is open — pick the next song", onAddSong } = {}) {
    this.now = null;
    this.endedState = { title, artist, turnText };
    this.currentTrackKey = "";
    this.frameHost.hidden = true;
    this.fallbackEl.hidden = true;
    this.tapPill.hidden = true;
    this._setStatus("");

    if (this.ytPlayer && this.ytReady) {
      try {
        this.ytPlayer.pauseVideo();
      } catch {}
    }

    clear(this.emptyEl);
    // the last song's picture stays in the video's place, dimmed, with its title over it
    const artUrl = safeArtUrl(track?.art) || (track?.yt_id ? safeYtThumbUrl(track.yt_id) : null);
    if (artUrl) {
      const img = el("img", { className: "ended-art", src: artUrl, alt: "", referrerpolicy: "no-referrer", decoding: "async" });
      img.addEventListener("error", () => img.remove());
      this.emptyEl.appendChild(img);
    }
    const words = el("div", { className: "ended-words" }, el("p", { className: "player-ended-kicker", text: "Song finished" }));
    if (title) words.appendChild(el("p", { className: "ended-title", text: title }));
    if (artist) words.appendChild(el("p", { className: "player-ended-prev", text: artist }));
    if (turnText) words.appendChild(el("p", { className: "player-ended-turn", text: turnText }));
    if (onAddSong) words.appendChild(el("button", { type: "button", className: "btn", text: "Add a song", onClick: () => onAddSong() }));
    this.emptyEl.appendChild(words);
    this.emptyEl.hidden = false;

    this.trackEl.textContent = title || "Song finished";
    this.artistEl.textContent = artist || "";
    this.syncReadoutEl.textContent = "Finished";
    this.posTimeEl.textContent = "";
    this.durTimeEl.textContent = "";
    this.resyncBtn.hidden = true;
    this.progressFill.style.width = "100%";
    this.progressBar.setAttribute("aria-valuenow", "100");
    this._emitState();
  }

  setNow(nowState) {
    this.endedState = null;
    this.now = nowState && nowState.track ? nowState : null;
    if (!this.now) {
      this.currentTrackKey = "";
      this.trackEl.textContent = "Waiting for music";
      this.artistEl.textContent = "Add a song to get the room going.";
      this.frameHost.hidden = true;
      this.fallbackEl.hidden = true;
      this._fillEmpty();
      this.emptyEl.hidden = false;
      this.tapPill.hidden = true;
      this.syncReadoutEl.textContent = "Ready";
      this.posTimeEl.textContent = "0:00";
      this.durTimeEl.textContent = "0:00";
      this.progressFill.style.width = "0%";
      this.progressBar.setAttribute("aria-valuenow", "0");
      this._setStatus("");
      if (this.ytPlayer && this.ytReady) {
        try {
          this.ytPlayer.pauseVideo();
        } catch {}
      }
      this._emitState();
      return;
    }

    const tr = this.now.track;
    this.trackEl.textContent = tr.name || "Untitled";
    this.artistEl.textContent = formatArtists(tr.artists) || "Unknown artist";
    const key = `${tr.yt_id || tr.sc_url || tr.uri || tr.name}:${this.now.start || 0}`;
    const changed = key !== this.currentTrackKey;
    this.currentTrackKey = key;
    this._wf.begin(key, tr);

    if (tr.yt_id && !changed && this.ytError) {
      // every video of this song already failed: a later update of the same song changes nothing
      this._emitState();
      return;
    }
    if (tr.yt_id) {
      this._setStatus("");
      if (!this.ytReady || changed) {
        this._showCoverCard(tr, "Loading…", { keepFrameAlive: true });
      }
      this._playYouTube(tr, changed);
    } else if (tr.sc_url) {
      const safeSc = safeSoundCloudUrl(tr.sc_url);
      this.frameHost.hidden = true;
      this.fallbackEl.hidden = true;
      clear(this.emptyEl);
      this.emptyEl.appendChild(el("p", { text: "SoundCloud songs play in Noobify Desktop." }));
      if (safeSc) {
        this.emptyEl.appendChild(
          el("a", {
            className: "link",
            href: safeSc,
            target: "_blank",
            rel: "noopener noreferrer",
            text: "Open on SoundCloud",
          }),
        );
      }
      this.emptyEl.hidden = false;
      this.tapPill.hidden = true;
    } else {
      this.frameHost.hidden = true;
      this._showFallbackCard(tr, "This song can't play in the browser. You stay in time with the room.");
      this.tapPill.hidden = true;
    }
    this._tick();
  }

  async _playYouTube(track, trackChanged) {
    if (this.destroyed) return;
    const ytId = track.yt_id;
    if (!trackChanged && this.ytError) return;
    this.ytError = null;
    const targetSec = targetPositionSec(this.now, Date.now(), this._clockOffset());
    let YT;
    try {
      YT = await loadYouTubeApi();
    } catch {
      if (this.destroyed) return;
      this.ytUnavailable = true;
      this._showFallbackCard(this.now?.track || track, "This song can't play here. You stay in time with the room.");
      this._emitState();
      return;
    }

    if (this.destroyed) return;
    const latestTrack = this.now?.track;
    if (!latestTrack?.yt_id) return;
    const activeYtId = this._wf.current(this.currentTrackKey) || latestTrack.yt_id;
    if (!YT_ID_RE.test(String(activeYtId))) {
      this._showFallbackCard(latestTrack, "This song can't play here. You stay in time with the room.");
      this._emitState();
      return;
    }
    const activeTargetSec = targetPositionSec(this.now, Date.now(), this._clockOffset());

    if (!this.ytPlayer) {
      clear(this.frameHost);
      const targetDiv = el("div");
      this.frameHost.appendChild(targetDiv);
      this.currentYtId = activeYtId;
      this.loadedYtId = activeYtId;
      this.ytReady = false;
      const rect = this.stageEl.getBoundingClientRect();
      this.ytPlayer = new YT.Player(targetDiv, {
        width: rect.width > 0 ? String(Math.round(rect.width)) : "100%",
        height: rect.height > 0 ? String(Math.round(rect.height)) : "100%",
        videoId: activeYtId,
        host: YT_EMBED_HOST,
        playerVars: {
          autoplay: this.now?.playing ? 1 : 0,
          controls: 0,
          rel: 0,
          cc_load_policy: 0,
          iv_load_policy: 3,
          modestbranding: 1,
          playsinline: 1,
          start: Math.floor(activeTargetSec),
          origin: location.origin,
        },
        events: {
          onReady: () => {
            if (this.destroyed) {
              try {
                this.ytPlayer?.destroy();
              } catch {}
              this.ytPlayer = null;
              return;
            }
            this.ytReady = true;
            const curTrack = this.now?.track;
            const curYtId = curTrack?.yt_id ? this._wf.current(this.currentTrackKey) || curTrack.yt_id : null;
            try {
              this.ytPlayer.setVolume(this.volume);
              if (!this.userUnlockedSound || this.volume === 0) {
                this.ytPlayer.mute();
              }
              if (!curYtId) {
                this.ytPlayer.pauseVideo();
                this._emitState();
                return;
              }
              const pos = targetPositionSec(this.now, Date.now(), this._clockOffset());
              if (curYtId !== this.loadedYtId) {
                this.loadedYtId = curYtId;
                this.currentYtId = curYtId;
                if (this.now?.playing) {
                  this.ytPlayer.loadVideoById({ videoId: curYtId, startSeconds: pos });
                  this._armAutoplayCheck();
                } else {
                  this.ytPlayer.cueVideoById({ videoId: curYtId, startSeconds: pos });
                }
              } else if (this.now?.playing) {
                this.ytPlayer.seekTo(pos, true);
                this.ytPlayer.playVideo();
                this._armAutoplayCheck();
              } else {
                this.ytPlayer.pauseVideo();
              }
            } catch {}
            this._revealVideoFrame();
            this._emitState();
          },
          onStateChange: (ev) => {
            if (this.destroyed) {
              try {
                this.ytPlayer?.destroy();
              } catch {}
              this.ytPlayer = null;
              return;
            }
            this.ytState = ev.data;
            if (ev.data === 1) {
              this._revealVideoFrame();
              let isMuted = false;
              try {
                isMuted = this.ytPlayer.isMuted();
              } catch {}
              if (isMuted && !this.userUnlockedSound) {
                this.autoplayBlocked = true;
              } else {
                this.autoplayBlocked = false;
              }
              this._updateTapPill();
            }
            this._emitState();
          },
          onError: (ev) => this._onYtError(ev, track),
        },
      });
      this._syncFrameSize();
      return;
    }

    if (!this.ytReady) return;
    this._revealVideoFrame();
    try {
      if (trackChanged || this.currentYtId !== activeYtId || this.loadedYtId !== activeYtId) {
        this.currentYtId = activeYtId;
        this.loadedYtId = activeYtId;
        if (this.now?.playing) {
          this.ytPlayer.loadVideoById({ videoId: activeYtId, startSeconds: activeTargetSec });
          this._armAutoplayCheck();
        } else {
          this.ytPlayer.cueVideoById({ videoId: activeYtId, startSeconds: activeTargetSec });
        }
      } else if (this.now?.playing) {
        this.ytPlayer.playVideo();
        this._armAutoplayCheck();
      } else {
        this.ytPlayer.pauseVideo();
      }
    } catch {}
  }

  // The player says a video would not play. Another verified video of the same song is loaded at
  // once and without a word; only when every one has failed does the song count as unplayable.
  _onYtError(ev, track) {
    if (this.destroyed) {
      try {
        this.ytPlayer?.destroy();
      } catch {}
      this.ytPlayer = null;
      return;
    }
    const code = Number(ev?.data) || 0;
    let loadedId = null;
    try {
      loadedId = this.ytPlayer?.getVideoData?.()?.video_id || null;
    } catch {}
    const failing = this._wf.current(this.currentTrackKey);
    const verdict = this._wf.onError(this.currentTrackKey, code, loadedId);
    if (verdict.action === "ignore") return;
    // Swapped past or the last one failing, the refusal is told back (once per song). Nothing on
    // House Radio is (a radio player, or a track listing yt_ids), even when this page once resolved
    // the same video.
    if (failing && !this.radio && !Array.isArray((this.now?.track || track)?.yt_ids)) reportEmbedRefusal(failing, code);
    if (verdict.action === "swap") {
      const pos = targetPositionSec(this.now, Date.now(), this._clockOffset());
      this.loadedYtId = verdict.ytId;
      this.currentYtId = verdict.ytId;
      try {
        if (this.now?.playing) {
          this.ytPlayer.loadVideoById({ videoId: verdict.ytId, startSeconds: pos });
          this._armAutoplayCheck();
        } else {
          this.ytPlayer.cueVideoById({ videoId: verdict.ytId, startSeconds: pos });
        }
        return;
      } catch {}
    }
    this.ytError = code;
    this.autoplayBlocked = false;
    this.tapPill.hidden = true;
    const tr = this.now?.track || track;
    const actions = this.onFallbackActions ? this.onFallbackActions(tr, code) : null;
    const isEmbedRefusal = !this.radio && (code === 101 || code === 150);
    const note = isEmbedRefusal
      ? "This video can't play here (YouTube blocked embedding it). You stay in time with the room."
      : "This video can't play here. You stay in time with the room.";
    this._showFallbackCard(tr, note, actions);
    if (this.currentTrackKey && !this.reportedEmbedKeys.has(this.currentTrackKey)) {
      this.reportedEmbedKeys.add(this.currentTrackKey);
      const start = Number(this.now?.start);
      this.onEmbedFailed(code, {
        yt_id: tr?.yt_id || "",
        start: Number.isFinite(start) ? start : null,
      });
    }
    this._emitState();
  }

  // For a player opened by a press that asks for sound ("Listen to Radio"): it starts with its sound on.
  // Where the browser refuses that, it goes on muted with the sound button, like every other player.
  startWithSound() {
    if (this.volume === 0) {
      this.userUnlockedSound = false;
      this._soundTrial = false;
      return;
    }
    this.userUnlockedSound = true;
    this._soundTrial = true;
  }

  _armAutoplayCheck() {
    if (this._autoplayTimer) clearTimeout(this._autoplayTimer);
    this._autoplayTimer = setTimeout(() => {
      if (this._soundTrial && !this.destroyed && this.now?.playing && this.ytPlayer && this.ytReady) {
        this._soundTrial = false;
        try {
          const st = this.ytPlayer.getPlayerState();
          if (st !== 1 && st !== 3) {
            this.userUnlockedSound = false;
            this.autoplayBlocked = true;
            this.ytPlayer.mute();
            this.ytPlayer.playVideo();
            this._updateTapPill();
            this._emitState();
            return;
          }
        } catch {}
      }
      if (this.destroyed || !this.now?.playing || this.userUnlockedSound || this.ytError || !this.ytPlayer || !this.ytReady) return;
      let st = -1;
      let muted = false;
      try {
        st = this.ytPlayer.getPlayerState();
        muted = this.ytPlayer.isMuted();
      } catch {}
      if (st !== 1 || muted) {
        this.autoplayBlocked = true;
        this._updateTapPill();
        this._emitState();
      }
    }, 800);
  }

  _checkDrift() {
    if (this.destroyed || !this.now?.playing || !this.ytPlayer || !this.ytReady || this.ytError) return;
    let st = -1;
    let actual = 0;
    try {
      st = this.ytPlayer.getPlayerState();
      actual = this.ytPlayer.getCurrentTime();
    } catch {
      return;
    }
    if (st !== 1) return;
    const offset = this._clockOffset();
    this.lastDriftSec = computeDriftSec(actual, this.now, Date.now(), offset);
    if (needsResync(actual, this.now, Date.now(), offset)) {
      const target = targetPositionSec(this.now, Date.now(), offset);
      try {
        this.ytPlayer.seekTo(target, true);
        this.lastResyncAt = Date.now();
        this._setStatus("Caught back up with the room.", 4000);
      } catch {}
    }
  }

  _tick() {
    if (this.destroyed || !this.now?.track) return;
    const offset = this._clockOffset();
    const targetSec = targetPositionSec(this.now, Date.now(), offset);
    const durSec = Number(this.now.track.duration_ms) > 0 ? Number(this.now.track.duration_ms) / 1000 : 0;
    let displaySec = targetSec;
    let driftText = this.now.playing ? "In time" : "Paused";
    if (this.ytPlayer && this.ytReady && !this.ytError && this.ytState === 1) {
      try {
        const cur = this.ytPlayer.getCurrentTime();
        if (Number.isFinite(cur) && cur >= 0) {
          displaySec = cur;
          this.lastDriftSec = cur - targetSec;
          driftText = "In time";
        }
      } catch {}
    }
    this.posTimeEl.textContent = formatTime(displaySec);
    this.durTimeEl.textContent = durSec > 0 ? formatTime(durSec) : "--:--";
    // Resync is only offered when this player is really out of time with the room
    const outOfTime = Boolean(this.now.playing) && Math.abs(displaySec - targetSec) > 2;
    if (outOfTime) driftText = "Out of time";
    const isLost = typeof document !== "undefined" && document.body.classList.contains("is-lost");
    this.syncReadoutEl.textContent = isLost ? "Offline" : driftText;
    this.resyncBtn.hidden = isLost || !outOfTime;
    const pct = durSec > 0 ? Math.max(0, Math.min(100, (displaySec / durSec) * 100)) : trackProgressRatio(this.now, Date.now(), offset) * 100;
    this.progressFill.style.width = `${pct.toFixed(1)}%`;
    this.progressBar.setAttribute("aria-valuenow", String(Math.round(pct)));
    this._emitState();
  }

  getPlaybackState() {
    const offset = this._clockOffset();
    const targetSec = targetPositionSec(this.now, Date.now(), offset);
    let actualSec = targetSec;
    let muted = !this.userUnlockedSound || this.volume === 0;
    const ytActive = Boolean(this.ytPlayer && this.ytReady && !this.ytError && (this.ytState === 1 || this.ytState === 2));
    if (ytActive) {
      try {
        const t = this.ytPlayer.getCurrentTime();
        if (Number.isFinite(t)) actualSec = t;
        muted = Boolean(this.ytPlayer.isMuted());
      } catch {}
    }
    return {
      engine: this.ytUnavailable ? "timeline" : this.ytError ? "youtube_error" : this.now?.track?.yt_id ? "youtube" : "none",
      ytReady: this.ytReady,
      ytState: this.ytState,
      ytError: this.ytError,
      playing: Boolean(this.now?.playing),
      positionSec: Math.round(actualSec * 100) / 100,
      targetSec: Math.round(targetSec * 100) / 100,
      driftSec: Math.round((actualSec - targetSec) * 100) / 100,
      muted,
      volume: this.volume,
      autoplayBlocked: this.autoplayBlocked,
    };
  }

  _emitState() {
    if (this.destroyed) return;
    const st = this.getPlaybackState();
    this.onStateChange(st);
    const bpm = Number(this.now?.track?.bpm);
    const beatAtSec = st.playing && typeof performance !== "undefined"
      ? performance.now() / 1000 - st.positionSec
      : undefined;
    window.__noobifyBg?.setPlaying(st.playing, { bpm: Number.isFinite(bpm) ? bpm : undefined, beatAtSec });
    if (this.previewMode && typeof window !== "undefined") {
      window.__noobifyPlayerState = st;
    }
  }

  destroy() {
    this.destroyed = true;
    window.__noobifyBg?.setPlaying(false);
    clearInterval(this._tickTimer);
    clearInterval(this._syncTimer);
    if (this._autoplayTimer) clearTimeout(this._autoplayTimer);
    if (this._ro) {
      this._ro.disconnect();
      this._ro = null;
    }
    if (this._onWindowResize) {
      window.removeEventListener("resize", this._onWindowResize);
      window.removeEventListener("orientationchange", this._onWindowResize);
    }
    if (this._onVisibilityChange && typeof document !== "undefined") {
      document.removeEventListener("visibilitychange", this._onVisibilityChange);
      this._onVisibilityChange = null;
    }
    if (this.ytPlayer) {
      try {
        this.ytPlayer.destroy();
      } catch {}
      this.ytPlayer = null;
    }
  }
}
