// Synced & plain lyrics view for /live/ stages.
// Reads Builder A's GET /api/lyrics?artist=&title=&durationMs= contract:
//   - synced: [{ t (ms), text }] | null
//   - plain: boolean, plainText?: string
//   - source: "lrclib" | string | null
// Editorial presentation (not a karaoke app): active line crisp, neighbours quiet,
// immediate snap after a seek/jump, steady on pause, wrapping long lines, RTL + CJK support.

const MAX_CACHE = 32;
const lyricsCache = new Map();

function normalizeSong(song) {
  if (!song) return null;
  const title = String(song.title || song.name || "").trim();
  const artist = Array.isArray(song.artists)
    ? song.artists.filter((a) => typeof a === "string" && a.trim()).join(", ")
    : String(song.artist || song.artists || "").trim();
  const durationMs = Math.max(0, Math.round(Number(song.durationMs ?? song.duration_ms ?? 0) || 0));
  if (!title) return null;
  return { title, artist, durationMs };
}

function cacheKey(meta) {
  return `${meta.artist.toLowerCase()}|${meta.title.toLowerCase()}|${Math.round(meta.durationMs / 1000)}`;
}

function rememberCache(key, value) {
  if (lyricsCache.has(key)) lyricsCache.delete(key);
  lyricsCache.set(key, value);
  if (lyricsCache.size > MAX_CACHE) {
    const oldest = lyricsCache.keys().next().value;
    if (oldest !== undefined) lyricsCache.delete(oldest);
  }
}

export function clearLyricsCache() {
  lyricsCache.clear();
}

export function formatSourceLabel(source) {
  if (!source) return "";
  const s = String(source).trim();
  if (!s) return "";
  if (s.toLowerCase() === "lrclib") return "LRCLIB";
  return s;
}

// Normalizes synced lines into sorted [{ tMs, text }].
// Contract Section 3 specifies `t` in milliseconds (e.g. 12450 for 12.45 s).
export function normalizeSyncedLines(raw) {
  if (!Array.isArray(raw) || raw.length === 0) return [];
  const out = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const t = Number(item.t);
    const text = typeof item.text === "string" ? item.text.trim() : "";
    if (!Number.isFinite(t) || t < 0) continue;
    out.push({ tMs: Math.round(t), text });
  }
  out.sort((a, b) => a.tMs - b.tMs);
  return out;
}

// Binary search for the active line index at `timeMs` (-1 before first line).
export function findActiveLineIndex(lines, timeMs) {
  if (!Array.isArray(lines) || lines.length === 0) return -1;
  const t = Number.isFinite(timeMs) ? timeMs : 0;
  if (t < lines[0].tMs) return -1;
  let lo = 0;
  let hi = lines.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (lines[mid].tMs <= t) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined && text !== null) n.textContent = String(text);
  return n;
}

export function mountLyrics(container, options = {}) {
  const root = el("div", "lyr-root");
  const scroller = el("div", "lyr-scroll");
  scroller.setAttribute("tabindex", "0");
  scroller.setAttribute("aria-label", "Lyrics");
  const listEl = el("div", "lyr-list");
  const statusEl = el("div", "lyr-empty");
  statusEl.hidden = true;
  const footEl = el("div", "lyr-foot");
  const sourceEl = el("span", "lyr-source");
  const recenterBtn = el("button", "lyr-recenter", "Back to current line");
  recenterBtn.type = "button";
  recenterBtn.hidden = true;
  footEl.append(sourceEl, recenterBtn);

  scroller.append(listEl, statusEl);
  root.append(scroller, footEl);
  container.appendChild(root);

  const getTime = typeof options.getTime === "function" ? options.getTime : () => 0;
  const apiBase = typeof options.apiBase === "string" ? options.apiBase.replace(/\/+$/, "") : "";
  const customFetch = typeof options.fetchLyrics === "function" ? options.fetchLyrics : null;
  const reducedQuery = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : { matches: false };
  let forcedReduced = typeof options.reducedMotion === "boolean" ? options.reducedMotion : null;
  const isReduced = () => (forcedReduced !== null ? forcedReduced : Boolean(reducedQuery.matches));

  let song = options.getSong ? options.getSong() : options.song || null;
  let playing = typeof options.isPlaying === "function" ? Boolean(options.isPlaying()) : Boolean(options.playing);
  let active = options.active !== false;
  let disposed = false;

  let lines = []; // [{ tMs, text }]
  let lineEls = [];
  let mode = "empty"; // "loading" | "synced" | "plain" | "none" | "empty"
  // the host says what it holds, so the stage can fold the rail away when a song has no words
  const setState = (m) => {
    mode = m;
    container.dataset.state = m;
  };
  container.dataset.state = mode;
  let activeIdx = -2;
  let lastTimeSec = -1;
  let userPausedAutoUntil = 0;
  let programmaticScrollUntil = 0;
  let rafId = 0;
  let abortCtrl = null;
  let reqSeq = 0;

  function setSource(src) {
    const label = formatSourceLabel(src);
    sourceEl.textContent = label ? `Lyrics from ${label}` : "";
    footEl.hidden = !label && recenterBtn.hidden;
  }

  function showStatus(title, sub = "", { loading = false } = {}) {
    listEl.textContent = "";
    lineEls = [];
    lines = [];
    activeIdx = -2;
    statusEl.textContent = "";
    statusEl.className = loading ? "lyr-empty is-loading" : "lyr-empty";
    if (loading) {
      const bars = el("div", "lyr-skel");
      bars.setAttribute("aria-hidden", "true");
      bars.append(el("span"), el("span"), el("span"));
      statusEl.appendChild(bars);
    }
    statusEl.appendChild(el("p", "lyr-empty-title", title));
    if (sub) statusEl.appendChild(el("p", "lyr-empty-sub", sub));
    statusEl.hidden = false;
    recenterBtn.hidden = true;
  }

  function renderSynced(syncedLines, source) {
    setState("synced");
    lines = syncedLines;
    lineEls = [];
    activeIdx = -2;
    statusEl.hidden = true;
    listEl.textContent = "";
    listEl.className = "lyr-list is-synced";

    const frag = document.createDocumentFragment();
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      const p = el("p", line.text ? "lyr-line is-future" : "lyr-line lyr-break is-future", line.text || "· · ·");
      p.setAttribute("dir", "auto");
      p.dataset.index = String(i);
      frag.appendChild(p);
      lineEls.push(p);
    }
    listEl.appendChild(frag);
    setSource(source || "lrclib");
    syncPosition({ instant: true });
  }

  function renderPlain(plainText, source) {
    setState("plain");
    lines = [];
    lineEls = [];
    activeIdx = -2;
    statusEl.hidden = true;
    listEl.textContent = "";
    listEl.className = "lyr-list is-plain";
    recenterBtn.hidden = true;

    const note = el("p", "lyr-plain-note", "Unsynced lyrics");
    listEl.appendChild(note);

    const rawLines = String(plainText || "").replace(/\r\n/g, "\n").split("\n");
    const frag = document.createDocumentFragment();
    for (const raw of rawLines) {
      const trimmed = raw.trim();
      const p = el("p", trimmed ? "lyr-line is-plain-line" : "lyr-line lyr-break is-plain-line", trimmed || "");
      p.setAttribute("dir", "auto");
      frag.appendChild(p);
    }
    listEl.appendChild(frag);
    scroller.scrollTop = 0;
    setSource(source || "lrclib");
  }

  function applyPayload(payload, meta) {
    if (!payload || typeof payload !== "object") {
      setState("none");
      showStatus("No synced lyrics for this one", meta ? `${meta.title}${meta.artist ? ` · ${meta.artist}` : ""}` : "");
      setSource(null);
      return;
    }
    const synced = normalizeSyncedLines(payload.synced);
    if (synced.length > 0) {
      renderSynced(synced, payload.source);
      return;
    }
    if (payload.plain && typeof payload.plainText === "string" && payload.plainText.trim()) {
      renderPlain(payload.plainText, payload.source);
      return;
    }
    setState("none");
    showStatus("No synced lyrics for this one", meta ? `${meta.title}${meta.artist ? ` · ${meta.artist}` : ""}` : "");
    setSource(payload.source || null);
  }

  function scrollLineIntoView(idx, { instant = false } = {}) {
    if (idx < 0 || idx >= lineEls.length) return;
    const node = lineEls[idx];
    const h = scroller.clientHeight;
    // On short phone panels (<145px, e.g. 320x568), put the sung line flush at the top so the previous line never slices in.
    const target = h > 0 && h < 145
      ? Math.max(0, node.offsetTop - 2)
      : Math.max(0, node.offsetTop - h * 0.34 + node.offsetHeight * 0.5);
    programmaticScrollUntil = performance.now() + 800;
    const behavior = instant || isReduced() ? "auto" : "smooth";
    if (typeof scroller.scrollTo === "function") {
      scroller.scrollTo({ top: target, behavior });
    } else {
      scroller.scrollTop = target;
    }
  }

  function applyActiveClasses(idx) {
    for (let i = 0; i < lineEls.length; i++) {
      const elNode = lineEls[i];
      const d = Math.abs(i - idx);
      const isAct = i === idx;
      const isNear = !isAct && d === 1;
      const isPast = idx >= 0 && i < idx;
      elNode.classList.toggle("is-active", isAct);
      elNode.classList.toggle("is-near", isNear);
      elNode.classList.toggle("is-past", isPast && !isNear);
      elNode.classList.toggle("is-future", !isAct && !isNear && !isPast);
      if (isAct) elNode.setAttribute("aria-current", "true");
      else elNode.removeAttribute("aria-current");
    }
  }

  function syncPosition({ instant = false } = {}) {
    if (disposed || mode !== "synced" || lineEls.length === 0) return;
    const timeSec = Math.max(0, Number(getTime()) || 0);
    const jumped = lastTimeSec >= 0 && Math.abs(timeSec - lastTimeSec) > 1.5;
    lastTimeSec = timeSec;

    const nextIdx = findActiveLineIndex(lines, timeSec * 1000);
    const changed = nextIdx !== activeIdx;
    if (!changed && !instant && !jumped) return;

    activeIdx = nextIdx;
    applyActiveClasses(nextIdx);

    const now = performance.now();
    if (jumped || instant) {
      userPausedAutoUntil = 0;
      recenterBtn.hidden = true;
      footEl.hidden = !sourceEl.textContent;
      if (nextIdx >= 0) scrollLineIntoView(nextIdx, { instant: true });
      else scroller.scrollTop = 0;
    } else if (now >= userPausedAutoUntil && nextIdx >= 0) {
      recenterBtn.hidden = true;
      footEl.hidden = !sourceEl.textContent;
      scrollLineIntoView(nextIdx, { instant: false });
    }
  }

  function stopLoop() {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
  }

  function loop() {
    rafId = 0;
    if (disposed || !active || (typeof document !== "undefined" && document.hidden)) return;
    syncPosition();
    const curPlaying = typeof options.isPlaying === "function" ? Boolean(options.isPlaying()) : playing;
    if (curPlaying && mode === "synced") {
      rafId = requestAnimationFrame(loop);
    }
  }

  function kick() {
    if (disposed || !active) {
      stopLoop();
      return;
    }
    syncPosition();
    const curPlaying = typeof options.isPlaying === "function" ? Boolean(options.isPlaying()) : playing;
    if (curPlaying && mode === "synced" && !rafId && !(typeof document !== "undefined" && document.hidden)) {
      rafId = requestAnimationFrame(loop);
    }
  }

  async function loadForSong(nextSong) {
    if (abortCtrl) {
      abortCtrl.abort();
      abortCtrl = null;
    }
    const seq = ++reqSeq;
    lastTimeSec = -1;
    userPausedAutoUntil = 0;
    recenterBtn.hidden = true;

    if (!nextSong) {
      setState("empty");
      showStatus("Pick a song to see lyrics");
      setSource(null);
      return;
    }

    // Allow callers/demos to attach pre-resolved lyrics directly on the song object.
    if (nextSong.lyrics && typeof nextSong.lyrics === "object") {
      applyPayload(nextSong.lyrics, normalizeSong(nextSong));
      kick();
      return;
    }

    const meta = normalizeSong(nextSong);
    if (!meta) {
      setState("none");
      showStatus("No synced lyrics for this one");
      setSource(null);
      return;
    }

    const key = cacheKey(meta);
    if (lyricsCache.has(key)) {
      applyPayload(lyricsCache.get(key), meta);
      kick();
      return;
    }

    setState("loading");
    showStatus("Looking up lyrics…", `${meta.title}${meta.artist ? ` · ${meta.artist}` : ""}`, { loading: true });
    setSource(null);

    const ctrl = new AbortController();
    abortCtrl = ctrl;

    try {
      let data;
      if (customFetch) {
        data = await customFetch(meta, { signal: ctrl.signal });
      } else {
        const q = new URLSearchParams({
          artist: meta.artist,
          title: meta.title,
          durationMs: String(meta.durationMs),
        });
        const res = await fetch(`${apiBase}/api/lyrics?${q.toString()}`, {
          signal: ctrl.signal,
          headers: { Accept: "application/json" },
        });
        if (!res.ok) throw new Error(`lyrics_http_${res.status}`);
        data = await res.json();
      }
      if (disposed || seq !== reqSeq) return;
      rememberCache(key, data);
      applyPayload(data, meta);
      kick();
    } catch (err) {
      if (disposed || seq !== reqSeq || err?.name === "AbortError") return;
      setState("none");
      showStatus("No synced lyrics for this one", `${meta.title}${meta.artist ? ` · ${meta.artist}` : ""}`);
      setSource(null);
    }
  }

  const onUserScroll = () => {
    if (mode !== "synced") return;
    if (performance.now() < programmaticScrollUntil) return;
    const activeEl = (activeIdx >= 0 && lineEls[activeIdx]) || scroller.querySelector(".lyr-line.is-active");
    if (activeEl) {
      const sr = scroller.getBoundingClientRect();
      const nr = activeEl.getBoundingClientRect();
      const inView = nr.top >= sr.top - 2 && nr.bottom <= sr.bottom + 2;
      if (!inView) userPausedAutoUntil = performance.now() + 4000;
      recenterBtn.hidden = inView;
      footEl.hidden = inView ? !sourceEl.textContent : false;
    }
  };
  scroller.addEventListener("scroll", onUserScroll, { passive: true });
  recenterBtn.addEventListener("click", () => {
    userPausedAutoUntil = 0;
    recenterBtn.hidden = true;
    footEl.hidden = !sourceEl.textContent;
    if (activeIdx >= 0) scrollLineIntoView(activeIdx, { instant: false });
  });

  let ro = null;
  if (typeof ResizeObserver === "function") {
    ro = new ResizeObserver(() => {
      if (!disposed && active && mode === "synced" && activeIdx >= 0 && performance.now() >= userPausedAutoUntil) {
        scrollLineIntoView(activeIdx, { instant: true });
      }
    });
    ro.observe(scroller);
  }

  const onVis = () => {
    if (document.hidden) stopLoop();
    else kick();
  };
  if (typeof document !== "undefined") document.addEventListener("visibilitychange", onVis);

  if (song) loadForSong(song);
  else showStatus("Pick a song to see lyrics");

  return {
    setSong(nextSong) {
      song = nextSong || null;
      loadForSong(song);
    },
    setLyrics(payload) {
      if (abortCtrl) {
        abortCtrl.abort();
        abortCtrl = null;
      }
      reqSeq++;
      applyPayload(payload, normalizeSong(song));
      kick();
    },
    setPlaying(nextPlaying) {
      playing = Boolean(nextPlaying);
      if (playing) kick();
      else {
        stopLoop();
        syncPosition();
      }
    },
    setActive(isActive) {
      active = Boolean(isActive);
      if (active) {
        syncPosition({ instant: true });
        kick();
      } else {
        stopLoop();
      }
    },
    setReducedMotion(val) {
      forcedReduced = typeof val === "boolean" ? val : null;
    },
    sync: syncPosition,
    getState() {
      return {
        mode,
        lineCount: lines.length,
        activeIndex: activeIdx,
        source: sourceEl.textContent,
      };
    },
    dispose() {
      disposed = true;
      stopLoop();
      if (ro) {
        ro.disconnect();
        ro = null;
      }
      if (abortCtrl) {
        abortCtrl.abort();
        abortCtrl = null;
      }
      scroller.removeEventListener("scroll", onUserScroll);
      if (typeof document !== "undefined") document.removeEventListener("visibilitychange", onVis);
      root.remove();
    },
  };
}
