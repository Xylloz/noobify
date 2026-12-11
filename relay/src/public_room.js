// Public listening rooms:
// - Host identity minted ONLY by POST /api/rooms/create (returns secret host_key once,
//   stored hashed and compared in constant time). Public /join ignores role/tier/cap
//   and always mints listener (or host only with valid X-Noobify-Host-Key).
// - Duet strangers and radio/duet tiers come ONLY from internal HMAC-signed calls.
// - Single-use tickets redeemed atomically via storage.delete() boolean; one ticket per socket.
// - Hibernation-safe: loaded under blockConcurrencyWhile; persists meta, now, mod:state,
//   rosterSeq, salted bans/mutes, and pseudonym challenges. Chat text is NEVER persisted.
// - Relay-wide fail-closed chat kill switch checked against Directory + local meta.chatKilled.
// - Empty-room wipe on close: unauth /ws writes ZERO storage keys; first write & last leave
//   schedule an empty-room alarm that calls closeRoom() -> storage.deleteAll().
// - Art URL host allowlist, broadcast text filtering, 7.6 KB now cap, chunked 128-key deletes,
//   per-address pending-socket cap, and per-socket frame token bucket persisted in attachments.

import { clean } from "./clean.js";
import { RoomModeration, sanitizePlainText, containsBlockedWord, takeBucketToken } from "./moderation.js";
import { RoomPseudonym } from "./pseudonym.js";
import { DIRECTORY_NAME } from "./directory.js";
import {
  MIN_SECRET_LEN,
  randomToken,
  sha256Hex,
  constantTimeEqual,
  signInternalAuth,
  verifyInternalAuth,
  clientIpFromRequest,
  readJsonBody,
  deleteKeysInChunks,
  jsonResponse,
  isPlainObject,
  safeString,
} from "./auth_utils.js";

export { randomToken, sha256Hex };

export const DOOR_ID = /^[A-Za-z0-9_-]{8,64}$/;
export const TICKET_RE = /^[A-Za-z0-9_-]{32,64}$/;
export const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
export const REACT_WORD_RE = /^[a-z]{1,12}$/;

export const TICKET_TTL_MS = 30_000;
export const AUTH_TIMEOUT_MS = 5_000;
export const MAX_UNAUTH_SOCKETS = 32;
export const MAX_UNAUTH_PER_IP = 4;
export const REACT_BATCH_MS = 500;
export const MAX_FRAME_BYTES = 8 * 1024;
export const MAX_NOW_BYTES = 7600;
export const MAX_CHAT_CHARS = 240;
export const MAX_CHAT_HISTORY = 50;
export const EMPTY_GRACE_MS = 30_000;
export const NEVER_JOINED_TTL_MS = 5 * 60_000;
export const HEARTBEAT_INTERVAL_MS = 30_000;
export const CHAT_STATUS_CACHE_MS = 5_000;

export const TIERS = Object.freeze({
  duet: { min: 2, max: 2, defaultCap: 2 },
  room: { min: 25, max: 50, defaultCap: 50 },
  radio: { min: 500, max: 500, defaultCap: 500, overflow: true },
});

// Strict HTTPS allowlist for track cover art so guests cannot force listeners' browsers
// to fetch arbitrary third-party URLs (IP-leak / SSRF-like tracking pixel defense).
export const ALLOWED_ART_HOSTS = new Set([
  "i.ytimg.com",
  "img.youtube.com",
  "i1.sndcdn.com",
  "i2.sndcdn.com",
  "i3.sndcdn.com",
  "i4.sndcdn.com",
  "is1-ssl.mzstatic.com",
  "i.scdn.co",
]);

const DEFAULT_ORIGINS = new Set(["https://noobify.xyz", "https://www.noobify.xyz"]);
const VALID_ROLES = new Set(["host", "cohost", "listener", "stranger"]);
const ENCODER = new TextEncoder();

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

export function validateArtUrl(raw) {
  if (typeof raw !== "string" || raw.length === 0 || raw.length > 500) return null;
  let u;
  try {
    u = new URL(raw);
  } catch {
    return null;
  }
  if (u.protocol !== "https:") return null;
  if (u.username || u.password) return null;
  if (!ALLOWED_ART_HOSTS.has(u.hostname.toLowerCase())) return null;
  if (/[\s"'<>]/.test(u.href)) return null;
  return u.href;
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
  if (!isPlainObject(track)) return { ok: false, error: "invalid_track" };
  if (typeof track.name !== "string") return { ok: false, error: "missing_track_name" };
  const name = sanitizePlainText(track.name, 200);
  if (!name) return { ok: false, error: "missing_track_name" };
  if (containsBlockedWord(name)) return { ok: false, error: "blocked_text" };
  const out = { name };
  if (track.uri !== undefined) {
    if (typeof track.uri !== "string" || !/^[a-z]+:[A-Za-z0-9:._-]{1,120}$/.test(track.uri)) {
      return { ok: false, error: "invalid_uri" };
    }
    out.uri = track.uri;
  }
  if (track.artists !== undefined) {
    if (Array.isArray(track.artists)) {
      const cleaned = [];
      for (const a of track.artists.slice(0, 10)) {
        if (typeof a !== "string") return { ok: false, error: "invalid_artists" };
        const ca = sanitizePlainText(a, 100);
        if (ca) {
          if (containsBlockedWord(ca)) return { ok: false, error: "blocked_text" };
          cleaned.push(ca);
        }
      }
      out.artists = cleaned;
    } else if (typeof track.artists === "string") {
      const ca = sanitizePlainText(track.artists, 200);
      if (containsBlockedWord(ca)) return { ok: false, error: "blocked_text" };
      out.artists = ca;
    } else {
      return { ok: false, error: "invalid_artists" };
    }
  }
  if (track.art !== undefined) {
    const art = validateArtUrl(track.art);
    if (!art) return { ok: false, error: "invalid_art" };
    out.art = art;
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
  if (!isPlainObject(now)) return { ok: false, error: "invalid_now" };
  if (ENCODER.encode(JSON.stringify({ now })).byteLength > MAX_NOW_BYTES) {
    return { ok: false, error: "now_too_big" };
  }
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
  if (isPlainObject(now.party)) {
    const party = {};
    if (typeof now.party.title === "string") {
      const title = sanitizePlainText(now.party.title, 48);
      if (containsBlockedWord(title)) return { ok: false, error: "blocked_text" };
      if (title) party.title = title;
    }
    if (isPlainObject(now.party.host) && typeof now.party.host.name === "string") {
      const hn = sanitizePlainText(now.party.host.name, 64);
      if (containsBlockedWord(hn)) return { ok: false, error: "blocked_text" };
      if (hn) party.host = { name: hn };
    }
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

export class PublicRoom {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    this.door = null;
    this.tier = "room";
    this.cap = TIERS.room.defaultCap;
    this.created = false;
    this.hostKeyHash = null;
    this.listed = false;
    this.title = "Public Room";
    this.tag = "anything";
    this.now = null;
    this.rosterSeq = 0;
    this.emptyDeadline = null;
    this.lastHeartbeatAt = 0;
    this.pendingReacts = Object.create(null);
    this.lastReactFlush = 0;
    this.reactFlushTimer = null;
    this.reactFlushDue = null;
    // Local persisted kill switch + short-lived cache of relay-wide kill switch.
    this.chatKilled = false;
    this._relayChatKilled = null; // null = unknown (fail closed!)
    this._relayChatCheckedAt = 0;
    // Ephemeral chat history: strictly in memory, NEVER written to DO storage.
    this.chatHistory = [];
    this.moderation = new RoomModeration({ trackValidator: validateTrack });
    this.pseudonym = new RoomPseudonym({ relayOrigin: this.env?.RELAY_ORIGIN });
    this.ended = false;
    this._loaded = false;
    this._loadPromise = null;

    if (typeof this.state.blockConcurrencyWhile === "function") {
      this._loadPromise = this.state.blockConcurrencyWhile(() => this._loadState());
    }
  }

  async _loadState() {
    if (this._loaded) return;
    const [meta, now, modState, rosterSeq] = await Promise.all([
      this.state.storage.get("meta"),
      this.state.storage.get("now"),
      this.state.storage.get("mod:state"),
      this.state.storage.get("rosterSeq"),
    ]);
    if (isPlainObject(meta)) {
      this.door = meta.door || this.door;
      this.tier = meta.tier || this.tier;
      this.cap = meta.cap || this.cap;
      this.created = meta.created === true;
      this.hostKeyHash = meta.hostKeyHash || null;
      this.listed = meta.listed === true;
      this.title = meta.title || this.title;
      this.tag = meta.tag || this.tag;
      this.chatKilled = meta.chatKilled === true;
      this.ended = meta.ended === true;
      this.emptyDeadline = typeof meta.emptyDeadline === "number" ? meta.emptyDeadline : null;
      this.lastHeartbeatAt = typeof meta.lastHeartbeatAt === "number" ? meta.lastHeartbeatAt : 0;
    }
    if (isPlainObject(now)) this.now = now;
    if (isPlainObject(modState)) this.moderation.importState(modState);
    if (typeof rosterSeq === "number" && Number.isInteger(rosterSeq)) this.rosterSeq = rosterSeq;
    this._loaded = true;
  }

  async ensureLoaded(door = null) {
    if (this._loadPromise) await this._loadPromise;
    else if (!this._loaded) await this._loadState();
    if (!this.door && door && DOOR_ID.test(door)) this.door = door;
  }

  async saveMeta() {
    await this.state.storage.put("meta", {
      door: this.door,
      tier: this.tier,
      cap: this.cap,
      created: this.created,
      hostKeyHash: this.hostKeyHash,
      listed: this.listed,
      title: this.title,
      tag: this.tag,
      chatKilled: this.chatKilled,
      ended: this.ended,
      emptyDeadline: this.emptyDeadline,
      lastHeartbeatAt: this.lastHeartbeatAt,
    });
  }

  async persistNow() {
    if (this.now) await this.state.storage.put("now", this.now);
    else await this.state.storage.delete("now");
  }

  async persistModState() {
    await this.state.storage.put("mod:state", this.moderation.exportState());
  }

  async persistRosterSeq() {
    await this.state.storage.put("rosterSeq", this.rosterSeq);
  }

  // Fail-closed chat check: requires PUBLIC_CHAT_ENABLED === "1", local !chatKilled,
  // AND relay-wide Directory kill switch confirmed NOT killed. If Directory is bound
  // and unreachable or errors, fails closed (returns false).
  async isChatEnabled(now = Date.now()) {
    if (this.env?.PUBLIC_CHAT_ENABLED !== "1") return false;
    if (this.chatKilled) return false;
    if (!this.env?.DIRECTORY) {
      // No Directory bound -> fail closed if DIRECTORY_SECRET is also missing, otherwise
      // allow only when running isolated unit test without DIRECTORY bound.
      return !this.env?.REQUIRE_RELAY_KILL_SWITCH;
    }
    if (this._relayChatKilled !== null && now - this._relayChatCheckedAt < CHAT_STATUS_CACHE_MS) {
      return !this._relayChatKilled;
    }
    try {
      const secret = this.env.DIRECTORY_SECRET || "";
      if (secret.length < MIN_SECRET_LEN) return false;
      const sig = await signInternalAuth(secret, "chat-status", "global", "", now);
      const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
      const res = await stub.fetch(new Request("https://directory/internal/chat-status", {
        method: "GET",
        headers: { "X-Noobify-Room-Auth": sig },
      }));
      if (!res.ok) return false; // fail closed
      const data = await res.json();
      if (typeof data.chat_killed !== "boolean") return false; // fail closed
      this._relayChatKilled = data.chat_killed;
      this._relayChatCheckedAt = now;
      return !data.chat_killed;
    } catch {
      return false; // fail closed on any error
    }
  }

  async setChatKilled(killed) {
    this.chatKilled = !!killed;
    await this.saveMeta();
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
    if (this.tier === "duet" || this.tier === "radio") {
      this.moderation.setMode("round-robin");
    }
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
      // Never include ipHash, pendingIp, or rate-limit buckets in roster!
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

  currentTrackKey() {
    if (!this.now?.track) return "";
    return `${this.now.track.name}\0${this.now.start ?? ""}`;
  }

  async heartbeatDirectory(now = Date.now(), force = false) {
    if (!this.listed || this.ended || this.moderation.delisted) return;
    if (!this.env?.DIRECTORY || typeof this.env.DIRECTORY_SECRET !== "string" || this.env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) return;
    if (!force && now - this.lastHeartbeatAt < HEARTBEAT_INTERVAL_MS) return;
    const listeners = this.authedSockets().length;
    const payload = {
      door: this.door,
      title: this.title,
      tag: this.tag,
      tier: this.tier,
      listeners,
      cap: this.cap,
      playing: this.now?.playing === true,
      momentum: listeners,
      track_name: this.now?.track?.name || "",
    };
    const raw = JSON.stringify(payload);
    try {
      const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "heartbeat", this.door, raw, now);
      const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
      await stub.fetch(new Request("https://directory/internal/heartbeat", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
        body: raw,
      }));
      this.lastHeartbeatAt = now;
    } catch {}
  }

  async delistInDirectory(remove = false) {
    if (!this.door || !this.env?.DIRECTORY || typeof this.env.DIRECTORY_SECRET !== "string" || this.env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) return;
    const raw = JSON.stringify({ door: this.door, remove });
    try {
      const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "delist", this.door, raw);
      const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
      await stub.fetch(new Request("https://directory/internal/delist", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
        body: raw,
      }));
    } catch {}
  }

  async advanceTrack(reason, now) {
    const next = this.moderation.dequeueNext();
    if (next) {
      this.now = {
        track: next.track,
        start: now,
        playing: true,
        by: next.by,
        trackEndsAt: next.track.duration_ms ? now + next.track.duration_ms : null,
        party: { title: this.title },
      };
      this.moderation.bindTrack(this.currentTrackKey());
    } else if (this.now) {
      this.now = { ...this.now, playing: false, trackEndsAt: null };
    }
    await this.persistNow();
    await this.persistModState();
    this.broadcastAuthed({ skip: { reason, next }, now: this.now, queue: this.moderation.queue });
    await this.scheduleAlarm();
  }

  async _mintTicket({ role, name, now }) {
    const ticket = randomToken(32);
    const hash = await sha256Hex(ticket);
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
    if (this.authedSockets().length === 0 && this.emptyDeadline === null) {
      this.emptyDeadline = now + NEVER_JOINED_TTL_MS;
      await this.saveMeta();
    }
    await this.scheduleAlarm();
    return { ticket, expires_at: exp, memberId };
  }

  async fetch(request) {
    const url = new URL(request.url);
    const doorHeader = request.headers.get("X-Noobify-Door") || "";
    await this.ensureLoaded(doorHeader);
    const now = Date.now();
    const secret = this.env.DIRECTORY_SECRET || "";

    // Internal create: called ONLY by POST /api/rooms/create (HMAC tag: "create").
    if (url.pathname === "/internal/create" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "create", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      if (this.created || this.ended) {
        return jsonResponse({ error: "room_exists" }, 409);
      }
      const b = parsed.body;
      this.created = true;
      this.configureTier("room", typeof b.cap === "number" ? b.cap : TIERS.room.defaultCap);
      this.hostKeyHash = safeString(b.host_key_hash);
      this.listed = b.listed === true;
      const rawTitle = safeString(b.title, "Public Room");
      const cleanTitle = sanitizePlainText(rawTitle, 48) || "Public Room";
      if (containsBlockedWord(cleanTitle)) return jsonResponse({ error: "blocked_text" }, 400);
      this.title = cleanTitle;
      const rawTag = safeString(b.tag, "anything").toLowerCase();
      this.tag = /^[a-z0-9-]{1,24}$/.test(rawTag) ? rawTag : "anything";
      this.emptyDeadline = now + NEVER_JOINED_TTL_MS;
      await this.saveMeta();
      await this.persistModState();
      const hostName = sanitizePlainText(safeString(b.name, "Host"), 32) || "Host";
      const tk = await this._mintTicket({ role: "host", name: hostName, now });
      await this.heartbeatDirectory(now, true);
      return jsonResponse({
        ok: true,
        door: this.door,
        tier: this.tier,
        cap: this.cap,
        ticket: tk.ticket,
        expires_at: tk.expires_at,
      });
    }

    // Internal single-RPC duet setup + both stranger tickets (cuts DO requests & alarms by 3x).
    if (url.pathname === "/internal/duet-init" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "duet-init", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const b = parsed.body;
      if (b.door && DOOR_ID.test(b.door)) this.door = b.door;
      this.configureTier("duet", 2);
      this.listed = false;
      this.created = true;
      this.emptyDeadline = now + NEVER_JOINED_TTL_MS;
      const nameA = sanitizePlainText(safeString(b.name_a, "Stranger"), 32) || "Stranger";
      const nameB = sanitizePlainText(safeString(b.name_b, "Stranger"), 32) || "Stranger";
      const exp = now + TICKET_TTL_MS;
      const tA = randomToken(32);
      const tB = randomToken(32);
      const [hA, hB] = await Promise.all([sha256Hex(tA), sha256Hex(tB)]);
      await this.saveMeta();
      await this.persistModState();
      await this.state.storage.put("tk:" + hA, { room: this.door, role: "stranger", name: nameA, memberId: randomToken(12), exp, createdAt: now });
      await this.state.storage.put("tk:" + hB, { room: this.door, role: "stranger", name: nameB, memberId: randomToken(12), exp, createdAt: now });
      await this.state.storage.setAlarm(exp + 1);
      return jsonResponse({
        ok: true,
        door: this.door,
        a_ticket: tA,
        b_ticket: tB,
        expires_at: exp,
      });
    }

    // Internal configuration (duet/radio setup by matchmaker/radio; HMAC tag: "config").
    if (url.pathname === "/internal/config" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "config", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const b = parsed.body;
      if (b.door && DOOR_ID.test(b.door)) this.door = b.door;
      if (b.tier) this.configureTier(b.tier, b.cap);
      if (typeof b.title === "string") this.title = sanitizePlainText(b.title, 48) || this.title;
      if (typeof b.tag === "string" && /^[a-z0-9-]{1,24}$/.test(b.tag)) this.tag = b.tag;
      this.listed = b.listed === true;
      this.created = true;
      if (this.emptyDeadline === null && this.authedSockets().length === 0) {
        this.emptyDeadline = now + NEVER_JOINED_TTL_MS;
      }
      await this.saveMeta();
      await this.persistModState();
      await this.scheduleAlarm();
      return jsonResponse({ ok: true, door: this.door, tier: this.tier, cap: this.cap });
    }

    // Internal join (mints stranger/radio tickets; NOT blocked by REQUIRE_ORIGIN; HMAC tag: "internal-join").
    if (url.pathname === "/internal/join" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "internal-join", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      if (this.ended) return jsonResponse({ error: "room_ended" }, 410);
      const b = parsed.body;
      const role = VALID_ROLES.has(b.role) ? b.role : "listener";
      const name = sanitizePlainText(safeString(b.name, "Stranger"), 32) || "Stranger";
      if (this.authedSockets().length >= this.cap) {
        return jsonResponse({ error: "room_full", cap: this.cap }, 429);
      }
      const tk = await this._mintTicket({ role, name, now });
      return jsonResponse({
        ticket: tk.ticket,
        expires_at: tk.expires_at,
        room: this.door,
        role,
        tier: this.tier,
        cap: this.cap,
        chat_enabled: await this.isChatEnabled(now),
      });
    }

    // Internal local chat kill switch (HMAC tag: "chat-kill").
    if (url.pathname === "/internal/chat-kill" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "chat-kill", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      await this.setChatKilled(parsed.body.disabled !== false);
      return jsonResponse({ ok: true, chatEnabled: await this.isChatEnabled(now) });
    }

    // Internal close (HMAC tag: "close").
    if (url.pathname === "/internal/close" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "close", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      await this.closeRoom();
      return jsonResponse({ ok: true, ended: true });
    }

    // Public join: ALWAYS ignores client role/tier/cap; mints listener (or host ONLY with
    // valid X-Noobify-Host-Key matching stored hostKeyHash in constant time).
    if (url.pathname === "/join" && request.method === "POST") {
      if (!isAllowedOrigin(request, this.env)) {
        return jsonResponse({ error: "origin_not_allowed" }, 403);
      }
      if (this.ended) {
        return jsonResponse({ error: "room_ended" }, 410);
      }
      if (!this.created) {
        return jsonResponse({ error: "room_not_found" }, 404);
      }
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const body = parsed.body;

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

      const ip = clientIpFromRequest(request);
      if (await this.moderation.isIpBanned(this.state.storage, ip)) {
        return jsonResponse({ error: "banned" }, 403);
      }

      // Role comes ONLY from server-verified host key, never from body.role!
      let role = "listener";
      const suppliedHostKey = request.headers.get("X-Noobify-Host-Key") || "";
      if (suppliedHostKey && this.hostKeyHash) {
        const suppliedHash = await sha256Hex(suppliedHostKey);
        if (constantTimeEqual(suppliedHash, this.hostKeyHash)) {
          role = "host";
        } else {
          return jsonResponse({ error: "invalid_host_key" }, 403);
        }
      }

      const rawName = safeString(body.name, "Listener");
      const nameCheck = this.moderation.filterName(rawName);
      if (!nameCheck.ok) {
        return jsonResponse({ error: nameCheck.error }, 400);
      }

      const tk = await this._mintTicket({ role, name: nameCheck.text, now });
      return jsonResponse({
        ticket: tk.ticket,
        expires_at: tk.expires_at,
        room: this.door,
        role,
        tier: this.tier,
        cap: this.cap,
        chat_enabled: await this.isChatEnabled(now),
      }, 200);
    }

    // WebSocket upgrade: ticket MUST NOT appear in URL; writes ZERO storage keys!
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
      this.expireUnauthSockets(now);
      const pending = this.unauthSockets();
      if (pending.length >= MAX_UNAUTH_SOCKETS) {
        return jsonResponse({ error: "too_many_pending" }, 429);
      }
      const ip = clientIpFromRequest(request);
      // Read-only IP hash (does NOT create salt in storage -> unauth /ws writes ZERO keys!).
      const ipHash = await this.moderation.hashIpReadOnly(this.state.storage, ip);
      const ipKey = ipHash || (await sha256Hex("unauth:" + ip)).slice(0, 16);
      const sameIpPending = pending.filter((s) => (s.deserializeAttachment() || {}).ipKey === ipKey).length;
      if (sameIpPending >= MAX_UNAUTH_PER_IP) {
        return jsonResponse({ error: "too_many_pending_from_ip" }, 429);
      }
      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair);
      this.state.acceptWebSocket(server, ["conn"]);
      server.serializeAttachment({
        authed: false,
        at: now,
        ipKey,
        pendingIp: ipHash,
        // Keep normalized IP only transiently until auth hashes it with room salt,
        // then immediately erase it from attachment!
        rawNormIp: ipHash ? null : ip,
      });
      await this.scheduleAlarm();
      return new Response(null, { status: 101, webSocket: client });
    }

    return jsonResponse({ error: "not_found" }, 404);
  }

  async webSocketMessage(ws, message) {
    await this.ensureLoaded();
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
    if (!isPlainObject(msg)) {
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
      if (!isPlainObject(msg.auth) || typeof msg.auth.ticket !== "string") {
        try {
          ws.send(JSON.stringify({ error: "unauthenticated" }));
        } catch {}
        ws.close(4001, "unauthenticated");
        return;
      }
      await this.handleAuth(ws, seen, msg.auth, now);
      return;
    }

    // One ticket per socket: reject any second auth attempt.
    if (msg.auth !== undefined) {
      ws.send(JSON.stringify({ error: "already_authenticated" }));
      return;
    }

    // Auto-advance queued track if current track has ended.
    if (this.now?.playing && this.now.trackEndsAt && now >= this.now.trackEndsAt) {
      await this.advanceTrack("track_ended", now);
    }

    // Per-socket general frame token bucket (persisted in WS attachment across hibernation).
    const frameRes = takeBucketToken(seen.rlFrame, 20, 10, now, 1);
    seen.rlFrame = frameRes.state;
    ws.serializeAttachment(seen);
    if (!frameRes.allowed) {
      ws.send(JSON.stringify({ error: "rate_limited", scope: "frame" }));
      return;
    }

    if (isPlainObject(msg.roster_sync)) {
      ws.send(JSON.stringify({
        roster: { seq: this.rosterSeq, full: true, members: this.rosterList() },
      }));
      return;
    }

    // Duet next-stranger escape hatch: either stranger can leave/next at any time.
    if (msg.next_stranger === true && this.tier === "duet") {
      ws.send(JSON.stringify({ leaving_for_next: true }));
      ws.close(1000, "next stranger");
      await this.webSocketClose(ws);
      return;
    }

    if (isPlainObject(msg.now)) {
      const canSetNow = seen.role === "host" || seen.role === "cohost" || (this.tier === "duet" && seen.role === "stranger");
      if (!canSetNow) {
        ws.send(JSON.stringify({ error: "forbidden" }));
        return;
      }
      const checked = validateNow(msg.now);
      if (!checked.ok) {
        ws.send(JSON.stringify({ error: checked.error }));
        return;
      }
      const nextNow = {
        ...checked.now,
        by: seen.id,
        trackEndsAt: checked.now.playing && checked.now.track?.duration_ms
          ? (checked.now.start ?? now) + checked.now.track.duration_ms
          : null,
      };
      this.now = nextNow;
      this.moderation.bindTrack(this.currentTrackKey());
      await this.persistNow();
      await this.persistModState();
      this.broadcastAuthed({ now: this.now });
      await this.heartbeatDirectory(now);
      await this.scheduleAlarm();
      return;
    }

    if (isPlainObject(msg.react)) {
      await this.handleReact(ws, seen, msg.react, now);
      return;
    }

    if (isPlainObject(msg.chat)) {
      await this.handleChat(ws, seen, msg.chat, now);
      return;
    }

    if (await this.moderation.handleMessage(this, ws, seen, msg, now, validateTrack)) {
      return;
    }

    if (await this.pseudonym.handleMessage(this, ws, seen, msg, now)) {
      return;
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
    // Atomic single-use consumption using the boolean return of storage.delete().
    const deleted = rec ? await this.state.storage.delete(key) : false;

    if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {
      const err = !rec || !deleted ? "invalid_ticket" : rec.room !== this.door ? "wrong_room" : "ticket_expired";
      ws.send(JSON.stringify({ error: err }));
      ws.close(4003, "invalid ticket");
      return;
    }

    // Hash IP with room salt now (only on valid ticket redemption) and discard raw IP.
    const ipHash = seen.pendingIp || (seen.rawNormIp ? await this.moderation.hashIp(this.state.storage, seen.rawNormIp) : null);

    if (ipHash && (await this.moderation.isHashBanned(this.state.storage, ipHash))) {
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
      const filtered = this.moderation.filterName(auth.name);
      if (!filtered.ok) {
        ws.send(JSON.stringify({ error: filtered.error }));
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
      ipHash,
      rlFrame: null,
      rlChat: null,
      rlReact: null,
    });

    // Clear empty deadline since room is now occupied.
    if (this.emptyDeadline !== null) {
      this.emptyDeadline = null;
      await this.saveMeta();
    }

    this.rosterSeq += 1;
    await this.persistRosterSeq();
    const seq = this.rosterSeq;

    ws.send(JSON.stringify({
      authed: true,
      self: member,
      room: this.door,
      tier: this.tier,
      cap: this.cap,
      mode: this.moderation.mode,
      chat_enabled: await this.isChatEnabled(now),
      now: this.now,
      queue: this.moderation.queue,
      roster: { seq, full: true, members: this.rosterList() },
    }));

    this.broadcastAuthed({
      roster: { seq, prev: seq - 1, delta: { add: [member] } },
    }, ws);

    await this.heartbeatDirectory(now, true);
    await this.scheduleAlarm();
  }

  async handleReact(ws, seen, react, now) {
    if (!isPlainObject(react.e)) return;
    if (!this.moderation.allowReaction(seen.id, now, seen)) {
      ws.serializeAttachment(seen);
      ws.send(JSON.stringify({ error: "rate_limited", scope: "react" }));
      return;
    }
    ws.serializeAttachment(seen);
    let added = 0;
    for (const [word, count] of Object.entries(react.e).slice(0, 8)) {
      if (!REACT_WORD_RE.test(word) || !Number.isInteger(count) || count < 1 || count > 5) continue;
      this.pendingReacts[word] = (this.pendingReacts[word] || 0) + count;
      added += count;
    }
    if (added > 0 && this.reactFlushDue === null) {
      // Use in-memory flush schedule while awake instead of burning DO alarm writes every 500 ms!
      // Tradeoff: if the isolate is evicted during a 500 ms window, at most 500 ms of transient
      // emoji reactions are dropped, saving millions of DO alarm writes per month.
      this.reactFlushDue = Math.max(now, this.lastReactFlush + REACT_BATCH_MS);
      if (this.env?.USE_REACT_TIMER === "1" && !this.reactFlushTimer) {
        const delay = Math.max(1, this.reactFlushDue - now);
        this.reactFlushTimer = setTimeout(() => {
          this.reactFlushTimer = null;
          this.flushReactions(Date.now());
        }, delay);
      } else {
        await this.scheduleAlarm();
      }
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
    if (!(await this.isChatEnabled(now))) {
      ws.send(JSON.stringify({ error: "chat_disabled" }));
      return;
    }
    const verdict = await this.moderation.checkChat(seen, chat.text, now, this.state.storage, seen);
    ws.serializeAttachment(seen);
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
  }

  async webSocketClose(ws) {
    await this.ensureLoaded();
    try {
      if (ws.readyState !== 3) ws.close();
    } catch {}
    const seen = ws.deserializeAttachment() || {};
    if (seen.authed && seen.id) {
      this.rosterSeq += 1;
      await this.persistRosterSeq();
      const seq = this.rosterSeq;
      this.broadcastAuthed({
        roster: { seq, prev: seq - 1, delta: { remove: [seen.id] } },
      }, ws);
      await this.moderation.onLeave(this, seen);
      // If last authenticated socket left or crashed, schedule empty-room wipe!
      if (this.authedSockets().length === 0 && !this.ended) {
        this.emptyDeadline = Date.now() + EMPTY_GRACE_MS;
        await this.saveMeta();
        await this.scheduleAlarm();
      } else {
        await this.heartbeatDirectory(Date.now());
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
    if (expired.length > 0) {
      await deleteKeysInChunks(this.state.storage, expired, 128);
    }
  }

  async scheduleAlarm() {
    const due = [];
    for (const ws of this.unauthSockets()) {
      const seen = ws.deserializeAttachment() || {};
      if (!seen.authed && seen.at) due.push(seen.at + AUTH_TIMEOUT_MS);
    }
    if (this.reactFlushDue !== null && this.env?.USE_REACT_TIMER !== "1") {
      due.push(this.reactFlushDue);
    }
    if (this.now?.playing && this.now.trackEndsAt) {
      due.push(this.now.trackEndsAt);
    }
    if (this.emptyDeadline !== null && this.authedSockets().length === 0) {
      due.push(this.emptyDeadline);
    }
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
    await this.ensureLoaded();
    const now = Date.now();
    this.expireUnauthSockets(now);
    await this.expireTickets(now);
    if (this.reactFlushDue !== null && now >= this.reactFlushDue) {
      this.flushReactions(now);
    }
    if (this.now?.playing && this.now.trackEndsAt && now >= this.now.trackEndsAt) {
      await this.advanceTrack("track_ended", now);
    }
    if (this.emptyDeadline !== null && now >= this.emptyDeadline && this.authedSockets().length === 0 && !this.ended) {
      await this.closeRoom();
      return;
    }
    await this.scheduleAlarm();
  }

  async closeRoom() {
    await this.ensureLoaded();
    this.ended = true;
    this.chatHistory.length = 0;
    this.pendingReacts = Object.create(null);
    if (this.reactFlushTimer) {
      clearTimeout(this.reactFlushTimer);
      this.reactFlushTimer = null;
    }
    for (const ws of this.allSockets()) {
      try {
        ws.send(JSON.stringify({ ended: true }));
        ws.close(4001, "ended");
      } catch {}
    }
    await this.delistInDirectory(true);
    // Permanently wipe all room storage (mod:salt, ban:*, mute:*, tk:*, ps:*, mod:state, now, meta).
    await this.state.storage.deleteAll();
    await this.state.storage.deleteAlarm();
  }
}

async function checkRateLimit(env, bindingName, ip) {
  const lim = env?.[bindingName];
  if (!lim || typeof lim.limit !== "function") return true;
  try {
    return (await lim.limit({ key: ip })).success;
  } catch {
    return true;
  }
}

export async function routePublicRoom(request, env, url) {
  // POST /api/rooms/create — mints a new public room and returns secret host_key once.
  if (url.pathname === "/api/rooms/create") {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    if (!isAllowedOrigin(request, env)) {
      return jsonResponse({ error: "origin_not_allowed" }, 403);
    }
    const ip = clientIpFromRequest(request);
    if (!(await checkRateLimit(env, "OPENS", ip))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
    const parsed = await readJsonBody(request);
    if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
    const door = "pub_" + randomToken(16);
    const hostKey = randomToken(32);
    const hostKeyHash = await sha256Hex(hostKey);
    const payload = {
      door,
      host_key_hash: hostKeyHash,
      title: safeString(parsed.body.title, "Public Room"),
      tag: safeString(parsed.body.tag, "anything"),
      cap: typeof parsed.body.cap === "number" ? parsed.body.cap : TIERS.room.defaultCap,
      listed: parsed.body.listed !== false,
      name: safeString(parsed.body.name, "Host"),
    };
    const raw = JSON.stringify(payload);
    const sig = await signInternalAuth(env.DIRECTORY_SECRET, "create", door, raw);
    const stub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(door));
    const res = await stub.fetch(new Request("https://public-room/internal/create", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "X-Noobify-Door": door,
        "X-Noobify-Room-Auth": sig,
      },
      body: raw,
    }));
    if (!res.ok) return res;
    const data = await res.json();
    return jsonResponse({ ...data, host_key: hostKey }, 201);
  }

  // POST /api/rooms/<door>/join
  const joinMatch = url.pathname.match(/^\/api\/rooms\/([^/]+)\/join$/);
  if (joinMatch) {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    const door = joinMatch[1];
    if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_room" }, 400);
    const ip = clientIpFromRequest(request);
    if (!(await checkRateLimit(env, "KNOCKS", ip))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
    const parsed = await readJsonBody(request);
    if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
    const stub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(door));
    const headers = new Headers(request.headers);
    headers.set("X-Noobify-Door", door);
    return await stub.fetch(new Request("https://public-room/join", {
      method: "POST",
      headers,
      body: parsed.raw || "{}",
    }));
  }

  // GET /api/rooms/<door>/ws
  const wsMatch = url.pathname.match(/^\/api\/rooms\/([^/]+)\/ws$/);
  if (wsMatch) {
    const door = wsMatch[1];
    if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_room" }, 400);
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
