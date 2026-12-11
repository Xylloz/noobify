// Round 2 Audit Attack Reproductions (run BEFORE fixes on f0d5c0c to prove each attack
// succeeds, then kept as permanent regression tests that MUST PASS after fixes!).
// Drives real Worker fetch handler, real routes, real DOs, and frequent eviction.
//   nice -n 19 node relay/test-r2-attacks.mjs

import { makeFullEnv, TEST_OWNER_SECRET, TEST_DIR_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { signInternalAuth } from "./src/auth_utils.js";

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

async function joinRoom(env, door, body = {}, ip = "198.51.100.2", extra = {}) {
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip, ...extra },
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
// R2-B1: Double IP normalization causes bans to hit unrelated strangers (.105)
// =========================================================================
{
  const { env } = await makeFullEnv();
  const c = await createRoom(env, { title: "B1 Room", name: "Host" }, "198.51.100.1");
  const door = c.data.door;
  const host = await connectWs(env, door, c.data.ticket, "198.51.100.1");

  const j1 = await joinRoom(env, door, { name: "BadUser" }, "203.0.113.105");
  const u1 = await connectWs(env, door, j1.data.ticket, "203.0.113.105");
  const badId = u1.ws.got[0].self.id;

  const j2 = await joinRoom(env, door, { name: "Innocent" }, "8.8.9.105");
  const u2 = await connectWs(env, door, j2.data.ticket, "8.8.9.105");

  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "ban", targetId: badId } }));
  check(u1.ws.readyState === 3, "R2-B1: banned 203.0.113.105 is disconnected");
  check(u2.ws.readyState === 1, "R2-B1: innocent stranger 8.8.9.105 is NOT kicked when 203.0.113.105 is banned");

  const j3 = await joinRoom(env, door, { name: "Stranger3" }, "77.1.2.105");
  check(j3.status === 200, "R2-B1: innocent stranger 77.1.2.105 is NOT blocked by 203.0.113.105 ban");
}

// =========================================================================
// R2-B2: Duet non-owner bypassing skip rule via now replace / pause / steal ownership
// =========================================================================
{
  const { env } = await makeFullEnv();
  const e1 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ name: "A" }),
  }), env)).json();
  const e2 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.20" },
    body: JSON.stringify({ name: "B" }),
  }), env)).json();
  const s1 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ queue_token: e1.queue_token, epoch: e1.epoch }),
  }), env)).json();

  const a = await connectWs(env, e2.door, s1.ticket, "198.51.100.10");
  const b = await connectWs(env, e2.door, e2.ticket, "198.51.100.20");

  // A plays a song.
  await a.inst.room.webSocketMessage(a.ws, JSON.stringify({
    now: { track: { name: "A Song", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }, start: fakeNow, playing: true },
  }));
  const aId = a.ws.got[0].self.id;

  // B tries to replace A's song alone -> MUST BE REFUSED!
  await b.inst.room.webSocketMessage(b.ws, JSON.stringify({
    now: { track: { name: "B Hijack", duration_ms: 180_000, yt_id: "abcdefghijk" }, start: fakeNow, playing: true },
  }));
  check(a.inst.room.now?.track?.name === "A Song" && a.inst.room.now?.by === aId, "R2-B2: B cannot replace A's playing song alone in duet");

  // B tries to pause A's song alone -> MUST BE REFUSED!
  await b.inst.room.webSocketMessage(b.ws, JSON.stringify({
    now: { track: { name: "A Song", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }, start: fakeNow, playing: false },
  }));
  check(a.inst.room.now?.playing === true && a.inst.room.now?.by === aId, "R2-B2: B cannot pause A's playing song or steal ownership in duet");
}

// =========================================================================
// R2-B3: Queue token handed to neighbor at same IP
// =========================================================================
{
  const { env } = await makeFullEnv();
  const victim = await (await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.50" },
    body: JSON.stringify({ name: "Victim" }),
  }), env)).json();

  const neighborRes = await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.50" },
    body: JSON.stringify({ name: "Neighbor" }),
  }), env);
  const neighbor = await neighborRes.json();
  check(neighbor.queue_token !== victim.queue_token && neighborRes.status === 200, "R2-B3: neighbor at same IP gets its own distinct queue_token (never victim's)");
}

// =========================================================================
// R2-B4: Blocks lost on Matchmaker eviction & 31-candidate 413/503 DoS
// =========================================================================
{
  const { env } = await makeFullEnv();
  const r1 = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.61" },
    body: JSON.stringify({ name: "A" }),
  }), env)).json();
  const r2 = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.62" },
    body: JSON.stringify({ name: "B" }),
  }), env)).json();

  // Evict Matchmaker DO BEFORE B calls /block!
  env.MATCHMAKER._evict("vibe:rock");

  const blk = await worker.fetch(new Request("https://relay.example/api/match/rock/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.62" },
    body: JSON.stringify({ queue_token: r2.queue_token, peer_match_id: r2.peer_match_id, match_receipt: r2.match_receipt }),
  }), env);
  check(blk.status === 200, "R2-B4a: /block succeeds even after Matchmaker DO eviction via signed match_receipt");

  // 31 queued candidates in Matchmaker must NOT cause 413/503 on block check!
  const { env: env31 } = await makeFullEnv({ MATCH_MAX_QUEUE: "100", MATCH_MAX_RATE: "200" });
  const sh = env31.MATCHMAKER._shard("vibe:phonk") || (env31.MATCHMAKER.get("vibe:phonk"), env31.MATCHMAKER._shard("vibe:phonk"));
  // Seed 31 waiters directly on queue to simulate 31 candidates.
  for (let i = 0; i < 31; i++) {
    sh.mm.queue.push({
      queueToken: `tok_${String(i).padStart(28, "0")}`,
      ipHash: `${String(i).padStart(64, "a")}`,
      saltId: 1,
      hashesBySalt: { 1: `${String(i).padStart(64, "a")}` },
      name: `W${i}`,
      enqueuedAt: fakeNow,
      expiresAt: fakeNow + 30_000,
    });
  }
  const newcomer = await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.99" },
    body: JSON.stringify({ name: "Newcomer" }),
  }), env31);
  check(newcomer.status === 200, "R2-B4b: 31 queued candidates do NOT trigger 413/503 DoS on block check");
}

// =========================================================================
// R2-B5: Playing room vanishes from lobby after 65 s (missing periodic heartbeat alarm)
// =========================================================================
{
  const { env, advanceRoom, advanceDir } = await makeFullEnv();
  const c = await createRoom(env, { title: "Long Play", tag: "chill", name: "Host" }, "198.51.100.1");
  const h = await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");
  const j = await joinRoom(env, c.data.door, { name: "L1" }, "198.51.100.2");
  await connectWs(env, c.data.door, j.data.ticket, "198.51.100.2");
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({
    now: { track: { name: "Long Track", duration_ms: 300_000 }, start: fakeNow, playing: true },
  }));

  // Advance 65 s in two 35 s steps firing room alarms -> playing room MUST stay listed!
  await advanceRoom(c.data.door, 35_000, addNow);
  await advanceRoom(c.data.door, 30_000, addNow);
  await advanceDir(0, addNow);
  const list = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(list.rooms.some((r) => r.door === c.data.door), "R2-B5: playing room stays listed past 65 s via periodic 30 s heartbeat alarm");
}

// =========================================================================
// R2-B6: Radio station dies permanently after emptying once
// =========================================================================
{
  const manifest = {
    version: 1,
    approved: true,
    stations: [
      { id: "chill", title: "Chill", tag: "chill", tracks: [{ name: "T1", artists: "A", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "house", title: "House", tag: "house", tracks: [{ name: "T2", artists: "A", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T3", artists: "A", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T4", artists: "A", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T5", artists: "A", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }] },
    ],
  };
  const { env, advanceRoom } = await makeFullEnv({ RADIO_MANIFEST: manifest });
  const r1 = await (await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ name: "L1" }),
  }), env)).json();
  const ws1 = await connectWs(env, r1.door, r1.ticket, "198.51.100.1");
  ws1.ws.close(1000);
  await ws1.inst.room.webSocketClose(ws1.ws);
  await advanceRoom(r1.door, 40_000, addNow);

  // Next listener joins after station emptied -> MUST succeed (200, not 410!) and get live now!
  const r2Res = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.2" },
    body: JSON.stringify({ name: "L2" }),
  }), env);
  const r2 = await r2Res.json();
  check(r2Res.status === 200 && typeof r2.ticket === "string", "R2-B6: radio station recovers cleanly after emptying (not stuck at 410)");
  if (r2Res.status === 200) {
    const ws2 = await connectWs(env, r2.door, r2.ticket, "198.51.100.2");
    check(ws2.ws?.got[0]?.now?.track?.name === "T1", "R2-B6: radio WebSocket welcome includes live scheduled now");
  } else {
    check(false, "R2-B6: radio WebSocket welcome includes live scheduled now");
  }
}

// =========================================================================
// R2-B7: Word filter misses suffixes/plurals and /create skips host name filter
// =========================================================================
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const badHost = await createRoom(env, { title: "Clean", name: "fucking_troll" }, "198.51.100.1");
  check(badHost.status === 400, "R2-B7: /create filters host name including suffixed profanity");
  const badPlural = await createRoom(env, { title: "bitches", name: "Host" }, "198.51.100.1");
  check(badPlural.status === 400, "R2-B7: word filter catches plural/suffixed forms");
}

// =========================================================================
// R2-B8: Owner chat kill switch is NOT instant (5 s cache) & fails open when DIRECTORY unbound
// =========================================================================
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const c = await createRoom(env, { title: "Kill Test", name: "Host" }, "198.51.100.1");
  const h = await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");
  // Prime chat (before kill).
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: "hi" } }));
  check(h.ws.got.at(-1)?.chat?.text === "hi", "R2-B8: chat works before kill");

  // Owner flips kill switch -> next message 1 ms later (NO 5 s wait!) MUST be blocked!
  await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ disabled: true }),
  }), env);
  addNow(1);
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: "1ms after kill" } }));
  check(h.ws.got.at(-1)?.error === "chat_disabled", "R2-B8: chat kill switch stops chat IMMEDIATELY (0 ms window, no 5 s cache)");

  // Unbound DIRECTORY fails closed (chat off)!
  const origDir = env.DIRECTORY;
  env.DIRECTORY = undefined;
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: "unbound dir" } }));
  check(h.ws.got.at(-1)?.error === "chat_disabled", "R2-B8: unbound DIRECTORY fails closed (chat off)");
  env.DIRECTORY = origDir;
}

// =========================================================================
// R2-B9: Three /64s in same /48 home prefix delist room for 24 h
// =========================================================================
{
  const { env } = await makeFullEnv();
  const c = await createRoom(env, { title: "IPv6 Report", tag: "chill", name: "Host" }, "198.51.100.1");
  const h = await connectWs(env, c.data.door, c.data.ticket, "198.51.100.1");
  // Three different /64s inside the SAME /48 home prefix (2001:db8:abcd::/48)!
  const ips = ["2001:db8:abcd:0001::1", "2001:db8:abcd:0002::1", "2001:db8:abcd:0003::1"];
  const sockets = [];
  for (let i = 0; i < 3; i++) {
    const j = await joinRoom(env, c.data.door, { name: `R${i}` }, ips[i]);
    sockets.push(await connectWs(env, c.data.door, j.data.ticket, ips[i]));
  }
  addNow(31_000);
  for (const s of sockets) {
    await h.inst.room.webSocketMessage(s.ws, JSON.stringify({ report: { reason: "spam" } }));
  }
  const list = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(list.rooms.some((r) => r.door === c.data.door), "R2-B9: three /64s in one /48 home prefix count as 1 report and cannot hide room");
}

// =========================================================================
// R2-B10: Cache busting via ?offset=N and ?tag=tN
// =========================================================================
{
  const entries = new Map();
  let hits = 0;
  globalThis.caches = {
    default: {
      match: async (req) => {
        const k = typeof req === "string" ? req : req.url;
        if (!entries.has(k)) return undefined;
        hits++;
        return entries.get(k).clone();
      },
      put: async (req, res) => {
        entries.set(typeof req === "string" ? req : req.url, res.clone());
      },
    },
  };
  const { env } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/rooms?tag=unknown_bust_1&offset=999999"), env);
  await worker.fetch(new Request("https://relay.example/api/rooms?tag=unknown_bust_2&offset=888888"), env);
  check(hits >= 1, "R2-B10: unknown tags and huge offsets normalize to same cache key");
  delete globalThis.caches;
}

// =========================================================================
// Additional Round 2 Decisions & Advisories
// =========================================================================
{
  const { env } = await makeFullEnv({ OWNER_SECRET: TEST_DIR_SECRET });
  const sameSec = await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_DIR_SECRET}` },
    body: JSON.stringify({ disabled: true }),
  }), env);
  check(sameSec.status === 503, "R2-Adv: OWNER_SECRET === DIRECTORY_SECRET is refused (503)");
}

// 24h block TTL, rotating salt erasure, and re-block MUST NOT extend expiry!
{
  const { env, advanceDir } = await makeFullEnv();
  const r1 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.81" },
    body: JSON.stringify({ name: "X" }),
  }), env)).json();
  const r2 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.82" },
    body: JSON.stringify({ name: "Y" }),
  }), env)).json();

  const b1 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.82" },
    body: JSON.stringify({ queue_token: r2.queue_token, peer_match_id: r2.peer_match_id, match_receipt: r2.match_receipt }),
  }), env)).json();

  // Advance 10 minutes (within 30m receipt window) and re-block -> expiry MUST NOT be extended!
  addNow(10 * 60_000);
  const b2 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.82" },
    body: JSON.stringify({ queue_token: r2.queue_token, peer_match_id: r2.peer_match_id, match_receipt: r2.match_receipt }),
  }), env)).json();
  check(b2.expires_at === b1.expires_at && b2.extended === false, "R2-Dec: re-blocking does NOT extend expiry");

  // Advance past 24h -> BOTH match_blocks rows AND expired salt row are erased!
  await advanceDir(24 * 3600_000, addNow);
  const dir = env.DIRECTORY._obj();
  const blockRows = dir.sql.exec("SELECT COUNT(*) AS c FROM match_blocks").toArray()[0].c;
  const saltRows = dir.sql.exec("SELECT COUNT(*) AS c FROM match_block_salts").toArray()[0].c;
  check(blockRows === 0 && saltRows === 0, "R2-Dec: after 24h TTL + alarm, both match_blocks rows and rotated salt are erased");
}

// Missing chat_killed row fails closed; no raw IP in WS attachment; owner room-review route!
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1", _leaveChatRowMissing: true });
  const c = await createRoom(env, { title: "Missing Row", tag: "chill", name: "Host" }, "198.51.100.1");
  const inst = env.PUBLIC_ROOMS._inst(c.data.door);
  await worker.fetch(new Request(`https://relay.example/api/rooms/${c.data.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "203.0.113.42" },
  }), env);
  const rawAtt = inst.sockets[0].ws.kept || "";
  check(!rawAtt.includes("203.0.113.42"), "R2-Dec: raw IP NEVER touches WebSocket attachment pre-auth");
  await inst.room.webSocketMessage(inst.sockets[0].ws, JSON.stringify({ auth: { ticket: c.data.ticket } }));
  check(!(inst.sockets[0].ws.kept || "").includes("203.0.113.42"), "R2-Dec: raw IP NEVER touches WebSocket attachment post-auth");

  await inst.room.webSocketMessage(inst.sockets[0].ws, JSON.stringify({ chat: { text: "missing row" } }));
  check(inst.sockets[0].ws.got.at(-1)?.error === "chat_disabled", "R2-Dec: missing chat_killed row in Directory fails closed");

  // Owner room-review route: 3 distinct IPs hide room -> owner approves -> room returns -> owner delists -> hidden!
  const reps = [];
  for (let i = 0; i < 3; i++) {
    const j = await joinRoom(env, c.data.door, { name: `Rep${i}` }, `198.51.102.${i + 1}`);
    reps.push(await connectWs(env, c.data.door, j.data.ticket, `198.51.102.${i + 1}`));
  }
  addNow(31_000);
  for (const r of reps) {
    await inst.room.webSocketMessage(r.ws, JSON.stringify({ report: { reason: "test" } }));
  }
  const hiddenList = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(!hiddenList.rooms.some((r) => r.door === c.data.door), "R2-Dec: 3 unique reports hide room pending owner review");

  const approveRes = await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ door: c.data.door, action: "approve" }),
  }), env);
  const approvedList = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(approveRes.status === 200 && approvedList.rooms.some((r) => r.door === c.data.door), "R2-Dec: owner approve restores hidden room to lobby");

  // track.uri rejects https:evil.example; now.start rejects 1e300; banned socket ignores frames!
  await inst.room.webSocketMessage(inst.sockets[0].ws, JSON.stringify({
    now: { track: { name: "Bad URI", uri: "https:evil.example" }, start: fakeNow, playing: true },
  }));
  check(inst.sockets[0].ws.got.at(-1)?.error === "invalid_uri", "R2-Adv: track.uri rejects https: scheme");

  await inst.room.webSocketMessage(inst.sockets[0].ws, JSON.stringify({
    now: { track: { name: "Bad Start" }, start: 1e300, playing: true },
  }));
  check(inst.sockets[0].ws.got.at(-1)?.error === "invalid_start", "R2-Adv: unbounded now.start (1e300) rejected");

  // Ban rep[0] and verify subsequent frame sent directly to handler is ignored!
  const rep0Id = reps[0].ws.got[0].self.id;
  await inst.room.webSocketMessage(inst.sockets[0].ws, JSON.stringify({ mod: { action: "ban", targetId: rep0Id } }));
  const gotBefore = reps[0].ws.got.length;
  await inst.room.webSocketMessage(reps[0].ws, JSON.stringify({ roster_sync: { last_seq: 0 } }));
  check(reps[0].ws.got.length === gotBefore, "R2-Adv: banned socket's subsequent frames are ignored");
}

console.log(`\nr2-attacks: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
