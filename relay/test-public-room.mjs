// Public rooms, join tickets, roster deltas, 500 ms reaction batching, tiers/overflow,
// ephemeral chat with instant kill switch, and now.track validation (no network):
//   node relay/test-public-room.mjs

import { makeFullEnv, FakeSocket, TEST_DIR_SECRET, TEST_OWNER_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import {
  TICKET_TTL_MS,
  AUTH_TIMEOUT_MS,
  MAX_UNAUTH_SOCKETS,
  REACT_BATCH_MS,
  MAX_NOW_BYTES,
  validateNow,
  validateTrack,
  validateSoundCloudUrl,
} from "./src/public_room.js";
import { signInternalAuth } from "./src/auth_utils.js";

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

let fakeNow = 1_700_000_000_000;
Date.now = () => fakeNow;
const addNow = (ms) => { fakeNow += ms; };

const ORIGIN_OK = { Origin: "https://noobify.xyz" };

async function createRoom(env, body = {}, ip = "198.51.100.1") {
  const res = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN_OK, "CF-Connecting-IP": ip },
    body: JSON.stringify(body),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function mintTicket(env, door, body = {}, headers = {}) {
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN_OK, "CF-Connecting-IP": "198.51.100.2", ...headers },
    body: JSON.stringify(body),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function openWs(env, door, headers = {}, query = "") {
  const inst = env.PUBLIC_ROOMS._inst(door) || (env.PUBLIC_ROOMS.get(door), env.PUBLIC_ROOMS._inst(door));
  const before = inst.sockets.length;
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws${query}`, {
    method: "GET",
    headers: { Upgrade: "websocket", ...ORIGIN_OK, "CF-Connecting-IP": "198.51.100.2", ...headers },
  }), env);
  const ws = res.status === 101 ? inst.sockets[before].ws : null;
  return { status: res.status, ws, inst, res };
}

// 1. Flag off: routes return exact f290139 404.
{
  const { env: envOff } = await makeFullEnv({ PUBLIC_ROOMS_ENABLED: "0" });
  const r1 = await worker.fetch(new Request("https://relay.example/api/rooms/room_alpha_01/join", { method: "POST" }), envOff);
  check(r1.status === 404 && (await r1.text()) === "noobify listen-along relay\n", "flag off: POST /api/rooms/<door>/join returns exact 404");
  const r2 = await worker.fetch(new Request("https://relay.example/api/rooms/room_alpha_01/ws", { headers: { Upgrade: "websocket" } }), envOff);
  check(r2.status === 404 && (await r2.text()) === "noobify listen-along relay\n", "flag off: GET /api/rooms/<door>/ws returns exact 404");
}

// 2. Origin check & ticket-in-URL forbidden.
{
  const { env } = await makeFullEnv();
  const c = await createRoom(env, { title: "Origin Room" });
  const door = c.data.door;

  const badJoin = await mintTicket(env, door, {}, { Origin: "https://evil.example" });
  check(badJoin.status === 403 && badJoin.data.error === "origin_not_allowed", "disallowed Origin rejected on /join");

  const badWs = await openWs(env, door, { Origin: "https://evil.example" });
  check(badWs.status === 403, "disallowed Origin rejected on /ws");

  const urlTicket = await openWs(env, door, {}, "?ticket=secret123");
  check(urlTicket.status === 400, "ticket in URL query string is rejected");
}

// 3. Tickets: valid auth, single-use replay, wrong room, expiry, guessing, unauth timeout & cap.
{
  const { env, advanceRoom } = await makeFullEnv();
  const cA = await createRoom(env, { title: "Room A", name: "HostOne" });
  const cB = await createRoom(env, { title: "Room B", name: "HostTwo" });
  const doorA = cA.data.door;
  const doorB = cB.data.door;

  check(cA.status === 201 && typeof cA.data.ticket === "string" && cA.data.ticket.length >= 32, "minted short-lived host ticket on create");

  // Unauthenticated socket cannot send actions before auth.
  const u1 = await openWs(env, doorA);
  check(u1.status === 101 && u1.ws !== null, "ws upgrade opens unauthenticated socket");
  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ react: { e: { heart: 1 } } }));
  check(u1.ws.readyState === 3 && u1.ws.code === 4001, "non-auth message before auth is rejected and closes socket");

  // Valid first-message auth succeeds.
  const c1 = await openWs(env, doorA, { "CF-Connecting-IP": "198.51.100.1" });
  await c1.inst.room.webSocketMessage(c1.ws, JSON.stringify({ auth: { ticket: cA.data.ticket } }));
  check(c1.ws.readyState === 1 && c1.ws.got[0]?.authed === true && c1.ws.got[0]?.self?.role === "host", "valid first-message ticket authenticates socket");
  check(c1.ws.got[0]?.roster?.full === true && c1.ws.got[0]?.roster?.members?.length === 1, "joining socket receives full roster");

  // Replay of used ticket fails.
  const replay = await openWs(env, doorA);
  await replay.inst.room.webSocketMessage(replay.ws, JSON.stringify({ auth: { ticket: cA.data.ticket } }));
  check(replay.ws.readyState === 3 && replay.ws.code === 4003 && replay.ws.got[0]?.error === "invalid_ticket", "ticket replay is rejected");

  // Wrong room ticket fails.
  const tB = await mintTicket(env, doorB, { name: "Bob" });
  const wrongRoom = await openWs(env, doorA);
  await wrongRoom.inst.room.webSocketMessage(wrongRoom.ws, JSON.stringify({ auth: { ticket: tB.data.ticket } }));
  check(wrongRoom.ws.readyState === 3 && wrongRoom.ws.code === 4003, "ticket from room B rejected in room A");

  // Guessed ticket fails.
  const guess = await openWs(env, doorA);
  await guess.inst.room.webSocketMessage(guess.ws, JSON.stringify({ auth: { ticket: "A".repeat(32) } }));
  check(guess.ws.readyState === 3 && guess.ws.code === 4003, "guessed ticket is rejected");

  // Expired ticket fails.
  const tExp = await mintTicket(env, doorA, { name: "Late" });
  await advanceRoom(doorA, TICKET_TTL_MS + 100, addNow);
  const late = await openWs(env, doorA);
  await late.inst.room.webSocketMessage(late.ws, JSON.stringify({ auth: { ticket: tExp.data.ticket } }));
  check(late.ws.readyState === 3 && late.ws.code === 4003, "expired ticket is rejected");

  // Unauthenticated socket times out after AUTH_TIMEOUT_MS.
  const idle = await openWs(env, doorA);
  await advanceRoom(doorA, AUTH_TIMEOUT_MS + 10, addNow);
  check(idle.ws.readyState === 3 && idle.ws.code === 4002, "unauthenticated socket times out via alarm");

  // Unauthenticated socket global cap (using distinct IPs so per-IP cap doesn't fire first).
  const { env: envCap } = await makeFullEnv();
  const cCap = await createRoom(envCap, { title: "Cap Room" });
  for (let i = 0; i < MAX_UNAUTH_SOCKETS; i++) {
    const r = await openWs(envCap, cCap.data.door, { "CF-Connecting-IP": `198.51.101.${i + 1}` });
    if (r.status !== 101) {
      check(false, `unauth socket ${i} unexpectedly rejected`);
      break;
    }
  }
  const overCap = await openWs(envCap, cCap.data.door, { "CF-Connecting-IP": "198.51.102.1" });
  check(overCap.status === 429, `unauthenticated sockets capped at ${MAX_UNAUTH_SOCKETS}`);
}

// 4. Roster deltas, leave delta, resync on gap, and now validation.
{
  const { env } = await makeFullEnv();
  const created = await createRoom(env, { title: "Roster Room", name: "DJ" });
  const door = created.data.door;
  const h = await openWs(env, door, { "CF-Connecting-IP": "198.51.100.1" });
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ auth: { ticket: created.data.ticket } }));

  const tl = await mintTicket(env, door, { name: "Guest1" });
  const l = await openWs(env, door);
  await l.inst.room.webSocketMessage(l.ws, JSON.stringify({ auth: { ticket: tl.data.ticket } }));

  const addDelta = h.ws.got.find((m) => m.roster?.delta?.add);
  check(addDelta && addDelta.roster.seq === 2 && addDelta.roster.prev === 1 && addDelta.roster.delta.add[0].name === "Guest1", "host receives incremental roster add delta");

  await l.inst.room.webSocketMessage(l.ws, JSON.stringify({ roster_sync: { last_seq: 0 } }));
  const resync = l.ws.got.at(-1);
  check(resync?.roster?.full === true && resync.roster.seq === 2 && resync.roster.members.length === 2, "roster_sync returns full roster with current seq");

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

  check(!validateTrack({ name: "X", yt_id: "bad!" }).ok, "invalid yt_id rejected");
  check(!validateSoundCloudUrl("javascript:alert(1)"), "javascript: sc_url rejected");
  check(!validateSoundCloudUrl("https://evil.com/a/b"), "non-soundcloud sc_url rejected");
  check(!validateSoundCloudUrl("https://soundcloud.com/a/b?evil=1"), "sc_url with query rejected");
  check(validateNow({ track: { name: "T", artists: "a".repeat(200) }, start: 1, playing: true }).ok, "normal now passes 7.6 KB cap");
  check(MAX_NOW_BYTES === 7600, "MAX_NOW_BYTES enforces 7.6 KB rule");

  l.ws.close(1000);
  await h.inst.room.webSocketClose(l.ws);
  const remDelta = h.ws.got.find((m) => m.roster?.delta?.remove);
  check(remDelta && remDelta.roster.seq === 3 && remDelta.roster.delta.remove.length === 1, "disconnect broadcasts roster remove delta");
}

// 5. Batched reactions every 500 ms via unconditional in-memory timer (ZERO DO alarm writes!).
{
  const { env, counters } = await makeFullEnv();
  const created = await createRoom(env, { title: "Reacts Room", name: "H" });
  const door = created.data.door;
  const s1 = await openWs(env, door);
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ auth: { ticket: created.data.ticket } }));

  const beforeReacts = s1.ws.got.filter((m) => m.reacts).length;
  const alarmsBefore = counters.alarms;
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ react: { e: { heart: 2 } } }));
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ react: { e: { heart: 3, fire: 1 } } }));
  check(s1.ws.got.filter((m) => m.reacts).length === beforeReacts, "reactions are buffered rather than sent immediately");
  check(counters.alarms === alarmsBefore && s1.inst.room.reactFlushTimer !== null, "unconditional reaction timer schedules 0 DO alarms");

  addNow(REACT_BATCH_MS);
  s1.inst.room.flushReactions(fakeNow);
  const batch = s1.ws.got.filter((m) => m.reacts).at(-1);
  check(batch && batch.reacts.e.heart === 5 && batch.reacts.e.fire === 1, "reactions flush in one batch after 500 ms");
}

// 6. Three tiers: duet refuses public /join; radio (500 + overflow).
{
  const { env } = await makeFullEnv();
  const duet = "duet_tier_000001";
  const cfgRaw = JSON.stringify({ door: duet, tier: "duet", cap: 2 });
  const cfgSig = await signInternalAuth(TEST_DIR_SECRET, "config", duet, cfgRaw, fakeNow);
  await env.PUBLIC_ROOMS.get(duet).fetch(new Request("https://public-room/internal/config", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Door": duet, "X-Noobify-Room-Auth": cfgSig },
    body: cfgRaw,
  }));
  const pubDuet = await mintTicket(env, duet, { name: "Intruder" });
  check(pubDuet.status === 403 && pubDuet.data.error === "duet_join_forbidden", "public /join is refused on duet rooms (403)");

  // Radio overflow at 500.
  const radioDoor = "radio_lofi_00001";
  const rRaw = JSON.stringify({ door: radioDoor, tier: "radio", cap: 500 });
  const rSig = await signInternalAuth(TEST_DIR_SECRET, "config", radioDoor, rRaw, fakeNow);
  await env.PUBLIC_ROOMS.get(radioDoor).fetch(new Request("https://public-room/internal/config", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Door": radioDoor, "X-Noobify-Room-Auth": rSig },
    body: rRaw,
  }));
  const inst = env.PUBLIC_ROOMS._inst(radioDoor);
  for (let i = 0; i < 500; i++) {
    const s = new FakeSocket();
    s.serializeAttachment({ authed: true, id: `m${i}`, name: `L${i}`, role: "listener" });
    inst.sockets.push({ ws: s, tags: ["conn"] });
  }
  const ov = await mintTicket(env, radioDoor, { name: "Listener501" });
  check(ov.status === 200 && ov.data.overflow === true && ov.data.redirect_door === `${radioDoor}-overflow-1`, "radio tier at 500 overflows to a second copy");
}

// 7. Ephemeral chat: off by default, memory-only when on, instant kill switch on open rooms.
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "0" });
  const created = await createRoom(env, { title: "Chat Room", name: "Host" });
  const door = created.data.door;
  const s1 = await openWs(env, door);
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ auth: { ticket: created.data.ticket } }));
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "hello" } }));
  check(s1.ws.got.at(-1)?.error === "chat_disabled", "chat defaults off even when PUBLIC_ROOMS_ENABLED=1");

  env.PUBLIC_CHAT_ENABLED = "1";
  // Owner enables relay-wide chat row ("0" = not killed).
  await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ disabled: false }),
  }), env);
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "hello world" } }));
  check(s1.ws.got.at(-1)?.chat?.text === "hello world", "chat works when PUBLIC_CHAT_ENABLED=1 and owner enabled");
  const hasChatInStorage = [...s1.inst.kv.map.keys()].some((k) => k.includes("chat"));
  check(!hasChatInStorage, "ephemeral chat writes nothing to Durable Object storage");

  env.PUBLIC_CHAT_ENABLED = "0";
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "after env flip" } }));
  check(s1.ws.got.at(-1)?.error === "chat_disabled", "flipping PUBLIC_CHAT_ENABLED off immediately stops chat on already-open room");

  env.PUBLIC_CHAT_ENABLED = "1";
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "back on" } }));
  check(s1.ws.got.at(-1)?.chat?.text === "back on", "chat resumes when re-enabled");

  // Restored checks: owner relay-wide kill switch fans out notification to open sockets & clears chatHistory!
  const killRes = await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ disabled: true }),
  }), env);
  check(killRes.status === 200, "owner relay-wide chat kill switch succeeds");
  check(s1.ws.got.some((m) => m.chat?.enabled === false), "kill switch fans out { chat: { enabled: false } } to already-connected sockets");
  check(s1.inst.room.chatHistory.length === 0, "kill switch clears in-memory chatHistory");
  await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: "blocked now" } }));
  check(s1.ws.got.at(-1)?.error === "chat_disabled", "chat messages blocked immediately after owner kill switch");
}

console.log(`\npublic-room: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
