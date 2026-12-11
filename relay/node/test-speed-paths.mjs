// Regression tests for the Round 1 speed optimizations:
// - GET /api/rooms ready-made Buffer fast-path (CORS, 429 pre-block, instant delist invalidation)
// - Direct in-process DO calls for matching (keeps all name/block/salt checks intact)
// - Pre-framed RFC 6455 shared text frame broadcast + cork/uncork on real WebSockets

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import WebSocket from "ws";
import { createRelayServer, parsePositiveInt, parseNonNegativeInt } from "./server.mjs";
import { createNodeRuntime, DIRECT_DO_CALL, DEFAULT_MAX_BUFFERED_BYTES, DEFAULT_MAX_GLOBAL_BUFFERED_BYTES } from "./runtime.mjs";
import { DIRECTORY_NAME, SALT_IDLE_GRACE_MS, MATCH_RECEIPT_TTL_MS } from "../src/directory.js";
import { normalizeIp } from "../src/auth_utils.js";

let passed = 0;
let failed = 0;
async function test(name, fn) {
  try {
    await fn();
    passed++;
    console.log(`  ok - ${name}`);
  } catch (err) {
    failed++;
    console.error(`  FAIL - ${name}: ${err?.stack || err}`);
  }
}

const DIR_SECRET = "s".repeat(48);
const OWNER_SECRET = "o".repeat(48);
const ORIGIN = "https://noobify.xyz";

async function startServer(extraEnv = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-speed-"));
  const srv = await createRelayServer({
    host: "127.0.0.1",
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    env: {
      PUBLIC_ROOMS_ENABLED: "1",
      PUBLIC_CHAT_ENABLED: "1",
      PUBLIC_RADIO_ENABLED: "0",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET: OWNER_SECRET,
      ALLOWED_ORIGINS: ORIGIN,
      ...extraEnv,
    },
  });
  const { port } = await srv.start();
  return {
    srv,
    dir,
    base: `http://127.0.0.1:${port}`,
    wsBase: `ws://127.0.0.1:${port}`,
    async close() {
      await srv.shutdown();
      fs.rmSync(dir, { recursive: true, force: true });
    },
  };
}

function connectWs(url, headers = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url, { headers });
    const msgs = [];
    ws.on("message", (data, isBinary) => {
      assert.equal(isBinary, false, "broadcast frame must be text, not binary");
      msgs.push(JSON.parse(data.toString("utf8")));
    });
    ws.once("open", () => resolve({ ws, msgs }));
    ws.once("error", reject);
  });
}

async function waitFor(fn, timeoutMs = 3000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (fn()) return;
    await new Promise((r) => setTimeout(r, 15));
  }
  throw new Error("timed out waiting for condition");
}

console.log("Running speed-path regression tests...");

await test("GET /api/rooms fast-path preserves CORS, headers, 429 pre-block, and instant delist invalidation", async () => {
  const ctx = await startServer();
  try {
    // Create a listed room and connect host so it appears in /api/rooms.
    const createRes = await fetch(`${ctx.base}/api/rooms/create`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        origin: ORIGIN,
        "cf-connecting-ip": "198.51.100.10",
      },
      body: JSON.stringify({ title: "Speed Room", tag: "chill", name: "Host", listed: true }),
    });
    assert.equal(createRes.status, 201);
    const created = await createRes.json();

    const host = await connectWs(`${ctx.wsBase}/api/rooms/${created.door}/ws`, {
      origin: ORIGIN,
      "cf-connecting-ip": "198.51.100.10",
    });
    host.ws.send(JSON.stringify({ auth: { ticket: created.ticket } }));
    await waitFor(() => host.msgs.some((m) => m.authed === true));

    // First GET /api/rooms populates cache (cold miss).
    const r1 = await fetch(`${ctx.base}/api/rooms`, {
      headers: { origin: ORIGIN, "cf-connecting-ip": "198.51.100.11" },
    });
    assert.equal(r1.status, 200);
    assert.equal(r1.headers.get("access-control-allow-origin"), ORIGIN);
    assert.equal(r1.headers.get("x-content-type-options"), "nosniff");
    const j1 = await r1.json();
    assert.equal(j1.rooms.length, 1);
    assert.equal(j1.rooms[0].door, created.door);

    // Second GET /api/rooms hits server.mjs fast-path Buffer.
    const r2 = await fetch(`${ctx.base}/api/rooms`, {
      headers: { origin: ORIGIN, "cf-connecting-ip": "198.51.100.12" },
    });
    assert.equal(r2.status, 200);
    assert.equal(r2.headers.get("access-control-allow-origin"), ORIGIN);
    assert.equal(r2.headers.get("vary"), "Origin");
    assert.equal(r2.headers.get("x-content-type-options"), "nosniff");
    assert.ok(r2.headers.get("cache-control")?.includes("max-age=5"));
    const j2 = await r2.json();
    assert.deepEqual(j2, j1);

    // Disallowed origin gets no ACAO header on fast-path hit.
    const rBadOrigin = await fetch(`${ctx.base}/api/rooms`, {
      headers: { origin: "https://evil.example", "cf-connecting-ip": "198.51.100.13" },
    });
    assert.equal(rBadOrigin.status, 200);
    assert.equal(rBadOrigin.headers.get("access-control-allow-origin"), null);

    // Pre-blocked IP still gets 429 even while cache is warm.
    const lim = ctx.srv.runtime.env.ROOMS_LIST;
    const blockedKey = normalizeIp("198.51.100.99");
    for (let i = 0; i < lim.limitCount + 2; i++) {
      await lim.limit({ key: blockedKey });
    }
    const rBlocked = await fetch(`${ctx.base}/api/rooms`, {
      headers: { origin: ORIGIN, "cf-connecting-ip": "198.51.100.99" },
    });
    assert.equal(rBlocked.status, 429);

    // Owner delist invalidates the fast-path cache immediately!
    const delistRes = await fetch(`${ctx.base}/api/admin/room-review`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${OWNER_SECRET}`,
        "cf-connecting-ip": "198.51.100.1",
      },
      body: JSON.stringify({ door: created.door, action: "delist" }),
    });
    assert.equal(delistRes.status, 200);

    const r3 = await fetch(`${ctx.base}/api/rooms`, {
      headers: { origin: ORIGIN, "cf-connecting-ip": "198.51.100.14" },
    });
    assert.equal(r3.status, 200);
    const j3 = await r3.json();
    assert.equal(j3.rooms.length, 0, "delisted room must vanish immediately from fast-path");

    host.ws.close();
  } finally {
    await ctx.close();
  }
});

await test("Direct matchmaker path pairs users, enforces blocked_name, cross-vibe block, and 409 salt_expired", async () => {
  const ctx = await startServer();
  try {
    // Blocked name rejected with 400.
    const badName = await fetch(`${ctx.base}/api/match/chill/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.20" },
      body: JSON.stringify({ name: "fuck" }),
    });
    assert.equal(badName.status, 400);

    // User A enqueues -> waiting.
    const enqA = await fetch(`${ctx.base}/api/match/chill/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.21" },
      body: JSON.stringify({ name: "Alice" }),
    });
    assert.equal(enqA.status, 200);
    const jA = await enqA.json();
    assert.equal(jA.status, "waiting");

    // User B enqueues -> matched via direct DO calls!
    const enqB = await fetch(`${ctx.base}/api/match/chill/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.22" },
      body: JSON.stringify({ name: "Bob" }),
    });
    assert.equal(enqB.status, 200);
    const jB = await enqB.json();
    assert.equal(jB.status, "matched");
    assert.ok(jB.door.startsWith("duet_"));
    assert.ok(jB.ticket);
    assert.ok(jB.match_receipt);

    // User A polls status -> gets its matched ticket.
    const stA = await fetch(`${ctx.base}/api/match/chill/status`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.21" },
      body: JSON.stringify({ queue_token: jA.queue_token, epoch: jA.epoch }),
    });
    assert.equal(stA.status, 200);
    const resA = await stA.json();
    assert.equal(resA.status, "matched");
    assert.equal(resA.door, jB.door);

    // Both authenticate into the duet room over real WebSockets.
    const wsA = await connectWs(`${ctx.wsBase}/api/rooms/${jB.door}/ws`, {
      origin: ORIGIN,
      "cf-connecting-ip": "198.51.100.21",
    });
    const wsB = await connectWs(`${ctx.wsBase}/api/rooms/${jB.door}/ws`, {
      origin: ORIGIN,
      "cf-connecting-ip": "198.51.100.22",
    });
    wsA.ws.send(JSON.stringify({ auth: { ticket: resA.ticket } }));
    wsB.ws.send(JSON.stringify({ auth: { ticket: jB.ticket } }));
    await waitFor(() => wsA.msgs.some((m) => m.authed === true) && wsB.msgs.some((m) => m.authed === true));
    wsA.ws.close();
    wsB.ws.close();

    // User B blocks User A -> cross-vibe block prevents matching in house vibe!
    const blk = await fetch(`${ctx.base}/api/match/chill/block`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.22" },
      body: JSON.stringify({
        queue_token: jB.queue_token,
        peer_match_id: jB.peer_match_id,
        match_receipt: jB.match_receipt,
      }),
    });
    assert.equal(blk.status, 200);

    const hA = await fetch(`${ctx.base}/api/match/house/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.21" },
      body: JSON.stringify({ name: "Alice" }),
    });
    assert.equal((await hA.json()).status, "waiting");

    const hB = await fetch(`${ctx.base}/api/match/house/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.22" },
      body: JSON.stringify({ name: "Bob" }),
    });
    assert.equal((await hB.json()).status, "waiting", "cross-vibe block must prevent pairing via directCheckBlockedPairs");

    // Direct receipt store rejects expired/missing salt_id with 409 salt_expired.
    const dirStub = ctx.srv.runtime.env.DIRECTORY.get(ctx.srv.runtime.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const expiredRes = await dirStub[DIRECT_DO_CALL]("directStoreMatchReceipts", [
      { my_hash: "a".repeat(64), peer_hash: "b".repeat(64), peer_match_id: "pm1234567890", salt_id: 999999 },
    ], Date.now());
    assert.equal(expiredRes.ok, false);
    assert.equal(expiredRes.status, 409);
    assert.equal(expiredRes.error, "salt_expired");
  } finally {
    await ctx.close();
  }
});

await test("Pre-framed broadcast delivers valid small (<126B) and medium (>=126B) text frames to multiple real ws clients", async () => {
  const ctx = await startServer();
  try {
    // Enable chat via admin endpoint so chat broadcasts exercise broadcastAuthed.
    const chatOn = await fetch(`${ctx.base}/api/admin/chat-kill`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${OWNER_SECRET}`,
        "cf-connecting-ip": "198.51.100.1",
      },
      body: JSON.stringify({ disabled: false }),
    });
    assert.equal(chatOn.status, 200);

    const createRes = await fetch(`${ctx.base}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.30" },
      body: JSON.stringify({ title: "Broadcast Room", tag: "chill", name: "Host", listed: false }),
    });
    const created = await createRes.json();

    const host = await connectWs(`${ctx.wsBase}/api/rooms/${created.door}/ws`, {
      origin: ORIGIN,
      "cf-connecting-ip": "198.51.100.30",
    });
    host.ws.send(JSON.stringify({ auth: { ticket: created.ticket } }));
    await waitFor(() => host.msgs.some((m) => m.authed === true));

    const listeners = [];
    for (let i = 0; i < 4; i++) {
      const jr = await fetch(`${ctx.base}/api/rooms/${created.door}/join`, {
        method: "POST",
        headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": `198.51.100.${31 + i}` },
        body: JSON.stringify({ name: `L${i}` }),
      });
      const jd = await jr.json();
      const l = await connectWs(`${ctx.wsBase}/api/rooms/${created.door}/ws`, {
        origin: ORIGIN,
        "cf-connecting-ip": `198.51.100.${31 + i}`,
      });
      l.ws.send(JSON.stringify({ auth: { ticket: jd.ticket } }));
      await waitFor(() => l.msgs.some((m) => m.authed === true));
      listeners.push(l);
    }

    // Small payload (<126B frame)
    host.ws.send(JSON.stringify({ chat: { text: "hi" } }));
    // Medium payload (>=126B frame, exercises 2-byte extended length header)
    const longMsg = "hello world ".repeat(14).trim();
    host.ws.send(JSON.stringify({ chat: { text: longMsg } }));

    for (const l of listeners) {
      await waitFor(() => l.msgs.some((m) => m.chat?.text === "hi"));
      await waitFor(() => l.msgs.some((m) => m.chat?.text === longMsg));
    }

    host.ws.close();
    for (const l of listeners) l.ws.close();
  } finally {
    await ctx.close();
  }
});

await test("Item 1: directGetLiveSalts pulls forward a 1-hour alarm to 2-min salt idle_at and erases unused salt", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-salt-alarm-"));
  let fakeNow = 1_780_600_000_000;
  const origNow = Date.now;
  Date.now = () => fakeNow;
  const rt = await createNodeRuntime({
    dataDir: dir,
    nowFn: () => fakeNow,
    idleSweepMs: 0,
    erasureTruncateMs: 0,
    env: {
      PUBLIC_ROOMS_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET: OWNER_SECRET,
      ALLOWED_ORIGINS: ORIGIN,
    },
  });
  try {
    const dirStub = rt.env.DIRECTORY.get(rt.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const dirHost = rt.env.DIRECTORY._getOrCreateHost(DIRECTORY_NAME);
    dirHost.instance.ensureSchema();
    // Arm a far-future 1-hour alarm (e.g. room_hide or 24h block) before requesting salts.
    const oneHourLater = fakeNow + 3600_000;
    await dirHost.storage.setAlarm(oneHourLater);
    dirHost.instance._nextAlarmAt = oneHourLater;

    const live = await dirStub[DIRECT_DO_CALL]("directGetLiveSalts", fakeNow);
    assert.ok(live.active && typeof live.active.salt_id === "number");
    const armedAt = await dirHost.storage.getAlarm();
    assert.ok(
      armedAt !== null && armedAt <= fakeNow + SALT_IDLE_GRACE_MS + 1000,
      `alarm must be pulled forward to <= 2m idle_at, got delta=${armedAt ? armedAt - fakeNow : null}ms`,
    );

    // Advance past 2-minute idle grace + fire alarm -> unused salt must be erased!
    fakeNow += SALT_IDLE_GRACE_MS + 2000;
    await rt.fireDueAlarms();
    const remaining = rt.dirDb.prepare("SELECT COUNT(*) AS c FROM match_block_salts").get().c;
    assert.equal(remaining, 0, "unused salt must be erased after 2-minute idle grace");
  } finally {
    Date.now = origNow;
    rt.checkpointAndClose();
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

await test("Item 2: direct* DO methods enforce origin, name, size, door, receipt, and 30m TTL checks", async () => {
  const ctx = await startServer();
  try {
    // 1) directEnqueue refuses disallowed Origin with 403.
    const badOrigin = await fetch(`${ctx.base}/api/match/chill/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: "https://evil.example", "cf-connecting-ip": "198.51.100.40" },
      body: JSON.stringify({ name: "Alice" }),
    });
    assert.equal(badOrigin.status, 403);
    assert.equal((await badOrigin.json()).error, "origin_not_allowed");

    // 2) directInitDuetPair refuses blocked nameA AND blocked nameB (second name) with 400 blocked_name,
    //    and ignores invalid duet door format ("../evil").
    const roomStub = ctx.srv.runtime.env.PUBLIC_ROOMS.get(ctx.srv.runtime.env.PUBLIC_ROOMS.idFromName("duet_testdirect01"));
    const badDuetA = await roomStub[DIRECT_DO_CALL]("directInitDuetPair", {
      door: "duet_testdirect01",
      nameA: "fuck",
      nameB: "Bob",
      now: Date.now(),
    });
    assert.equal(badDuetA.ok, false);
    assert.equal(badDuetA.status, 400);
    assert.equal(badDuetA.error, "blocked_name");

    const badDuetB = await roomStub[DIRECT_DO_CALL]("directInitDuetPair", {
      door: "duet_testdirect01",
      nameA: "Alice",
      nameB: "fuck",
      now: Date.now(),
    });
    assert.equal(badDuetB.ok, false);
    assert.equal(badDuetB.status, 400);
    assert.equal(badDuetB.error, "blocked_name");

    const badDoorRoomStub = ctx.srv.runtime.env.PUBLIC_ROOMS.get(ctx.srv.runtime.env.PUBLIC_ROOMS.idFromName("duet_baddoor01"));
    const badDoorRes = await badDoorRoomStub[DIRECT_DO_CALL]("directInitDuetPair", {
      door: "../evil",
      nameA: "Alice",
      nameB: "Bob",
      now: Date.now(),
    });
    assert.notEqual(badDoorRes.door, "../evil", "invalid duet door format must never be stored on room");

    // 3) directRegisterActiveRoom refuses invalid door with 400 bad_door.
    const dirStub = ctx.srv.runtime.env.DIRECTORY.get(ctx.srv.runtime.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const badDoor = await dirStub[DIRECT_DO_CALL]("directRegisterActiveRoom", "../bad", true, Date.now());
    assert.equal(badDoor.ok, false);
    assert.equal(badDoor.status, 400);
    assert.equal(badDoor.error, "bad_door");

    // 4) directCheckBlockedPairs ignores >140-char pair keys (size cap) AND ignores expired blocks (expires_at <= now).
    const hugeKey = "x".repeat(141);
    const expiredKey = `${"c".repeat(64)}\0${"d".repeat(64)}`;
    ctx.srv.runtime.dirDb.prepare("INSERT INTO match_blocks (pair_key, blocker_hash, salt_id, expires_at) VALUES (?, ?, ?, ?)").run(
      hugeKey,
      "h".repeat(64),
      1,
      Date.now() + 60_000,
    );
    ctx.srv.runtime.dirDb.prepare("INSERT INTO match_blocks (pair_key, blocker_hash, salt_id, expires_at) VALUES (?, ?, ?, ?)").run(
      expiredKey,
      "c".repeat(64),
      1,
      Date.now() - 10_000,
    );
    const blocked = await dirStub[DIRECT_DO_CALL]("directCheckBlockedPairs", [hugeKey, expiredKey], Date.now());
    assert.deepEqual(blocked, [], ">140-char pair key and expired blocks must be filtered out");

    // 5) directStoreMatchReceipts:
    //    - refuses non-integer salt_id (salt-id type)
    //    - refuses non-string peer_hash / peer_match_id (hash type)
    //    - refuses invalid activeDoor format ("../bad" must not enter active_rooms)
    //    - extends salt idle_at to >= exp + SALT_IDLE_GRACE_MS (salt-life extension)
    //    - prunes expired rows when pruneStale interval elapsed (pruning)
    //    - caps receipt TTL at 30 minutes
    const live = await dirStub[DIRECT_DO_CALL]("directGetLiveSalts", Date.now());
    const badSaltType = await dirStub[DIRECT_DO_CALL]("directStoreMatchReceipts", [
      { my_hash: "a".repeat(64), peer_hash: "b".repeat(64), peer_match_id: "pm1234567890", salt_id: String(live.active.salt_id) },
    ], Date.now());
    assert.equal(badSaltType.ok, false);
    assert.equal(badSaltType.status, 400);

    const badHashType = await dirStub[DIRECT_DO_CALL]("directStoreMatchReceipts", [
      { my_hash: "a".repeat(64), peer_hash: 12345, peer_match_id: "pm1234567890", salt_id: live.active.salt_id },
    ], Date.now());
    assert.equal(badHashType.ok, false);
    assert.equal(badHashType.status, 400);

    // Seed an expired receipt and advance > 5s so pruneStale runs inside directStoreMatchReceipts.
    const tNow = Date.now() + 10_000;
    ctx.srv.runtime.dirDb.prepare(
      "INSERT INTO match_receipts (receipt_id, my_hash, peer_hash, peer_match_id, salt_id, expires_at) VALUES (?, ?, ?, ?, ?, ?)",
    ).run("expired_receipt_test_0000000001", "a".repeat(64), "b".repeat(64), "pm0000000001", live.active.salt_id, tNow - 5_000);

    const okRec = await dirStub[DIRECT_DO_CALL]("directStoreMatchReceipts", [
      { my_hash: "a".repeat(64), peer_hash: "b".repeat(64), peer_match_id: "pm1234567890", salt_id: live.active.salt_id },
    ], tNow, "../bad");
    assert.equal(okRec.ok, true);
    assert.ok(okRec.expires_at <= tNow + MATCH_RECEIPT_TTL_MS, "receipt TTL must be capped at 30 minutes");

    const badActiveRow = ctx.srv.runtime.dirDb.prepare("SELECT door FROM active_rooms WHERE door = ?").get("../bad");
    assert.equal(badActiveRow, undefined, "invalid activeDoor must never be inserted into active_rooms");

    const saltRow = ctx.srv.runtime.dirDb.prepare("SELECT idle_at FROM match_block_salts WHERE salt_id = ?").get(live.active.salt_id);
    assert.ok(
      Number(saltRow.idle_at) >= okRec.expires_at + SALT_IDLE_GRACE_MS,
      `salt idle_at must be extended to >= exp + SALT_IDLE_GRACE_MS, got ${saltRow.idle_at}`,
    );

    const prunedRow = ctx.srv.runtime.dirDb.prepare("SELECT receipt_id FROM match_receipts WHERE receipt_id = ?").get("expired_receipt_test_0000000001");
    assert.equal(prunedRow, undefined, "directStoreMatchReceipts must prune expired receipts");

    // 6) directEnqueue returns 503 not_configured when a required binding (PUBLIC_ROOMS) is missing.
    const mmStub = ctx.srv.runtime.env.MATCHMAKER.get(ctx.srv.runtime.env.MATCHMAKER.idFromName("vibe:chill"));
    const mmHost = ctx.srv.runtime.env.MATCHMAKER._getOrCreateHost("vibe:chill");
    const savedRooms = mmHost.instance.env.PUBLIC_ROOMS;
    mmHost.instance.env.PUBLIC_ROOMS = null;
    try {
      const unconfRes = await mmStub[DIRECT_DO_CALL](
        "directEnqueue",
        new Request("https://matchmaker/enqueue", {
          method: "POST",
          headers: { origin: ORIGIN, "cf-connecting-ip": "198.51.100.41" },
        }),
        { ok: true, body: { name: "Alice" } },
      );
      assert.equal(unconfRes.status, 503, "directEnqueue must return 503 when not configured");
    } finally {
      mmHost.instance.env.PUBLIC_ROOMS = savedRooms;
    }
  } finally {
    await ctx.close();
  }
});

await test("Item 3: parsePositiveInt / parseNonNegativeInt enforce real frame & buffer limits even on NaN env values", async () => {
  assert.equal(parsePositiveInt("not-a-number", 16384), 16384);
  assert.equal(parsePositiveInt("", 16384), 16384);
  assert.equal(parsePositiveInt("0", 16384), 16384);
  assert.equal(parsePositiveInt("-5", 16384), 16384);
  assert.equal(parseNonNegativeInt("0", 5000), 0);
  assert.equal(parseNonNegativeInt("not-a-number", 5000), 5000);
  assert.equal(parseNonNegativeInt("", 5000), 5000);
  assert.equal(parseNonNegativeInt("-1", 5000), 5000);

  // Boot server with empty / NaN / negative buffer & frame env vars -> defaults must STILL enforce real limits!
  const ctx = await startServer({
    MAX_FRAME_BYTES: "",
    MAX_BUFFERED_BYTES: "not-a-number",
    MAX_GLOBAL_BUFFERED_BYTES: "not-a-number",
    LISTEN_BACKLOG: "0",
    HARD_SHUTDOWN_MS: "bad",
    DRAIN_MS: "0",
    WS_PING_INTERVAL_MS: "0",
  });
  try {
    const cr = await fetch(`${ctx.base}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.55" },
      body: JSON.stringify({ title: "Parse Limits", tag: "chill", name: "Host", listed: false }),
    });
    const cd = await cr.json();
    assert.equal(cr.status, 201);

    const ws = await new Promise((resolve, reject) => {
      const s = new WebSocket(`${ctx.wsBase}/api/rooms/${cd.door}/ws`, {
        headers: { origin: ORIGIN, "cf-connecting-ip": "198.51.100.55" },
      });
      s.once("open", () => resolve(s));
      s.once("error", reject);
    });
    ws.send(JSON.stringify({ auth: { ticket: cd.ticket } }));
    await new Promise((r) => setTimeout(r, 80));

    // Verify server RelayWebSocket kept the real DEFAULT_MAX_BUFFERED_BYTES and DEFAULT_MAX_GLOBAL_BUFFERED_BYTES (not NaN!).
    const roomHost = ctx.srv.runtime.env.PUBLIC_ROOMS._hosts.get(cd.door);
    const serverWs = [...roomHost.sockets][0];
    assert.equal(
      serverWs._maxBufferedBytes,
      DEFAULT_MAX_BUFFERED_BYTES,
      `MAX_BUFFERED_BYTES=NaN must fall back to ${DEFAULT_MAX_BUFFERED_BYTES}, got ${serverWs._maxBufferedBytes}`,
    );
    assert.equal(
      serverWs._globalBudget.maxTotalBytes,
      DEFAULT_MAX_GLOBAL_BUFFERED_BYTES,
      `MAX_GLOBAL_BUFFERED_BYTES=NaN must fall back to ${DEFAULT_MAX_GLOBAL_BUFFERED_BYTES}, got ${serverWs._globalBudget.maxTotalBytes}`,
    );

    // Verify MAX_FRAME_BYTES="" still enforces the 16 KB transport-level ws maxPayload limit
    // (bare Number("")===0 disables ws maxPayload, allowing a 24 KB frame to reach webSocketMessage!).
    let reachedRoomHandler = 0;
    const origRoomMsg = roomHost.instance.webSocketMessage.bind(roomHost.instance);
    roomHost.instance.webSocketMessage = async (s, msg) => {
      reachedRoomHandler++;
      return await origRoomMsg(s, msg);
    };
    const closeCode = await new Promise((resolve) => {
      const t = setTimeout(() => resolve("still_open"), 1500);
      ws.once("close", (code) => {
        clearTimeout(t);
        resolve(code);
      });
      ws.send("x".repeat(24 * 1024));
    });
    assert.equal(closeCode, 1009, `MAX_FRAME_BYTES="" must still close oversized frame with 1009, got ${closeCode}`);
    assert.equal(reachedRoomHandler, 0, "oversized frame must be rejected at ws transport layer, never reaching webSocketMessage");
  } finally {
    await ctx.close();
  }
});

console.log(`\nSpeed-path tests: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
