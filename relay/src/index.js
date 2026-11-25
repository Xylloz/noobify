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
// name, for the host to let in or not. Getting in takes the room's token besides,
// which the host's Discord invites carry, and which a knock that was let in is
// handed. A host that ends the party closes the room for good.
//
// The host's noobify keeps the party's list of who is in it: each listener says who they
// are once (a name and a small picture, from their own noobify) in a "hello" ask, and the
// relay tells the host when one of them leaves, and stamps each ask with who made it, so
// one listener can't speak as another. The host hands the pictures on to the room once
// (see "faces"); they are never kept here.
//
// A party outlives its host leaving. A host that goes (Leave, closing noobify, or its
// connection gone for longer than a reconnect takes) hands the room to the member who
// has been in it longest, as the host's noobify ranks them ("heirs"): the relay gives
// that listener a new key, which makes them the room's host and no one else, and the
// old key stops working. The room's door, token and everyone in it stay as they were.
// Only the relay (when the host is gone) or the host itself (Leave) decides; a listener
// can only say its noobify could carry a party on. Older noobifys take no part: an
// older host is never replaced, and an older listener is never made host.
//
// Nothing is kept but the host's key and the token: the song lives in the room's memory while the
// room is open. Messages are small and few, and a room holds at most ten.

import { playPage, GET } from "./page.js";

const ROOM_ID = /^[A-Za-z0-9_-]{16,40}$/;
const KEY = /^[A-Za-z0-9_-]{16,64}$/;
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
// Knocks waiting on the host at once.
const MOST_KNOCKS = 5;
const NAME = (s) => (s || "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 64);
const ASKS = new Set(["play", "pause", "seek", "next", "prev", "song", "queue", "hello", "move", "drop"]);
// Who a listener is, as their noobify names itself in its asks (random, its own).
const BY = /^[A-Za-z0-9_-]{6,40}$/;
// How long a host that dropped has to come back before the party is handed on: enough
// for a reconnect (noobify tries again within a second, then after longer and longer waits).
const GRACE_MS = 20_000;
// How long a listener made host has to come in as one before the next in line is.
const TAKE_OVER_MS = 15_000;

const RELEASES = "https://github.com/Xylloz/noobify-releases/releases/latest";

// "/download": the newest setup program itself, so a link can start the download in
// one click without anyone picking through a release's files. GitHub's answer is
// cached for ten minutes; without it, the newest release's page.
async function download() {
  try {
    const answer = await fetch("https://api.github.com/repos/Xylloz/noobify-releases/releases/latest", {
      headers: { "user-agent": "noobify-relay", accept: "application/vnd.github+json" },
      cf: { cacheTtl: 600, cacheEverything: true },
    });
    if (answer.ok) {
      const release = await answer.json();
      const setup = (release.assets || []).find((a) => /^Noobify-[0-9.]+-setup\.exe$/.test(a.name));
      if (setup && setup.browser_download_url.startsWith("https://github.com/")) {
        return Response.redirect(setup.browser_download_url, 302);
      }
    }
  } catch {}
  return Response.redirect(RELEASES, 302);
}
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/play") {
      return await playPage(url);
    }
    if (url.pathname === "/download") {
      return download();
    }
    if (url.pathname === "/get") {
      return Response.redirect(GET, 302);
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

export class Room {
  constructor(state) {
    this.state = state;
    // Survives the room sleeping between messages (hibernation): the host's key is in
    // storage, the song in each socket's attachment.
    this.now = null;
  }

  async fetch(request) {
    const url = new URL(request.url);
    const role = url.searchParams.get("as");
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    if (await this.state.storage.get("ended")) {
      return new Response("this party has ended\n", { status: 410 });
    }
    const token = await this.state.storage.get("token");
    if (role === "host") {
      const key = url.searchParams.get("key") || "";
      if (!KEY.test(key)) {
        return new Response("bad key\n", { status: 400 });
      }
      const kept = await this.state.storage.get("key");
      if (kept && kept !== key) {
        return new Response("not this room's host\n", { status: 403 });
      }
      if (!kept) {
        await this.state.storage.put("key", key);
      }
      const asked = url.searchParams.get("token") || "";
      if (!token && ROOM_ID.test(asked)) {
        await this.state.storage.put("token", asked);
      }
      // A host that comes back replaces its old connection.
      for (const old of this.state.getWebSockets("host")) {
        old.serializeAttachment({ role: "host", replaced: true });
        old.close(4000, "replaced");
      }
      // Back in time (or the one handed the room, in): nothing to hand on.
      await this.state.storage.deleteAlarm();
      this.state.acceptWebSocket(server, ["host"]);
      server.serializeAttachment({ role: "host", sent: [] });
      // Who is listening, for a host coming back to its room: anyone who left while it
      // was away is no longer in its list.
      server.send(JSON.stringify({ listeners: this.listeners(), here: this.here() }));
    } else if (role === "listener") {
      // (A room without a token is an older host's, whose id was its only secret.)
      if (token && url.searchParams.get("token") !== token) {
        return new Response("not let in\n", { status: 403 });
      }
      // A listener coming back says who they are (`by`, as their hello will): the
      // connection they left behind, which may not have been seen to close yet, gives
      // way to this one, so they aren't turned away from a room they are counted in.
      const by = url.searchParams.get("by") || "";
      const was = BY.test(by) ? this.replace(by) : null;
      if (this.listeners() >= MOST_LISTENERS) {
        return new Response("room is full\n", { status: 429 });
      }
      this.state.acceptWebSocket(server, ["listener"]);
      // (When they came, for who is next in line once the host's own ranking is gone: one
      // back on a new connection keeps their place, and their place in the host's line.)
      server.serializeAttachment({ role: "listener", since: (was && was.since) || Date.now(), ...(BY.test(by) ? { by } : {}), ...(was && typeof was.rank === "number" ? { rank: was.rank } : {}) });
      const now = await this.current();
      if (now) {
        server.send(JSON.stringify({ now, listeners: this.listeners(), asks: true }));
      }
    } else if (role === "knock") {
      const name = NAME(url.searchParams.get("name"));
      if (!name) {
        return new Response("a knock says who\n", { status: 400 });
      }
      if (!token || this.state.getWebSockets("host").length === 0) {
        return new Response("not sharing\n", { status: 404 });
      }
      if (this.state.getWebSockets("knock").length >= MOST_KNOCKS || this.state.getWebSockets("listener").length >= MOST_LISTENERS) {
        return new Response("room is full\n", { status: 429 });
      }
      const id = crypto.randomUUID().slice(0, 12);
      this.state.acceptWebSocket(server, ["knock"]);
      server.serializeAttachment({ role: "knock", id, name });
      this.toHost({ knock: { id, name } });
      return new Response(null, { status: 101, webSocket: client });
    } else {
      return new Response("as=host, as=listener or as=knock\n", { status: 400 });
    }
    this.tellCount();
    return new Response(null, { status: 101, webSocket: client });
  }

  webSocketMessage(ws, message) {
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
    const at = Date.now();
    const sent = (seen.sent || []).filter((t) => at - t < 10_000);
    const counts = !(seen.role === "host" && said && (typeof said.let === "string" || typeof said.no === "string" || said.end === true || said.hand === true));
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
      const ask = said && said.ask;
      const by = !seen.by && ask && ask.do === "hello" && typeof ask.by === "string" && BY.test(ask.by) ? ask.by : seen.by;
      const lead = ask && ask.do === "hello" ? ask.lead === true : seen.lead;
      // Their first hello on a new connection: any other they left behind is done with
      // (an older noobify doesn't say who it is as it comes in), and they keep their place.
      const was = by && !seen.by ? this.replace(by, ws) : null;
      const back = was ? { since: Math.min(was.since || Infinity, seen.since || Date.now()), ...(typeof was.rank === "number" ? { rank: was.rank } : {}) } : {};
      ws.serializeAttachment({ ...seen, sent, ...(by ? { by } : {}), ...(lead ? { lead } : { lead: undefined }), ...back });
      this.passAsk(said, by);
      return;
    }
    if (said && (typeof said.let === "string" || typeof said.no === "string")) {
      this.answerKnock(said.let || said.no, typeof said.let === "string");
      return;
    }
    if (said && said.end === true) {
      this.end();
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
    // The host leaves: the party carries on without them, with the next in line as its
    // host (or ends, when nobody in it can carry it on).
    if (said && said.hand === true) {
      ws.serializeAttachment({ role: "host", handed: true });
      try {
        ws.close(4002, "handed over");
      } catch {}
      this.hostGone();
      this.promote().then((made) => made || this.end());
      return;
    }
    if (said && Array.isArray(said.faces)) {
      ws.serializeAttachment({ ...seen, sent });
      this.passFaces(said.faces, said.to);
      return;
    }
    if (!said || typeof said.now !== "object") {
      return;
    }
    this.now = said.now;
    // The song is kept on the host's socket for after a sleep; one too big for that
    // (a socket keeps 2 KB at most: a long queue with it) is kept in storage instead.
    // (It names the party's members: storage keeps it only while it must, never past
    // the party's end.)
    const { now: _, ...kept } = seen;
    try {
      ws.serializeAttachment({ ...kept, role: "host", sent, now: said.now });
      if (this.stored) {
        this.stored = false;
        this.state.storage.delete("now");
      }
    } catch {
      ws.serializeAttachment({ ...kept, role: "host", sent });
      this.stored = true;
      this.state.storage.put("now", said.now);
    }
    const out = JSON.stringify({ now: said.now, listeners: this.listeners(), asks: true });
    for (const l of this.state.getWebSockets("listener")) {
      try {
        l.send(out);
      } catch {}
    }
  }

  // The host's answer to a knock: the token to come in with, or no.
  async answerKnock(id, yes) {
    const token = await this.state.storage.get("token");
    for (const k of this.state.getWebSockets("knock")) {
      if ((k.deserializeAttachment() || {}).id !== id) continue;
      try {
        k.send(JSON.stringify(yes && token ? { token } : { no: true }));
        k.close(1000, yes ? "let in" : "not let in");
      } catch {}
    }
  }

  // The host ended the party: everyone is told, and the room is closed for good.
  async end() {
    await this.state.storage.put("ended", true);
    await this.state.storage.delete("now");
    await this.state.storage.deleteAlarm();
    for (const s of this.state.getWebSockets("listener").concat(this.state.getWebSockets("knock"))) {
      try {
        s.send(JSON.stringify({ ended: true }));
        s.close(4001, "ended");
      } catch {}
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
    const out = JSON.stringify({ ask: by ? { ...ask, by } : ask });
    for (const h of this.state.getWebSockets("host")) {
      try {
        h.send(out);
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

  async webSocketClose(ws) {
    try {
      ws.close();
    } catch {}
    const seen = ws.deserializeAttachment() || {};
    if (seen.role === "host") {
      // (One replaced by its own reconnection, or that handed the room on, was seen to.)
      if (seen.replaced || seen.handed) {
        return;
      }
      this.hostGone();
      // A host that hands its party on, gone: if it isn't back in a moment, the next in
      // line takes the room.
      if (seen.hands && !(await this.state.storage.getAlarm())) {
        await this.state.storage.setAlarm(Date.now() + GRACE_MS);
      }
    } else if (seen.role === "knock") {
      this.toHost({ gone: seen.id });
    } else if (seen.replaced) {
      // (A listener back on a new connection: still in, as far as the host knows.)
      this.tellCount();
    } else if (seen.by && !this.here().includes(seen.by)) {
      // Gone, and not back already on another connection.
      this.toHost({ listeners: this.listeners(), left: seen.by });
    } else {
      this.tellCount();
    }
  }

  webSocketError(ws) {
    return this.webSocketClose(ws);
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

  // The room's host has been gone too long (or a listener made host didn't come in as
  // one): the next in line is.
  async alarm() {
    if (this.state.getWebSockets("host").length === 0 && !(await this.state.storage.get("ended"))) {
      await this.promote();
    }
  }

  // Makes the next in line the room's host: the listener ranked first by the host (or,
  // past those, the one in longest) whose noobify can carry a party on, and that hasn't
  // been made host already and not come in. They alone are handed the new key; the
  // old one stops working. False when nobody can.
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
    const key = [...crypto.getRandomValues(new Uint8Array(32))].map((b) => "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"[b & 63]).join("");
    await this.state.storage.put("key", key);
    heir.serializeAttachment({ ...seen, tried: true });
    try {
      heir.send(JSON.stringify({ lead: { key } }));
    } catch {}
    // If they don't come in as the host, the next one is made it.
    await this.state.storage.setAlarm(Date.now() + TAKE_OVER_MS);
    return true;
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
    return this.state.getWebSockets("listener").filter((s) => s.readyState === 1).map((s) => (s.deserializeAttachment() || {}).by).filter(Boolean);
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
