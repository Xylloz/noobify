// Public room Directory: SQLite-backed Durable Object (not KV).
// - GET /api/rooms?tag=&sort=momentum|listeners|fresh&limit=&offset= with 5 s Cache API edge TTL.
// - POST /api/rooms/quick-join: picks an active room with >= 2 listeners and < 80% cap,
//   excluding recently seen doors.
// - Alarm GC drops rooms with no heartbeat for 60 s or silent/paused for > 10 min.
// - Only a room itself may list/heartbeat/delist (authenticated via internal HMAC-SHA256
//   and never exposed as a public client route).

import { clean } from "./clean.js";
import { DOOR_ID } from "./public_room.js";

export const DIRECTORY_NAME = "global";
export const DIRECTORY_CACHE_TTL_S = 5;
export const HEARTBEAT_TIMEOUT_MS = 60_000;
export const SILENT_TIMEOUT_MS = 10 * 60_000;
export const QUICK_JOIN_MIN_LISTENERS = 2;
export const QUICK_JOIN_MAX_FILL_RATIO = 0.8;
export const MAX_PAGE_LIMIT = 50;
export const DEFAULT_PAGE_LIMIT = 20;

const TAG_RE = /^[a-z0-9-]{1,24}$/;
const SORTS = new Set(["momentum", "listeners", "fresh"]);
const ENCODER = new TextEncoder();

function jsonResponse(body, status = 200, headers = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", ...headers },
  });
}

async function hmacHex(secret, message) {
  const key = await crypto.subtle.importKey(
    "raw",
    ENCODER.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", key, ENCODER.encode(message));
  return [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function constantTimeEqual(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

export async function signRoomAuth(secret, door, rawBody, ts = Date.now()) {
  const mac = await hmacHex(secret, `${door}\0${ts}\0${rawBody}`);
  return `${ts}.${mac}`;
}

export async function verifyRoomAuth(secret, door, header, rawBody, now = Date.now()) {
  if (!secret || typeof header !== "string") return false;
  const dot = header.indexOf(".");
  if (dot <= 0) return false;
  const ts = Number(header.slice(0, dot));
  const mac = header.slice(dot + 1);
  if (!Number.isFinite(ts) || Math.abs(now - ts) > 30_000) return false;
  const expected = await hmacHex(secret, `${door}\0${ts}\0${rawBody}`);
  return constantTimeEqual(mac, expected);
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
  }

  async scheduleAlarm(now) {
    const rows = this.sql.exec(
      "SELECT MIN(last_heartbeat) AS min_hb, MIN(CASE WHEN playing = 0 THEN last_playing_at ELSE NULL END) AS min_silent FROM rooms",
    ).toArray();
    const row = rows[0];
    if (!row || (row.min_hb == null && row.min_silent == null)) {
      await this.state.storage.deleteAlarm();
      return;
    }
    const due = [];
    if (row.min_hb != null) due.push(Number(row.min_hb) + HEARTBEAT_TIMEOUT_MS + 1);
    if (row.min_silent != null) due.push(Number(row.min_silent) + SILENT_TIMEOUT_MS + 1);
    if (due.length > 0) {
      await this.state.storage.setAlarm(Math.max(now + 1, Math.min(...due)));
    }
  }

  async fetch(request) {
    this.ensureSchema();
    const url = new URL(request.url);
    const now = Date.now();

    // Internal room-only heartbeat / listing endpoint.
    if (url.pathname === "/internal/heartbeat" && request.method === "POST") {
      const rawBody = await request.text();
      let body;
      try {
        body = JSON.parse(rawBody);
      } catch {
        return jsonResponse({ error: "bad_json" }, 400);
      }
      const door = typeof body.door === "string" ? body.door : "";
      if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_door" }, 400);

      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      const secret = this.env.DIRECTORY_SECRET || "";
      if (!(await verifyRoomAuth(secret, door, authHeader, rawBody, now))) {
        return jsonResponse({ error: "forged_listing" }, 403);
      }

      const title = clean(body.title || "Public Room", 48) || "Public Room";
      const tag = typeof body.tag === "string" && TAG_RE.test(body.tag.toLowerCase()) ? body.tag.toLowerCase() : "anything";
      const tier = body.tier === "radio" || body.tier === "duet" ? body.tier : "room";
      const cap = Number.isInteger(body.cap) && body.cap >= 2 && body.cap <= 500 ? body.cap : 50;
      const listeners = Number.isInteger(body.listeners) && body.listeners >= 0 ? Math.min(body.listeners, cap) : 0;
      const playing = body.playing === true ? 1 : 0;
      const momentum = typeof body.momentum === "number" && Number.isFinite(body.momentum) && body.momentum >= 0 ? body.momentum : listeners;
      const trackName = clean(body.track_name || "", 120);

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

    // Internal room-only delist / remove endpoint.
    if (url.pathname === "/internal/delist" && request.method === "POST") {
      const rawBody = await request.text();
      let body;
      try {
        body = JSON.parse(rawBody);
      } catch {
        return jsonResponse({ error: "bad_json" }, 400);
      }
      const door = typeof body.door === "string" ? body.door : "";
      if (!DOOR_ID.test(door)) return jsonResponse({ error: "bad_door" }, 400);
      const authHeader = request.headers.get("X-Noobify-Room-Auth") || "";
      if (!(await verifyRoomAuth(this.env.DIRECTORY_SECRET || "", door, authHeader, rawBody, now))) {
        return jsonResponse({ error: "forged_delist" }, 403);
      }
      if (body.remove === true) {
        this.sql.exec("DELETE FROM rooms WHERE door = ?", door);
      } else {
        this.sql.exec("UPDATE rooms SET delisted = 1 WHERE door = ?", door);
      }
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true });
    }

    // Public list: GET /rooms?tag=&sort=momentum|listeners|fresh&limit=&offset=
    if (url.pathname === "/rooms" && request.method === "GET") {
      this.pruneStale(now);
      const rawTag = (url.searchParams.get("tag") || "").trim().toLowerCase();
      const tag = rawTag && TAG_RE.test(rawTag) ? rawTag : "";
      const rawSort = (url.searchParams.get("sort") || "momentum").trim().toLowerCase();
      const sort = SORTS.has(rawSort) ? rawSort : "momentum";
      const limit = Math.min(MAX_PAGE_LIMIT, Math.max(1, Number.parseInt(url.searchParams.get("limit") || String(DEFAULT_PAGE_LIMIT), 10) || DEFAULT_PAGE_LIMIT));
      const offset = Math.max(0, Number.parseInt(url.searchParams.get("offset") || "0", 10) || 0);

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

    // Quick-join: POST /quick-join
    if (url.pathname === "/quick-join" && request.method === "POST") {
      this.pruneStale(now);
      let body = {};
      try {
        body = await request.json();
      } catch {}
      const rawTag = typeof body.tag === "string" ? body.tag.trim().toLowerCase() : "";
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
  // GET /api/rooms (5 s Cache API edge TTL)
  if (url.pathname === "/api/rooms" || url.pathname === "/api/rooms/") {
    if (request.method !== "GET") {
      return new Response("GET only\n", { status: 405, headers: { allow: "GET" } });
    }
    if (!env.DIRECTORY) return jsonResponse({ error: "not_configured" }, 503);

    const cache = globalThis.caches?.default;
    const cacheKey = new Request(url.toString(), { method: "GET" });
    if (cache) {
      const hit = await cache.match(cacheKey);
      if (hit) return hit;
    }

    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const target = new URL("https://directory/rooms");
    target.search = url.search;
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
    if (!env.DIRECTORY) return jsonResponse({ error: "not_configured" }, 503);
    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const bodyText = await request.text();
    return await stub.fetch(new Request("https://directory/quick-join", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: bodyText,
    }));
  }

  // Explicitly block any external client attempting to forge a listing or heartbeat.
  if (url.pathname === "/api/rooms/heartbeat" || url.pathname === "/api/rooms/delist") {
    return jsonResponse({ error: "forbidden" }, 403);
  }

  return null;
}
