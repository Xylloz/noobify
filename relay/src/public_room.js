// Public listening rooms: ticket-authenticated WebSockets, decoupled roster deltas,
// 500 ms batched reactions, three capacity tiers with radio overflow, ephemeral
// memory-only chat with an instant kill switch, and strictly validated now.track hints.
//
// Off by default: unreachable unless `env.PUBLIC_ROOMS_ENABLED === "1"`.
// Chat is separately off by default unless `env.PUBLIC_CHAT_ENABLED === "1"`, and can
// be stopped immediately on already-open rooms via the flag or the kill switch.

import { clean } from "./clean.js";
import { RoomModeration } from "./moderation.js";
import { RoomPseudonym } from "./pseudonym.js";

export const DOOR_ID = /^[A-Za-z0-9_-]{8,64}$/;
export const TICKET_RE = /^[A-Za-z0-9_-]{32,64}$/;
export const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
export const REACT_WORD_RE = /^[a-z]{1,12}$/;

export const TICKET_TTL_MS = 30_000;
export const AUTH_TIMEOUT_MS = 5_000;
export const MAX_UNAUTH_SOCKETS = 32;
export const REACT_BATCH_MS = 500;
export const MAX_FRAME_BYTES = 8 * 1024;
export const MAX_NOW_BYTES = 7600;
export const MAX_CHAT_CHARS = 240;
export const MAX_CHAT_HISTORY = 50;

export const TIERS = Object.freeze({
  duet: { min: 2, max: 2, defaultCap: 2 },
  room: { min: 25, max: 50, defaultCap: 50 },
  radio: { min: 500, max: 500, defaultCap: 500, overflow: true },
});

const DEFAULT_ORIGINS = new Set(["https://noobify.xyz", "https://www.noobify.xyz"]);
const VALID_ROLES = new Set(["host", "cohost", "listener", "stranger"]);
const ENCODER = new TextEncoder();

const isObject = (v) => typeof v === "object" && v !== null && !Array.isArray(v);

export function randomToken(len = 32) {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
  const bytes = crypto.getRandomValues(new Uint8Array(len));
  let out = "";
  for (let i = 0; i < bytes.length; i++) out += alphabet[bytes[i] & 63];
  return out;
}

export async function sha256Hex(text) {
  const digest = await crypto.subtle.digest("SHA-256", ENCODER.encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function isAllowedOrigin(request, env) {
  const origin = request.headers.get("Origin");
  if (!origin) {
    return env?.REQUIRE_ORIGIN !== "1";
  }
  if (DEFAULT_ORIGINS.has(origin)) return true;
  if (typeof env?.ALLOWED_ORIGINS === "string" && env.ALLOWED_ORIGINS.trim()) {
    const extra = env.ALLOWED_ORIGINS.split(",").map((s) => s.trim()).filter(Boolean);
    if (extra.includes(origin)) return true;
  }
  return false;
}

export function validateSoundCloudUrl(raw) {
  if (typeof raw !== "string" || raw.length === 0 || raw.length > 256) return null;
  let u;
  try {
    u = new URL(raw);
  } catch {
    return null;
  }
  if (u.protocol !== "https:") return null;
  if (u.hostname !== "soundcloud.com" && u.hostname !== "www.soundcloud.com") return null;
  if (u.username || u.password || u.search || u.hash) return null;
  const parts = u.pathname.split("/").filter(Boolean);
  if (parts.length !== 2) return null;
  if (!parts.every((p) => /^[A-Za-z0-9._-]{1,100}$/.test(p))) return null;
  return `https://soundcloud.com/${parts[0]}/${parts[1]}`;
}

export function validateTrack(track) {
  if (!isObject(track)) return { ok: false, error: "invalid_track" };
  const name = typeof track.name === "string" ? clean(track.name, 200) : "";
  if (!name) return { ok: false, error: "missing_track_name" };
  const out = { name };
  if (track.uri !== undefined) {
    if (typeof track.uri !== "string" || !/^[a-z]+:[A-Za-z0-9:._-]{1,120}$/.test(track.uri)) {
      return { ok: false, error: "invalid_uri" };
    }
    out.uri = track.uri;
  }
  if (track.artists !== undefined) {
    if (Array.isArray(track.artists)) {
      out.artists = track.artists.filter((a) => typeof a === "string").map((a) => clean(a, 100)).filter(Boolean).slice(0, 10);
    } else if (typeof track.artists === "string") {
      out.artists = clean(track.artists, 200);
    } else {
      return { ok: false, error: "invalid_artists" };
    }
  }
  if (track.art !== undefined) {
    if (typeof track.art !== "string" || !/^https:\/\/[^\s"'<>]{1,500}$/.test(track.art)) {
      return { ok: false, error: "invalid_art" };
    }
    out.art = track.art;
  }
  if (track.duration_ms !== undefined) {
    if (typeof track.duration_ms !== "number" || !Number.isFinite(track.duration_ms) || track.duration_ms < 0) {
      return { ok: false, error: "invalid_duration" };
    }
    out.duration_ms = Math.floor(track.duration_ms);
  }
  if (track.yt_id !== undefined) {
    if (typeof track.yt_id !== "string" || !YT_ID_RE.test(track.yt_id)) {
      return { ok: false, error: "invalid_yt_id" };
    }
    out.yt_id = track.yt_id;
  }
  if (track.sc_url !== undefined) {
    const sc = validateSoundCloudUrl(track.sc_url);
    if (!sc) return { ok: false, error: "invalid_sc_url" };
    out.sc_url = sc;
  }
  return { ok: true, track: out };
}

export function validateNow(now) {
  if (!isObject(now)) return { ok: false, error: "invalid_now" };
  const out = {};
  if (now.track !== undefined && now.track !== null) {
    const tr = validateTrack(now.track);
    if (!tr.ok) return tr;
    out.track = tr.track;
  }
  if (now.start !== undefined) {
    if (typeof now.start !== "number" || !Number.isFinite(now.start) || now.start < 0) {
      return { ok: false, error: "invalid_start" };
    }
    out.start = now.start;
  }
  out.playing = now.playing === true;
  if (isObject(now.party)) {
    const party = {};
    if (typeof now.party.title === "string") {
      const title = clean(now.party.title, 48);
      if (title) party.title = title;
    }
    if (isObject(now.party.host) && typeof now.party.host.name === "string") {
      const hn = clean(now.party.host.name, 64);
      if (hn) party.host = { name: hn };
    }
    // Deliberately strip `party.members`: roster is always sent separately.
    if (Object.keys(party).length > 0) out.party = party;
  }
  const bytes = ENCODER.encode(JSON.stringify({ now: out })).byteLength;
  if (bytes > MAX_NOW_BYTES) {
    return { ok: false, error: "now_too_big" };
  }
  return { ok: true, now: out };
}

export function overflowDoor(baseDoor, copyIndex) {
  const base = String(baseDoor).replace(/-overflow-\d+$/, "");
  return copyIndex <= 0 ? base : `${base}-overflow-${copyIndex}`;
}

function jsonResponse(body, status = 200, headers = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers },
  });
}

export class PublicRoom {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    this.door = null;
    this.tier = "room";
    this.cap = TIERS.room.defaultCap;
    this.now = null;
    this.rosterSeq = 0;
    this.pendingReacts = Object.create(null);
    this.lastReactFlush = 0;
    this.reactFlushDue = null;
    // Ephemeral chat state: strictly in memory, never written to storage.
    this.chatKilled = false;
    this.chatHistory = [];
    this.moderation = new RoomModeration();
    this.pseudonym = new RoomPseudonym({ relayOrigin: this.env?.RELAY_ORIGIN });
    this.ended = false;
  }

  chatEnabled() {
    return this.env?.PUBLIC_CHAT_ENABLED === "1" && !this.chatKilled;
  }

  setChatKilled(killed) {
    this.chatKilled = !!killed;
    if (this.chatKilled) {
      this.chatHistory.length = 0;
      this.broadcastAuthed({ chat: { enabled: false } });
    }
  }

  configureTier(tier, cap) {
    const spec = TIERS[tier] || TIERS.room;
    this.tier = tier in TIERS ? tier : "room";
    if (typeof cap === "number" && Number.isInteger(cap)) {
      this.cap = Math.min(spec.max, Math.max(spec.min, cap));
    } else {
      this.cap = spec.defaultCap;
    }
  }

  async ensureMeta(door) {
    if (!this.door && door) this.door = door;
    const saved = await this.state.storage.get("meta");
    if (saved) {
      this.door = saved.door || this.door;
      this.tier = saved.tier || this.tier;
      this.cap = saved.cap || this.cap;
      this.ended = !!saved.ended;
    }
  }

  async saveMeta() {
    await this.state.storage.put("meta", {
      door: this.door,
      tier: this.tier,
      cap: this.cap,
      ended: this.ended,
    });
  }

  allSockets() {
    return this.state
      .getWebSockets("conn")
      .filter((ws) => ws.readyState === 1);
  }

  authedSockets() {
    return this.allSockets().filter((ws) => (ws.deserializeAttachment() || {}).authed === true);
  }

  unauthSockets() {
    return this.allSockets().filter((ws) => (ws.deserializeAttachment() || {}).authed !== true);
  }

  rosterList() {
    const out = [];
    for (const ws of this.authedSockets()) {
      const a = ws.deserializeAttachment() || {};
      if (!a.authed) continue;
      out.push({
        id: a.id,
        name: a.name,
        role: a.role,
        ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),
      });
    }
    return out;
  }

  broadcastAuthed(payload, except = null) {
    const wire = JSON.stringify(payload);
    for (const ws of this.authedSockets()) {
      if (ws === except) continue;
      try {
        ws.send(wire);
      } catch {}
    }
  }

  async fetch(request) {
    const url = new URL(request.url);
    const doorHeader = request.headers.get("X-Noobify-Door") || url.searchParams.get("door") || "";
    if (doorHeader && DOOR_ID.test(doorHeader)) {
      await this.ensureMeta(doorHeader);
    } else {
      await this.ensureMeta(null);
    }

    // Internal instant chat kill switch (not exposed directly to unauthenticated users).
    if (url.pathname === "/internal/chat-kill" && request.method === "POST") {
      let body = {};
      try {
        body = await request.json();
      } catch {}
      this.setChatKilled(body.disabled !== false);
      return jsonResponse({ ok: true, chatEnabled: this.chatEnabled() });
    }

    // Internal configuration endpoint (used by matchmaker/radio/worker setup).
    if (url.pathname === "/internal/config" && request.method === "POST") {
      let body = {};
      try {
        body = await request.json();
      } catch {
        return jsonResponse({ error: "bad_json" }, 400);
      }
      if (body.door && DOOR_ID.test(body.door)) this.door = body.door;
      if (body.tier) this.configureTier(body.tier, body.cap);
      await this.saveMeta();
      return jsonResponse({ ok: true, door: this.door, tier: this.tier, cap: this.cap });
    }

    if (url.pathname === "/internal/close" && request.method === "POST") {
      await this.closeRoom();
      return jsonResponse({ ok: true, ended: true });
    }

    // Mint a short-lived, single-use join ticket.
    if (url.pathname === "/join" && request.method === "POST") {
      if (!isAllowedOrigin(request, this.env)) {
        return jsonResponse({ error: "origin_not_allowed" }, 403);
      }
      if (this.ended) {
        return jsonResponse({ error: "room_ended" }, 410);
      }
      let body = {};
      try {
        body = await request.json();
      } catch {}
      if (body.tier && this.authedSockets().length === 0) {
        this.configureTier(body.tier, body.cap);
        await this.saveMeta();
      }
      const currentCount = this.authedSockets().length;
      if (currentCount >= this.cap) {
        if (this.tier === "radio" && TIERS.radio.overflow) {
          const copyMatch = /-overflow-(\d+)$/.exec(this.door || "");
          const nextCopy = copyMatch ? Number(copyMatch[1]) + 1 : 1;
          return jsonResponse({
            overflow: true,
            redirect_door: overflowDoor(this.door || "radio", nextCopy),
            cap: this.cap,
          }, 200);
        }
        return jsonResponse({ error: "room_full", cap: this.cap }, 429);
      }

      const role = VALID_ROLES.has(body.role) ? body.role : "listener";
      const name = clean(body.name || "Listener", 32) || "Listener";
      const ip = request.headers.get("CF-Connecting-IP") || "";
      if (this.moderation && ip && (await this.moderation.isIpBanned(this.state.storage, ip))) {
        return jsonResponse({ error: "banned" }, 403);
      }

      const ticket = randomToken(32);
      const hash = await sha256Hex(ticket);
      const now = Date.now();
      const exp = now + TICKET_TTL_MS;
      const memberId = randomToken(12);
      const rec = {
        room: this.door,
        role,
        name,
        memberId,
        exp,
        createdAt: now,
      };
      await this.state.storage.put("tk:" + hash, rec);
      await this.scheduleAlarm();
      return jsonResponse({
        ticket,
        expires_at: exp,
        room: this.door,
        role,
        tier: this.tier,
        cap: this.cap,
        chat_enabled: this.chatEnabled(),
      }, 200);
    }

    // WebSocket upgrade: ticket MUST NOT appear in URL.
    if (url.pathname === "/ws") {
      if (request.headers.get("Upgrade") !== "websocket") {
        return new Response("websocket only\n", { status: 426 });
      }
      if (!isAllowedOrigin(request, this.env)) {
        return jsonResponse({ error: "origin_not_allowed" }, 403);
      }
      if (url.searchParams.has("ticket") || url.searchParams.has("token") || url.searchParams.has("t")) {
        return jsonResponse({ error: "ticket_in_url_forbidden" }, 400);
      }
      if (this.ended) {
        return jsonResponse({ error: "room_ended" }, 410);
      }
      this.expireUnauthSockets(Date.now());
      if (this.unauthSockets().length >= MAX_UNAUTH_SOCKETS) {
        return jsonResponse({ error: "too_many_pending" }, 429);
      }
      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair);
      const ip = request.headers.get("CF-Connecting-IP") || "";
      this.state.acceptWebSocket(server, ["conn"]);
      server.serializeAttachment({
        authed: false,
        at: Date.now(),
        // IP is kept only temporarily on the unauth socket in memory/attachment until
        // hashed with room salt during auth, then immediately cleared.
        pendingIp: ip ? await this.hashIpIfModeration(ip) : null,
      });
      await this.scheduleAlarm();
      return new Response(null, { status: 101, webSocket: client });
    }

    return jsonResponse({ error: "not_found" }, 404);
  }

  async hashIpIfModeration(ip) {
    if (this.moderation && typeof this.moderation.hashIp === "function") {
      return await this.moderation.hashIp(this.state.storage, ip);
    }
    return null;
  }

  async webSocketMessage(ws, message) {
    if (typeof message !== "string" || ENCODER.encode(message).byteLength > MAX_FRAME_BYTES) {
      try {
        ws.send(JSON.stringify({ error: "frame_too_big" }));
      } catch {}
      ws.close(1009, "too big");
      return;
    }
    let msg;
    try {
      msg = JSON.parse(message);
    } catch {
      try {
        ws.send(JSON.stringify({ error: "malformed_json" }));
      } catch {}
      return;
    }
    if (!isObject(msg)) {
      try {
        ws.send(JSON.stringify({ error: "invalid_frame" }));
      } catch {}
      return;
    }

    const seen = ws.deserializeAttachment() || {};
    const now = Date.now();

    // Unauthenticated sockets may ONLY send `{ auth: { ticket } }`.
    if (!seen.authed) {
      if (now - (seen.at || 0) >= AUTH_TIMEOUT_MS) {
        ws.close(4002, "auth timeout");
        return;
      }
      if (!isObject(msg.auth) || typeof msg.auth.ticket !== "string") {
        try {
          ws.send(JSON.stringify({ error: "unauthenticated" }));
        } catch {}
        ws.close(4001, "unauthenticated");
        return;
      }
      await this.handleAuth(ws, seen, msg.auth, now);
      return;
    }

    // Authenticated message routing:
    if (isObject(msg.roster_sync)) {
      ws.send(JSON.stringify({
        roster: { seq: this.rosterSeq, full: true, members: this.rosterList() },
      }));
      return;
    }

    if (isObject(msg.now)) {
      if (seen.role !== "host" && seen.role !== "cohost") {
        ws.send(JSON.stringify({ error: "forbidden" }));
        return;
      }
      const checked = validateNow(msg.now);
      if (!checked.ok) {
        ws.send(JSON.stringify({ error: checked.error }));
        return;
      }
      this.now = checked.now;
      this.broadcastAuthed({ now: this.now });
      return;
    }

    if (isObject(msg.react)) {
      await this.handleReact(ws, seen, msg.react, now);
      return;
    }

    if (isObject(msg.chat)) {
      await this.handleChat(ws, seen, msg.chat, now);
      return;
    }

    if (this.moderation && typeof this.moderation.handleMessage === "function") {
      const handled = await this.moderation.handleMessage(this, ws, seen, msg, now);
      if (handled) return;
    }

    if (this.pseudonym && typeof this.pseudonym.handleMessage === "function") {
      const handled = await this.pseudonym.handleMessage(this, ws, seen, msg, now);
      if (handled) return;
    }

    ws.send(JSON.stringify({ error: "unknown_message" }));
  }

  async handleAuth(ws, seen, auth, now) {
    const ticket = auth.ticket;
    if (!TICKET_RE.test(ticket)) {
      ws.send(JSON.stringify({ error: "invalid_ticket" }));
      ws.close(4003, "invalid ticket");
      return;
    }
    const hash = await sha256Hex(ticket);
    const key = "tk:" + hash;
    const rec = await this.state.storage.get(key);
    // Delete immediately regardless of validity to enforce single-use.
    if (rec) await this.state.storage.delete(key);

    if (!rec || rec.room !== this.door || now > rec.exp) {
      ws.send(JSON.stringify({ error: !rec ? "invalid_ticket" : rec.room !== this.door ? "wrong_room" : "ticket_expired" }));
      ws.close(4003, "invalid ticket");
      return;
    }

    if (this.moderation && seen.pendingIp && (await this.moderation.isHashBanned(this.state.storage, seen.pendingIp))) {
      ws.send(JSON.stringify({ error: "banned" }));
      ws.close(4003, "banned");
      return;
    }

    if (this.authedSockets().length >= this.cap) {
      ws.send(JSON.stringify({ error: "room_full" }));
      ws.close(4008, "room full");
      return;
    }

    let name = rec.name;
    if (typeof auth.name === "string" && auth.name.trim()) {
      name = clean(auth.name, 32) || name;
    }
    if (this.moderation && typeof this.moderation.filterName === "function") {
      const filtered = this.moderation.filterName(name);
      if (!filtered.ok) {
        ws.send(JSON.stringify({ error: "invalid_name" }));
        ws.close(4004, "invalid name");
        return;
      }
      name = filtered.text;
    }

    const member = {
      id: rec.memberId,
      name,
      role: rec.role,
    };

    ws.serializeAttachment({
      authed: true,
      id: member.id,
      name: member.name,
      role: member.role,
      joinedAt: now,
      ipHash: seen.pendingIp || null,
    });

    this.rosterSeq += 1;
    const seq = this.rosterSeq;

    // Send full initial state to joining socket.
    ws.send(JSON.stringify({
      authed: true,
      self: member,
      room: this.door,
      tier: this.tier,
      cap: this.cap,
      chat_enabled: this.chatEnabled(),
      now: this.now,
      roster: { seq, full: true, members: this.rosterList() },
    }));

    // Broadcast roster delta to everyone else.
    this.broadcastAuthed({
      roster: { seq, prev: seq - 1, delta: { add: [member] } },
    }, ws);
  }

  async handleReact(ws, seen, react, now) {
    if (!isObject(react.e)) return;
    if (this.moderation && typeof this.moderation.allowReaction === "function") {
      if (!this.moderation.allowReaction(seen.id, now)) {
        ws.send(JSON.stringify({ error: "rate_limited", scope: "react" }));
        return;
      }
    }
    let added = 0;
    for (const [word, count] of Object.entries(react.e).slice(0, 8)) {
      if (!REACT_WORD_RE.test(word) || !Number.isInteger(count) || count < 1 || count > 5) continue;
      this.pendingReacts[word] = (this.pendingReacts[word] || 0) + count;
      added += count;
    }
    if (added > 0 && this.reactFlushDue === null) {
      this.reactFlushDue = Math.max(now, this.lastReactFlush + REACT_BATCH_MS);
      await this.scheduleAlarm();
    }
  }

  flushReactions(now = Date.now()) {
    const keys = Object.keys(this.pendingReacts);
    if (keys.length === 0) {
      this.reactFlushDue = null;
      return false;
    }
    const batch = this.pendingReacts;
    this.pendingReacts = Object.create(null);
    this.lastReactFlush = now;
    this.reactFlushDue = null;
    this.broadcastAuthed({ reacts: { e: batch, at: now } });
    return true;
  }

  async handleChat(ws, seen, chat, now) {
    // Dynamically evaluated on every frame so disabling the flag or toggling the
    // kill switch stops chat immediately in already-open rooms.
    if (!this.chatEnabled()) {
      ws.send(JSON.stringify({ error: "chat_disabled" }));
      return;
    }
    if (this.moderation && typeof this.moderation.checkChat === "function") {
      const verdict = this.moderation.checkChat(seen, chat.text, now);
      if (!verdict.ok) {
        ws.send(JSON.stringify({ error: verdict.error }));
        return;
      }
      const entry = {
        id: randomToken(8),
        from: seen.id,
        name: seen.name,
        text: verdict.text,
        at: now,
      };
      this.chatHistory.push(entry);
      if (this.chatHistory.length > MAX_CHAT_HISTORY) this.chatHistory.shift();
      this.broadcastAuthed({ chat: entry });
      return;
    }
    if (typeof chat.text !== "string") {
      ws.send(JSON.stringify({ error: "invalid_chat" }));
      return;
    }
    const text = clean(chat.text, MAX_CHAT_CHARS);
    if (!text) return;
    const entry = {
      id: randomToken(8),
      from: seen.id,
      name: seen.name,
      text,
      at: now,
    };
    this.chatHistory.push(entry);
    if (this.chatHistory.length > MAX_CHAT_HISTORY) this.chatHistory.shift();
    this.broadcastAuthed({ chat: entry });
  }

  async webSocketClose(ws) {
    try {
      if (ws.readyState !== 3) ws.close();
    } catch {}
    const seen = ws.deserializeAttachment() || {};
    if (seen.authed && seen.id) {
      this.rosterSeq += 1;
      const seq = this.rosterSeq;
      this.broadcastAuthed({
        roster: { seq, prev: seq - 1, delta: { remove: [seen.id] } },
      }, ws);
      if (this.moderation && typeof this.moderation.onLeave === "function") {
        this.moderation.onLeave(this, seen);
      }
    }
  }

  webSocketError(ws) {
    return this.webSocketClose(ws);
  }

  expireUnauthSockets(now) {
    for (const ws of this.unauthSockets()) {
      const seen = ws.deserializeAttachment() || {};
      if (!seen.authed && now - (seen.at || 0) >= AUTH_TIMEOUT_MS) {
        try {
          ws.close(4002, "auth timeout");
        } catch {}
      }
    }
  }

  async expireTickets(now) {
    const tickets = await this.state.storage.list({ prefix: "tk:" });
    const expired = [];
    for (const [k, v] of tickets) {
      if (!v || now > v.exp) expired.push(k);
    }
    if (expired.length > 0) await this.state.storage.delete(expired);
  }

  async scheduleAlarm() {
    const due = [];
    for (const ws of this.unauthSockets()) {
      const seen = ws.deserializeAttachment() || {};
      if (!seen.authed && seen.at) due.push(seen.at + AUTH_TIMEOUT_MS);
    }
    if (this.reactFlushDue !== null) due.push(this.reactFlushDue);
    const tickets = await this.state.storage.list({ prefix: "tk:" });
    for (const [, v] of tickets) {
      if (v && v.exp) due.push(v.exp + 1);
    }
    if (due.length > 0) {
      await this.state.storage.setAlarm(Math.min(...due));
    } else {
      await this.state.storage.deleteAlarm();
    }
  }

  async alarm() {
    const now = Date.now();
    this.expireUnauthSockets(now);
    await this.expireTickets(now);
    if (this.reactFlushDue !== null && now >= this.reactFlushDue) {
      this.flushReactions(now);
    }
    await this.scheduleAlarm();
  }

  async closeRoom() {
    this.ended = true;
    this.chatHistory.length = 0;
    this.pendingReacts = Object.create(null);
    for (const ws of this.authedSockets().concat(this.unauthSockets())) {
      try {
        ws.send(JSON.stringify({ ended: true }));
        ws.close(4001, "ended");
      } catch {}
    }
    // Wipe all storage (including tickets, salted IP bans, etc.) on room close.
    await this.state.storage.deleteAll();
    await this.state.storage.put("meta", { door: this.door, tier: this.tier, cap: this.cap, ended: true });
    await this.state.storage.deleteAlarm();
  }
}

export async function routePublicRoom(request, env, url) {
  // POST /api/rooms/<door>/join
  const joinMatch = url.pathname.match(/^\/api\/rooms\/([^/]+)\/join$/);
  if (joinMatch) {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    const door = joinMatch[1];
    if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_room" }, 400);
    if (!env.PUBLIC_ROOMS) return jsonResponse({ error: "not_configured" }, 503);
    const stub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(door));
    const headers = new Headers(request.headers);
    headers.set("X-Noobify-Door", door);
    const bodyText = await request.text();
    return await stub.fetch(new Request("https://public-room/join", {
      method: "POST",
      headers,
      body: bodyText,
    }));
  }

  // GET /api/rooms/<door>/ws
  const wsMatch = url.pathname.match(/^\/api\/rooms\/([^/]+)\/ws$/);
  if (wsMatch) {
    const door = wsMatch[1];
    if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_room" }, 400);
    if (!env.PUBLIC_ROOMS) return jsonResponse({ error: "not_configured" }, 503);
    const stub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(door));
    const headers = new Headers(request.headers);
    headers.set("X-Noobify-Door", door);
    const target = new URL("https://public-room/ws");
    target.search = url.search;
    return await stub.fetch(new Request(target.toString(), {
      method: request.method,
      headers,
    }));
  }

  return null;
}
