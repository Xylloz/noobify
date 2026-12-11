// Public room Directory: SQLite-backed Durable Object (not KV).
// - GET /api/rooms?tag=&sort=momentum|listeners|fresh&limit=&offset= with 5 s Cache API
//   edge TTL, known-tag allowlist, and clamped offset (0..200) so query params cannot bust cache.
// - POST /api/rooms/quick-join: picks an active room with >= 2 listeners and < 80% cap,
//   excluding recently seen doors, with 4 KB body cap and per-IP rate limiting.
// - Alarm GC drops rooms with no heartbeat for 60 s or silent/paused for > 10 min,
//   erases expired delist tombstones, expired review hides, expired 24h match blocks,
//   and expired rotated block salts.
// - Separate HMAC domain tags for heartbeat, delist, hide-review, chat-status,
//   admin-chat-kill, admin-review, and match-block.
// - Persists relay-wide owner chat kill switch (fail-closed if row missing) and fans out
//   kill notices to active open rooms.

import { clean } from "./clean.js";
import {
  MIN_SECRET_LEN,
  constantTimeEqual,
  signInternalAuth,
  verifyInternalAuth,
  clientIpFromRequest,
  readJsonBody,
  jsonResponse,
  randomToken,
  safeString,
} from "./auth_utils.js";

export const DIRECTORY_NAME = "global";
export const DIRECTORY_CACHE_TTL_S = 5;
export const HEARTBEAT_TIMEOUT_MS = 60_000;
export const SILENT_TIMEOUT_MS = 10 * 60_000;
export const DELIST_TOMBSTONE_MS = 24 * 3600_000;
export const REVIEW_HIDE_TTL_MS = 60 * 60_000; // 1 hour cool-off pending owner review
// Single named constant for cross-vibe matchmaker block lifetime (24 hours while owner decides).
export const MATCH_BLOCK_TTL_MS = 24 * 3600_000;
export const MATCH_SALT_ROTATE_MS = 24 * 3600_000;
export const MAX_BLOCKS_PER_USER = 50;
export const MAX_TOTAL_BLOCKS = 100_000;
export const QUICK_JOIN_MIN_LISTENERS = 2;
export const QUICK_JOIN_MAX_FILL_RATIO = 0.8;
export const MAX_PAGE_LIMIT = 50;
export const DEFAULT_PAGE_LIMIT = 20;
export const MAX_PAGE_OFFSET = 200;

export const KNOWN_TAGS = new Set(["anything", "chill", "hiphop", "house", "citypop", "phonk", "rock"]);

const DOOR_ID = /^[A-Za-z0-9_-]{8,64}$/;
const SORTS = new Set(["momentum", "listeners", "fresh"]);

export async function signRoomAuth(secret, door, rawBody, ts = Date.now(), tag = "heartbeat") {
  return await signInternalAuth(secret, tag, door, rawBody, ts);
}

export async function verifyRoomAuth(secret, door, header, rawBody, now = Date.now(), tag = "heartbeat") {
  return await verifyInternalAuth(secret, tag, door, header, rawBody, now);
}

export function normalizeRoomsCacheUrl(url) {
  const rawTag = (url.searchParams.get("tag") || "").trim().toLowerCase();
  const unknownTag = rawTag.length > 0 && !KNOWN_TAGS.has(rawTag);
  const tag = unknownTag ? "_other" : rawTag;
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
        delisted INTEGER NOT NULL DEFAULT 0,
        review_pending INTEGER NOT NULL DEFAULT 0,
        review_expires_at INTEGER NOT NULL DEFAULT 0
      )
    `);
    this.sql.exec("CREATE INDEX IF NOT EXISTS idx_rooms_tag ON rooms(tag)");
    this.sql.exec("CREATE INDEX IF NOT EXISTS idx_rooms_hb ON rooms(last_heartbeat)");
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
        expires_at INTEGER NOT NULL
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
    this._initialized = true;
  }

  pruneStale(now) {
    const hbCutoff = now - HEARTBEAT_TIMEOUT_MS;
    const silentCutoff = now - SILENT_TIMEOUT_MS;
    this.sql.exec(
      "DELETE FROM rooms WHERE last_heartbeat < ? OR (playing = 0 AND last_playing_at < ?)",
      hbCutoff,
      silentCutoff,
    );
    // Clear expired review hides automatically after cool-off.
    this.sql.exec(
      "UPDATE rooms SET review_pending = 0, review_expires_at = 0 WHERE review_pending = 1 AND review_expires_at <= ?",
      now,
    );
    this.sql.exec("DELETE FROM delist_tombstones WHERE expires_at <= ?", now);
    this.sql.exec("DELETE FROM match_blocks WHERE expires_at <= ?", now);
    // Erase expired rotated salts that are no longer referenced by any live block row!
    this.sql.exec(
      "DELETE FROM match_block_salts WHERE expires_at <= ? AND salt_id NOT IN (SELECT DISTINCT salt_id FROM match_blocks)",
      now,
    );
  }

  async scheduleAlarm(now) {
    const r1 = this.sql.exec(
      "SELECT MIN(last_heartbeat) AS min_hb, MIN(CASE WHEN playing = 0 THEN last_playing_at ELSE NULL END) AS min_silent, MIN(CASE WHEN review_pending = 1 THEN review_expires_at ELSE NULL END) AS min_rev FROM rooms",
    ).toArray()[0];
    const r2 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM delist_tombstones").toArray()[0];
    const r3 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_blocks").toArray()[0];
    const r4 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_block_salts").toArray()[0];

    const due = [];
    if (r1?.min_hb != null) due.push(Number(r1.min_hb) + HEARTBEAT_TIMEOUT_MS + 1);
    if (r1?.min_silent != null) due.push(Number(r1.min_silent) + SILENT_TIMEOUT_MS + 1);
    if (r1?.min_rev != null) due.push(Number(r1.min_rev) + 1);
    if (r2?.min_exp != null) due.push(Number(r2.min_exp) + 1);
    if (r3?.min_exp != null) due.push(Number(r3.min_exp) + 1);
    if (r4?.min_exp != null) due.push(Number(r4.min_exp) + 1);
    if (due.length > 0) {
      await this.state.storage.setAlarm(Math.max(now + 1, Math.min(...due)));
    } else {
      await this.state.storage.deleteAlarm();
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
  }

  // Returns the active rotating block salt (rotates every MATCH_SALT_ROTATE_MS).
  getOrRotateBlockSalt(now) {
    const active = this.sql.exec(
      "SELECT salt_id, salt, created_at, expires_at FROM match_block_salts WHERE expires_at > ? ORDER BY salt_id DESC LIMIT 1",
      now,
    ).toArray()[0];
    if (active) {
      return { salt_id: Number(active.salt_id), salt: active.salt, expires_at: Number(active.expires_at) };
    }
    const salt = randomToken(32);
    const exp = now + MATCH_SALT_ROTATE_MS;
    this.sql.exec(
      "INSERT INTO match_block_salts (salt, created_at, expires_at) VALUES (?, ?, ?)",
      salt,
      now,
      exp,
    );
    const inserted = this.sql.exec(
      "SELECT salt_id, salt, expires_at FROM match_block_salts ORDER BY salt_id DESC LIMIT 1",
    ).toArray()[0];
    return { salt_id: Number(inserted.salt_id), salt: inserted.salt, expires_at: Number(inserted.expires_at) };
  }

  async fetch(request) {
    this.ensureSchema();
    const url = new URL(request.url);
    const now = Date.now();
    const secret = this.env.DIRECTORY_SECRET || "";

    // Internal relay-wide chat kill switch status (read before every chat message;
    // returns missing=true if row does not exist so PublicRoom fails closed!).
    if (url.pathname === "/internal/chat-status" && request.method === "GET") {
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "chat-status", "global", authHeader, "", now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const row = this.getSetting("chat_killed");
      if (!row) {
        return jsonResponse({ chat_killed: true, missing: true, updated_at: 0 });
      }
      return jsonResponse({ chat_killed: row.value !== "0", missing: false, updated_at: row.updatedAt });
    }

    // Internal relay-wide chat kill switch toggle + returns active doors for fan-out.
    if (url.pathname === "/internal/chat-kill" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "admin-chat-kill", "global", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const disabled = parsed.body.disabled !== false;
      this.setSetting("chat_killed", disabled ? "1" : "0", now);
      const activeDoors = this.sql.exec("SELECT door FROM rooms").toArray().map((r) => r.door);
      return jsonResponse({ ok: true, chat_killed: disabled, updated_at: now, active_doors: activeDoors });
    }

    // Internal owner review decision (approve or delist a hidden room).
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
      if (action === "approve") {
        this.sql.exec("UPDATE rooms SET review_pending = 0, review_expires_at = 0, delisted = 0 WHERE door = ?", door);
        this.sql.exec("DELETE FROM delist_tombstones WHERE door = ?", door);
      } else {
        this.sql.exec("UPDATE rooms SET delisted = 1, review_pending = 0 WHERE door = ?", door);
        this.sql.exec(
          `INSERT INTO delist_tombstones (door, delisted_at, expires_at) VALUES (?, ?, ?)
           ON CONFLICT(door) DO UPDATE SET delisted_at = excluded.delisted_at, expires_at = excluded.expires_at`,
          door,
          now,
          now + DELIST_TOMBSTONE_MS,
        );
      }
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, door, action });
    }

    // Internal matchmaker cross-vibe rotating block salt retrieval.
    if (url.pathname === "/internal/match-salt" && request.method === "GET") {
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "salt", authHeader, "", now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      this.pruneStale(now);
      const active = this.getOrRotateBlockSalt(now);
      await this.scheduleAlarm(now);
      return jsonResponse(active);
    }

    // Internal matchmaker cross-vibe block write (24h TTL, INSERT OR IGNORE so re-block never extends expiry).
    if (url.pathname === "/internal/match-block" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "add", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      this.pruneStale(now);
      const pairKey = safeString(parsed.body.pair_key);
      const blockerHash = safeString(parsed.body.blocker_hash);
      const saltId = Number.isInteger(parsed.body.salt_id) ? parsed.body.salt_id : this.getOrRotateBlockSalt(now).salt_id;
      if (!pairKey || pairKey.length > 140 || !blockerHash || blockerHash.length > 64) {
        return jsonResponse({ error: "invalid_block" }, 400);
      }
      const existing = this.sql.exec("SELECT expires_at FROM match_blocks WHERE pair_key = ? AND expires_at > ?", pairKey, now).toArray()[0];
      if (existing) {
        // Re-blocking MUST NOT extend another person's data lifetime!
        return jsonResponse({ ok: true, expires_at: Number(existing.expires_at), extended: false });
      }
      const userCnt = Number(this.sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE blocker_hash = ?", blockerHash).toArray()[0]?.c || 0);
      if (userCnt >= MAX_BLOCKS_PER_USER) {
        return jsonResponse({ error: "block_cap_reached" }, 429);
      }
      const totalCnt = Number(this.sql.exec("SELECT COUNT(*) AS c FROM match_blocks").toArray()[0]?.c || 0);
      if (totalCnt >= MAX_TOTAL_BLOCKS) {
        return jsonResponse({ error: "global_block_cap_reached" }, 503);
      }
      const exp = now + MATCH_BLOCK_TTL_MS;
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
      const tomb = this.sql.exec("SELECT 1 AS hit FROM delist_tombstones WHERE door = ? AND expires_at > ?", door, now).toArray()[0];
      if (tomb) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
        return jsonResponse({ ok: true, door, delisted: true });
      }

      const title = clean(safeString(body.title, "Public Room"), 48) || "Public Room";
      const rawTag = safeString(body.tag).toLowerCase();
      const tag = KNOWN_TAGS.has(rawTag) ? rawTag : "anything";
      const tier = body.tier === "radio" || body.tier === "duet" ? body.tier : "room";
      const cap = Number.isInteger(body.cap) && body.cap >= 2 && body.cap <= 500 ? body.cap : 50;
      const listeners = Number.isInteger(body.listeners) && body.listeners >= 0 ? Math.min(body.listeners, cap) : 0;
      const playing = body.playing === true ? 1 : 0;
      const momentum = typeof body.momentum === "number" && Number.isFinite(body.momentum) && body.momentum >= 0 ? body.momentum : listeners;
      const trackName = clean(safeString(body.track_name), 120);

      const existing = this.sql.exec(
        "SELECT created_at, last_playing_at, delisted, review_pending, review_expires_at FROM rooms WHERE door = ?",
        door,
      ).toArray()[0];
      const createdAt = existing ? Number(existing.created_at) : now;
      const lastPlayingAt = playing ? now : (existing ? Number(existing.last_playing_at) : now);
      if (existing && !playing && now - lastPlayingAt > SILENT_TIMEOUT_MS) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
        await this.scheduleAlarm(now);
        return jsonResponse({ ok: true, door, dropped: "silent_timeout" });
      }
      const delisted = existing ? Number(existing.delisted) : 0;
      const reviewPending = existing ? Number(existing.review_pending) : 0;
      const reviewExp = existing ? Number(existing.review_expires_at) : 0;

      this.sql.exec(
        `INSERT INTO rooms (door, title, tag, tier, listeners, cap, playing, momentum, track_name, created_at, last_heartbeat, last_playing_at, delisted, review_pending, review_expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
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
        door, title, tag, tier, listeners, cap, playing, momentum, trackName, createdAt, now, lastPlayingAt, delisted, reviewPending, reviewExp,
      );
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, door, delisted: delisted === 1, review_pending: reviewPending === 1 });
    }

    // Internal room-only hide-for-review endpoint (domain tag: "hide-review").
    if (url.pathname === "/internal/hide-review" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const door = safeString(parsed.body.door);
      if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_door" }, 400);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "hide-review", door, authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forged_hide" }, 403);
      }
      this.sql.exec(
        "UPDATE rooms SET review_pending = 1, review_expires_at = ? WHERE door = ?",
        now + REVIEW_HIDE_TTL_MS,
        door,
      );
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, review_pending: true, expires_at: now + REVIEW_HIDE_TTL_MS });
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
      } else {
        this.sql.exec("UPDATE rooms SET delisted = 1 WHERE door = ?", door);
        this.sql.exec(
          `INSERT INTO delist_tombstones (door, delisted_at, expires_at) VALUES (?, ?, ?)
           ON CONFLICT(door) DO UPDATE SET delisted_at = excluded.delisted_at, expires_at = excluded.expires_at`,
          door,
          now,
          now + DELIST_TOMBSTONE_MS,
        );
      }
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

      const baseWhere = "WHERE delisted = 0 AND (review_pending = 0 OR review_expires_at <= ?)";
      const whereSql = tag ? `${baseWhere} AND tag = ?` : baseWhere;
      const countArgs = tag ? [now, tag] : [now];
      const totalRow = this.sql.exec(`SELECT COUNT(*) AS cnt FROM rooms ${whereSql}`, ...countArgs).toArray()[0];
      const total = Number(totalRow?.cnt || 0);

      const queryArgs = tag ? [now, tag, limit, offset] : [now, limit, offset];
      const rows = this.sql.exec(
        `SELECT door, title, tag, tier, listeners, cap, playing, momentum, track_name, created_at
         FROM rooms ${whereSql} ${orderSql} LIMIT ? OFFSET ?`,
        ...queryArgs,
      ).toArray();

      const rooms = rows.map((r) => ({
        door: r.door,
        title: r.title,
        tag: r.tag,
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

    // Quick-join: POST /quick-join (4 KB body cap)
    if (url.pathname === "/quick-join" && request.method === "POST") {
      this.pruneStale(now);
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const body = parsed.body;
      const rawTag = safeString(body.tag).trim().toLowerCase();
      const tag = KNOWN_TAGS.has(rawTag) ? rawTag : "";
      const exclude = Array.isArray(body.exclude)
        ? new Set(body.exclude.filter((d) => typeof d === "string" && DOOR_ID.test(d)).slice(0, 50))
        : new Set();

      const baseWhere = "WHERE delisted = 0 AND (review_pending = 0 OR review_expires_at <= ?) AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80)";
      const whereSql = tag ? `${baseWhere} AND tag = ?` : baseWhere;
      const args = tag ? [now, QUICK_JOIN_MIN_LISTENERS, tag] : [now, QUICK_JOIN_MIN_LISTENERS];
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
          tag: pick.tag,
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
    this.pruneStale(now);
    await this.scheduleAlarm(now);
  }
}

async function checkPublicRateLimit(env, bindingName, ip) {
  const lim = env?.[bindingName];
  if (!lim || typeof lim.limit !== "function") return true;
  try {
    return (await lim.limit({ key: ip })).success;
  } catch {
    return true;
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

export async function routeDirectory(request, env, ctx, url) {
  // Owner-authenticated relay-wide chat kill switch: POST /api/admin/chat-kill
  // Persists in Directory SQLite AND fans out immediately to all active rooms!
  if (url.pathname === "/api/admin/chat-kill") {
    if (request.method !== "POST" && request.method !== "GET") {
      return new Response("GET or POST only\n", { status: 405, headers: { allow: "GET, POST" } });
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
    // Fan out kill/un-kill notice immediately to all active rooms!
    const activeDoors = Array.isArray(data.active_doors) ? data.active_doors : [];
    const fanOut = Promise.all(activeDoors.map(async (door) => {
      try {
        const roomStub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(door));
        const rSig = await signInternalAuth(env.DIRECTORY_SECRET, "chat-kill", door, raw);
        await roomStub.fetch(new Request("https://public-room/internal/chat-kill", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Door": door, "X-Noobify-Room-Auth": rSig },
          body: raw,
        }));
      } catch {}
    }));
    await fanOut;
    return jsonResponse({ ok: true, chat_killed: data.chat_killed, updated_at: data.updated_at, notified_rooms: activeDoors.length });
  }

  // Owner-authenticated room review route: POST /api/admin/room-review
  if (url.pathname === "/api/admin/room-review") {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    const authCheck = checkOwnerBearer(request, env);
    if (!authCheck.ok) return jsonResponse({ error: authCheck.error }, authCheck.status);
    const parsed = await readJsonBody(request);
    if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
    const raw = JSON.stringify({ door: parsed.body.door, action: parsed.body.action });
    const sig = await signInternalAuth(env.DIRECTORY_SECRET, "admin-review", "global", raw);
    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
    return await stub.fetch(new Request("https://directory/internal/room-review", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
  }

  // GET /api/rooms (5 s Cache API edge TTL, known tags + clamped offset, per-IP rate limit)
  if (url.pathname === "/api/rooms" || url.pathname === "/api/rooms/") {
    if (request.method !== "GET") {
      return new Response("GET only\n", { status: 405, headers: { allow: "GET" } });
    }
    const ip = clientIpFromRequest(request);
    if (!(await checkPublicRateLimit(env, "KNOCKS", ip))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
    const { url: canonUrl, unknownTag, limit, offset } = normalizeRoomsCacheUrl(url);
    const cache = globalThis.caches?.default;
    const cacheKey = new Request(canonUrl.toString(), { method: "GET" });
    if (cache) {
      const hit = await cache.match(cacheKey);
      if (hit) return hit;
    }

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
    if (cache && res.status === 200) {
      const putPromise = cache.put(cacheKey, res.clone());
      if (ctx && typeof ctx.waitUntil === "function") ctx.waitUntil(putPromise);
      else await putPromise;
    }
    return res;
  }

  // POST /api/rooms/quick-join (per-IP rate limit + 4 KB body cap)
  if (url.pathname === "/api/rooms/quick-join") {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    const ip = clientIpFromRequest(request);
    if (!(await checkPublicRateLimit(env, "KNOCKS", ip))) {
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
