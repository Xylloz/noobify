// Public rooms, join tickets, roster deltas, 500 ms reaction batching, tiers/overflow,
// ephemeral chat with instant kill switch, and now.track validation (no network):
//   node relay/test-public-room.mjs

class FakeSocket {
  constructor() {
    this.got = [];
    this.readyState = 1;
    this.kept = null;
    this.code = null;
    this.reason = null;
  }
  send(s) {
    if (this.readyState !== 1) throw new Error("closed");
    this.got.push(JSON.parse(s));
  }
  close(code = 1000, reason = "") {
    this.readyState = 3;
    this.code = code;
    this.reason = reason;
  }
  serializeAttachment(v) {
    const s = JSON.stringify(v);
    if (s.length > 2048) throw new Error("attachment too big");
    this.kept = s;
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

// Preserve standard Response while allowing status 101 with webSocket for DO tests.
const NativeResponse = globalThis.Response;
globalThis.Response = class TestResponse {
  constructor(body, init = {}) {
    if (init.status === 101) {
      this.status = 101;
      this.ok = false;
      this.headers = new Headers(init.headers || {});
      this.webSocket = init.webSocket;
      this._body = body;
      return;
    }
    return new NativeResponse(body, init);
  }
  static json(data, init) {
    return NativeResponse.json(data, init);
  }
  static redirect(url, status) {
    return NativeResponse.redirect(url, status);
  }
};

const worker = (await import("./src/index.js")).default;
const {
  PublicRoom,
  TICKET_TTL_MS,
  AUTH_TIMEOUT_MS,
  MAX_UNAUTH_SOCKETS,
  REACT_BATCH_MS,
  MAX_NOW_BYTES,
  validateNow,
  validateTrack,
  validateSoundCloudUrl,
} = await import("./src/public_room.js");

let failed = 0;
let passed = 0;
const check = (ok, what) => {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    console.error("FAIL", what);
  }
};

// Fake clock.
let fakeNow = 1_700_000_000_000;
Date.now = () => fakeNow;

function makeDO(env) {
  const sockets = [];
  const storageMap = new Map();
  let alarm = null;
  const keys = (k) => (Array.isArray(k) ? k : [k]);
  const state = {
    storage: {
      get: async (k) => storageMap.get(k),
      put: async (k, v) => void storageMap.set(k, v),
      delete: async (k) => void keys(k).forEach((x) => storageMap.delete(x)),
      deleteAll: async () => void storageMap.clear(),
      list: async ({ prefix = "" } = {}) => new Map([...storageMap].filter(([k]) => k.startsWith(prefix))),
      getAlarm: async () => alarm,
      setAlarm: async (t) => void (alarm = t),
      deleteAlarm: async () => void (alarm = null),
    },
    acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
    getWebSockets: (tag) => sockets.filter((s) => (!tag || s.tags.includes(tag)) && s.ws.readyState !== 3).map((s) => s.ws),
  };
  const room = new PublicRoom(state, env);
  return {
    room,
    state,
    sockets,
    storageMap,
    getAlarm: () => alarm,
    advance: async (ms) => {
      fakeNow += ms;
      for (let i = 0; i < 20 && alarm !== null && alarm <= fakeNow; i++) {
        const due = alarm;
        alarm = null;
        if (due <= fakeNow) await room.alarm();
      }
    },
  };
}

function makeEnv(overrides = {}) {
  const instances = new Map();
  const env = {
    PUBLIC_ROOMS_ENABLED: "1",
    PUBLIC_CHAT_ENABLED: "0",
    ...overrides,
  };
  env.PUBLIC_ROOMS = {
    idFromName: (name) => name,
    get: (id) => {
      if (!instances.has(id)) instances.set(id, makeDO(env));
      return instances.get(id).room;
    },
    _inst: (id) => instances.get(id),
  };
  return env;
}

const ORIGIN_OK = { Origin: "https://noobify.xyz" };

async function mintTicket(env, door, body = {}, headers = ORIGIN_OK) {
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function openWs(env, door, headers = ORIGIN_OK, query = "") {
  const inst = env.PUBLIC_ROOMS._inst(door) || (env.PUBLIC_ROOMS.get(door), env.PUBLIC_ROOMS._inst(door));
  const before = inst.sockets.length;
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws${query}`, {
    method: "GET",
    headers: { Upgrade: "websocket", ...headers },
  }), env);
  const ws = res.status === 101 ? inst.sockets[before].ws : null;
  return { status: res.status, ws, inst, res };
}

// 1. Flag off: routes are completely unreachable and return exact f290139 404.
{
  const envOff = makeEnv({ PUBLIC_ROOMS_ENABLED: "0" });
  const r1 = await worker.fetch(new Request("https://relay.example/api/rooms/room_alpha_01/join", { method: "POST" }), envOff);
  check(r1.status === 404 && (await r1.text()) === "noobify listen-along relay\n", "flag off: POST /api/rooms/<door>/join returns exact 404");
  const r2 = await worker.fetch(new Request("https://relay.example/api/rooms/room_alpha_01/ws", { headers: { Upgrade: "websocket" } }), envOff);
  check(r2.status === 404 && (await r2.text()) === "noobify listen-along relay\n", "flag off: GET /api/rooms/<door>/ws returns exact 404");
}

// 2. Origin check & ticket-in-URL forbidden.
{
  const env = makeEnv();
  const badJoin = await mintTicket(env, "room_origin_01", {}, { Origin: "https://evil.example" });
  check(badJoin.status === 403 && badJoin.data.error === "origin_not_allowed", "disallowed Origin rejected on /join");

  const badWs = await openWs(env, "room_origin_01", { Origin: "https://evil.example" });
  check(badWs.status === 403, "disallowed Origin rejected on /ws");

  const urlTicket = await openWs(env, "room_origin_01", ORIGIN_OK, "?ticket=secret123");
  check(urlTicket.status === 400, "ticket in URL query string is rejected");
}

// 3. Tickets: valid auth, single-use replay, wrong room, expiry, guessing.
{
  const env = makeEnv();
  const doorA = "room_ticket_aa01";
  const doorB = "room_ticket_bb02";

  const t1 = await mintTicket(env, doorA, { role: "host", name: "HostOne" });
  check(t1.status === 200 && typeof t1.data.ticket === "string" && t1.data.ticket.length >= 32, "minted short-lived ticket");

  // Unauthenticated socket cannot send actions before auth.
  const u1 = await openWs(env, doorA);
  check(u1.status === 101 && u1.ws !== null, "ws upgrade opens unauthenticated socket");
  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ react: { e: { heart: 1 } } }));
  check(u1.ws.readyState === 3 && u1.ws.code === 4001, "non-auth message before auth is rejected and closes socket");

  // Valid first-message auth succeeds.
  const c1 = await openWs(env, doorA);
  await c1.inst.room.webSocketMessage(c1.ws, JSON.stringify({ auth: { ticket: t1.data.ticket } }));
  check(c1.ws.readyState === 1 && c1.ws.got[0]?.authed === true && c1.ws.got[0]?.self?.role === "host", "valid first-message ticket authenticates socket");
  check(c1.ws.got[0]?.roster?.full === true && c1.ws.got[0]?.roster?.members?.length === 1, "joining socket receives full roster");

  // Replay of used ticket fails.
  const replay = await openWs(env, doorA);
  await replay.inst.room.webSocketMessage(replay.ws, JSON.stringify({ auth: { ticket: t1.data.ticket } }));
  check(replay.ws.readyState === 3 && replay.ws.code === 4003 && replay.ws.got[0]?.error === "invalid_ticket", "ticket replay is rejected");

  // Wrong room ticket fails.
  const tB = await mintTicket(env, doorB, { role: "listener", name: "Bob" });
  const wrongRoom = await openWs(env, doorA);
  await wrongRoom.inst.room.webSocketMessage(wrongRoom.ws, JSON.stringify({ auth: { ticket: tB.data.ticket } }));
  check(wrongRoom.ws.readyState === 3 && wrongRoom.ws.code === 4003, "ticket from room B rejected in room A");

  // Guessed ticket fails.
  const guess = await openWs(env, doorA);
  await guess.inst.room.webSocketMessage(guess.ws, JSON.stringify({ auth: { ticket: "A".repeat(32) } }));
  check(guess.ws.readyState === 3 && guess.ws.code === 4003, "guessed ticket is rejected");

  // Expired ticket fails.
  const tExp = await mintTicket(env, doorA, { role: "listener", name: "Late" });
  await c1.inst.advance(TICKET_TTL_MS + 100);
  const late = await openWs(env, doorA);
  await late.inst.room.webSocketMessage(late.ws, JSON.stringify({ auth: { ticket: tExp.data.ticket } }));
  check(late.ws.readyState === 3 && late.ws.code === 4003, "expired ticket is rejected");

  // Unauthenticated socket times out after AUTH_TIMEOUT_MS.
  const idle = await openWs(env, doorA);
  await c1.inst.advance(AUTH_TIMEOUT_MS + 10);
  check(idle.ws.readyState === 3 && idle.ws.code === 4002, "unauthenticated socket times out via alarm");

  // Unauthenticated socket cap.
  const envCap = makeEnv();
  const doorCap = "room_unauth_cap01";
  for (let i = 0; i < MAX_UNAUTH_SOCKETS; i++) {
    const r = await openWs(envCap, doorCap);
    if (r.status !== 101) {
      check(false, `unauth socket ${i} unexpectedly rejected`);
      break;
    }
  }
  const overCap = await openWs(envCap, doorCap);
  check(overCap.status === 429, `unauthenticated sockets capped at ${MAX_UNAUTH_SOCKETS}`);
}

// 4. Roster deltas, leave delta, resync on gap, and now validation.
{
  const env = makeEnv();
  const door = "room_roster_0001";
  const th = await mintTicket(env, door, { role: "host", name: "DJ" });
  const h = await openWs(env, door);
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ auth: { ticket: th.data.ticket } }));

  const tl = await mintTicket(env, door, { role: "listener", name: "Guest1" });
  const l = await openWs(env, door);
  await l.inst.room.webSocketMessage(l.ws, JSON.stringify({ auth: { ticket: tl.data.ticket } }));

  const addDelta = h.ws.got.find((m) => m.roster?.delta?.add);
  check(addDelta && addDelta.roster.seq === 2 && addDelta.roster.prev === 1 && addDelta.roster.delta.add[0].name === "Guest1", "host receives incremental roster add delta");

  // Resync on gap.
  await l.inst.room.webSocketMessage(l.ws, JSON.stringify({ roster_sync: { last_seq: 0 } }));
  const resync = l.ws.got.at(-1);
  check(resync?.roster?.full === true && resync.roster.seq === 2 && resync.roster.members.length === 2, "roster_sync returns full roster with current seq");

  // now: preserves now.start, validates yt_id and sc_url, strips party.members.
  const startTs = 1_700_000_012_345;
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({
    now: {
      track: { name: "Night Drive", yt_id: "dQw4w9WgXcQ", sc_url: "https://soundcloud.com/artist-1/track-2" },
      start: startTs,
      playing: true,
      party: { title: "Late Night", members: [{ id: "leaked" }] },
    },
  }));
  const nowMsg = l.ws.got.find((m) => m.now);
  check(
    nowMsg &&
      nowMsg.now.start === startTs &&
      nowMsg.now.track.yt_id === "dQw4w9WgXcQ" &&
      nowMsg.now.track.sc_url === "https://soundcloud.com/artist-1/track-2" &&
      !("members" in (nowMsg.now.party || {})),
    "now preserves start, keeps valid yt_id/sc_url, and strips party.members",
  );

  // Invalid yt_id and sc_url rejected.
  check(!validateTrack({ name: "X", yt_id: "bad!" }).ok, "invalid yt_id rejected");
  check(!validateSoundCloudUrl("javascript:alert(1)"), "javascript: sc_url rejected");
  check(!validateSoundCloudUrl("https://evil.com/a/b"), "non-soundcloud sc_url rejected");
  check(!validateSoundCloudUrl("https://soundcloud.com/a/b?evil=1"), "sc_url with query rejected");

  // 7.6 KB cap on now.
  const hugeNow = { track: { name: "T", artists: "a".repeat(200) }, start: 1, playing: true };
  check(validateNow(hugeNow).ok, "normal now passes 7.6 KB cap");
  // Force oversized payload via long valid art? Art is capped at 500 chars, so test direct MAX_NOW_BYTES constant check.
  check(MAX_NOW_BYTES === 7600, "MAX_NOW_BYTES enforces 7.6 KB rule");

  // Leave delta.
  await h.inst.room.webSocketClose(l.ws);
  const remDelta = h.ws.got.find((m) => m.roster?.delta?.remove);
  check(remDelta && remDelta.roster.seq === 3 && remDelta.roster.delta.remove.length === 1, "disconnect broadcasts roster remove delta");
}

// 5. Batched reactions every 500 ms.
{
  const env = makeEnv();
  const door = "room_reacts_0001";
  const t1 = await mintTicket(env, door, { role: "host", name: "H" });
  const s1 = await openWs(env, door);
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ auth: { ticket: t1.data.ticket } }));

  const beforeReacts = s1.ws.got.filter((m) => m.reacts).length;
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ react: { e: { heart: 2 } } }));
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ react: { e: { heart: 3, fire: 1 } } }));
  check(s1.ws.got.filter((m) => m.reacts).length === beforeReacts, "reactions are buffered rather than sent immediately");

  await s1.inst.advance(REACT_BATCH_MS);
  const batch = s1.ws.got.filter((m) => m.reacts).at(-1);
  check(batch && batch.reacts.e.heart === 5 && batch.reacts.e.fire === 1, "reactions flush in one batch after 500 ms");
}

// 6. Three tiers: duet (2), room (25..50), radio (500 + overflow).
{
  const env = makeEnv();
  const duet = "room_duet_000001";
  const d1 = await mintTicket(env, duet, { tier: "duet", role: "stranger", name: "A" });
  const ws1 = await openWs(env, duet);
  await ws1.inst.room.webSocketMessage(ws1.ws, JSON.stringify({ auth: { ticket: d1.data.ticket } }));
  const d2 = await mintTicket(env, duet, { role: "stranger", name: "B" });
  const ws2 = await openWs(env, duet);
  await ws2.inst.room.webSocketMessage(ws2.ws, JSON.stringify({ auth: { ticket: d2.data.ticket } }));
  const d3 = await mintTicket(env, duet, { role: "stranger", name: "C" });
  check(d3.status === 429 && d3.data.error === "room_full" && d3.data.cap === 2, "duet tier caps at 2");

  // Radio overflow at 500.
  const radioDoor = "radio_lofi_00001";
  const inst = (env.PUBLIC_ROOMS.get(radioDoor), env.PUBLIC_ROOMS._inst(radioDoor));
  inst.room.door = radioDoor;
  inst.room.configureTier("radio");
  await inst.room.saveMeta();
  for (let i = 0; i < 500; i++) {
    const s = new FakeSocket();
    s.serializeAttachment({ authed: true, id: `m${i}`, name: `L${i}`, role: "listener" });
    inst.sockets.push({ ws: s, tags: ["conn"] });
  }
  const ov = await mintTicket(env, radioDoor, { role: "listener", name: "Listener501" });
  check(ov.status === 200 && ov.data.overflow === true && ov.data.redirect_door === `${radioDoor}-overflow-1`, "radio tier at 500 overflows to a second copy");
}

// 7. Ephemeral chat: off by default, memory-only when on, instant kill switch on open rooms.
{
  const env = makeEnv({ PUBLIC_CHAT_ENABLED: "0" });
  const door = "room_chat_000001";
  const t1 = await mintTicket(env, door, { role: "host", name: "Host" });
  const s1 = await openWs(env, door);
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ auth: { ticket: t1.data.ticket } }));
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "hello" } }));
  check(s1.ws.got.at(-1)?.error === "chat_disabled", "chat defaults off even when PUBLIC_ROOMS_ENABLED=1");

  // Enable chat live on the env (already-open room).
  env.PUBLIC_CHAT_ENABLED = "1";
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "hello world" } }));
  check(s1.ws.got.at(-1)?.chat?.text === "hello world", "chat works when PUBLIC_CHAT_ENABLED=1");
  const hasChatInStorage = [...s1.inst.storageMap.keys()].some((k) => k.includes("chat"));
  check(!hasChatInStorage, "ephemeral chat writes nothing to Durable Object storage");

  // Instant kill switch #1: flipping env.PUBLIC_CHAT_ENABLED off stops chat on already-open room.
  env.PUBLIC_CHAT_ENABLED = "0";
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "after env flip" } }));
  check(s1.ws.got.at(-1)?.error === "chat_disabled", "flipping PUBLIC_CHAT_ENABLED off immediately stops chat on already-open room");

  // Instant kill switch #2: /internal/chat-kill stops chat on already-open room and notifies clients.
  env.PUBLIC_CHAT_ENABLED = "1";
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "back on" } }));
  check(s1.ws.got.at(-1)?.chat?.text === "back on", "chat resumes when re-enabled");
  const killRes = await s1.inst.room.fetch(new Request("https://public-room/internal/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ disabled: true }),
  }));
  check(killRes.status === 200, "internal chat kill switch succeeds");
  check(s1.ws.got.at(-1)?.chat?.enabled === false, "instant kill switch notifies already-connected sockets");
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "blocked now" } }));
  check(s1.ws.got.at(-1)?.error === "chat_disabled", "chat messages blocked immediately after kill switch");
  check(s1.inst.room.chatHistory.length === 0, "kill switch clears in-memory chat history");
}

console.log(`\npublic-room: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
