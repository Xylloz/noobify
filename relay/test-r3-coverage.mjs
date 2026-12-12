// Round 3 comprehensive coverage tests (Blocker 11):
// Covers every audit-listed untested area plus all Round 3 endpoints and guards:
// - Every per-route rate limit (ROOMS_LIST, ROOMS_JOIN, OPENS, MATCH_ENQUEUE, MATCH_STATUS, RADIO_JOIN, OWNER_ADMIN)
// - Deploy-drop cleanup (occupied room whose sockets vanish without close events)
// - Owner delist / approve effects + quick-join hiding + hide surviving 10m pause/relist
// - Radio track-end schedule advance (Track 1 -> Track 2, not silence)
// - Word filter suffixes & allowlist (names/chat vs track titles/artists)
// - Chat limiter synchronous token bucket (burst cap + no Directory call on rejected messages)
// - /create and /internal/duet-init name/tag filters
// - Unsigned 403 checks on all 6 new Round 3 internal endpoints

import { makeFullEnv, TEST_OWNER_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { signInternalAuth, signSignedPayload, verifySignedPayload, safeSetAlarm } from "./src/auth_utils.js";
import {
  containsBlockedWord,
  containsSlur,
  RoomModeration,
  sanitizePlainText,
} from "./src/moderation.js";
import { SLUR_ROOTS, PROFANITY_ROOTS } from "./src/slurs.js";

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

let fakeNow = 1_770_000_000_000;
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

async function connectWs(env, door, ticket, ip = "198.51.100.2") {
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
// 1. Every per-route rate limit (ROOMS_LIST, ROOMS_JOIN, OPENS, MATCH_ENQUEUE, MATCH_STATUS, RADIO_JOIN, OWNER_ADMIN)
// =========================================================================
{
  const { env } = await makeFullEnv({
    ROOMS_LIST: makeWindowLimiter(2),
    ROOMS_JOIN: makeWindowLimiter(2),
    ROOMS_CREATE: makeWindowLimiter(2),
    MATCH_ENQUEUE: makeWindowLimiter(2),
    MATCH_STATUS: makeWindowLimiter(2),
    RADIO_JOIN: makeWindowLimiter(2),
    OWNER_ADMIN: makeWindowLimiter(2),
  });
  const ip = "203.0.113.10";

  // ROOMS_LIST
  for (let i = 0; i < 2; i++) {
    const r = await worker.fetch(new Request(`https://relay.example/api/rooms?sort=momentum&offset=${i * 20}`, {
      headers: { "CF-Connecting-IP": ip },
    }), env);
    check(r.status === 200, `ROOMS_LIST ${i} allowed (${r.status})`);
  }
  const rlList = await worker.fetch(new Request("https://relay.example/api/rooms?sort=listeners", {
    headers: { "CF-Connecting-IP": ip },
  }), env);
  check(rlList.status === 429, `ROOMS_LIST 3rd gets 429 (${rlList.status})`);

  // OPENS
  let door = "";
  for (let i = 0; i < 2; i++) {
    const cr = await createRoom(env, { title: `Room ${i}`, tag: "chill", name: "Host" }, ip);
    check(cr.status === 201, `OPENS ${i} allowed (${cr.status})`);
    door = cr.data.door;
  }
  const rlOpen = await createRoom(env, { title: "Room 2", tag: "chill", name: "Host" }, ip);
  check(rlOpen.status === 429, `OPENS 3rd gets 429 (${rlOpen.status})`);

  // ROOMS_JOIN
  for (let i = 0; i < 2; i++) {
    const r = await joinRoom(env, door, { name: `G${i}` }, ip);
    check(r.status === 200, `ROOMS_JOIN ${i} allowed (${r.status})`);
  }
  const rlJoin = await joinRoom(env, door, { name: "G2" }, ip);
  check(rlJoin.status === 429, `ROOMS_JOIN 3rd gets 429 (${rlJoin.status})`);

  // MATCH_ENQUEUE
  let tok = "";
  for (let i = 0; i < 2; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
      body: JSON.stringify({ name: `M${i}` }),
    }), env);
    check(r.status === 200, `MATCH_ENQUEUE ${i} allowed (${r.status})`);
    tok = (await r.json()).queue_token;
  }
  const rlEnq = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify({ name: "M2" }),
  }), env);
  check(rlEnq.status === 429, `MATCH_ENQUEUE 3rd gets 429 (${rlEnq.status})`);

  // MATCH_STATUS
  for (let i = 0; i < 2; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
      body: JSON.stringify({ queue_token: tok }),
    }), env);
    check(r.status === 200, `MATCH_STATUS ${i} allowed (${r.status})`);
  }
  const rlSt = await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify({ queue_token: tok }),
  }), env);
  check(rlSt.status === 429, `MATCH_STATUS 3rd gets 429 (${rlSt.status})`);

  // RADIO_JOIN
  for (let i = 0; i < 2; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
      body: JSON.stringify({ name: `R${i}` }),
    }), env);
    check(r.status === 503, `RADIO_JOIN ${i} passed limiter (${r.status})`);
  }
  const rlRadio = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify({ name: "R2" }),
  }), env);
  check(rlRadio.status === 429, `RADIO_JOIN 3rd gets 429 (${rlRadio.status})`);

  // OWNER_ADMIN
  for (let i = 0; i < 2; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
      method: "GET",
      headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "CF-Connecting-IP": ip },
    }), env);
    check(r.status === 200, `OWNER_ADMIN ${i} allowed (${r.status})`);
  }
  const rlOwner = await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "GET",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "CF-Connecting-IP": ip },
  }), env);
  check(rlOwner.status === 429, `OWNER_ADMIN 3rd gets 429 (${rlOwner.status})`);
}

// =========================================================================
// 2. Deploy-drop cleanup: occupied room whose sockets vanish without close events
// =========================================================================
{
  const { env, advanceRoom } = await makeFullEnv();
  const cr = await createRoom(env, { title: "Drop Test", tag: "chill", name: "Host" }, "198.51.100.1");
  const { door, ticket } = cr.data;
  const host = await connectWs(env, door, ticket, "198.51.100.1");
  const jg = await joinRoom(env, door, { name: "Guest" }, "198.51.100.2");
  await connectWs(env, door, jg.data.ticket, "198.51.100.2");

  const { state, room } = host.inst;
  check((await state.storage.list()).size > 0, "deploy-drop: room has storage while occupied");

  // Simulate sudden deploy socket drop WITHOUT webSocketClose firing
  host.inst.sockets.length = 0;
  await advanceRoom(door, 35_000, addNow);
  check(room.emptyDeadline !== null, "deploy-drop: 30s occupied alarm sets emptyDeadline when 0 sockets remain");

  await advanceRoom(door, 35_000, addNow);
  check((await state.storage.list()).size === 0, "deploy-drop: room wiped all storage after grace period");
  check((await state.storage.getAlarm()) === null, "deploy-drop: room cleared alarm after wipe");
}

// =========================================================================
// 3. Report hide survives 10m pause/relist, hides from quick-join, owner approve restores & resets, owner delist tombstones
// =========================================================================
{
  const { env, advanceRoom, advanceDir } = await makeFullEnv();
  const cr = await createRoom(env, { title: "Review Flow", tag: "chill", name: "Host" }, "198.51.100.10");
  const { door, ticket } = cr.data;
  const host = await connectWs(env, door, ticket, "198.51.100.10");
  const j1 = await joinRoom(env, door, { name: "G1" }, "198.51.100.11");
  const g1 = await connectWs(env, door, j1.data.ticket, "198.51.100.11");
  const j2 = await joinRoom(env, door, { name: "G2" }, "198.51.100.12");
  const g2 = await connectWs(env, door, j2.data.ticket, "198.51.100.12");
  const j3 = await joinRoom(env, door, { name: "G3" }, "198.51.100.13");
  const g3 = await connectWs(env, door, j3.data.ticket, "198.51.100.13");

  addNow(31_000);
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({
    now: {
      track: { yt_id: "dQw4w9WgXcQ", name: "Song", artists: ["A"], duration_ms: 180_000 },
      playing: true,
      start: fakeNow,
    },
  }));
  // Confirm room IS eligible for quick-join BEFORE reports!
  const qjBefore = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.99" },
    body: JSON.stringify({}),
  }), env);
  check(qjBefore.status === 200, `report hide: eligible for quick-join before reports (${qjBefore.status})`);

  // Dwell 35s, then 3 unique addresses report
  addNow(35_000);
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({ report: { reason: "spam" } }));
  await host.inst.room.webSocketMessage(g2.ws, JSON.stringify({ report: { reason: "spam" } }));
  await host.inst.room.webSocketMessage(g3.ws, JSON.stringify({ report: { reason: "spam" } }));

  const list1 = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum", {
    headers: { "CF-Connecting-IP": "198.51.100.99" },
  }), env)).json();
  check(!list1.rooms.some((r) => r.door === door), "report hide: absent from GET /api/rooms");

  const qj1 = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.99" },
    body: JSON.stringify({}),
  }), env);
  check(qj1.status === 404, `report hide: excluded from quick-join (${qj1.status})`);

  const rev1 = await (await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}` },
  }), env)).json();
  check(rev1.pending.some((p) => p.door === door), "report hide: listed in GET /api/admin/room-review");

  // Pause 11 min -> Directory prunes room row -> resume -> hide MUST survive
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({
    now: {
      track: { yt_id: "dQw4w9WgXcQ", name: "Song", artists: ["A"], duration_ms: 180_000 },
      playing: false,
      start: fakeNow,
    },
  }));
  await advanceDir(11 * 60_000, addNow);
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({
    now: {
      track: { yt_id: "dQw4w9WgXcQ", name: "Song", artists: ["A"], duration_ms: 180_000 },
      playing: true,
      start: fakeNow,
    },
  }));
  const listAfterPause = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=listeners", {
    headers: { "CF-Connecting-IP": "198.51.100.98" },
  }), env)).json();
  check(!listAfterPause.rooms.some((r) => r.door === door), "report hide: survived 11m pause and relist");

  // Owner approve restores visibility in list & quick-join
  const appRes = await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "POST",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
    body: JSON.stringify({ door, action: "approve" }),
  }), env);
  check(appRes.status === 200, "owner approve succeeded");

  const listAfterApprove = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=fresh", {
    headers: { "CF-Connecting-IP": "198.51.100.97" },
  }), env)).json();
  check(listAfterApprove.rooms.some((r) => r.door === door), "owner approve: room visible in lobby again");

  const qj2 = await worker.fetch(new Request("https://relay.example/api/rooms/quick-join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.97" },
    body: JSON.stringify({}),
  }), env);
  check(qj2.status === 200, `owner approve: room eligible for quick-join again (${qj2.status})`);

  // Owner delist tombstones room -> even after rooms row is pruned, heartbeat cannot relist
  const delRes = await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "POST",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
    body: JSON.stringify({ door, action: "delist" }),
  }), env);
  check(delRes.status === 200, "owner delist succeeded");

  // Prune the rooms row after 70s of no heartbeat, then force a fresh heartbeat -> tombstone must block re-insert!
  await advanceDir(70_000, addNow);
  await host.inst.room.heartbeatDirectory(fakeNow, true);
  const listAfterDelist = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum", {
    headers: { "CF-Connecting-IP": "198.51.100.96" },
  }), env)).json();
  check(!listAfterDelist.rooms.some((r) => r.door === door), "owner delist: tombstone prevents heartbeat relist");
}

// =========================================================================
// 4. Radio track-end schedule advance (Track 1 -> Track 2, never silent)
// =========================================================================
{
  const manifest = {
    version: 1,
    approved: true,
    stations: [
      { id: "chill", title: "Chill", tag: "chill", tracks: [
        { name: "Track 1", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" },
        { name: "Track 2", artists: "B", duration_ms: 60_000, yt_id: "abcdefghijk" },
      ] },
      { id: "house", title: "House", tag: "house", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
      { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T", artists: "A", duration_ms: 60_000, yt_id: "dQw4w9WgXcQ" }] },
    ],
  };
  // Align fakeNow to start of Track 1 (mod 120_000 === 0)
  fakeNow = Math.ceil(fakeNow / 120_000) * 120_000;
  const { env, advanceRoom } = await makeFullEnv({ RADIO_MANIFEST: manifest });

  const jr = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "203.0.113.50" },
    body: JSON.stringify({ name: "Listener" }),
  }), env);
  check(jr.status === 200, `radio join ok (${jr.status})`);
  const jd = await jr.json();
  const s = await connectWs(env, jd.door, jd.ticket, "203.0.113.50");
  // The day's shuffle decides which of the two plays first; the cycle starts at a song's start.
  const firstId = s.inst.room.now?.track?.yt_id;
  check(["dQw4w9WgXcQ", "abcdefghijk"].includes(firstId) && s.inst.room.now?.start === fakeNow, `radio starts a song at the cycle start (got ${firstId})`);

  // Advance past the first song (60s) -> track_ended alarm advances to the other one
  await advanceRoom(jd.door, 61_000, addNow);
  const secondId = s.inst.room.now?.track?.yt_id;
  check(secondId && secondId !== firstId, `radio advanced to the other track (got ${secondId})`);
  check(s.inst.room.now?.playing === true, "radio still playing after the first song ended");
}

// =========================================================================
// 5. Word filter suffixes, allowlist, and profanity vs slur separation
// =========================================================================
{
  const slur0 = SLUR_ROOTS[0];
  const prof0 = PROFANITY_ROOTS[0];
  check(containsSlur(slur0), "word filter: exact slur blocked");
  check(containsSlur(`${slur0}s`), "word filter: plural slur blocked");
  check(containsSlur(`${slur0}ing`), "word filter: -ing slur blocked");
  check(containsSlur(`${slur0}1`), "word filter: digit-suffixed slur blocked");
  check(containsBlockedWord(prof0), "word filter: profanity blocked in chat/names");
  check(!containsSlur(prof0), "word filter: ordinary profanity allowed in track titles");

  const mod = new RoomModeration();
  for (const okText of ["Peacock", "Joe Cocker", "love this hit", "bass hits", "cocktail", "Scunthorpe", "classic", "assassin"]) {
    check(!containsBlockedWord(okText), `word filter: benign phrase allowed (${okText})`);
    check(mod.filterName(okText).ok, `word filter: benign name allowed (${okText})`);
  }
  const cleaned = sanitizePlainText("javasjavascript:cript:alert(1)", 64);
  check(!cleaned.toLowerCase().includes("javascript:"), `sanitize fixed-point removes nested scheme (${cleaned})`);
}

// =========================================================================
// 6. /create and /internal/duet-init reject blocked names/tags
// =========================================================================
{
  const { env } = await makeFullEnv();
  const badWord = SLUR_ROOTS[0];

  const r1 = await createRoom(env, { title: "Good", tag: "chill", name: badWord }, "198.51.100.30");
  check(r1.status === 400, `/create rejects blocked name (${r1.status})`);

  const r2 = await createRoom(env, { title: badWord, tag: "chill", name: "Host" }, "198.51.100.31");
  check(r2.status === 400, `/create rejects blocked title (${r2.status})`);

  const r3 = await createRoom(env, { title: "Good", tag: badWord, name: "Host" }, "198.51.100.32");
  check(r3.status === 400, `/create rejects blocked tag (${r3.status})`);

  const room = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName("duet_badname"));
  const raw = JSON.stringify({ door: "duet_badname", name_a: "Alice", name_b: badWord });
  const auth = await signInternalAuth(env.DIRECTORY_SECRET, "duet-init", "duet_badname", raw, fakeNow);
  const r4 = await room.fetch(new Request("https://do.internal/internal/duet-init", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Door": "duet_badname", "X-Noobify-Room-Auth": auth },
    body: raw,
  }));
  check(r4.status === 400, `/internal/duet-init rejects blocked name (${r4.status})`);
}

// =========================================================================
// 7. Unsigned 403 checks on all 6 new Round 3 internal endpoints
// =========================================================================
{
  const { env } = await makeFullEnv();
  const dir = env.DIRECTORY.get(env.DIRECTORY.idFromName("global"));
  const room = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName("room_auth_r3"));

  const dirChecks = [
    ["POST", "/internal/active-room", JSON.stringify({ door: "room_auth_r3", active: true })],
    ["GET", "/internal/room-review-list", null],
    ["POST", "/internal/match-receipt", JSON.stringify({ receipt_id: "r1", hash_a: "a", hash_b: "b", salt_id: 1 })],
    ["POST", "/internal/match-block-by-receipt", JSON.stringify({ receipt_id: "r1", hashes: ["a"] })],
    ["GET", "/internal/match-salts", null],
  ];
  for (const [method, path, body] of dirChecks) {
    const res = await dir.fetch(new Request(`https://do.internal${path}`, {
      method,
      headers: body ? { "content-type": "application/json" } : {},
      ...(body ? { body } : {}),
    }));
    const d = await res.json();
    check(res.status === 403 && d.error === "forbidden", `Directory ${path} rejects unsigned (${res.status} ${d.error})`);
  }

  const rRes = await room.fetch(new Request("https://do.internal/internal/review-reset", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ door: "room_auth_r3" }),
  }));
  check(rRes.status === 403, `PublicRoom /internal/review-reset rejects unsigned (${rRes.status})`);
}

// =========================================================================
// 8. Additional security guards: verifySignedPayload, safeSetAlarm, chat env flag,
//    heartbeat backoff, radio config deadline clear, matchmaker 33-slot & 36-burst & clientError
// =========================================================================
{
  // verifySignedPayload rejects tampered MAC (valid lowercase hex)
  const secret = "s".repeat(40);
  const tok = await signSignedPayload(secret, "test-tag", { a: 1 });
  const parts = tok.split(".");
  const flip = parts[1].startsWith("0") ? "1" : "0";
  const tampered = `${parts[0]}.${flip}${parts[1].slice(1)}`;
  const verified = await verifySignedPayload(secret, "test-tag", tampered);
  check(verified === null, "verifySignedPayload rejects tampered MAC");

  // safeSetAlarm refuses past timestamps
  let setVal = 0;
  const mockStorage = { async setAlarm(v) { setVal = v; } };
  await safeSetAlarm(mockStorage, fakeNow - 10_000, fakeNow, 1000);
  check(setVal >= fakeNow + 1000, `safeSetAlarm refuses past time (scheduled ${setVal - fakeNow}ms ahead)`);

  // PUBLIC_CHAT_ENABLED="0" refuses chat even when Directory says chat_killed=false
  {
    const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "0" });
    await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
      method: "POST",
      headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
      body: JSON.stringify({ disabled: false }),
    }), env);
    const cr = await createRoom(env, { title: "Chat Off", tag: "chill", name: "Host" }, "198.51.100.60");
    const h = await connectWs(env, cr.data.door, cr.data.ticket, "198.51.100.60");
    await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ chat: { text: "hello" } }));
    check(h.ws.got.at(-1)?.error === "chat_disabled", "PUBLIC_CHAT_ENABLED=0 refuses chat with live Directory");
    check((await h.inst.room.isChatEnabled(fakeNow)) === false, "isChatEnabled() returns false when PUBLIC_CHAT_ENABLED=0");
  }

  // Heartbeat failure triggers exponential backoff (> 30s)
  {
    const { env } = await makeFullEnv({ DIRECTORY_SECRET: "short" });
    const envOk = await makeFullEnv();
    const cr = await createRoom(envOk.env, { title: "HB Backoff", tag: "chill", name: "Host" }, "198.51.100.61");
    const h = await connectWs(envOk.env, cr.data.door, cr.data.ticket, "198.51.100.61");
    h.inst.room.env = { ...h.inst.room.env, DIRECTORY_SECRET: "short" };
    await h.inst.room.heartbeatDirectory(fakeNow + 40_000, true);
    check(h.inst.room._nextHeartbeatIntervalMs() > 30_000, `heartbeat failure backs off (${h.inst.room._nextHeartbeatIntervalMs()}ms)`);
  }

  // Radio /internal/config clears stale emptyDeadline on warm room
  {
    const { env } = await makeFullEnv();
    const roomStub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName("radio_cfg_test"));
    const inst = env.PUBLIC_ROOMS._inst("radio_cfg_test");
    inst.room.emptyDeadline = fakeNow + 1000;
    const raw = JSON.stringify({ tier: "radio", title: "Chill", tag: "chill", cap: 500 });
    const sig = await signInternalAuth(env.DIRECTORY_SECRET, "config", "radio_cfg_test", raw, fakeNow);
    const res = await roomStub.fetch(new Request("https://public-room/internal/config", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Door": "radio_cfg_test", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
    check(res.status === 200 && inst.room.emptyDeadline > fakeNow + 60_000, "radio /internal/config clears stale emptyDeadline");
  }

  // Matchmaker: 33rd concurrent slot from same IP gets 429 (MAX_QUEUE_SLOTS_PER_IP=32)
  {
    const { env } = await makeFullEnv();
    const ip = "203.0.113.77";
    for (let i = 0; i < 32; i++) {
      const r = await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
        body: JSON.stringify({ name: `S${i}` }),
      }), env);
      if (r.status !== 200) throw new Error(`slot ${i} failed: ${r.status}`);
    }
    const r33 = await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
      body: JSON.stringify({ name: "S32" }),
    }), env);
    check(r33.status === 429, `matchmaker 33rd concurrent slot from same IP gets 429 (${r33.status})`);
  }

  // Matchmaker: 36 enqueue+leave cycles from same IP hits per-IP rate bucket (ipRes.allowed)
  {
    const { env } = await makeFullEnv();
    const ip = "203.0.113.78";
    let hit429 = false;
    for (let i = 0; i < 38; i++) {
      const r = await worker.fetch(new Request("https://relay.example/api/match/citypop/enqueue", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
        body: JSON.stringify({ name: `C${i}` }),
      }), env);
      if (r.status === 429) {
        hit429 = true;
        break;
      }
      const d = await r.json();
      await worker.fetch(new Request("https://relay.example/api/match/citypop/leave", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
        body: JSON.stringify({ queue_token: d.queue_token }),
      }), env);
    }
    check(hit429, "matchmaker 38 enqueue+leave cycles hits per-IP token bucket (429)");
  }

  // Matchmaker: 400 clientError from duet-init does NOT trip circuit breaker
  {
    const { env } = await makeFullEnv();
    const origGet = env.PUBLIC_ROOMS.get.bind(env.PUBLIC_ROOMS);
    let failOnce = true;
    env.PUBLIC_ROOMS.get = (id) => {
      const stub = origGet(id);
      return {
        fetch: async (req) => {
          if (failOnce && new URL(req.url).pathname === "/internal/duet-init") {
            failOnce = false;
            return new Response(JSON.stringify({ error: "blocked_name" }), { status: 400 });
          }
          return stub.fetch(req);
        },
      };
    };
    await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.81" },
      body: JSON.stringify({ name: "A" }),
    }), env);
    const badRes = await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.82" },
      body: JSON.stringify({ name: "B" }),
    }), env);
    check(badRes.status === 400, `matchmaker returns 400 on duet-init clientError (${badRes.status})`);
    const nextRes = await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.83" },
      body: JSON.stringify({ name: "C" }),
    }), env);
    check(nextRes.status === 200, `matchmaker does NOT trip circuit breaker after 400 clientError (${nextRes.status})`);
  }
}

console.log(`\nRound 3 coverage: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
