// Public room Directory: SQLite-backed Durable Object (not KV).
// - GET /api/rooms with 5 s Cache API edge TTL, known-tag allowlist, clamped offset (0..200),
//   and dedicated per-route rate limiter (ROOMS_LIST).
// - POST /api/rooms/quick-join with dedicated per-route limiter (ROOMS_JOIN) and 4 KB cap.
// - Safe alarm GC (safeSetAlarm refuses past times; referenced expired salts never cause
//   runaway loops) prunes rooms, tombstones, room_hides, match_receipts, match_blocks, and
//   unreferenced expired salts.
// - Single configurable MATCH_BLOCK_TTL_MS (default 24h; 0 = session-only, zero DB writes);
//   salt rotation derived from the same constant; /internal/match-salts returns all live salts.
// - Opaque match_receipts table: clients receive only a random 32-char receipt_id (never hashes).
// - Separate room_hides table (survives 10-min pause) + GET/POST /api/admin/room-review.
// - active_rooms table tracks listed, unlisted, and duet rooms for real kill-switch fan-out
//   with retry and accurate delivery counting.

import { MATCH_VIBES, LEGACY_VIBES, canonicalVibe, vibeSpellings } from "./vibes.js";
import { clean } from "./clean.js";
import {
  MIN_SECRET_LEN,
  constantTimeEqual,
  signInternalAuth,
  verifyInternalAuth,
  clientIpFromRequest,
  normalizeIpForReport,
  readJsonBody,
  jsonResponse,
  randomToken,
  safeString,
  safeSetAlarm,
  checkLayeredRateLimit,
} from "./auth_utils.js";

export const DIRECTORY_NAME = "global";
export const DIRECTORY_CACHE_TTL_S = 5;
export const DIRECTORY_CACHE_TTL_MS = DIRECTORY_CACHE_TTL_S * 1000;
export const PRUNE_STALE_INTERVAL_MS = 5_000;
const MAX_ROOMS_CACHE_ENTRIES = 256;

// C-02: per-Directory-binding 5 s pre-serialized, single-flight cache for GET /api/rooms
// (works on both Node.js and Cloudflare Workers) with instant invalidation on delist/hide/close/unlist.
const _roomsCacheByDir = new WeakMap();
function getRoomsCacheState(dirBinding) {
  if (!dirBinding || typeof dirBinding !== "object") return null;
  let state = _roomsCacheByDir.get(dirBinding);
  if (!state) {
    state = { entries: new Map(), inFlight: new Map(), version: 0 };
    _roomsCacheByDir.set(dirBinding, state);
  }
  return state;
}

export function invalidateRoomsCache(dirBinding) {
  const state = getRoomsCacheState(dirBinding);
  if (!state) return;
  state.version++;
  state.entries.clear();
}

const DEFAULT_ROOMS_CACHE_KEY = `?sort=momentum&limit=20&offset=0`;

export function getCachedRoomsBuffer(dirBinding, parsedUrl, nowMs = Date.now()) {
  const memCache = getRoomsCacheState(dirBinding);
  if (!memCache || memCache.entries.size === 0) return null;
  const cacheStr = !parsedUrl || !parsedUrl.search
    ? DEFAULT_ROOMS_CACHE_KEY
    : (normalizeRoomsCacheUrl(parsedUrl).url.search || "?");
  const hit = memCache.entries.get(cacheStr);
  if (!hit) return null;
  if (nowMs >= hit.expiresAt) {
    memCache.entries.delete(cacheStr);
    return null;
  }
  if (!hit.buf) return null;
  return {
    buf: hit.buf,
    headers: hit.headers,
    originHeaders: hit.originHeaders,
    cacheControl: `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}`,
  };
}

// C-07: in-process shared chat-kill state keyed by env.DIRECTORY binding.
// Updated on every Directory /internal/chat-status and /internal/chat-kill so rooms on
// Node avoid per-message Directory RPCs while still refusing chat immediately on kill,
// on failed push, or when a room loads later.
const _dirChatState = new WeakMap();
export function getSharedChatState(dirBinding) {
  if (!dirBinding || typeof dirBinding !== "object") return null;
  return _dirChatState.get(dirBinding) || null;
}
export function setSharedChatState(dirBinding, killed, updatedAt) {
  if (!dirBinding || typeof dirBinding !== "object") return;
  _dirChatState.set(dirBinding, { killed: !!killed, updatedAt: Number(updatedAt) || 0 });
}
export const HEARTBEAT_TIMEOUT_MS = 60_000;
export const SILENT_TIMEOUT_MS = 10 * 60_000;
export const DELIST_TOMBSTONE_MS = 24 * 3600_000;
export const REVIEW_HIDE_TTL_MS = 60 * 60_000;
// Single configurable lifetime constant for cross-vibe matchmaker blocks AND salt rotation
// (24 hours by default; set env.MATCH_BLOCK_TTL_MS = "0" for session-only with zero DB writes).
export const MATCH_BLOCK_TTL_MS = 24 * 3600_000;
// Match receipts live at most 30 minutes (R4-B4: never 24h when nobody blocks!).
export const MATCH_RECEIPT_TTL_MS = 30 * 60_000;
// R5-B4: unused salt erased 2 minutes after its last receipt expires (strict choice).
export const SALT_IDLE_GRACE_MS = 2 * 60_000;
export const ACTIVE_ROOM_TTL_MS = 2 * 3600_000;
export const MAX_BLOCKS_PER_USER = 500;
export const MAX_TOTAL_BLOCKS = 100_000;
export const QUICK_JOIN_MIN_LISTENERS = 2;
export const QUICK_JOIN_MAX_FILL_RATIO = 0.8;
export const MAX_PAGE_LIMIT = 50;
export const DEFAULT_PAGE_LIMIT = 20;
export const MAX_PAGE_OFFSET = 200;

// Room tags: "anything" plus the six shared vibes (vibes.js). Older tags are read as the
// vibe that replaced them; rows stored under an older tag still list under the new one.
export const KNOWN_TAGS = new Set([...MATCH_VIBES, ...Object.keys(LEGACY_VIBES)]);

export function canonicalTag(raw) {
  return canonicalVibe(raw) || "";
}

const DOOR_ID = /^[A-Za-z0-9_-]{8,64}$/;
const RECEIPT_RE = /^[A-Za-z0-9_-]{24,64}$/;
const SORTS = new Set(["momentum", "listeners", "fresh"]);

export function getBlockTtlMs(env) {
  if (env && env.MATCH_BLOCK_TTL_MS !== undefined && env.MATCH_BLOCK_TTL_MS !== "") {
    const n = Number(env.MATCH_BLOCK_TTL_MS);
    if (Number.isFinite(n) && n >= 0) return Math.floor(n);
  }
  return MATCH_BLOCK_TTL_MS;
}

export async function signRoomAuth(secret, door, rawBody, ts = Date.now(), tag = "heartbeat") {
  return await signInternalAuth(secret, tag, door, rawBody, ts);
}

export async function verifyRoomAuth(secret, door, header, rawBody, now = Date.now(), tag = "heartbeat") {
  return await verifyInternalAuth(secret, tag, door, header, rawBody, now);
}

export function normalizeRoomsCacheUrl(url) {
  const rawTag = (url.searchParams.get("tag") || "").trim().toLowerCase();
  const unknownTag = rawTag.length > 0 && !KNOWN_TAGS.has(rawTag);
  const tag = unknownTag ? "_other" : canonicalTag(rawTag);
  const rawSort = (url.searchParams.get("sort") || "momentum").trim().toLowerCase();
  const sort = SORTS.has(rawSort) ? rawSort : "momentum";
  const limit = Math.min(MAX_PAGE_LIMIT, Math.max(1, Number.parseInt(url.searchParams.get("limit") || String(DEFAULT_PAGE_LIMIT), 10) || DEFAULT_PAGE_LIMIT));
  const rawOff = Number.parseInt(url.searchParams.get("offset") || "0", 10) || 0;
  const offset = Math.min(MAX_PAGE_OFFSET, Math.max(0, rawOff));
  const canon = new URL(`${url.origin}/api/rooms`);
  if (tag) canon.searchParams.set("tag", tag);
  canon.searchParams.set("sort", sort);
  canon.searchParams.set("limit", String(limit));
  canon.searchParams.set("offset", String(offset));
  return { url: canon, tag, unknownTag, sort, limit, offset };
}

export class Directory {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    this.sql = state.storage.sql;
    this._initialized = false;
  }

  ensureSchema() {
    if (this._initialized) return;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS rooms (
        door TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        tag TEXT NOT NULL,
        tier TEXT NOT NULL,
        listeners INTEGER NOT NULL,
        cap INTEGER NOT NULL,
        playing INTEGER NOT NULL,
        momentum REAL NOT NULL,
        track_name TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        last_heartbeat INTEGER NOT NULL,
        last_playing_at INTEGER NOT NULL,
        delisted INTEGER NOT NULL DEFAULT 0
      )
    `);
    this.sql.exec("CREATE INDEX IF NOT EXISTS idx_rooms_tag ON rooms(tag)");
    this.sql.exec("CREATE INDEX IF NOT EXISTS idx_rooms_hb ON rooms(last_heartbeat)");
    // Separate table for all active rooms (listed, unlisted, duets) for kill-switch fan-out.
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS active_rooms (
        door TEXT PRIMARY KEY,
        updated_at INTEGER NOT NULL
      )
    `);
    // Separate table for report hides so pausing 10 min & relisting cannot escape a hide.
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS room_hides (
        door TEXT PRIMARY KEY,
        hidden_at INTEGER NOT NULL,
        expires_at INTEGER NOT NULL
      )
    `);
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS delist_tombstones (
        door TEXT PRIMARY KEY,
        delisted_at INTEGER NOT NULL,
        expires_at INTEGER NOT NULL
      )
    `);
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS settings (
        k TEXT PRIMARY KEY,
        v TEXT NOT NULL,
        updated_at INTEGER NOT NULL
      )
    `);
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS match_block_salts (
        salt_id INTEGER PRIMARY KEY AUTOINCREMENT,
        salt TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        expires_at INTEGER NOT NULL,
        idle_at INTEGER NOT NULL DEFAULT 0
      )
    `);
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS match_blocks (
        pair_key TEXT PRIMARY KEY,
        blocker_hash TEXT NOT NULL,
        salt_id INTEGER NOT NULL,
        expires_at INTEGER NOT NULL
      )
    `);
    this.sql.exec("CREATE INDEX IF NOT EXISTS idx_match_blocks_blocker ON match_blocks(blocker_hash)");
    this.sql.exec("CREATE INDEX IF NOT EXISTS idx_match_blocks_exp ON match_blocks(expires_at)");
    // Opaque server-side match receipts (no hash or salt_id ever reaches a client).
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS match_receipts (
        receipt_id TEXT PRIMARY KEY,
        my_hash TEXT NOT NULL,
        peer_hash TEXT NOT NULL,
        peer_match_id TEXT NOT NULL,
        salt_id INTEGER NOT NULL,
        expires_at INTEGER NOT NULL
      )
    `);
    this.sql.exec("CREATE INDEX IF NOT EXISTS idx_match_receipts_exp ON match_receipts(expires_at)");
    // R2-B4: salts a live duet may still report under. A pin lasts only while its door is in
    // active_rooms, so a closed or silent duet frees its salt for erasure as before.
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS salt_pins (
        door TEXT NOT NULL,
        salt_id INTEGER NOT NULL,
        PRIMARY KEY (door, salt_id)
      )
    `);
    this._initialized = true;
    this._lastPruneAt = 0;
    this._nextAlarmAt = null;
  }

  pruneStale(now, { force = false } = {}) {
    if (!force && this._lastPruneAt > 0 && now >= this._lastPruneAt && now - this._lastPruneAt < PRUNE_STALE_INTERVAL_MS) {
      return false;
    }
    this._lastPruneAt = now;
    const hbCutoff = now - HEARTBEAT_TIMEOUT_MS;
    const silentCutoff = now - SILENT_TIMEOUT_MS;
    this.sql.exec(
      "DELETE FROM rooms WHERE last_heartbeat < ? OR (playing = 0 AND last_playing_at < ?)",
      hbCutoff,
      silentCutoff,
    );
    this.sql.exec("DELETE FROM room_hides WHERE expires_at <= ?", now);
    // expires_at = 0 means permanent owner delist (only removed on owner approve!).
    this.sql.exec("DELETE FROM delist_tombstones WHERE expires_at > 0 AND expires_at <= ?", now);
    this.sql.exec("DELETE FROM match_blocks WHERE expires_at <= ?", now);
    this.sql.exec("DELETE FROM match_receipts WHERE expires_at <= ?", now);
    this.sql.exec("DELETE FROM active_rooms WHERE updated_at < ?", now - ACTIVE_ROOM_TTL_MS);
    this.sql.exec("DELETE FROM salt_pins WHERE door NOT IN (SELECT door FROM active_rooms)");
    // Erase expired OR idle-past-grace salts no longer referenced by any live block, live receipt
    // or live duet (R2-B4: a duet reported after 32 minutes or 24 hours still finds its salt).
    this.sql.exec(
      `DELETE FROM match_block_salts
       WHERE (expires_at <= ? OR (idle_at > 0 AND idle_at <= ?))
         AND salt_id NOT IN (SELECT DISTINCT salt_id FROM match_blocks)
         AND salt_id NOT IN (SELECT DISTINCT salt_id FROM match_receipts)
         AND salt_id NOT IN (SELECT DISTINCT salt_id FROM salt_pins)`,
      now,
      now,
    );
    return true;
  }

  _forgetActiveDoor(door) {
    this.sql.exec("DELETE FROM active_rooms WHERE door = ?", door);
    this.sql.exec("DELETE FROM salt_pins WHERE door = ?", door);
  }

  _pinSalts(door, saltIds) {
    if (!door || !DOOR_ID.test(door)) return;
    for (const sid of new Set(saltIds)) {
      if (!Number.isInteger(sid)) continue;
      this.sql.exec(
        `INSERT OR IGNORE INTO salt_pins (door, salt_id)
         SELECT ?, salt_id FROM match_block_salts WHERE salt_id = ?`,
        door,
        sid,
      );
    }
  }

  async scheduleAlarm(now) {
    // B5: always force-prune expired rows before computing the next alarm so a throttled
    // pruneStale can never leave expired receipts/blocks behind with no alarm armed!
    this.pruneStale(now, { force: true });
    const r1 = this.sql.exec(
      "SELECT MIN(last_heartbeat) AS min_hb, MIN(CASE WHEN playing = 0 THEN last_playing_at ELSE NULL END) AS min_silent FROM rooms",
    ).toArray()[0];
    const r2 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM delist_tombstones WHERE expires_at > ?", now).toArray()[0];
    const r3 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_blocks WHERE expires_at > ?", now).toArray()[0];
    // Blocker 1 + R5-B4 fix: ONLY consider future expires_at / idle_at for salts!
    const r4 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_block_salts WHERE expires_at > ?", now).toArray()[0];
    const r7 = this.sql.exec("SELECT MIN(idle_at) AS min_exp FROM match_block_salts WHERE idle_at > ?", now).toArray()[0];
    const r5 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_receipts WHERE expires_at > ?", now).toArray()[0];
    const r6 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM room_hides WHERE expires_at > ?", now).toArray()[0];

    const due = [];
    if (r1?.min_hb != null && Number(r1.min_hb) + HEARTBEAT_TIMEOUT_MS > now) {
      due.push(Number(r1.min_hb) + HEARTBEAT_TIMEOUT_MS + 1);
    }
    if (r1?.min_silent != null && Number(r1.min_silent) + SILENT_TIMEOUT_MS > now) {
      due.push(Number(r1.min_silent) + SILENT_TIMEOUT_MS + 1);
    }
    if (r2?.min_exp != null) due.push(Number(r2.min_exp) + 1);
    if (r3?.min_exp != null) due.push(Number(r3.min_exp) + 1);
    if (r4?.min_exp != null) due.push(Number(r4.min_exp) + 1);
    if (r5?.min_exp != null) due.push(Number(r5.min_exp) + 1);
    if (r6?.min_exp != null) due.push(Number(r6.min_exp) + 1);
    if (r7?.min_exp != null) due.push(Number(r7.min_exp) + 1);
    if (due.length > 0) {
      const nextAt = Math.max(now + 1000, Math.min(...due));
      await safeSetAlarm(this.state.storage, nextAt, now, 1000);
      this._nextAlarmAt = nextAt;
    } else {
      await this.state.storage.deleteAlarm();
      this._nextAlarmAt = null;
    }
  }

  getSetting(key) {
    const row = this.sql.exec("SELECT v, updated_at FROM settings WHERE k = ?", key).toArray()[0];
    return row ? { value: row.v, updatedAt: Number(row.updated_at) } : null;
  }

  setSetting(key, value, now) {
    this.sql.exec(
      `INSERT INTO settings (k, v, updated_at) VALUES (?, ?, ?)
       ON CONFLICT(k) DO UPDATE SET v = excluded.v, updated_at = excluded.updated_at`,
      key,
      String(value),
      now,
    );
    if (key === "chat_killed") {
      setSharedChatState(this.env?.DIRECTORY, String(value) !== "0", now);
    }
  }

  // Returns { active, salts } where `salts` includes the active salt PLUS any older salts
  // still referenced by live match_blocks so blocks ALWAYS hold their full TTL across rotation!
  getLiveBlockSalts(now) {
    const ttl = getBlockTtlMs(this.env);
    if (ttl <= 0) return { active: null, salts: [] };
    let active = this.sql.exec(
      "SELECT salt_id, salt, expires_at FROM match_block_salts WHERE expires_at > ? ORDER BY salt_id DESC LIMIT 1",
      now,
    ).toArray()[0];
    if (!active) {
      const salt = randomToken(32);
      const exp = now + ttl; // rotation derived from the single MATCH_BLOCK_TTL_MS constant!
      const idleAt = now + SALT_IDLE_GRACE_MS;
      this.sql.exec(
        "INSERT INTO match_block_salts (salt, created_at, expires_at, idle_at) VALUES (?, ?, ?, ?)",
        salt,
        now,
        exp,
        idleAt,
      );
      active = this.sql.exec(
        "SELECT salt_id, salt, expires_at FROM match_block_salts ORDER BY salt_id DESC LIMIT 1",
      ).toArray()[0];
    } else {
      this.sql.exec(
        "UPDATE match_block_salts SET idle_at = MAX(idle_at, ?) WHERE salt_id = ?",
        now + SALT_IDLE_GRACE_MS,
        Number(active.salt_id),
      );
    }
    const allLive = this.sql.exec(
      `SELECT salt_id, salt, expires_at FROM match_block_salts
       WHERE expires_at > ?
          OR salt_id IN (SELECT DISTINCT salt_id FROM match_blocks WHERE expires_at > ?)
          OR salt_id IN (SELECT DISTINCT salt_id FROM match_receipts WHERE expires_at > ?)
       ORDER BY salt_id DESC`,
      now,
      now,
      now,
    ).toArray();
    return {
      active: { salt_id: Number(active.salt_id), salt: active.salt, expires_at: Number(active.expires_at) },
      salts: allLive.map((s) => ({ salt_id: Number(s.salt_id), salt: s.salt, expires_at: Number(s.expires_at) })),
    };
  }

  async fetch(request) {
    this.ensureSchema();
    const url = new URL(request.url);
    const now = Date.now();
    const secret = this.env.DIRECTORY_SECRET || "";

    // Register / unregister active rooms (listed, unlisted, AND duets) for kill-switch fan-out.
    if (url.pathname === "/internal/active-room" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const door = safeString(parsed.body.door);
      if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_door" }, 400);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "active-room", door, authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      if (parsed.body.active === false) {
        this._forgetActiveDoor(door);
      } else {
        this.sql.exec(
          `INSERT INTO active_rooms (door, updated_at) VALUES (?, ?)
           ON CONFLICT(door) DO UPDATE SET updated_at = excluded.updated_at`,
          door,
          now,
        );
        // R3-B4: a duet back on the list pins its salts again, if they still exist.
        if (Array.isArray(parsed.body.pin_salts)) this._pinSalts(door, parsed.body.pin_salts.slice(0, 8));
      }
      return jsonResponse({ ok: true });
    }

    // Internal relay-wide chat kill switch status.
    if (url.pathname === "/internal/chat-status" && request.method === "GET") {
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "chat-status", "global", authHeader, "", now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const row = this.getSetting("chat_killed");
      if (!row) {
        setSharedChatState(this.env?.DIRECTORY, true, 0);
        return jsonResponse({ chat_killed: true, missing: true, updated_at: 0 });
      }
      const killed = row.value !== "0";
      setSharedChatState(this.env?.DIRECTORY, killed, row.updatedAt);
      return jsonResponse({ chat_killed: killed, missing: false, updated_at: row.updatedAt });
    }

    // Internal relay-wide chat kill switch toggle + returns ALL active doors (listed, unlisted, duets).
    if (url.pathname === "/internal/chat-kill" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "admin-chat-kill", "global", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const disabled = parsed.body.disabled !== false;
      this.setSetting("chat_killed", disabled ? "1" : "0", now);
      setSharedChatState(this.env?.DIRECTORY, disabled, now);
      const doorsSet = new Set([
        ...this.sql.exec("SELECT door FROM rooms").toArray().map((r) => r.door),
        ...this.sql.exec("SELECT door FROM active_rooms").toArray().map((r) => r.door),
      ]);
      return jsonResponse({ ok: true, chat_killed: disabled, updated_at: now, active_doors: [...doorsSet] });
    }

    // Internal owner list of hidden rooms pending review.
    if (url.pathname === "/internal/room-review-list" && request.method === "GET") {
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "admin-review", "global", authHeader, "", now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      this.pruneStale(now);
      const rows = this.sql.exec(
        `SELECT h.door, h.hidden_at, h.expires_at, r.title, r.tag, r.listeners
         FROM room_hides h
         LEFT JOIN rooms r ON r.door = h.door
         WHERE h.expires_at > ?
         ORDER BY h.hidden_at DESC
         LIMIT 100`,
        now,
      ).toArray();
      return jsonResponse({
        pending: rows.map((r) => ({
          door: r.door,
          hidden_at: Number(r.hidden_at),
          expires_at: Number(r.expires_at),
          title: r.title || "",
          tag: r.tag || "",
          listeners: r.listeners != null ? Number(r.listeners) : 0,
        })),
      });
    }

    // Internal owner review decision (approve or delist).
    if (url.pathname === "/internal/room-review" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "admin-review", "global", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const door = safeString(parsed.body.door);
      const action = safeString(parsed.body.action);
      if (!DOOR_ID.test(door) || (action !== "approve" && action !== "delist")) {
        return jsonResponse({ error: "invalid_review" }, 400);
      }
      this.sql.exec("DELETE FROM room_hides WHERE door = ?", door);
      if (action === "approve") {
        this.sql.exec("UPDATE rooms SET delisted = 0 WHERE door = ?", door);
        this.sql.exec("DELETE FROM delist_tombstones WHERE door = ?", door);
      } else {
        // Owner delist is permanent (expires_at = 0) until the owner explicitly restores it!
        this.sql.exec("UPDATE rooms SET delisted = 1 WHERE door = ?", door);
        this.sql.exec(
          `INSERT INTO delist_tombstones (door, delisted_at, expires_at) VALUES (?, ?, 0)
           ON CONFLICT(door) DO UPDATE SET delisted_at = excluded.delisted_at, expires_at = 0`,
          door,
          now,
        );
      }
      invalidateRoomsCache(this.env?.DIRECTORY);
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, door, action });
    }

    // Internal matchmaker live salts retrieval (active + all salts referenced by live blocks).
    if ((url.pathname === "/internal/match-salt" || url.pathname === "/internal/match-salts") && request.method === "GET") {
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "salt", authHeader, "", now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      this.pruneStale(now);
      const live = this.getLiveBlockSalts(now);
      await this.scheduleAlarm(now);
      if (url.pathname === "/internal/match-salt" && live.active) {
        return jsonResponse({ ...live.active, salts: live.salts });
      }
      return jsonResponse(live);
    }

    // Internal opaque match receipt storage (Blocker 4: no hash or salt_id reaches client!).
    if (url.pathname === "/internal/match-receipt" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "receipt", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const ttl = getBlockTtlMs(this.env);
      if (ttl <= 0) return jsonResponse({ ok: true, session_only: true });
      this.pruneStale(now);
      const { my_hash, peer_hash, peer_match_id, salt_id } = parsed.body;
      if (typeof my_hash !== "string" || typeof peer_hash !== "string" || typeof peer_match_id !== "string" || !Number.isInteger(salt_id)) {
        return jsonResponse({ error: "invalid_receipt" }, 400);
      }
      // R5-B4: refuse receipts naming an already-erased salt!
      const saltRow = this.sql.exec("SELECT salt_id FROM match_block_salts WHERE salt_id = ?", salt_id).toArray()[0];
      if (!saltRow) {
        return jsonResponse({ error: "salt_expired" }, 409);
      }
      const activeDoor = safeString(parsed.body.active_door);
      if (activeDoor && DOOR_ID.test(activeDoor)) {
        this.sql.exec(
          `INSERT INTO active_rooms (door, updated_at) VALUES (?, ?)
           ON CONFLICT(door) DO UPDATE SET updated_at = excluded.updated_at`,
          activeDoor,
          now,
        );
        const extra = Array.isArray(parsed.body.pin_salts) ? parsed.body.pin_salts.slice(0, 8) : [];
        this._pinSalts(activeDoor, [salt_id, ...extra]);
      }
      const receiptId = randomToken(32);
      // R4-B4: receipts expire in at most 30 minutes on their own schedule (never 24h!).
      const exp = now + Math.min(ttl, MATCH_RECEIPT_TTL_MS);
      this.sql.exec(
        "INSERT INTO match_receipts (receipt_id, my_hash, peer_hash, peer_match_id, salt_id, expires_at) VALUES (?, ?, ?, ?, ?, ?)",
        receiptId,
        my_hash,
        peer_hash,
        peer_match_id,
        salt_id,
        exp,
      );
      // R5-B4: unused salt will be erased 2 minutes after this receipt expires if no block is made!
      this.sql.exec(
        "UPDATE match_block_salts SET idle_at = MAX(idle_at, ?) WHERE salt_id = ?",
        exp + SALT_IDLE_GRACE_MS,
        salt_id,
      );
      // Only re-scan scheduleAlarm if no earlier future alarm is already armed.
      if (this._nextAlarmAt === null || this._nextAlarmAt <= now || exp + 1 < this._nextAlarmAt) {
        await this.scheduleAlarm(now);
      }
      return jsonResponse({ ok: true, receipt_id: receiptId, expires_at: exp });
    }

    // Internal block by opaque receipt_id (Blocker 4: resolves hashes server-side only!).
    if (url.pathname === "/internal/match-block-by-receipt" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "by-receipt", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      this.pruneStale(now);
      const receiptId = safeString(parsed.body.receipt_id);
      const peerMatchId = safeString(parsed.body.peer_match_id);
      if (!RECEIPT_RE.test(receiptId) || !peerMatchId) {
        return jsonResponse({ error: "not_a_match_participant" }, 403);
      }
      const rec = this.sql.exec(
        "SELECT my_hash, peer_hash, peer_match_id, salt_id, expires_at FROM match_receipts WHERE receipt_id = ? AND expires_at > ?",
        receiptId,
        now,
      ).toArray()[0];
      if (!rec || rec.peer_match_id !== peerMatchId) {
        return jsonResponse({ error: "not_a_match_participant" }, 403);
      }
      const pairKey = rec.my_hash < rec.peer_hash ? `${rec.my_hash}\0${rec.peer_hash}` : `${rec.peer_hash}\0${rec.my_hash}`;
      const existing = this.sql.exec("SELECT expires_at FROM match_blocks WHERE pair_key = ? AND expires_at > ?", pairKey, now).toArray()[0];
      if (existing) {
        return jsonResponse({ ok: true, expires_at: Number(existing.expires_at), extended: false });
      }
      const userCnt = Number(this.sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE blocker_hash = ?", rec.my_hash).toArray()[0]?.c || 0);
      if (userCnt >= MAX_BLOCKS_PER_USER) return jsonResponse({ error: "block_cap_reached" }, 429);
      const totalCnt = Number(this.sql.exec("SELECT COUNT(*) AS c FROM match_blocks").toArray()[0]?.c || 0);
      if (totalCnt >= MAX_TOTAL_BLOCKS) return jsonResponse({ error: "global_block_cap_reached" }, 503);

      const ttl = getBlockTtlMs(this.env);
      const exp = now + ttl;
      this.sql.exec(
        "INSERT OR IGNORE INTO match_blocks (pair_key, blocker_hash, salt_id, expires_at) VALUES (?, ?, ?, ?)",
        pairKey,
        rec.my_hash,
        Number(rec.salt_id),
        exp,
      );
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, expires_at: exp });
    }

    // Internal matchmaker cross-vibe block write (direct, e.g. from live Matchmaker receipt).
    if (url.pathname === "/internal/match-block" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "add", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const ttl = getBlockTtlMs(this.env);
      if (ttl <= 0) return jsonResponse({ ok: true, expires_at: 0, session_only: true });
      this.pruneStale(now);
      const pairKey = safeString(parsed.body.pair_key);
      const blockerHash = safeString(parsed.body.blocker_hash);
      const live = this.getLiveBlockSalts(now);
      const saltId = Number.isInteger(parsed.body.salt_id) ? parsed.body.salt_id : live.active.salt_id;
      if (!pairKey || pairKey.length > 140 || !blockerHash || blockerHash.length > 64) {
        return jsonResponse({ error: "invalid_block" }, 400);
      }
      // R2-B4: never write a block under an erased salt (it could never match again).
      if (!this.sql.exec("SELECT salt_id FROM match_block_salts WHERE salt_id = ?", saltId).toArray()[0]) {
        return jsonResponse({ error: "salt_expired" }, 409);
      }
      const existing = this.sql.exec("SELECT expires_at FROM match_blocks WHERE pair_key = ? AND expires_at > ?", pairKey, now).toArray()[0];
      if (existing) {
        return jsonResponse({ ok: true, expires_at: Number(existing.expires_at), extended: false });
      }
      const userCnt = Number(this.sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE blocker_hash = ?", blockerHash).toArray()[0]?.c || 0);
      if (userCnt >= MAX_BLOCKS_PER_USER) return jsonResponse({ error: "block_cap_reached" }, 429);
      const totalCnt = Number(this.sql.exec("SELECT COUNT(*) AS c FROM match_blocks").toArray()[0]?.c || 0);
      if (totalCnt >= MAX_TOTAL_BLOCKS) return jsonResponse({ error: "global_block_cap_reached" }, 503);
      const exp = now + ttl;
      this.sql.exec(
        "INSERT OR IGNORE INTO match_blocks (pair_key, blocker_hash, salt_id, expires_at) VALUES (?, ?, ?, ?)",
        pairKey,
        blockerHash,
        saltId,
        exp,
      );
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, expires_at: exp });
    }

    // Internal matchmaker cross-vibe block check (max 25 keys per batch).
    if (url.pathname === "/internal/match-block-check" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "check", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const keys = Array.isArray(parsed.body.pair_keys)
        ? parsed.body.pair_keys.filter((k) => typeof k === "string" && k.length > 0 && k.length <= 140).slice(0, 25)
        : [];
      const blocked = [];
      for (const k of keys) {
        const row = this.sql.exec("SELECT 1 AS hit FROM match_blocks WHERE pair_key = ? AND expires_at > ?", k, now).toArray()[0];
        if (row) blocked.push(k);
      }
      return jsonResponse({ blocked });
    }

    // Internal room-only heartbeat / listing endpoint (domain tag: "heartbeat").
    if (url.pathname === "/internal/heartbeat" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const body = parsed.body;
      const door = safeString(body.door);
      if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_door" }, 400);

      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "heartbeat", door, authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forged_listing" }, 403);
      }

      this.pruneStale(now);
      const tomb = this.sql.exec("SELECT 1 AS hit FROM delist_tombstones WHERE door = ? AND (expires_at = 0 OR expires_at > ?)", door, now).toArray()[0];
      if (tomb) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
        invalidateRoomsCache(this.env?.DIRECTORY);
        return jsonResponse({ ok: true, door, delisted: true });
      }
      // Refresh active_rooms heartbeat timestamp so live rooms stay on the kill fan-out list.
      this.sql.exec(
        `INSERT INTO active_rooms (door, updated_at) VALUES (?, ?)
         ON CONFLICT(door) DO UPDATE SET updated_at = excluded.updated_at`,
        door,
        now,
      );

      const title = clean(safeString(body.title, "Public Room"), 48) || "Public Room";
      const rawTag = safeString(body.tag).toLowerCase();
      const tag = canonicalTag(rawTag) || "anything";
      const tier = body.tier === "radio" || body.tier === "duet" ? body.tier : "room";
      const cap = Number.isInteger(body.cap) && body.cap >= 2 && body.cap <= 500 ? body.cap : 50;
      const listeners = Number.isInteger(body.listeners) && body.listeners >= 0 ? Math.min(body.listeners, cap) : 0;
      const playing = body.playing === true ? 1 : 0;
      const momentum = typeof body.momentum === "number" && Number.isFinite(body.momentum) && body.momentum >= 0 ? body.momentum : listeners;
      const trackName = clean(safeString(body.track_name), 120);

      const existing = this.sql.exec(
        "SELECT created_at, last_playing_at, delisted FROM rooms WHERE door = ?",
        door,
      ).toArray()[0];
      const createdAt = existing ? Number(existing.created_at) : now;
      const lastPlayingAt = playing ? now : (existing ? Number(existing.last_playing_at) : now);
      if (existing && !playing && now - lastPlayingAt > SILENT_TIMEOUT_MS) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
        invalidateRoomsCache(this.env?.DIRECTORY);
        await this.scheduleAlarm(now);
        return jsonResponse({ ok: true, door, dropped: "silent_timeout" });
      }
      const delisted = existing ? Number(existing.delisted) : 0;

      this.sql.exec(
        `INSERT INTO rooms (door, title, tag, tier, listeners, cap, playing, momentum, track_name, created_at, last_heartbeat, last_playing_at, delisted)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(door) DO UPDATE SET
           title = excluded.title,
           tag = excluded.tag,
           tier = excluded.tier,
           listeners = excluded.listeners,
           cap = excluded.cap,
           playing = excluded.playing,
           momentum = excluded.momentum,
           track_name = excluded.track_name,
           last_heartbeat = excluded.last_heartbeat,
           last_playing_at = excluded.last_playing_at`,
        door, title, tag, tier, listeners, cap, playing, momentum, trackName, createdAt, now, lastPlayingAt, delisted,
      );
      if (!existing) invalidateRoomsCache(this.env?.DIRECTORY);
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, door, delisted: delisted === 1 });
    }

    // Internal room-only hide-for-review endpoint (stored in separate room_hides table so pause/relist cannot escape!).
    if (url.pathname === "/internal/hide-review" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const door = safeString(parsed.body.door);
      if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_door" }, 400);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "hide-review", door, authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forged_hide" }, 403);
      }
      const exp = now + REVIEW_HIDE_TTL_MS;
      this.sql.exec(
        `INSERT INTO room_hides (door, hidden_at, expires_at) VALUES (?, ?, ?)
         ON CONFLICT(door) DO UPDATE SET hidden_at = excluded.hidden_at, expires_at = excluded.expires_at`,
        door,
        now,
        exp,
      );
      invalidateRoomsCache(this.env?.DIRECTORY);
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, review_pending: true, expires_at: exp });
    }

    // Internal room-only delist / remove endpoint (domain tag: "delist").
    if (url.pathname === "/internal/delist" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const body = parsed.body;
      const door = safeString(body.door);
      if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_door" }, 400);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "delist", door, authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forged_delist" }, 403);
      }
      if (body.remove === true) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
        this._forgetActiveDoor(door);
      } else {
        // Owner delist is permanent (expires_at = 0) until the owner explicitly restores it!
        this.sql.exec("UPDATE rooms SET delisted = 1 WHERE door = ?", door);
        this.sql.exec(
          `INSERT INTO delist_tombstones (door, delisted_at, expires_at) VALUES (?, ?, 0)
           ON CONFLICT(door) DO UPDATE SET delisted_at = excluded.delisted_at, expires_at = 0`,
          door,
          now,
        );
      }
      invalidateRoomsCache(this.env?.DIRECTORY);
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true });
    }

    // Public list: GET /rooms?tag=&sort=momentum|listeners|fresh&limit=&offset=
    if (url.pathname === "/rooms" && request.method === "GET") {
      this.pruneStale(now);
      const { tag, unknownTag, sort, limit, offset } = normalizeRoomsCacheUrl(url);
      if (unknownTag) {
        return jsonResponse(
          { rooms: [], total: 0, limit, offset, has_more: false },
          200,
          { "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}` },
        );
      }

      const orderSql =
        sort === "listeners"
          ? "ORDER BY listeners DESC, momentum DESC, created_at DESC"
          : sort === "fresh"
            ? "ORDER BY created_at DESC, listeners DESC"
            : "ORDER BY momentum DESC, listeners DESC, created_at DESC";

      const baseWhere = "WHERE delisted = 0 AND door NOT IN (SELECT door FROM room_hides WHERE expires_at > ?)";
      const spellings = tag ? vibeSpellings(tag) : [];
      const whereSql = tag ? `${baseWhere} AND tag IN (${spellings.map(() => "?").join(", ")})` : baseWhere;
      const countArgs = tag ? [now, ...spellings] : [now];
      const totalRow = this.sql.exec(`SELECT COUNT(*) AS cnt FROM rooms ${whereSql}`, ...countArgs).toArray()[0];
      const total = Number(totalRow?.cnt || 0);

      const queryArgs = tag ? [now, ...spellings, limit, offset] : [now, limit, offset];
      const rows = this.sql.exec(
        `SELECT door, title, tag, tier, listeners, cap, playing, momentum, track_name, created_at
         FROM rooms ${whereSql} ${orderSql} LIMIT ? OFFSET ?`,
        ...queryArgs,
      ).toArray();

      const rooms = rows.map((r) => ({
        door: r.door,
        title: r.title,
        tag: canonicalTag(r.tag) || r.tag,
        tier: r.tier,
        listeners: Number(r.listeners),
        cap: Number(r.cap),
        playing: Number(r.playing) === 1,
        momentum: Number(r.momentum),
        track_name: r.track_name,
        created_at: Number(r.created_at),
      }));

      return jsonResponse(
        { rooms, total, limit, offset, has_more: offset + rooms.length < total },
        200,
        { "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}` },
      );
    }

    // Quick-join: POST /quick-join
    if (url.pathname === "/quick-join" && request.method === "POST") {
      this.pruneStale(now);
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const body = parsed.body;
      const rawTag = safeString(body.tag).trim().toLowerCase();
      const tag = canonicalTag(rawTag);
      const exclude = Array.isArray(body.exclude)
        ? new Set(body.exclude.filter((d) => typeof d === "string" && DOOR_ID.test(d)).slice(0, 50))
        : new Set();

      const baseWhere = "WHERE delisted = 0 AND door NOT IN (SELECT door FROM room_hides WHERE expires_at > ?) AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80)";
      const spellings = tag ? vibeSpellings(tag) : [];
      const whereSql = tag ? `${baseWhere} AND tag IN (${spellings.map(() => "?").join(", ")})` : baseWhere;
      const args = tag ? [now, QUICK_JOIN_MIN_LISTENERS, ...spellings] : [now, QUICK_JOIN_MIN_LISTENERS];
      const candidates = this.sql.exec(
        `SELECT door, title, tag, tier, listeners, cap, playing, momentum, track_name, created_at
         FROM rooms ${whereSql}
         ORDER BY momentum DESC, listeners DESC, created_at DESC
         LIMIT 60`,
        ...args,
      ).toArray();

      const pick = candidates.find((c) => !exclude.has(c.door));
      if (!pick) {
        return jsonResponse({ found: false, error: "no_matching_room" }, 404, { "cache-control": "no-store" });
      }
      return jsonResponse({
        found: true,
        room: {
          door: pick.door,
          title: pick.title,
          tag: canonicalTag(pick.tag) || pick.tag,
          tier: pick.tier,
          listeners: Number(pick.listeners),
          cap: Number(pick.cap),
          playing: true,
          momentum: Number(pick.momentum),
          track_name: pick.track_name,
        },
      }, 200, { "cache-control": "no-store" });
    }

    return jsonResponse({ error: "not_found" }, 404);
  }

  async alarm() {
    this.ensureSchema();
    const now = Date.now();
    this._nextAlarmAt = null;
    this.pruneStale(now, { force: true });
    invalidateRoomsCache(this.env?.DIRECTORY);
    await this.scheduleAlarm(now);
  }

  // Direct in-process methods (reachable ONLY via Symbol.for("noobify.directDoCall") on Node
  // DO stubs, never from external HTTP/WS): keep every validation and pruning check intact
  // while avoiding internal HTTP Request/Response/JSON/HMAC round-trips on the hot path.
  async directGetLiveSalts(now = Date.now()) {
    this.ensureSchema();
    this.pruneStale(now);
    const live = this.getLiveBlockSalts(now);
    const saltIdleAt = live.active ? now + SALT_IDLE_GRACE_MS : null;
    if (
      this._nextAlarmAt === null ||
      this._nextAlarmAt <= now ||
      (saltIdleAt !== null && saltIdleAt + 1 < this._nextAlarmAt)
    ) {
      await this.scheduleAlarm(now);
    }
    return live;
  }

  directCheckBlockedPairs(pairKeys, now = Date.now()) {
    this.ensureSchema();
    const keys = Array.isArray(pairKeys)
      ? pairKeys.filter((k) => typeof k === "string" && k.length > 0 && k.length <= 140)
      : [];
    const blocked = [];
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      const row = this.sql.exec("SELECT 1 AS hit FROM match_blocks WHERE pair_key = ? AND expires_at > ?", k, now).toArray()[0];
      if (row) blocked.push(k);
    }
    return blocked;
  }

  directRegisterActiveRoom(door, active, now = Date.now(), pinSalts = []) {
    this.ensureSchema();
    const d = safeString(door);
    if (!DOOR_ID.test(d)) return { ok: false, status: 400, error: "bad_door" };
    if (active === false) {
      this._forgetActiveDoor(d);
    } else {
      this.sql.exec(
        `INSERT INTO active_rooms (door, updated_at) VALUES (?, ?)
         ON CONFLICT(door) DO UPDATE SET updated_at = excluded.updated_at`,
        d,
        now,
      );
      // R3-B4: a duet back on the list pins its salts again, if they still exist.
      if (Array.isArray(pinSalts)) this._pinSalts(d, pinSalts.slice(0, 8));
    }
    return { ok: true };
  }

  async directStoreMatchReceipts(items, now = Date.now(), activeDoor = null, pinSaltIds = []) {
    this.ensureSchema();
    const ttl = getBlockTtlMs(this.env);
    if (ttl <= 0) {
      if (activeDoor && DOOR_ID.test(activeDoor)) {
        this.sql.exec(
          `INSERT INTO active_rooms (door, updated_at) VALUES (?, ?)
           ON CONFLICT(door) DO UPDATE SET updated_at = excluded.updated_at`,
          activeDoor,
          now,
        );
      }
      return { ok: true, session_only: true, receipt_ids: items.map(() => randomToken(32)) };
    }
    this.pruneStale(now);
    if (!Array.isArray(items) || items.length === 0) {
      return { ok: false, status: 400, error: "invalid_receipt" };
    }
    const exp = now + Math.min(ttl, MATCH_RECEIPT_TTL_MS);
    const checkedSalts = new Set();
    for (let i = 0; i < items.length; i++) {
      const it = items[i];
      if (
        !it ||
        typeof it.my_hash !== "string" ||
        typeof it.peer_hash !== "string" ||
        typeof it.peer_match_id !== "string" ||
        !Number.isInteger(it.salt_id)
      ) {
        return { ok: false, status: 400, error: "invalid_receipt" };
      }
      if (!checkedSalts.has(it.salt_id)) {
        const saltRow = this.sql.exec("SELECT salt_id FROM match_block_salts WHERE salt_id = ?", it.salt_id).toArray()[0];
        if (!saltRow) {
          return { ok: false, status: 409, error: "salt_expired" };
        }
        checkedSalts.add(it.salt_id);
      }
    }
    const receiptIds = [];
    const writeAll = () => {
      if (activeDoor && DOOR_ID.test(activeDoor)) {
        this.sql.exec(
          `INSERT INTO active_rooms (door, updated_at) VALUES (?, ?)
           ON CONFLICT(door) DO UPDATE SET updated_at = excluded.updated_at`,
          activeDoor,
          now,
        );
      }
      if (activeDoor && DOOR_ID.test(activeDoor)) {
        const extra = Array.isArray(pinSaltIds) ? pinSaltIds.slice(0, 8) : [];
        this._pinSalts(activeDoor, [...checkedSalts, ...extra]);
      }
      for (let i = 0; i < items.length; i++) {
        const it = items[i];
        const receiptId = randomToken(32);
        receiptIds.push(receiptId);
        this.sql.exec(
          "INSERT INTO match_receipts (receipt_id, my_hash, peer_hash, peer_match_id, salt_id, expires_at) VALUES (?, ?, ?, ?, ?, ?)",
          receiptId,
          it.my_hash,
          it.peer_hash,
          it.peer_match_id,
          it.salt_id,
          exp,
        );
      }
      for (const sid of checkedSalts) {
        this.sql.exec(
          "UPDATE match_block_salts SET idle_at = MAX(idle_at, ?) WHERE salt_id = ?",
          exp + SALT_IDLE_GRACE_MS,
          sid,
        );
      }
    };
    if (typeof this.sql.transaction === "function") {
      this.sql.transaction(writeAll);
    } else {
      writeAll();
    }
    if (this._nextAlarmAt === null || this._nextAlarmAt <= now || exp + 1 < this._nextAlarmAt) {
      await this.scheduleAlarm(now);
    }
    return { ok: true, receipt_ids: receiptIds, expires_at: exp };
  }
}

function checkOwnerBearer(request, env) {
  const ownerSecret = env?.OWNER_SECRET || "";
  if (typeof ownerSecret !== "string" || ownerSecret.length < MIN_SECRET_LEN) {
    return { ok: false, status: 503, error: "admin_not_configured" };
  }
  if (typeof env?.DIRECTORY_SECRET === "string" && constantTimeEqual(ownerSecret, env.DIRECTORY_SECRET)) {
    return { ok: false, status: 503, error: "secrets_must_differ" };
  }
  const auth = request.headers.get("Authorization") || "";
  const prefix = "Bearer ";
  if (!auth.startsWith(prefix) || !constantTimeEqual(auth.slice(prefix.length), ownerSecret)) {
    return { ok: false, status: 403, error: "forbidden" };
  }
  return { ok: true };
}

async function deliverChatKillWithRetry(env, stub, door, raw) {
  const roomStub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(door));
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const rSig = await signInternalAuth(env.DIRECTORY_SECRET, "chat-kill", door, raw);
      const res = await roomStub.fetch(new Request("https://public-room/internal/chat-kill", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Door": door, "X-Noobify-Room-Auth": rSig },
        body: raw,
      }));
      if (res && res.ok) return { ok: true, gone: false };
      if (res && (res.status === 404 || res.status === 410)) {
        // Advisory fix: room is already closed/gone; remove it from active_rooms so the kill list never grows unbounded!
        try {
          const delRaw = JSON.stringify({ door, active: false });
          const delSig = await signInternalAuth(env.DIRECTORY_SECRET, "active-room", door, delRaw);
          await stub.fetch(new Request("https://directory/internal/active-room", {
            method: "POST",
            headers: { "content-type": "application/json", "X-Noobify-Room-Auth": delSig },
            body: delRaw,
          }));
        } catch {}
        return { ok: false, gone: true };
      }
    } catch {}
  }
  return { ok: false, gone: false };
}

export async function routeDirectory(request, env, ctx, url) {
  // Owner-authenticated relay-wide chat kill switch: GET/POST /api/admin/chat-kill
  if (url.pathname === "/api/admin/chat-kill") {
    if (request.method !== "POST" && request.method !== "GET") {
      return new Response("GET or POST only\n", { status: 405, headers: { allow: "GET, POST" } });
    }
    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "OWNER_ADMIN", ipKey: ip, prefix48Key: p48 }))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
    const authCheck = checkOwnerBearer(request, env);
    if (!authCheck.ok) return jsonResponse({ error: authCheck.error }, authCheck.status);

    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
    if (request.method === "GET") {
      const sig = await signInternalAuth(env.DIRECTORY_SECRET, "chat-status", "global", "");
      return await stub.fetch(new Request("https://directory/internal/chat-status", {
        method: "GET",
        headers: { "X-Noobify-Room-Auth": sig },
      }));
    }
    const parsed = await readJsonBody(request);
    if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
    const disabled = parsed.body.disabled !== false;
    const raw = JSON.stringify({ disabled });
    const sig = await signInternalAuth(env.DIRECTORY_SECRET, "admin-chat-kill", "global", raw);
    const dirRes = await stub.fetch(new Request("https://directory/internal/chat-kill", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
    if (!dirRes.ok) return dirRes;
    const data = await dirRes.json();
    // Fan out to ALL active rooms (listed, unlisted, duets), retry once, count ONLY real deliveries!
    const activeDoors = Array.isArray(data.active_doors) ? data.active_doors : [];
    const results = await Promise.all(activeDoors.map((door) => deliverChatKillWithRetry(env, stub, door, raw)));
    const notifiedRooms = results.filter((r) => r.ok).length;
    const prunedRooms = results.filter((r) => r.gone).length;
    return jsonResponse({
      ok: true,
      chat_killed: data.chat_killed,
      updated_at: data.updated_at,
      notified_rooms: notifiedRooms,
      failed_rooms: activeDoors.length - notifiedRooms - prunedRooms,
      pruned_rooms: prunedRooms,
    });
  }

  // Owner-authenticated room review route: GET (list pending) & POST (approve / delist)
  if (url.pathname === "/api/admin/room-review") {
    if (request.method !== "POST" && request.method !== "GET") {
      return new Response("GET or POST only\n", { status: 405, headers: { allow: "GET, POST" } });
    }
    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "OWNER_ADMIN", ipKey: ip, prefix48Key: p48 }))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
    const authCheck = checkOwnerBearer(request, env);
    if (!authCheck.ok) return jsonResponse({ error: authCheck.error }, authCheck.status);

    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
    if (request.method === "GET") {
      const sig = await signInternalAuth(env.DIRECTORY_SECRET, "admin-review", "global", "");
      return await stub.fetch(new Request("https://directory/internal/room-review-list", {
        method: "GET",
        headers: { "X-Noobify-Room-Auth": sig },
      }));
    }
    const parsed = await readJsonBody(request);
    if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
    const door = safeString(parsed.body.door);
    const action = safeString(parsed.body.action);
    const raw = JSON.stringify({ door, action });
    const sig = await signInternalAuth(env.DIRECTORY_SECRET, "admin-review", "global", raw);
    const res = await stub.fetch(new Request("https://directory/internal/room-review", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
    // On owner approval, reset the room's reviewPending state so future reports work again!
    if (res.ok && action === "approve" && DOOR_ID.test(door)) {
      try {
        const roomStub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(door));
        const resetRaw = JSON.stringify({ door });
        const rSig = await signInternalAuth(env.DIRECTORY_SECRET, "review-reset", door, resetRaw);
        await roomStub.fetch(new Request("https://public-room/internal/review-reset", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Door": door, "X-Noobify-Room-Auth": rSig },
          body: resetRaw,
        }));
      } catch {}
    }
    return res;
  }

  // GET /api/rooms (5 s pre-serialized, single-flight in-memory cache + Cloudflare Cache API
  // checked BEFORE ROOMS_LIST rate limiter so 30 honest users behind one NAT never get locked out!)
  if (url.pathname === "/api/rooms" || url.pathname === "/api/rooms/") {
    if (request.method !== "GET") {
      return new Response("GET only\n", { status: 405, headers: { allow: "GET" } });
    }
    const { url: canonUrl, unknownTag, limit, offset } = normalizeRoomsCacheUrl(url);
    const cache = globalThis.caches?.default;
    const cacheKey = new Request(canonUrl.toString(), { method: "GET" });
    if (cache) {
      const hit = await cache.match(cacheKey);
      if (hit) return hit;
    }
    const cacheStr = canonUrl.search || "?";
    const memCache = cache ? null : getRoomsCacheState(env.DIRECTORY);
    const nowMs = Date.now();
    if (memCache) {
      const hit = memCache.entries.get(cacheStr);
      if (hit && nowMs < hit.expiresAt) {
        return new Response(hit.body, {
          status: 200,
          headers: {
            "content-type": "application/json; charset=utf-8",
            "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}`,
            "x-content-type-options": "nosniff",
          },
        });
      }
      if (hit) memCache.entries.delete(cacheStr);
    }

    // Single-flight deduplication: concurrent misses for the same canonical query share one build.
    if (memCache && memCache.inFlight.has(cacheStr)) {
      const shared = await memCache.inFlight.get(cacheStr);
      if (shared.ok) {
        return new Response(shared.body, {
          status: 200,
          headers: {
            "content-type": "application/json; charset=utf-8",
            "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}`,
            "x-content-type-options": "nosniff",
          },
        });
      }
      return shared.res.clone();
    }

    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_LIST", ipKey: ip, prefix48Key: p48 }))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }

    const startVersion = memCache ? memCache.version : 0;
    const buildPromise = (async () => {
      let res;
      if (unknownTag) {
        res = jsonResponse(
          { rooms: [], total: 0, limit, offset, has_more: false },
          200,
          { "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}` },
        );
      } else {
        const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
        const target = new URL("https://directory/rooms");
        target.search = canonUrl.search;
        res = await stub.fetch(new Request(target.toString(), { method: "GET" }));
      }
      if (res.status !== 200) {
        // Failed builds are NEVER cached.
        return { ok: false, res };
      }
      const body = await res.text();
      if (memCache && memCache.version === startVersion) {
        if (memCache.entries.size >= MAX_ROOMS_CACHE_ENTRIES) {
          const oldest = memCache.entries.keys().next().value;
          if (oldest !== undefined) memCache.entries.delete(oldest);
        }
        const buf = typeof Buffer !== "undefined" ? Buffer.from(body, "utf8") : null;
        const headers = buf
          ? {
              "content-type": "application/json; charset=utf-8",
              "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}`,
              "x-content-type-options": "nosniff",
              "content-length": String(buf.length),
            }
          : null;
        memCache.entries.set(cacheStr, {
          body,
          buf,
          headers,
          originHeaders: new Map(),
          expiresAt: Date.now() + DIRECTORY_CACHE_TTL_MS,
        });
      }
      if (cache) {
        const cacheRes = new Response(body, {
          status: 200,
          headers: {
            "content-type": "application/json; charset=utf-8",
            "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}`,
            "x-content-type-options": "nosniff",
          },
        });
        const putPromise = cache.put(cacheKey, cacheRes);
        if (ctx && typeof ctx.waitUntil === "function") ctx.waitUntil(putPromise);
        else await putPromise;
      }
      return { ok: true, body };
    })();

    if (memCache) memCache.inFlight.set(cacheStr, buildPromise);
    try {
      const built = await buildPromise;
      if (built.ok) {
        return new Response(built.body, {
          status: 200,
          headers: {
            "content-type": "application/json; charset=utf-8",
            "cache-control": `public, max-age=${DIRECTORY_CACHE_TTL_S}, s-maxage=${DIRECTORY_CACHE_TTL_S}`,
            "x-content-type-options": "nosniff",
          },
        });
      }
      return built.res;
    } finally {
      if (memCache && memCache.inFlight.get(cacheStr) === buildPromise) {
        memCache.inFlight.delete(cacheStr);
      }
    }
  }

  // POST /api/rooms/quick-join (dedicated ROOMS_JOIN rate limiter + 4 KB cap)
  if (url.pathname === "/api/rooms/quick-join") {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_JOIN", ipKey: ip, prefix48Key: p48 }))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
    const parsed = await readJsonBody(request);
    if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
    return await stub.fetch(new Request("https://directory/quick-join", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: parsed.raw || "{}",
    }));
  }

  if (url.pathname === "/api/rooms/heartbeat" || url.pathname === "/api/rooms/delist") {
    return jsonResponse({ error: "forbidden" }, 403);
  }

  return null;
}
