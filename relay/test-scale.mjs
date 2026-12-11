// Honest end-to-end scale simulation (in-process Node.js simulation — does NOT measure
// live Cloudflare Workers/DO network or isolate limits).
// Drives real PublicRoom + Directory + Matchmaker objects from create/join to close and
// reports exact storage puts, deletes, SQLite writes, alarms, and DO requests.
//   node relay/test-scale.mjs

import { performance } from "node:perf_hooks";
import { makeFullEnv } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { MAX_NOW_BYTES, REACT_BATCH_MS, EMPTY_GRACE_MS } from "./src/public_room.js";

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

function percentile(sorted, p) {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
  return sorted[idx];
}

let fakeNow = 1_700_000_000_000;
Date.now = () => fakeNow;
const addNow = (ms) => { fakeNow += ms; };

console.log("NOTE: In-process Node.js simulation; does not measure live Cloudflare edge/DO network or isolate limits.");

// 1. 100-listener room: real create -> real /join + /ws + ticket auth -> now + batched reactions -> real leave -> alarm wipe!
{
  const { env, counters, advanceRoom } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const cRes = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ title: "Scale Room", tag: "house", name: "Host" }),
  }), env);
  const created = await cRes.json();
  const door = created.door;
  const inst = env.PUBLIC_ROOMS._inst(door);
  // Configure radio tier (cap 500) via real internal config so 100 listeners fit legitimately.
  inst.room.configureTier("radio", 500);
  await inst.room.saveMeta();

  // Connect & authenticate host.
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.1" },
  }), env);
  const hostWs = inst.sockets[0].ws;
  await inst.room.webSocketMessage(hostWs, JSON.stringify({ auth: { ticket: created.ticket } }));

  // Connect & authenticate 100 real listeners through /join + /ws + first-frame ticket auth!
  const listeners = [];
  for (let i = 0; i < 100; i++) {
    const ip = `198.51.${101 + Math.floor(i / 50)}.${(i % 50) + 1}`;
    const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
      body: JSON.stringify({ name: `Listener${i}` }),
    }), env);
    const { ticket } = await jr.json();
    const before = inst.sockets.length;
    await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
    }), env);
    const ws = inst.sockets[before].ws;
    await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket } }));
    listeners.push(ws);
  }
  check(inst.room.authedSockets().length === 101, "100 listeners + host authenticated via real /join + /ws");

  const dispatchMs = [];
  let maxNowBytes = 0;
  for (let round = 0; round < 20; round++) {
    const t0 = performance.now();
    await inst.room.webSocketMessage(hostWs, JSON.stringify({
      now: {
        track: { name: `Track ${round}`, artists: "Artist", yt_id: "dQw4w9WgXcQ", duration_ms: 180_000 },
        start: fakeNow,
        playing: true,
        party: { title: "Scale Party" },
      },
    }));
    dispatchMs.push(performance.now() - t0);
    const nowLen = Buffer.byteLength(JSON.stringify({ now: inst.room.now }), "utf8");
    if (nowLen > maxNowBytes) maxNowBytes = nowLen;

    for (let i = 0; i < 100; i++) {
      await inst.room.webSocketMessage(listeners[i], JSON.stringify({ react: { e: { heart: 1 } } }));
    }
    const tf0 = performance.now();
    addNow(REACT_BATCH_MS);
    inst.room.flushReactions(fakeNow);
    dispatchMs.push(performance.now() - tf0);
  }

  dispatchMs.sort((a, b) => a - b);
  const p50 = percentile(dispatchMs, 50);
  const p99 = percentile(dispatchMs, 99);

  // Disconnect all 100 listeners + host -> empty-room alarm wipes room completely!
  for (const ws of listeners) {
    ws.close(1000);
    await inst.room.webSocketClose(ws);
  }
  hostWs.close(1000);
  await inst.room.webSocketClose(hostWs);
  await advanceRoom(door, EMPTY_GRACE_MS + 100, addNow);

  console.log(
    `100-listener E2E: p50=${p50.toFixed(3)}ms p99=${p99.toFixed(3)}ms maxNowBytes=${maxNowBytes} ` +
    `puts=${counters.puts} deletes=${counters.deletes} alarms=${counters.alarms} sqlWrites=${counters.sqlWrites} doReqs=${counters.doRequests}`,
  );
  check(p99 < 50, `100-listener room p99 dispatch (${p99.toFixed(3)} ms) < 50 ms`);
  check(maxNowBytes <= MAX_NOW_BYTES, `max now payload (${maxNowBytes} B) <= ${MAX_NOW_BYTES} B`);
  check(inst.room.authedSockets().length === 0 && inst.room.unauthSockets().length === 0 && inst.kv.map.size === 0, "0 leaked sockets and 0 storage keys after 100-listener teardown & wipe");
}

// 2. 1,000 rapid 1-on-1 pairings with REAL PublicRoom + Directory bound (honest write/alarm counts!).
{
  const { env, counters } = await makeFullEnv({ MATCH_MAX_QUEUE: "2000", MATCH_MAX_RATE: "10000" });
  const pairLatencies = [];
  const doors = new Set();
  const tickets = new Set();

  for (let i = 0; i < 1000; i++) {
    const ipA = `10.${Math.floor(i / 250)}.${i % 250}.1`;
    const ipB = `10.${Math.floor(i / 250)}.${i % 250}.2`;
    const t0 = performance.now();
    const r1 = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ipA },
      body: JSON.stringify({ name: `A${i}` }),
    }), env);
    const r2 = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ipB },
      body: JSON.stringify({ name: `B${i}` }),
    }), env);
    const d2 = await r2.json();
    pairLatencies.push(performance.now() - t0);
    if (r1.status === 200 && r2.status === 200 && d2.status === "matched") {
      doors.add(d2.door);
      tickets.add(d2.ticket);
    }
  }
  pairLatencies.sort((a, b) => a - b);
  const p50 = percentile(pairLatencies, 50);
  const p99 = percentile(pairLatencies, 99);
  const mmKeys = env.MATCHMAKER._shard("vibe:chill").kv.map.size;
  console.log(
    `1,000 real pairings: p50=${p50.toFixed(3)}ms p99=${p99.toFixed(3)}ms doors=${doors.size} ` +
    `totalPuts=${counters.puts} (${(counters.puts / 1000).toFixed(1)}/pair in PublicRoom) ` +
    `totalAlarms=${counters.alarms} (${(counters.alarms / 1000).toFixed(1)}/pair) ` +
    `matchmakerKeys=${mmKeys} doReqs=${counters.doRequests}`,
  );
  check(doors.size === 1000 && tickets.size === 1000, "1,000 rapid real pairings produced 1,000 unique duet doors & tickets");
  check(mmKeys === 0, "Matchmaker DO itself wrote 0 storage keys (puts occur in each duet PublicRoom)");
  check(p99 < 50, `1,000 rapid real pairings p99 (${p99.toFixed(3)} ms) < 50 ms`);
  check(env.MATCHMAKER._shard("vibe:chill").mm.queue.length === 0, "0 leaked waiters after 1,000 rapid pairings");
}

// 3. Clean shedding under overload (distinct IPs so global circuit breaker trips cleanly).
{
  const { env } = await makeFullEnv({ MATCH_MAX_QUEUE: "50", MATCH_MAX_RATE: "20" });
  let okCount = 0;
  let shedCount = 0;
  let otherCount = 0;
  for (let i = 0; i < 60; i++) {
    const res = await worker.fetch(new Request("https://relay.example/api/match/anything/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": `203.0.113.${i + 1}` },
      body: JSON.stringify({ name: `U${i}` }),
    }), env);
    if (res.status === 200) okCount++;
    else if (res.status === 503 && res.headers.get("retry-after")) shedCount++;
    else otherCount++;
  }
  console.log(`overload shedding: ok=${okCount} shed503=${shedCount} other=${otherCount}`);
  check(okCount === 20 && shedCount === 40 && otherCount === 0, "clean circuit-breaker shedding under overload (503 + Retry-After, 0 failures)");
}

// 4. Full connected duet lifecycle measurement (enqueue -> match -> both connect -> play -> leave -> wipe).
{
  const { env, counters, advanceRoom } = await makeFullEnv();
  const r1 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.120.1" },
    body: JSON.stringify({ name: "A" }),
  }), env)).json();
  const r2 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.120.2" },
    body: JSON.stringify({ name: "B" }),
  }), env)).json();
  const s1 = await (await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.120.1" },
    body: JSON.stringify({ queue_token: r1.queue_token, epoch: r1.epoch }),
  }), env)).json();
  const inst = env.PUBLIC_ROOMS._inst(r2.door);
  await worker.fetch(new Request(`https://relay.example/api/rooms/${r2.door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.120.1" },
  }), env);
  await inst.room.webSocketMessage(inst.sockets[0].ws, JSON.stringify({ auth: { ticket: s1.ticket } }));
  await worker.fetch(new Request(`https://relay.example/api/rooms/${r2.door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.120.2" },
  }), env);
  await inst.room.webSocketMessage(inst.sockets[1].ws, JSON.stringify({ auth: { ticket: r2.ticket } }));
  await inst.room.webSocketMessage(inst.sockets[0].ws, JSON.stringify({
    now: { track: { name: "Duet Song", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }, start: fakeNow, playing: true },
  }));
  inst.sockets[0].ws.close(1000);
  await inst.room.webSocketClose(inst.sockets[0].ws);
  inst.sockets[1].ws.close(1000);
  await inst.room.webSocketClose(inst.sockets[1].ws);
  await advanceRoom(r2.door, EMPTY_GRACE_MS + 100, addNow);
  console.log(`full connected duet E2E: puts=${counters.puts} deletes=${counters.deletes} alarms=${counters.alarms} sqlWrites=${counters.sqlWrites} doReqs=${counters.doRequests}`);
  check(inst.kv.map.size === 0, "full connected duet wipes cleanly to 0 storage keys");
}

console.log(`\nscale: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
