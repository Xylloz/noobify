// "Two Strangers, One Aux" Matchmaker tests (no network, deterministic fake clock):
// - Flag-off 404 parity.
// - Vibe sharding (7 vibes, invalid vibe rejected).
// - FIFO 1-on-1 pairing with dedicated 2-person PublicRoom and valid short-lived tickets.
// - Zero database/storage writes per pairing in Matchmaker.
// - Leaving while queued, same person twice, lone waiter timeout, recent-pair cooldown,
//   blocked/reported pair exclusion, eviction/redeploy recovery, and circuit breaker 503 + Retry-After.
//   node relay/test-matchmaker.mjs

class FakeSocket {
  constructor() {
    this.got = [];
    this.readyState = 1;
    this.kept = null;
  }
  send(s) {
    if (this.readyState !== 1) throw new Error("closed");
    this.got.push(JSON.parse(s));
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

const worker = (await import("./src/index.js")).default;
const { PublicRoom } = await import("./src/public_room.js");
const {
  Matchmaker,
  VIBES,
  WAIT_TIMEOUT_MS,
  REPAIR_COOLDOWN_MS,
  CIRCUIT_RETRY_AFTER_S,
} = await import("./src/matchmaker.js");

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

function makeEnv(overrides = {}) {
  const mmShards = new Map();
  const roomInstances = new Map();
  let mmStorageWrites = 0;
  const env = { PUBLIC_ROOMS_ENABLED: "1", ...overrides };

  const makeRoomDO = () => {
    const sockets = [];
    const map = new Map();
    const state = {
      storage: {
        get: async (k) => map.get(k),
        put: async (k, v) => void map.set(k, v),
        delete: async (k) => void (Array.isArray(k) ? k : [k]).forEach((x) => map.delete(x)),
        deleteAll: async () => void map.clear(),
        list: async ({ prefix = "" } = {}) => new Map([...map].filter(([k]) => k.startsWith(prefix))),
        setAlarm: async () => {},
        deleteAlarm: async () => {},
      },
      acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
      getWebSockets: (tag) => sockets.filter((s) => (!tag || s.tags.includes(tag)) && s.ws.readyState !== 3).map((s) => s.ws),
    };
    return { room: new PublicRoom(state, env), sockets };
  };

  const makeMmDO = () => {
    let alarm = null;
    const state = {
      storage: {
        get: async () => undefined,
        put: async () => { mmStorageWrites++; },
        delete: async () => { mmStorageWrites++; },
        setAlarm: async (t) => void (alarm = t),
        deleteAlarm: async () => void (alarm = null),
      },
    };
    const mm = new Matchmaker(state, env);
    return { mm, getAlarm: () => alarm, clearAlarm: () => { alarm = null; } };
  };

  env.PUBLIC_ROOMS = {
    idFromName: (name) => name,
    get: (id) => {
      if (!roomInstances.has(id)) roomInstances.set(id, makeRoomDO());
      return roomInstances.get(id).room;
    },
    _inst: (id) => roomInstances.get(id),
  };

  env.MATCHMAKER = {
    idFromName: (name) => name,
    get: (id) => {
      if (!mmShards.has(id)) mmShards.set(id, makeMmDO());
      return mmShards.get(id).mm;
    },
    _shard: (id) => mmShards.get(id),
    _evict: (id) => {
      mmShards.set(id, makeMmDO());
    },
  };

  return {
    env,
    getMmStorageWrites: () => mmStorageWrites,
    advance: async (vibe, ms) => {
      fakeNow += ms;
      const sh = mmShards.get(`vibe:${vibe}`);
      if (sh && sh.getAlarm() !== null && sh.getAlarm() <= fakeNow) {
        sh.clearAlarm();
        await sh.mm.alarm();
      }
    },
  };
}

const HEADERS = { "content-type": "application/json", Origin: "https://noobify.xyz" };
const enqueue = async (env, vibe, client_id, name = "Stranger") => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/enqueue`, {
    method: "POST",
    headers: HEADERS,
    body: JSON.stringify({ client_id, name }),
  }), env);
  return { status: res.status, headers: res.headers, data: await res.json() };
};
const status = async (env, vibe, client_id, epoch = "") => {
  const q = epoch ? `client_id=${client_id}&epoch=${epoch}` : `client_id=${client_id}`;
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/status?${q}`, {
    headers: { Origin: "https://noobify.xyz" },
  }), env);
  return { status: res.status, data: await res.json() };
};
const leave = async (env, vibe, client_id) => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/leave`, {
    method: "POST",
    headers: HEADERS,
    body: JSON.stringify({ client_id }),
  }), env);
  return { status: res.status, data: await res.json() };
};
const block = async (env, vibe, client_id, peer_id) => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/block`, {
    method: "POST",
    headers: HEADERS,
    body: JSON.stringify({ client_id, peer_id }),
  }), env);
  return { status: res.status, data: await res.json() };
};

// 1. Flag off: 404 parity.
{
  const { env } = makeEnv({ PUBLIC_ROOMS_ENABLED: "0" });
  const r = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", { method: "POST" }), env);
  check(r.status === 404 && (await r.text()) === "noobify listen-along relay\n", "flag off: /api/match/* returns exact 404");
}

// 2. Vibe sharding & validation.
{
  const { env } = makeEnv();
  check(VIBES.length === 7, "all 7 vibes defined");
  const bad = await enqueue(env, "polka", "user_001");
  check(bad.status === 400 && bad.data.error === "invalid_vibe", "invalid vibe rejected");

  // Enqueue in chill and hiphop -> separate shards, do NOT pair across vibes.
  const c1 = await enqueue(env, "chill", "user_chill_1", "ChillA");
  const h1 = await enqueue(env, "hiphop", "user_hiphop_1", "HipA");
  check(c1.data.status === "waiting" && h1.data.status === "waiting", "vibes shard independently");
}

// 3. FIFO pairing, dedicated 2-person duet room, valid tickets, zero DB writes per pairing.
{
  const { env, getMmStorageWrites } = makeEnv();
  const a = await enqueue(env, "house", "alice_0001", "Alice");
  check(a.data.status === "waiting" && a.data.position === 1, "first waiter enters FIFO queue");

  const b = await enqueue(env, "house", "bob_000002", "Bob");
  check(b.data.status === "matched" && b.data.door.startsWith("duet_") && typeof b.data.ticket === "string", "second waiter pairs immediately with duet door & ticket");

  const aPoll = await status(env, "house", "alice_0001", a.data.epoch);
  check(aPoll.data.status === "matched" && aPoll.data.door === b.data.door && aPoll.data.ticket !== b.data.ticket, "first waiter receives same duet door and its own distinct ticket");
  check(getMmStorageWrites() === 0, "zero database/storage writes in Matchmaker per pairing");

  // Verify both tickets authenticate on the dedicated 2-person PublicRoom!
  const door = b.data.door;
  const inst = env.PUBLIC_ROOMS._inst(door);
  const wsResA = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz" },
  }), env);
  const wsA = inst.sockets[0].ws;
  await inst.room.webSocketMessage(wsA, JSON.stringify({ auth: { ticket: aPoll.data.ticket } }));

  const wsResB = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz" },
  }), env);
  const wsB = inst.sockets[1].ws;
  await inst.room.webSocketMessage(wsB, JSON.stringify({ auth: { ticket: b.data.ticket } }));
  check(wsResA.status === 101 && wsResB.status === 101 && wsA.got[0]?.authed && wsB.got[0]?.authed && wsA.got[0]?.tier === "duet", "both matchmaker tickets authenticate on their 2-person duet room");
}

// 4. Same person twice, leaving while queued, lone waiter timeout.
{
  const { env, advance } = makeEnv();
  const first = await enqueue(env, "rock", "same_user_1", "Solo");
  const dup = await enqueue(env, "rock", "same_user_1", "Solo");
  check(first.data.status === "waiting" && dup.data.status === "waiting" && dup.data.position === 1, "same person enqueueing twice does not pair with themselves");

  // Leave while queued -> next person does not pair with the departed user.
  const lv = await leave(env, "rock", "same_user_1");
  check(lv.data.removed === true, "leaving while queued removes waiter");
  const next = await enqueue(env, "rock", "other_user_2", "Other");
  check(next.data.status === "waiting" && next.data.position === 1, "new waiter does not pair with departed user");

  // Lone waiter times out after WAIT_TIMEOUT_MS.
  await advance("rock", WAIT_TIMEOUT_MS + 10);
  const timedOut = await status(env, "rock", "other_user_2", next.data.epoch);
  check(timedOut.data.status === "timeout" && timedOut.data.reason === "timeout", "lone waiter times out cleanly");
}

// 5. Anti-repeat cooldown & blocked/reported pairs.
{
  const { env, advance } = makeEnv();
  await enqueue(env, "citypop", "u_alpha_01", "A");
  const m1 = await enqueue(env, "citypop", "u_beta_002", "B");
  check(m1.data.status === "matched", "initial pair matches");

  // Immediate re-enqueue does NOT pair the same two again!
  await enqueue(env, "citypop", "u_alpha_01", "A");
  const repeat = await enqueue(env, "citypop", "u_beta_002", "B");
  check(repeat.data.status === "waiting", "same two users are not paired again immediately");

  // A third user pairs with A (FIFO).
  const m2 = await enqueue(env, "citypop", "u_gamma_03", "C");
  check(m2.data.status === "matched" && m2.data.peer_id === "u_alpha_01", "third user pairs with first eligible waiter in FIFO order");

  // Clear B and advance past cooldown.
  await leave(env, "citypop", "u_beta_002");
  await advance("citypop", REPAIR_COOLDOWN_MS + 100);

  // Block A <-> B: even after cooldown, blocked pair must NEVER pair!
  await block(env, "citypop", "u_alpha_01", "u_beta_002");
  await enqueue(env, "citypop", "u_alpha_01", "A");
  const blockedAttempt = await enqueue(env, "citypop", "u_beta_002", "B");
  check(blockedAttempt.data.status === "waiting", "blocked/reported pair is never paired again");
}

// 6. Eviction / redeploy while waiting: client detects epoch mismatch and recovers by rejoining.
{
  const { env } = makeEnv();
  const w1 = await enqueue(env, "phonk", "evict_user_1", "Waiter");
  check(w1.data.status === "waiting", "waiter queued before eviction");

  // Simulate DO eviction/redeploy.
  env.MATCHMAKER._evict("vibe:phonk");

  const poll = await status(env, "phonk", "evict_user_1", w1.data.epoch);
  check(poll.status === 409 && poll.data.error === "matchmaker_restarted" && poll.data.recover === "rejoin", "evicted/redeployed matchmaker signals 409 rejoin");

  // Client recovers cleanly by rejoining.
  const rejoin = await enqueue(env, "phonk", "evict_user_1", "Waiter");
  check(rejoin.status === 200 && rejoin.data.status === "waiting" && rejoin.data.epoch !== w1.data.epoch, "client recovers cleanly after eviction by rejoining");
}

// 7. Circuit breaker sheds overload with 503 + Retry-After before anything fails.
{
  const { env, advance } = makeEnv({ MATCH_MAX_QUEUE: "3", MATCH_MAX_RATE: "100" });
  // Enqueue 3 mutually blocked or single-queued waiters to hit queue depth cap.
  await block(env, "anything", "cb_user_01", "cb_user_02");
  await block(env, "anything", "cb_user_01", "cb_user_03");
  await block(env, "anything", "cb_user_02", "cb_user_03");
  await enqueue(env, "anything", "cb_user_01");
  await enqueue(env, "anything", "cb_user_02");
  await enqueue(env, "anything", "cb_user_03");

  const shed = await enqueue(env, "anything", "cb_user_04");
  check(
    shed.status === 503 &&
      shed.data.error === "matchmaker_busy" &&
      Number(shed.headers.get("retry-after")) === CIRCUIT_RETRY_AFTER_S,
    "circuit breaker sheds overload with 503 and Retry-After",
  );

  // Drain queue and advance past retry window -> circuit closes and accepts traffic again.
  await leave(env, "anything", "cb_user_01");
  await leave(env, "anything", "cb_user_02");
  await leave(env, "anything", "cb_user_03");
  await advance("anything", CIRCUIT_RETRY_AFTER_S * 1000 + 10);
  const okAfter = await enqueue(env, "anything", "cb_user_04");
  check(okAfter.status === 200 && okAfter.data.status === "waiting", "circuit breaker recovers after Retry-After window");
}

console.log(`\nmatchmaker: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
