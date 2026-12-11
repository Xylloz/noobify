// Shared playlists: a list someone shared from noobify's Share button, kept at a
// random, unlisted link for as long as its sharer chose (an hour, a day, a week or 30
// days: `TTLS`), then forgotten by Cloudflare itself; or sooner, when they delete it.
//
// "POST /api/lists": a list to keep, `{ title, by?, ttl?, tracks: [{ u?, t, a?, d? }] }`
// (u: where a song plays from, t: its title, a: its artists, d: its length in ms; ttl:
// how long to keep it, in seconds, one of `TTLS`, a day if not said). Answered
// `201 { id, url, expires_at, delete_token }`: the token, given this once and kept here
// only as its SHA-256, is what deletes the list ("DELETE /api/lists/<id>" with it in
// `X-Noobify-Delete`: 204, or 403 for another token, 404 for a list already gone). Only songs any noobify can find are kept with their
// uri (see `PLAYABLE`); a song from somewhere else is kept by its name alone, and one
// of the listener's own files (a `local:` or `file:` uri, which names a place on their
// PC) is never kept at all, nor is anything else the list says.
//
// "GET /api/lists/<id>" (and "/l/<id>" asking for JSON): the list as kept, or 404.
// "GET /l/<id>": its page, which opens it in noobify (`noobify://list?id=<id>`).
//
// Nothing about who shared it is kept besides what the list says: no address, no
// account. Whoever holds the delete token can delete it, and nobody else. How often one address may share is counted by Cloudflare's rate limit
// (SHARES), which forgets it.

import { clean } from "./clean.js";
import { PLAYABLE, LOGO, GET, DESKTOP, escape, cover, style, newcomer, respond } from "./page.js";

export const LIST_ID = /^[A-Za-z0-9_-]{10}$/;
// The most a list's request may be, and the most songs it may have.
export const MOST_BYTES = 512 * 1024;
export const MOST_SONGS = 2000;
// How long a list may be kept: an hour, a day (if not said), a week, 30 days.
export const TTLS = [3600, 86400, 604800, 2592000];
export const TTL = 86400;

// The kept time a request asks for, as one of `TTLS`: the longest no longer than it
// asked (an hour at least), a day when it doesn't say or says something else.
export function ttlOf(asked) {
  if (!Number.isFinite(asked) || asked <= 0) return TTL;
  return [...TTLS].reverse().find((t) => t <= asked) || TTLS[0];
}
// The most of a list's songs its page shows (the rest are in noobify).
const SHOWN = 100;

const json = (body, status = 200, cache = "no-store") =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": cache, "x-content-type-options": "nosniff" } });

// A random id of `len` characters a URL takes as it is.
function newId(len = 10) {
  const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
  return [...crypto.getRandomValues(new Uint8Array(len))].map((b) => letters[b & 63]).join("");
}

async function sha256(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// The same, compared in the same time whatever they hold.
function same(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) return false;
  let differ = 0;
  for (let i = 0; i < a.length; i++) differ |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return differ === 0;
}

// What anyone may read of a list as kept: never its delete token's hash.
const shown = (list) => {
  const { delete_hash, ...rest } = list;
  return rest;
};

// A file of the listener's own: never kept, nor its name.
const own = (u) => /^(local|file):/i.test(u);

// The list as kept, made only of what is checked here; null when nothing is left to
// keep, or the list isn't one.
export function tidy(body) {
  if (!body || typeof body !== "object" || !Array.isArray(body.tracks)) return null;
  if (body.tracks.length < 1 || body.tracks.length > MOST_SONGS) return null;
  const title = clean(body.title, 200);
  if (!title) return null;
  const tracks = [];
  // (Where each song asked for is in the list as kept, or -1 left out: what a mix's
  // seams, by place, go by.)
  const origToKept = [];
  for (const t of body.tracks) {
    origToKept.push(-1);
    if (!t || typeof t !== "object") continue;
    const u = typeof t.u === "string" ? t.u : "";
    if (own(u)) continue;
    const name = clean(t.t, 200);
    if (!name) continue;
    origToKept[origToKept.length - 1] = tracks.length;
    const song = { t: name };
    if (PLAYABLE.test(u)) song.u = u;
    const artists = clean(t.a, 200);
    if (artists) song.a = artists;
    if (Number.isInteger(t.d) && t.d > 0 && t.d < 24 * 3600 * 1000) song.d = t.d;
    tracks.push(song);
  }
  if (!tracks.length) return null;
  const list = { v: 1, title, tracks };
  const by = clean(body.by, 64);
  if (by) list.by = by;
  const mix = tidyMix(body.mix, origToKept, tracks.length);
  if (mix === null) return null;
  if (mix) list.mix = mix;
  return list;
}

// How a list's songs hand over to each other, as its sharer played it (see
// src/transitions.rs): a way for the whole list, and seams by place (`at`: the seam
// after that song). The ways it may blend; and a seam's, a clean cut besides.
// A list's own way may be Auto (DJ) ("auto"): noobify picks each seam by the songs'
// beats, fading for `fade_secs` (optional for it) until both are read. A seam's never is.
export const MIX_MODES = ["fade", "bass_swap", "overlap", "rise", "auto"];
export const SEAM_MODES = ["fade", "bass_swap", "overlap", "rise", "hard_cut"];
// The longest blend (s), and the most a song is left early or the next started into (ms).
export const MOST_FADE = 12;
export const MOST_TRIM = 30000;

const plain = (v) => !!v && typeof v === "object" && !Array.isArray(v);
const whole = (v, lo, hi) => Number.isInteger(v) && v >= lo && v <= hi;

// A list's mix as kept, made only of what is checked here: undefined for none (none
// sent, or nothing left of it), null when what was sent isn't a mix. Seams are kept
// only between two songs still side by side once songs are left out.
export function tidyMix(raw, origToKept, keptCount) {
  if (raw === undefined || raw === null) return undefined;
  if (!plain(raw)) return null;
  const mix = {};
  if (raw.mode !== undefined) {
    if (!MIX_MODES.includes(raw.mode)) return null;
    const optional = raw.mode === "auto" && raw.fade_secs === undefined;
    if (!optional && !whole(raw.fade_secs, 1, MOST_FADE)) return null;
    mix.mode = raw.mode;
    if (!optional) mix.fade_secs = raw.fade_secs;
  }
  if (raw.edges !== undefined) {
    if (!Array.isArray(raw.edges) || raw.edges.length > MOST_SONGS) return null;
    const seams = new Map();
    for (const e of raw.edges) {
      if (!plain(e)) return null;
      if (!whole(e.at, 0, origToKept.length - 2)) return null;
      if (!SEAM_MODES.includes(e.mode)) return null;
      const cut = e.mode === "hard_cut";
      const fade = e.fade_secs === undefined ? 0 : e.fade_secs;
      if (!whole(fade, 0, cut ? 0 : MOST_FADE)) return null;
      const trims = {};
      for (const k of ["out_trim_ms", "in_offset_ms"]) {
        if (e[k] === undefined) continue;
        if (!whole(e[k], 0, MOST_TRIM)) return null;
        if (e[k] > 0) trims[k] = e[k];
      }
      // (A blend of no length with nothing trimmed does nothing.)
      if (!cut && fade === 0 && !trims.out_trim_ms && !trims.in_offset_ms) continue;
      const from = origToKept[e.at];
      const to = origToKept[e.at + 1];
      if (from < 0 || to !== from + 1 || to >= keptCount || seams.has(from)) continue;
      seams.set(from, { at: from, mode: e.mode, fade_secs: fade, ...trims });
    }
    if (seams.size) mix.edges = [...seams.values()].sort((a, b) => a.at - b.at);
  }
  return mix.mode || mix.edges ? mix : undefined;
}

// Whether the address this came from may share again now (see SHARES in
// wrangler.toml). Without it set up (a test, `wrangler dev`), it may.
async function allowed(env, request) {
  const from = request.headers.get("CF-Connecting-IP");
  if (!env.SHARES || !from) return true;
  try {
    return (await env.SHARES.limit({ key: from })).success;
  } catch {
    return true;
  }
}

export async function createList(request, env, url) {
  if (!env.PLAYLISTS) return json({ error: "lists aren't kept here" }, 503);
  if (!(await allowed(env, request))) return json({ error: "too many lists shared just now: try again in a minute" }, 429);
  const said = Number(request.headers.get("content-length") || 0);
  if (said > MOST_BYTES) return json({ error: "too big" }, 413);
  let text;
  try {
    text = await request.text();
  } catch {
    return json({ error: "unreadable" }, 400);
  }
  if (new TextEncoder().encode(text).length > MOST_BYTES) return json({ error: "too big" }, 413);
  let body;
  try {
    body = JSON.parse(text);
  } catch {
    return json({ error: "not a list" }, 400);
  }
  const list = tidy(body);
  if (!list) return json({ error: "not a list" }, 400);
  const ttl = ttlOf(Number(body.ttl));
  list.at = Math.floor(Date.now() / 1000);
  list.expires_at = list.at + ttl;
  const delete_token = newId(32);
  list.delete_hash = await sha256(delete_token);
  // (An id already taken, which ten random characters all but never are: another.)
  for (let tries = 0; tries < 4; tries++) {
    const id = newId();
    if ((await env.PLAYLISTS.get(id)) !== null) continue;
    await env.PLAYLISTS.put(id, JSON.stringify(list), { expirationTtl: ttl });
    return json({ id, url: new URL(`/l/${id}`, url).href, expires_at: list.expires_at, delete_token }, 201);
  }
  return json({ error: "try again" }, 503);
}

async function kept(env, id) {
  if (!LIST_ID.test(id) || !env.PLAYLISTS) return null;
  const text = await env.PLAYLISTS.get(id);
  if (text === null) return null;
  try {
    const list = JSON.parse(text);
    // (Cloudflare forgets it a little after its time, not on the second.)
    return Number.isInteger(list.expires_at) && list.expires_at <= Date.now() / 1000 ? null : list;
  } catch {
    return null;
  }
}

// (Never kept by a browser or a cache: a list deleted is gone at once.)
export async function readList(env, id) {
  const list = await kept(env, id);
  return list ? json(shown(list)) : json({ error: "no such list" }, 404);
}

export async function deleteList(request, env, id) {
  const list = await kept(env, id);
  if (!list) return json({ error: "no such list" }, 404);
  const token = request.headers.get("X-Noobify-Delete") || "";
  if (!token || !same(await sha256(token), list.delete_hash)) return json({ error: "not yours to delete" }, 403);
  await env.PLAYLISTS.delete(id);
  return new Response(null, { status: 204 });
}

// "in 5 hours", "in 3 days", as a page says when its link stops working.
function inTime(secs) {
  const [n, unit] = secs >= 2 * 86400 ? [Math.round(secs / 86400), "day"] : secs >= 2 * 3600 ? [Math.round(secs / 3600), "hour"] : [Math.max(1, Math.round(secs / 60)), "minute"];
  return `in ${n} ${unit}${n === 1 ? "" : "s"}`;
}

export async function listPage(request, env, url, id) {
  if ((request.headers.get("accept") || "").includes("application/json")) return readList(env, id);
  const list = await kept(env, id);
  if (!list) return Response.redirect(GET, 302);
  const tracks = Array.isArray(list.tracks) ? list.tracks : [];
  const title = clean(list.title, 200) || "A playlist";
  const by = clean(list.by || "", 64);
  const n = tracks.length;
  const first = tracks.find((t) => PLAYABLE.test(t.u || ""));
  const art = first ? await cover(first.u) : LOGO;
  const open = `noobify://list?id=${id}`;
  const download = new URL("/", url).href;
  const count = `${n} song${n === 1 ? "" : "s"}`;
  const about = `${by ? `Shared by ${by} · ` : ""}${count}${list.mix ? " · Mix" : ""}`;
  const unfurl = `A playlist on noobify: ${count}${tracks.length ? `, starting with ${clean(tracks[0].t, 80)}` : ""}.`;
  const rows = tracks
    .slice(0, SHOWN)
    .map((t, i) => `<li><span class="n">${i + 1}</span><span class="tt">${escape(clean(t.t, 200))}${t.a ? `<span class="ta">${escape(clean(t.a, 200))}</span>` : ""}</span></li>`)
    .join("\n");
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${escape(title)} · noobify</title>
<meta name="description" content="${escape(unfurl)}">
<meta property="og:site_name" content="noobify">
<meta property="og:title" content="${escape(title)}">
<meta property="og:description" content="${escape(`${about}. Open it in noobify, the free music player for Windows, macOS and Linux.`)}">
<meta property="og:image" content="${escape(art)}">
<meta name="theme-color" content="#000000">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="icon" href="${LOGO}" sizes="512x512"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${style(art)}
.list{list-style:none;padding:0;margin:4px 0 16px;max-height:340px;overflow:auto;border-top:1px solid var(--border-strong)}
.list li{display:flex;gap:12px;align-items:baseline;padding:8px 2px;border-bottom:1px solid var(--border);font-size:15px}
.list .n{color:var(--dim);min-width:2ch;text-align:right;font-variant-numeric:tabular-nums}
.list .tt{overflow-wrap:anywhere}
.list .ta{display:block;color:var(--dim);font-size:13px}
.more{color:var(--dim);font-size:14px;margin:-8px 0 14px}
</style></head><body>
<div class="glow"></div><div class="shade"></div>
<div class="wrap">
<main class="card">
<a class="brand" href="${GET}"><img src="${LOGO}" alt="">noobify</a>
<div class="song">
<div class="art"><img src="${escape(art)}"${first && first.u.startsWith("youtube:") ? ' class="yt"' : ""} alt="" referrerpolicy="no-referrer"></div>
<div>
<div class="eyebrow">Playlist</div>
<h1>${escape(title)}</h1><p class="by">${escape(about)}</p>
</div>
</div>
<ol class="list">
${rows}
</ol>
${n > SHOWN ? `<p class="more">And ${n - SHOWN} more, in noobify.</p>` : ""}
<p class="other">noobify is a music player for desktop computers (Windows, macOS and Linux). Open this link on one to play the playlist.</p>
<div class="winonly">
<a class="btn main" data-app href="${escape(open)}">Open in noobify</a>
<div class="missing" id="missing">Nothing opened? noobify may not be on this computer yet. <a href="${escape(download)}">Download it free</a>, open it once, then come back to this page.</div>
</div>
<div class="small"><a href="${escape(download)}">Get noobify</a></div>
</main>
${newcomer(download)}
<footer>This playlist was shared from noobify. Its link is unlisted${Number.isInteger(list.expires_at) ? ` and stops working ${inTime(list.expires_at - Date.now() / 1000)}` : ""}.</footer>
</div>
<script nonce="${nonce}">
const desktop = ${DESKTOP};
if (!desktop) document.body.classList.add("notwin");
const watch = () => {
  let away = false;
  const gone = () => (away = true);
  window.addEventListener("blur", gone, { once: true });
  document.addEventListener("visibilitychange", gone, { once: true });
  setTimeout(() => { if (!away) document.getElementById("missing").classList.add("shown"); }, 1800);
};
for (const link of document.querySelectorAll("[data-app]")) link.addEventListener("click", watch);
// (Once: back on this page, or reloaded, it isn't opened again.)
if (desktop && location.hash !== "#opened") {
  history.replaceState(null, "", "#opened");
  watch();
  location.href = ${JSON.stringify(open)};
}
</script>
</body></html>`;
  return respond(html, nonce, "no-store");
}
