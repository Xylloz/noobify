// Scale simulation (in-process Node simulation — does NOT measure live Cloudflare Workers/DO):
// 1. 100-listener room: join, now broadcasts, reaction bursts (500 ms batched), disconnects.
//    Verifies p99 dispatch < 50 ms, no now > 7.6 KB overflow, 0 leaked sockets.
// 2. 1,000 rapid 1-on-1 matchmaker pairings (2,000 strangers), zero DB writes, p99 < 50 ms.
// 3. Overload shedding: clean 503 + Retry-After with 0 errors and 0 leaked entries.
//   node relay/test-scale.mjs

import { performance } from "node:perf_hooks";

class FakeSocket {
  constructor() {
    this.gotCount = 0;
    this.lastByteLen = 0;
    this.readyState = 1;
    this.kept = null;
  }
  send(s) {
    if (this.readyState !== 1) throw new Error("closed");
    this.gotCount++;
    this.lastByteLen = Buffer.byteLength(s, "utf8");
  }
  close(code = 1000) {
    this.readyState = 3;
    this.code = code;
  }
  serializeAttachment(v) {
    this.kept = JSON.stringify(v);
  }
  deserializeAttachment() {
    return this.kept ? JSON.parse(this.kept) : null;
  }
}

globalThis.WebSocketPair = class {
  constructor() {
    return { 0: new FakeSocket(), 1: new FakeSocket() };
  }
};

const NativeResponse = globalThis.Response;
globalThis.Response = class TestResponse {
  constructor(body, init = {}) {
    if (init.status === 101) {
      this.status = 101;
      this.headers = new Headers(init.headers || {});
      this.webSocket = init.webSocket;
      return;
    }
    return new NativeResponse(body, init);
  }
  static json(data, init) {
    return NativeResponse.json(data, init);
  }
};

const { PublicRoom, MAX_NOW_BYTES, REACT_BATCH_MS } = await import("./src/public_room.js");
const { Matchmaker } = await import("./src/matchmaker.js");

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

console.log("NOTE: In-process Node.js simulation; does not measure live Cloudflare edge/DO network or isolate limits.");

// 1. 100-listener room simulation.
{
  const sockets = [];
  const map = new Map();
  let alarm = null;
  const state = {
    storage: {
      get: async (k) => map.get(k),
      put: async (k, v) => void map.set(k, v),
      delete: async (k) => void (Array.isArray(k) ? k : [k]).forEach((x) => map.delete(x)),
      deleteAll: async () => void map.clear(),
      list: async ({ prefix = "" } = {}) => new Map([...map].filter(([k]) => k.startsWith(prefix))),
      setAlarm: async (t) => void (alarm = t),
      deleteAlarm: async () => void (alarm = null),
    },
    acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
    getWebSockets: (tag) => sockets.filter((s) => (!tag || s.tags.includes(tag)) && s.ws.readyState !== 3).map((s) => s.ws),
  };
  const room = new PublicRoom(state, { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "1" });
  room.door = "scale_room_00001";
  room.configureTier("radio"); // supports 100..500 listeners

  const hostWs = new FakeSocket();
  hostWs.serializeAttachment({ authed: true, id: "host_0", name: "Host", role: "host", ipHash: "h0" });
  sockets.push({ ws: hostWs, tags: ["conn"] });

  const listeners = [];
  for (let i = 0; i < 100; i++) {
    const ws = new FakeSocket();
    ws.serializeAttachment({ authed: true, id: `l_${i}`, name: `Listener${i}`, role: "listener", ipHash: `h_${i}` });
    sockets.push({ ws, tags: ["conn"] });
    listeners.push(ws);
  }

  const dispatchMs = [];
  let maxNowBytes = 0;
  for (let round = 0; round < 50; round++) {
    const t0 = performance.now();
    await room.webSocketMessage(hostWs, JSON.stringify({
      now: {
        track: { name: `Track ${round}`, artists: "Artist", yt_id: "dQw4w9WgXcQ", duration_ms: 180_000 },
        start: fakeNow,
        playing: true,
        party: { title: "Scale Party" },
      },
    }));
    const dt = performance.now() - t0;
    dispatchMs.push(dt);
    const nowLen = Buffer.byteLength(JSON.stringify({ now: room.now }), "utf8");
    if (nowLen > maxNowBytes) maxNowBytes = nowLen;

    // 100 listeners each send a reaction -> batched into 1 flush every 500 ms.
    for (let i = 0; i < 100; i++) {
      await room.webSocketMessage(listeners[i], JSON.stringify({ react: { e: { heart: 1 } } }));
    }
    fakeNow += REACT_BATCH_MS;
    const tf0 = performance.now();
    room.flushReactions(fakeNow);
    dispatchMs.push(performance.now() - tf0);
  }

  dispatchMs.sort((a, b) => a - b);
  const p50 = percentile(dispatchMs, 50);
  const p99 = percentile(dispatchMs, 99);
  console.log(`100-listener room dispatch: p50=${p50.toFixed(3)}ms p99=${p99.toFixed(3)}ms maxNowBytes=${maxNowBytes}`);
  check(p99 < 50, `100-listener room p99 dispatch (${p99.toFixed(3)} ms) < 50 ms`);
  check(maxNowBytes <= MAX_NOW_BYTES, `max now payload (${maxNowBytes} B) <= ${MAX_NOW_BYTES} B (7.6 KB rule)`);

  // Disconnect all 100 listeners + host -> 0 leaked sockets!
  for (const ws of listeners) {
    ws.close(1000);
    await room.webSocketClose(ws);
  }
  hostWs.close(1000);
  await room.webSocketClose(hostWs);
  check(room.authedSockets().length === 0 && room.unauthSockets().length === 0, "0 leaked sockets after 100-listener room teardown");
}

// 2. 1,000 rapid 1-on-1 pairings (2,000 strangers), zero DB writes.
{
  let storageWrites = 0;
  const state = {
    storage: {
      put: async () => { storageWrites++; },
      delete: async () => { storageWrites++; },
      setAlarm: async () => {},
      deleteAlarm: async () => {},
    },
  };
  // High rate limit for throughput measurement; overload shedding tested separately below.
  const mm = new Matchmaker(state, { MATCH_MAX_QUEUE: "2000", MATCH_MAX_RATE: "10000" });
  const pairLatencies = [];
  const doors = new Set();
  const tickets = new Set();

  for (let i = 0; i < 1000; i++) {
    const t0 = performance.now();
    const r1 = await mm.fetch(new Request("https://matchmaker/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz" },
      body: JSON.stringify({ client_id: `stranger_a_${i}`, name: `A${i}` }),
    }));
    const r2 = await mm.fetch(new Request("https://matchmaker/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz" },
      body: JSON.stringify({ client_id: `stranger_b_${i}`, name: `B${i}` }),
    }));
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
  console.log(`1,000 rapid pairings: p50=${p50.toFixed(3)}ms p99=${p99.toFixed(3)}ms doors=${doors.size} storageWrites=${storageWrites}`);
  check(doors.size === 1000 && tickets.size === 1000, "1,000 rapid pairings produced 1,000 unique duet doors & tickets");
  check(storageWrites === 0, "1,000 rapid pairings performed 0 database/storage writes");
  check(p99 < 50, `1,000 rapid pairings p99 (${p99.toFixed(3)} ms) < 50 ms`);
  check(mm.queue.length === 0, "0 leaked waiters after 1,000 rapid pairings");
}

// 3. Clean shedding under overload.
{
  const state = { storage: { setAlarm: async () => {}, deleteAlarm: async () => {} } };
  const mm = new Matchmaker(state, { MATCH_MAX_QUEUE: "50", MATCH_MAX_RATE: "20" });
  let okCount = 0;
  let shedCount = 0;
  let otherCount = 0;
  for (let i = 0; i < 60; i++) {
    const res = await mm.fetch(new Request("https://matchmaker/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz" },
      body: JSON.stringify({ client_id: `burst_user_${i}` }),
    }));
    if (res.status === 200) okCount++;
    else if (res.status === 503 && res.headers.get("retry-after")) shedCount++;
    else otherCount++;
  }
  console.log(`overload shedding: ok=${okCount} shed503=${shedCount} other=${otherCount}`);
  check(okCount === 20 && shedCount === 40 && otherCount === 0, "clean circuit-breaker shedding under overload (503 + Retry-After, 0 failures)");
}

console.log(`\nscale: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
