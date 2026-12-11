// Directory SQLite Durable Object tests (in-process node:sqlite, no network):
//   node relay/test-directory.mjs

import { makeFullEnv, TEST_DIR_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import {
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
const addNow = (ms) => { fakeNow += ms; };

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

async function heartbeat(dir, payload, secret = TEST_DIR_SECRET, ts = fakeNow, tag = "heartbeat") {
  const raw = JSON.stringify(payload);
  const auth = await signRoomAuth(secret, payload.door, raw, ts, tag);
  return await dir.fetch(new Request("https://directory/internal/heartbeat", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Room-Auth": auth },
    body: raw,
  }));
}

// 1. Flag off: exact 404 parity.
{
  const { env } = await makeFullEnv({ PUBLIC_ROOMS_ENABLED: "0" });
  const r1 = await worker.fetch(new Request("https://relay.example/api/rooms"), env);
  check(r1.status === 404 && (await r1.text()) === "noobify listen-along relay\n", "flag off: GET /api/rooms returns exact 404");
  const r2 = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", { method: "POST" }), env);
  check(r2.status === 404 && (await r2.text()) === "noobify listen-along relay\n", "flag off: POST /api/rooms/quick-join returns exact 404");
}

// 2. Forged listings & cross-tag replay rejected.
{
  const { env } = await makeFullEnv();
  const dir = env.DIRECTORY._obj();
  const ext = await worker.fetch(new Request("https://relay.example/api/rooms/heartbeat", {
    method: "POST",
    body: JSON.stringify({ door: "fake_room_0001", listeners: 999 }),
  }), env);
  check(ext.status === 403, "external client POST /api/rooms/heartbeat is forbidden (403)");

  const wrongSecret = "wrong-secret-012345678901234567890123456789";
  const badSig = await heartbeat(dir, { door: "fake_room_0001", listeners: 50 }, wrongSecret);
  check(badSig.status === 403, "DO heartbeat with invalid HMAC is rejected (403)");

  const staleSig = await heartbeat(dir, { door: "fake_room_0001", listeners: 50 }, TEST_DIR_SECRET, fakeNow - 60_000);
  check(staleSig.status === 403, "DO heartbeat with stale timestamp is rejected (403)");

  // Separate domain tags: a heartbeat signature cannot be replayed against /internal/delist!
  const delRaw = JSON.stringify({ door: "fake_room_0001" });
  const hbSigForDelist = await signRoomAuth(TEST_DIR_SECRET, "fake_room_0001", delRaw, fakeNow, "heartbeat");
  const crossTag = await dir.fetch(new Request("https://directory/internal/delist", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Room-Auth": hbSigForDelist },
    body: delRaw,
  }));
  // Restored check: unsigned /internal/delist is refused (403).
  const noSigDelist = await dir.fetch(new Request("https://directory/internal/delist", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: delRaw,
  }));
  check(noSigDelist.status === 403, "unsigned DO /internal/delist is rejected (403)");
  check(crossTag.status === 403, "heartbeat HMAC tag cannot be replayed on /internal/delist");
}

// 3. Listing, tag filter, sorting, pagination, 5 s Cache API TTL & normalized cache key.
{
  const fakeCache = makeFakeCache();
  globalThis.caches = { default: fakeCache };
  const { env, counters } = await makeFullEnv();
  const dir = env.DIRECTORY._obj();

  await heartbeat(dir, { door: "room_chill_001", title: "Chill One", tag: "chill", listeners: 10, cap: 50, playing: true, momentum: 40, track_name: "Rain" });
  fakeNow += 1000;
  await heartbeat(dir, { door: "room_chill_002", title: "Chill Two", tag: "chill", listeners: 25, cap: 50, playing: true, momentum: 20, track_name: "Mist" });
  fakeNow += 1000;
  await heartbeat(dir, { door: "room_house_003", title: "House Club", tag: "house", listeners: 5, cap: 50, playing: true, momentum: 90, track_name: "Bass" });

  const byMom = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum"), env)).json();
  check(byMom.rooms.map((r) => r.door).join(",") === "room_house_003,room_chill_001,room_chill_002", "GET /api/rooms sorts by momentum");

  // Unknown query params (?x=123) hit the SAME normalized cache key!
  const reqsBefore = counters.doRequests;
  const cachedRes = await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum&x=99999"), env);
  check(cachedRes.headers.get("cache-control")?.includes("max-age=5"), "GET /api/rooms sets 5 s Cache-Control");
  check(counters.doRequests === reqsBefore && fakeCache.stats().hits === 1, "normalized cache key blocks ?x=N cache-busting");

  fakeNow += 5001;
  await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum"), env);
  check(counters.doRequests === reqsBefore + 1, "after 5 s Cache API TTL expires, GET /api/rooms refreshes from DO");

  const byLis = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=listeners"), env)).json();
  check(byLis.rooms.map((r) => r.door).join(",") === "room_chill_002,room_chill_001,room_house_003", "GET /api/rooms sorts by listeners");

  const byFresh = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=fresh"), env)).json();
  check(byFresh.rooms.map((r) => r.door).join(",") === "room_house_003,room_chill_002,room_chill_001", "GET /api/rooms sorts by fresh");

  const page1 = await (await worker.fetch(new Request("https://relay.example/api/rooms?tag=chill&sort=listeners&limit=1&offset=0"), env)).json();
  const page2 = await (await worker.fetch(new Request("https://relay.example/api/rooms?tag=chill&sort=listeners&limit=1&offset=1"), env)).json();
  check(page1.total === 2 && page1.has_more === true && page1.rooms[0].door === "room_chill_002", "tag filter + page 1 works");
  check(page2.total === 2 && page2.has_more === false && page2.rooms[0].door === "room_chill_001", "tag filter + page 2 works");

  delete globalThis.caches;
}

// 4. Quick-join: >= 2 listeners, < 80% cap, playing, anti-repeat exclude.
{
  const { env } = await makeFullEnv();
  const dir = env.DIRECTORY._obj();
  await heartbeat(dir, { door: "room_solo_0001", title: "Solo", tag: "chill", listeners: 1, cap: 50, playing: true, momentum: 100 });
  await heartbeat(dir, { door: "room_full_0002", title: "AlmostFull", tag: "chill", listeners: 40, cap: 50, playing: true, momentum: 90 });
  await heartbeat(dir, { door: "room_paus_0003", title: "Paused", tag: "chill", listeners: 10, cap: 50, playing: false, momentum: 85 });
  await heartbeat(dir, { door: "room_good_0004", title: "Good1", tag: "chill", listeners: 10, cap: 50, playing: true, momentum: 70 });
  await heartbeat(dir, { door: "room_good_0005", title: "Good2", tag: "chill", listeners: 5, cap: 50, playing: true, momentum: 50 });

  const q1 = await (await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    body: JSON.stringify({ tag: "chill" }),
  }), env)).json();
  check(q1.found === true && q1.room.door === "room_good_0004", "quick-join skips <2, >=80% cap, and paused rooms");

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

// 5. Alarm GC + delist tombstone survives silent prune!
{
  const { env, advanceDir } = await makeFullEnv();
  const dir = env.DIRECTORY._obj();
  await heartbeat(dir, { door: "room_dead_0001", title: "Dead", tag: "rock", listeners: 5, cap: 50, playing: true });
  await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
  await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });

  await advanceDir(30_000, addNow);
  await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
  await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });
  await advanceDir(31_000, addNow);

  const after61s = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(!after61s.rooms.some((r) => r.door === "room_dead_0001"), `alarm drops room with no heartbeat for ${HEARTBEAT_TIMEOUT_MS / 1000} s`);
  check(after61s.rooms.some((r) => r.door === "room_paus_0002") && after61s.rooms.some((r) => r.door === "room_live_0003"), "heartbeating rooms stay listed at 61 s");

  await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
  await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });
  for (let i = 0; i < 17; i++) {
    await advanceDir(30_000, addNow);
    await heartbeat(dir, { door: "room_paus_0002", title: "Silent", tag: "rock", listeners: 5, cap: 50, playing: false });
    await heartbeat(dir, { door: "room_live_0003", title: "Live", tag: "rock", listeners: 5, cap: 50, playing: true });
  }
  await advanceDir(31_000, addNow);
  const after10m = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(!after10m.rooms.some((r) => r.door === "room_paus_0002"), `alarm drops room paused/silent for > ${SILENT_TIMEOUT_MS / 60_000} min`);
  check(after10m.rooms.some((r) => r.door === "room_live_0003"), "actively playing room survives past 10 min");

  // Restored check: delisted room is hidden IMMEDIATELY (before any prune), and tombstone blocks return!
  const delRaw = JSON.stringify({ door: "room_live_0003" });
  const delAuth = await signRoomAuth(TEST_DIR_SECRET, "room_live_0003", delRaw, fakeNow, "delist");
  await dir.fetch(new Request("https://directory/internal/delist", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Room-Auth": delAuth },
    body: delRaw,
  }));
  const immediate = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(immediate.rooms.length === 0, "delisted room is hidden immediately from directory");
  await advanceDir(HEARTBEAT_TIMEOUT_MS + 1000, addNow);
  await heartbeat(dir, { door: "room_live_0003", title: "Live Again", tag: "rock", listeners: 5, cap: 50, playing: true });
  const afterReHb = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(afterReHb.rooms.length === 0, "delist tombstone prevents a delisted room from returning after prune");
}

console.log(`\ndirectory: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
