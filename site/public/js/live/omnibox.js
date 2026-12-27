// One search box for songs, the same product as the desktop app's: a pill with a glass, a clear
// button, rows with the cover, the title, the artist and the length. Type and the relay's bundled
// catalogue (GET /api/catalog, kept by the browser for a day) shows at once; the server's come after them and are added below, never between, so no row
// jumps under a finger. Arrow keys, Enter, Escape, touch and screen readers all work (the
// ARIA combobox pattern). A pasted YouTube address is read silently and queued.
//
//   const box = createOmnibox({ relay, idPrefix: "duet", onPick: (track) => { ...queue it...; return true; } });
//   parent.append(box.el);
//
// A track handed to onPick is what the rooms take: { name, artists, duration_ms, yt_id, art? }.

import { el, clear, formatTime, parseTrackInput } from "./safe.js";
import { cover } from "./frame.js";
import { icon } from "./icons.js";
import { getCatalog, searchSongs, resolveSong, resolveLink } from "./relay.js";

export const MAX_ROWS = 12;
export const BUNDLED_ROWS = 6;
export const SEARCH_DELAY_MS = 230;

// What the search compares: lower case, no accents, no marks, single spaces.
export function normalize(text) {
  return String(text || "")
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();
}

// The catalogue's songs that match, best first: a title or artist that starts with the words wins over one that only holds them.
export function searchBundled(items, query, limit = BUNDLED_ROWS) {
  const q = normalize(query);
  if (!q) return [];
  const words = q.split(" ");
  const hits = [];
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    const t = it.nt;
    const a = it.na;
    const both = `${t} ${a}`;
    if (!words.every((w) => both.includes(w))) continue;
    let score = 0;
    if (t === q) score += 6;
    if (t.startsWith(q)) score += 4;
    else if (a.startsWith(q)) score += 3;
    for (const w of words) {
      if (t.startsWith(w) || t.includes(` ${w}`)) score += 2;
      else if (a.startsWith(w) || a.includes(` ${w}`)) score += 1;
    }
    if (it.row.ytId) score += 0.5; // plays at once, with no lookup
    hits.push({ score, i, row: it.row });
  }
  hits.sort((x, y) => y.score - x.score || x.i - y.i);
  return hits.slice(0, limit).map((h) => h.row);
}

// An address to read, or null. A bare eleven-letter word ("Nightvision") is a song name, not a video id: a bare id counts only with a digit, "-" or "_" in it.
export function asLink(text) {
  const s = String(text || "").trim();
  if (/^[A-Za-z]{11}$/.test(s)) return null;
  return parseTrackInput(s);
}

export function dedupeKey(title, artist) {
  const firstArtist = String(artist || "").split(/,|&| feat\.? | x /i)[0];
  return `${normalize(title).replace(/\b(remaster(ed)?|radio edit|live|version|explicit)\b.*$/, "").trim()}|${normalize(firstArtist)}`;
}

// What is shown after a search: the rows already on screen stay where they are; the server's that are new go below them.
export function mergeRows(shown, fromServer, max = MAX_ROWS) {
  const out = shown.slice();
  const byKey = new Map(out.map((r, i) => [r.key, i]));
  for (const r of fromServer) {
    const at = byKey.get(r.key);
    if (at !== undefined) {
      // the same song: the row stays, and takes the server's picture and album if it has none
      const have = out[at];
      if (!have.art && r.art) out[at] = { ...have, art: r.art, album: have.album || r.album, explicit: have.explicit || r.explicit };
      continue;
    }
    if (out.length >= max) break;
    byKey.set(r.key, out.length);
    out.push(r);
  }
  return out;
}

const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;

// One song of the relay's lists (the catalogue or a search) as a row; null when it is not a song we can use.
export function rowFromServer(item) {
  if (!item || typeof item.id !== "string" || !item.id.startsWith("catalog:") || typeof item.title !== "string" || !item.title) return null;
  const ytId = typeof item.ytId === "string" && YT_ID_RE.test(item.ytId) ? item.ytId : "";
  return {
    key: dedupeKey(item.title, item.artist),
    id: item.id,
    title: item.title.slice(0, 160),
    artist: String(item.artist || "").slice(0, 160),
    album: String(item.album || "").slice(0, 160),
    art: typeof item.art === "string" ? item.art : "",
    durationMs: Number(item.durationMs) > 0 ? Number(item.durationMs) : 0,
    explicit: item.explicit === true,
    bpm: Number(item.bpm) > 0 ? Number(item.bpm) : 0,
    ytId,
  };
}

// The relay's bundled list, fetched once per relay and made ready to search.
const catalogs = new Map();
export function loadCatalog(relay) {
  if (!catalogs.has(relay)) {
    catalogs.set(
      relay,
      getCatalog(relay)
        .then((res) => {
          if (!res.ok) {
            catalogs.delete(relay); // asked again next time
            return [];
          }
          const out = [];
          for (const raw of Array.isArray(res.data?.items) ? res.data.items : []) {
            const row = rowFromServer(raw);
            if (row) out.push({ row, nt: normalize(row.title), na: normalize(row.artist) });
          }
          return out;
        })
        .catch(() => {
          catalogs.delete(relay);
          return [];
        }),
    );
  }
  return catalogs.get(relay);
}

// The other verified videos of a resolved song (never the first), as the rooms take them: up to two ids.
export function altsOf(resolved) {
  const list = Array.isArray(resolved?.candidates) ? resolved.candidates : [];
  const out = [];
  for (const c of list) {
    const id = c?.ytId;
    if (typeof id === "string" && YT_ID_RE.test(id) && id !== resolved?.ytId && !out.includes(id)) out.push(id);
    if (out.length >= 2) break;
  }
  return out;
}

// The picture of a row: the song's own cover, or the video's still cut square when that is what the art is.
function rowCover(r) {
  if (r.ytId && /^https:\/\/i\.ytimg\.com\//.test(r.art || "")) return { yt_id: r.ytId };
  return r.art ? { art: r.art } : null;
}

let uid = 0;

export function createOmnibox({ relay, idPrefix = "omni", placeholder = "Search songs, or paste a YouTube link", label = "Search for a song", autofocus = false, onPick, onNotice, onPicking, onDesktop } = {}) {
  const base = `${idPrefix}-${++uid}`;
  const listId = `${base}-list`;
  const input = el("input", {
    type: "text",
    id: `${base}-input`,
    className: "omni-input",
    role: "combobox",
    "aria-label": label,
    "aria-autocomplete": "list",
    "aria-expanded": "false",
    "aria-controls": listId,
    autocomplete: "off",
    autocapitalize: "off",
    autocorrect: "off",
    spellcheck: "false",
    enterkeyhint: "search",
    maxlength: "200",
    placeholder,
  });
  const clearBtn = el("button", { type: "button", className: "omni-clear", "aria-label": "Clear search", hidden: true, tabindex: "-1" }, icon("x"));
  const field = el("div", { className: "omni-field" }, el("span", { className: "omni-glass" }, icon("search")), input, clearBtn);
  const list = el("ul", { className: "omni-list", id: listId, role: "listbox", "aria-label": "Songs found", hidden: true });
  const note = el("p", { className: "omni-note", role: "status", "aria-live": "polite", hidden: true });
  const root = el("div", { className: "omni" }, field, list, note);

  let rows = []; // what is shown, in order
  let active = -1;
  let query = "";
  let searching = false; // the server has not answered for this query yet
  let serverState = ""; // "", "busy", "offline"
  let timer = 0;
  let ctl = null;
  let seq = 0;
  let picking = false;
  let destroyed = false;
  let bundled = null; // the relay's catalogue, once it has come
  const cache = new Map(); // normalized query -> server rows
  let noteTimer = 0;

  loadCatalog(relay).then((b) => {
    bundled = b;
    if (query && !destroyed) refresh();
  });

  function say(text, kind = "") {
    clearTimeout(noteTimer);
    note.textContent = text || "";
    note.className = `omni-note${kind ? ` is-${kind}` : ""}`;
    note.hidden = !text;
    onNotice?.(text, kind);
    if (text && kind === "ok") noteTimer = setTimeout(() => say(""), 4000);
  }

  function open(on) {
    list.hidden = !on;
    input.setAttribute("aria-expanded", String(on));
    if (!on) setActive(-1);
  }

  function setActive(i) {
    active = i;
    const opts = list.querySelectorAll('[role="option"]');
    opts.forEach((o, k) => o.setAttribute("aria-selected", String(k === i)));
    if (i >= 0 && opts[i]) {
      input.setAttribute("aria-activedescendant", opts[i].id);
      opts[i].scrollIntoView?.({ block: "nearest" });
    } else {
      input.removeAttribute("aria-activedescendant");
    }
  }

  function rowEl(r, i) {
    const dur = r.durationMs ? formatTime(r.durationMs / 1000) : "";
    const sub = [r.artist, r.album].filter(Boolean).join(" · ");
    const li = el(
      "li",
      {
        className: "omni-row",
        role: "option",
        id: `${base}-o${i}`,
        "aria-selected": "false",
        "aria-label": `${r.title}${r.artist ? ` by ${r.artist}` : ""}${dur ? `, ${dur}` : ""}${r.explicit ? ", explicit" : ""}`,
        dataset: { id: r.id },
      },
      cover(rowCover(r)),
      el("span", { className: "omni-txt" }, el("span", { className: "t ell", text: r.title }), el("span", { className: "s ell", text: sub })),
      r.explicit ? el("span", { className: "omni-e", "aria-hidden": "true", title: "Explicit", text: "E" }) : null,
      el("span", { className: "m", "aria-hidden": "true", text: dur }),
    );
    // mousedown keeps the focus in the box; the pick is on click, so a scroll on a phone never picks
    li.addEventListener("mousedown", (ev) => ev.preventDefault());
    li.addEventListener("click", () => pick(i));
    li.addEventListener("pointermove", () => {
      if (active !== i) setActive(i);
    });
    return li;
  }

  function render() {
    const keep = rows[active]?.id;
    clear(list);
    rows.forEach((r, i) => list.appendChild(rowEl(r, i)));
    // one quiet line under the rows: what is still happening, or why there is nothing
    let line = "";
    let kind = "";
    if (!query) {
      line = "";
    } else if (searching && rows.length === 0) {
      line = "Searching…";
    } else if (!searching && rows.length === 0) {
      line =
        serverState === "offline"
          ? "You're offline, so only the built-in songs are searched. The rest comes back with the internet."
          : serverState === "busy"
            ? "Search is busy right now. Try again in a moment."
            : serverState === "query"
              ? "Try the song's name or the artist. Numbers and handles can't be searched."
              : `Nothing found for “${query.slice(0, 60)}”. Try another spelling or fewer words. A pasted YouTube link works too.`;
      kind = serverState ? "warn" : "";
    } else if (searching) {
      line = "Searching for more…";
    } else if (serverState === "offline") {
      line = "Offline: showing the built-in songs only.";
      kind = "warn";
    } else if (serverState === "busy") {
      line = "Search is busy right now, so there may be more. Try again in a moment.";
      kind = "warn";
    } else if (serverState === "query") {
      line = "Try the song's name or the artist for more.";
    }
    if (line) list.appendChild(el("li", { className: `omni-state${kind ? ` is-${kind}` : ""}`, role: "presentation", text: line }));
    open(Boolean(query) && (rows.length > 0 || Boolean(line)));
    const at = keep ? rows.findIndex((r) => r.id === keep) : -1;
    setActive(at);
  }

  function refresh() {
    const local = bundled ? searchBundled(bundled, query) : [];
    const cached = cache.get(normalize(query));
    // what the server told for exactly this query joins at once; a longer query never shows an older one's rows
    rows = cached ? mergeRows(local, cached) : local;
    render();
  }

  async function runServer(q, mySeq) {
    if (destroyed || mySeq !== seq || normalize(q).length < 2) return;
    ctl?.abort();
    ctl = new AbortController();
    const res = await searchSongs(relay, q.slice(0, 64), ctl.signal);
    if (destroyed || mySeq !== seq) return;
    searching = false;
    if (res.status === 0) {
      serverState = ctl.signal.aborted ? serverState : "offline";
    } else if (res.status === 400) {
      serverState = "query"; // music words only: no links, numbers or handles
    } else if (!res.ok) {
      serverState = "busy";
    } else {
      serverState = "";
      const items = (Array.isArray(res.data?.items) ? res.data.items : []).map(rowFromServer).filter(Boolean);
      cache.set(normalize(q), items);
      if (cache.size > 40) cache.delete(cache.keys().next().value);
      rows = mergeRows(rows, items);
    }
    render();
  }

  function onType() {
    clearTimeout(timer);
    query = input.value.trim();
    onPicking?.(Boolean(query));
    clearBtn.hidden = input.value === "";
    say("");
    seq++;
    ctl?.abort();
    serverState = "";
    if (!query) {
      searching = false;
      rows = [];
      render();
      return;
    }
    const link = asLink(query);
    if (link) {
      // an address: not searched for, and picked by Enter or by pasting
      searching = false;
      rows = [];
      render();
      return;
    }
    refresh();
    if (normalize(query).length >= 2 && !cache.has(normalize(query))) {
      searching = true;
      render();
      const mySeq = seq;
      const q = query;
      timer = setTimeout(() => runServer(q, mySeq), SEARCH_DELAY_MS);
    } else {
      searching = false;
      render();
    }
  }

  function done(track, title) {
    clearTimeout(timer);
    onPicking?.(false);
    input.value = "";
    query = "";
    clearBtn.hidden = true;
    rows = [];
    searching = false;
    seq++;
    ctl?.abort();
    render();
    say(`Added “${title}”`, "ok");
  }

  async function pick(i) {
    const r = rows[i];
    if (!r || picking) return;
    picking = true;
    root.classList.add("is-picking");
    list.setAttribute("aria-busy", "true");
    const li = list.querySelectorAll('[role="option"]')[i];
    li?.classList.add("is-busy");
    try {
      let track;
      if (r.ytId) {
        // the catalogue already knows this song's video: no lookup
        track = { name: r.title, artists: r.artist, duration_ms: r.durationMs, yt_id: r.ytId };
        if (r.art) track.art = r.art;
        if (r.bpm) track.bpm = Math.round(r.bpm);
      } else {
        say("Finding this song…");
        const res = await resolveSong(relay, r.id);
        if (destroyed) return;
        const d = res.data || {};
        if (res.status === 0) return say("You're offline. This song can't be looked up until the connection is back.", "error");
        if (res.status === 503 || res.status === 429 || d.error === "busy") return say("Looking up songs is busy right now. Try this one again in a moment, or pick another.", "warn");
        if (res.status === 404 || d.error === "none") return say("Couldn't find a version of this one that plays here. Try another.", "warn");
        if (!res.ok || !YT_ID_RE.test(String(d.ytId || ""))) return say("This song can't be picked right now. Try another.", "warn");
        track = { name: r.title, artists: r.artist, duration_ms: Number(d.durationMs) || r.durationMs, yt_id: d.ytId };
        if (r.art) track.art = r.art;
        if (Number(d.bpm) > 0) track.bpm = Math.round(Number(d.bpm));
        const alts = altsOf(d);
        if (alts.length) track.alts = alts;
      }
      if (!(track.duration_ms >= 10_000)) return say("This song has no length we can trust. Try another version.", "warn");
      if (onPick?.(track) === false) return;
      done(track, r.title);
    } finally {
      picking = false;
      list.removeAttribute("aria-busy");
      root.classList.remove("is-picking");
      li?.classList.remove("is-busy");
    }
  }

  // A pasted address. A YouTube link is checked by the relay (music, embeddable, not too long) and queued;
  // anything else, and anything that fails, is handed to Noobify Desktop, which plays what a browser cannot.
  function saySendToDesktop(text) {
    say(text, "warn");
    if (typeof onDesktop === "function") {
      note.append(" ", el("button", { type: "button", className: "omni-desktop link", text: "Open in Noobify Desktop", onClick: () => onDesktop() }));
    }
  }

  async function takeLink(raw) {
    const link = asLink(raw);
    if (!link) return false;
    if (!link.yt_id) {
      saySendToDesktop("That kind of link plays in Noobify Desktop.");
      return true;
    }
    say("Reading the link…");
    input.disabled = true;
    let res;
    try {
      res = await resolveLink(relay, `https://www.youtube.com/watch?v=${link.yt_id}`); // the id alone: whatever else the address carried stays here
    } finally {
      input.disabled = false;
    }
    if (destroyed) return true;
    const d = res.data || {};
    if (res.status === 0) {
      say("You're offline. This link can't be checked until the connection is back.", "error");
      return true;
    }
    if (res.status === 503 || res.status === 429 || d.error === "busy") {
      say("Checking links is busy right now. Try again in a moment, or search by name.", "warn");
      return true;
    }
    if (!res.ok || !YT_ID_RE.test(String(d.ytId || "")) || !(Number(d.durationMs) >= 10_000)) {
      saySendToDesktop("That link can't be played here.");
      return true;
    }
    const track = { name: d.title, artists: d.artist || "", duration_ms: Number(d.durationMs), yt_id: d.ytId };
    const alts = altsOf(d);
    if (alts.length) track.alts = alts;
    if (onPick?.(track) === false) return true;
    done(track, d.title);
    return true;
  }

  input.addEventListener("input", onType);
  input.addEventListener("paste", (ev) => {
    const text = ev.clipboardData?.getData("text") || "";
    if (asLink(text)) {
      ev.preventDefault();
      input.value = text.trim();
      clearBtn.hidden = false;
      takeLink(text.trim());
    }
  });
  input.addEventListener("focus", () => {
    if (!bundled?.length) loadCatalog(relay).then((b) => (bundled = b));
    if (query && rows.length) open(true);
  });
  input.addEventListener("keydown", (ev) => {
    const n = rows.length;
    if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
      if (!n) return;
      ev.preventDefault();
      if (list.hidden) open(true);
      const next = ev.key === "ArrowDown" ? (active + 1) % n : (active - 1 + n) % n;
      setActive(active === -1 && ev.key === "ArrowUp" ? n - 1 : next);
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      if (asLink(input.value)) takeLink(input.value.trim());
      else if (n) pick(active >= 0 ? active : 0);
    } else if (ev.key === "Escape") {
      // the first Escape closes the list, the second clears the box; with both done it goes on to whatever is behind
      if (!list.hidden) {
        ev.stopPropagation();
        ev.preventDefault();
        open(false);
      } else if (input.value) {
        ev.stopPropagation();
        ev.preventDefault();
        input.value = "";
        onType();
      }
    }
  });
  input.addEventListener("blur", () => {
    // a click on a row keeps the focus (mousedown is stopped), so a blur really is leaving
    setTimeout(() => {
      if (!destroyed && document.activeElement !== input && !root.contains(document.activeElement)) {
        open(false);
        onPicking?.(false);
      }
    }, 120);
  });
  clearBtn.addEventListener("click", () => {
    input.value = "";
    onType();
    input.focus();
  });

  if (autofocus) queueMicrotask(() => input.focus());

  return {
    el: root,
    input,
    focus: () => input.focus(),
    clear() {
      input.value = "";
      onType();
    },
    get query() {
      return query;
    },
    destroy() {
      destroyed = true;
      clearTimeout(timer);
      clearTimeout(noteTimer);
      ctl?.abort();
    },
  };
}
