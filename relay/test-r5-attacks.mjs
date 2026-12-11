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
  const { env, advanceDir } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.41" },
    body: JSON.stringify({ name: "A" }),
  }), env);
  await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.42" },
    body: JSON.stringify({ name: "B" }),
  }), env);
  // Advance 33 minutes (30m receipt TTL + 2m salt grace + 1m margin): NO block made -> BOTH receipts AND unused salt erased!
  await advanceDir(33 * 60_000, addNow);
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
  // Advance 2h 15m in 30m steps (running room & directory alarms)
  for (let step = 0; step < 5; step++) {
    await advanceRoom(cQ.data.door, 27 * 60_000, addNow);
    await advanceDir(1, addNow);
  }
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
  for (let i = 0; i < 30; i++) {
    await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": `198.51.210.${(i % 250) + 1}` },
      body: JSON.stringify({ name: `G${i}` }),
    }), rEnv);
    await advRad("radio_chill_0001", 25_000, addNow);
  }
  const radInst = rEnv.PUBLIC_ROOMS._inst("radio_chill_0001");
  const radKeys = (await radInst.state.storage.list()).size;
  check(radKeys === 0, `R5-FU3: empty radio station hits 10-min hard cap despite periodic joins (storage keys=${radKeys})`);
}

console.log(`\nRound 5 attacks: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
