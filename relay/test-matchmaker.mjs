// "Two Strangers, One Aux" Matchmaker tests (no network, deterministic fake clock):
//   node relay/test-matchmaker.mjs

import { makeFullEnv } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import {
  VIBES,
  WAIT_TIMEOUT_MS,
  REPAIR_COOLDOWN_MS,
  CIRCUIT_RETRY_AFTER_S,
} from "./src/matchmaker.js";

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

const HEADERS = (ip) => ({
  "content-type": "application/json",
  Origin: "https://noobify.xyz",
  "CF-Connecting-IP": ip,
});

const enqueue = async (env, vibe, ip, name = "Stranger") => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/enqueue`, {
    method: "POST",
    headers: HEADERS(ip),
    body: JSON.stringify({ name }),
  }), env);
  return { status: res.status, headers: res.headers, data: await res.json() };
};

const status = async (env, vibe, queue_token, epoch = "", ip = "198.51.100.1") => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/status`, {
    method: "POST",
    headers: HEADERS(ip),
    body: JSON.stringify({ queue_token, ...(epoch ? { epoch } : {}) }),
  }), env);
  return { status: res.status, data: await res.json() };
};

const leave = async (env, vibe, queue_token, ip = "198.51.100.1") => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/leave`, {
    method: "POST",
    headers: HEADERS(ip),
    body: JSON.stringify({ queue_token }),
  }), env);
  return { status: res.status, data: await res.json() };
};

const block = async (env, vibe, queue_token, peer_match_id, ip = "198.51.100.1") => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/block`, {
    method: "POST",
    headers: HEADERS(ip),
    body: JSON.stringify({ queue_token, peer_match_id }),
  }), env);
  return { status: res.status, data: await res.json() };
};

// 1. Flag off: 404 parity.
{
  const { env } = await makeFullEnv({ PUBLIC_ROOMS_ENABLED: "0" });
  const r = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", { method: "POST" }), env);
  check(r.status === 404 && (await r.text()) === "noobify listen-along relay\n", "flag off: /api/match/* returns exact 404");
}

// 2. Vibe sharding & validation.
{
  const { env } = await makeFullEnv();
  check(VIBES.length === 7, "all 7 vibes defined");
  const bad = await enqueue(env, "polka", "198.51.100.1");
  check(bad.status === 400 && bad.data.error === "invalid_vibe", "invalid vibe rejected");

  const c1 = await enqueue(env, "chill", "198.51.100.1", "ChillA");
  const h1 = await enqueue(env, "hiphop", "198.51.100.2", "HipA");
  check(c1.data.status === "waiting" && h1.data.status === "waiting", "vibes shard independently");
}

// 3. FIFO pairing, dedicated 2-person duet room, valid tickets, zero matchmaker-own storage writes.
{
  const { env } = await makeFullEnv();
  const a = await enqueue(env, "house", "198.51.100.10", "Alice");
  check(a.data.status === "waiting" && a.data.position === 1, "first waiter enters FIFO queue");

  const b = await enqueue(env, "house", "198.51.100.20", "Bob");
  check(b.data.status === "matched" && b.data.door.startsWith("duet_") && typeof b.data.ticket === "string", "second waiter pairs immediately with duet door & ticket");

  const aPoll = await status(env, "house", a.data.queue_token, a.data.epoch, "198.51.100.10");
  check(aPoll.data.status === "matched" && aPoll.data.door === b.data.door && aPoll.data.ticket !== b.data.ticket, "first waiter receives same duet door and its own distinct ticket");
  check(env.MATCHMAKER._shard("vibe:house").kv.map.size === 0, "zero storage keys written in Matchmaker DO per pairing");

  // Verify both tickets authenticate on the dedicated 2-person PublicRoom.
  const door = b.data.door;
  const inst = env.PUBLIC_ROOMS._inst(door);
  const wsResA = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.10" },
  }), env);
  const wsA = inst.sockets[0].ws;
  await inst.room.webSocketMessage(wsA, JSON.stringify({ auth: { ticket: aPoll.data.ticket } }));

  const wsResB = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.20" },
  }), env);
  const wsB = inst.sockets[1].ws;
  await inst.room.webSocketMessage(wsB, JSON.stringify({ auth: { ticket: b.data.ticket } }));
  check(wsResA.status === 101 && wsResB.status === 101 && wsA.got[0]?.authed && wsB.got[0]?.authed && wsA.got[0]?.tier === "duet", "both matchmaker tickets authenticate on their 2-person duet room");
}

// 4. Same address gets distinct queue_tokens (never pairs with self or leaks victim's token); leave & timeout.
{
  const { env, advanceMm } = await makeFullEnv();
  const first = await enqueue(env, "rock", "198.51.100.30", "Solo");
  const second = await enqueue(env, "rock", "198.51.100.30", "Roommate");
  check(first.data.status === "waiting" && second.data.status === "waiting" && second.data.queue_token !== first.data.queue_token, "same address enqueueing twice gets distinct tokens and never pairs with itself");
  const dupWithTok = await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: HEADERS("198.51.100.30"),
    body: JSON.stringify({ name: "Solo", queue_token: first.data.queue_token }),
  }), env);
  const dupWithTokData = await dupWithTok.json();
  check(dupWithTok.status === 200 && dupWithTokData.status === "waiting" && dupWithTokData.queue_token === first.data.queue_token, "presenting own queue_token refreshes waiting slot");

  const lv = await leave(env, "rock", first.data.queue_token, "198.51.100.30");
  await leave(env, "rock", second.data.queue_token, "198.51.100.30");
  check(lv.data.removed === true, "leaving while queued removes waiter");
  const next = await enqueue(env, "rock", "198.51.100.31", "Other");
  check(next.data.status === "waiting" && next.data.position === 1, "new waiter does not pair with departed user");

  await advanceMm("rock", WAIT_TIMEOUT_MS + 10, addNow);
  const timedOut = await status(env, "rock", next.data.queue_token, next.data.epoch, "198.51.100.31");
  check(timedOut.data.status === "timeout" && timedOut.data.reason === "timeout", "lone waiter times out cleanly");
}

// 5. Anti-repeat cooldown & participant-only cross-vibe blocks.
{
  const { env, advanceMm } = await makeFullEnv();
  const a1 = await enqueue(env, "citypop", "198.51.100.40", "A");
  const m1 = await enqueue(env, "citypop", "198.51.100.41", "B");
  check(m1.data.status === "matched", "initial pair matches");

  // Immediate re-enqueue does NOT pair the same two again.
  const a2 = await enqueue(env, "citypop", "198.51.100.40", "A");
  const repeat = await enqueue(env, "citypop", "198.51.100.41", "B");
  check(repeat.data.status === "waiting", "same two addresses are not paired again immediately");

  // Third user pairs with A (FIFO).
  const m2 = await enqueue(env, "citypop", "198.51.100.42", "C");
  check(m2.data.status === "matched" && m2.data.peer_name === "A", "third user pairs with first eligible waiter in FIFO order");

  await leave(env, "citypop", repeat.data.queue_token, "198.51.100.41");
  await advanceMm("citypop", REPAIR_COOLDOWN_MS + 100, addNow);

  // Participant blocks B using match receipt -> never paired again!
  const blk = await block(env, "citypop", m1.data.queue_token, m1.data.peer_match_id, "198.51.100.41");
  check(blk.status === 200, "match participant records persistent block");
  await enqueue(env, "citypop", "198.51.100.40", "A");
  const blockedAttempt = await enqueue(env, "citypop", "198.51.100.41", "B");
  check(blockedAttempt.data.status === "waiting", "blocked pair is never paired again");
}

// 6. Eviction / redeploy while waiting: client detects epoch mismatch and recovers by rejoining.
{
  const { env } = await makeFullEnv();
  const w1 = await enqueue(env, "phonk", "198.51.100.50", "Waiter");
  check(w1.data.status === "waiting", "waiter queued before eviction");

  env.MATCHMAKER._evict("vibe:phonk");

  const poll = await status(env, "phonk", w1.data.queue_token, w1.data.epoch, "198.51.100.50");
  check(poll.status === 409 && poll.data.error === "matchmaker_restarted" && poll.data.recover === "rejoin", "evicted/redeployed matchmaker signals 409 rejoin");

  const rejoin = await enqueue(env, "phonk", "198.51.100.50", "Waiter");
  check(rejoin.status === 200 && rejoin.data.status === "waiting" && rejoin.data.epoch !== w1.data.epoch, "client recovers cleanly after eviction by rejoining");
}

// 7. Circuit breaker sheds overload with 503 + Retry-After before anything fails.
{
  const { env, advanceMm } = await makeFullEnv({ MATCH_MAX_QUEUE: "2", MATCH_MAX_RATE: "100" });
  // Create a 2-waiter queue where neither can pair with each other (after recent cooldown).
  const w1 = await enqueue(env, "anything", "198.51.100.60", "A");
  const m1 = await enqueue(env, "anything", "198.51.100.61", "B");
  // Re-enqueue both -> both stay waiting because of recent cooldown! Queue depth = 2 == maxQueueDepth.
  const q1 = await enqueue(env, "anything", "198.51.100.60", "A");
  const q2 = await enqueue(env, "anything", "198.51.100.61", "B");
  check(q1.data.status === "waiting" && q2.data.status === "waiting", "queue reaches maxQueueDepth=2");

  const shed = await enqueue(env, "anything", "198.51.100.62", "C");
  check(
    shed.status === 503 &&
      shed.data.error === "matchmaker_busy" &&
      Number(shed.headers.get("retry-after")) === CIRCUIT_RETRY_AFTER_S,
    "circuit breaker sheds overload with 503 and Retry-After",
  );

  await leave(env, "anything", q1.data.queue_token, "198.51.100.60");
  await leave(env, "anything", q2.data.queue_token, "198.51.100.61");
  await advanceMm("anything", CIRCUIT_RETRY_AFTER_S * 1000 + 10, addNow);
  const okAfter = await enqueue(env, "anything", "198.51.100.62", "C");
  check(okAfter.status === 200 && okAfter.data.status === "waiting", "circuit breaker recovers after Retry-After window");
}

console.log(`\nmatchmaker: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
