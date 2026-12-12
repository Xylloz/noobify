// Public listening rooms:
// - Host identity minted ONLY by POST /api/rooms/create (secret host_key stored hashed,
//   constant-time compared). Public /join ignores role/tier/cap, refuses duet rooms, and
//   always mints listener (or host only with valid X-Noobify-Host-Key).
// - Duet strangers & radio/duet tiers come ONLY from internal HMAC-signed calls.
// - Duet skip rule: non-owner cannot override/pause/steal a playing track via now.
// - Single-use tickets redeemed atomically via storage.delete() boolean; concurrent
//   auth on same socket blocked synchronously via WeakSet.
// - Hibernation-safe: loaded under blockConcurrencyWhile; chat text NEVER persisted;
//   nothing unhashed or unsalted ever touches a WebSocket attachment.
// - Synchronous chat token bucket BEFORE Directory kill-switch check (zero Directory
//   calls on rate-limited floods); fails closed on unbound DIRECTORY or missing row;
//   recovers automatically if missed during restore; registers all rooms (listed,
//   unlisted, duets) in Directory active_rooms for fan-out.
// - Periodic 30 s occupied-room alarm with exponential backoff on Directory outage
//   and safeSetAlarm (never schedules past times).
// - Radio rooms clear emptyDeadline on close/config, advance from deterministic clock
//   on track_ended, and refuse listener queueing.
// - Track titles & artists filter slurs/XSS/RTL only (allowing real music with ordinary
//   profanity); user names & chat filter both slurs and ordinary profanity.

import { RoomModeration, sanitizePlainText, containsBlockedWord, containsContactPivot, containsSplitContact, CONTACT_WINDOW_MESSAGES, CONTACT_WINDOW_MS, containsSlur, containsMediaUrl, takeBucketToken, MAX_TRACK_DURATION_MS } from "./moderation.js";
import { addProcessPairBlock } from "./pair_blocks.js";
import { RoomPseudonym } from "./pseudonym.js";
import { sealHandoffCode, HANDOFF_TTL_MS } from "./live_handoff.js";
import { VIBE_IDS } from "./vibes.js";
import { stationPosition, skipCurrent, pruneSkips } from "./radio_clock.js";
import { DIRECTORY_NAME, canonicalTag, getSharedChatState } from "./directory.js";
import {
  MIN_SECRET_LEN,
  randomToken,
  sha256Hex,
  hmacSha256Hex,
  constantTimeEqual,
  signInternalAuth,
  verifyInternalAuth,
  clientIpFromRequest,
  normalizeIpForReport,
  readJsonBody,
  deleteKeysInChunks,
  jsonResponse,
  isPlainObject,
  safeString,
  safeSetAlarm,
  checkLayeredRateLimit,
} from "./auth_utils.js";

export { randomToken, sha256Hex };

export const DOOR_ID = /^[A-Za-z0-9_-]{8,64}$/;
export const TICKET_RE = /^[A-Za-z0-9_-]{32,64}$/;
export const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
export const REACT_WORD_RE = /^[a-z]{1,12}$/;
// The reactions the apps send, every version included (the first 8 since 2026-11-26, then
// hundred, headphones, mindblown). Any other word is dropped, so no free text reaches a stranger.
export const REACT_WORDS = new Set(["heart", "fire", "laugh", "wow", "cry", "hands", "skull", "notes", "hundred", "headphones", "mindblown"]);
export const ALLOWED_URI_RE = /^(?:youtube|soundcloud|spotify|local|noobify):[A-Za-z0-9:._-]{1,120}$/;

export const TICKET_TTL_MS = 30_000;
export const AUTH_TIMEOUT_MS = 5_000;
export const MAX_UNAUTH_SOCKETS = 128;
export const MAX_UNAUTH_PER_IP = 36;
export const MAX_UNAUTH_PER_48 = 36;
export const MAX_SEATS_PER_IP = 32;
export const MAX_SEATS_PER_48 = 32;
export const ACTIVE_REFRESH_INTERVAL_MS = 60 * 60_000;
// R3-B4: a failed active-list refresh is retried after 5 minutes, far inside the 2 h TTL.
export const ACTIVE_REFRESH_RETRY_MS = 5 * 60_000;
export const REACT_BATCH_MS = 500;
export const MAX_FRAME_BYTES = 8 * 1024;
export const MAX_NOW_BYTES = 7600;
export const MAX_CHAT_CHARS = 240;
export const MAX_CHAT_HISTORY = 50;
export const FRAME_FLOOD_STRIKE_LIMIT = 10;
export const FRAME_FLOOD_WINDOW_MS = 10_000;
export const EMPTY_GRACE_MS = 30_000;
export const NEVER_JOINED_TTL_MS = 5 * 60_000;
// R4-B7: hard cap on total time an empty room may stay alive regardless of ticket mints.
export const MAX_EMPTY_LIFETIME_MS = 10 * 60_000;
export const HEARTBEAT_INTERVAL_MS = 30_000;
export const HEARTBEAT_MAX_BACKOFF_MS = 5 * 60_000;
export const MAX_START_FUTURE_SKEW_MS = 60_000;
// Radio dead-track response: distinct listeners whose player failed within this long of a
// song's start, at least 2 and half the room, take the song out for a day; at most 10%
// of a station can be out at once.
export const RADIO_EMBED_WINDOW_MS = 10_000;
export const RADIO_SKIP_MAX_RATIO = 0.1;
// Duet free text: one full song together on the relay's own clock, then both opt in.
export const UNLOCK_MIN_TRACK_MS = 60_000;
export const UNLOCK_START_SLACK_MS = 5_000;
export const DUET_CHAT_MAX_CHARS = 160;
export const DUET_CHAT_BURST = 2;
export const DUET_CHAT_PER_SEC = 1 / 3;
// Fixed reactions a stranger can send before any free text (no user text inside): a few
// words, and one "vibe_<id>" chip per shared vibe. Songs are suggested with queue_add.
export const CHIP_IDS = Object.freeze([
  "hi", "this_slaps", "same_vibe", "late_night", "dedicate_next", "good_pick", "more_like_this", "not_for_me", "bye",
  ...VIBE_IDS.map((v) => `vibe_${v}`),
]);
const CHIP_SET = new Set(CHIP_IDS);

export const TIERS = Object.freeze({
  duet: { min: 2, max: 2, defaultCap: 2 },
  room: { min: 25, max: 50, defaultCap: 50 },
  radio: { min: 500, max: 500, defaultCap: 500, overflow: true },
});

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
const DIRECT_DO_CALL = Symbol.for("noobify.directDoCall");

// Build one shared RFC 6455 unmasked server->client FIN+text frame Buffer per broadcast
// so broadcasting to N sockets avoids re-framing N times.
function buildWsTextFrame(payloadBuf) {
  const len = payloadBuf.length;
  let headerLen;
  if (len < 126) headerLen = 2;
  else if (len < 65536) headerLen = 4;
  else headerLen = 10;
  const frame = Buffer.allocUnsafe(headerLen + len);
  frame[0] = 0x81; // FIN | text opcode
  if (len < 126) {
    frame[1] = len;
  } else if (len < 65536) {
    frame[1] = 126;
    frame[2] = (len >> 8) & 0xff;
    frame[3] = len & 0xff;
  } else {
    frame[1] = 127;
    frame[2] = 0;
    frame[3] = 0;
    frame[4] = 0;
    frame[5] = 0;
    frame[6] = (len >>> 24) & 0xff;
    frame[7] = (len >>> 16) & 0xff;
    frame[8] = (len >>> 8) & 0xff;
    frame[9] = len & 0xff;
  }
  payloadBuf.copy(frame, headerLen);
  return frame;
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

// Blocker 10 decision: track titles and artists filter SLURS + XSS + RTL only, NOT ordinary
// profanity, so real music ("Bitches Brew", "Pussycat Dolls", "Dick Dale", etc.) gets through!
export function hasPlayableId(track) {
  return !!(track && (track.yt_id || track.sc_url || track.uri));
}

export function validateTrack(track) {
  if (!isPlainObject(track)) return { ok: false, error: "invalid_track" };
  // Rule Z: no field may carry a media stream's address.
  for (const v of [track.name, track.uri, track.art, track.sc_url, track.yt_id, ...(Array.isArray(track.artists) ? track.artists : [track.artists])]) {
    if (typeof v === "string" && containsMediaUrl(v)) return { ok: false, error: "media_url_forbidden" };
  }
  if (typeof track.name !== "string") return { ok: false, error: "missing_track_name" };
  const name = sanitizePlainText(track.name, 200);
  if (!name) return { ok: false, error: "missing_track_name" };
  // R4-B8: never join spaced letters in track titles/artists (e.g. "Prelude in F, A, G").
  if (containsSlur(name, { joinSpacedLetters: false })) return { ok: false, error: "blocked_text" };
  const out = { name };
  if (track.uri !== undefined) {
    if (typeof track.uri !== "string" || !ALLOWED_URI_RE.test(track.uri)) {
      return { ok: false, error: "invalid_uri" };
    }
    if (containsSlur(track.uri, { joinSpacedLetters: false })) return { ok: false, error: "blocked_text" };
    out.uri = track.uri;
  }
  if (track.artists !== undefined) {
    if (Array.isArray(track.artists)) {
      const cleaned = [];
      for (const a of track.artists.slice(0, 10)) {
        if (typeof a !== "string") return { ok: false, error: "invalid_artists" };
        const ca = sanitizePlainText(a, 100);
        if (ca) {
          if (containsSlur(ca, { joinSpacedLetters: false })) return { ok: false, error: "blocked_text" };
          cleaned.push(ca);
        }
      }
      out.artists = cleaned;
    } else if (typeof track.artists === "string") {
      const ca = sanitizePlainText(track.artists, 200);
      if (containsSlur(ca, { joinSpacedLetters: false })) return { ok: false, error: "blocked_text" };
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
    if (containsSlur(sc, { joinSpacedLetters: false })) return { ok: false, error: "blocked_text" };
    out.sc_url = sc;
  }
  // A track nothing can play is only text: it may not carry contact details either.
  if (!hasPlayableId(out) && trackHasContact(out)) return { ok: false, error: "blocked_text" };
  return { ok: true, track: out };
}

// Contact details in a track's title or artists (used on every duet track, playable or not).
export function trackHasContact(track) {
  const texts = [track?.name, ...(Array.isArray(track?.artists) ? track.artists : [track?.artists || ""])];
  return texts.some((t) => typeof t === "string" && t && containsContactPivot(t));
}

// R2-B2: two strangers in a duet may only share tracks that play, and no track text there may
// carry contact details, whatever id it has.
export function validateDuetTrack(track) {
  const checked = validateTrack(track);
  if (!checked.ok) return checked;
  if (!hasPlayableId(checked.track)) return { ok: false, error: "playable_id_required" };
  if (trackHasContact(checked.track)) return { ok: false, error: "blocked_text" };
  return checked;
}

export function validateNow(now, nowMs = Date.now()) {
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
    if (typeof now.start !== "number" || !Number.isFinite(now.start) || now.start < 0 || now.start > nowMs + MAX_START_FUTURE_SKEW_MS) {
      return { ok: false, error: "invalid_start" };
    }
    out.start = now.start;
  }
  out.playing = now.playing === true;
  if (isPlainObject(now.party)) {
    const party = {};
    if (typeof now.party.title === "string") {
      const title = sanitizePlainText(now.party.title, 48);
      if (containsBlockedWord(title) || containsContactPivot(title) || containsMediaUrl(title)) return { ok: false, error: "blocked_text" };
      if (title) party.title = title;
    }
    if (isPlainObject(now.party.host) && typeof now.party.host.name === "string") {
      const hn = sanitizePlainText(now.party.host.name, 64);
      if (containsBlockedWord(hn) || containsContactPivot(hn) || containsMediaUrl(hn)) return { ok: false, error: "blocked_text" };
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

// What a duet needs to block its pair on a report (from the matchmaker): keyed hashes only.
const HEXISH = /^[A-Za-z0-9_\-\0]{8,140}$/;
function cleanDuetBlock(v, memberA, memberB) {
  if (!isPlainObject(v)) return null;
  const keys = Array.isArray(v.keys)
    ? v.keys.filter((e) => isPlainObject(e) && HEXISH.test(e.k || "") && Number.isInteger(e.s) && HEXISH.test(e.a || "") && HEXISH.test(e.b || "")).slice(0, 8)
      .map((e) => ({ k: e.k, s: e.s, a: e.a, b: e.b }))
    : [];
  const proc = typeof v.proc === "string" && HEXISH.test(v.proc) ? v.proc : "";
  if (keys.length === 0 && !proc) return null;
  return { keys, proc, memberA, memberB };
}

// Stored duet unlock state, or null (locked) when absent or malformed.
function readDuetUnlock(v) {
  if (!isPlainObject(v)) return null;
  const songs = Number.isInteger(v.songs) && v.songs >= 0 ? v.songs : 0;
  const optIn = Array.isArray(v.optIn) ? v.optIn.filter((x) => typeof x === "string").slice(0, 2) : [];
  const c = v.cand;
  const cand = isPlainObject(c) && typeof c.key === "string" && typeof c.endsAt === "number" && Array.isArray(c.members)
    ? { key: c.key, endsAt: c.endsAt, members: c.members.filter((x) => typeof x === "string").slice(0, 2) }
    : null;
  return { songs, optIn, cand, unlocked: v.unlocked === true && songs >= 1 && optIn.length === 2 };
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
    this.hostPaused = false;
    this.radioTracks = null;
    this.radioEpochMs = 0;
    this.radioStationId = null;
    this.radioAnchorMs = 0;
    this.radioSkip = [];
    this.radioFingerprint = "";
    this.rosterSeq = 0;
    this.emptyDeadline = null;
    this.emptySince = null;
    this.hideSynced = true;
    this.lastActiveRefreshAt = 0;
    this.activeRefreshRetryAt = 0;
    this.lastHeartbeatAt = 0;
    this.lastHeartbeatAttemptAt = 0;
    this.heartbeatFailures = 0;
    this.pendingReacts = Object.create(null);
    this.lastReactFlush = 0;
    this.reactFlushTimer = null;
    this.reactFlushDue = null;
    this.chatKilled = false;
    this.chatKilledAt = 0;
    this._chatStatusSynced = false;
    this.chatHistory = [];
    this.duetChat = null;
    this.embedFails = new Map();
    this.authingSockets = new WeakSet();
    this.frameStrikes = new Map();
    this._authedSet = null;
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
    const [meta, now, modState, rosterSeq, duetUnlock] = await Promise.all([
      this.state.storage.get("meta"),
      this.state.storage.get("now"),
      this.state.storage.get("mod:state"),
      this.state.storage.get("rosterSeq"),
      this.state.storage.get("duet:unlock"),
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
      this.hostPaused = meta.hostPaused === true;
      this.radioTracks = Array.isArray(meta.radioTracks) ? meta.radioTracks : null;
      this.radioEpochMs = typeof meta.radioEpochMs === "number" ? meta.radioEpochMs : 0;
      this.radioStationId = typeof meta.radioStationId === "string" ? meta.radioStationId : null;
      this.radioAnchorMs = typeof meta.radioAnchorMs === "number" ? meta.radioAnchorMs : this.radioEpochMs;
      this.radioSkip = Array.isArray(meta.radioSkip) ? meta.radioSkip.filter((e) => isPlainObject(e) && Number.isInteger(e.i) && typeof e.until === "number") : [];
      this.radioFingerprint = typeof meta.radioFingerprint === "string" ? meta.radioFingerprint : "";
      this.chatKilled = meta.chatKilled === true;
      this.chatKilledAt = typeof meta.chatKilledAt === "number" ? meta.chatKilledAt : 0;
      this.ended = meta.ended === true;
      this.emptyDeadline = typeof meta.emptyDeadline === "number" ? meta.emptyDeadline : null;
      this.emptySince = typeof meta.emptySince === "number" ? meta.emptySince : null;
      this.hideSynced = meta.hideSynced !== false;
      this.lastActiveRefreshAt = typeof meta.lastActiveRefreshAt === "number" ? meta.lastActiveRefreshAt : 0;
      this.activeRefreshRetryAt = typeof meta.activeRefreshRetryAt === "number" ? meta.activeRefreshRetryAt : 0;
      this.lastHeartbeatAt = typeof meta.lastHeartbeatAt === "number" ? meta.lastHeartbeatAt : 0;
      this.lastHeartbeatAttemptAt = typeof meta.lastHeartbeatAttemptAt === "number" ? meta.lastHeartbeatAttemptAt : 0;
      this.heartbeatFailures = typeof meta.heartbeatFailures === "number" ? meta.heartbeatFailures : 0;
    }
    if (isPlainObject(now)) this.now = now;
    if (isPlainObject(modState)) this.moderation.importState(modState);
    if (typeof rosterSeq === "number" && Number.isInteger(rosterSeq)) this.rosterSeq = rosterSeq;
    this.duetChat = readDuetUnlock(duetUnlock);
    this._loaded = true;
  }

  async ensureLoaded(door = null) {
    if (this._loadPromise) await this._loadPromise;
    else if (!this._loaded) await this._loadState();
    if (!this.door && door && DOOR_ID.test(door)) this.door = door;
  }

  _metaRecord() {
    return {
      door: this.door,
      tier: this.tier,
      cap: this.cap,
      created: this.created,
      hostKeyHash: this.hostKeyHash,
      listed: this.listed,
      title: this.title,
      tag: this.tag,
      hostPaused: this.hostPaused,
      radioTracks: this.radioTracks,
      radioEpochMs: this.radioEpochMs,
      radioStationId: this.radioStationId,
      radioAnchorMs: this.radioAnchorMs,
      radioSkip: this.radioSkip,
      radioFingerprint: this.radioFingerprint,
      chatKilled: this.chatKilled,
      chatKilledAt: this.chatKilledAt,
      ended: this.ended,
      emptyDeadline: this.emptyDeadline,
      emptySince: this.emptySince,
      hideSynced: this.hideSynced,
      // R3-B4: kept across reloads, so a woken room does not push its refresh another hour.
      lastActiveRefreshAt: this.lastActiveRefreshAt,
      activeRefreshRetryAt: this.activeRefreshRetryAt,
    };
  }

  async saveMeta() {
    // Advisory fix: never rewrite storage rows after room closed!
    if (this.ended && this.tier !== "radio") return;
    await this.state.storage.put("meta", this._metaRecord());
  }

  async persistNow() {
    if (this.ended && this.tier !== "radio") return;
    if (this.now) await this.state.storage.put("now", this.now);
    else await this.state.storage.delete("now");
  }

  async persistModState() {
    if (this.ended && this.tier !== "radio") return;
    await this.state.storage.put("mod:state", this.moderation.exportState());
  }

  async persistRosterSeq() {
    if (this.ended && this.tier !== "radio") return;
    await this.state.storage.put("rosterSeq", this.rosterSeq);
  }

  _patchAttachment(ws, patch) {
    const fresh = ws.deserializeAttachment() || {};
    if (fresh.closed) return;
    ws.serializeAttachment({ ...fresh, ...patch });
  }

  // Strictly fail-closed chat check; uses pushed/shared in-process state on Node to avoid
  // per-message Directory RPCs, while still stopping chat immediately everywhere (including
  // rooms loaded later or whose push failed) and recovering on restore.
  async isChatEnabled(now = Date.now()) {
    if (this.env?.PUBLIC_CHAT_ENABLED !== "1") return false;
    if (!this.env?.DIRECTORY) return false;
    const secret = this.env.DIRECTORY_SECRET || "";
    if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return false;

    try {
      let data;
      const shared = getSharedChatState(this.env.DIRECTORY);
      if (shared && (shared.killed || this._chatStatusSynced)) {
        data = { chat_killed: shared.killed, missing: false, updated_at: shared.updatedAt };
      } else {
        const sig = await signInternalAuth(secret, "chat-status", "global", "", now);
        const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
        const res = await stub.fetch(new Request("https://directory/internal/chat-status", {
          method: "GET",
          headers: { "X-Noobify-Room-Auth": sig },
        }));
        if (!res.ok) return false;
        data = await res.json();
      }
      if (data.missing === true || data.chat_killed !== false) return false;
      if (this.chatKilled) {
        // Recover if relay-wide restore happened strictly after our local kill!
        if (typeof data.updated_at === "number" && data.updated_at > this.chatKilledAt) {
          this.chatKilled = false;
          this.chatKilledAt = 0;
          await this.saveMeta();
        } else {
          return false;
        }
      }
      this._chatStatusSynced = true;
      return true;
    } catch {
      return false;
    }
  }

  async setChatKilled(killed, now = Date.now()) {
    this.chatKilled = !!killed;
    this.chatKilledAt = this.chatKilled ? now : 0;
    this._chatStatusSynced = true;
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

  _ensureAuthedSet() {
    if (this._authedSet === null) {
      this._authedSet = new Set();
      for (const ws of this.state.getWebSockets("conn")) {
        if (ws.readyState !== 1) continue;
        const a = ws.deserializeAttachment() || {};
        if (a.authed === true && !a.closed) {
          this._authedSet.add(ws);
        }
      }
    }
    return this._authedSet;
  }

  allSockets() {
    return this.state
      .getWebSockets("conn")
      .filter((ws) => ws.readyState === 1 && !(ws.deserializeAttachment() || {}).closed);
  }

  authedSockets() {
    const set = this._ensureAuthedSet();
    const conns = this.state.getWebSockets("conn");
    if (conns.length !== set.size) {
      const connSet = new Set(conns);
      for (const ws of set) {
        if (!connSet.has(ws) || ws.readyState !== 1) set.delete(ws);
      }
      for (const ws of conns) {
        if (ws.readyState !== 1 || set.has(ws)) continue;
        const a = ws.deserializeAttachment() || {};
        if (a.authed === true && !a.closed) set.add(ws);
      }
    }
    const out = [];
    for (const ws of set) {
      if (ws.readyState !== 1) {
        set.delete(ws);
        continue;
      }
      out.push(ws);
    }
    return out;
  }

  unauthSockets() {
    const set = this._ensureAuthedSet();
    return this.allSockets().filter((ws) => !set.has(ws));
  }

  rosterList() {
    const out = [];
    for (const ws of this.authedSockets()) {
      const a = ws.deserializeAttachment() || {};
      if (!a.authed || a.closed) continue;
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
    const set = this._ensureAuthedSet();
    if (set.size === 0) return;
    const wire = JSON.stringify(payload);
    let wireBuf = null;
    let preFramed = null;
    for (const ws of set) {
      if (ws === except) continue;
      if (ws.readyState !== 1) {
        set.delete(ws);
        continue;
      }
      try {
        if (ws._acceptsUtf8Buffer === true && typeof Buffer !== "undefined") {
          if (wireBuf === null) {
            wireBuf = Buffer.from(wire, "utf8");
            preFramed = buildWsTextFrame(wireBuf);
          }
          ws.send(wireBuf, preFramed);
        } else {
          ws.send(wire);
        }
      } catch {}
    }
  }

  currentTrackKey() {
    if (!this.now?.track) return "";
    const t = this.now.track;
    return `${t.name}\0${t.yt_id || t.sc_url || t.uri || ""}\0${this.now.start ?? ""}`;
  }

  async _preKeyIp(normIp, scope = "ws-ip") {
    const secret = this.env.DIRECTORY_SECRET || "";
    if (typeof secret === "string" && secret.length >= MIN_SECRET_LEN) {
      return await hmacSha256Hex(secret, `${scope}:${this.door || ""}\0${normIp}`);
    }
    return await sha256Hex(`${scope}:${this.door || ""}\0${normIp}`);
  }

  // Returns true when the Directory took the update. A duet also names its block salts, so
  // the Directory pins them again if the duet had dropped off the list (R3-B4).
  async registerActiveInDirectory(active, now = Date.now()) {
    if (!this.door || !this.env?.DIRECTORY || typeof this.env.DIRECTORY_SECRET !== "string" || this.env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) return false;
    try {
      let pinSalts = [];
      if (active && this.tier === "duet") {
        const rec = await this.state.storage.get("duet:block");
        if (isPlainObject(rec) && Array.isArray(rec.keys)) pinSalts = rec.keys.map((e) => e?.s).filter(Number.isInteger).slice(0, 8);
      }
      const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
      let ok;
      if (typeof stub[DIRECT_DO_CALL] === "function") {
        const res = await stub[DIRECT_DO_CALL]("directRegisterActiveRoom", this.door, active, now, pinSalts);
        ok = res?.ok === true;
      } else {
        const body = { door: this.door, active };
        if (pinSalts.length) body.pin_salts = pinSalts;
        const raw = JSON.stringify(body);
        const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "active-room", this.door, raw, now);
        const res = await stub.fetch(new Request("https://directory/internal/active-room", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
          body: raw,
        }));
        ok = !!res?.ok;
      }
      if (ok && active) {
        this.lastActiveRefreshAt = now;
        this.activeRefreshRetryAt = 0;
      }
      return ok;
    } catch {
      return false;
    }
  }

  // Direct in-process duet init (reachable ONLY via Symbol.for("noobify.directDoCall") on Node):
  // keeps every name/door check intact, batches meta + mod:state + memory tickets in one put().
  async directInitDuetPair({ door, nameA, nameB, block = null, now = Date.now(), skipDirectoryRegister = false }) {
    await this.ensureLoaded(door || "");
    const checkA = this.moderation.filterName(safeString(nameA, "Stranger"));
    const checkB = this.moderation.filterName(safeString(nameB, "Stranger"));
    if (!checkA.ok || !checkB.ok) {
      return { ok: false, status: 400, error: "blocked_name" };
    }
    if (door && DOOR_ID.test(door)) this.door = door;
    this.configureTier("duet", 2);
    this.listed = false;
    this.created = true;
    this.emptyDeadline = now + NEVER_JOINED_TTL_MS;
    this.lastActiveRefreshAt = now; // the matchmaker put the door on the active list at pairing
    const exp = now + TICKET_TTL_MS;
    const tA = randomToken(32);
    const tB = randomToken(32);
    const [hA, hB] = await Promise.all([sha256Hex(tA), sha256Hex(tB)]);
    const memberA = randomToken(12);
    const memberB = randomToken(12);
    const putBatch = {
      meta: this._metaRecord(),
      "mod:state": this.moderation.exportState(),
      ["tk:" + hA]: { room: this.door, role: "stranger", name: checkA.text, memberId: memberA, exp, createdAt: now },
      ["tk:" + hB]: { room: this.door, role: "stranger", name: checkB.text, memberId: memberB, exp, createdAt: now },
    };
    const blockRec = cleanDuetBlock(block, memberA, memberB);
    if (blockRec) putBatch["duet:block"] = blockRec;
    const alarmAt = Math.max(now + 1000, exp + 1);
    if (typeof this.state.storage.putAndSetAlarm === "function") {
      await this.state.storage.putAndSetAlarm(putBatch, alarmAt);
    } else {
      await this.state.storage.put(putBatch);
      await safeSetAlarm(this.state.storage, exp + 1, now, 1000);
    }
    if (!skipDirectoryRegister) {
      await this.registerActiveInDirectory(true, now);
    }
    return {
      ok: true,
      door: this.door,
      a_ticket: tA,
      b_ticket: tB,
      expires_at: exp,
    };
  }

  _nextHeartbeatIntervalMs() {
    if (this.heartbeatFailures <= 0) return HEARTBEAT_INTERVAL_MS;
    return Math.min(HEARTBEAT_MAX_BACKOFF_MS, HEARTBEAT_INTERVAL_MS * Math.pow(2, Math.min(4, this.heartbeatFailures)));
  }

  // Blocker 2 fix: records lastHeartbeatAttemptAt on EVERY attempt (even failure!) and
  // backs off exponentially on Directory outage instead of hammering in a tight loop!
  async heartbeatDirectory(now = Date.now(), force = false) {
    if (!this.listed || this.ended || this.moderation.delisted) return;
    const interval = this._nextHeartbeatIntervalMs();
    if (!force && now - this.lastHeartbeatAttemptAt < interval) return;
    this.lastHeartbeatAttemptAt = now;

    if (!this.env?.DIRECTORY || typeof this.env.DIRECTORY_SECRET !== "string" || this.env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) {
      this.heartbeatFailures = Math.min(10, this.heartbeatFailures + 1);
      return;
    }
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
      const res = await stub.fetch(new Request("https://directory/internal/heartbeat", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
        body: raw,
      }));
      if (res && res.ok) {
        this.lastHeartbeatAt = now;
        this.heartbeatFailures = 0;
      } else {
        this.heartbeatFailures = Math.min(10, this.heartbeatFailures + 1);
      }
    } catch {
      this.heartbeatFailures = Math.min(10, this.heartbeatFailures + 1);
    }
  }

  async hideForReviewInDirectory() {
    this.hideSynced = false;
    await this.saveMeta();
    if (!this.door || !this.env?.DIRECTORY || typeof this.env.DIRECTORY_SECRET !== "string" || this.env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) return false;
    const raw = JSON.stringify({ door: this.door });
    try {
      const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "hide-review", this.door, raw);
      const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
      const res = await stub.fetch(new Request("https://directory/internal/hide-review", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
        body: raw,
      }));
      if (res && res.ok) {
        this.hideSynced = true;
        await this.saveMeta();
        return true;
      }
    } catch {}
    return false;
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
    // Blocker 7 fix: radio stations advance cleanly from deterministic clock schedule!
    if (this.tier === "radio" && Array.isArray(this.radioTracks) && this.radioTracks.length > 0) {
      const nextNow = await this._radioNow(now);
      if (nextNow) {
        this.now = nextNow;
        this.moderation.bindTrack(this.currentTrackKey());
        await this.persistNow();
        this.broadcastAuthed({ skip: { reason, next: null }, now: this.now, queue: [] });
        await this.scheduleAlarm();
        return;
      }
    }
    if (this.tier === "duet") this._duetSettle(now);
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
      this.hostPaused = false;
      this.moderation.bindTrack(this.currentTrackKey());
    } else if (this.now) {
      this.now = { ...this.now, playing: false, trackEndsAt: null };
    }
    await this.persistNow();
    await this.persistModState();
    await this._duetTrackChanged(now);
    this.broadcastAuthed({ skip: { reason, next }, now: this.now, queue: this.moderation.queue });
    await this.scheduleAlarm();
  }

  // ---- Duet unlock: the relay alone decides when one full song was heard together. ----
  // A song counts only if, when the relay accepted it as now playing, both seats were
  // filled, it was at least UNLOCK_MIN_TRACK_MS long, and its start was not more than
  // UNLOCK_START_SLACK_MS before the relay's own clock (a client cannot claim a song
  // that "already played"). It then counts once the relay's clock passes its end with
  // no change of track, pause, seek, leave or embed failure in between.
  _duetState() {
    if (!this.duetChat) this.duetChat = { songs: 0, optIn: [], cand: null, unlocked: false };
    return this.duetChat;
  }

  _seatedIds() {
    return this.authedSockets().map((ws) => (ws.deserializeAttachment() || {}).id).filter(Boolean);
  }

  async _persistDuetUnlock() {
    if (this.tier !== "duet" || this.ended) return;
    await this.state.storage.put("duet:unlock", this.duetChat);
  }

  _duetStatus() {
    const st = this.duetChat || { songs: 0, optIn: [], unlocked: false };
    return { songs: st.songs, opted: st.optIn.length, unlocked: st.unlocked === true };
  }

  // Counts the candidate song if the relay's clock has passed its end. Returns true on change.
  _duetSettle(now) {
    if (this.tier !== "duet" || !this.duetChat?.cand) return false;
    const st = this.duetChat;
    if (now < st.cand.endsAt) return false;
    const seated = this._seatedIds();
    const together = st.cand.members.length === 2 && st.cand.members.every((id) => seated.includes(id));
    st.cand = null;
    if (together) st.songs += 1;
    return true;
  }

  async _duetSettleAndPersist(now) {
    if (this._duetSettle(now)) await this._persistDuetUnlock();
  }

  async _duetInvalidate() {
    if (this.tier !== "duet" || !this.duetChat?.cand) return;
    this.duetChat.cand = null;
    await this._persistDuetUnlock();
  }

  // Called whenever the relay accepts a new now; starts or drops the candidate song.
  async _duetTrackChanged(now) {
    if (this.tier !== "duet") return;
    const st = this._duetState();
    this._duetSettle(now);
    const key = this.currentTrackKey();
    if (st.cand && st.cand.key === key && this.now?.playing === true) {
      await this._persistDuetUnlock();
      return;
    }
    st.cand = null;
    const dur = this.now?.track?.duration_ms;
    const start = typeof this.now?.start === "number" ? this.now.start : now;
    const seated = this._seatedIds();
    if (
      this.now?.playing === true &&
      hasPlayableId(this.now.track) &&
      typeof dur === "number" && dur >= UNLOCK_MIN_TRACK_MS && dur <= MAX_TRACK_DURATION_MS &&
      start >= now - UNLOCK_START_SLACK_MS &&
      seated.length === 2
    ) {
      st.cand = { key, endsAt: start + dur, members: seated };
    }
    this.embedFails.clear();
    await this._persistDuetUnlock();
  }

  async handleChatOptIn(ws, seen, want, now) {
    if (this.tier !== "duet") {
      ws.send(JSON.stringify({ error: "duet_only" }));
      return;
    }
    if (this.env?.PUBLIC_CHAT_ENABLED !== "1" || !(await this.isChatEnabled(now))) {
      ws.send(JSON.stringify({ error: "chat_disabled" }));
      return;
    }
    const rl = { rlReact: seen.rlReact };
    const allowed = this.moderation.allowReaction(seen.id, now, rl);
    this._patchAttachment(ws, { rlReact: rl.rlReact });
    if (!allowed) {
      ws.send(JSON.stringify({ error: "rate_limited", scope: "react" }));
      return;
    }
    const st = this._duetState();
    this._duetSettle(now);
    if (want && st.songs < 1) {
      await this._persistDuetUnlock();
      ws.send(JSON.stringify({ error: "unlock_not_ready" }));
      return;
    }
    const others = st.optIn.filter((id) => id !== seen.id);
    st.optIn = want ? [...others, seen.id].slice(-2) : others;
    const seated = this._seatedIds();
    st.unlocked = st.songs >= 1 && seated.length === 2 && seated.every((id) => st.optIn.includes(id));
    await this._persistDuetUnlock();
    this.broadcastAuthed({ chat_unlock: this._duetStatus() });
  }

  handleChip(ws, seen, chip, now) {
    if (this.tier !== "duet") {
      ws.send(JSON.stringify({ error: "duet_only" }));
      return;
    }
    if (typeof chip.id !== "string" || !CHIP_SET.has(chip.id)) {
      ws.send(JSON.stringify({ error: "invalid_chip" }));
      return;
    }
    const rl = { rlReact: seen.rlReact };
    const allowed = this.moderation.allowReaction(seen.id, now, rl);
    this._patchAttachment(ws, { rlReact: rl.rlReact });
    if (!allowed) {
      ws.send(JSON.stringify({ error: "rate_limited", scope: "react" }));
      return;
    }
    this.broadcastAuthed({ chip: { from: seen.id, id: chip.id } });
  }

  // A seat could not play the current embed. In a duet the song no longer counts as
  // heard together; when both seats fail, the relay moves on. Carries only an error code.
  async handleEmbedFailed(ws, seen, info, now) {
    const code = Number.isInteger(info.code) && info.code >= 0 && info.code < 1000 ? info.code : 0;
    if (this.tier === "radio") {
      await this._radioEmbedFailed(ws, seen, code, now);
      return;
    }
    if (this.tier !== "duet" || !this.now?.track) {
      ws.send(JSON.stringify({ embed_failed: { noted: true, code } }));
      return;
    }
    const key = this.currentTrackKey();
    const set = this.embedFails.get(key) || new Set();
    set.add(seen.id);
    this.embedFails.set(key, set);
    await this._duetInvalidate();
    const seated = this._seatedIds();
    if (seated.length > 0 && seated.every((id) => set.has(id))) {
      this.embedFails.delete(key);
      await this.advanceTrack("embed_failed", now);
      return;
    }
    ws.send(JSON.stringify({ embed_failed: { noted: true, code } }));
  }

  // ---- House Radio rooms: the station's clock (radio_clock.js) decides now. ----
  _radioClockArgs(now) {
    return { tracks: this.radioTracks, stationId: this.radioStationId || this.door || "", nowMs: now, anchorMs: this.radioAnchorMs };
  }

  async _radioNow(now) {
    if (!Array.isArray(this.radioTracks) || this.radioTracks.length === 0) return null;
    const pr = pruneSkips({ ...this._radioClockArgs(now), skip: this.radioSkip });
    if (pr.skip.length !== this.radioSkip.length) {
      this.radioSkip = pr.skip;
      this.radioAnchorMs = pr.anchorMs;
      await this.saveMeta();
    }
    const pos = stationPosition({ ...this._radioClockArgs(now), skip: this.radioSkip.map((e) => e.i) });
    if (!pos) return null;
    return { track: pos.track, start: pos.start, playing: true, trackEndsAt: pos.start + pos.track.duration_ms, party: { title: this.title } };
  }

  async _radioEmbedFailed(ws, seen, code, now) {
    const noted = () => ws.send(JSON.stringify({ embed_failed: { noted: true, code } }));
    if (!Array.isArray(this.radioTracks) || !this.now?.track || now - (this.now.start || 0) > RADIO_EMBED_WINDOW_MS) return noted();
    const key = this.currentTrackKey();
    const set = this.embedFails.get(key) || new Set();
    set.add(seen.reportHash || seen.ipHash || seen.id);
    this.embedFails.set(key, set);
    const need = Math.max(2, Math.ceil(this.authedSockets().length * 0.5));
    const cap = Math.max(1, Math.floor(this.radioTracks.length * RADIO_SKIP_MAX_RATIO));
    if (set.size < need) return noted();
    // Old entries go first: the cap counts live skips only, and the comparison below then
    // sees exactly the one new entry (never an expired one swapped for it).
    const pruned = pruneSkips({ ...this._radioClockArgs(now), skip: this.radioSkip });
    if (pruned.skip.length >= cap) return noted();
    const res = skipCurrent({ ...this._radioClockArgs(now), anchorMs: pruned.anchorMs, skip: pruned.skip });
    if (res.skip.length === pruned.skip.length) return noted();
    this.radioSkip = res.skip;
    this.radioAnchorMs = res.anchorMs;
    this.embedFails.clear();
    await this.saveMeta();
    await this.advanceTrack("embed_failed", now);
  }

  // ---- Web -> desktop handoff (see live_handoff.js). ----
  async handleHandoffMint(ws, seen, now) {
    const rl = takeBucketToken((ws.deserializeAttachment() || seen).rlHandoff, 3, 1 / 20, now, 1);
    this._patchAttachment(ws, { rlHandoff: rl.state });
    if (!rl.allowed) {
      ws.send(JSON.stringify({ error: "rate_limited", scope: "handoff" }));
      return;
    }
    const r = randomToken(32);
    const code = await sealHandoffCode(this.env.DIRECTORY_SECRET, this.door, r);
    if (!code) {
      ws.send(JSON.stringify({ error: "not_configured" }));
      return;
    }
    const exp = now + HANDOFF_TTL_MS;
    await this.state.storage.put("hx:" + (await sha256Hex(r)), { door: this.door, memberId: seen.id, exp });
    await this.scheduleAlarm();
    ws.send(JSON.stringify({ handoff: { code, expires_at: exp } }));
  }

  // Redeems a transfer code's secret part exactly once: the record is deleted before
  // anything else, so a second, concurrent or later redeem finds nothing.
  async redeemHandoff(r, now) {
    if (typeof r !== "string" || !/^[A-Za-z0-9_-]{24,64}$/.test(r)) return { status: 410, body: { error: "invalid_code" } };
    const key = "hx:" + (await sha256Hex(r));
    const rec = await this.state.storage.get(key);
    const deleted = rec ? await this.state.storage.delete(key) : false;
    if (!rec || !deleted || rec.door !== this.door) return { status: 410, body: { error: "invalid_code" } };
    if (now > rec.exp) return { status: 410, body: { error: "code_expired" } };
    const old = this.authedSockets().find((s) => (s.deserializeAttachment() || {}).id === rec.memberId);
    if (!old) return { status: 410, body: { error: "seat_gone" } };
    const a = old.deserializeAttachment() || {};
    const ticket = randomToken(32);
    const exp = now + TICKET_TTL_MS;
    await this.state.storage.put("tk:" + (await sha256Hex(ticket)), {
      room: this.door, role: a.role, name: a.name, memberId: a.id, exp, createdAt: now, swap: true,
    });
    await this.scheduleAlarm();
    try {
      old.send(JSON.stringify({ handoff: { pending: true, expires_at: exp } }));
    } catch {}
    return {
      status: 200,
      body: { ticket, expires_at: exp, door: this.door, role: a.role, tier: this.tier, now: this.now },
    };
  }

  // The desktop's socket takes over the web socket's seat: same member, no leave or join.
  async completeSeatSwap(ws, seen, rec, now) {
    const old = this.authedSockets().find((s) => (s.deserializeAttachment() || {}).id === rec.memberId);
    if (!old) {
      ws.send(JSON.stringify({ error: "seat_gone" }));
      ws.close(4003, "seat gone");
      return;
    }
    const a = old.deserializeAttachment() || {};
    // The desktop keeps the seat (id, name, role, limits) but bans and reports use its own address.
    const mine = ws.deserializeAttachment() || {};
    ws.serializeAttachment({ ...a, rlFrame: mine.rlFrame || null, ipHmac: mine.ipHmac, repHmac: mine.repHmac, ipHash: seen.ipHash, reportHash: seen.reportHash });
    old.serializeAttachment({ closed: true });
    const set = this._ensureAuthedSet();
    set.delete(old);
    set.add(ws);
    try {
      old.send(JSON.stringify({ handoff_complete: true }));
      old.close(4010, "handoff");
    } catch {}
    ws.send(JSON.stringify({
      authed: true,
      self: { id: a.id, name: a.name, role: a.role },
      room: this.door,
      tier: this.tier,
      cap: this.cap,
      mode: this.moderation.mode,
      chat_enabled: await this.isChatEnabled(now),
      ...(this.tier === "duet" ? { chat_unlock: this._duetStatus(), chips: CHIP_IDS } : {}),
      now: this.now,
      queue: this.moderation.queue,
      roster: { seq: this.rosterSeq, full: true, members: this.rosterList() },
      handoff: { complete: true },
    }));
  }

  // One partner report ends a duet: the reporter gets a receipt that names no one (no
  // address, hash, name or text), signed so the owner can verify a forwarded copy; both
  // seats close and the room's storage is wiped.
  async endDuetOnReport(reporterWs, now) {
    // The pair is blocked first (lasting, all vibes), then the duet ends whatever happened.
    try {
      await this._blockReportedPair(reporterWs, now);
    } catch {}
    const id = randomToken(16);
    const secret = this.env.DIRECTORY_SECRET || "";
    const sig = typeof secret === "string" && secret.length >= MIN_SECRET_LEN
      ? (await hmacSha256Hex(secret, `duet-report\0${id}\0${now}`)).slice(0, 32)
      : "";
    try {
      reporterWs.send(JSON.stringify({ reported: true, action: "duet_ended", receipt: { id, kind: "duet_report", at: now, sig } }));
    } catch {}
    this.broadcastAuthed({ duet_ended: true }, reporterWs);
    await this.closeRoom();
  }

  // Writes a lasting mutual block for this duet's pair to the Directory (every vibe's
  // matchmaker checks it; it survives restarts) and always to this process's pair list, so
  // a failed or session-only write still keeps the two apart here. Needs no match receipt.
  async _blockReportedPair(reporterWs, now) {
    const rec = await this.state.storage.get("duet:block");
    if (!isPlainObject(rec)) return { ok: false, reason: "no_block_info" };
    if (rec.proc) addProcessPairBlock(rec.proc, now);
    const reporterId = (reporterWs?.deserializeAttachment?.() || {}).id;
    const side = reporterId === rec.memberB ? "b" : "a";
    const secret = this.env?.DIRECTORY_SECRET;
    if (!this.env?.DIRECTORY || typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return { ok: false, reason: "no_directory" };
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    let written = 0;
    for (const e of Array.isArray(rec.keys) ? rec.keys : []) {
      try {
        const raw = JSON.stringify({ pair_key: e.k, blocker_hash: side === "b" ? e.b : e.a, salt_id: e.s });
        const sig = await signInternalAuth(secret, "match-block", "add", raw, now);
        const res = await stub.fetch(new Request("https://directory/internal/match-block", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
          body: raw,
        }));
        if (res.ok) written++;
      } catch {}
    }
    return { ok: written > 0, written };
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
    // R4-B7: extend emptyDeadline past ticket expiry, but NEVER past emptySince + MAX_EMPTY_LIFETIME_MS!
    if (this.authedSockets().length === 0) {
      if (this.emptySince === null) this.emptySince = now;
      const hardCap = this.emptySince + MAX_EMPTY_LIFETIME_MS;
      const minDeadline = Math.min(exp + 5_000, hardCap);
      if (this.emptyDeadline === null) {
        this.emptyDeadline = Math.min(Math.max(now + NEVER_JOINED_TTL_MS, minDeadline), hardCap);
      } else if (this.emptyDeadline < minDeadline) {
        this.emptyDeadline = minDeadline;
      }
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

    // Internal create (HMAC tag: "create").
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
      const rawTitle = safeString(b.title, "Public Room");
      const cleanTitle = sanitizePlainText(rawTitle, 48) || "Public Room";
      if (containsBlockedWord(cleanTitle) || containsContactPivot(cleanTitle) || containsMediaUrl(cleanTitle)) return jsonResponse({ error: "blocked_text" }, 400);

      const rawHostName = safeString(b.name, "Host");
      const hostNameCheck = this.moderation.filterName(rawHostName);
      if (!hostNameCheck.ok) return jsonResponse({ error: hostNameCheck.error }, 400);

      const rawTag = safeString(b.tag, "anything").trim().toLowerCase();
      if (rawTag && containsBlockedWord(rawTag)) return jsonResponse({ error: "blocked_text" }, 400);
      this.tag = canonicalTag(rawTag) || "anything";

      this.created = true;
      this.configureTier("room", typeof b.cap === "number" ? b.cap : TIERS.room.defaultCap);
      this.hostKeyHash = safeString(b.host_key_hash);
      this.listed = b.listed === true;
      this.title = cleanTitle;
      this.emptyDeadline = now + NEVER_JOINED_TTL_MS;
      await this.saveMeta();
      await this.persistModState();
      const tk = await this._mintTicket({ role: "host", name: hostNameCheck.text, now });
      await this.registerActiveInDirectory(true, now);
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

    // Internal single-RPC duet setup + both stranger tickets (HMAC tag: "duet-init").
    if (url.pathname === "/internal/duet-init" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "duet-init", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const b = parsed.body;
      const checkA = this.moderation.filterName(safeString(b.name_a, "Stranger"));
      const checkB = this.moderation.filterName(safeString(b.name_b, "Stranger"));
      if (!checkA.ok || !checkB.ok) return jsonResponse({ error: "blocked_name" }, 400);

      if (b.door && DOOR_ID.test(b.door)) this.door = b.door;
      this.configureTier("duet", 2);
      this.listed = false;
      this.created = true;
      this.emptyDeadline = now + NEVER_JOINED_TTL_MS;
      this.lastActiveRefreshAt = now; // the matchmaker put the door on the active list at pairing
      const exp = now + TICKET_TTL_MS;
      const tA = randomToken(32);
      const tB = randomToken(32);
      const [hA, hB] = await Promise.all([sha256Hex(tA), sha256Hex(tB)]);
      await this.saveMeta();
      await this.persistModState();
      const memberA = randomToken(12);
      const memberB = randomToken(12);
      await this.state.storage.put("tk:" + hA, { room: this.door, role: "stranger", name: checkA.text, memberId: memberA, exp, createdAt: now });
      await this.state.storage.put("tk:" + hB, { room: this.door, role: "stranger", name: checkB.text, memberId: memberB, exp, createdAt: now });
      const blockRec = cleanDuetBlock(b.block, memberA, memberB);
      if (blockRec) await this.state.storage.put("duet:block", blockRec);
      await this.registerActiveInDirectory(true, now);
      await safeSetAlarm(this.state.storage, exp + 1, now, 1000);
      return jsonResponse({
        ok: true,
        door: this.door,
        a_ticket: tA,
        b_ticket: tB,
        expires_at: exp,
      });
    }

    // Internal configuration (duet/radio setup; HMAC tag: "config").
    // R4-B5: allow up to 64 KB for signed internal radio station playlists.
    if (url.pathname === "/internal/config" && request.method === "POST") {
      const parsed = await readJsonBody(request, 65_536);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "config", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const b = parsed.body;
      if (b.door && DOOR_ID.test(b.door)) this.door = b.door;
      if (b.tier) this.configureTier(b.tier, b.cap);
      if (this.tier === "radio") {
        // Blocker 7 + R5-FU3: reset ended & stale emptyDeadline on restart, but preserve
        // emptySince while already empty so periodic joins cannot keep an empty station alive forever!
        if (this.ended) {
          this.ended = false;
          this.emptySince = null;
        }
        this.emptyDeadline = null;
        if (Array.isArray(b.tracks)) {
          // Same tracks and station: keep the clock (anchor and skips); new ones: start fresh.
          const sid = typeof b.station === "string" && DOOR_ID.test(`station_${b.station}`) ? b.station : this.radioStationId;
          const fp = await sha256Hex(JSON.stringify([sid, b.tracks.map((t) => [t?.yt_id || t?.sc_url || t?.name, t?.duration_ms])]));
          if (fp !== this.radioFingerprint) {
            this.radioTracks = b.tracks;
            this.radioEpochMs = typeof b.epoch_ms === "number" ? b.epoch_ms : 0;
            this.radioStationId = sid;
            this.radioAnchorMs = typeof b.anchor_ms === "number" ? b.anchor_ms : this.radioEpochMs;
            this.radioSkip = Array.isArray(b.skip) ? b.skip.filter((e) => isPlainObject(e) && Number.isInteger(e.i) && typeof e.until === "number").slice(0, 64) : [];
            this.radioFingerprint = fp;
          } else {
            // Same tracks: a warm room (an overflow copy) takes over the station's current
            // clock when the caller sends one, so every copy plays the same song.
            if (typeof b.anchor_ms === "number" && Number.isFinite(b.anchor_ms)) this.radioAnchorMs = b.anchor_ms;
            if (Array.isArray(b.skip)) this.radioSkip = b.skip.filter((e) => isPlainObject(e) && Number.isInteger(e.i) && typeof e.until === "number").slice(0, 64);
          }
        }
      }
      if (typeof b.title === "string") {
        const cleanTitle = sanitizePlainText(b.title, 48);
        if (cleanTitle && !containsBlockedWord(cleanTitle) && !containsContactPivot(cleanTitle) && !containsMediaUrl(cleanTitle)) this.title = cleanTitle;
      }
      if (typeof b.tag === "string" && canonicalTag(b.tag)) this.tag = canonicalTag(b.tag);
      this.listed = b.listed === true;
      this.created = true;
      const radioNow = this.tier === "radio" ? await this._radioNow(now) : null;
      if (radioNow) {
        this.now = radioNow;
        await this.persistNow();
      } else if (isPlainObject(b.now)) {
        const checked = validateNow(b.now, now);
        if (checked.ok) {
          this.now = {
            ...checked.now,
            trackEndsAt: checked.now.playing && checked.now.track?.duration_ms
              ? (checked.now.start ?? now) + checked.now.track.duration_ms
              : null,
          };
          await this.persistNow();
        }
      }
      if (this.authedSockets().length === 0) {
        if (this.emptySince === null) this.emptySince = now;
        const hardCap = this.emptySince + MAX_EMPTY_LIFETIME_MS;
        if (this.emptyDeadline === null) {
          this.emptyDeadline = Math.min(now + NEVER_JOINED_TTL_MS, hardCap);
        } else if (this.emptyDeadline > hardCap) {
          this.emptyDeadline = hardCap;
        }
      }
      await this.saveMeta();
      await this.persistModState();
      await this.registerActiveInDirectory(true, now);
      await this.scheduleAlarm();
      return jsonResponse({ ok: true, door: this.door, tier: this.tier, cap: this.cap });
    }

    // Internal join (HMAC tag: "internal-join").
    if (url.pathname === "/internal/join" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "internal-join", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      if (this.ended && this.tier !== "radio") return jsonResponse({ error: "room_ended" }, 410);
      const b = parsed.body;
      const role = VALID_ROLES.has(b.role) ? b.role : "listener";
      const nameCheck = this.moderation.filterName(safeString(b.name, "Stranger"));
      if (!nameCheck.ok) return jsonResponse({ error: nameCheck.error }, 400);
      if (this.authedSockets().length >= this.cap) {
        if (this.tier === "radio" && TIERS.radio.overflow) {
          const ov = await this._prepareRadioOverflow(secret, now);
          if (ov) return jsonResponse(ov, 200);
        }
        return jsonResponse({ error: "room_full", cap: this.cap }, 429);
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
        ...(this.tier === "radio" ? { now: this.now } : {}),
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
      // Advisory fix: never write to an already-closed or uncreated room; return 410 so Directory prunes it!
      if (!this.created || this.ended) {
        return jsonResponse({ error: "room_ended" }, 410);
      }
      await this.setChatKilled(parsed.body.disabled !== false, now);
      return jsonResponse({ ok: true, chatEnabled: await this.isChatEnabled(now) });
    }

    // Internal handoff redeem (HMAC tag: "handoff-redeem").
    if (url.pathname === "/internal/handoff-redeem" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "handoff-redeem", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      if (!this.created || this.ended) return jsonResponse({ error: "invalid_code" }, 410);
      const res = await this.redeemHandoff(safeString(parsed.body.r), now);
      return jsonResponse(res.body, res.status);
    }

    // Internal review reset when owner approves a hidden room (HMAC tag: "review-reset").
    if (url.pathname === "/internal/review-reset" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const auth = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "review-reset", this.door || "", auth, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      this.moderation.resetReview();
      await this.persistModState();
      return jsonResponse({ ok: true });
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

    // Public join.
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
      if (this.tier === "duet") {
        return jsonResponse({ error: "duet_join_forbidden" }, 403);
      }
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const body = parsed.body;

      const currentCount = this.authedSockets().length;
      if (currentCount >= this.cap) {
        if (this.tier === "radio" && TIERS.radio.overflow) {
          const ov = await this._prepareRadioOverflow(secret, now);
          if (ov) return jsonResponse(ov, 200);
        }
        return jsonResponse({ error: "room_full", cap: this.cap }, 429);
      }

      let role = "listener";
      const suppliedHostKey = request.headers.get("X-Noobify-Host-Key") || safeString(body.host_key);
      if (suppliedHostKey && this.hostKeyHash) {
        const suppliedHash = await sha256Hex(suppliedHostKey);
        if (constantTimeEqual(suppliedHash, this.hostKeyHash)) {
          role = "host";
        } else {
          return jsonResponse({ error: "invalid_host_key" }, 403);
        }
      }

      const normIp = clientIpFromRequest(request);
      const ipHmac = await this._preKeyIp(normIp, "ws-ip");
      const salt = await this.state.storage.get("mod:salt");
      if (salt && role !== "host") {
        const ipHash = await this.moderation.hashPreKeyed(this.state.storage, ipHmac, secret);
        if (await this.moderation.isHashBanned(this.state.storage, ipHash)) {
          return jsonResponse({ error: "banned" }, 403);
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

    // WebSocket upgrade: rejects never-created doors (no alarm/Directory work!) & writes ZERO keys!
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
      if (!this.created) {
        return jsonResponse({ error: "room_not_found" }, 404);
      }
      this.expireUnauthSockets(now);
      const pending = this.unauthSockets();
      if (pending.length >= MAX_UNAUTH_SOCKETS) {
        return jsonResponse({ error: "too_many_pending" }, 429);
      }
      const normIp = clientIpFromRequest(request);
      const rawIpHeader = request.headers.get("CF-Connecting-IP") || "";
      const ipHmac = await this._preKeyIp(normIp, "ws-ip");
      const repHmac = await this._preKeyIp(normalizeIpForReport(rawIpHeader), "ws-rep");
      const ipKey = ipHmac.slice(0, 16);
      const repKey = repHmac.slice(0, 16);
      const sameIpPending = pending.filter((s) => (s.deserializeAttachment() || {}).ipKey === ipKey).length;
      if (sameIpPending >= MAX_UNAUTH_PER_IP) {
        return jsonResponse({ error: "too_many_pending_from_ip" }, 429);
      }
      // R5-B3b: also cap pending sockets per /48 so 4 /64s in one home /48 cannot fill the 128 global cap!
      const same48Pending = pending.filter((s) => (s.deserializeAttachment() || {}).repKey === repKey).length;
      if (same48Pending >= MAX_UNAUTH_PER_48) {
        return jsonResponse({ error: "too_many_pending_from_prefix" }, 429);
      }
      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair);
      this.state.acceptWebSocket(server, ["conn"]);
      server.serializeAttachment({
        authed: false,
        at: now,
        ipKey,
        repKey,
        ipHmac,
        repHmac,
      });
      await this.scheduleAlarm();
      return new Response(null, { status: 101, webSocket: client });
    }

    return jsonResponse({ error: "not_found" }, 404);
  }

  async _prepareRadioOverflow(secret, now) {
    const copyMatch = /-overflow-(\d+)$/.exec(this.door || "");
    const nextCopy = copyMatch ? Number(copyMatch[1]) + 1 : 1;
    if (nextCopy > 10) return null;
    const nextDoor = overflowDoor(this.door || "radio", nextCopy);
    if (this.env?.PUBLIC_ROOMS && typeof secret === "string" && secret.length >= MIN_SECRET_LEN) {
      try {
        const ovPayload = {
          door: nextDoor,
          tier: "radio",
          cap: this.cap,
          title: this.title,
          tag: this.tag,
          listed: false,
          ...(Array.isArray(this.radioTracks) ? { tracks: this.radioTracks, epoch_ms: this.radioEpochMs, station: this.radioStationId, anchor_ms: this.radioAnchorMs, skip: this.radioSkip } : {}),
          ...(this.now ? { now: this.now } : {}),
        };
        const ovRaw = JSON.stringify(ovPayload);
        const ovSig = await signInternalAuth(secret, "config", nextDoor, ovRaw, now);
        const ovStub = this.env.PUBLIC_ROOMS.get(this.env.PUBLIC_ROOMS.idFromName(nextDoor));
        await ovStub.fetch(new Request("https://public-room/internal/config", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Door": nextDoor, "X-Noobify-Room-Auth": ovSig },
          body: ovRaw,
        }));
      } catch {}
    }
    return {
      overflow: true,
      redirect_door: nextDoor,
      cap: this.cap,
    };
  }

  async webSocketMessage(ws, message) {
    await this.ensureLoaded();
    const seen = ws.deserializeAttachment() || {};
    if (seen.closed) return;

    const now = Date.now();
    // B3: charge per-socket general frame token bucket & strike counter BEFORE JSON parsing,
    // non-object checks, or auth dispatch so malformed-frame floods are disconnected too.
    const frameRes = takeBucketToken(seen.rlFrame, 20, 10, now, 1);
    this._patchAttachment(ws, { rlFrame: frameRes.state });
    if (!frameRes.allowed) {
      const prev = this.frameStrikes.get(ws);
      const strikes = prev && now - prev.at <= FRAME_FLOOD_WINDOW_MS ? prev.count + 1 : 1;
      this.frameStrikes.set(ws, { count: strikes, at: now });
      if (strikes >= FRAME_FLOOD_STRIKE_LIMIT) {
        this.frameStrikes.delete(ws);
        try {
          ws.send(JSON.stringify({ error: "rate_limited", scope: "frame", closing: true }));
        } catch {}
        try {
          ws.close(1008, "frame_flood");
        } catch {}
        await this.webSocketClose(ws);
        return;
      }
      try {
        ws.send(JSON.stringify({ error: "rate_limited", scope: "frame" }));
      } catch {}
      return;
    }
    if (this.frameStrikes.size > 0) {
      const prev = this.frameStrikes.get(ws);
      if (prev && now - prev.at > FRAME_FLOOD_WINDOW_MS) {
        this.frameStrikes.delete(ws);
      }
    }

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
      // Advisory fix: synchronously block two concurrent auth frames on the same socket!
      if (this.authingSockets.has(ws)) {
        ws.send(JSON.stringify({ error: "already_authenticated" }));
        return;
      }
      this.authingSockets.add(ws);
      try {
        await this.handleAuth(ws, seen, msg.auth, now);
      } finally {
        this.authingSockets.delete(ws);
      }
      return;
    }

    if (msg.auth !== undefined) {
      ws.send(JSON.stringify({ error: "already_authenticated" }));
      return;
    }

    if (this.tier === "duet") await this._duetSettleAndPersist(now);
    if (this.now?.playing && this.now.trackEndsAt && now >= this.now.trackEndsAt) {
      await this.advanceTrack("track_ended", now);
    }

    if (isPlainObject(msg.roster_sync)) {
      ws.send(JSON.stringify({
        roster: { seq: this.rosterSeq, full: true, members: this.rosterList() },
      }));
      return;
    }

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
      if (this.tier === "duet" && this.now?.playing === true && this.now.by && this.now.by !== seen.id) {
        ws.send(JSON.stringify({ error: "vote_required_to_override" }));
        return;
      }
      const checked = validateNow(msg.now, now);
      if (!checked.ok) {
        ws.send(JSON.stringify({ error: checked.error }));
        return;
      }
      if (this.tier === "duet") {
        // Two strangers: no party title or host name from a client, and only playable tracks.
        delete checked.now.party;
        if (checked.now.track && !hasPlayableId(checked.now.track)) {
          ws.send(JSON.stringify({ error: "playable_id_required" }));
          return;
        }
        if (checked.now.track && trackHasContact(checked.now.track)) {
          ws.send(JSON.stringify({ error: "blocked_text" }));
          return;
        }
      }
      const sameTrack = this.now?.track?.name === checked.now.track?.name && this.now?.by;
      const ownerId = sameTrack ? this.now.by : seen.id;
      const prevHostPaused = this.hostPaused;
      if (seen.role === "host" || seen.role === "cohost") {
        this.hostPaused = !checked.now.playing;
      }
      const nextNow = {
        ...checked.now,
        by: ownerId,
        trackEndsAt: checked.now.playing && checked.now.track?.duration_ms
          ? (checked.now.start ?? now) + checked.now.track.duration_ms
          : null,
      };
      this.now = nextNow;
      this.moderation.bindTrack(this.currentTrackKey());
      if (this.hostPaused !== prevHostPaused) {
        await this.saveMeta();
      }
      await this.persistNow();
      await this._duetTrackChanged(now);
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

    if (msg.handoff_mint === true) {
      await this.handleHandoffMint(ws, seen, now);
      return;
    }

    if (typeof msg.chat_optin === "boolean") {
      await this.handleChatOptIn(ws, seen, msg.chat_optin, now);
      return;
    }

    if (isPlainObject(msg.chip)) {
      this.handleChip(ws, seen, msg.chip, now);
      return;
    }

    if (isPlainObject(msg.embed_failed)) {
      await this.handleEmbedFailed(ws, seen, msg.embed_failed, now);
      return;
    }

    if (await this.moderation.handleMessage(this, ws, seen, msg, now, this.tier === "duet" ? validateDuetTrack : validateTrack)) {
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
    const deleted = rec ? await this.state.storage.delete(key) : false;

    if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {
      const err = !rec || !deleted ? "invalid_ticket" : rec.room !== this.door ? "wrong_room" : "ticket_expired";
      ws.send(JSON.stringify({ error: err }));
      ws.close(4003, "invalid ticket");
      return;
    }

    const secret = this.env.DIRECTORY_SECRET || "";
    const ipHash = seen.ipHmac ? await this.moderation.hashPreKeyed(this.state.storage, seen.ipHmac, secret) : null;
    const reportHash = seen.repHmac ? await this.moderation.hashPreKeyed(this.state.storage, seen.repHmac, secret) : ipHash;

    if (ipHash && rec.role !== "host" && (await this.moderation.isHashBanned(this.state.storage, ipHash))) {
      ws.send(JSON.stringify({ error: "banned" }));
      ws.close(4003, "banned");
      return;
    }

    if (rec.swap === true) {
      await this.completeSeatSwap(ws, { ...seen, ipHash, reportHash }, rec, now);
      return;
    }

    const authedNow = this.authedSockets();
    if (authedNow.length >= this.cap) {
      ws.send(JSON.stringify({ error: "room_full" }));
      ws.close(4008, "room full");
      return;
    }
    // R4-B2b + R5-B3a: cap seats per /64 (32) AND per /48 (32 for rooms, 10% for 500-seat radio)
    // so 30 honest classmates behind one NAT can join while 1 home /48 cannot fill a room or radio!
    if (ipHash && rec.role !== "host") {
      const sameIpSeats = authedNow.filter((s) => s.deserializeAttachment()?.ipHash === ipHash).length;
      if (sameIpSeats >= MAX_SEATS_PER_IP) {
        ws.send(JSON.stringify({ error: "ip_seat_cap" }));
        ws.close(4008, "ip seat cap");
        return;
      }
      if (reportHash) {
        const max48Seats = this.tier === "radio" ? Math.max(32, Math.floor(this.cap * 0.1)) : MAX_SEATS_PER_48;
        const same48Seats = authedNow.filter((s) => s.deserializeAttachment()?.reportHash === reportHash).length;
        if (same48Seats >= max48Seats) {
          ws.send(JSON.stringify({ error: "prefix_seat_cap" }));
          ws.close(4008, "prefix seat cap");
          return;
        }
      }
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
      reportHash,
      rlFrame: (ws.deserializeAttachment() || seen).rlFrame || null,
      rlChat: null,
      rlReact: null,
    });
    this._ensureAuthedSet().add(ws);

    if (this.emptyDeadline !== null || this.emptySince !== null) {
      this.emptyDeadline = null;
      this.emptySince = null;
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
      ...(this.tier === "duet" ? { chat_unlock: this._duetStatus(), chips: CHIP_IDS } : {}),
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
    const rlCopy = { rlReact: seen.rlReact };
    if (!this.moderation.allowReaction(seen.id, now, rlCopy)) {
      this._patchAttachment(ws, { rlReact: rlCopy.rlReact });
      ws.send(JSON.stringify({ error: "rate_limited", scope: "react" }));
      return;
    }
    this._patchAttachment(ws, { rlReact: rlCopy.rlReact });
    let added = 0;
    for (const [word, count] of Object.entries(react.e).slice(0, 8)) {
      if (!REACT_WORDS.has(word) || !Number.isInteger(count) || count < 1 || count > 5) continue;
      this.pendingReacts[word] = (this.pendingReacts[word] || 0) + count;
      added += count;
    }
    if (added > 0 && !this.reactFlushTimer) {
      this.reactFlushDue = Math.max(now, this.lastReactFlush + REACT_BATCH_MS);
      const delay = Math.max(1, this.reactFlushDue - now);
      this.reactFlushTimer = setTimeout(() => {
        this.reactFlushTimer = null;
        this.flushReactions(Date.now());
      }, delay);
      if (typeof this.reactFlushTimer.unref === "function") {
        this.reactFlushTimer.unref();
      }
    }
  }

  flushReactions(now = Date.now()) {
    if (this.reactFlushTimer) {
      clearTimeout(this.reactFlushTimer);
      this.reactFlushTimer = null;
    }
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

  // Blocker 8 fix: consume chat token bucket SYNCHRONOUSLY before awaiting Directory
  // so 20 simultaneous frames immediately burn the 5-token burst with 0 Directory calls for floods!
  async handleChat(ws, seen, chat, now) {
    if (this.env?.PUBLIC_CHAT_ENABLED !== "1") {
      ws.send(JSON.stringify({ error: "chat_disabled" }));
      return;
    }
    const duet = this.tier === "duet";
    if (duet) {
      const st = this.duetChat;
      const seated = this._seatedIds();
      const open = st?.unlocked === true && st.songs >= 1 && seated.length === 2 && seated.every((id) => st.optIn.includes(id));
      if (!open) {
        ws.send(JSON.stringify({ error: "chat_locked" }));
        return;
      }
      // Duet slow mode, per seat, before the shared buckets.
      const slow = takeBucketToken((ws.deserializeAttachment() || seen).rlDuetChat, DUET_CHAT_BURST, DUET_CHAT_PER_SEC, now, 1);
      this._patchAttachment(ws, { rlDuetChat: slow.state });
      if (!slow.allowed) {
        ws.send(JSON.stringify({ error: "rate_limited", scope: "chat" }));
        return;
      }
    }
    const rlCopy = { rlChat: (ws.deserializeAttachment() || seen).rlChat };
    const authedForChat = this.authedSockets();
    const sameIpSeated = seen.ipHash
      ? authedForChat.filter((s) => s.deserializeAttachment()?.ipHash === seen.ipHash).length
      : 1;
    const same48Seated = seen.reportHash
      ? authedForChat.filter((s) => s.deserializeAttachment()?.reportHash === seen.reportHash).length
      : sameIpSeated;
    const tok = this.moderation.takeChatToken(seen.id, now, rlCopy, seen.ipHash, {
      sameIpSeated,
      same48Seated,
      reportHash: seen.reportHash,
    });
    this._patchAttachment(ws, { rlChat: rlCopy.rlChat });
    if (!tok.ok) {
      ws.send(JSON.stringify({ error: tok.error }));
      return;
    }
    if (!(await this.isChatEnabled(now))) {
      ws.send(JSON.stringify({ error: "chat_disabled" }));
      return;
    }
    const verdict = await this.moderation.checkChatText(seen, chat.text, this.state.storage, duet ? DUET_CHAT_MAX_CHARS : MAX_CHAT_CHARS);
    if (!verdict.ok) {
      ws.send(JSON.stringify({ error: verdict.error }));
      return;
    }
    if (duet) {
      // Rolling check over this seat's last few messages: a handle split across messages.
      const att = ws.deserializeAttachment() || seen;
      const win = (Array.isArray(att.chatWin) ? att.chatWin : []).filter((e) => isPlainObject(e) && typeof e.x === "string" && now - e.t < CONTACT_WINDOW_MS);
      const nextWin = [...win, { t: now, x: verdict.text }].slice(-(CONTACT_WINDOW_MESSAGES - 1));
      if (containsSplitContact([...win.map((e) => e.x), verdict.text])) {
        // The refused part stays in the window: the next part is still read with it.
        this._patchAttachment(ws, { chatWin: nextWin });
        ws.send(JSON.stringify({ error: "blocked_chat" }));
        return;
      }
      this._patchAttachment(ws, { chatWin: nextWin });
    }
    const entry = {
      id: randomToken(8),
      from: seen.id,
      name: seen.name,
      text: verdict.text,
      at: now,
    };
    if (!duet) {
      this.chatHistory.push(entry);
      if (this.chatHistory.length > MAX_CHAT_HISTORY) this.chatHistory.shift();
    }
    this.broadcastAuthed({ chat: entry });
  }

  async webSocketClose(ws) {
    await this.ensureLoaded();
    this.frameStrikes.delete(ws);
    if (this._authedSet) this._authedSet.delete(ws);
    const seen = ws.deserializeAttachment() || {};
    if (seen.closed) return;
    ws.serializeAttachment({ closed: true });
    try {
      if (ws.readyState !== 3) ws.close();
    } catch {}
    if (seen.authed && seen.id) {
      this.rosterSeq += 1;
      await this.persistRosterSeq();
      const seq = this.rosterSeq;
      this.broadcastAuthed({
        roster: { seq, prev: seq - 1, delta: { remove: [seen.id] } },
      }, ws);
      await this.moderation.onLeave(this, seen);
      if (this.tier === "duet" && this.duetChat) {
        this.duetChat.cand = null;
        this.duetChat.unlocked = false;
        this.duetChat.optIn = this.duetChat.optIn.filter((id) => id !== seen.id);
        await this._persistDuetUnlock();
      }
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
    const codes = await this.state.storage.list({ prefix: "hx:" });
    const expired = [];
    for (const [k, v] of [...tickets, ...codes]) {
      if (!v || now > v.exp) expired.push(k);
    }
    if (expired.length > 0) {
      await deleteKeysInChunks(this.state.storage, expired, 128);
    }
  }

  async scheduleAlarm() {
    const now = Date.now();
    const due = [];
    for (const ws of this.unauthSockets()) {
      const seen = ws.deserializeAttachment() || {};
      if (!seen.authed && seen.at && seen.at + AUTH_TIMEOUT_MS > now) {
        due.push(seen.at + AUTH_TIMEOUT_MS);
      }
    }
    if (this.now?.playing && this.now.trackEndsAt && this.now.trackEndsAt > now) {
      due.push(this.now.trackEndsAt);
    }
    const occupied = this.authedSockets().length > 0;
    if (occupied && !this.ended) {
      if (this.listed) {
        if (!this.lastHeartbeatAttemptAt) this.lastHeartbeatAttemptAt = now;
        const nextHb = this.lastHeartbeatAttemptAt + this._nextHeartbeatIntervalMs();
        due.push(Math.max(now + 1000, nextHb));
      } else {
        // Unknown last refresh (older stored rooms): refresh soon rather than an hour later.
        // After a failed refresh the retry time rules, so the Directory is not asked every second.
        const nextRefresh = this.activeRefreshRetryAt > 0
          ? this.activeRefreshRetryAt
          : this.lastActiveRefreshAt ? this.lastActiveRefreshAt + ACTIVE_REFRESH_INTERVAL_MS : now;
        due.push(Math.max(now + 1000, nextRefresh));
      }
    }
    if (this.emptyDeadline !== null && !occupied && !this.ended) {
      due.push(Math.max(now + 1000, this.emptyDeadline));
    }
    const tickets = await this.state.storage.list({ prefix: "tk:" });
    const codes = await this.state.storage.list({ prefix: "hx:" });
    for (const [, v] of [...tickets, ...codes]) {
      if (v && v.exp && v.exp > now) due.push(v.exp + 1);
    }
    if (due.length > 0) {
      await safeSetAlarm(this.state.storage, Math.min(...due), now, 1000);
    } else {
      await this.state.storage.deleteAlarm();
    }
  }

  async alarm() {
    await this.ensureLoaded();
    const now = Date.now();
    this.expireUnauthSockets(now);
    await this.expireTickets(now);
    if (this.now?.playing && this.now.trackEndsAt && now >= this.now.trackEndsAt) {
      await this.advanceTrack("track_ended", now);
    }
    const occupied = this.authedSockets().length > 0;
    if (occupied && !this.ended) {
      if (this.moderation.reviewPending && !this.hideSynced) {
        await this.hideForReviewInDirectory();
      }
      // R5-FU2: refresh active_rooms hourly even for quiet unlisted rooms & duets so chat-kill fan-out never misses them!
      // R3-B4: the refresh time moves only when the Directory took it; a failure retries soon.
      const refreshDue = this.activeRefreshRetryAt > 0
        ? now >= this.activeRefreshRetryAt
        : now - this.lastActiveRefreshAt >= ACTIVE_REFRESH_INTERVAL_MS;
      if (!this.listed && refreshDue) {
        if (!(await this.registerActiveInDirectory(true, now))) this.activeRefreshRetryAt = now + ACTIVE_REFRESH_RETRY_MS;
        await this.saveMeta();
      }
      await this.heartbeatDirectory(now);
    } else if (!occupied && !this.ended) {
      if (this.emptySince === null) {
        this.emptySince = now;
      }
      if (this.emptyDeadline === null) {
        this.emptyDeadline = Math.min(now + EMPTY_GRACE_MS, this.emptySince + MAX_EMPTY_LIFETIME_MS);
        await this.saveMeta();
      } else if (now >= this.emptyDeadline) {
        await this.closeRoom();
        return;
      }
    }
    await this.scheduleAlarm();
  }

  async closeRoom() {
    await this.ensureLoaded();
    const isRadio = this.tier === "radio";
    this.ended = !isRadio;
    // Blocker 7 + Round 6 item 1 fix: always clear emptyDeadline AND emptySince so a
    // warm radio station never thinks its 10-minute empty cap already elapsed on next join!
    this.emptyDeadline = null;
    this.emptySince = null;
    this.chatHistory.length = 0;
    this.pendingReacts = Object.create(null);
    this.frameStrikes.clear();
    if (this._authedSet) this._authedSet.clear();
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
    await this.registerActiveInDirectory(false);
    await this.delistInDirectory(true);
    await this.state.storage.deleteAll();
    await this.state.storage.deleteAlarm();
  }
}

export async function routePublicRoom(request, env, url) {
  if (url.pathname === "/api/rooms/create") {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    if (!isAllowedOrigin(request, env)) {
      return jsonResponse({ error: "origin_not_allowed" }, 403);
    }
    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_CREATE", ipKey: ip, prefix48Key: p48 }))) {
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

  const joinMatch = url.pathname.match(/^\/api\/rooms\/([^/]+)\/join$/);
  if (joinMatch) {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    const door = joinMatch[1];
    if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_room" }, 400);
    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_JOIN", ipKey: ip, prefix48Key: p48 }))) {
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

  const wsMatch = url.pathname.match(/^\/api\/rooms\/([^/]+)\/ws$/);
  if (wsMatch) {
    const door = wsMatch[1];
    if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_room" }, 400);
    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_JOIN", ipKey: ip, prefix48Key: p48 }))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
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
