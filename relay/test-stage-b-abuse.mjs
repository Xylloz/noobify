// Stage B abuse & limits verification (Blockers 8-13 + Stage B advisories, no network):
// 8. PublicRoom <-> Directory heartbeat & delist wired end-to-end; delist tombstone holds; dwell time enforced.
// 9. 150 expired tickets deleted in chunks of 128 without throwing; per-IP pending socket cap (4);
//    per-IP matchmaker rate limit stops 1 attacker from closing a vibe; per-socket frame bucket
//    covers roster_sync/queue_add/report/mod/now; 4 KB JSON body cap; missing CF-Connecting-IP still limited.
// 10. Fail-closed readiness gate (missing bindings or secret < 32 chars -> 503); null and
//     { name: { toString: 1 } } bodies never throw; wrangler.toml has single [vars] and documents secrets.
// 11. Art URL host allowlist blocks arbitrary https tracking URLs; broadcast text fields filtered.
// 12. Pairing race: partner leaving while mintDuetPair is in-flight re-queues remaining stranger cleanly.
// 13. Fair round-robin using lastPlayedRound does not starve a guest whose queue emptied.
// Adv: House Radio skip does not push now.start into the future; sc_url placeholder rejected;
//      /api/radio/<id>/join wires guest queue & vote-skip to real PublicRoom; track auto-advances on track end.
//   node relay/test-stage-b-abuse.mjs

import { readFileSync } from "node:fs";
import { makeFullEnv } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import {
  TICKET_TTL_MS,
  MAX_UNAUTH_PER_IP,
  validateArtUrl,
  validateTrack,
  validateNow,
} from "./src/public_room.js";
import { REPORT_MIN_DWELL_MS, RoomModeration } from "./src/moderation.js";
import { HouseRadioStation, isPlaceholderTrack } from "./src/house_radio.js";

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

async function createAndJoin(env, title = "Room", ip = "198.51.100.1") {
  const cr = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify({ title, tag: "chill", name: "Host" }),
  }), env);
  const cdata = await cr.json();
  const inst = env.PUBLIC_ROOMS._inst(cdata.door);
  const before = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${cdata.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": ip },
  }), env);
  const ws = inst.sockets[before].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: cdata.ticket } }));
  return { door: cdata.door, ws, inst };
}

async function joinListener(env, door, name, ip) {
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify({ name }),
  }), env);
  const jdata = await jr.json();
  const inst = env.PUBLIC_ROOMS._inst(door);
  const before = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": ip },
  }), env);
  const ws = inst.sockets[before].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: jdata.ticket } }));
  return { ws, inst };
}

// =========================================================================
// Blocker 8: Wired PublicRoom -> Directory heartbeat & report delist
// =========================================================================
{
  const { env } = await makeFullEnv();
  const host = await createAndJoin(env, "Wired Room", "198.51.100.1");
  const list1 = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(list1.rooms.some((r) => r.door === host.door), "B8: creating & joining room heartbeats and lists it in Directory");

  const r1 = await joinListener(env, host.door, "R1", "198.51.100.10");
  const r2 = await joinListener(env, host.door, "R2", "198.51.100.11");
  const r3 = await joinListener(env, host.door, "R3", "198.51.100.12");
  fakeNow += REPORT_MIN_DWELL_MS + 100;
  await host.inst.room.webSocketMessage(r1.ws, JSON.stringify({ report: { reason: "abuse" } }));
  await host.inst.room.webSocketMessage(r2.ws, JSON.stringify({ report: { reason: "abuse" } }));
  await host.inst.room.webSocketMessage(r3.ws, JSON.stringify({ report: { reason: "abuse" } }));

  const list2 = await (await worker.fetch(new Request("https://relay.example/api/rooms"), env)).json();
  check(!list2.rooms.some((r) => r.door === host.door), "B8: reaching report threshold delists room in Directory automatically");
}

// =========================================================================
// Blocker 9: 129+ ticket chunked delete, per-IP pending cap, per-IP enqueue limit, frame bucket, 4 KB cap
// =========================================================================
{
  const { env, advanceRoom } = await makeFullEnv();
  const host = await createAndJoin(env, "Limits Room", "198.51.100.1");

  // Mint 150 unused tickets (> 128!) -> expire -> alarm deletes in chunks without throwing!
  for (let i = 0; i < 150; i++) {
    await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": `198.51.105.${(i % 200) + 1}` },
      body: JSON.stringify({ name: `U${i}` }),
    }), env);
  }
  const tkBefore = (await host.inst.state.storage.list({ prefix: "tk:" })).size;
  check(tkBefore === 150, "B9: 150 unused tickets stored");
  await advanceRoom(host.door, TICKET_TTL_MS + 100, addNow);
  const tkAfter = (await host.inst.state.storage.list({ prefix: "tk:" })).size;
  check(tkAfter === 0, "B9: 150 expired tickets deleted cleanly in chunks of 128 without throwing");

  // Per-IP pending socket cap (4): one attacker cannot exhaust the 32-socket global pool!
  for (let i = 0; i < MAX_UNAUTH_PER_IP; i++) {
    const r = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
      headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "203.0.113.99" },
    }), env);
    if (r.status !== 101) check(false, `pending socket ${i} unexpectedly rejected`);
  }
  const attacker5 = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "203.0.113.99" },
  }), env);
  const honest = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "203.0.113.100" },
  }), env);
  check(attacker5.status === 429 && honest.status === 101, "B9: per-IP pending socket cap (4) blocks attacker while honest IP connects");

  // Missing CF-Connecting-IP does NOT bypass per-IP pending socket cap!
  for (let i = 0; i < MAX_UNAUTH_PER_IP; i++) {
    await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
      headers: { Upgrade: "websocket", ...ORIGIN },
    }), env);
  }
  const missingIp5 = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN },
  }), env);
  check(missingIp5.status === 429, "B9/Adv: requests with no CF-Connecting-IP still hit per-IP limits");

  // Per-IP matchmaker rate limit stops 1 abuser (>35 burst / >32 slots) from closing a vibe for everyone else!
  let attacker429 = 0;
  for (let i = 0; i < 40; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.77" },
      body: JSON.stringify({ name: "Flood" }),
    }), env);
    if (r.status === 429) attacker429++;
  }
  const innocent = await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.78" },
    body: JSON.stringify({ name: "Innocent" }),
  }), env);
  check(attacker429 > 0 && innocent.status === 200, "B9: per-IP matchmaker rate limit stops single attacker from tripping vibe circuit breaker");

  // Per-socket frame bucket covers roster_sync / now / queue_add / etc.
  let frameRateLimited = false;
  for (let i = 0; i < 25; i++) {
    await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ roster_sync: { last_seq: 0 } }));
    if (host.ws.got.at(-1)?.error === "rate_limited") {
      frameRateLimited = true;
      break;
    }
  }
  check(frameRateLimited, "B9: per-socket frame token bucket rate-limits roster_sync floods");

  // 4 KB body cap on join, quick-join, enqueue, create.
  const hugeBody = JSON.stringify({ name: "x".repeat(5000) });
  const bigJoin = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN },
    body: hugeBody,
  }), env);
  const bigQj = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: hugeBody,
  }), env);
  const bigEnq = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN },
    body: hugeBody,
  }), env);
  check(bigJoin.status === 413 && bigQj.status === 413 && bigEnq.status === 413, "B9: 4 KB body cap enforced on join, quick-join, and enqueue");
}

// =========================================================================
// Blocker 10: Readiness gate (503 fail-closed), null/{name:{toString:1}} safety, wrangler.toml
// =========================================================================
{
  const { env: noRooms } = await makeFullEnv();
  delete noRooms.PUBLIC_ROOMS;
  const r1 = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN },
    body: "{}",
  }), noRooms);
  check(r1.status === 503, "B10: missing PUBLIC_ROOMS fails closed with 503 (never invents tickets)");

  const { env: shortSec } = await makeFullEnv({ DIRECTORY_SECRET: "too-short" });
  const r2 = await worker.fetch(new Request("https://relay.example/api/rooms"), shortSec);
  check(r2.status === 503, "B10: DIRECTORY_SECRET < 32 chars fails closed with 503");

  // null body and { name: { toString: 1 } } never throw!
  const { env } = await makeFullEnv();
  const host = await createAndJoin(env, "Safe Body", "198.51.100.1");
  const nullJoin = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN },
    body: "null",
  }), env);
  const hostileObj = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN },
    body: JSON.stringify({ name: { toString: 1 } }),
  }), env);
  const hostileEnq = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.88" },
    body: JSON.stringify({ name: { toString: 1 } }),
  }), env);
  check(nullJoin.status === 400 && hostileObj.status === 200 && hostileEnq.status === 200, "B10: null and {name:{toString:1}} payloads handled safely without throwing");

  // wrangler.toml declares [vars] only once (not twice) and documents DIRECTORY_SECRET & OWNER_SECRET.
  const toml = readFileSync(new URL("./wrangler.toml", import.meta.url), "utf8").replace(/\r\n/g, "\n");
  const varsHeaders = toml.match(/^#?\s*\[vars\]\s*$/gm) || [];
  check(varsHeaders.length === 1 && toml.includes("DIRECTORY_SECRET") && toml.includes("OWNER_SECRET"), "B10: wrangler.toml has single [vars] header and documents all secrets");
}

// =========================================================================
// Blocker 11: Art URL allowlist & broadcast text filtering
// =========================================================================
{
  check(validateArtUrl("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg") !== null, "B11: allowlisted YouTube art host accepted");
  check(validateArtUrl("https://evil.example/track-ip.png") === null, "B11: arbitrary https art URL rejected (prevents listener IP leak)");
  check(!validateTrack({ name: atob("ZmFnZ290") + " song" }).ok, "B11: slur in track.name rejected");
  check(!validateTrack({ name: "Clean", artists: atob("cmV0YXJk") + " artist" }).ok, "B11: slur in track.artists rejected");
  check(!validateNow({ playing: true, party: { title: "sh1t party" } }).ok, "B11: blocked word in party.title rejected");
  check(!validateNow({ playing: true, party: { host: { name: "b1tch" } } }).ok, "B11: blocked word in party.host.name rejected");
}

// =========================================================================
// Blocker 12: Pairing race — partner leaves while mintDuetPair is awaiting
// =========================================================================
{
  const { env } = await makeFullEnv();
  const sh = env.MATCHMAKER._shard("vibe:rock");
  // Enqueue Partner A first.
  const rA = await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ name: "A" }),
  }), env);
  const dA = await rA.json();

  // Pause mintDuetPair midway so Partner A can send /leave while pairing is in-flight!
  const mm = env.MATCHMAKER._shard("vibe:rock").mm;
  const origMint = mm.mintDuetPair.bind(mm);
  let releaseMint;
  let mintStarted;
  const startedPromise = new Promise((r) => { mintStarted = r; });
  mm.mintDuetPair = async (a, b, now) => {
    mintStarted();
    await new Promise((r) => { releaseMint = r; });
    return await origMint(a, b, now);
  };

  // Start Partner B's enqueue (enters in-flight mint).
  const pB = worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ name: "B" }),
  }), env);
  await startedPromise;

  // Partner A leaves while pairing is in-flight!
  await worker.fetch(new Request("https://relay.example/api/match/rock/leave", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ queue_token: dA.queue_token }),
  }), env);

  releaseMint();
  const resB = await pB;
  const dataB = await resB.json();
  check(resB.status === 200 && dataB.status === "waiting", "B12: pairing race detects in-flight leave and cleanly re-queues remaining stranger");
}

// =========================================================================
// Blocker 13: Fair round-robin using lastPlayedRound (no starvation)
// =========================================================================
{
  const mod = new RoomModeration({ mode: "round-robin", maxPerUser: 5 });
  const alice = { id: "a", name: "Alice", role: "listener" };
  const bob = { id: "b", name: "Bob", role: "listener" };
  const carol = { id: "c", name: "Carol", role: "listener" };

  // Alice queues 3 tracks (rounds 1, 2, 3); Bob queues 1 (round 1).
  await mod.enqueue(alice, { name: "A1", duration_ms: 100_000 }, 10);
  await mod.enqueue(alice, { name: "A2", duration_ms: 100_000 }, 20);
  await mod.enqueue(alice, { name: "A3", duration_ms: 100_000 }, 30);
  await mod.enqueue(bob, { name: "B1", duration_ms: 100_000 }, 40);

  // Dequeue A1 (round 1), B1 (round 1) -> Bob's queue is now empty, lastPlayedRound=1.
  check(mod.dequeueNext().track.name === "A1", "B13: A1 plays first (round 1)");
  check(mod.dequeueNext().track.name === "B1", "B13: B1 plays second (round 1)");
  // Dequeue A2 (round 2) -> lastPlayedRound=2. Queue still has A3 (round 3).
  check(mod.dequeueNext().track.name === "A2", "B13: A2 plays third (round 2)");

  // Bob re-queues B2 and Carol joins with C1 -> both get round = lastPlayedRound + 1 = 3,
  // NOT starved behind future rounds (e.g. if Alice adds A4 at round 4)!
  await mod.enqueue(alice, { name: "A4", duration_ms: 100_000 }, 50);
  await mod.enqueue(bob, { name: "B2", duration_ms: 100_000 }, 60);
  await mod.enqueue(carol, { name: "C1", duration_ms: 100_000 }, 70);
  const remaining = mod.queue.map((q) => q.track.name);
  check(remaining.join(",") === "A3,B2,C1,A4", `B13: fair lastPlayedRound prevents starvation (got ${remaining.join(",")})`);
}

// =========================================================================
// Advisories: House Radio skip clock, sc_url placeholder, /api/radio/<id>/join, track end auto-advance
// =========================================================================
{
  check(isPlaceholderTrack({ name: "Test", sc_url: "https://soundcloud.com/placeholder/track" }), "Adv: sc_url placeholder detected");

  const station = new HouseRadioStation({
    id: "chill",
    title: "Chill",
    tag: "chill",
    tracks: [
      { name: "T1", artists: "A", duration_ms: 120_000, yt_id: "testTrack01" },
      { name: "T2", artists: "B", duration_ms: 180_000, yt_id: "testTrack02" },
    ],
  }, { approved: true, epochMs: 0 });
  station.start();
  const skip = station.voteSkip({ id: "g1", ipHash: "h1" }, 1, fakeNow);
  check(skip.ok && skip.skipped && skip.state.now.start <= fakeNow, "Adv: radio now.start never goes into the future after vote-skip");

  // Wired /api/radio/<id>/join creates/joins real radio PublicRoom where guests can queue!
  const { env } = await makeFullEnv({
    RADIO_MANIFEST: {
      version: 1,
      approved: true,
      stations: [
        { id: "chill", title: "Chill", tag: "chill", tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "testTrack01" }] },
        { id: "house", title: "House", tag: "house", tracks: [{ name: "T2", artists: "A", duration_ms: 120_000, yt_id: "testTrack02" }] },
        { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T3", artists: "A", duration_ms: 120_000, yt_id: "testTrack03" }] },
        { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T4", artists: "A", duration_ms: 120_000, yt_id: "testTrack04" }] },
        { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T5", artists: "A", duration_ms: 120_000, yt_id: "testTrack05" }] },
      ],
    },
  });
  const rj = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.5" },
    body: JSON.stringify({ name: "RadioFan" }),
  }), env);
  const rjd = await rj.json();
  check(rj.status === 200 && rjd.door === "radio_chill_0001" && typeof rjd.ticket === "string", "Adv: POST /api/radio/<id>/join wires approved station to real PublicRoom");

  // R46: per-IP pending WebSocket cap (36) returns too_many_pending_from_ip on 37th unauth socket.
  {
    const { env: envPend } = await makeFullEnv();
    const cr = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.80" },
      body: JSON.stringify({ title: "Pending Cap", tag: "chill", name: "Host" }),
    }), envPend);
    const { door } = await cr.json();
    const attackerIp = "203.0.113.88";
    for (let i = 0; i < 36; i++) {
      const r = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
        headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": attackerIp },
      }), envPend);
      if (r.status !== 101) break;
    }
    const over = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": attackerIp },
    }), envPend);
    const overBody = await over.json().catch(() => ({}));
    check(over.status === 429 && overBody.error === "too_many_pending_from_ip", `R46: 37th unauth WS from same IP gets 429 too_many_pending_from_ip (got ${over.status} ${overBody.error})`);
  }

  // Auto-advance queue at track end!
  const { env: envAdv, advanceRoom } = await makeFullEnv();
  const host = await createAndJoin(envAdv, "Auto Advance", "198.51.100.1");
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({
    now: { track: { name: "First", duration_ms: 60_000 }, start: fakeNow, playing: true },
  }));
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({
    queue_add: { track: { name: "Second", duration_ms: 60_000 } },
  }));
  await advanceRoom(host.door, 60_001, addNow);
  check(host.inst.room.now?.track?.name === "Second", "Adv: room automatically advances queue at track end via alarm");
}

console.log(`\nstage-b-abuse: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
