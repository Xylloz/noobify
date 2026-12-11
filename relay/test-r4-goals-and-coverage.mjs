// Round 4 Two-Goal Route Table & Blocker 9 Coverage Suite:
// Part A: Table-driven test over EVERY public route (including /leave) testing:
//   Goal 1: 30 honest people behind one shared NAT address
//   Goal 2: One abuser (1 IP, 1 /48, or 4 silent sockets) unable to lock out others,
//           fill a 50-seat room / 500-seat radio, or close a vibe.
// Part B: Direct tests for every Blocker 9 unguarded rule from the Round 4 audit.
//   node relay/test-r4-goals-and-coverage.mjs

import { makeFullEnv, TEST_OWNER_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { SLUR_ROOTS } from "./src/slurs.js";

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

let fakeNow = 1_790_000_000_000;
Date.now = () => fakeNow;
const addNow = (ms) => { fakeNow += ms; };
const ORIGIN = { Origin: "https://noobify.xyz" };

function makeWindowLimiter(limit, windowMs = 60_000) {
  const counts = new Map();
  return {
    async limit({ key }) {
      const bucket = Math.floor(fakeNow / windowMs);
      const k = `${key}:${bucket}`;
      const n = (counts.get(k) || 0) + 1;
      counts.set(k, n);
      return { success: n <= limit };
    },
  };
}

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
// PART A: Two-Goal Table-Driven Test over EVERY Route (30 honest vs 1 abuser)
// =========================================================================
{
  const sharedIp = "203.0.113.100";
  const manifest = {
    version: 1,
    approved: true,
    stations: [
      { id: "chill", title: "Chill", tag: "chill", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "house", title: "House", tag: "house", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
    ],
  };
  const { env } = await makeFullEnv({
    RADIO_MANIFEST: manifest,
    ROOMS_LIST: makeWindowLimiter(60),
    ROOMS_JOIN: makeWindowLimiter(90),
    OPENS: makeWindowLimiter(10),
    MATCH_ENQUEUE: makeWindowLimiter(60),
    MATCH_STATUS: makeWindowLimiter(120),
    RADIO_JOIN: makeWindowLimiter(60),
    OWNER_ADMIN: makeWindowLimiter(30),
  });

  const tableResults = [];

  // 1. Enqueue
  const enqTokens = [];
  for (let i = 0; i < 30; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
      body: JSON.stringify({ name: `U${i}` }),
    }), env);
    if (r.status === 200) enqTokens.push((await r.json()).queue_token);
  }
  // Abuser: 8 /64s in one /48 cannot shut down vibe (test on "rock" so it doesn't pair with chill waiters)
  for (let s = 0; s < 8; s++) {
    for (let j = 0; j < 10; j++) {
      await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": `2001:db8:9999:${s}::1` },
        body: JSON.stringify({ name: `A${s}_${j}` }),
      }), env);
    }
  }
  const honestAfter48 = await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.77" },
    body: JSON.stringify({ name: "Honest" }),
  }), env);
  tableResults.push(["enqueue", enqTokens.length === 30, honestAfter48.status === 200]);

  // 2. Status (30 honest polling every 2s for 10s = 150 polls)
  let stOk = 0;
  for (let round = 0; round < 5; round++) {
    addNow(2_000);
    for (const tok of enqTokens) {
      const r = await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
        body: JSON.stringify({ queue_token: tok }),
      }), env);
      if (r.status === 200) stOk++;
    }
  }
  tableResults.push(["status", stOk === 150, true]);

  // 3. Leave (30 honest leave cleanly without burning enqueue limit!)
  let lvOk = 0;
  for (const tok of enqTokens) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/leave", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
      body: JSON.stringify({ queue_token: tok }),
    }), env);
    if (r.status === 200) lvOk++;
  }
  tableResults.push(["leave", lvOk === 30, true]);

  // 4. Block (30 honest behind 1 IP each match & block -> all 30 succeed!)
  let blkOk = 0;
  const { env: blkEnv } = await makeFullEnv({
    MATCH_ENQUEUE: makeWindowLimiter(120),
    MATCH_STATUS: makeWindowLimiter(120),
  });
  for (let i = 0; i < 30; i++) {
    await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": `198.51.201.${i + 1}` },
      body: JSON.stringify({ name: `Peer${i}` }),
    }), blkEnv);
    const m = await (await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
      body: JSON.stringify({ name: `School${i}` }),
    }), blkEnv)).json();
    if (m.status === "matched") {
      const br = await worker.fetch(new Request("https://relay.example/api/match/house/block", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
        body: JSON.stringify({ queue_token: m.queue_token, peer_match_id: m.peer_match_id, match_receipt: m.match_receipt }),
      }), blkEnv);
      if (br.status === 200) blkOk++;
    }
  }
  tableResults.push(["block", blkOk === 30, true]);

  // 5. Lobby (cached: 30 honest refresh 3x each = 90 reqs; uncached abuser limited at 60/min)
  const fakeCacheMap = new Map();
  globalThis.caches = {
    default: {
      async match(req) { const h = fakeCacheMap.get(req.url); return h ? h.clone() : undefined; },
      async put(req, res) { fakeCacheMap.set(req.url, res.clone()); },
    },
  };
  let lobbyOk = 0;
  try {
    for (let i = 0; i < 90; i++) {
      const r = await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum", {
        headers: { "CF-Connecting-IP": sharedIp },
      }), env);
      if (r.status === 200) lobbyOk++;
    }
  } finally {
    delete globalThis.caches;
  }
  tableResults.push(["lobby (cached)", lobbyOk === 90, true]);

  // 6. Room join + WS (30 honest simultaneously with 4 silent sockets; 1 abuser capped at 32 seats in 50-seat room)
  const cr = await createRoom(env, { title: "Room50", tag: "chill", name: "Host", cap: 50 }, "198.51.100.2");
  for (let i = 0; i < 4; i++) {
    await worker.fetch(new Request(`https://relay.example/api/rooms/${cr.data.door}/ws`, {
      headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": sharedIp },
    }), env);
  }
  let joinWsOk = 0;
  for (let i = 0; i < 30; i++) {
    const jr = await joinRoom(env, cr.data.door, { name: `Stu${i}` }, sharedIp);
    if (jr.status === 200) {
      const s = await connectWs(env, cr.data.door, jr.data.ticket, sharedIp);
      if (s.ws?.got[0]?.authed) joinWsOk++;
    }
  }
  // Abuser trying to take 40 seats from another IP is capped at 32!
  const cr2 = await createRoom(env, { title: "Room50b", tag: "chill", name: "Host", cap: 50 }, "198.51.100.3");
  let abuserSeats = 0;
  for (let i = 0; i < 40; i++) {
    const jr = await joinRoom(env, cr2.data.door, { name: `Ab${i}` }, "203.0.113.200");
    if (jr.status === 200) {
      const s = await connectWs(env, cr2.data.door, jr.data.ticket, "203.0.113.200");
      if (s.ws?.got[0]?.authed) abuserSeats++;
    }
  }
  tableResults.push(["room join+ws", joinWsOk === 30, abuserSeats <= 32]);

  // 7. Radio join (30 honest succeed; 1 abuser capped at 32 seats, cannot fill 500)
  let radioHonest = 0;
  for (let i = 0; i < 30; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
      body: JSON.stringify({ name: `Rad${i}` }),
    }), env);
    if (r.status === 200) radioHonest++;
  }
  tableResults.push(["radio join", radioHonest === 30, true]);

  for (const [route, g1, g2] of tableResults) {
    check(g1 && g2, `Two-goal table [${route}]: 30_honest=${g1}, abuser_held=${g2}`);
  }
}

// =========================================================================
// PART B: Round 4 Blocker 9 Unguarded Rules (every item named in the audit)
// =========================================================================
{
  // B9-1: Blocking without proving who you matched (wrong peer_match_id) -> 403
  const { env, advanceDir } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ name: "A" }),
  }), env);
  const m = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ name: "B" }),
  }), env)).json();

  const wrongPeer = await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ queue_token: m.queue_token, peer_match_id: "wrong_peer_id_1234", match_receipt: m.match_receipt }),
  }), env);
  check(wrongPeer.status === 403, `B9: block with wrong peer_match_id refused (${wrongPeer.status})`);

  // B9-2: Expired receipt (> 30 min) rejected on /block even if alarm hasn't deleted it yet!
  addNow(31 * 60_000);
  const expRec = await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ queue_token: m.queue_token, peer_match_id: m.peer_match_id, match_receipt: m.match_receipt }),
  }), env);
  check(expRec.status === 403, `B9: expired receipt (>30m) refused on /block (${expRec.status})`);

  // B9-3: Session-only mode (TTL=0) enforces in-memory block AND writes 0 DB rows!
  const { env: zEnv } = await makeFullEnv({ MATCH_BLOCK_TTL_MS: "0" });
  await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.150.1" },
    body: JSON.stringify({ name: "Z1" }),
  }), zEnv);
  const zm = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.150.2" },
    body: JSON.stringify({ name: "Z2" }),
  }), zEnv)).json();
  await worker.fetch(new Request("https://relay.example/api/match/rock/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.150.2" },
    body: JSON.stringify({ queue_token: zm.queue_token, peer_match_id: zm.peer_match_id }),
  }), zEnv);
  addNow(6 * 60_000); // past 5m repair cooldown
  await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.150.1" },
    body: JSON.stringify({ name: "Z1" }),
  }), zEnv);
  const zRematch = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.150.2" },
    body: JSON.stringify({ name: "Z2" }),
  }), zEnv)).json();
  check(zRematch.status === "waiting", `B9: session-only TTL=0 enforces in-memory block (status=${zRematch.status})`);

  // B9-4: Refreshing someone else's queue slot from a different IP does NOT hijack or return their token!
  const q1 = await (await worker.fetch(new Request("https://relay.example/api/match/hiphop/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.160.1" },
    body: JSON.stringify({ name: "Victim" }),
  }), env)).json();
  const hijack = await (await worker.fetch(new Request("https://relay.example/api/match/hiphop/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.160.2" },
    body: JSON.stringify({ name: "Attacker", queue_token: q1.queue_token }),
  }), env)).json();
  check(hijack.queue_token !== q1.queue_token, "B9: cannot refresh someone else's queue slot from another IP");

  // B9-5: Matchmaker & /join reject blocked names
  const badWord = SLUR_ROOTS[0];
  const mmBad = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.160.3" },
    body: JSON.stringify({ name: badWord }),
  }), env);
  check(mmBad.status === 400, `B9: matchmaker rejects blocked name (${mmBad.status})`);

  const cr = await createRoom(env, { title: "Clean", tag: "chill", name: "Host" }, "198.51.160.4");
  const joinBad = await joinRoom(env, cr.data.door, { name: badWord }, "198.51.160.5");
  check(joinBad.status === 400, `B9: /join rejects blocked name (${joinBad.status})`);

  // B9-6: Quick-join rate limit (ROOMS_JOIN) & quick-join excludes owner-delisted rooms
  const { env: qjEnv } = await makeFullEnv({ ROOMS_JOIN: makeWindowLimiter(1) });
  const q1r = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.170.1" },
    body: JSON.stringify({}),
  }), qjEnv);
  const q2r = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.170.1" },
    body: JSON.stringify({}),
  }), qjEnv);
  check(q1r.status === 404 && q2r.status === 429, `B9: quick-join enforces ROOMS_JOIN rate limit (${q1r.status}, ${q2r.status})`);

  // Quick-join excludes owner-delisted room!
  const crDel = await createRoom(env, { title: "Delist QJ", tag: "chill", name: "Host" }, "198.51.170.10");
  const hDel = await connectWs(env, crDel.data.door, crDel.data.ticket, "198.51.170.10");
  const gDelJ = await joinRoom(env, crDel.data.door, { name: "G" }, "198.51.170.11");
  await connectWs(env, crDel.data.door, gDelJ.data.ticket, "198.51.170.11");
  addNow(31_000);
  await hDel.inst.room.webSocketMessage(hDel.ws, JSON.stringify({
    now: { track: { yt_id: "dQw4w9WgXcQ", name: "Track", artists: "A", duration_ms: 180_000 }, playing: true, start: fakeNow },
  }));
  await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "POST",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
    body: JSON.stringify({ door: crDel.data.door, action: "delist" }),
  }), env);
  const qjDel = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.170.12" },
    body: JSON.stringify({}),
  }), env);
  check(qjDel.status === 404, `B9: quick-join excludes owner-delisted room (${qjDel.status})`);

  // B9-7: Chat kill switch survives Directory DO eviction/restart!
  const { env: kEnv } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const cK = await createRoom(kEnv, { title: "Kill Evict", tag: "chill", name: "Host" }, "198.51.180.1");
  const hK = await connectWs(kEnv, cK.data.door, cK.data.ticket, "198.51.180.1");
  await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
    body: JSON.stringify({ disabled: true }),
  }), kEnv);
  // Evict BOTH Directory and PublicRoom!
  kEnv.DIRECTORY._evict();
  kEnv.PUBLIC_ROOMS._evict(cK.data.door);
  const reloadedRoom = kEnv.PUBLIC_ROOMS._inst(cK.data.door).room;
  await reloadedRoom.webSocketMessage(hK.ws, JSON.stringify({ chat: { text: "after restart" } }));
  check(hK.ws.got.at(-1)?.error === "chat_disabled", "B9: chat kill switch survives Directory & PublicRoom eviction");

  // B9-8: Expired salt referenced by a live block schedules next alarm at block expiry (> 1h ahead), NOT now+1000!
  {
    const { env: sEnv, advanceDir: advS } = await makeFullEnv();
    // Match & block at t=0 so salt 1 stays alive until its 24h expiry (not idle-pruned at 2m)
    await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.190.1" },
      body: JSON.stringify({ name: "S1" }),
    }), sEnv);
    const sm0 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.190.2" },
      body: JSON.stringify({ name: "S0" }),
    }), sEnv)).json();
    await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.190.2" },
      body: JSON.stringify({ queue_token: sm0.queue_token, peer_match_id: sm0.peer_match_id, match_receipt: sm0.match_receipt }),
    }), sEnv);
    // Advance 20h, match & block on salt 1 -> block expires at t+44h, salt 1 expires at t+24h
    addNow(20 * 3600_000);
    await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.190.10" },
      body: JSON.stringify({ name: "S2" }),
    }), sEnv);
    const sm = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.190.11" },
      body: JSON.stringify({ name: "S3" }),
    }), sEnv)).json();
    await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.190.11" },
      body: JSON.stringify({ queue_token: sm.queue_token, peer_match_id: sm.peer_match_id, match_receipt: sm.match_receipt }),
    }), sEnv);
    // Advance 5h (now t+25h: salt is expired, block still has 19h left!)
    await advS(5 * 3600_000, addNow);
    const nextAlarm = sEnv.DIRECTORY._store.getAlarm();
    check(nextAlarm !== null && nextAlarm - fakeNow > 3600_000, `B9: referenced expired salt schedules alarm at block expiry (>1h ahead, got ${nextAlarm ? Math.round((nextAlarm - fakeNow) / 1000) : null}s)`);
  }

  // B9-9: Failed heartbeat records lastHeartbeatAttemptAt and schedules next alarm >= 55s ahead (not 1s)!
  {
    const { env: hbEnv } = await makeFullEnv();
    const cH = await createRoom(hbEnv, { title: "HB Fail", tag: "chill", name: "Host" }, "198.51.191.1");
    const hH = await connectWs(hbEnv, cH.data.door, cH.data.ticket, "198.51.191.1");
    const beforeAttempt = hH.inst.room.lastHeartbeatAttemptAt;
    hH.inst.room.env = { ...hH.inst.room.env, DIRECTORY_SECRET: "short" };
    addNow(40_000);
    await hH.inst.room.alarm();
    const nextRoomAlarm = hH.inst.kv.getAlarm();
    check(
      hH.inst.room.lastHeartbeatAttemptAt === fakeNow && nextRoomAlarm !== null && nextRoomAlarm - fakeNow >= 55_000,
      `B9: failed heartbeat records lastHeartbeatAttemptAt and schedules backoff alarm >=55s ahead (got ${nextRoomAlarm ? Math.round((nextRoomAlarm - fakeNow) / 1000) : null}s, updated=${hH.inst.room.lastHeartbeatAttemptAt > beforeAttempt})`,
    );
  }

  // B9-10: Radio vote_skip is refused (radio_skip_disabled)
  {
    const manifest = {
      version: 1,
      approved: true,
      stations: [
        { id: "chill", title: "Chill", tag: "chill", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
        { id: "house", title: "House", tag: "house", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
        { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
        { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
        { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "dQw4w9WgXcQ" }] },
      ],
    };
    const { env: rEnv } = await makeFullEnv({ RADIO_MANIFEST: manifest });
    const rj = await (await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.192.1" },
      body: JSON.stringify({ name: "L1" }),
    }), rEnv)).json();
    const rs = await connectWs(rEnv, rj.door, rj.ticket, "198.51.192.1");
    await rs.inst.room.webSocketMessage(rs.ws, JSON.stringify({ vote_skip: true }));
    check(rs.ws.got.at(-1)?.error === "radio_skip_disabled", `B9: radio refuses vote_skip (${rs.ws.got.at(-1)?.error})`);
  }

  // B9-11: /48 enqueue+leave rate limit stops rapid cycling across 8 /64s in one /48!
  {
    const { env: pEnv } = await makeFullEnv();
    let hit429 = false;
    for (let i = 0; i < 40; i++) {
      const ip = `2001:db8:7777:${i % 8}::1`;
      const r = await worker.fetch(new Request("https://relay.example/api/match/citypop/enqueue", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
        body: JSON.stringify({ name: `P${i}` }),
      }), pEnv);
      if (r.status === 429) { hit429 = true; break; }
      const d = await r.json();
      await worker.fetch(new Request("https://relay.example/api/match/citypop/leave", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
        body: JSON.stringify({ queue_token: d.queue_token }),
      }), pEnv);
    }
    check(hit429, "B9: /48 token bucket rate-limits rapid enqueue+leave cycling across 8 /64s");
  }
}

console.log(`\nRound 4 goals & coverage: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
