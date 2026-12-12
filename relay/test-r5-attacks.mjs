// Round 5 Audit Attack Reproductions:
// Written & run FIRST on 22422a3 to confirm every Round 5 blocker & follow-up reproduces,
// then kept as permanent regression tests that MUST PASS after Round 5 fixes.
//   node relay/test-r5-attacks.mjs

import { makeFullEnv, TEST_OWNER_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { containsSlur } from "./src/moderation.js";
import { validateTrack } from "./src/public_room.js";
import { randomToken } from "./src/auth_utils.js";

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

let fakeNow = 1_800_000_000_000;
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
// R5-B1: Match status/leave/block rate-limit bypass with fresh random tokens!
// =========================================================================
{
  const { env } = await makeFullEnv({
    MATCH_STATUS: makeWindowLimiter(120),
    MATCH_STATUS_IP: makeWindowLimiter(5),
    MATCH_ENQUEUE: makeWindowLimiter(60),
    MATCH_BLOCK_IP: makeWindowLimiter(5),
  });
  const ip = "203.0.113.10";

  let st429 = 0;
  for (let i = 0; i < 10; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
      body: JSON.stringify({ queue_token: randomToken(32) }),
    }), env);
    if (r.status === 429) st429++;
  }
  check(st429 >= 5, `R5-B1a: /status with fresh random tokens is still IP rate-limited (429s=${st429})`);

  let lv429 = 0;
  for (let i = 0; i < 10; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/leave", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.11" },
      body: JSON.stringify({ queue_token: randomToken(32) }),
    }), env);
    if (r.status === 429) lv429++;
  }
  check(lv429 >= 5, `R5-B1b: /leave with fresh random tokens is still IP rate-limited (429s=${lv429})`);

  let blk429 = 0;
  for (let i = 0; i < 10; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.12" },
      body: JSON.stringify({ queue_token: randomToken(32), peer_match_id: "peer12345678", match_receipt: randomToken(32) }),
    }), env);
    if (r.status === 429) blk429++;
  }
  check(blk429 >= 5, `R5-B1c: /block with fresh random tokens is still IP rate-limited (429s=${blk429})`);
}

// =========================================================================
// R5-B2: 30 people at one address can chat AND 1 spammer cannot silence a housemate!
// =========================================================================
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const sharedIp = "203.0.113.20";
  const cr = await createRoom(env, { title: "Chat 30", tag: "chill", name: "Host", cap: 50 }, "198.51.100.1");
  const host = await connectWs(env, cr.data.door, cr.data.ticket, "198.51.100.1");

  const members = [];
  for (let i = 0; i < 30; i++) {
    const jr = await joinRoom(env, cr.data.door, { name: `U${i}` }, sharedIp);
    const s = await connectWs(env, cr.data.door, jr.data.ticket, sharedIp);
    members.push(s);
  }

  // All 30 say 1 line at once -> ALL 30 must be delivered!
  const before = host.ws.got.filter((m) => m.chat).length;
  for (let i = 0; i < 30; i++) {
    await members[i].inst.room.webSocketMessage(members[i].ws, JSON.stringify({ chat: { text: `hello ${i}` } }));
  }
  const delivered30 = host.ws.got.filter((m) => m.chat).length - before;
  check(delivered30 === 30, `R5-B2a: 30 people at one IP saying 1 line at once all deliver (${delivered30}/30)`);

  // 1 spammer + 1 housemate: spammer sends 20 frames -> housemate can STILL send 3 lines!
  const c2 = await createRoom(env, { title: "House Chat", tag: "chill", name: "Host" }, "198.51.100.2");
  const h2 = await connectWs(env, c2.data.door, c2.data.ticket, "198.51.100.2");
  const jSpam = await joinRoom(env, c2.data.door, { name: "Spammer" }, "203.0.113.21");
  const sSpam = await connectWs(env, c2.data.door, jSpam.data.ticket, "203.0.113.21");
  const jMate = await joinRoom(env, c2.data.door, { name: "Housemate" }, "203.0.113.21");
  const sMate = await connectWs(env, c2.data.door, jMate.data.ticket, "203.0.113.21");
  for (let i = 0; i < 20; i++) {
    await sSpam.inst.room.webSocketMessage(sSpam.ws, JSON.stringify({ chat: { text: `spam ${i}` } }));
  }
  const beforeMate = h2.ws.got.filter((m) => m.chat?.name === "Housemate").length;
  for (let i = 0; i < 3; i++) {
    await sMate.inst.room.webSocketMessage(sMate.ws, JSON.stringify({ chat: { text: `hi ${i}` } }));
  }
  const mateDelivered = h2.ws.got.filter((m) => m.chat?.name === "Housemate").length - beforeMate;
  check(mateDelivered === 3, `R5-B2b: spammer cannot silence housemate at same IP (mate delivered ${mateDelivered}/3)`);
}

// =========================================================================
// R5-B3: One /48 cannot fill a 50-seat room, 500-seat radio, or 128 pending slots!
// =========================================================================
{
  const { env } = await makeFullEnv();
  const cr = await createRoom(env, { title: "Room 50", tag: "chill", name: "Host", cap: 50 }, "198.51.100.1");

  // 2 /64s in one /48 trying to take 49 seats -> capped at 32 for the whole /48!
  let seated48 = 0;
  for (let i = 0; i < 45; i++) {
    const ip = `2001:db8:cafe:${i % 2}::1`;
    const jr = await joinRoom(env, cr.data.door, { name: `S${i}` }, ip);
    if (jr.status === 200) {
      const s = await connectWs(env, cr.data.door, jr.data.ticket, ip);
      if (s.ws?.got[0]?.authed) seated48++;
    }
  }
  check(seated48 <= 32, `R5-B3a: 2 /64s in one /48 capped at <=32 seats in 50-seat room (seated ${seated48})`);

  // 4 /64s in one /48 opening 36 silent sockets each (144) must NOT hit 128 room cap or lock out honest user!
  const cr2 = await createRoom(env, { title: "Pending 48", tag: "chill", name: "Host", cap: 50 }, "198.51.100.1");
  let pendingAccepted = 0;
  for (let sub = 0; sub < 4; sub++) {
    for (let j = 0; j < 36; j++) {
      const r = await worker.fetch(new Request(`https://relay.example/api/rooms/${cr2.data.door}/ws`, {
        headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": `2001:db8:beef:${sub}::1` },
      }), env);
      if (r.status === 101) pendingAccepted++;
    }
  }
  const honestWs = await worker.fetch(new Request(`https://relay.example/api/rooms/${cr2.data.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.99" },
  }), env);
  check(pendingAccepted <= 36 && honestWs.status === 101, `R5-B3b: 4 /64s in one /48 capped at <=36 pending sockets & honest user connects (pending=${pendingAccepted}, honest=${honestWs.status})`);
}

// =========================================================================
// R5-B4: Unused salt erased ~2 min after last receipt expires (not 24h!)
// =========================================================================
{
  const { env, advanceDir, advanceRoom } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.41" },
    body: JSON.stringify({ name: "A" }),
  }), env);
  const bRes = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.42" },
    body: JSON.stringify({ name: "B" }),
  }), env);
  const duetDoor = (await bRes.json()).door;
  // Nobody joins: the duet room closes on its own (its alarm), which also frees its salt pin.
  for (let i = 0; i < 4; i++) await advanceRoom(duetDoor, 5 * 60_000, addNow);
  // Past 33 minutes (30m receipt TTL + 2m salt grace + 1m margin): NO block made -> BOTH receipts AND unused salt erased!
  await advanceDir(13 * 60_000, addNow);
  const dir = env.DIRECTORY._obj();
  dir.ensureSchema();
  const rcCnt = Number(dir.sql.exec("SELECT COUNT(*) AS c FROM match_receipts").toArray()[0].c);
  const sCnt = Number(dir.sql.exec("SELECT COUNT(*) AS c FROM match_block_salts").toArray()[0].c);
  check(rcCnt === 0 && sCnt === 0, `R5-B4: unused salt erased ~2 min after 30m receipt expires (receipts=${rcCnt}, salts=${sCnt})`);
}

// =========================================================================
// R5 Follow-ups: Doo Wop / Spaz / Dago Red + 5 slurs, quiet room kill-list, empty radio cap
// =========================================================================
{
  for (const [name, artists] of [
    ["Doo Wop (That Thing)", "Lauryn Hill"],
    ["Spaz", "N.E.R.D."],
    ["Dago Red", "The Red Devils"],
  ]) {
    const v = validateTrack({ name, artists, duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" });
    check(v.ok, `R5-FU1: real music allowed ("${name}" — ${artists}) (err=${v.error || "none"})`);
  }

  const d = (b) => Buffer.from(b, "base64").toString("utf8");
  check(containsSlur(d("c2FuZG5pZ2dlcg==")), "R5-FU1b: compound slur 1 caught");
  check(containsSlur(d("bi5pZ2dlcg==")), "R5-FU1c: dotted split slur caught");
  check(containsSlur(d("ZmFnZ290cnk=")), "R5-FU1d: -ry suffixed slur caught");
  check(containsSlur(d("ZGFya2ll")), "R5-FU1e: -ie slur variant caught");
  check(containsSlur(d("c3BpY2s=")), "R5-FU1f: -ck slur variant caught");

  // Quiet unlisted room open > 2.1h still receives chat kill fan-out!
  const { env: qEnv, advanceRoom, advanceDir } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const cQ = await createRoom(qEnv, { title: "Quiet", tag: "chill", name: "Host", listed: false }, "198.51.100.51");
  const hQ = await connectWs(qEnv, cQ.data.door, cQ.data.ticket, "198.51.100.51");
  // Advance 2h 15m in 30m steps (running room & directory alarms), then trigger Directory pruneStale via GET /api/rooms
  for (let step = 0; step < 5; step++) {
    await advanceRoom(cQ.data.door, 27 * 60_000, addNow);
    await advanceDir(1, addNow);
  }
  await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum", { headers: { "CF-Connecting-IP": "198.51.100.52" } }), qEnv);
  const killRes = await (await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
    body: JSON.stringify({ disabled: true }),
  }), qEnv)).json();
  check(killRes.notified_rooms >= 1, `R5-FU2: quiet unlisted room open >2.1h still receives chat kill fan-out (notified=${killRes.notified_rooms})`);

  // Empty radio station hits 10-min hard cap despite periodic join every 25s!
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
  const { env: rEnv, advanceRoom: advRad } = await makeFullEnv({ RADIO_MANIFEST: manifest });
  let wipedBy10m = false;
  for (let i = 0; i < 25; i++) {
    await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": `198.51.210.${(i % 250) + 1}` },
      body: JSON.stringify({ name: `G${i}` }),
    }), rEnv);
    await advRad("radio_chill_0001", 25_000, addNow);
    const inst = rEnv.PUBLIC_ROOMS._inst("radio_chill_0001");
    if (inst && (await inst.state.storage.list()).size === 0) {
      wipedBy10m = true;
      break;
    }
  }
  const radInst = rEnv.PUBLIC_ROOMS._inst("radio_chill_0001");
  const radKeys = (await radInst.state.storage.list()).size;
  check(wipedBy10m && radKeys === 0, `R5-FU3: empty radio station hits 10-min hard cap despite periodic joins (wipedBy10m=${wipedBy10m}, storage keys=${radKeys})`);

  // R5-FU4: Owner approve lifts permanent owner removal (delist -> approve -> room visible again)
  {
    const { env: oEnv } = await makeFullEnv();
    const cr = await createRoom(oEnv, { title: "Lift Delist", tag: "chill", name: "Host" }, "198.51.100.60");
    const h = await connectWs(oEnv, cr.data.door, cr.data.ticket, "198.51.100.60");
    await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
      method: "POST",
      headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
      body: JSON.stringify({ door: cr.data.door, action: "delist" }),
    }), oEnv);
    const l1 = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum", { headers: { "CF-Connecting-IP": "198.51.100.61" } }), oEnv)).json();
    await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
      method: "POST",
      headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
      body: JSON.stringify({ door: cr.data.door, action: "approve" }),
    }), oEnv);
    addNow(40_000);
    await h.inst.room.heartbeatDirectory(fakeNow, true);
    const l2 = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=fresh", { headers: { "CF-Connecting-IP": "198.51.100.62" } }), oEnv)).json();
    check(!l1.rooms.some((r) => r.door === cr.data.door) && l2.rooms.some((r) => r.door === cr.data.door), "R5-FU4: owner approve lifts permanent removal and restores room to lobby");
  }

  // R5-FU5: Heartbeat failure counting escalates backoff (60s -> 120s)
  {
    const { env: hbEnv } = await makeFullEnv();
    const cr = await createRoom(hbEnv, { title: "HB Count", tag: "chill", name: "Host" }, "198.51.100.63");
    const h = await connectWs(hbEnv, cr.data.door, cr.data.ticket, "198.51.100.63");
    h.inst.room.env = { ...h.inst.room.env, DIRECTORY_SECRET: "short" };
    await h.inst.room.heartbeatDirectory(fakeNow + 40_000, true);
    const first = h.inst.room._nextHeartbeatIntervalMs();
    await h.inst.room.heartbeatDirectory(fakeNow + 110_000, true);
    const second = h.inst.room._nextHeartbeatIntervalMs();
    check(first === 60_000 && second === 120_000, `R5-FU5: heartbeat failure counting escalates backoff (${first}ms -> ${second}ms)`);
  }

  // R5-FU6: Leaving during a failed receipt does NOT re-insert the leaver into the queue!
  {
    const { env: lvEnv } = await makeFullEnv();
    const p1 = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.70" },
      body: JSON.stringify({ name: "Leaver" }),
    }), lvEnv)).json();
    const dirObj = lvEnv.DIRECTORY.get(lvEnv.DIRECTORY.idFromName("global"));
    const origFetch = dirObj.fetch.bind(dirObj);
    let release;
    const gate = new Promise((r) => { release = r; });
    let hit = false;
    let reached;
    const reachedP = new Promise((r) => { reached = r; });
    lvEnv.DIRECTORY.get = () => ({
      fetch: async (req) => {
        if (!hit && new URL(req.url).pathname === "/internal/match-receipt") {
          hit = true;
          reached();
          await gate;
          return new Response("boom", { status: 500 });
        }
        return origFetch(req);
      },
    });
    const p2P = worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.71" },
      body: JSON.stringify({ name: "Other" }),
    }), lvEnv);
    await reachedP;
    await worker.fetch(new Request("https://relay.example/api/match/rock/leave", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.70" },
      body: JSON.stringify({ queue_token: p1.queue_token }),
    }), lvEnv);
    release();
    await p2P;
    const st = await (await worker.fetch(new Request("https://relay.example/api/match/rock/status", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.70" },
      body: JSON.stringify({ queue_token: p1.queue_token }),
    }), lvEnv)).json();
    check(st.status === "not_queued", `R5-FU6: leaving during failed receipt does not re-insert leaver (status=${st.status})`);
  }

  // R5-FU7: Empty-room 10-min hard cap survives PublicRoom DO eviction/restart!
  {
    const { env: evEnv, advanceRoom: advEv } = await makeFullEnv();
    const cr = await createRoom(evEnv, { title: "Evict Cap", tag: "chill", name: "Host" }, "198.51.100.80");
    for (let i = 0; i < 15; i++) {
      await joinRoom(evEnv, cr.data.door, { name: `E${i}` }, `198.51.220.${i + 1}`);
      await advEv(cr.data.door, 25_000, addNow);
    }
    evEnv.PUBLIC_ROOMS._evict(cr.data.door);
    for (let i = 15; i < 30; i++) {
      await joinRoom(evEnv, cr.data.door, { name: `E${i}` }, `198.51.220.${i + 1}`);
      await advEv(cr.data.door, 25_000, addNow);
    }
    const keys = (await evEnv.PUBLIC_ROOMS._inst(cr.data.door).state.storage.list()).size;
    check(keys === 0, `R5-FU7: empty-room 10-min hard cap survives DO eviction (storage keys=${keys})`);
  }

  // R5-FU8: Every single required limiter missing returns 503 on /api/rooms; ROOMS_CREATE does NOT burn OPENS!
  {
    const { REQUIRED_V060_LIMITERS, signInternalAuth } = await import("./src/auth_utils.js");
    const { env: baseEnv } = await makeFullEnv();
    let all503 = true;
    for (const name of REQUIRED_V060_LIMITERS) {
      const e = { ...baseEnv };
      delete e[name];
      const r = await worker.fetch(new Request("https://relay.example/api/rooms", { headers: { "CF-Connecting-IP": "198.51.100.85" } }), e);
      if (r.status !== 503) all503 = false;
    }
    check(all503, `R5-FU8a: deleting each of ${REQUIRED_V060_LIMITERS.length} required limiters returns 503`);

    // Public room creation uses ROOMS_CREATE, never touching OPENS!
    let opensCalled = 0;
    const { env: crEnv } = await makeFullEnv({
      OPENS: { async limit() { opensCalled++; return { success: false }; } },
    });
    const crRes = await createRoom(crEnv, { title: "Separate Limiter", tag: "chill", name: "Host" }, "198.51.100.86");
    check(crRes.status === 201 && opensCalled === 0, `R5-FU8b: /api/rooms/create uses ROOMS_CREATE and never touches OPENS (status=${crRes.status}, opensCalled=${opensCalled})`);

    // Receipt naming an already-erased salt returns 409 salt_expired!
    const dir = baseEnv.DIRECTORY.get(baseEnv.DIRECTORY.idFromName("global"));
    const raw = JSON.stringify({ my_hash: "aa", peer_hash: "bb", peer_match_id: "peer12345678", salt_id: 99999 });
    const sig = await signInternalAuth(baseEnv.DIRECTORY_SECRET, "match-block", "receipt", raw, fakeNow);
    const badSaltRes = await dir.fetch(new Request("https://directory/internal/match-receipt", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
    check(badSaltRes.status === 409, `R5-FU8c: /internal/match-receipt refuses erased salt_id with 409 (got ${badSaltRes.status})`);
  }
}

console.log(`\nRound 5 attacks: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
