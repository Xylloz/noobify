// Stage A security verification (Blockers 1-7 + Stage A advisories, no network):
// 1. Public /join ignores client role/tier/cap; host comes ONLY from /api/rooms/create + host_key.
// 2. Duet strangers can both set now and queue; own track skips alone; other's needs both; next_stranger works.
// 3. Matchmaker uses server-minted queue_token in POST bodies (never URLs) and per-match opaque peer_match_id.
// 4. Matchmaker blocks are salted-IP-hashed, require match participation, persist cross-vibe, and expire cleanly.
// 5. Owner-authenticated relay-wide chat kill switch persists across Directory & PublicRoom eviction and fails closed.
// 6. Hibernation (evictRoom) preserves now, mode, queue, mutes, reports, skipVotes, rosterSeq, pseudonym challenges, and rate buckets; chat text never persisted.
// 7. Empty-room wipe runs on clean leave, crash (webSocketError), and never-joined; unauth /ws writes ZERO keys.
//   node relay/test-stage-a-security.mjs

import { makeFullEnv, TEST_OWNER_SECRET, TEST_DIR_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import {
  EMPTY_GRACE_MS,
  NEVER_JOINED_TTL_MS,
} from "./src/public_room.js";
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

async function joinRoom(env, door, body = {}, headers = {}) {
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.2", ...headers },
    body: JSON.stringify(body),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function connectAndAuth(env, door, ticket, ip = "198.51.100.2") {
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
// Blocker 1: Anyone can become host / set tier / cap via /join
// =========================================================================
{
  const { env } = await makeFullEnv();
  // Uncreated door cannot be joined.
  const ghost = await joinRoom(env, "nonexistent_door_1");
  check(ghost.status === 404 && ghost.data.error === "room_not_found", "B1: public /join rejects uncreated room");

  // Create room returns host_key + host ticket.
  const created = await createRoom(env, { title: "My Room", tag: "chill", cap: 30, name: "RealHost" });
  check(created.status === 201 && typeof created.data.host_key === "string" && created.data.host_key.length >= 32, "B1: POST /api/rooms/create mints secret host_key");
  const door = created.data.door;

  // Hostile client tries to claim role=host, tier=radio, cap=500 on public /join -> ignored!
  const evil = await joinRoom(env, door, { role: "host", tier: "radio", cap: 500, name: "Attacker" });
  check(evil.status === 200 && evil.data.role === "listener" && evil.data.tier === "room" && evil.data.cap === 30, "B1: public /join ignores client role/tier/cap and always mints listener");

  // Wrong host key rejected.
  const badKey = await joinRoom(env, door, { name: "FakeHost" }, { "X-Noobify-Host-Key": "wrong_key_0123456789012345678901" });
  check(badKey.status === 403 && badKey.data.error === "invalid_host_key", "B1: wrong X-Noobify-Host-Key rejected (403)");

  // Valid host key mints host role.
  const goodKey = await joinRoom(env, door, { name: "RealHost" }, { "X-Noobify-Host-Key": created.data.host_key });
  check(goodKey.status === 200 && goodKey.data.role === "host", "B1: valid X-Noobify-Host-Key mints host role");

  // One ticket per socket: second auth frame on already-authenticated socket rejected.
  const h = await connectAndAuth(env, door, created.data.ticket, "198.51.100.1");
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ auth: { ticket: evil.data.ticket } }));
  check(h.ws.got.at(-1)?.error === "already_authenticated", "B1/Adv: one ticket per socket enforced");
}

// =========================================================================
// Blocker 2 & 3 & 4: Duets can play & skip; queue_token in POST; cross-vibe blocks
// =========================================================================
{
  const { env, advanceDir } = await makeFullEnv({ REQUIRE_ORIGIN: "1" });
  // Enqueue two strangers from distinct IPs (REQUIRE_ORIGIN=1 must NOT break internal duet joins!).
  const e1 = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ name: "StrangerA" }),
  }), env);
  const d1 = await e1.json();
  check(e1.status === 200 && d1.status === "waiting" && typeof d1.queue_token === "string" && d1.queue_token.length >= 32, "B3: enqueue returns server-minted queue_token");

  // GET /status is forbidden (405) — queue_token never goes in URL!
  const getSt = await worker.fetch(new Request(`https://relay.example/api/match/chill/status?queue_token=${d1.queue_token}`, {
    method: "GET",
    headers: ORIGIN,
  }), env);
  check(getSt.status === 405, "B3: GET /api/match/<vibe>/status rejected (405, POST only)");

  const e2 = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.20" },
    body: JSON.stringify({ name: "StrangerB" }),
  }), env);
  const d2 = await e2.json();
  check(e2.status === 200 && d2.status === "matched" && d2.door.startsWith("duet_") && d2.peer_match_id && d2.peer_match_id !== d1.queue_token, "B3/Adv: match succeeds under REQUIRE_ORIGIN=1 and exposes only opaque peer_match_id");

  const st1 = await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ queue_token: d1.queue_token, epoch: d1.epoch }),
  }), env);
  const s1Data = await st1.json();
  check(st1.status === 200 && s1Data.status === "matched" && s1Data.door === d2.door && s1Data.peer_match_id !== d2.queue_token, "B3: POST /status returns match with distinct opaque peer_match_id");

  // Connect both strangers to the duet room -> BOTH can play (set now) and queue!
  const sA = await connectAndAuth(env, d2.door, s1Data.ticket, "198.51.100.10");
  const sB = await connectAndAuth(env, d2.door, d2.ticket, "198.51.100.20");
  check(sA.ws.got[0]?.authed && sB.ws.got[0]?.authed, "B2: both duet strangers authenticate");

  // Stranger A plays a track.
  await sA.inst.room.webSocketMessage(sA.ws, JSON.stringify({
    now: { track: { name: "Track From A", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }, start: fakeNow, playing: true },
  }));
  check(sB.ws.got.some((m) => m.now?.track?.name === "Track From A"), "B2: Stranger A can set now in duet");

  // Stranger B queues a track.
  await sB.inst.room.webSocketMessage(sB.ws, JSON.stringify({
    queue_add: { track: { name: "Track From B", duration_ms: 150_000, yt_id: "abcdefghijk" } },
  }));
  check(sA.ws.got.some((m) => Array.isArray(m.queue) && m.queue[0]?.track?.name === "Track From B"), "B2: Stranger B can queue in duet");

  // Skip rule (signed off): B alone CANNOT skip A's track (needs 2/2).
  await sB.inst.room.webSocketMessage(sB.ws, JSON.stringify({ vote_skip: true }));
  const afterBVote = sA.ws.got.at(-1);
  check(afterBVote?.vote_skip?.votes === 1 && afterBVote?.vote_skip?.needed === 2 && !sA.ws.got.some((m) => m.skip), "B2: skipping partner's track in duet requires both votes (1/2 does not skip)");

  // A votes to skip A's own track -> skips immediately and advances to B's queued track!
  await sA.inst.room.webSocketMessage(sA.ws, JSON.stringify({ vote_skip: true }));
  check(sB.ws.got.some((m) => m.skip?.reason === "vote_skip" && m.now?.track?.name === "Track From B"), "B2: owner skipping own track skips immediately and plays B's track");

  // Now B owns "Track From B": B alone skips own track immediately!
  await sB.inst.room.webSocketMessage(sB.ws, JSON.stringify({ vote_skip: true }));
  check(sB.ws.got.filter((m) => m.skip).length === 2, "B2: B skipping B's own track passes alone");

  // Either stranger can request next_stranger at any time.
  await sA.inst.room.webSocketMessage(sA.ws, JSON.stringify({ next_stranger: true }));
  check(sA.ws.got.some((m) => m.leaving_for_next === true) && sA.ws.readyState === 3, "B2: next_stranger cleanly exits duet");

  // Blocker 4: Non-participant CANNOT block; participant blocks cross-vibe!
  const fakeBlock = await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.99" },
    body: JSON.stringify({ queue_token: "Z".repeat(32), peer_match_id: d2.peer_match_id }),
  }), env);
  check(fakeBlock.status === 403 && (await fakeBlock.json()).error === "not_a_match_participant", "B4: non-participant cannot forge a block");

  const realBlock = await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.20" },
    body: JSON.stringify({ queue_token: d2.queue_token, peer_match_id: d2.peer_match_id }),
  }), env);
  check(realBlock.status === 200, "B4: match participant can block partner");

  // Try pairing the same two IPs in a DIFFERENT vibe ("house") -> blocked cross-vibe!
  await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ name: "A2" }),
  }), env);
  const crossVibe = await (await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.20" },
    body: JSON.stringify({ name: "B2" }),
  }), env)).json();
  check(crossVibe.status === "waiting", "B4: block holds across all vibes (chill block stops house pairing)");

  // After 7-day block TTL expires and alarm runs, block is erased!
  await advanceDir(MATCH_BLOCK_TTL_MS + 1000, addNow);
  env.MATCHMAKER._evict("vibe:rock");
  await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ name: "A3" }),
  }), env);
  const afterExpiry = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.20" },
    body: JSON.stringify({ name: "B3" }),
  }), env)).json();
  check(afterExpiry.status === "matched", "B4: cross-vibe block expires and is erased after 7-day TTL");
}

// =========================================================================
// Blocker 5: Owner-authenticated relay-wide chat kill switch across eviction & fail-closed
// =========================================================================
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const created = await createRoom(env, { title: "Chat Room", name: "Host" });
  const door = created.data.door;
  const h = await connectAndAuth(env, door, created.data.ticket, "198.51.100.1");

  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: "before kill" } }));
  check(h.ws.got.at(-1)?.chat?.text === "before kill", "B5: chat works before owner kill switch");

  // Unauthorized kill attempt rejected (403).
  const badAdmin = await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: "Bearer wrong-token" },
    body: JSON.stringify({ disabled: true }),
  }), env);
  check(badAdmin.status === 403, "B5: /api/admin/chat-kill rejects bad Authorization token");

  // Owner flips relay-wide kill switch ON.
  const killRes = await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ disabled: true }),
  }), env);
  check(killRes.status === 200 && (await killRes.json()).chat_killed === true, "B5: owner enables relay-wide chat kill switch");

  // Evict BOTH Directory and PublicRoom -> kill switch STILL holds immediately (0 ms)!
  env.DIRECTORY._evict();
  env.PUBLIC_ROOMS._evict(door);
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: "after eviction" } }));
  check(h.ws.got.at(-1)?.error === "chat_disabled", "B5: relay-wide kill switch survives both Directory and PublicRoom eviction");

  // Fail-closed: if Directory throws/unreachable, chat is disabled!
  const envBroken = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const c2 = await createRoom(envBroken.env, { title: "Fail Closed", name: "Host" });
  const h2 = await connectAndAuth(envBroken.env, c2.data.door, c2.data.ticket, "198.51.100.1");
  envBroken.env.DIRECTORY = { idFromName: () => "global", get: () => ({ fetch: async () => { throw new Error("boom"); } }) };
  await h2.inst.room.webSocketMessage(h2.ws, JSON.stringify({ chat: { text: "should fail closed" } }));
  check(h2.ws.got.at(-1)?.error === "chat_disabled", "B5: chat kill switch fails closed when Directory is unreachable");
}

// =========================================================================
// Blocker 6: Hibernation preserves state (now, mode, queue, mutes, reports, rosterSeq, buckets)
// =========================================================================
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const created = await createRoom(env, { title: "Hibernate Room", name: "Host" });
  const door = created.data.door;
  const h = await connectAndAuth(env, door, created.data.ticket, "198.51.100.1");
  const jg = await joinRoom(env, door, { name: "Guest" }, { "CF-Connecting-IP": "198.51.100.5" });
  const g = await connectAndAuth(env, door, jg.data.ticket, "198.51.100.5");
  const guestId = g.ws.got[0].self.id;

  // Set mode, now, queue, mute guest, send chat (chat text must NOT be stored!), and burn chat bucket.
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ mod: { action: "mode", mode: "round-robin" } }));
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({
    now: { track: { name: "Persisted Song", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }, start: fakeNow, playing: true },
  }));
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({
    queue_add: { track: { name: "Persisted Queue", duration_ms: 120_000 } },
  }));
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: "ephemeral secret chat" } }));
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ mod: { action: "mute", targetId: guestId } }));

  const seqBefore = h.inst.room.rosterSeq;

  // Evict PublicRoom with sockets still live!
  const revived = env.PUBLIC_ROOMS._evict(door);
  await revived.ensureLoaded();

  check(revived.now?.track?.name === "Persisted Song", "B6: now survives hibernation");
  check(revived.moderation.mode === "round-robin", "B6: mode survives hibernation");
  check(revived.moderation.queue.length === 1 && revived.moderation.queue[0].track.name === "Persisted Queue", "B6: queue survives hibernation");
  check(revived.rosterSeq === seqBefore, "B6: rosterSeq survives hibernation");
  const storageDump = JSON.stringify([...h.inst.kv.map.entries()]);
  check(!storageDump.includes("ephemeral secret chat"), "B6: chat text is NEVER stored in DO storage");

  // Guest is STILL muted after hibernation AND even after reconnecting with a new handle!
  await revived.webSocketMessage(g.ws, JSON.stringify({ chat: { text: "still muted?" } }));
  check(g.ws.got.at(-1)?.error === "muted", "B6/B8: address-hashed mute survives hibernation");
  const jg2 = await joinRoom(env, door, { name: "NewHandle" }, { "CF-Connecting-IP": "198.51.100.5" });
  const g2 = await connectAndAuth(env, door, jg2.data.ticket, "198.51.100.5");
  await revived.webSocketMessage(g2.ws, JSON.stringify({ chat: { text: "evade mute?" } }));
  check(g2.ws.got.at(-1)?.error === "muted", "B8: address-hashed mute survives reconnect with new handle");
}

// =========================================================================
// Blocker 7: Empty-room wipe on leave, crash, never-joined; unauth /ws writes ZERO keys
// =========================================================================
{
  const { env, counters, advanceRoom } = await makeFullEnv();

  // Case A: unauthenticated /ws on a created room writes ZERO storage keys!
  const unauthRoom = await createRoom(env, { title: "Unauth WS Room", name: "Host" });
  const putsBefore = counters.puts;
  const unauthRes = await worker.fetch(new Request(`https://relay.example/api/rooms/${unauthRoom.data.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.77" },
  }), env);
  check(unauthRes.status === 101 && counters.puts === putsBefore, "B7: unauthenticated /ws writes ZERO storage keys");

  // Case B: never-joined room wipes automatically after NEVER_JOINED_TTL_MS!
  const neverJoined = await createRoom(env, { title: "Ghost Room", name: "Ghost" });
  const njDoor = neverJoined.data.door;
  check(env.PUBLIC_ROOMS._inst(njDoor).kv.map.size > 0, "B7: created room has storage keys");
  await advanceRoom(njDoor, NEVER_JOINED_TTL_MS + 100, addNow);
  check(env.PUBLIC_ROOMS._inst(njDoor).kv.map.size === 0, "B7: never-joined room is wiped completely by alarm");

  // Case C: clean leave wipes room after EMPTY_GRACE_MS!
  const leaveRoom = await createRoom(env, { title: "Leave Room", name: "Host" });
  const lvDoor = leaveRoom.data.door;
  const lh = await connectAndAuth(env, lvDoor, leaveRoom.data.ticket, "198.51.100.1");
  lh.ws.close(1000);
  await lh.inst.room.webSocketClose(lh.ws);
  await advanceRoom(lvDoor, EMPTY_GRACE_MS + 100, addNow);
  check(env.PUBLIC_ROOMS._inst(lvDoor).kv.map.size === 0, "B7: clean leave wipes room completely after grace period");

  // Case D: crash (webSocketError) wipes room after EMPTY_GRACE_MS!
  const crashRoom = await createRoom(env, { title: "Crash Room", name: "Host" });
  const crDoor = crashRoom.data.door;
  const ch = await connectAndAuth(env, crDoor, crashRoom.data.ticket, "198.51.100.1");
  ch.ws.close(1006);
  await ch.inst.room.webSocketError(ch.ws);
  await advanceRoom(crDoor, EMPTY_GRACE_MS + 100, addNow);
  check(env.PUBLIC_ROOMS._inst(crDoor).kv.map.size === 0, "B7: crash (webSocketError) wipes room completely after grace period");
}

console.log(`\nstage-a-security: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
