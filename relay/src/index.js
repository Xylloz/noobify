// noobify's listen-along relay.
//
// A listener who shares their song on Discord opens a room (a random id, in the Join
// secret Discord hands their friends) as its host, with a key only they know. Each
// friend who clicks Join connects to the same room and is sent what the host is
// playing, then every change: another song, a pause, a seek. The host is told how
// many are listening, which Discord shows as the party's size. A friend may ask the
// host for something (play, pause, a jump, next, back, another song): the ask goes to
// the host alone, whose noobify does it and tells the room as for any change.
//
// Listening along is opt-in on both sides. The room's door (its id here) is public:
// it is in the link on the host's Discord status, and anyone may knock there, by
// name, for the host to let in or not. The name is only what the knock says: nothing
// here can vouch for it, and noobify shows it as said. A knock let in is handed a
// token of its own, which lets that one listener in and no one else, and which the
// host can take back (`remove`): that listener is put out and can't come back on it.
// A room an older host opened has a token of the room's besides, which its Discord
// invites carried: it still lets in whoever holds it.
//
// The host's noobify keeps the party's list of who is in it: each listener says who they
// are once (a name and a small picture, from their own noobify) in a "hello" ask, and the
// relay tells the host when one of them leaves, and stamps each ask with who made it, so
// one listener can't speak as another. The host hands the pictures on to the room once
// (see "faces"); they are never kept here. A member may say something to one other,
// and to them alone (their listening stats, asked of their own noobify: see `pass`).
//
// A party outlives its host leaving. A host that goes (Leave, closing noobify, or its
// connection gone for longer than a reconnect takes) hands the room to the member who
// has been in it longest, as the host's noobify ranks them ("heirs"): the relay gives
// that listener a new key, which makes them the room's host. The room's door, tokens
// and everyone in it stay as they were. A host that only dropped (asleep, its Wi-Fi
// gone) keeps its room all the same: its own key takes the room back whenever it
// returns, and the one standing in for it is told so (`back`) and listens along again.
// Only a host that leaves on purpose (Leave) gives its room away for good, to the one
// it is handed to. Older noobifys take no part: an older host is never replaced, and
// an older listener is never made host.
//
// What a room keeps (its host's key, its tokens) is kept only while the party lasts.
// It is over the moment its host ends it, or the moment the last one in it leaves (on
// purpose: Leave, End party, noobify closed). Its host is one of those in it: a host
// alone in its room (waiting on a friend to come, music playing or not) keeps it open.
// Only one that dropped (a crash, its Wi-Fi gone) is still counted in, for `EMPTY_MS`
// from then, so a blip doesn't end a party nobody else is left in: back in time, it is
// all as it was. A room with listeners but no host for `IDLE_MS` is over too. An ended
// room is never opened again, by anyone: it is wiped, and only that it ended is kept,
// for `ENDED_MS`, so old invites (and an older host coming back to it) are told so.
// The song (which names who is in the party) is kept in storage only while it must:
// never once the host has been gone past `GRACE_MS`. Nothing is kept of anyone's
// address: what limits how often one address may open rooms or knock is Cloudflare's
// own counting (see wrangler.toml).
//
// What says who someone is (the host's key, a token, a knock's name) comes in the
// connection's headers, never its address, which logs and proxies keep. Older noobifys
// send it in the address, which is still taken from them.
//
// A party's invite link ("/p/<door>?k=<pass>", see page.js) carries a pass its host's
// noobify made, which friends' noobifys knock with (`X-Noobify-Pass`, a header only).
// The relay can't tell a good one from a bad one: it keeps nothing of it, and only hands
// it on to the host with the knock, whose noobify lets the knock in at once if it is
// its party's (and the party lets its link in straight), or asks as for any other.
//
// The party's page shows what it plays now, read from its room (`look`), which says
// nothing of who is in it but its host's name and how many, and nothing that lets
// anyone in.

import { createList, readList, deleteList, listPage } from "./lists.js";
import { sync } from "./sync.js";
import { createCard, readCard, deleteCard, cardPage, coverOf } from "./cards.js";
import { playPage, sharedPage, partyPage, GET } from "./page.js";
import { clean } from "./clean.js";
import { discord } from "./discord.js";
import { releasesPage } from "./releases.js";
import { feedback } from "./feedback.js";
import { manifestFile, tally, statsRoute, isPreviewBot, hasNoStats } from "./stats.js";
export { StatsCounter, isPreviewBot } from "./stats.js";
import { routePublicRoom } from "./public_room.js";
import { routeLiveHandoff } from "./live_handoff.js";
export { PublicRoom } from "./public_room.js";
import { routeDirectory } from "./directory.js";
export { Directory } from "./directory.js";
import { routeMatchmaker } from "./matchmaker.js";
export { Matchmaker } from "./matchmaker.js";
import { routeRadio } from "./house_radio.js";
import { checkV060Ready, jsonResponse } from "./auth_utils.js";


const ROOM_ID = /^[A-Za-z0-9_-]{16,40}$/;
const KEY = /^[A-Za-z0-9_-]{16,64}$/;
// An invite link's pass (noobify makes one of 24).
const PASS = /^[A-Za-z0-9_-]{16,64}$/;
// Discord's parties hold ten: the host and nine friends.
const MOST_LISTENERS = 9;
// (noobify keeps what it sends within 8 KB. Older ones could send a little more: a
// 0.4.5 listener's hello with its largest picture, or its host handing that picture on,
// which went a few hundred bytes over and was closed for it, again on every reconnect.)
const MOST_BYTES = 12 * 1024;
// A host says something when the song changes, pauses or jumps: a few a second at most.
// What only says how things are now (the song, who is next in line, the pictures) is
// dropped past this, and the host told so (`slow`), to say the latest again in a moment.
// Its answers to knocks and its leaving or ending the party are never dropped: there
// are only ever a few of them, and each counts.
const MOST_PER_10S = 30;
// A listener asks for something now and then; a burst of skips at most.
const MOST_ASKS_PER_10S = 15;
// Knocks waiting on the host at once, and how long one waits for an answer before it
// is turned away (noobify gives up after three minutes).
const MOST_KNOCKS = 5;
const KNOCK_MS = 190_000;
// How long a host that says it hears knocks (`X-Noobify-Acks`) has to say it heard one:
// one that doesn't is taken to be unreachable (frozen, or its power gone, its
// connection not yet seen to be), and the knock is told so rather than left waiting.
const HEARD_MS = 15_000;
// Tokens handed to knocks let in, at most, over a party's life.
const MOST_MEMBERS = 64;
const NAME = (s) => clean(s, 64);
// A party's own name, as its host gives it (`{"title": …}`, and in what it plays,
// `now.party.title`): one line, trimmed, 48 characters at most, nothing invisible in it
// (the same as noobify's `along::clean_title`). Empty: it has none.
export const TITLE = (s) => (typeof s === "string" ? clean(s, 48) : "");
const ASKS = new Set(["play", "pause", "seek", "next", "prev", "song", "queue", "hello", "move", "drop", "more"]);
// Who a listener is, as their noobify names itself in its asks (random, its own).
const BY = /^[A-Za-z0-9_-]{6,40}$/;
// Reactions (a heart, an emoji) anyone in a party sends, handed on to everyone else in
// it, nothing of them kept: how many each may send, in any second and in any five (as
// noobify holds itself to); past that they are dropped, and nobody is told. Each is a
// word (`heart`, `fire`…), which noobify draws, or passes over when it doesn't know it.
const REACT_BURST = 8;
const REACT_MOST = 20;
const REACT_MS = 5_000;
const REACT_WORD = /^[a-z]{1,12}$/;
// The song a reaction was sent on (`song`: as noobify's party recap names it), handed
// on with it as it came if it is text this long at most; else the reaction goes without.
const REACT_SONG_MOST = 512;

// Who a listener is to the others in the party: a hash of the id they ask by (see
// `publicId`), which can't be used to speak as them. The host is "host".
const MEMBER = /^[0-9a-f]{12}$/;
// A member's word to another (`pass`): their stats, asked and answered. A few KB.
const MOST_PASS_BYTES = 6 * 1024;

// Whether `v` is a plain object (not a list, not null).
const isObject = (v) => typeof v === "object" && v !== null && !Array.isArray(v);
// How long a host that dropped has to come back before the party is handed on: enough
// for a reconnect (noobify tries again within a second, then after longer and longer waits).
const GRACE_MS = 20_000;
// How long a listener made host has to come in as one before the next in line is.
const TAKE_OVER_MS = 15_000;
// A room with no host this long is over: everyone in it is told, and it is wiped.
const IDLE_MS = 10 * 60_000;
// How long one who dropped (rather than left) is still counted in the room, for it to
// come back to: a reconnect, or noobify started again after a crash. (`EMPTY_MS` in the
// Worker's settings shortens it, for tests.)
const EMPTY_MS = 75_000;
// How long an ended room says it ended, before even that is forgotten.
const ENDED_MS = 7 * 24 * 3600_000;

// Where releases are kept (release.sh puts them there): `DOWNLOAD_BASE` in the Worker's
// settings, or this.
const DOWNLOADS = "https://downloads.noobify.xyz";

// The base the setup program is looked for under, with no slash after it: only an
// https address with nothing but a path, or the one above.
export function downloadBase(env) {
  const set = env && typeof env.DOWNLOAD_BASE === "string" ? env.DOWNLOAD_BASE.trim().replace(/\/+$/, "") : "";
  try {
    const url = new URL(set);
    if (url.protocol === "https:" && !url.username && !url.password && !url.search && !url.hash && url.href.replace(/\/+$/, "") === set) return set;
  } catch {}
  return DOWNLOADS;
}

// A version's place among the others, as noobify reckons it (`order` in
// src/update.rs): a hotfix (a fourth number) after its version, an experimental one
// (0.5.0-beta.7) before it. Null for anything that isn't a version.
export function order(version) {
  const m = typeof version === "string" ? /^(\d{1,9})\.(\d{1,9})\.(\d{1,9})(?:\.(\d{1,9}))?(?:-beta\.(\d{1,9}))?$/.exec(version) : null;
  return m ? [+m[1], +m[2], +m[3], +(m[4] || 0), m[5] === undefined ? Infinity : +m[5]] : null;
}
export function newer(a, b) {
  const [x, y] = [order(a), order(b)];
  for (let i = 0; x && y && i < x.length; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
}

// The setup program a manifest (latest.json, see release.sh) names, if it is exactly
// where that version's is kept under `base`: <base>/v<version>/Noobify-<version>-setup.exe.
// Anything else (another site, plain http, a path of its own) is nothing, so "/download"
// never sends anyone anywhere but to noobify's own downloads.
export function setupFrom(manifest, base) {
  if (!manifest || typeof manifest !== "object" || !order(manifest.version) || typeof manifest.url !== "string") return null;
  const wanted = `${base}/v${manifest.version}/Noobify-${manifest.version}-setup.exe`;
  if (manifest.url !== wanted) return null;
  try {
    const [url, home] = [new URL(wanted), new URL(base)];
    return url.protocol === "https:" && url.origin === home.origin && url.href === wanted ? wanted : null;
  } catch {
    return null;
  }
}

// One manifest: what it holds, "none" when there isn't one (a 404: no version of that
// kind is out yet), or null when it couldn't be asked for or isn't one. A good answer
// is kept a minute and a 404 ten seconds; a failure of the downloads' own isn't kept,
// so the link works again as soon as they do.
export const MANIFEST_KEPT = { cacheTtlByStatus: { "200-299": 60, 404: 10, "500-599": 0 }, cacheEverything: true };
async function manifestAt(url) {
  try {
    const answer = await fetch(url, { headers: { "user-agent": "noobify-relay", accept: "application/json" }, cf: MANIFEST_KEPT });
    if (answer.status === 404) return "none";
    return answer.ok ? await answer.json() : null;
  } catch {
    return null;
  }
}

const sorry = (status, text) => new Response(text, { status, headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store", "retry-after": "60" } });

// "/download": the newest setup program itself, so a link can start the download in
// one click. Which one: `DOWNLOAD` "experimental" takes the newest version at all,
// experimental ones (0.5.0-beta.7) included, while they are better than the last
// stable one; anything else, the newest stable one. It is read from the manifests
// noobify itself updates from (latest.json and latest-experimental.json under
// `downloadBase`), kept for a minute. With no manifest to be had the answer is a 503;
// with one that names anything but that version's setup program under the base, a 502.
// Neither sends anyone anywhere. Only GET and HEAD are answered (anything else is a
// 405), and only a GET is counted: never a HEAD, another Worker's ask (as in
// `manifestFile`), or a link-preview bot or crawler (`isPreviewBot`), which still gets
// the redirect so embeds and link checks keep working.
async function download(request, env, ctx) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("GET or HEAD only\n", { status: 405, headers: { allow: "GET, HEAD", "cache-control": "no-store" } });
  }
  const base = downloadBase(env);
  const [stable, early] = await Promise.all([manifestAt(`${base}/latest.json`), env.DOWNLOAD === "experimental" ? manifestAt(`${base}/latest-experimental.json`) : "none"]);
  const found = [stable, early].filter((m) => m && m !== "none");
  if (!found.length) {
    return sorry(503, "noobify's download can't be reached right now. Try again in a minute, or see https://noobify.xyz/\n");
  }
  const setups = found.map((m) => ({ version: m.version, url: setupFrom(m, base) })).filter((s) => s.url);
  if (!setups.length) {
    return sorry(502, "noobify's download isn't where it should be right now. Try again in a minute, or see https://noobify.xyz/\n");
  }
  const newest = setups.reduce((a, b) => (newer(b.version, a.version) ? b : a));
  // (Counted after the answer, see stats.js.)
  if (request.method === "GET" && !request.headers.get("cf-worker") && !isPreviewBot(request.headers.get("user-agent")) && !hasNoStats(request)) {
    tally(env, ctx, "download", { version: newest.version });
  }
  return new Response(null, { status: 302, headers: { location: newest.url, "cache-control": "public, max-age=60" } });
}
export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    // The update checks' manifests, when the relay is routed in front of them at
    // noobify's downloads (see wrangler.toml and stats.js).
    if (url.pathname === "/latest.json" || url.pathname === "/latest-experimental.json") {
      return await manifestFile(request, env, ctx, url.pathname.slice(1), downloadBase(env));
    }
    // The feedback form (see feedback.js).
    if (url.pathname === "/api/feedback") {
      return await feedback(request, env);
    }
    // Today's numbers, for the owner alone (see stats.js).
    if (url.pathname === "/api/stats" || url.pathname === "/api/stats/sync") {
      return await statsRoute(request, env, url.pathname);
    }
    if (url.pathname === "/play") {
      // (At a party's door, what it plays now.)
      const door = url.searchParams.get("d") || "";
      return await playPage(url, ROOM_ID.test(door) ? await look(env, door) : null);
    }
    const party = url.pathname.match(/^\/p\/([^/]+)\/?$/);
    if (party) {
      return await partyPage(url, party[1], ROOM_ID.test(party[1]) ? await look(env, party[1]) : null);
    }
    if (url.pathname === "/song") {
      return await sharedPage(url);
    }
    // Shared playlists (see lists.js).
    if (url.pathname === "/api/lists" || url.pathname === "/api/lists/") {
      return request.method === "POST" ? await createList(request, env, url) : new Response("POST only\n", { status: 405 });
    }
    const list = url.pathname.match(/^\/api\/lists\/([^/]+)$/);
    if (list) {
      if (request.method === "DELETE") return await deleteList(request, env, list[1]);
      if (request.method === "GET" || request.method === "HEAD") return await readList(env, list[1]);
      return new Response("GET, HEAD or DELETE only\n", { status: 405, headers: { allow: "GET, HEAD, DELETE" } });
    }
    // A library synced to a phone, end-to-end encrypted (see sync.js).
    const synced = url.pathname.match(/^\/api\/sync\/([^/]+)$/);
    if (synced) {
      return await sync(request, env, synced[1]);
    }
    const listed = url.pathname.match(/^\/l\/([^/]+)\/?$/);
    if (listed) {
      return await listPage(request, env, url, listed[1]);
    }
    // Shared stats cards and party recaps (see cards.js).
    if (url.pathname === "/api/cards" || url.pathname === "/api/cards/") {
      return request.method === "POST" ? await createCard(request, env, url) : new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    const shared = url.pathname.match(/^\/api\/cards\/([^/]+)$/);
    if (shared) {
      if (request.method === "DELETE") return await deleteCard(request, env, shared[1]);
      if (request.method === "GET" || request.method === "HEAD") return await readCard(env, shared[1]);
      return new Response("GET, HEAD or DELETE only\n", { status: 405, headers: { allow: "GET, HEAD, DELETE" } });
    }
    const carded = url.pathname.match(/^\/c\/([^/]+)\/?$/);
    if (carded) {
      return await cardPage(request, env, url, "c", carded[1]);
    }
    const recapped = url.pathname.match(/^\/r\/([^/]+)\/?$/);
    if (recapped) {
      return await cardPage(request, env, url, "r", recapped[1]);
    }
    if (url.pathname === "/download") {
      return download(request, env, ctx);
    }
    if (url.pathname === "/get") {
      return Response.redirect(GET, 302);
    }
    // Every version that is out, as a page (see releases.js).
    if (url.pathname === "/releases" || url.pathname === "/releases/") {
      return await releasesPage(request, { base: downloadBase(env), kept: MANIFEST_KEPT, setupFrom, newer, order });
    }
    if (url.pathname.startsWith("/discord/")) {
      return await discord(request, env, url);
    }
    if (env && env.PUBLIC_ROOMS_ENABLED === "1") {
      // One readiness gate for all v0.6.0 public routes (except /api/radio which has its own
      // placeholder-manifest gate): fail closed with 503 if any binding or secret (< 32 chars) is missing.
      const isV060Path =
        url.pathname === "/api/rooms" ||
        url.pathname === "/api/rooms/" ||
        url.pathname.startsWith("/api/rooms/") ||
        url.pathname.startsWith("/api/match/") ||
        url.pathname === "/api/live/handoff" ||
        url.pathname === "/api/admin/chat-kill" ||
        url.pathname === "/api/admin/room-review";
      if (isV060Path) {
        const ready = checkV060Ready(env);
        if (!ready.ok) {
          return jsonResponse({ error: ready.reason }, 503);
        }
      }
      const dir = await routeDirectory(request, env, ctx, url);
      if (dir) return dir;
      const mm = await routeMatchmaker(request, env, url);
      if (mm) return mm;
      const rad = await routeRadio(request, env, url);
      if (rad) return rad;
      const pub = await routePublicRoom(request, env, url);
      if (pub) return pub;
      const live = await routeLiveHandoff(request, env, url);
      if (live) return live;
    }
    const match = url.pathname.match(/^\/room\/([^/]+)$/);
    if (!match) {
      return new Response("noobify listen-along relay\n", { status: url.pathname === "/" ? 200 : 404 });
    }
    if (!ROOM_ID.test(match[1])) {
      return new Response("bad room\n", { status: 400 });
    }
    if (request.headers.get("Upgrade") !== "websocket") {
      return new Response("websocket only\n", { status: 426 });
    }
    return env.ROOMS.get(env.ROOMS.idFromName(match[1])).fetch(request);
  },
};

// What the party at `door` plays now, as its page shows it (see `Room.look`); null when
// the room can't be asked.
async function look(env, door) {
  try {
    const answer = await env.ROOMS.get(env.ROOMS.idFromName(door)).fetch("https://room/look");
    return answer.ok ? await answer.json() : null;
  } catch {
    return null;
  }
}

// What a connection says of who it is: in its header (noobify now), or in its address
// (older ones).
function said(request, url, header, query) {
  const h = request.headers.get(header);
  if (h !== null) {
    try {
      return decodeURIComponent(h);
    } catch {
      return "";
    }
  }
  return url.searchParams.get(query) || "";
}

// A knock turned away, saying why in a header as well as its status (see `fetch`).
function refused(status, why) {
  return new Response(why + "\n", { status, headers: { "X-Noobify-Why": why } });
}

// A random token or key, as a URL takes it.
// Who a listener is to the rest of the party, from the id they ask by: as noobify reckons
// it (`along::public_id`), and no use for asking as them.
async function publicId(by) {
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode("noobify member " + by)));
  return [...hash.slice(0, 6)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function randomKey(len) {
  return [...crypto.getRandomValues(new Uint8Array(len))].map((b) => "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"[b & 63]).join("");
}

export class Room {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    // Survives the room sleeping between messages (hibernation): the host's key is in
    // storage, the song in each socket's attachment.
    this.now = null;
    // The reactions each connection sent lately, and when (only while the room is
    // awake: one asleep has had nothing from anyone for longer than they are counted).
    this.reacted = new WeakMap();
  }

  // Whether the address this came from may do `what` again now (Cloudflare's rate
  // limits, by address, which it counts and forgets on its own: nothing of it is kept
  // here). Without them set up (a test, `wrangler dev` without them), it may.
  async allowed(what, request) {
    const limit = this.env[what];
    const from = request.headers.get("CF-Connecting-IP");
    if (!limit || !from) {
      return true;
    }
    try {
      return (await limit.limit({ key: from })).success;
    } catch {
      return true;
    }
  }

  async fetch(request) {
    const url = new URL(request.url);
    // (Only from this worker's own `look`: a connection from outside is to /room/<door>.)
    if (url.pathname === "/look") {
      return Response.json(await this.look());
    }
    const role = url.searchParams.get("as");
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    const ended = await this.state.storage.get("ended");
    if (ended === true) {
      // (A room an older relay ended, which it kept for good: wiped now, the end kept
      // only as long as any other's.)
      await this.wipe();
    }
    // Over, for good: noobify says the party ended, to a listener and a host alike. (An
    // older host, whose room was its own for as long as it ran, only tries again now
    // and then, and its friends' invites say the party ended.)
    if (ended) {
      return new Response("this party has ended\n", { status: 410 });
    }
    if (role === "host") {
      const key = said(request, url, "X-Noobify-Key", "key");
      if (!KEY.test(key)) {
        return new Response("bad key\n", { status: 400 });
      }
      const kept = await this.state.storage.get("key");
      const owner = await this.state.storage.get("owner");
      // The room's own host, back after it was handed on in its absence: its again.
      const back = kept && kept !== key && owner === key;
      if (kept && kept !== key && !back) {
        return new Response("not this room's host\n", { status: 403 });
      }
      if (!kept) {
        if (!(await this.allowed("OPENS", request))) {
          return new Response("too many rooms\n", { status: 429 });
        }
        await this.state.storage.put("key", key);
        await this.state.storage.put("owner", key);
      } else if (back) {
        await this.state.storage.put("key", key);
      } else if (await this.state.storage.get("handing")) {
        // The one a host left the party to, in: the room is theirs now.
        await this.state.storage.put("owner", key);
        await this.state.storage.delete("handing");
      }
      // A room's own token, which an older host's invites carry. noobify now asks for
      // none (`X-Noobify-Members`): its room lets in only those it let in.
      const members = request.headers.get("X-Noobify-Members") === "1";
      const asked = members ? "" : said(request, url, "X-Noobify-Token", "token");
      if (!kept && ROOM_ID.test(asked)) {
        await this.state.storage.put("token", asked);
      }
      // A host that comes back replaces its old connection; the one standing in for a
      // host that is back is told so.
      for (const old of this.state.getWebSockets("host")) {
        old.serializeAttachment({ role: "host", replaced: true });
        try {
          if (back) old.send(JSON.stringify({ back: true }));
        } catch {}
        old.close(back ? 4005 : 4000, back ? "the host is back" : "replaced");
      }
      // Back in time (or the one handed the room, in): nothing to hand on.
      await this.state.storage.delete(["gone", "promoteAt", "taking"]);
      await this.back("host");
      // (Whoever was made host before may be again, another time.)
      for (const l of this.state.getWebSockets("listener")) {
        const seen = l.deserializeAttachment() || {};
        if (seen.tried) l.serializeAttachment({ ...seen, tried: undefined });
      }
      this.state.acceptWebSocket(server, ["host"]);
      server.serializeAttachment({ role: "host", sent: [], acks: request.headers.get("X-Noobify-Acks") === "1" });
      await this.schedule();
      // Who is listening, for a host coming back to its room: anyone who left while it
      // was away is no longer in its list.
      // (`reacts`, `likes`: this relay hands reactions and likes on; noobify sends none to
      // one that doesn't say so.)
      server.send(JSON.stringify({ listeners: this.listeners(), here: this.here(), reacts: true, likes: true }));
    } else if (role === "listener") {
      // A token handed to a knock let in, or the room's own (an older host's). A room
      // with neither lets nobody in: there is no room yet (or no more), and the oldest
      // noobifys' rooms, whose id was their only secret, are no longer taken.
      const token = said(request, url, "X-Noobify-Token", "token");
      const shared = await this.state.storage.get("token");
      const mine = ROOM_ID.test(token) && (await this.state.storage.get("m:" + token));
      if (!mine && !(shared && token === shared)) {
        return new Response("not let in\n", { status: 403 });
      }
      // A listener coming back says who they are (`by`, as their hello will): the
      // connection they left behind, which may not have been seen to close yet, gives
      // way to this one, so they aren't turned away from a room they are counted in.
      const by = said(request, url, "X-Noobify-By", "by");
      if (BY.test(by) && (await this.state.storage.get("x:" + by))) {
        return new Response("not let in\n", { status: 403 });
      }
      // A token handed to one knock is that one listener's: once they have said who they
      // are on it, nobody else comes in on it.
      if (mine && !(await this.bind(token, BY.test(by) ? by : null))) {
        return new Response("not let in\n", { status: 403 });
      }
      const was = BY.test(by) ? this.replace(by) : null;
      if (mine) this.replaceTok(token);
      if (this.listeners() >= MOST_LISTENERS) {
        return new Response("room is full\n", { status: 429 });
      }
      this.state.acceptWebSocket(server, ["listener"]);
      await this.back("l:" + token);
      // (When they came, for who is next in line once the host's own ranking is gone: one
      // back on a new connection keeps their place, and their place in the host's line.
      // `tok`: what let them in, to take back should the host put them out.)
      server.serializeAttachment({ role: "listener", tok: token, since: (was && was.since) || Date.now(), ...(BY.test(by) ? { by } : {}), ...(was && typeof was.rank === "number" ? { rank: was.rank } : {}) });
      const now = await this.current();
      if (now) {
        server.send(JSON.stringify({ now, listeners: this.listeners(), asks: true, reacts: true, likes: true }));
      }
    } else if (role === "knock") {
      const name = NAME(said(request, url, "X-Noobify-Name", "name"));
      if (!name) {
        return new Response("a knock says who\n", { status: 400 });
      }
      // No party here (`X-Noobify-Why` says which, for noobify to tell the listener; older
      // ones read only the status): a room no host has opened (a link to an older party,
      // long forgotten, or one never opened), or one whose host's noobify isn't in it just
      // now (it dropped, and is on its way back, or not).
      if (!(await this.state.storage.get("key"))) {
        return refused(404, "no party");
      }
      if (this.hosts().length === 0) {
        return refused(404, "host away");
      }
      this.expireKnocks(Date.now());
      if (this.state.getWebSockets("knock").length >= MOST_KNOCKS || this.state.getWebSockets("listener").length >= MOST_LISTENERS) {
        return refused(429, "full");
      }
      if (!(await this.allowed("KNOCKS", request))) {
        return refused(429, "too many knocks");
      }
      const id = crypto.randomUUID().slice(0, 12);
      // (A host that hears knocks says so of each: see `HEARD_MS`.)
      const acks = this.hosts().some((h) => (h.deserializeAttachment() || {}).acks === true);
      // The invite link's pass, if the knock brings one: handed on to the host, which
      // alone knows whether it is its party's, and kept nowhere here (not on the knock's
      // connection either). Only in a header: an address is what logs keep.
      const pass = request.headers.get("X-Noobify-Pass") || "";
      this.state.acceptWebSocket(server, ["knock"]);
      server.serializeAttachment({ role: "knock", id, name, at: Date.now(), unheard: acks || undefined });
      this.toHost({ knock: { id, name, ...(acks ? { ack: true } : {}), ...(PASS.test(pass) ? { pass } : {}) } });
      await this.schedule();
      return new Response(null, { status: 101, webSocket: client });
    } else {
      return new Response("as=host, as=listener or as=knock\n", { status: 400 });
    }
    this.tellCount();
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws, message) {
    const seen = ws.deserializeAttachment() || {};
    if (typeof message !== "string" || message.length > MOST_BYTES) {
      ws.close(1009, "too big");
      return;
    }
    let said;
    try {
      said = JSON.parse(message);
    } catch {
      return;
    }
    if (seen.role === "knock") {
      return; // a knock only waits
    }
    // One the host put out: what they sent as they were let go, still on its way, goes
    // nowhere. (Handed on, it reached the host after it was told they left: a hello put
    // them back in the party.)
    if (seen.removed) {
      return;
    }
    // (Apart from what a host or listener may say otherwise: see `REACT_MOST`.)
    if (said && said.react && typeof said.react === "object") {
      await this.passReact(ws, seen, said.react);
      return;
    }
    if (said && said.liked && typeof said.liked === "object") {
      await this.passLike(ws, seen, said.liked);
      return;
    }
    const at = Date.now();
    const sent = (seen.sent || []).filter((t) => at - t < 10_000);
    const counts = !(seen.role === "host" && said && (typeof said.let === "string" || typeof said.no === "string" || typeof said.heard === "string" || said.end === true || said.hand === true || typeof said.remove === "string"));
    if (counts && sent.length >= (seen.role === "host" ? MOST_PER_10S : MOST_ASKS_PER_10S)) {
      // (Older noobifys pay this no mind.)
      try {
        ws.send(JSON.stringify({ slow: true }));
      } catch {}
      return;
    }
    if (counts) {
      sent.push(at);
    }
    if (seen.role !== "host") {
      // A listener is who their first hello says, from then on; and their hello says
      // whether their noobify could take the party over (`lead`).
      // An older noobify never says hello, and asks by an id of its own: that id, too, is
      // who it is from its first ask on, checked and bound as a hello's is, so it can't
      // ask as another, as someone blocked, or by a new one each time. (Known only by its
      // asks, `byAsk`: never said to have left, nor counted here, as before.)
      const ask = said && said.ask;
      const claimed = ask && typeof ask.by === "string" && BY.test(ask.by) ? ask.by : null;
      const by = seen.by || claimed;
      const hello = ask && ask.do === "hello";
      const byAsk = seen.by ? seen.byAsk && !(hello && claimed === seen.by) : !!claimed && !hello;
      // (An id someone is in by already isn't taken by asking with it: only their own
      // hello, back on a new connection, takes their place.)
      if (by && !seen.by && byAsk && this.state.getWebSockets("listener").some((l) => l !== ws && l.readyState === 1 && (l.deserializeAttachment() || {}).by === by)) {
        ws.close(4003, "removed");
        return;
      }
      if (by && !seen.by && (await this.state.storage.get("x:" + by))) {
        ws.close(4003, "removed");
        return;
      }
      // (Their token is theirs from their first hello: one already someone else's isn't.)
      if (by && !seen.by && seen.tok && (await this.state.storage.get("m:" + seen.tok)) && !(await this.bind(seen.tok, by))) {
        ws.close(4003, "removed");
        return;
      }
      const lead = ask && ask.do === "hello" ? ask.lead === true : seen.lead;
      // Their first hello on a new connection: any other they left behind is done with
      // (an older noobify doesn't say who it is as it comes in), and they keep their place.
      const was = by && !seen.by ? this.replace(by, ws) : null;
      const back = was ? { since: Math.min(was.since || Infinity, seen.since || Date.now()), ...(typeof was.rank === "number" ? { rank: was.rank } : {}) } : {};
      ws.serializeAttachment({ ...seen, sent, ...(by ? { by } : {}), ...(byAsk ? { byAsk } : { byAsk: undefined }), ...(lead ? { lead } : { lead: undefined }), ...back });
      // (Only from one who said who they are: it goes saying so.)
      if (said && isObject(said.pass)) {
        if (by && !byAsk) await this.pass(said.pass, said.to, await publicId(by));
        return;
      }
      this.passAsk(said, by);
      return;
    }
    if (said && isObject(said.pass)) {
      ws.serializeAttachment({ ...seen, sent });
      await this.pass(said.pass, said.to, "host");
      return;
    }
    if (said && (typeof said.let === "string" || typeof said.no === "string")) {
      await this.answerKnock(said.let || said.no, typeof said.let === "string");
      return;
    }
    if (said && typeof said.heard === "string") {
      this.heardKnock(said.heard);
      await this.schedule();
      return;
    }
    if (said && typeof said.remove === "string") {
      await this.remove(said.remove, said.block === true);
      return;
    }
    if (said && said.end === true) {
      await this.end();
      return;
    }
    // Who is next in line, in the order the host's noobify keeps its party: each listener
    // is told their place on their own connection (none is kept anywhere else). Saying
    // it at all marks this host as one that hands its party on.
    if (said && Array.isArray(said.heirs)) {
      ws.serializeAttachment({ ...seen, sent, hands: true });
      this.rank(said.heirs.filter((b) => typeof b === "string" && BY.test(b)).slice(0, MOST_LISTENERS));
      return;
    }
    // The party's own name, for its page (see `look`): kept cleaned on the host's own
    // connection, as long as it is open, and nowhere else. Blank: it has none now.
    if (said && typeof said.title === "string") {
      const title = TITLE(said.title);
      // (Blank kept as blank, not dropped: it outweighs a name in a `now` heard before.)
      ws.serializeAttachment({ ...seen, sent, title });
      return;
    }
    // The host leaves: the party carries on without them, with the next in line as its
    // host (or ends, when nobody in it can carry it on). On purpose: the room is the
    // next host's from then on, and this one's key no longer takes it back.
    if (said && said.hand === true) {
      // A host leaving only to be started again (its noobify updating) asks to stay in
      // (`rejoin`): it is handed a token of its own, as a knock let in is, to come back
      // on as a listener, with no knock. Older noobifys never ask, and a reply they
      // aren't waiting for is nothing to them. (A party that ends here takes the token
      // with it.)
      if (said.rejoin === true && (await this.state.storage.list({ prefix: "m:" })).size < MOST_MEMBERS) {
        const token = randomKey(32);
        await this.state.storage.put("m:" + token, Date.now());
        try {
          ws.send(JSON.stringify({ handed: { token } }));
        } catch {}
      }
      ws.serializeAttachment({ role: "host", handed: true });
      try {
        ws.close(4002, "handed over");
      } catch {}
      this.hostGone();
      await this.state.storage.delete("owner");
      await this.state.storage.put("handing", true);
      await this.state.storage.put("gone", { at, hands: true });
      if (!(await this.promote())) {
        await this.end();
      }
      return;
    }
    if (said && Array.isArray(said.faces)) {
      ws.serializeAttachment({ ...seen, sent });
      this.passFaces(said.faces, said.to);
      return;
    }
    // (Only a song as a host says it: `null` and a list are "object"s too, and would be
    // kept as the room's song, and told to everyone in it and coming in.)
    if (!said || !isObject(said.now)) {
      return;
    }
    // (Its name handed on cleaned, or not at all; and what the host's socket holds of
    // it is the same from now on, so a name it said before doesn't outlast this one.)
    let nowTitle;
    if (isObject(said.now) && isObject(said.now.party) && "title" in said.now.party) {
      const title = TITLE(said.now.party.title);
      nowTitle = title;
      if (title) {
        said.now.party.title = title;
      } else {
        delete said.now.party.title;
      }
    }
    this.now = said.now;
    // The song is kept on the host's socket for after a sleep; one too big for that
    // (a socket keeps 2 KB at most: a long queue with it) is kept in storage instead.
    // (It names the party's members: storage keeps it only while it must, never once the
    // host has been gone a while, nor past the party's end.)
    const { now: _, ...kept } = seen;
    try {
      ws.serializeAttachment({ ...kept, ...(nowTitle !== undefined ? { title: nowTitle } : {}), role: "host", sent, now: said.now });
      if (this.stored) {
        this.stored = false;
        this.state.storage.delete("now");
      }
    } catch {
      ws.serializeAttachment({ ...kept, role: "host", sent });
      this.stored = true;
      this.state.storage.put("now", said.now);
    }
    const out = JSON.stringify({ now: said.now, listeners: this.listeners(), asks: true, reacts: true, likes: true });
    for (const l of this.state.getWebSockets("listener")) {
      try {
        l.send(out);
      } catch {}
    }
  }

  // The host's answer to a knock: a token of its own to come in with, or no.
  async answerKnock(id, yes) {
    for (const k of this.state.getWebSockets("knock")) {
      if ((k.deserializeAttachment() || {}).id !== id) continue;
      let token = null;
      if (yes && (await this.state.storage.list({ prefix: "m:" })).size < MOST_MEMBERS) {
        token = randomKey(32);
        await this.state.storage.put("m:" + token, Date.now());
      }
      try {
        k.send(JSON.stringify(token ? { token } : { no: true }));
        k.close(1000, token ? "let in" : "not let in");
      } catch {}
    }
  }

  // The host puts the listener `by` out of the party: the token they came in with no
  // longer lets anyone in, and they are told and let go. `block`: nor are they let
  // back by the id they ask by, even holding an older host's room token, which can't
  // be taken back from them alone. (Ids are random, their noobify's own: nothing of
  // who they are.)
  async remove(by, block) {
    if (!BY.test(by)) {
      return;
    }
    const shared = await this.state.storage.get("token");
    let found = false;
    // The token they came in on, whether or not they are connected just now: gone either
    // way, so it never lets them back.
    const tok = await this.state.storage.get("b:" + by);
    if (tok && tok !== shared) {
      await this.state.storage.delete(["m:" + tok, "t:" + tok, "b:" + by]);
    }
    for (const l of this.state.getWebSockets("listener")) {
      const seen = l.deserializeAttachment() || {};
      if (seen.by !== by) continue;
      found = true;
      if (seen.tok && seen.tok !== shared) {
        await this.state.storage.delete(["m:" + seen.tok, "t:" + seen.tok]);
      }
      try {
        l.serializeAttachment({ ...seen, removed: true });
        l.send(JSON.stringify({ removed: true }));
        l.close(4003, "removed");
      } catch {}
    }
    // (One holding the room's own token can come back on it: kept out by their id.)
    if (block || (found && shared)) {
      await this.state.storage.put("x:" + by, true);
    }
    this.toHost({ listeners: this.listeners(), left: by });
  }

  // The party is over (its host ended it, or left it with nobody to carry it on, or it
  // had no host for too long, or nobody is in it): everyone is told, and the room is
  // wiped, but for that it ended, for a while.
  async end() {
    for (const s of this.state.getWebSockets("listener").concat(this.state.getWebSockets("knock"), this.state.getWebSockets("host"))) {
      try {
        s.serializeAttachment({ role: "ended" });
        s.send(JSON.stringify({ ended: true }));
        s.close(4001, "ended");
      } catch {}
    }
    await this.wipe();
  }

  // Forgets all the room kept, but that it ended (until when that, too, goes).
  async wipe() {
    this.now = null;
    this.stored = false;
    await this.state.storage.deleteAll();
    const until = Date.now() + ENDED_MS;
    await this.state.storage.put("ended", { until });
    await this.state.storage.setAlarm(until);
  }

  // One who dropped, still counted in the room for a while (see `EMPTY_MS`): "host", or
  // "l:" and the token a listener came in with, and when.
  async dropped(who) {
    const drops = (await this.state.storage.get("drops")) || {};
    drops[who] = Date.now();
    await this.state.storage.put("drops", drops);
  }

  // One who dropped is back: in the room as anyone in it is.
  async back(who) {
    const drops = await this.state.storage.get("drops");
    if (drops && who in drops) {
      delete drops[who];
      await this.state.storage.put("drops", drops);
    }
  }

  toHost(msg) {
    const out = JSON.stringify(msg);
    for (const h of this.state.getWebSockets("host")) {
      try {
        h.send(out);
      } catch {}
    }
  }

  // A listener's ask, on to the host if it is one a listener may make, said to be from
  // the listener it came from (`by`, once they have said hello).
  passAsk(said, by) {
    const ask = said && said.ask;
    if (!ask || typeof ask !== "object" || !ASKS.has(ask.do)) {
      return;
    }
    // (An id the room can't go by is never handed on: the host couldn't put out, block
    // or pace one asking by it. An older listener, which never says hello, asks by its own.)
    const { by: claimed, ...rest } = ask;
    const own = by || (typeof claimed === "string" && BY.test(claimed) ? claimed : null);
    const out = { ...rest, ...(own ? { by: own } : {}) };
    if (ask.do === "hello" && typeof ask.name === "string") {
      out.name = NAME(ask.name);
    }
    this.toHost({ ask: out });
  }

  // Reactions from one in the party (`ws`), on to everyone else in it, said to be from
  // who sent them: "host", or the listener's id in the party (as noobify reckons it from
  // the one they ask by, which nobody else sees). As many as `REACT_BURST` and
  // `REACT_MOST` let through; the rest are dropped. With the song they were sent on,
  // when they say one (see `REACT_SONG_MOST`).
  async passReact(ws, seen, react) {
    const e = react.e;
    if (!e || typeof e !== "object" || Array.isArray(e)) {
      return;
    }
    const at = Date.now();
    const lately = (this.reacted.get(ws) || []).filter(([t]) => at - t < REACT_MS);
    const count = (list) => list.reduce((sum, [, n]) => sum + n, 0);
    const room = Math.min(REACT_BURST - count(lately.filter(([t]) => at - t < 1000)), REACT_MOST - count(lately));
    const out = {};
    let sent = 0;
    for (const [word, n] of Object.entries(e).slice(0, 16)) {
      if (!REACT_WORD.test(word) || !Number.isInteger(n) || n < 1) continue;
      const take = Math.min(n, room - sent);
      if (take <= 0) break;
      out[word] = take;
      sent += take;
    }
    this.reacted.set(ws, sent > 0 ? lately.concat([[at, sent]]) : lately);
    if (sent === 0) {
      return;
    }
    const from = seen.role === "host" ? "host" : !seen.byAsk && BY.test(seen.by || "") ? await publicId(seen.by) : null;
    const song = typeof react.song === "string" && react.song.length > 0 && react.song.length <= REACT_SONG_MOST ? react.song : null;
    const msg = JSON.stringify({ react: { ...(from ? { from } : {}), e: out, ...(song ? { song } : {}) } });
    for (const s of this.state.getWebSockets("host").concat(this.state.getWebSockets("listener"))) {
      if (s === ws) continue;
      try {
        s.send(msg);
      } catch {}
    }
  }

  // A like (a song of the party saved to someone's library as it played), on to everyone
  // else in it as a reaction is: said to be from who liked it, with the song (`song`, as
  // noobify's party recap names it), nothing of it kept. Each counts as one of that
  // sender's reactions (`REACT_MOST`); past it, dropped. An older noobify pays it no mind.
  async passLike(ws, seen, liked) {
    const song = typeof liked.song === "string" && liked.song.length > 0 && liked.song.length <= REACT_SONG_MOST ? liked.song : null;
    if (!song) {
      return;
    }
    const at = Date.now();
    const lately = (this.reacted.get(ws) || []).filter(([t]) => at - t < REACT_MS);
    if (lately.reduce((sum, [, n]) => sum + n, 0) >= REACT_MOST) {
      return;
    }
    this.reacted.set(ws, lately.concat([[at, 1]]));
    const from = seen.role === "host" ? "host" : !seen.byAsk && BY.test(seen.by || "") ? await publicId(seen.by) : null;
    const msg = JSON.stringify({ liked: { ...(from ? { from } : {}), song } });
    for (const s of this.state.getWebSockets("host").concat(this.state.getWebSockets("listener"))) {
      if (s === ws) continue;
      try {
        s.send(msg);
      } catch {}
    }
  }

  // A member's word to one other in the party, `to` (by their id in it, see `MEMBER`),
  // to them alone, said to be `from` whoever it came from: one listener can't speak as
  // another, nor as the host. It is their stats, asked and answered (noobify's
  // src/member_stats.rs), passed on as it is and kept nowhere. An older noobify pays it
  // no mind.
  async pass(msg, to, from) {
    if (typeof to !== "string" || to === from || !(to === "host" || MEMBER.test(to))) {
      return;
    }
    const out = JSON.stringify({ pass: msg, from });
    if (out.length > MOST_PASS_BYTES) {
      return;
    }
    const them = to === "host" ? this.state.getWebSockets("host") : [];
    if (to !== "host") {
      for (const l of this.state.getWebSockets("listener")) {
        const seen = l.deserializeAttachment() || {};
        if (seen.by && !seen.byAsk && !seen.removed && (await publicId(seen.by)) === to) them.push(l);
      }
    }
    for (const s of them) {
      try {
        s.send(out);
      } catch {}
    }
  }

  // The members' pictures, from the host, on to the listener `to` (one just in), or to
  // everyone.
  passFaces(faces, to) {
    const out = JSON.stringify({ faces });
    for (const l of this.state.getWebSockets("listener")) {
      if (typeof to === "string" && (l.deserializeAttachment() || {}).by !== to) continue;
      try {
        l.send(out);
      } catch {}
    }
  }

  // A connection closed. `dropped`: it went without saying so (a crash, a network gone),
  // rather than closed by the noobify at the other end (or by the room).
  async webSocketClose(ws, code, reason, wasClean) {
    try {
      ws.close();
    } catch {}
    const seen = ws.deserializeAttachment() || {};
    if (seen.role === "ended") {
      return;
    }
    const dropped = code === 1006 || wasClean === false;
    if (seen.role === "host") {
      // (One replaced by its own reconnection, or that handed the room on, was seen to.)
      if (seen.replaced || seen.handed) {
        return;
      }
      this.hostGone();
      // Gone: if it isn't back in a moment, the song (and who is in it) is forgotten,
      // and a host that hands its party on has the next in line take the room; and if
      // nobody is its host for a long while, the party is over. With nobody else in
      // it, it is over now, unless the host only dropped.
      await this.state.storage.put("gone", { at: Date.now(), hands: seen.hands === true });
      if (dropped) {
        await this.dropped("host");
      }
      await this.state.storage.delete("promoteAt");
      if (!(await this.vacate())) {
        await this.schedule();
      }
      return;
    } else if (seen.role === "knock") {
      this.toHost({ gone: seen.id });
    } else if (seen.replaced || seen.removed) {
      // (A listener back on a new connection: still in, as far as the host knows. One
      // put out was said to have left as they were.)
      this.tellCount();
    } else if (seen.by && !seen.byAsk && !this.here().includes(seen.by)) {
      // Gone, and not back already on another connection.
      this.toHost({ listeners: this.listeners(), left: seen.by });
    } else {
      this.tellCount();
    }
    // A listener that only dropped is still counted in, a moment (but not one back on
    // another connection already, or one put out).
    if (seen.role === "listener" && dropped && !seen.replaced && !seen.removed && seen.tok) {
      await this.dropped("l:" + seen.tok);
    }
    // The last listener gone, and no host: the party with them.
    if (seen.role === "listener" && !(await this.vacate())) {
      await this.schedule();
    }
  }

  webSocketError(ws) {
    return this.webSocketClose(ws, 1006, "", false);
  }

  // When the room, with nobody in it, is over: at once, but that anyone who dropped
  // (rather than left) is counted in for `EMPTY_MS` from then, to come back, and one it
  // was just handed to until they are due in as host. `null` while anyone is in it.
  async emptyUntil() {
    if (this.hosts().length || this.listeners()) {
      return null;
    }
    const drops = Object.values((await this.state.storage.get("drops")) || {});
    const taking = (await this.state.storage.get("taking")) || 0;
    const wait = Number(this.env.EMPTY_MS) || EMPTY_MS;
    return Math.max(drops.length ? Math.max(...drops) + wait : 0, taking);
  }

  // Ends the room if nobody is in it and nobody is to come back to it (see
  // `emptyUntil`): true when it did.
  async vacate() {
    const until = await this.emptyUntil();
    if (until === null || Date.now() < until || (await this.state.storage.get("ended"))) {
      return false;
    }
    await this.end();
    return true;
  }

  // The host is gone (for now): the listeners are told, and knocks, which only the host
  // can answer, are turned away.
  hostGone() {
    const out = JSON.stringify({ host: false, listeners: this.listeners() });
    for (const l of this.state.getWebSockets("listener")) {
      try {
        l.send(out);
      } catch {}
    }
    for (const k of this.state.getWebSockets("knock")) {
      try {
        k.send(JSON.stringify({ gone: true }));
        k.close(1000, "host left");
      } catch {}
    }
  }

  // The host heard the knock `id`: it is waited on for its answer now.
  heardKnock(id) {
    for (const k of this.state.getWebSockets("knock")) {
      const seen = k.deserializeAttachment() || {};
      if (seen.id === id && seen.unheard) k.serializeAttachment({ ...seen, unheard: undefined });
    }
  }

  // Knocks the host hasn't answered in a while are turned away; and soon, those it
  // didn't say it heard, saying its noobify can't be reached.
  expireKnocks(at) {
    for (const k of this.state.getWebSockets("knock")) {
      const seen = k.deserializeAttachment() || {};
      if (seen.unheard && at - (seen.at || 0) >= HEARD_MS) {
        try {
          k.send(JSON.stringify({ gone: true, unreachable: true }));
          k.close(1000, "host unreachable");
        } catch {}
        continue;
      }
      if (at - (seen.at || 0) < KNOCK_MS) continue;
      try {
        k.send(JSON.stringify({ gone: true }));
        k.close(1000, "not answered");
      } catch {}
      this.toHost({ gone: seen.id });
    }
  }

  // Each listener's place in line, from the host's word (`heirs`, the ids they ask by).
  rank(heirs) {
    for (const l of this.state.getWebSockets("listener")) {
      const seen = l.deserializeAttachment() || {};
      const at = seen.by ? heirs.indexOf(seen.by) : -1;
      try {
        l.serializeAttachment({ ...seen, rank: at >= 0 ? at : undefined });
      } catch {}
    }
  }

  // The one alarm a room has, at the soonest of what it waits for: a knock's answer, a
  // host back in time, the next in line coming in as host, a room with no host for too
  // long, the end of an ended room.
  async schedule() {
    const due = [];
    for (const k of this.state.getWebSockets("knock")) {
      const seen = k.deserializeAttachment() || {};
      due.push((seen.at || 0) + (seen.unheard ? HEARD_MS : KNOCK_MS));
    }
    const ended = await this.state.storage.get("ended");
    if (ended && ended.until) {
      due.push(ended.until);
    }
    const gone = await this.state.storage.get("gone");
    if (gone && this.hosts().length === 0) {
      const at = Date.now();
      if (gone.at + GRACE_MS > at) {
        due.push(gone.at + GRACE_MS);
      } else if (gone.hands) {
        due.push((await this.state.storage.get("promoteAt")) || at);
      }
      due.push(gone.at + IDLE_MS);
    }
    const empty = ended ? null : await this.emptyUntil();
    if (empty !== null) {
      due.push(empty);
    }
    if (due.length) {
      await this.state.storage.setAlarm(Math.min(...due));
    } else {
      await this.state.storage.deleteAlarm();
    }
  }

  async alarm() {
    const at = Date.now();
    this.expireKnocks(at);
    const ended = await this.state.storage.get("ended");
    if (ended) {
      if (at >= (ended.until || 0)) {
        await this.state.storage.deleteAll();
        await this.state.storage.deleteAlarm();
      } else {
        await this.state.storage.setAlarm(ended.until);
      }
      return;
    }
    const gone = await this.state.storage.get("gone");
    if (gone && this.hosts().length === 0) {
      if (at >= gone.at + IDLE_MS) {
        await this.end();
        return;
      }
      if (at >= gone.at + GRACE_MS) {
        // Not back in time: who was in the party, and what played, is forgotten here.
        this.now = null;
        this.stored = false;
        await this.state.storage.delete("now");
        // A host that hands its party on: the next in line takes the room (or, one made
        // host not having come in, the next after them).
        const next = await this.state.storage.get("promoteAt");
        if (gone.hands && (!next || at >= next) && !(await this.promote())) {
          await this.state.storage.put("promoteAt", gone.at + IDLE_MS);
        }
      }
    }
    if (await this.vacate()) {
      return;
    }
    await this.schedule();
  }

  // Makes the next in line the room's host: the listener ranked first by the host (or,
  // past those, the one in longest) whose noobify can carry a party on, and that hasn't
  // been made host already and not come in. They alone are handed the new key; the
  // last one stops working (but for the room's own host's, see `fetch`). False when
  // nobody can.
  async promote() {
    const can = this.state
      .getWebSockets("listener")
      .filter((s) => s.readyState === 1)
      .map((s) => [s, s.deserializeAttachment() || {}])
      .filter(([, seen]) => seen.lead && seen.by && !seen.tried);
    if (can.length === 0) {
      return false;
    }
    const place = (seen) => (typeof seen.rank === "number" ? seen.rank : MOST_LISTENERS);
    can.sort(([, a], [, b]) => place(a) - place(b) || (a.since || 0) - (b.since || 0));
    const [heir, seen] = can[0];
    const key = randomKey(32);
    await this.state.storage.put("key", key);
    heir.serializeAttachment({ ...seen, tried: true });
    try {
      heir.send(JSON.stringify({ lead: { key } }));
    } catch {}
    // If they don't come in as the host, the next one is made it. (Meanwhile the room
    // waits for them, though nobody else may be in it: see `emptyUntil`.)
    await this.state.storage.put("promoteAt", Date.now() + TAKE_OVER_MS);
    await this.state.storage.put("taking", Date.now() + TAKE_OVER_MS);
    await this.schedule();
    return true;
  }

  // The party as its page shows it, changing nothing: whether there is one (ended, or
  // none opened here, or its host away just now), and while its host is in it, the song
  // it plays (its name, artists and cover: what its listeners are sent), whether it
  // plays, its host's name and how many are in it. Nothing of anyone else in it, and
  // nothing that lets anyone in.
  async look() {
    if (await this.state.storage.get("ended")) {
      return { party: false, ended: true };
    }
    if (!(await this.state.storage.get("key"))) {
      return { party: false };
    }
    if (this.hosts().length === 0) {
      return { party: true, here: false };
    }
    const now = await this.current();
    const track = now && isObject(now.track) ? now.track : null;
    const host = now && isObject(now.party) && isObject(now.party.host) && typeof now.party.host.name === "string" ? NAME(now.party.host.name) : "";
    // Its name: as its host last said it, else as what it plays says it.
    const told = this.hosts().map((h) => (h.deserializeAttachment() || {}).title).find((t) => typeof t === "string");
    const title = TITLE(told !== undefined ? told : now && isObject(now.party) ? now.party.title : "");
    const text = (v, most) => (typeof v === "string" ? clean(v, most) : "");
    const artists = track && Array.isArray(track.artists) ? track.artists.filter((a) => typeof a === "string").join(", ") : track && track.artists;
    const art = track ? coverOf(track.art) || "" : "";
    return {
      party: true,
      here: true,
      size: 1 + this.listeners(),
      ...(host ? { host } : {}),
      ...(title ? { title } : {}),
      playing: !!now && now.playing === true,
      ...(track && text(track.name, 200)
        ? { song: { uri: typeof track.uri === "string" && /^[a-z]+:[A-Za-z0-9:_-]{1,80}$/.test(track.uri) ? track.uri : "", name: text(track.name, 200), artists: text(artists, 200), ...(art ? { art } : {}) } }
        : {}),
    };
  }

  // What the host is playing: in memory, or else on the host's socket or in storage
  // (after a sleep).
  async current() {
    if (this.now) {
      return this.now;
    }
    for (const h of this.state.getWebSockets("host")) {
      const seen = h.deserializeAttachment() || {};
      if (seen.now) {
        return (this.now = seen.now);
      }
    }
    return (this.now = (await this.state.storage.get("now")) || null);
  }

  // Closes the listener `by`'s connections (all but `keep`), which they have left for a
  // new one: what the room knew of them on one of those, or null.
  // Binds the member token `tok` to the listener `by` (`t:` and `b:`), unless it is
  // someone's already. True if it is theirs, or still nobody's (`by` unknown: not yet
  // said). One bound comes in only as who it is bound to.
  async bind(tok, by) {
    const bound = await this.state.storage.get("t:" + tok);
    if (bound) return bound === by;
    if (!by) return true;
    await this.state.storage.put("t:" + tok, by);
    await this.state.storage.put("b:" + by, tok);
    return true;
  }

  // One connection per member token: any other still on it gives way (left behind, not
  // yet seen to close, as with `replace`).
  replaceTok(tok, keep) {
    for (const l of this.state.getWebSockets("listener")) {
      const seen = l.deserializeAttachment() || {};
      if (l === keep || seen.tok !== tok || seen.replaced) continue;
      try {
        l.serializeAttachment({ ...seen, replaced: true });
        l.close(4000, "replaced");
      } catch {}
    }
  }

  replace(by, keep) {
    let was = null;
    for (const l of this.state.getWebSockets("listener")) {
      const seen = l.deserializeAttachment() || {};
      if (l === keep || seen.by !== by) continue;
      was = was || seen;
      try {
        l.serializeAttachment({ ...seen, replaced: true });
        l.close(4000, "replaced");
      } catch {}
    }
    return was;
  }

  // Who is listening, by who they said they are.
  here() {
    return this.state.getWebSockets("listener").filter((s) => s.readyState === 1).map((s) => s.deserializeAttachment() || {}).filter((seen) => !seen.byAsk).map((seen) => seen.by).filter(Boolean);
  }

  // The host's connections that are open. A connection is still among the room's own
  // (`getWebSockets`) while its close is heard of (`webSocketClose`), closing: counted
  // there, a host that just went would still be in its room, and nothing would wait
  // for it, nor hand its party on.
  hosts() {
    return this.state.getWebSockets("host").filter((s) => s.readyState === 1);
  }

  listeners() {
    return this.state.getWebSockets("listener").filter((s) => s.readyState === 1).length;
  }

  tellCount() {
    const out = JSON.stringify({ listeners: this.listeners() });
    for (const h of this.state.getWebSockets("host")) {
      try {
        h.send(out);
      } catch {}
    }
  }
}
