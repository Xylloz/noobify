// Public room Directory: SQLite-backed Durable Object (not KV).
// - GET /api/rooms?tag=&sort=momentum|listeners|fresh&limit=&offset= with 5 s Cache API
//   edge TTL and normalized cache key (unknown query params cannot bypass cache).
// - POST /api/rooms/quick-join: picks an active room with >= 2 listeners and < 80% cap,
//   excluding recently seen doors, with 4 KB body cap.
// - Alarm GC drops rooms with no heartbeat for 60 s or silent/paused for > 10 min,
//   and erases expired delist tombstones and expired matchmaker blocks.
// - Separate HMAC domain tags for heartbeat, delist, chat-status, and match-block.
// - Persists relay-wide owner chat kill switch and cross-vibe matchmaker blocks (7-day TTL).

import { clean } from "./clean.js";
import {
  MIN_SECRET_LEN,
  constantTimeEqual,
  signInternalAuth,
  verifyInternalAuth,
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
export const MATCH_BLOCK_TTL_MS = 7 * 24 * 3600_000;
export const MAX_BLOCKS_PER_USER = 50;
export const MAX_TOTAL_BLOCKS = 100_000;
export const QUICK_JOIN_MIN_LISTENERS = 2;
export const QUICK_JOIN_MAX_FILL_RATIO = 0.8;
export const MAX_PAGE_LIMIT = 50;
export const DEFAULT_PAGE_LIMIT = 20;

const DOOR_ID = /^[A-Za-z0-9_-]{8,64}$/;
const TAG_RE = /^[a-z0-9-]{1,24}$/;
const SORTS = new Set(["momentum", "listeners", "fresh"]);

// Legacy helper alias preserved for clarity; always uses explicit domain tag.
export async function signRoomAuth(secret, door, rawBody, ts = Date.now(), tag = "heartbeat") {
  return await signInternalAuth(secret, tag, door, rawBody, ts);
}

export async function verifyRoomAuth(secret, door, header, rawBody, now = Date.now(), tag = "heartbeat") {
  return await verifyInternalAuth(secret, tag, door, header, rawBody, now);
}

export function normalizeRoomsCacheUrl(url) {
  const rawTag = (url.searchParams.get("tag") || "").trim().toLowerCase();
  const tag = rawTag && TAG_RE.test(rawTag) ? rawTag : "";
  const rawSort = (url.searchParams.get("sort") || "momentum").trim().toLowerCase();
  const sort = SORTS.has(rawSort) ? rawSort : "momentum";
  const limit = Math.min(MAX_PAGE_LIMIT, Math.max(1, Number.parseInt(url.searchParams.get("limit") || String(DEFAULT_PAGE_LIMIT), 10) || DEFAULT_PAGE_LIMIT));
  const offset = Math.max(0, Number.parseInt(url.searchParams.get("offset") || "0", 10) || 0);
  const canon = new URL(`${url.origin}/api/rooms`);
  if (tag) canon.searchParams.set("tag", tag);
  canon.searchParams.set("sort", sort);
  canon.searchParams.set("limit", String(limit));
  canon.searchParams.set("offset", String(offset));
  return { url: canon, tag, sort, limit, offset };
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
      CREATE TABLE IF NOT EXISTS match_blocks (
        pair_key TEXT PRIMARY KEY,
        blocker_hash TEXT NOT NULL,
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
    this.sql.exec("DELETE FROM delist_tombstones WHERE expires_at <= ?", now);
    this.sql.exec("DELETE FROM match_blocks WHERE expires_at <= ?", now);
  }

  async scheduleAlarm(now) {
    const r1 = this.sql.exec(
      "SELECT MIN(last_heartbeat) AS min_hb, MIN(CASE WHEN playing = 0 THEN last_playing_at ELSE NULL END) AS min_silent FROM rooms",
    ).toArray()[0];
    const r2 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM delist_tombstones").toArray()[0];
    const r3 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_blocks").toArray()[0];

    const due = [];
    if (r1?.min_hb != null) due.push(Number(r1.min_hb) + HEARTBEAT_TIMEOUT_MS + 1);
    if (r1?.min_silent != null) due.push(Number(r1.min_silent) + SILENT_TIMEOUT_MS + 1);
    if (r2?.min_exp != null) due.push(Number(r2.min_exp) + 1);
    if (r3?.min_exp != null) due.push(Number(r3.min_exp) + 1);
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

  getOrCreateBlockSalt(now) {
    const existing = this.getSetting("match_block_salt");
    if (existing) return existing.value;
    const salt = randomToken(32);
    this.setSetting("match_block_salt", salt, now);
    return salt;
  }

  async fetch(request) {
    this.ensureSchema();
    const url = new URL(request.url);
    const now = Date.now();
    const secret = this.env.DIRECTORY_SECRET || "";

    // Internal relay-wide chat kill switch status (read by PublicRoom).
    if (url.pathname === "/internal/chat-status" && request.method === "GET") {
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "chat-status", "global", authHeader, "", now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const row = this.getSetting("chat_killed");
      const killed = row ? row.value === "1" : false;
      return jsonResponse({ chat_killed: killed, updated_at: row ? row.updatedAt : 0 });
    }

    // Internal relay-wide chat kill switch toggle (called by owner-authenticated Worker route).
    if (url.pathname === "/internal/chat-kill" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "admin-chat-kill", "global", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      const disabled = parsed.body.disabled !== false;
      this.setSetting("chat_killed", disabled ? "1" : "0", now);
      return jsonResponse({ ok: true, chat_killed: disabled, updated_at: now });
    }

    // Internal matchmaker cross-vibe block salt retrieval (never exposed publicly).
    if (url.pathname === "/internal/match-salt" && request.method === "GET") {
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "salt", authHeader, "", now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      return jsonResponse({ salt: this.getOrCreateBlockSalt(now) });
    }

    // Internal matchmaker cross-vibe block write (7-day TTL, capped per-user and globally).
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
      if (!pairKey || pairKey.length > 140 || !blockerHash || blockerHash.length > 64) {
        return jsonResponse({ error: "invalid_block" }, 400);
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
        `INSERT INTO match_blocks (pair_key, blocker_hash, expires_at) VALUES (?, ?, ?)
         ON CONFLICT(pair_key) DO UPDATE SET expires_at = excluded.expires_at`,
        pairKey,
        blockerHash,
        exp,
      );
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, expires_at: exp });
    }

    // Internal matchmaker cross-vibe block check.
    if (url.pathname === "/internal/match-block-check" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyInternalAuth(secret, "match-block", "check", authHeader, parsed.raw, now))) {
        return jsonResponse({ error: "forbidden" }, 403);
      }
      // SELECT already enforces `expires_at > now`; alarm() prunes expired rows.
      const keys = Array.isArray(parsed.body.pair_keys)
        ? parsed.body.pair_keys.filter((k) => typeof k === "string" && k.length > 0 && k.length <= 140).slice(0, 50)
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
      // Respect delist tombstones so a delisted room cannot return after silent prune.
      const tomb = this.sql.exec("SELECT 1 AS hit FROM delist_tombstones WHERE door = ? AND expires_at > ?", door, now).toArray()[0];
      if (tomb) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
        return jsonResponse({ ok: true, door, delisted: true });
      }

      const title = clean(safeString(body.title, "Public Room"), 48) || "Public Room";
      const rawTag = safeString(body.tag).toLowerCase();
      const tag = TAG_RE.test(rawTag) ? rawTag : "anything";
      const tier = body.tier === "radio" || body.tier === "duet" ? body.tier : "room";
      const cap = Number.isInteger(body.cap) && body.cap >= 2 && body.cap <= 500 ? body.cap : 50;
      const listeners = Number.isInteger(body.listeners) && body.listeners >= 0 ? Math.min(body.listeners, cap) : 0;
      const playing = body.playing === true ? 1 : 0;
      const momentum = typeof body.momentum === "number" && Number.isFinite(body.momentum) && body.momentum >= 0 ? body.momentum : listeners;
      const trackName = clean(safeString(body.track_name), 120);

      const existing = this.sql.exec("SELECT created_at, last_playing_at, delisted FROM rooms WHERE door = ?", door).toArray()[0];
      const createdAt = existing ? Number(existing.created_at) : now;
      const lastPlayingAt = playing ? now : (existing ? Number(existing.last_playing_at) : now);
      if (existing && !playing && now - lastPlayingAt > SILENT_TIMEOUT_MS) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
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
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, door, delisted: delisted === 1 });
    }

    // Internal room-only delist / remove endpoint (separate domain tag: "delist").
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
      const { tag, sort, limit, offset } = normalizeRoomsCacheUrl(url);

      const orderSql =
        sort === "listeners"
          ? "ORDER BY listeners DESC, momentum DESC, created_at DESC"
          : sort === "fresh"
            ? "ORDER BY created_at DESC, listeners DESC"
            : "ORDER BY momentum DESC, listeners DESC, created_at DESC";

      const whereSql = tag ? "WHERE delisted = 0 AND tag = ?" : "WHERE delisted = 0";
      const countArgs = tag ? [tag] : [];
      const totalRow = this.sql.exec(`SELECT COUNT(*) AS cnt FROM rooms ${whereSql}`, ...countArgs).toArray()[0];
      const total = Number(totalRow?.cnt || 0);

      const queryArgs = tag ? [tag, limit, offset] : [limit, offset];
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
      const tag = rawTag && TAG_RE.test(rawTag) ? rawTag : "";
      const exclude = Array.isArray(body.exclude)
        ? new Set(body.exclude.filter((d) => typeof d === "string" && DOOR_ID.test(d)).slice(0, 50))
        : new Set();

      const whereSql = tag
        ? "WHERE delisted = 0 AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80) AND tag = ?"
        : "WHERE delisted = 0 AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80)";
      const args = tag ? [QUICK_JOIN_MIN_LISTENERS, tag] : [QUICK_JOIN_MIN_LISTENERS];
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

export async function routeDirectory(request, env, ctx, url) {
  // Owner-authenticated relay-wide chat kill switch: POST /api/admin/chat-kill
  if (url.pathname === "/api/admin/chat-kill") {
    if (request.method !== "POST" && request.method !== "GET") {
      return new Response("GET or POST only\n", { status: 405, headers: { allow: "GET, POST" } });
    }
    const ownerSecret = env?.OWNER_SECRET || "";
    if (typeof ownerSecret !== "string" || ownerSecret.length < MIN_SECRET_LEN) {
      return jsonResponse({ error: "admin_not_configured" }, 503);
    }
    const auth = request.headers.get("Authorization") || "";
    const prefix = "Bearer ";
    if (!auth.startsWith(prefix) || !constantTimeEqual(auth.slice(prefix.length), ownerSecret)) {
      return jsonResponse({ error: "forbidden" }, 403);
    }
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
    const raw = JSON.stringify({ disabled: parsed.body.disabled !== false });
    const sig = await signInternalAuth(env.DIRECTORY_SECRET, "admin-chat-kill", "global", raw);
    return await stub.fetch(new Request("https://directory/internal/chat-kill", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
  }

  // GET /api/rooms (5 s Cache API edge TTL with normalized cache key)
  if (url.pathname === "/api/rooms" || url.pathname === "/api/rooms/") {
    if (request.method !== "GET") {
      return new Response("GET only\n", { status: 405, headers: { allow: "GET" } });
    }
    const { url: canonUrl } = normalizeRoomsCacheUrl(url);
    const cache = globalThis.caches?.default;
    const cacheKey = new Request(canonUrl.toString(), { method: "GET" });
    if (cache) {
      const hit = await cache.match(cacheKey);
      if (hit) return hit;
    }

    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const target = new URL("https://directory/rooms");
    target.search = canonUrl.search;
    const res = await stub.fetch(new Request(target.toString(), { method: "GET" }));
    if (cache && res.status === 200) {
      const putPromise = cache.put(cacheKey, res.clone());
      if (ctx && typeof ctx.waitUntil === "function") ctx.waitUntil(putPromise);
      else await putPromise;
    }
    return res;
  }

  // POST /api/rooms/quick-join
  if (url.pathname === "/api/rooms/quick-join") {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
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

  // Explicitly block any external client attempting to forge a listing or heartbeat.
  if (url.pathname === "/api/rooms/heartbeat" || url.pathname === "/api/rooms/delist") {
    return jsonResponse({ error: "forbidden" }, 403);
  }

  return null;
}
