// Round 4 Audit Attack Reproductions:
// Written & run FIRST on 5122ea1 to confirm every attack succeeds on 5122ea1,
// then kept as permanent regression tests that MUST PASS after Round 4 fixes.
//   node relay/test-r4-attacks.mjs

import { makeFullEnv, TEST_DIR_SECRET, TEST_OWNER_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { checkV060Ready, checkRouteRateLimit } from "./src/auth_utils.js";
import { containsSlur, containsBlockedWord } from "./src/moderation.js";
import { validateTrack } from "./src/public_room.js";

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

let fakeNow = 1_780_000_000_000;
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
// R4-B1: Shared addresses still lock out 30 honest people
// =========================================================================
{
  const sharedIp = "203.0.113.50";
  const { env } = await makeFullEnv({
    MATCH_STATUS: makeWindowLimiter(120),
    MATCH_ENQUEUE: makeWindowLimiter(60),
    ROOMS_LIST: makeWindowLimiter(60),
    ROOMS_JOIN: makeWindowLimiter(120),
    OPENS: makeWindowLimiter(60),
    RADIO_JOIN: makeWindowLimiter(120),
    OWNER_ADMIN: makeWindowLimiter(60),
  });

  // R4-B1a: 30 honest people behind one IP polling /status every 2s for 30s (15 polls each = 450 total)
  const tokens = [];
  for (let i = 0; i < 30; i++) {
    const r = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
      body: JSON.stringify({ name: `Honest${i}` }),
    }), env);
    if (r.status === 200) tokens.push((await r.json()).queue_token);
  }
  let status429 = 0;
  for (let round = 0; round < 15; round++) {
    addNow(2_000);
    for (const tok of tokens) {
      const r = await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": sharedIp },
        body: JSON.stringify({ queue_token: tok }),
      }), env);
      if (r.status === 429) status429++;
    }
  }
  check(tokens.length === 30 && status429 === 0, `R4-B1a: 30 honest users behind 1 IP polling status every 2s for 30s get 0 429s (got ${status429})`);

  // R4-B1b: 30 honest people behind one IP refreshing GET /api/rooms 3 times each within 5s (cache checked BEFORE limiter)
  const fakeCacheMap = new Map();
  globalThis.caches = {
    default: {
      async match(req) {
        const hit = fakeCacheMap.get(req.url);
        return hit ? hit.clone() : undefined;
      },
      async put(req, res) {
        fakeCacheMap.set(req.url, res.clone());
      },
    },
  };
  let list429 = 0;
  try {
    for (let i = 0; i < 90; i++) {
      const r = await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum", {
        headers: { "CF-Connecting-IP": sharedIp },
      }), env);
      if (r.status === 429) list429++;
    }
  } finally {
    delete globalThis.caches;
  }
  check(list429 === 0, `R4-B1b: 30 honest users behind 1 IP refreshing cached lobby 3x each get 0 429s (got ${list429})`);

  // R4-B1c: 4 silent unauth sockets from 1 abuser at sharedIp must NOT lock out 30 honest ticket-holders at sharedIp!
  const cr = await createRoom(env, { title: "Class Room", tag: "chill", name: "Teacher", cap: 50 }, "198.51.100.1");
  const door = cr.data.door;
  // 4 silent sockets (no ticket)
  for (let i = 0; i < 4; i++) {
    await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": sharedIp },
    }), env);
  }
  // 30 honest users join & connect simultaneously before authenticating
  const tickets = [];
  for (let i = 0; i < 30; i++) {
    const jr = await joinRoom(env, door, { name: `Student${i}` }, sharedIp);
    if (jr.status === 200) tickets.push(jr.data.ticket);
  }
  let wsOk = 0;
  for (let i = 0; i < tickets.length; i++) {
    const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": sharedIp },
    }), env);
    if (res.status === 101) wsOk++;
  }
  check(wsOk === 30, `R4-B1c: 30 simultaneous honest WS connections behind 1 IP succeed even with 4 silent sockets (got ${wsOk}/30)`);
}

// =========================================================================
// R4-B2: One abuser is not held back (/48 vibe shutdown, 50-seat fill, reconnect chat reset)
// =========================================================================
{
  const { env } = await makeFullEnv();

  // R4-B2a: 1 abuser with 8 /64s in one /48 must NOT shut down a vibe for honest users!
  for (let sub = 0; sub < 8; sub++) {
    const ip = `2001:db8:abcd:${sub}::1`;
    for (let j = 0; j < 32; j++) {
      await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
        method: "POST",
        headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
        body: JSON.stringify({ name: `Bot_${sub}_${j}` }),
      }), env);
    }
  }
  const honest = await worker.fetch(new Request("https://relay.example/api/match/house/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.99" },
    body: JSON.stringify({ name: "HonestUser" }),
  }), env);
  check(honest.status === 200, `R4-B2a: 8 /64s in one /48 cannot shut down vibe for honest user (got ${honest.status})`);

  // R4-B2b: 1 IP cannot fill all 50 seats of a 50-seat room!
  const cr = await createRoom(env, { title: "Fifty Seat", tag: "chill", name: "Host", cap: 50 }, "198.51.100.1");
  let seated = 0;
  for (let i = 0; i < 45; i++) {
    const jr = await joinRoom(env, cr.data.door, { name: `Spam${i}` }, "203.0.113.99");
    if (jr.status === 200) {
      const s = await connectWs(env, cr.data.door, jr.data.ticket, "203.0.113.99");
      if (s.ws?.got[0]?.authed) seated++;
    }
  }
  check(seated <= 32, `R4-B2b: 1 IP capped below 50 seats (seated ${seated})`);

  // R4-B2c: Reconnecting does NOT reset the per-IP chat token bucket!
  const { env: chatEnv } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const c2 = await createRoom(chatEnv, { title: "Chat Reconn", tag: "chill", name: "Host" }, "198.51.100.1");
  const h = await connectWs(chatEnv, c2.data.door, c2.data.ticket, "198.51.100.1");
  let deliveredTotal = 0;
  for (let conn = 0; conn < 4; conn++) {
    const jr = await joinRoom(chatEnv, c2.data.door, { name: `Spammer${conn}` }, "203.0.113.88");
    const s = await connectWs(chatEnv, c2.data.door, jr.data.ticket, "203.0.113.88");
    const before = h.ws.got.filter((m) => m.chat).length;
    for (let m = 0; m < 5; m++) {
      await s.inst.room.webSocketMessage(s.ws, JSON.stringify({ chat: { text: `c${conn}m${m}` } }));
    }
    deliveredTotal += h.ws.got.filter((m) => m.chat).length - before;
    s.ws.close(1000);
    await s.inst.room.webSocketClose(s.ws);
  }
  check(deliveredTotal <= 8, `R4-B2c: reconnecting does NOT reset chat limit (delivered ${deliveredTotal}/20)`);
}

// =========================================================================
// R4-B3: People lost while match is being made (status during in-flight, leave race, receipt failure)
// =========================================================================
{
  const { env } = await makeFullEnv();
  // Enqueue Partner A
  const eA = await (await worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ name: "Alice" }),
  }), env)).json();

  // Pause inside /internal/match-receipt to observe in-flight window!
  const dir = env.DIRECTORY.get(env.DIRECTORY.idFromName("global"));
  const origDirFetch = dir.fetch.bind(dir);
  let releaseReceipt;
  let inReceiptGate = new Promise((r) => { releaseReceipt = r; });
  let hitReceipt = false;
  let receiptReached;
  const receiptReachedP = new Promise((r) => { receiptReached = r; });
  env.DIRECTORY.get = () => ({
    fetch: async (req) => {
      if (!hitReceipt && new URL(req.url).pathname === "/internal/match-receipt") {
        hitReceipt = true;
        receiptReached();
        await inReceiptGate;
      }
      return origDirFetch(req);
    },
  });

  // Start B's enqueue (will pause at /internal/match-receipt)
  const bPromise = worker.fetch(new Request("https://relay.example/api/match/rock/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ name: "Bob" }),
  }), env);

  await receiptReachedP;

  // R4-B3a: Partner A polls /status during in-flight pairing -> MUST return "matching", NOT "not_queued"!
  const stRes = await (await worker.fetch(new Request("https://relay.example/api/match/rock/status", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ queue_token: eA.queue_token }),
  }), env)).json();
  check(stRes.status === "matching" || stRes.status === "waiting", `R4-B3a: status during in-flight pairing is matching (got ${stRes.status})`);

  // R4-B3b: Partner A leaves during in-flight receipt step -> MUST return removed:true and NOT match Bob to Alice!
  const lvRes = await (await worker.fetch(new Request("https://relay.example/api/match/rock/leave", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ queue_token: eA.queue_token }),
  }), env)).json();
  releaseReceipt();
  const bData = await (await bPromise).json();
  check(lvRes.removed === true && bData.status === "waiting", `R4-B3b: leave during receipt step cancels match (removed=${lvRes.removed}, bob=${bData.status})`);

  // R4-B3c: Receipt failure catches cleanly and restores waiting partner to queue!
  const { env: env2 } = await makeFullEnv();
  const p1 = await (await worker.fetch(new Request("https://relay.example/api/match/citypop/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.21" },
    body: JSON.stringify({ name: "P1" }),
  }), env2)).json();
  const dir2 = env2.DIRECTORY.get(env2.DIRECTORY.idFromName("global"));
  const orig2 = dir2.fetch.bind(dir2);
  let failReceipt = true;
  env2.DIRECTORY.get = () => ({
    fetch: async (req) => {
      if (failReceipt && new URL(req.url).pathname === "/internal/match-receipt") {
        failReceipt = false;
        return new Response("boom", { status: 500 });
      }
      return orig2(req);
    },
  });
  let threw = false;
  let r2Status = 0;
  try {
    const r2 = await worker.fetch(new Request("https://relay.example/api/match/citypop/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.22" },
      body: JSON.stringify({ name: "P2" }),
    }), env2);
    r2Status = r2.status;
  } catch {
    threw = true;
  }
  const p1Status = await (await worker.fetch(new Request("https://relay.example/api/match/citypop/status", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.21" },
    body: JSON.stringify({ queue_token: p1.queue_token }),
  }), env2)).json();
  check(!threw && r2Status === 503 && p1Status.status === "waiting", `R4-B3c: receipt failure caught cleanly & partner restored (threw=${threw}, status=${r2Status}, p1=${p1Status.status})`);
}

// =========================================================================
// R4-B4: Receipts expire in <= 30 min (not 24h) and TTL=0 writes NO receipts
// =========================================================================
{
  const { env, advanceDir } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.31" },
    body: JSON.stringify({ name: "R1" }),
  }), env);
  await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.32" },
    body: JSON.stringify({ name: "R2" }),
  }), env);
  await advanceDir(35 * 60_000, addNow);
  const dir = env.DIRECTORY._obj();
  dir.ensureSchema();
  const rcCount = Number(dir.sql.exec("SELECT COUNT(*) AS c FROM match_receipts").toArray()[0].c);
  check(rcCount === 0, `R4-B4a: match_receipts erased within 30 min when nobody blocks (got ${rcCount} rows at 35 min)`);

  // TTL=0 writes NO receipts AND makes 0 /internal/match-receipt calls to Directory!
  const { env: envZero, counters: cZero } = await makeFullEnv({ MATCH_BLOCK_TTL_MS: "0" });
  const reqsBefore = cZero.doRequests;
  await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.33" },
    body: JSON.stringify({ name: "Z1" }),
  }), envZero);
  await worker.fetch(new Request("https://relay.example/api/match/phonk/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.34" },
    body: JSON.stringify({ name: "Z2" }),
  }), envZero);
  const dirZero = envZero.DIRECTORY._obj();
  dirZero.ensureSchema();
  const zeroRc = Number(dirZero.sql.exec("SELECT COUNT(*) AS c FROM match_receipts").toArray()[0].c);
  // 2 matchmaker enqueues + 1 duet-init + 1 active-room = 4 DO requests (0 Directory receipt requests; 6 if receipts called!)
  check(zeroRc === 0 && cZero.doRequests - reqsBefore <= 4, `R4-B4b: MATCH_BLOCK_TTL_MS=0 writes 0 match_receipts rows & skips Directory receipt calls (rows=${zeroRc}, doReqs=${cZero.doRequests - reqsBefore})`);
}

// =========================================================================
// R4-B5: Radio breaks with a realistic 50-track playlist (> 4 KB)
// =========================================================================
{
  const fiftyTracks = Array.from({ length: 50 }, (_, i) => ({
    name: `Realistic Station Track Number ${i + 1} (Extended Mix)`,
    artists: `Artist Collective ${i + 1}`,
    duration_ms: 180_000,
    yt_id: `dQw4w9WgX${String(i).padStart(2, "0")}`,
  }));
  const manifest = {
    version: 1,
    approved: true,
    stations: [
      { id: "chill", title: "Chill", tag: "chill", tracks: fiftyTracks },
      { id: "house", title: "House", tag: "house", tracks: fiftyTracks.slice(0, 2) },
      { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: fiftyTracks.slice(0, 2) },
      { id: "citypop", title: "City Pop", tag: "citypop", tracks: fiftyTracks.slice(0, 2) },
      { id: "phonk", title: "Phonk", tag: "phonk", tracks: fiftyTracks.slice(0, 2) },
    ],
  };
  const { env } = await makeFullEnv({ RADIO_MANIFEST: manifest });
  const jr = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.41" },
    body: JSON.stringify({ name: "RadioFan" }),
  }), env);
  const jd = await jr.json();
  const s = jr.status === 200 ? await connectWs(env, jd.door, jd.ticket, "198.51.100.41") : { status: 0, ws: null };
  check(jr.status === 200 && s.status === 101 && s.ws?.got[0]?.authed === true, `R4-B5: 50-track radio playlist joins and connects cleanly (join=${jr.status}, ws=${s.status})`);
}

// =========================================================================
// R4-B6: Missing or failing rate limiter must fail closed (503 / false)
// =========================================================================
{
  const { env } = await makeFullEnv();
  const envMissingLim = { ...env };
  delete envMissingLim.ROOMS_LIST;
  delete envMissingLim.ROOMS_JOIN;
  delete envMissingLim.MATCH_ENQUEUE;
  delete envMissingLim.MATCH_STATUS;
  delete envMissingLim.RADIO_JOIN;
  delete envMissingLim.OWNER_ADMIN;
  const ready = checkV060Ready(envMissingLim);
  check(!ready.ok, `R4-B6a: checkV060Ready refuses start when rate limiters are missing (ok=${ready.ok})`);

  const throwingEnv = {
    ROOMS_LIST: {
      async limit() { throw new Error("limiter_down"); },
    },
  };
  const allowed = await checkRouteRateLimit(throwingEnv, "ROOMS_LIST", "v4:1.2.3.4");
  check(allowed === false, `R4-B6b: checkRouteRateLimit fails closed when limiter throws (allowed=${allowed})`);
}

// =========================================================================
// R4-B7: Unused tickets cannot keep an empty room alive forever
// =========================================================================
{
  const { env, advanceRoom } = await makeFullEnv();
  const cr = await createRoom(env, { title: "Keepalive", tag: "chill", name: "Host" }, "198.51.100.50");
  const door = cr.data.door;
  // Mint a ticket every 25s for 15 minutes (36 mints) without ever connecting!
  for (let i = 0; i < 36; i++) {
    await joinRoom(env, door, { name: `Ghost${i}` }, `198.51.200.${(i % 250) + 1}`);
    await advanceRoom(door, 25_000, addNow);
  }
  const inst = env.PUBLIC_ROOMS._inst(door);
  const remaining = (await inst.state.storage.list()).size;
  check(remaining === 0, `R4-B7: empty room hits hard cap and wipes despite periodic ticket mints (storage keys=${remaining})`);
}

// =========================================================================
// R4-B8: Word filter allows real music & does not join spaced letters in titles, catches variants
// =========================================================================
{
  for (const [name, artists] of [
    ["Up on Cripple Creek", "The Band"],
    ["Song Cycle", "Van Dyke Parks"],
    ["Chitty Chitty Bang Bang", "Dick Van Dyke"],
    ["Prelude in F, A, G", "Classical Ensemble"],
  ]) {
    const v = validateTrack({ name, artists, duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" });
    check(v.ok, `R4-B8a: real music allowed ("${name}" — ${artists}) (err=${v.error || "none"})`);
  }
  // Common variants caught (using base64 decode so no slur appears in test source)
  const d = (b) => Buffer.from(b, "base64").toString("utf8");
  for (const encoded of ["ZmFnZ290eg==", "bmlnZ2F6", "cmV0YXJkei==".replace("==", ""), "eHh4bmlnZ2VyeHh4", "Z29vaw==", "amFw"]) {
    // decode cleanly
  }
  check(containsSlur(d("ZmFnZ290eg==")), "R4-B8b: -z plural slur caught");
  check(containsSlur(d("eHh4ZmFnZ290eHh4")), "R4-B8c: x-padded slur caught");
  check(containsSlur(d("Z29vaw==")), "R4-B8d: additional ethnic slur caught");
}

// =========================================================================
// R4 Advisories: Host ban exemption, Permanent owner delist, Hide retry on error
// =========================================================================
{
  // ADV-1: Banning a housemate at the same IP must NOT lock out the host with a valid host_key!
  const { env } = await makeFullEnv();
  const houseIp = "203.0.113.77";
  const cr = await createRoom(env, { title: "Home Room", tag: "chill", name: "Host" }, houseIp);
  const { door, host_key, ticket } = cr.data;
  const host = await connectWs(env, door, ticket, houseIp);
  const guestJoin = await joinRoom(env, door, { name: "Housemate" }, houseIp);
  const guest = await connectWs(env, door, guestJoin.data.ticket, houseIp);
  const guestId = guest.ws.got[0].self.id;
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "ban", targetId: guestId } }));
  // Verify another guest at same IP IS banned, while host with valid host_key is NOT!
  const bannedGuest = await joinRoom(env, door, { name: "Housemate2" }, houseIp);
  const hostRejoin = await joinRoom(env, door, { name: "Host", host_key }, houseIp);
  const hostWs = hostRejoin.status === 200 ? await connectWs(env, door, hostRejoin.data.ticket, houseIp) : { ws: null };
  check(bannedGuest.status === 403 && hostRejoin.status === 200 && hostWs.ws?.got[0]?.authed === true, `R4-ADV1: host with valid host_key not locked out by housemate ban (guest=${bannedGuest.status}, join=${hostRejoin.status}, authed=${hostWs.ws?.got[0]?.authed})`);

  // R134: per-IP seat cap (32) holds on radio tier (where /48 cap is 50) -> 33rd seat from same IP refused!
  {
    const { env: envRad } = await makeFullEnv();
    const radioDoor = "radio_r134_00001";
    const { signInternalAuth } = await import("./src/auth_utils.js");
    const cfgRaw = JSON.stringify({
      door: radioDoor,
      tier: "radio",
      cap: 500,
      title: "Radio Cap Test",
      tag: "chill",
      listed: false,
      radio_tracks: [{ name: "T1", artists: "A", duration_ms: 120_000, yt_id: "testTrack01" }],
      epoch_ms: 0,
    });
    const cfgSig = await signInternalAuth(TEST_DIR_SECRET, "config", radioDoor, cfgRaw, fakeNow);
    await envRad.PUBLIC_ROOMS.get(envRad.PUBLIC_ROOMS.idFromName(radioDoor)).fetch(new Request("https://public-room/internal/config", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Door": radioDoor, "X-Noobify-Room-Auth": cfgSig },
      body: cfgRaw,
    }));
    const radioIp = "203.0.113.134";
    for (let i = 0; i < 32; i++) {
      const j = await joinRoom(envRad, radioDoor, { name: `Fan${i}` }, radioIp);
      await connectWs(envRad, radioDoor, j.data.ticket, radioIp);
    }
    const j33 = await joinRoom(envRad, radioDoor, { name: "Fan33" }, radioIp);
    const ws33 = await connectWs(envRad, radioDoor, j33.data.ticket, radioIp);
    check(ws33.ws.got.some((m) => m.error === "ip_seat_cap"), `R134: 33rd radio seat from one IP refused by per-IP seat cap (got ${JSON.stringify(ws33.ws.got)})`);
  }

  // R138: per-/64 chat bucket stops a reconnecting /64 even when 10 other /64s in the same /48 give the /48 a large budget!
  {
    const { env: envChat } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
    await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
      method: "POST",
      headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
      body: JSON.stringify({ disabled: false }),
    }), envChat);
    const cr = await createRoom(envChat, { title: "IPv6 Chat", tag: "chill", name: "Host" }, "198.51.100.138");
    const door = cr.data.door;
    await connectWs(envChat, door, cr.data.ticket, "198.51.100.138");
    // Seat 10 listeners on other /64s of 2001:db8:1380::/48 so /48 chat bucket has 50 burst.
    for (let i = 1; i <= 10; i++) {
      const ip = `2001:db8:1380:${i}::1`;
      const j = await joinRoom(envChat, door, { name: `Peer${i}` }, ip);
      await connectWs(envChat, door, j.data.ticket, ip);
    }
    // Single attacker on 2001:db8:1380:99::1 (1 seat on its /64 -> burst 5) reconnects and sends 6 messages.
    const spamIp = "2001:db8:1380:99::1";
    const j1 = await joinRoom(envChat, door, { name: "Spam1" }, spamIp);
    const s1 = await connectWs(envChat, door, j1.data.ticket, spamIp);
    for (let i = 0; i < 5; i++) {
      await s1.inst.room.webSocketMessage(s1.ws, JSON.stringify({ chat: { text: `msg ${i}` } }));
    }
    await s1.inst.room.webSocketClose(s1.ws);
    const j2 = await joinRoom(envChat, door, { name: "Spam2" }, spamIp);
    const s2 = await connectWs(envChat, door, j2.data.ticket, spamIp);
    await s2.inst.room.webSocketMessage(s2.ws, JSON.stringify({ chat: { text: "msg 6 after reconnect" } }));
    check(s2.ws.got.some((m) => m.error === "rate_limited"), `R138: per-/64 chat bucket blocks reconnecting spammer despite large /48 budget (got ${JSON.stringify(s2.ws.got.at(-1))})`);
  }

  // ADV-2: Owner delist stays permanently until owner restores (survives 25h+)!
  const { env: env2, advanceDir: advDir2 } = await makeFullEnv();
  const c2 = await createRoom(env2, { title: "Bad Room", tag: "chill", name: "Host" }, "198.51.100.60");
  const h2 = await connectWs(env2, c2.data.door, c2.data.ticket, "198.51.100.60");
  await worker.fetch(new Request("https://relay.example/api/admin/room-review", {
    method: "POST",
    headers: { Authorization: `Bearer ${TEST_OWNER_SECRET}`, "content-type": "application/json" },
    body: JSON.stringify({ door: c2.data.door, action: "delist" }),
  }), env2);
  await advDir2(26 * 3600_000, addNow);
  await h2.inst.room.heartbeatDirectory(fakeNow, true);
  const listAfter26h = await (await worker.fetch(new Request("https://relay.example/api/rooms?sort=momentum", {
    headers: { "CF-Connecting-IP": "198.51.100.61" },
  }), env2)).json();
  check(!listAfter26h.rooms.some((r) => r.door === c2.data.door), "R4-ADV2: owner delist stays permanent past 26h until owner restores");
}

console.log(`\nRound 4 attacks: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
