// Shared stats cards and party recaps: a card someone shared from noobify's Share link
// button, kept at a random, unlisted link for as long as its sharer chose (a day, a
// week if not said, or 30 days: `TTLS`), then forgotten by Cloudflare itself; or
// sooner, when they delete it.
//
// "POST /api/cards": a card to keep, `{ kind: "stats" | "recap", ttl?, card: {...} }`
// (what each kind's card may say: `tidyStats` and `tidyRecap`, below). Answered
// `201 { id, url, expires_at, delete_token }`, the link being "/c/<id>" for a stats
// card and "/r/<id>" for a recap. The token, given this once and kept here only as its
// SHA-256, is what deletes the card ("DELETE /api/cards/<id>" with it in
// `X-Noobify-Delete`: 204, or 403 for another token, 404 for a card already gone).
//
// "GET /api/cards/<id>": the card as kept (never its token's hash), or 404.
// "GET /c/<id>", "GET /r/<id>": its page, in noobify's Midnight look, with what a chat
// unfurls it by (its title, a line, a picture), and a way to noobify.
//
// What is kept, and for how long: only what the card says once checked here (every
// name cut short and cleaned, every figure within reason, a song's link only to where
// any noobify plays it from, covers only from the places songs come from), when it was
// shared and when it stops, and the token's hash; for the time chosen, a day to 30
// days. Never who shared it (no address, no account, nothing of their PC), never a
// file of theirs nor its name, and never anyone else's name: a recap names nobody but
// its sharer, and them only when they chose to be named. Nothing here writes a log.
// How often one address may share is counted by Cloudflare's rate limit (SHARES, as
// for shared playlists), which forgets it.

import { clean } from "./clean.js";

// ---- Midnight: noobify's own look (src/theme.rs, MIDNIGHT), its tokens in one block ----
// (Held to the app's by a test there: `web_card::tests`. One block, to be joined with
// the site's tokens later.)
export const MIDNIGHT = {
  bg: "#000000",
  border: "#18181c",
  hover: "#0f0f12",
  text: "#dddee2",
  dim: "#80838c",
  accent: "#606ef5",
  accent2: "#7aa2ff",
};
// ---- end of Midnight ----

export const CARD_ID = /^[A-Za-z0-9_-]{12}$/;
// The most a card's request may be (a card is a few KB), and how long one may be kept:
// a day, a week (if not said), 30 days.
export const MOST_BYTES = 16 * 1024;
export const TTLS = [86400, 604800, 2592000];
export const TTL = 604800;
// What a card's link is under, by its kind.
export const KINDS = { stats: "c", recap: "r" };

// C-03: keep no-store for /c, /r and /l behind one named constant until privacy-page
// deletion semantics are decided.
export const SHARE_PAGE_CACHE_CONTROL = "no-store";

export async function styleHashOf(cssBody) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(cssBody));
  return `sha256-${btoa(String.fromCharCode(...new Uint8Array(digest)))}`;
}

// noobify's own picture for an unfurl with no cover, from its own site (a crawler's ask,
// not a visitor's); on the page the logo is drawn in it (`MARK`): fetched from no one.
const LOGO = "https://noobify.xyz/icon-512.png";
// site/public/favicon.svg's mark, drawn small: its gradient, its "n".
const MARK = `<svg viewBox="0 0 100 100" width="22" height="22" aria-hidden="true"><defs><linearGradient id="nb-b" x1="0" y1="0" x2="1" y2="1"><stop offset=".15" stop-color="#9b7dff"/><stop offset=".85" stop-color="#78c8ff"/></linearGradient><linearGradient id="nb-l" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".28"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient><clipPath id="nb-t"><rect width="100" height="50"/></clipPath></defs><rect width="100" height="100" rx="27" fill="url(#nb-b)"/><rect width="100" height="100" rx="27" fill="url(#nb-l)"/><g fill="none" stroke="#0e0e12" stroke-width="13" stroke-linecap="round"><circle cx="50" cy="50" r="18" clip-path="url(#nb-t)"/><path d="M32 32.5V70M68 50v20"/></g></svg>`;
const GET = "https://noobify.xyz/";
// Where a song plays from that any noobify finds it by (as shared playlists keep them).
const PLAYABLE = /^(youtube:[A-Za-z0-9_-]{6,20}|soundcloud:[0-9A-Za-z:_-]{1,40}|spotify:track:[A-Za-z0-9]{22}|deezer:[0-9]{1,20})$/;
// The places a cover may come from: the songs' own, as noobify itself takes covers
// from (`along::cover_from_known_place`: these domains and any name under them, of
// Google's only the hosts covers are on, never anyone's storage; held to it by a test there). Anything else is left out, so a visitor's browser is never sent
// anywhere a card names.
export const COVER_DOMAINS = ["scdn.co", "spotifycdn.com", "ytimg.com", "ggpht.com", "lh3.googleusercontent.com", "lh4.googleusercontent.com", "lh5.googleusercontent.com", "lh6.googleusercontent.com", "yt3.googleusercontent.com", "sndcdn.com", "dzcdn.net"];
// What the card's own words may be: no more than these (anything else isn't a card).
const TITLES = /^(This week|This month|All-time|(19|20)\d\d in music)$/;
const PERSONALITIES = ["Night Owl", "Early Bird", "Daytime Listener", "Evening Listener", "Round the Clock"];
const PLACES = ["Spotify", "YouTube", "SoundCloud", "Local files", "Catalogue"];
const FAMILIES = ["Funk & soul", "Jazz", "Rock & psych", "Electronic", "Hip-hop", "Folk & roots", "Pop"];
// "Listening since May 2023", "Dec 4", "Fri, Dec 4": dates as the app says them.
const MONTH_YEAR = /^(January|February|March|April|May|June|July|August|September|October|November|December) (19|20)\d\d$/;
const SHORT_DAY = /^((Mon|Tue|Wed|Thu|Fri|Sat|Sun),? )?(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) [1-9][0-9]?(, (19|20)\d\d)?$/;

const json = (body, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", "x-content-type-options": "nosniff" } });

// For text and attribute values alike: what could end either is written as a number.
export const escape = (s) => String(s).replace(/[&<>"'`=]/g, (c) => `&#${c.charCodeAt(0)};`);

function newId(len) {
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

// The kept time a request asks for, as one of `TTLS`: the longest no longer than it
// asked (a day at least), a week when it doesn't say.
export function ttlOf(asked) {
  if (!Number.isFinite(asked) || asked <= 0) return TTL;
  return [...TTLS].reverse().find((t) => t <= asked) || TTLS[0];
}

// ---- What a card may say ----

const plain = (v) => !!v && typeof v === "object" && !Array.isArray(v);
const whole = (v, lo, hi) => (Number.isInteger(v) && v >= lo && v <= hi ? v : undefined);
// (Half a surrogate pair is no character: dropped, so nothing ill-formed is kept, and
// no page fails to write it.)
const wellFormed = (v) => String(v).replace(/\p{Cs}/gu, "");
const text = (v, most) => (typeof v === "string" ? clean(wellFormed(v), most) : "");
const oneOf = (v, list) => (list.includes(v) ? v : undefined);

// A cover's address, when it is one from the places songs come from: https, no
// credentials, no port, short.
export function coverOf(v) {
  if (typeof v !== "string" || v.length > 300) return undefined;
  try {
    const u = new URL(v);
    const host = u.hostname.toLowerCase();
    if (u.protocol !== "https:" || u.username || u.password || u.port || !COVER_DOMAINS.some((d) => host === d || host.endsWith(`.${d}`))) return undefined;
    return u.href;
  } catch {
    return undefined;
  }
}

// A song: its title, who it is by, where it plays from (only where any noobify plays
// it), its cover. Nothing without a title.
function song(v) {
  if (!plain(v)) return undefined;
  const t = text(v.t, 120);
  if (!t) return undefined;
  const s = { t };
  const a = text(v.a, 120);
  if (a) s.a = a;
  if (typeof v.u === "string" && PLAYABLE.test(v.u)) s.u = v.u;
  const art = coverOf(v.art);
  if (art) s.art = art;
  return s;
}

const list = (v, most, each) => (Array.isArray(v) ? v.slice(0, most).map(each).filter((x) => x !== undefined) : []);
// [name, percent] pairs, the names from `names` (or any short name, cleaned).
const shares = (v, most, names) =>
  list(v, most, (p) => {
    if (!Array.isArray(p) || p.length !== 2) return undefined;
    const name = names ? oneOf(p[0], names) : text(p[0], 32);
    const pct = whole(p[1], 1, 100);
    return name && pct ? [name, pct] : undefined;
  });

// A stats card as kept, made only of what is checked here; null when it isn't one.
export function tidyStats(c) {
  if (!plain(c) || typeof c.title !== "string" || !TITLES.test(c.title)) return null;
  const card = { title: c.title };
  const name = text(c.name, 40);
  if (name) card.name = name;
  if (typeof c.since === "string" && MONTH_YEAR.test(c.since)) card.since = c.since;
  if (plain(c.figures)) {
    const f = {};
    if (typeof c.figures.hours === "number" && Number.isFinite(c.figures.hours) && c.figures.hours >= 0 && c.figures.hours <= 100000) f.hours = Math.round(c.figures.hours * 10) / 10;
    const plays = whole(c.figures.plays, 0, 10_000_000);
    if (plays !== undefined) f.plays = plays;
    const streak = whole(c.figures.streak, 0, 100_000);
    if (streak !== undefined) f.streak = streak;
    if (Object.keys(f).length) card.figures = f;
  }
  if (plain(c.rhythm) && Array.isArray(c.rhythm.hours) && c.rhythm.hours.length === 24 && c.rhythm.hours.every((h) => whole(h, 0, 100) !== undefined)) {
    const who = oneOf(c.rhythm.who, PERSONALITIES);
    const peak = whole(c.rhythm.peak, 0, 23);
    if (who && peak !== undefined) card.rhythm = { hours: c.rhythm.hours, who, peak };
  }
  const sources = shares(c.sources, 3, PLACES);
  if (sources.length) card.sources = sources;
  const sound = shares(c.sound, 3, FAMILIES);
  if (sound.length) card.sound = sound;
  const styles = list(c.styles, 3, (s) => text(s, 32) || undefined);
  if (styles.length) card.styles = styles;
  const artists = list(c.artists, 3, (a) => {
    if (!plain(a)) return undefined;
    const t = text(a.t, 80);
    if (!t) return undefined;
    const art = coverOf(a.art);
    return art ? { t, art } : { t };
  });
  if (artists.length) card.artists = artists;
  const songs = list(c.songs, 3, song);
  if (songs.length) card.songs = songs;
  const album = song(c.album);
  if (album) card.album = { t: album.t, ...(album.a ? { a: album.a } : {}), ...(album.art ? { art: album.art } : {}) };
  if (plain(c.repeat)) {
    const s = song(c.repeat);
    const times = whole(c.repeat.times, 3, 1000);
    if (s && times && typeof c.repeat.day === "string" && SHORT_DAY.test(c.repeat.day)) card.repeat = { ...s, times, day: c.repeat.day };
  }
  return card;
}

// A party's recap as kept: what the night was, never who was in it (a count of them,
// and the sharer's own name when they chose it). Null when it isn't one.
export function tidyRecap(c) {
  if (!plain(c)) return null;
  const card = {};
  const by = text(c.by, 40);
  if (by) card.by = by;
  if (typeof c.day === "string" && SHORT_DAY.test(c.day)) card.day = c.day;
  const minutes = whole(c.minutes, 1, 7 * 24 * 60);
  if (minutes) card.minutes = minutes;
  const people = whole(c.people, 1, 500);
  if (people) card.people = people;
  const plays = whole(c.plays, 0, 100_000);
  if (plays !== undefined) card.plays = plays;
  const reactions = whole(c.reactions, 0, 1_000_000);
  if (reactions !== undefined) card.reactions = reactions;
  const songs = list(c.songs, 5, song);
  if (songs.length) card.songs = songs;
  const styles = shares(c.styles, 4, null);
  if (styles.length) card.styles = styles;
  const artists = list(c.artists, 5, (a) => {
    if (!Array.isArray(a) || a.length !== 2) return undefined;
    const name = text(a[0], 80);
    const n = whole(a[1], 1, 10_000);
    return name && n ? [name, n] : undefined;
  });
  if (artists.length) card.artists = artists;
  if (!card.plays && !songs.length) return null;
  return card;
}

// ---- Keeping ----

// Where cards are kept: a namespace of their own when there is one (CARDS), else the
// shared playlists' (PLAYLISTS), each under "card:" so the two never meet.
const store = (env) => env.CARDS || env.PLAYLISTS || null;
const keyOf = (id) => `card:${id}`;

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

// A request's body as bytes, read no further than `most` bytes: `null` past them (a
// body that says no length is held to it as it comes, not read whole first).
export async function upToBytes(request, most) {
  if (!request.body) return new Uint8Array(0);
  const reader = request.body.getReader();
  const parts = [];
  let got = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    got += value.byteLength;
    if (got > most) {
      await reader.cancel().catch(() => {});
      return null;
    }
    parts.push(value);
  }
  const all = new Uint8Array(got);
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.byteLength;
  }
  return all;
}

// A request's body as text, read no further than `most` bytes: `null` past them.
export async function upTo(request, most) {
  const all = await upToBytes(request, most);
  return all === null ? null : new TextDecoder().decode(all);
}

export async function createCard(request, env, url) {
  const kv = store(env);
  if (!kv) return json({ error: "cards aren't kept here" }, 503);
  if (!(await allowed(env, request))) return json({ error: "too many shared just now: try again in a minute" }, 429);
  const said = Number(request.headers.get("content-length") || 0);
  if (said > MOST_BYTES) return json({ error: "too big" }, 413);
  let body;
  try {
    const raw = await upTo(request, MOST_BYTES);
    if (raw === null) return json({ error: "too big" }, 413);
    body = JSON.parse(raw);
  } catch {
    return json({ error: "not a card" }, 400);
  }
  if (!plain(body) || !Object.hasOwn(KINDS, body.kind)) return json({ error: "not a card" }, 400);
  const card = body.kind === "stats" ? tidyStats(body.card) : tidyRecap(body.card);
  if (!card) return json({ error: "not a card" }, 400);
  const ttl = ttlOf(Number(body.ttl));
  const at = Math.floor(Date.now() / 1000);
  const kept = { v: 1, kind: body.kind, card, at, expires_at: at + ttl };
  const delete_token = newId(43);
  kept.delete_hash = await sha256(delete_token);
  // (An id already taken, which twelve random characters all but never are: another.)
  for (let tries = 0; tries < 4; tries++) {
    const id = newId(12);
    if ((await kv.get(keyOf(id))) !== null) continue;
    await kv.put(keyOf(id), JSON.stringify(kept), { expirationTtl: ttl });
    return json({ id, url: new URL(`/${KINDS[body.kind]}/${id}`, url).href, expires_at: kept.expires_at, delete_token }, 201);
  }
  return json({ error: "try again" }, 503);
}

async function kept(env, id) {
  const kv = store(env);
  if (!CARD_ID.test(id) || !kv) return null;
  const raw = await kv.get(keyOf(id));
  if (raw === null) return null;
  try {
    const c = JSON.parse(raw);
    // (Cloudflare forgets it a little after its time, not on the second.)
    return Number.isInteger(c.expires_at) && c.expires_at > Date.now() / 1000 && Object.hasOwn(KINDS, c.kind) ? c : null;
  } catch {
    return null;
  }
}

// What anyone may read of a card as kept: never its delete token's hash.
const shown = (c) => ({ v: c.v, kind: c.kind, card: c.card, expires_at: c.expires_at });

export async function readCard(env, id) {
  const c = await kept(env, id);
  return c ? json(shown(c)) : json({ error: "no such card" }, 404);
}

export async function deleteCard(request, env, id) {
  const c = await kept(env, id);
  if (!c) return json({ error: "no such card" }, 404);
  const token = request.headers.get("X-Noobify-Delete") || "";
  if (!token || token.length > 128 || !same(await sha256(token), c.delete_hash)) return json({ error: "not yours to delete" }, 403);
  await store(env).delete(keyOf(id));
  return new Response(null, { status: 204 });
}

// ---- Its page ----

// "in 5 hours", "in 3 days".
function inTime(secs) {
  const [n, unit] = secs >= 2 * 86400 ? [Math.round(secs / 86400), "day"] : secs >= 2 * 3600 ? [Math.round(secs / 3600), "hour"] : [Math.max(1, Math.round(secs / 60)), "minute"];
  return `in ${n} ${unit}${n === 1 ? "" : "s"}`;
}

const grouped = (n) => String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
const hoursSaid = (h) => (h < 10 ? h.toFixed(1) : grouped(Math.round(h)));
const hourName = (h) => `${(h + 11) % 12 + 1} ${h < 12 ? "AM" : "PM"}`;

// A song's way into noobify: its own link, to play it there; only for a song any
// noobify plays from where it says (see `PLAYABLE`), never anything else.
export function playLink(s) {
  if (!s || typeof s.u !== "string" || !PLAYABLE.test(s.u)) return null;
  // (Each part as noobify's own links write it: `link::song` reads "%20", not "+".)
  const part = (v) => encodeURIComponent(wellFormed(v));
  return `noobify://play?u=${part(s.u)}&t=${part(s.t || "")}${s.a ? `&a=${part(s.a)}` : ""}`;
}

// The way to noobify at the page's foot: "Get noobify"; or, once strangers can listen
// together (STRANGERS_URL set to its page), that.
export function funnel(env) {
  const at = typeof env.STRANGERS_URL === "string" && /^https:\/\/noobify\.xyz\/[A-Za-z0-9/_-]*$/.test(env.STRANGERS_URL) ? env.STRANGERS_URL : null;
  return at ? { words: "Listen with strangers", href: at } : { words: "Get noobify", href: GET };
}

const bar = (pct, colour) => `<svg class="bar" viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true"><rect width="100" height="6" rx="3" fill="${MIDNIGHT.hover}"/><rect width="${Math.max(3, pct)}" height="6" rx="3" fill="${colour}"/></svg>`;

// No cover: as the app draws one (`views::cover`), a person or a note on a quiet tint
// picked by the name, drawn in the page itself (an SVG: nothing fetched, nothing styled
// inline, so the page's rules hold).
const TINTS = ["#4a5530", "#3d3160", "#2c5258", "#552d55", "#30543a", "#5a3434", "#2f3f63", "#5a4a2c"];
function tintOf(seed) {
  let h = 0;
  for (const c of String(seed)) h = (h * 31 + c.codePointAt(0)) >>> 0;
  return TINTS[h % TINTS.length];
}
const NOTE = `<g class="note" fill="${MIDNIGHT.text}" fill-opacity="0.55"><ellipse cx="18.5" cy="32.5" rx="4.6" ry="3.7"/><ellipse cx="31.5" cy="29.5" rx="4.6" ry="3.7"/><path d="M20.8 32.5V16.4l15 -3.4v16.5h-2.4V16l-10.2 2.3v14.2z"/></g>`;
const PERSON = `<g class="person" fill="${MIDNIGHT.text}" fill-opacity="0.55"><circle cx="24" cy="19" r="6.5"/><path d="M12.5 36c0-6.4 5.2-10 11.5-10s11.5 3.6 11.5 10z"/></g>`;
function noArt(seed, artist) {
  const tint = tintOf(seed);
  const back = artist ? `<circle cx="24" cy="24" r="24" fill="${tint}"/>` : `<rect width="48" height="48" rx="8" fill="${tint}"/>`;
  return `<svg class="noart" viewBox="0 0 48 48" aria-hidden="true">${back}${artist ? PERSON : NOTE}</svg>`;
}

// (`under`: what is said under its title, when not its artist; its link is the song's own.)
function songRow(s, under) {
  const link = playLink(s);
  const art = s.art ? `<img src="${escape(s.art)}" alt="" referrerpolicy="no-referrer">` : noArt(s.t, false);
  const words = `<span class="t">${escape(s.t)}</span>${(under ?? s.a) ? `<span class="a">${escape(under ?? s.a)}</span>` : ""}`;
  return `<li>${art}<span class="w">${words}</span>${link ? `<a class="play" href="${escape(link)}" aria-label="${escape(`Play ${s.t} in noobify`)}">Play</a>` : ""}</li>`;
}

function statsBody(c) {
  const parts = [];
  const f = c.figures || {};
  const figs = [];
  if (f.hours !== undefined) figs.push([hoursSaid(f.hours), "hours"]);
  if (f.plays !== undefined) figs.push([grouped(f.plays), f.plays === 1 ? "play" : "plays"]);
  if (f.streak !== undefined) figs.push([grouped(f.streak), "day streak"]);
  if (figs.length) parts.push(`<div class="figs">${figs.map(([n, u]) => `<div class="fig"><b>${escape(n)}</b><span>${u}</span></div>`).join("")}</div>`);
  if (c.rhythm) {
    const most = Math.max(1, ...c.rhythm.hours);
    const bars = c.rhythm.hours.map((h, i) => `<rect x="${i * 10 + 1}" y="${40 - Math.max(2, (h / most) * 40)}" width="8" height="${Math.max(2, (h / most) * 40)}" rx="2" fill="${i === c.rhythm.peak ? MIDNIGHT.accent : "#3a3c44"}"/>`).join("");
    parts.push(`<h2>Listening rhythm</h2><div class="rhythm"><b>${escape(c.rhythm.who)}</b><span>Peak ${hourName(c.rhythm.peak)}</span><svg viewBox="0 0 240 40" preserveAspectRatio="none" aria-hidden="true">${bars}</svg></div>`);
  }
  if (c.artists) parts.push(`<h2>Top artists</h2><ol class="artists">${c.artists.map((a) => `<li>${a.art ? `<img src="${escape(a.art)}" alt="" referrerpolicy="no-referrer">` : noArt(a.t, true)}<span>${escape(a.t)}</span></li>`).join("")}</ol>`);
  if (c.songs) parts.push(`<h2>Top songs</h2><ol class="songs">${c.songs.map((x) => songRow(x)).join("")}</ol>`);
  if (c.album) parts.push(`<h2>Top album</h2><ol class="songs">${songRow(c.album)}</ol>`);
  if (c.repeat) parts.push(`<h2>On repeat</h2><ol class="songs">${songRow(c.repeat, `${c.repeat.a ? `${c.repeat.a} · ` : ""}${c.repeat.times}× on ${c.repeat.day}`)}</ol>`);
  if (c.sources) parts.push(`<h2>Played from</h2><p class="said">${c.sources.map(([p, n]) => `<span class="nb">${n}% ${escape(p)}</span>`).join(" · ")}</p>`);
  if (c.sound) {
    const colours = [MIDNIGHT.accent, MIDNIGHT.accent2, MIDNIGHT.dim];
    parts.push(`<h2>Their sound</h2><ul class="sound">${c.sound.map(([name, n], i) => `<li><span>${escape(name)}</span>${bar(n, colours[i % 3])}<em>${n}%</em></li>`).join("")}</ul>${c.styles ? `<p class="quiet">${c.styles.map(escape).join(" · ")}</p>` : ""}`);
  }
  return parts.join("\n");
}

function recapBody(c) {
  const parts = [];
  const figs = [];
  if (c.minutes) figs.push([c.minutes >= 120 ? `${Math.round(c.minutes / 6) / 10}` : String(c.minutes), c.minutes >= 120 ? "hours" : c.minutes === 1 ? "minute" : "minutes"]);
  if (c.plays !== undefined) figs.push([grouped(c.plays), c.plays === 1 ? "song" : "songs"]);
  if (c.people) figs.push([grouped(c.people), c.people === 1 ? "listener" : "listeners"]);
  if (c.reactions) figs.push([grouped(c.reactions), c.reactions === 1 ? "reaction" : "reactions"]);
  if (figs.length) parts.push(`<div class="figs">${figs.slice(0, 3).map(([n, u]) => `<div class="fig"><b>${escape(n)}</b><span>${u}</span></div>`).join("")}</div>`);
  if (c.styles) {
    const colours = [MIDNIGHT.accent, MIDNIGHT.accent2, MIDNIGHT.dim];
    parts.push(`<h2>The sound of the night</h2><ul class="sound">${c.styles.map(([name, n], i) => `<li><span>${escape(name)}</span>${bar(n, colours[i % 3])}<em>${n}%</em></li>`).join("")}</ul>`);
  }
  if (c.songs) parts.push(`<h2>Songs of the night</h2><ol class="songs">${c.songs.map((x) => songRow(x)).join("")}</ol>`);
  if (c.artists) parts.push(`<h2>Played most</h2><p class="said">${c.artists.map(([a, n]) => `<span class="nb">${escape(a)} (${n})</span>`).join(" · ")}</p>`);
  return parts.join("\n");
}

// What the page and its unfurl are called, and say. A stats card's: its title, and
// its sharer's name only when they chose to be named. A recap's: never anyone's but
// the sharer's.
export function heading(kind, c) {
  if (kind === "stats") {
    // ("This week" → "Alex's week", "2026 in music" → "Alex's 2026 in music".)
    const title = c.name ? `${c.name}'s ${c.title === "All-time" ? "all-time listening" : c.title.replace(/^This /, "")}` : c.title;
    const bits = [];
    if (c.figures && c.figures.hours !== undefined) bits.push(`${hoursSaid(c.figures.hours)} hours`);
    if (c.figures && c.figures.plays !== undefined) bits.push(`${grouped(c.figures.plays)} plays`);
    if (c.rhythm) bits.push(c.rhythm.who);
    if (c.artists && c.artists[0]) bits.push(`top artist ${c.artists[0].t}`);
    return { title, line: bits.length ? `${bits.join(" · ")}.` : "Listening stats from noobify." };
  }
  const title = c.by ? `${c.by}'s listening party` : "A listening party";
  const bits = [];
  if (c.plays !== undefined) bits.push(`${grouped(c.plays)} songs`);
  if (c.people) bits.push(`${grouped(c.people)} listeners`);
  if (c.styles && c.styles[0]) bits.push(`mostly ${c.styles[0][0]}`);
  return { title, line: bits.length ? `${bits.join(" · ")}.` : "A listening party on noobify." };
}

// The page's look: Midnight (see `MIDNIGHT`). Everything is in this one sheet, sent
// with the page's own nonce: nothing else styles it.
const look = () => `:root{--bg:${MIDNIGHT.bg};--line:${MIDNIGHT.border};--hover:${MIDNIGHT.hover};--text:${MIDNIGHT.text};--dim:${MIDNIGHT.dim};--accent:${MIDNIGHT.accent};--accent2:${MIDNIGHT.accent2}}
*{box-sizing:border-box}html,body{margin:0}
body{background:var(--bg);color:var(--text);font:16px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;-webkit-font-smoothing:antialiased}
.wrap{max-width:480px;margin:0 auto;padding:24px 16px 32px}
.card{background:var(--bg);border:1px solid var(--line);border-radius:16px;padding:22px 20px 18px}
.brand{display:inline-flex;align-items:center;gap:8px;color:var(--text);text-decoration:none;font-weight:700;font-size:15px;min-height:44px}
.brand svg{width:22px;height:22px;flex:none}
.eyebrow{color:var(--accent2);font-weight:600;font-size:13px;letter-spacing:.06em;text-transform:uppercase;margin:8px 0 0}
h1{font-size:28px;line-height:1.2;margin:4px 0 2px;overflow-wrap:anywhere}
.sub{color:var(--dim);margin:0 0 14px;overflow-wrap:anywhere}
h2{font-size:14px;color:var(--dim);margin:18px 0 8px;font-weight:700}
.figs{display:flex;flex-wrap:wrap;gap:8px}.fig{flex:1 1 0;min-width:max-content;background:var(--hover);border-radius:12px;padding:10px 12px}
.fig b{display:block;font-size:clamp(18px,5.4vw,24px);font-variant-numeric:tabular-nums;white-space:nowrap}.fig span{color:var(--dim);font-size:14px}
.rhythm b{font-size:19px}.rhythm span{color:var(--dim);font-size:14px;margin-left:8px}.rhythm svg{display:block;width:100%;height:56px;margin-top:8px}
ol,ul{list-style:none;padding:0;margin:0}
.artists{display:flex;gap:10px;justify-content:center}.artists li{flex:1 1 0;min-width:0;max-width:calc((100% - 20px) / 2);text-align:center;font-size:13px;line-height:1.35;overflow-wrap:break-word}
.artists img{display:block;width:100%;max-width:120px;aspect-ratio:1;border-radius:50%;object-fit:cover;background:var(--hover);margin:0 auto 6px}.artists .noart{display:block;width:100%;max-width:120px;height:auto;aspect-ratio:1;margin:0 auto 6px}
.songs li{display:flex;gap:12px;align-items:center;padding:6px 0}
.songs img{flex:none;width:48px;height:48px;border-radius:8px;object-fit:cover;background:var(--hover)}.songs .noart{flex:none;width:48px;height:48px}
.songs .w{flex:1;min-width:0}.songs .t{display:block;font-weight:600;overflow-wrap:anywhere}.songs .a{display:block;color:var(--dim);font-size:14px;overflow-wrap:anywhere}
.play{flex:none;color:var(--accent2);font-weight:600;font-size:14px;text-decoration:none;padding:10px 4px;min-height:44px;display:flex;align-items:center}
.said{margin:0}.nb{display:inline-block;max-width:100%;overflow-wrap:anywhere}.quiet{color:var(--dim);font-size:14px;margin:8px 0 0}
.sound li{display:flex;gap:10px;align-items:center;padding:3px 0}.sound span{width:42%;overflow-wrap:anywhere}.sound .bar{flex:1;height:8px}.sound em{font-style:normal;color:var(--dim);width:3.2em;text-align:right}
.cta{display:flex;justify-content:center;align-items:center;margin:20px 0 0;padding:13px 16px;border-radius:999px;background:var(--accent);color:#000;font-weight:700;text-decoration:none;min-height:44px}
footer{color:var(--dim);font-size:13px;text-align:center;margin:16px 8px 0}`;

// The page's rules for the browser: nothing runs on it, its styles are its own sheet
// alone (matched by SHA-256 hash instead of a per-request nonce), and pictures come only
// from the places songs come from (its logo is drawn in it: see `MARK`).
let _cardStyleHashPromise = null;
export function cardStyleHash() {
  if (!_cardStyleHashPromise) {
    _cardStyleHashPromise = styleHashOf(`\n${look()}\n`);
  }
  return _cardStyleHashPromise;
}

export function policy(styleHash) {
  const images = [...COVER_DOMAINS.flatMap((d) => [`https://${d}`, `https://*.${d}`])].join(" ");
  return `default-src 'none'; img-src ${images}; style-src '${styleHash}'; script-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`;
}

export async function cardPage(request, env, url, under, id) {
  const c = await kept(env, id);
  // (A card's link is under its own kind's letter: the other's is no page.)
  if (!c || KINDS[c.kind] !== under) return Response.redirect(GET, 302);
  const card = c.card;
  const { title, line } = heading(c.kind, card);
  const art = (card.album && card.album.art) || (card.artists && (card.artists.find((a) => a.art) || {}).art) || (card.songs && (card.songs.find((s) => s.art) || {}).art) || LOGO;
  const styleHash = await cardStyleHash();
  const cta = funnel(env);
  const page = new URL(`/${under}/${id}`, url).href;
  const eyebrow = c.kind === "stats" ? (card.since ? `Listening since ${card.since}` : "Listening stats") : card.day ? `A listening party · ${card.day}` : "A listening party";
  const body = c.kind === "stats" ? statsBody(card) : recapBody(card);
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer"><meta name="robots" content="noindex">
<title>${escape(title)} · noobify</title>
<meta name="description" content="${escape(line)}">
<meta property="og:site_name" content="noobify">
<meta property="og:type" content="website">
<meta property="og:url" content="${escape(page)}">
<meta property="og:title" content="${escape(title)}">
<meta property="og:description" content="${escape(line)}">
<meta property="og:image" content="${escape(art)}">
<meta name="twitter:card" content="summary">
<meta name="twitter:title" content="${escape(title)}">
<meta name="twitter:description" content="${escape(line)}">
<meta name="theme-color" content="${MIDNIGHT.bg}">
<style>
${look()}
</style></head><body>
<div class="wrap">
<main class="card">
<a class="brand" href="${GET}">${MARK}noobify</a>
<p class="eyebrow">${escape(eyebrow)}</p>
<h1>${escape(title)}</h1>
<p class="sub">${escape(line)}</p>
${body}
<a class="cta" href="${escape(cta.href)}">${escape(cta.words)}</a>
</main>
<footer>Shared from noobify, the free music player for Windows, macOS and Linux. This link is unlisted and stops working ${inTime(c.expires_at - Date.now() / 1000)}, or sooner if its sharer deletes it.</footer>
</div>
</body></html>`;
  const isCacheableMethod = request.method === "GET" || request.method === "HEAD";
  return new Response(html, {
    headers: {
      "content-type": "text/html; charset=utf-8",
      "cache-control": isCacheableMethod ? SHARE_PAGE_CACHE_CONTROL : "no-store",
      "content-security-policy": policy(styleHash),
      "x-content-type-options": "nosniff",
      "x-frame-options": "DENY",
      "referrer-policy": "no-referrer",
      "x-robots-tag": "noindex",
    },
  });
}
