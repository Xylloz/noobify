// Shared playlists: a list someone shared from noobify's Share button, kept at a
// random, unlisted link for a year, then forgotten by Cloudflare itself.
//
// "POST /api/lists": a list to keep, `{ title, by?, tracks: [{ u?, t, a?, d? }] }`
// (u: where a song plays from, t: its title, a: its artists, d: its length in ms).
// Answered `201 { id, url }`. Only songs any noobify can find are kept with their
// uri (see `PLAYABLE`); a song from somewhere else is kept by its name alone, and one
// of the listener's own files (a `local:` or `file:` uri, which names a place on their
// PC) is never kept at all, nor is anything else the list says.
//
// "GET /api/lists/<id>" (and "/l/<id>" asking for JSON): the list as kept, or 404.
// "GET /l/<id>": its page, which opens it in noobify (`noobify://list?id=<id>`).
//
// Nothing about who shared it is kept besides what the list says: no address, no
// account. How often one address may share is counted by Cloudflare's rate limit
// (SHARES), which forgets it.

import { clean } from "./clean.js";
import { PLAYABLE, LOGO, GET, escape, cover, style, newcomer, respond } from "./page.js";

export const LIST_ID = /^[A-Za-z0-9_-]{10}$/;
// The most a list's request may be, and the most songs it may have.
export const MOST_BYTES = 512 * 1024;
export const MOST_SONGS = 2000;
// How long a list is kept: a year.
export const KEPT_FOR = 31536000;
// The most of a list's songs its page shows (the rest are in noobify).
const SHOWN = 100;

const json = (body, status = 200, cache = "no-store") =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": cache, "x-content-type-options": "nosniff" } });

// A random id of 10 characters a URL takes as it is.
function newId() {
  const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
  return [...crypto.getRandomValues(new Uint8Array(10))].map((b) => letters[b & 63]).join("");
}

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
  for (const t of body.tracks) {
    if (!t || typeof t !== "object") continue;
    const u = typeof t.u === "string" ? t.u : "";
    if (own(u)) continue;
    const name = clean(t.t, 200);
    if (!name) continue;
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
  return list;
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
  list.at = Math.floor(Date.now() / 1000);
  // (An id already taken, which ten random characters all but never are: another.)
  for (let tries = 0; tries < 4; tries++) {
    const id = newId();
    if ((await env.PLAYLISTS.get(id)) !== null) continue;
    await env.PLAYLISTS.put(id, JSON.stringify(list), { expirationTtl: KEPT_FOR });
    return json({ id, url: new URL(`/l/${id}`, url).href }, 201);
  }
  return json({ error: "try again" }, 503);
}

async function kept(env, id) {
  if (!LIST_ID.test(id) || !env.PLAYLISTS) return null;
  const text = await env.PLAYLISTS.get(id);
  if (text === null) return null;
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

export async function readList(env, id) {
  const list = await kept(env, id);
  return list ? json(list, 200, "public, max-age=300") : json({ error: "no such list" }, 404);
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
  const about = `${by ? `Shared by ${by} · ` : ""}${count}`;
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
<meta property="og:description" content="${escape(`${about}. Open it in noobify, the free music player for Windows.`)}">
<meta property="og:image" content="${escape(art)}">
<meta name="theme-color" content="#0d0c12">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="icon" href="${LOGO}" sizes="512x512"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${style(art)}
.list{list-style:none;padding:0;margin:4px 0 16px;max-height:340px;overflow:auto;border-top:1px solid var(--line)}
.list li{display:flex;gap:12px;align-items:baseline;padding:8px 2px;border-bottom:1px solid var(--line);font-size:15px}
.list .n{color:var(--faint);min-width:2ch;text-align:right;font-variant-numeric:tabular-nums}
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
<p class="other">noobify is a music player for Windows PCs. Open this link on one to play the playlist.</p>
<div class="winonly">
<a class="btn main" data-app href="${escape(open)}">Open in noobify</a>
<div class="missing" id="missing">Nothing opened? noobify may not be on this PC yet. <a href="${escape(download)}">Download it free</a>, open it once, then come back to this page.</div>
</div>
<div class="small"><a href="${escape(download)}">Get noobify</a></div>
</main>
${newcomer(download)}
<footer>This playlist was shared from noobify. Its link is unlisted and kept for a year.</footer>
</div>
<script nonce="${nonce}">
if (!/Windows/i.test(navigator.userAgent)) document.body.classList.add("notwin");
const watch = () => {
  let away = false;
  const gone = () => (away = true);
  window.addEventListener("blur", gone, { once: true });
  document.addEventListener("visibilitychange", gone, { once: true });
  setTimeout(() => { if (!away) document.getElementById("missing").classList.add("shown"); }, 1800);
};
for (const link of document.querySelectorAll("[data-app]")) link.addEventListener("click", watch);
if (/Windows/i.test(navigator.userAgent)) { watch(); location.href = ${JSON.stringify(open)}; }
</script>
</body></html>`;
  return respond(html, nonce, "public, max-age=300");
}
