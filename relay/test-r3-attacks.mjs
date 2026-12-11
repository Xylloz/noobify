// Round 3 Audit Attack Reproductions (run BEFORE fixes on 08c602a to confirm every
// attack succeeds, then kept as permanent regression tests that MUST PASS after fixes!).
// Drives real Worker fetch handler, real routes, real DOs, and evictions.
//   node relay/test-r3-attacks.mjs

import { makeFullEnv, TEST_OWNER_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { MATCH_BLOCK_TTL_MS } from "./src/directory.js";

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
const ORIGIN = { Origin: "https://noobify.xyz" };

async function createRoom(env, body = {}, ip = "198.51.100.1") {
  const res = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify(body),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function joinRoom(env, door, body = {}, ip = "198.51.100.2") {
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify(body),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function connectWs(env, door, ticket, ip) {
  const inst = env.PUBLIC_ROOMS._inst(door);
  const before = inst.sockets.length;
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": ip },
  }), env);
  const ws = res.status === 101 ? inst.sockets[before].ws : null;
  if (ws && ticket) {
    await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket } }));
  }
  return { status: res.status, ws, inst };
}

// =========================================================================
// R3-B1: One block 20h into a salt causes runaway alarm loop on Directory!
// =========================================================================
{
  const { env } = await makeFullEnv();
  // Seed initial salt at t=0.
  await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ name: "Seed" }),
  }), env);
  // Advance 20 hours into the salt, then match and block!
  addNow(20 * 3600_000);
  const e1 = await (await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ name: "A" }),
  }), env)).json();
  const e2 = await (await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ name: "B" }),
  }), env)).json();
  await worker.fetch(new Request("https://relay.example/api/match/house/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ queue_token: e2.queue_token, peer_match_id: e2.peer_match_id, match_receipt: e2.match_receipt }),
  }), env);

  // Advance 4h + 1s (salt expires, block still has 20h left!) and run alarms for 1 virtual second WITHOUT hiding runaways!
  addNow(4 * 3600_000 + 1000);
  const dir = env.DIRECTORY._obj();
  const store = env.DIRECTORY._store;
  const endWindow = fakeNow + 1000;
  let fires = 0;
  while (store.getAlarm() !== null && store.getAlarm() <= endWindow && fires < 20) {
    fakeNow = Math.max(fakeNow, store.getAlarm());
    store.clearAlarm();
    await dir.alarm();
    fires++;
  }
  check(fires <= 2, `R3-B1: Directory alarm does NOT runaway when salt expires while block is live (fired ${fires} times in 1s)`);
}

// =========================================================================
// R3-B2: Directory outage causes occupied room to hammer Directory in alarm loop!
// =========================================================================
{
  const { env } = await makeFullEnv();
  const c = await createRoom(env, { title: "Outage Room", tag: "chill", name: "Host" }, "198.51.100.1");
  await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");
  // Break Directory (simulate outage).
  env.DIRECTORY = { idFromName: () => "global", get: () => ({ fetch: async () => { throw new Error("outage"); } }) };
  addNow(31_000);
  const inst = env.PUBLIC_ROOMS._inst(c.data.door);
  const endWindow = fakeNow + 1000;
  let fires = 0;
  while (inst.kv.getAlarm() !== null && inst.kv.getAlarm() <= endWindow && fires < 20) {
    fakeNow = Math.max(fakeNow, inst.kv.getAlarm());
    inst.kv.clearAlarm();
    await inst.room.alarm();
    fires++;
  }
  check(fires <= 2, `R3-B2: occupied room backs off on Directory outage instead of hammering (fired ${fires} times in 1s)`);
}

// =========================================================================
// R3-B3: 24h block ends early across salt rotation!
// =========================================================================
{
  const { env } = await makeFullEnv();
  // Create salt at t=0.
  await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.90" },
    body: JSON.stringify({ name: "S" }),
  }), env);
  // Advance 23 hours into salt, then match and block!
  addNow(23 * 3600_000);
  const e1 = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.21" },
    body: JSON.stringify({ name: "A" }),
  }), env)).json();
  const e2 = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.22" },
    body: JSON.stringify({ name: "B" }),
  }), env)).json();
  await worker.fetch(new Request("https://relay.example/api/match/rock/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.22" },
    body: JSON.stringify({ queue_token: e2.queue_token, peer_match_id: e2.peer_match_id, match_receipt: e2.match_receipt }),
  }), env);

  // Advance 2 hours (salt rotated 1h ago, block still owes 22 hours!).
  addNow(2 * 3600_000);
  await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.21" },
    body: JSON.stringify({ name: "A2" }),
  }), env);
  const rematch = await (await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.22" },
    body: JSON.stringify({ name: "B2" }),
  }), env)).json();
  check(rematch.status === "waiting", "R3-B3: 24h block still holds across salt rotation (22h still owed)");
}

// =========================================================================
// R3-B4: match_receipt leaks stranger's address hash to client!
// =========================================================================
{
  const { env } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.31" },
    body: JSON.stringify({ name: "A" }),
  }), env);
  const e2 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.32" },
    body: JSON.stringify({ name: "B" }),
  }), env)).json();
  // Receipt must be an opaque random ID (no '.' base64 payload containing peer_hash / my_hash / salt_id!).
  const isOpaque = typeof e2.match_receipt === "string" && !e2.match_receipt.includes(".") && e2.match_receipt.length <= 64;
  check(isOpaque, "R3-B4: match_receipt is an opaque random ID (no address hash or salt_id reaches client)");
}

// =========================================================================
// R3-B5: Shared-IP honest users (30 classmates) locked out by 1 queue slot!
// =========================================================================
{
  const { env } = await makeFullEnv();
  let okEnqueues = 0;
  for (let i = 0; i < 30; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/citypop/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.55" },
      body: JSON.stringify({ name: `Student${i}` }),
    }), env);
    if (r.status === 200) okEnqueues++;
  }
  check(okEnqueues === 30, `R3-B5: 30 honest classmates behind one address can all enqueue (got ${okEnqueues}/30)`);
}

// =========================================================================
// R3-B6: Crafted name "javasjavascript:cript:" trips matchmaker circuit breaker!
// =========================================================================
{
  const { env } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.41" },
    body: JSON.stringify({ name: "Innocent" }),
  }), env);
  await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.42" },
    body: JSON.stringify({ name: "javasjavascript:cript:" }),
  }), env);
  // Next innocent user must NOT get 503 circuit-breaker!
  const afterCrafted = await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.43" },
    body: JSON.stringify({ name: "NextUser" }),
  }), env);
  check(afterCrafted.status === 200, `R3-B6: crafted name does NOT trip vibe circuit breaker (got ${afterCrafted.status})`);
}

// =========================================================================
// R3-B7: Warm radio station wipes itself 1 ms after join & allows listener queue!
// =========================================================================
{
  const manifest = {
    version: 1,
    approved: true,
    stations: [
      { id: "chill", title: "Chill", tag: "chill", tracks: [
        { name: "Track 1", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" },
        { name: "Track 2", artists: "B", duration_ms: 60_000, yt_id: "abcdefghijk" },
      ] },
      { id: "house", title: "House", tag: "house", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
    ],
  };
  const { env, advanceRoom } = await makeFullEnv({ RADIO_MANIFEST: manifest });
  const j1 = await (await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ name: "L1" }),
  }), env)).json();
  const s1 = await connectWs(env, j1.door, j1.ticket, "198.51.100.1");
  s1.ws.close(1000);
  await s1.inst.room.webSocketClose(s1.ws);
  await advanceRoom(j1.door, 40_000, addNow);

  // Warm station (NO eviction!): next listener joins, 10 ms pass, alarm runs -> ticket MUST STILL BE VALID!
  const j2 = await (await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.2" },
    body: JSON.stringify({ name: "L2" }),
  }), env)).json();
  await advanceRoom(j1.door, 10, addNow);
  const s2 = await connectWs(env, j2.door, j2.ticket, "198.51.100.2");
  check(s2.ws?.got[0]?.authed === true, "R3-B7a: warm radio station does NOT self-wipe 1 ms after join");

  // Listener cannot queue on radio (per coordinator decision)!
  if (s2.ws?.got[0]?.authed) {
    await s2.inst.room.webSocketMessage(s2.ws, JSON.stringify({
      queue_add: { track: { name: "Hijack", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" } },
    }));
    check(s2.ws.got.at(-1)?.error === "radio_queue_disabled", "R3-B7b: radio station refuses listener queue_add");
  } else {
    check(false, "R3-B7b: radio station refuses listener queue_add");
  }
}

// =========================================================================
// R3-B8: 20 simultaneous chat frames bypass rate limiter & make 20 Directory calls!
// =========================================================================
{
  const { env, counters } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const c = await createRoom(env, { title: "Chat Flood", tag: "chill", name: "Host" }, "198.51.100.1");
  const h = await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");
  const reqsBefore = counters.doRequests;
  await Promise.all(
    Array.from({ length: 20 }, (_, i) =>
      h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: `flood ${i}` } })),
    ),
  );
  const delivered = h.ws.got.filter((m) => m.chat?.text?.startsWith("flood ")).length;
  const dirCalls = counters.doRequests - reqsBefore;
  check(delivered === 5 && dirCalls <= 5, `R3-B8: 20 simultaneous chat frames deliver only 5 (got ${delivered}) and make <=5 Directory calls (got ${dirCalls})`);
}

// =========================================================================
// R3-B9: Reports work only once per room after owner approval & no pending-list route!
// =========================================================================
{
  const { env } = await makeFullEnv();
  const c = await createRoom(env, { title: "Repeat Report", tag: "chill", name: "Host" }, "198.51.100.1");
  const h = await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");

  // Wave 1: 3 reporters hide room.
  for (let i = 0; i < 3; i++) {
    const j = await joinRoom(env, c.data.door, { name: `W1_${i}` }, `198.51.130.${i + 1}`);
    const s = await connectWs(env, c.data.door, j.data.ticket, `198.51.130.${i + 1}`);
    addNow(31_000);
    await h.inst.room.webSocketMessage(s.ws, JSON.stringify({ report: { reason: "wave1" } }));
  }

  // Owner lists pending hidden rooms!
  const listPending = await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "GET",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}` },
  }), env);
  const pendingData = listPending.status === 200 ? await listPending.json() : {};
  check(listPending.status === 200 && pendingData.pending?.some((p) => p.door === c.data.door), "R3-B9a: GET /api/admin/room-review lists hidden rooms pending review");

  // Owner approves room -> resets reviewPending so future reports work again!
  await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ door: c.data.door, action: "approve" }),
  }), env);

  // Wave 2: 3 new reporters hide room a SECOND time!
  for (let i = 0; i < 3; i++) {
    const j = await joinRoom(env, c.data.door, { name: `W2_${i}` }, `198.51.131.${i + 1}`);
    const s = await connectWs(env, c.data.door, j.data.ticket, `198.51.131.${i + 1}`);
    addNow(31_000);
    await h.inst.room.webSocketMessage(s.ws, JSON.stringify({ report: { reason: "wave2" } }));
  }
  const lobbyAfterW2 = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(!lobbyAfterW2.rooms.some((r) => r.door === c.data.door), "R3-B9b: after owner approval, a second wave of reports hides the room again");
}

// =========================================================================
// R3-B10: Word filter misses slurs & blocks real music (Pussycat Dolls, Bitches Brew, etc.)
// =========================================================================
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const c = await createRoom(env, { title: "Music Room", tag: "chill", name: "Host" }, "198.51.100.1");
  const h = await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");

  // Real music artists & titles MUST get through now!
  const realMusic = [
    { name: "Don't Cha", artists: "The Pussycat Dolls" },
    { name: "With a Little Help", artists: "Joe Cocker" },
    { name: "Tears of the Dragon", artists: "Bruce Dickinson" },
    { name: "Moby Dick", artists: "Led Zeppelin" },
    { name: "Bitches Brew", artists: "Miles Davis" },
    { name: "Misirlou", artists: "Dick Dale" },
  ];
  let musicOk = 0;
  for (const track of realMusic) {
    await h.inst.room.webSocketMessage(h.ws, JSON.stringify({
      now: { track, start: fakeNow, playing: true },
    }));
    if (h.inst.room.now?.track?.name === track.name) musicOk++;
  }
  check(musicOk === realMusic.length, `R3-B10a: real music tracks/artists pass cleanly (${musicOk}/${realMusic.length})`);

  // Compound profanity & full-length slurs MUST be blocked in chat!
  const badInputs = [atob("bW90aGVyZnVja2Vy"), atob("YnVsbHNoaXQ="), atob("ZmFnZ290")];
  let blocked = 0;
  for (const w of badInputs) {
    await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: w } }));
    if (h.ws.got.at(-1)?.error === "blocked_chat") blocked++;
  }
  check(blocked === badInputs.length, `R3-B10b: compound profanity and full slurs are blocked in chat (${blocked}/${badInputs.length})`);
}

// =========================================================================
// Additional Round 3 Decisions & Advisories
// =========================================================================
// 1. MATCH_BLOCK_TTL_MS = "0" (session-only): ZERO SQLite rows/salts written!
{
  const { env } = await makeFullEnv({ MATCH_BLOCK_TTL_MS: "0" });
  const e1 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.140.1" },
    body: JSON.stringify({ name: "S1" }),
  }), env)).json();
  const e2 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.140.2" },
    body: JSON.stringify({ name: "S2" }),
  }), env)).json();
  const blk = await (await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.140.2" },
    body: JSON.stringify({ queue_token: e2.queue_token, peer_match_id: e2.peer_match_id }),
  }), env)).json();
  const dir = env.DIRECTORY._obj();
  dir.ensureSchema();
  const bCnt = dir.sql.exec("SELECT COUNT(*) AS c FROM match_blocks").toArray()[0].c;
  const sCnt = dir.sql.exec("SELECT COUNT(*) AS c FROM match_block_salts").toArray()[0].c;
  const rCnt = dir.sql.exec("SELECT COUNT(*) AS c FROM match_receipts").toArray()[0].c;
  check(blk.session_only === true && bCnt === 0 && sCnt === 0 && rCnt === 0, "R3-Dec: MATCH_BLOCK_TTL_MS=0 writes zero SQLite block/salt/receipt rows");
}

// 2. Separate per-route rate limiters: 30 honest classmates + 2s polling succeed; 1 abuser gets 429!
{
  const mkLimiter = (limit) => {
    const counts = new Map();
    return {
      limit: async ({ key }) => {
        const n = (counts.get(key) || 0) + 1;
        counts.set(key, n);
        return { success: n <= limit };
      },
    };
  };
  const { env } = await makeFullEnv({
    ROOMS_LIST: mkLimiter(60),
    ROOMS_JOIN: mkLimiter(90),
    MATCH_ENQUEUE: mkLimiter(60),
    MATCH_STATUS: mkLimiter(120),
    RADIO_JOIN: mkLimiter(5),
    OWNER_ADMIN: mkLimiter(5),
  });
  const c = await createRoom(env, { title: "School Room", tag: "chill", name: "Teacher" }, "198.51.100.1");
  let schoolJoins = 0;
  for (let i = 0; i < 30; i++) {
    const r = await joinRoom(env, c.data.door, { name: `Pupil${i}` }, "203.0.113.88");
    if (r.status === 200) schoolJoins++;
  }
  check(schoolJoins === 30, `R3-Dec: 30 honest classmates behind one IP can all join room (${schoolJoins}/30)`);

  // Honest user polling match status every 2 s for 30 s (15 polls) succeeds!
  const enq = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.89" },
    body: JSON.stringify({ name: "Poller" }),
  }), env)).json();
  let pollsOk = 0;
  for (let i = 0; i < 15; i++) {
    const p = await worker.fetch(new Request("https://relay.example/api/match/rock/status", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.89" },
      body: JSON.stringify({ queue_token: enq.queue_token, epoch: enq.epoch }),
    }), env);
    if (p.status === 200) pollsOk++;
  }
  check(pollsOk === 15, `R3-Dec: 2s match status polling succeeds under MATCH_STATUS limiter (${pollsOk}/15)`);

  // Abuser hitting RADIO_JOIN and OWNER_ADMIN gets 429!
  let radio429 = false;
  for (let i = 0; i < 8; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.90" },
      body: "{}",
    }), env);
    if (r.status === 429) radio429 = true;
  }
  let admin429 = false;
  for (let i = 0; i < 8; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
      method: "GET",
      headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "CF-Connecting-IP": "203.0.113.91" },
    }), env);
    if (r.status === 429) admin429 = true;
  }
  check(radio429 && admin429, "R3-Dec/Adv: RADIO_JOIN and OWNER_ADMIN rate limiters reject abusers with 429");
}

// 3. Kill switch fan-out reaches unlisted rooms & duets, and missed room recovers on restore!
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const unlisted = await createRoom(env, { title: "Unlisted", listed: false, name: "Host" }, "198.51.100.1");
  const uWs = await connectWs(env, unlisted.data.door, unlisted.data.ticket, "198.51.100.1");

  const killRes = await (await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ disabled: true }),
  }), env)).json();
  check(killRes.notified_rooms >= 1 && uWs.ws.got.some((m) => m.chat?.enabled === false), "R3-Dec: kill switch fan-out reaches unlisted rooms");

  // Simulate room missing the restore fan-out -> next message still recovers because Directory updated_at > chatKilledAt!
  addNow(100);
  const dir = env.DIRECTORY._obj();
  dir.setSetting("chat_killed", "0", fakeNow);
  await uWs.inst.room.webSocketMessage(uWs.ws, JSON.stringify({ chat: { text: "recovered after missed restore" } }));
  check(uWs.ws.got.at(-1)?.chat?.text === "recovered after missed restore", "R3-Dec: room missed on restore fan-out recovers automatically");
}

// 4. Advisories: final-second grace join, concurrent double auth on 1 socket, hostPaused, /ws to uncreated door!
{
  const { env, counters, advanceRoom } = await makeFullEnv();
  // /ws to never-created door returns 404 and sets 0 alarms!
  const alarmsBefore = counters.alarms;
  const ghostWs = await worker.fetch(new Request("https://relay.example/api/rooms/never_created_01/ws", {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.1" },
  }), env);
  check(ghostWs.status === 404 && counters.alarms === alarmsBefore, "R3-Adv: /ws to never-created door returns 404 with 0 alarms");

  // Joining in final second of 30s grace extends emptyDeadline so ticket stays valid!
  const c = await createRoom(env, { title: "Grace Room", tag: "chill", name: "Host" }, "198.51.100.1");
  const h = await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");
  h.ws.close(1000);
  await h.inst.room.webSocketClose(h.ws);
  addNow(29_500); // 0.5 s left in 30s grace!
  const lateJoin = await joinRoom(env, c.data.door, { name: "JustInTime" }, "198.51.100.2");
  await advanceRoom(c.data.door, 2_000, addNow); // past original 30s deadline!
  const lateWs = await connectWs(env, c.data.door, lateJoin.data.ticket, "198.51.100.2");
  check(lateWs.ws?.got[0]?.authed === true, "R3-Adv: joining in final second of 30s grace extends deadline so ticket succeeds");

  // Guest queue_add in open mode does NOT override explicit host pause!
  const c2 = await createRoom(env, { title: "Pause Room", tag: "chill", name: "Host" }, "198.51.100.1");
  const h2 = await connectWs(env, c2.data.door, c2.data.ticket, "198.51.100.1");
  const g2j = await joinRoom(env, c2.data.door, { name: "Guest" }, "198.51.100.2");
  const g2 = await connectWs(env, c2.data.door, g2j.data.ticket, "198.51.100.2");
  await h2.inst.room.webSocketMessage(h2.ws, JSON.stringify({ mod: { action: "mode", mode: "open" } }));
  await h2.inst.room.webSocketMessage(h2.ws, JSON.stringify({
    now: { track: { name: "Paused Song", duration_ms: 180_000 }, start: fakeNow, playing: false },
  }));
  await h2.inst.room.webSocketMessage(g2.ws, JSON.stringify({
    queue_add: { track: { name: "Guest Queue", duration_ms: 120_000 } },
  }));
  check(h2.inst.room.now?.playing === false && h2.inst.room.moderation.queue.length === 1, "R3-Adv: guest queue_add in open mode does NOT override explicit host pause");

  // Two concurrent auth frames on one socket announce only 1 member!
  const t1 = await joinRoom(env, c2.data.door, { name: "Double1" }, "198.51.100.3");
  const t2 = await joinRoom(env, c2.data.door, { name: "Double2" }, "198.51.100.3");
  const b = c2.data.door && h2.inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${c2.data.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.3" },
  }), env);
  const dblWs = h2.inst.sockets[b].ws;
  const addsBefore = h2.ws.got.filter((m) => m.roster?.delta?.add).length;
  await Promise.all([
    h2.inst.room.webSocketMessage(dblWs, JSON.stringify({ auth: { ticket: t1.data.ticket } })),
    h2.inst.room.webSocketMessage(dblWs, JSON.stringify({ auth: { ticket: t2.data.ticket } })),
  ]);
  const addsAfter = h2.ws.got.filter((m) => m.roster?.delta?.add).length;
  check(addsAfter - addsBefore === 1, "R3-Adv: two concurrent auth frames on one socket announce only 1 member");
}

console.log(`\nr3-attacks: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
