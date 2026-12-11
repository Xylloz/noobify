// Directory SQLite Durable Object tests (in-process node:sqlite, no network):
// - Flag-off 404 parity.
// - Anti-forgery: clients cannot list/heartbeat/delist; invalid/stale HMAC rejected.
// - GET /api/rooms filtering by tag, sorting (momentum|listeners|fresh), pagination,
//   and 5 s Cache API edge TTL.
// - POST /api/rooms/quick-join (>= 2 listeners, < 80% cap, playing, anti-repeat exclude).
// - Alarm GC: drops rooms silent/paused > 10 min or no heartbeat > 60 s.
//   node relay/test-directory.mjs

import { DatabaseSync } from "node:sqlite";
import worker from "./src/index.js";
import {
  Directory,
  DIRECTORY_NAME,
  HEARTBEAT_TIMEOUT_MS,
  SILENT_TIMEOUT_MS,
  signRoomAuth,
} from "./src/directory.js";

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    console.error("FAIL", what);
  }
};

let fakeNow = 1_700_000_000_000;
Date.now = () => fakeNow;

// Cloudflare DO storage.sql shim backed by real SQLite (node:sqlite).
function makeSqlStorage() {
  const db = new DatabaseSync(":memory:");
  let alarm = null;
  const sql = {
    exec(query, ...bindings) {
      const stmt = db.prepare(query);
      const upper = query.trim().toUpperCase();
      if (upper.startsWith("SELECT")) {
        const rows = stmt.all(...bindings);
        return { toArray: () => rows, one: () => rows[0] };
      }
      stmt.run(...bindings);
      return { toArray: () => [], one: () => undefined };
    },
  };
  return {
    state: {
      storage: {
        sql,
        getAlarm: async () => alarm,
        setAlarm: async (t) => void (alarm = t),
        deleteAlarm: async () => void (alarm = null),
      },
    },
    getAlarm: () => alarm,
    clearAlarm: () => { alarm = null; },
    db,
  };
}

// Fake Cache API (caches.default) honoring max-age=5 against fakeNow.
function makeFakeCache() {
  const entries = new Map();
  let hits = 0;
  let puts = 0;
  return {
    match: async (req) => {
      const key = typeof req === "string" ? req : req.url;
      const e = entries.get(key);
      if (!e || fakeNow >= e.exp) {
        entries.delete(key);
        return undefined;
      }
      hits++;
      return e.res.clone();
    },
    put: async (req, res) => {
      const key = typeof req === "string" ? req : req.url;
      puts++;
      entries.set(key, { res: res.clone(), exp: fakeNow + 5000 });
    },
    stats: () => ({ hits, puts }),
  };
}

const SECRET = "test-internal-directory-secret-key-0123456789";

function makeEnv(overrides = {}) {
  const store = makeSqlStorage();
  const env = {
    PUBLIC_ROOMS_ENABLED: "1",
    DIRECTORY_SECRET: SECRET,
    ...overrides,
  };
  let doFetches = 0;
  const dir = new Directory(store.state, env);
  const stub = {
    fetch: async (req) => {
      doFetches++;
      return await dir.fetch(req);
    },
  };
  env.DIRECTORY = {
    idFromName: (name) => name,
    get: () => stub,
  };
  return {
    env,
    dir,
    store,
    getDoFetches: () => doFetches,
    advance: async (ms) => {
      fakeNow += ms;
      for (let i = 0; i < 10 && store.getAlarm() !== null && store.getAlarm() <= fakeNow; i++) {
        store.clearAlarm();
        await dir.alarm();
      }
    },
  };
}

async function heartbeat(dir, payload, secret = SECRET, ts = fakeNow) {
  const raw = JSON.stringify(payload);
  const auth = await signRoomAuth(secret, payload.door, raw, ts);
  return await dir.fetch(new Request("https://directory/internal/heartbeat", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Room-Auth": auth },
    body: raw,
  }));
}

// 1. Flag off: exact 404 parity.
{
  const { env } = makeEnv({ PUBLIC_ROOMS_ENABLED: "0" });
  const r1 = await worker.fetch(new Request("https://relay.example/api/rooms"), env);
  check(r1.status === 404 && (await r1.text()) === "noobify listen-along relay\n", "flag off: GET /api/rooms returns exact 404");
  const r2 = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", { method: "POST" }), env);
  check(r2.status === 404 && (await r2.text()) === "noobify listen-along relay\n", "flag off: POST /api/rooms/quick-join returns exact 404");
}

// 2. Forged listings rejected.
{
  const { env, dir } = makeEnv();
  const ext = await worker.fetch(new Request("https://relay.example/api/rooms/heartbeat", {
    method: "POST",
    body: JSON.stringify({ door: "fake_room_0001", listeners: 999 }),
  }), env);
  check(ext.status === 403, "external client POST /api/rooms/heartbeat is forbidden (403)");

  const badSig = await heartbeat(dir, { door: "fake_room_0001", listeners: 50 }, "wrong-secret");
  check(badSig.status === 403, "DO heartbeat with invalid HMAC is rejected (403)");

  const staleSig = await heartbeat(dir, { door: "fake_room_0001", listeners: 50 }, SECRET, fakeNow - 60_000);
  check(staleSig.status === 403, "DO heartbeat with stale timestamp is rejected (403)");

  const noSig = await dir.fetch(new Request("https://directory/internal/delist", {
    method: "POST",
    body: JSON.stringify({ door: "fake_room_0001" }),
  }));
  check(noSig.status === 403, "DO delist without HMAC is rejected (403)");
}

// 3. Listing, tag filter, sorting (momentum|listeners|fresh), pagination, and 5 s Cache API TTL.
{
  const fakeCache = makeFakeCache();
  globalThis.caches = { default: fakeCache };
  const { env, dir, getDoFetches } = makeEnv();

  await heartbeat(dir, { door: "room_chill_001", title: "Chill One", tag: "chill", listeners: 10, cap: 50, playing: true, momentum: 40, track_name: "Rain" });
  fakeNow += 1000;
  await heartbeat(dir, { door: "room_chill_002", title: "Chill Two", tag: "chill", listeners: 25, cap: 50, playing: true, momentum: 20, track_name: "Mist" });
  fakeNow += 1000;
  await heartbeat(dir, { door: "room_house_003", title: "House Club", tag: "house", listeners: 5, cap: 50, playing: true, momentum: 90, track_name: "Bass" });

  // Sort by momentum (default).
  const byMom = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum"), env)).json();
  check(byMom.rooms.map((r) => r.door).join(",") === "room_house_003,room_chill_001,room_chill_002", "GET /api/rooms sorts by momentum");

  // 5 s Cache API hit: repeat same URL does NOT hit DO again.
  const fetchesBefore = getDoFetches();
  const cachedRes = await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum"), env);
  check(cachedRes.headers.get("cache-control")?.includes("max-age=5"), "GET /api/rooms sets 5 s Cache-Control");
  check(getDoFetches() === fetchesBefore && fakeCache.stats().hits === 1, "second GET /api/rooms within 5 s served from Cache API without DO read");

  // After 5 s TTL expires, DO is queried again.
  fakeNow += 5001;
  await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum"), env);
  check(getDoFetches() === fetchesBefore + 1, "after 5 s Cache API TTL expires, GET /api/rooms refreshes from DO");

  // Sort by listeners.
  const byLis = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=listeners"), env)).json();
  check(byLis.rooms.map((r) => r.door).join(",") === "room_chill_002,room_chill_001,room_house_003", "GET /api/rooms sorts by listeners");

  // Sort by fresh (newest created_at first).
  const byFresh = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=fresh"), env)).json();
  check(byFresh.rooms.map((r) => r.door).join(",") === "room_house_003,room_chill_002,room_chill_001", "GET /api/rooms sorts by fresh");

  // Filter by tag + pagination.
  const page1 = await (await worker.fetch(new Request("https://relay.example/api/rooms?tag=chill&sort=listeners&limit=1&offset=0"), env)).json();
  const page2 = await (await worker.fetch(new Request("https://relay.example/api/rooms?tag=chill&sort=listeners&limit=1&offset=1"), env)).json();
  check(page1.total === 2 && page1.has_more === true && page1.rooms[0].door === "room_chill_002", "tag filter + page 1 works");
  check(page2.total === 2 && page2.has_more === false && page2.rooms[0].door === "room_chill_001", "tag filter + page 2 works");

  delete globalThis.caches;
}

// 4. Quick-join: >= 2 listeners, < 80% cap, playing, anti-repeat exclude.
{
  const { env, dir } = makeEnv();
  await heartbeat(dir, { door: "room_solo_0001", title: "Solo", tag: "chill", listeners: 1, cap: 50, playing: true, momentum: 100 }); // < 2 listeners
  await heartbeat(dir, { door: "room_full_0002", title: "AlmostFull", tag: "chill", listeners: 40, cap: 50, playing: true, momentum: 90 }); // 80% cap (not < 80%)
  await heartbeat(dir, { door: "room_paus_0003", title: "Paused", tag: "chill", listeners: 10, cap: 50, playing: false, momentum: 85 }); // paused
  await heartbeat(dir, { door: "room_good_0004", title: "Good1", tag: "chill", listeners: 10, cap: 50, playing: true, momentum: 70 });
  await heartbeat(dir, { door: "room_good_0005", title: "Good2", tag: "chill", listeners: 5, cap: 50, playing: true, momentum: 50 });

  const q1 = await (await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    body: JSON.stringify({ tag: "chill" }),
  }), env)).json();
  check(q1.found === true && q1.room.door === "room_good_0004", "quick-join skips <2, >=80% cap, and paused rooms, picking best eligible room");

  const q2 = await (await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    body: JSON.stringify({ tag: "chill", exclude: ["room_good_0004"] }),
  }), env)).json();
  check(q2.found === true && q2.room.door === "room_good_0005", "quick-join excludes recently seen rooms");

  const q3 = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    body: JSON.stringify({ tag: "chill", exclude: ["room_good_0004", "room_good_0005"] }),
  }), env);
  check(q3.status === 404, "quick-join returns 404 when no eligible rooms remain");
}

// 5. Alarm GC: drops rooms with no heartbeat > 60 s or paused/silent > 10 min; delist hides room.
{
  const { env, dir, advance } = makeEnv();
  await heartbeat(dir, { door: "room_dead_0001", title: "Dead", tag: "rock", listeners: 5, cap: 50, playing: true });
  await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
  await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });

  // Advance 61 s while heartbeating only paused + live (dead stops heartbeating).
  await advance(30_000);
  await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
  await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });
  await advance(31_000);

  const after61s = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(!after61s.rooms.some((r) => r.door === "room_dead_0001"), `alarm drops room with no heartbeat for ${HEARTBEAT_TIMEOUT_MS / 1000} s`);
  check(after61s.rooms.some((r) => r.door === "room_paus_0002") && after61s.rooms.some((r) => r.door === "room_live_0003"), "heartbeating rooms stay listed at 61 s");

  // Keep heartbeating both paused and live every 30 s up to 9m31s, then advance past 10 min:
  // paused room must be dropped by alarm even though its heartbeat is fresh!
  await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
  await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });
  for (let i = 0; i < 17; i++) {
    await advance(30_000);
    await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
    await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });
  }
  await advance(31_000);
  const after10m = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(!after10m.rooms.some((r) => r.door === "room_paus_0002"), `alarm drops room paused/silent for > ${SILENT_TIMEOUT_MS / 60_000} min`);
  check(after10m.rooms.some((r) => r.door === "room_live_0003"), "actively playing room survives past 10 min");

  // Delist hides room immediately.
  const delRaw = JSON.stringify({ door: "room_live_0003" });
  const delAuth = await signRoomAuth(SECRET, "room_live_0003", delRaw, fakeNow);
  await dir.fetch(new Request("https://directory/internal/delist", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Room-Auth": delAuth },
    body: delRaw,
  }));
  const afterDelist = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(afterDelist.rooms.length === 0, "delisted room is hidden from directory");
}

console.log(`\ndirectory: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
