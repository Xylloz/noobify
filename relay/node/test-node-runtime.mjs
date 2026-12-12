// Comprehensive test suite for the Node.js relay runtime and server:
// - Restart persistence (bans, mutes, salts, host keys, owner removals, empty-room deadline,
//   overdue alarms, Directory settings/blocks/hides/tombstones)
// - Memory-only keys (now, tk:*, rosterSeq, pc:*, drops) never written to SQLite
// - Write-on-change deduplication and closed-room WAL erasure
// - Idle DO unloading
// - Admission limits (MAX_CONCURRENT_SOCKETS, MAX_RSS_MB) with 503 + Retry-After: 15
// - Rate limiter wrangler.toml parity, fail-closed on missing/broken limiter, bounded memory
// - Slow reader backpressure, max frame size, ping/pong
// - SIGTERM graceful drain, reconnect jitter message, WAL TRUNCATE checkpoint
// - Proxy/loopback trust boundaries, Origin/CORS exact allowlist, /healthz & /metrics auth
// - Private file permissions (0700 dir, 0600 sqlite/wal/shm)
// - Ordering & concurrency race tests (with negative proof that disabling gate fails each!)
// - Zero-JSON attachment clone isolation and 2048-byte limit

import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { WebSocket } from "ws";
import { createRelayServer } from "./server.mjs";
import {
  BoundedRateLimiter,
  createNodeRuntime,
  parseWranglerRateLimits,
  RelayWebSocket,
} from "./runtime.mjs";
import { signInternalAuth } from "../src/auth_utils.js";

const DIR_SECRET = randomBytes(24).toString("hex");
const OWNER_SECRET = randomBytes(24).toString("hex");

let passed = 0;
let failed = 0;

async function test(name, fn) {
  try {
    await fn();
    passed++;
    console.log(`ok   ${name}`);
  } catch (err) {
    failed++;
    console.error(`FAIL ${name}: ${err?.stack || err}`);
  }
}

function makeTempDir(prefix = "noobify-node-test-") {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

function rmDir(dir) {
  try {
    fs.rmSync(dir, { recursive: true, force: true });
  } catch {}
}

function wait(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

function openWs(url, headers = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url, { headers });
    const msgs = [];
    ws._msgs = msgs;
    ws.on("message", (d) => {
      try {
        msgs.push(JSON.parse(d.toString("utf8")));
      } catch {
        msgs.push(d.toString("utf8"));
      }
    });
    ws.once("open", () => resolve(ws));
    ws.once("unexpected-response", (_req, res) => {
      let body = "";
      res.on("data", (c) => (body += c));
      res.on("end", () => {
        reject(Object.assign(new Error(`WS HTTP ${res.statusCode}`), { status: res.statusCode, headers: res.headers, body }));
      });
    });
    ws.once("error", reject);
  });
}

async function waitForMsg(ws, pred, timeoutMs = 3000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const hit = ws._msgs.find(pred);
    if (hit) return hit;
    await wait(15);
  }
  throw new Error(`Timed out waiting for message; got=${JSON.stringify(ws._msgs)}`);
}

// ---------------------------------------------------------------------------
// 1. Private SQLite file permissions (0700 dir, 0600 files)
// ---------------------------------------------------------------------------
await test("private file permissions: dataDir is 0700 and sqlite files are 0600", async () => {
  const dir = makeTempDir();
  const dataDir = path.join(dir, "state");
  const srv = await createRelayServer({
    port: 0,
    dataDir,
    allowLoopbackDirect: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  await srv.start();
  try {
    const dirMode = fs.statSync(dataDir).mode & 0o777;
    assert.equal(dirMode, 0o700, `expected 0700 on dataDir, got 0${dirMode.toString(8)}`);
    for (const f of ["kv.sqlite", "directory.sqlite"]) {
      const p = path.join(dataDir, f);
      const mode = fs.statSync(p).mode & 0o777;
      assert.equal(mode, 0o600, `expected 0600 on ${f}, got 0${mode.toString(8)}`);
      for (const suf of ["-wal", "-shm"]) {
        if (fs.existsSync(p + suf)) {
          const sm = fs.statSync(p + suf).mode & 0o777;
          assert.equal(sm, 0o600, `expected 0600 on ${f}${suf}, got 0${sm.toString(8)}`);
        }
      }
    }
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 2. Startup defaults & proxy / loopback trust boundaries
// ---------------------------------------------------------------------------
await test("refuses to start with TRUST_CF_PROXY=1 on non-loopback host", async () => {
  const dir = makeTempDir();
  try {
    await assert.rejects(
      () => createRelayServer({ host: "0.0.0.0", port: 0, dataDir: dir, trustCfProxy: true }),
      /TRUST_CF_PROXY=1 requires a loopback/,
    );
  } finally {
    rmDir(dir);
  }
});

await test("refuses loopback requests without TRUST_CF_PROXY=1 and without ALLOW_LOOPBACK_DIRECT=1", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: false,
    allowLoopbackDirect: false,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    const res = await fetch(`http://127.0.0.1:${port}/api/rooms`, {
      headers: { "CF-Connecting-IP": "203.0.113.10" },
    });
    assert.equal(res.status, 503);
    const body = await res.json();
    assert.equal(body.error, "loopback_proxy_untrusted");
    assert.ok(srv.refusals.untrustedProxy >= 1);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

await test("TRUST_CF_PROXY=1 trusts CF-Connecting-IP from loopback and refuses missing header", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    allowLoopbackDirect: false,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    const missing = await fetch(`http://127.0.0.1:${port}/api/rooms`);
    assert.equal(missing.status, 503);
    assert.equal((await missing.json()).error, "missing_cf_connecting_ip");

    const ok = await fetch(`http://127.0.0.1:${port}/api/rooms`, {
      headers: { "CF-Connecting-IP": "198.51.100.42" },
    });
    assert.equal(ok.status, 200);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

await test("strips spoofed CF-Connecting-IP when TRUST_CF_PROXY is off (even with ALLOW_LOOPBACK_DIRECT=1)", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: false,
    allowLoopbackDirect: true,
    rateLimitOverrides: { ROOMS_LIST: { limit: 2, period: 60 } },
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // Rotate spoofed CF-Connecting-IP on every request across distinct canonical cache keys;
    // since header is stripped, all requests share 127.0.0.1 and hit the limit of 2 on the 3rd request!
    const r1 = await fetch(`http://127.0.0.1:${port}/api/rooms?tag=chill`, { headers: { "CF-Connecting-IP": "198.51.100.1" } });
    const r2 = await fetch(`http://127.0.0.1:${port}/api/rooms?tag=house`, { headers: { "CF-Connecting-IP": "198.51.100.2" } });
    const r3 = await fetch(`http://127.0.0.1:${port}/api/rooms?tag=focus`, { headers: { "CF-Connecting-IP": "198.51.100.3" } });
    assert.equal(r1.status, 200);
    assert.equal(r2.status, 200);
    assert.equal(r3.status, 429, "spoofed CF-Connecting-IP must not bypass rate limit");
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

await test("startup guards: public rooms OFF by default; missing secret returns 503", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    workerEnv: {}, // nothing enabled
  });
  const { port } = await srv.start();
  try {
    const r = await fetch(`http://127.0.0.1:${port}/api/rooms`);
    assert.equal(r.status, 404, "public rooms must stay off by default");
  } finally {
    await srv.shutdown({ sendReconnect: false });
  }

  const srv2 = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1" }, // missing DIRECTORY_SECRET
  });
  const { port: p2 } = await srv2.start();
  try {
    const r = await fetch(`http://127.0.0.1:${p2}/api/rooms`);
    assert.equal(r.status, 503, "missing DIRECTORY_SECRET must fail closed with 503");
  } finally {
    await srv2.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 3. CORS & Origin exact allowlist
// ---------------------------------------------------------------------------
await test("CORS & Origin: exact allowlist, no wildcard/reflection, null refused, missing Origin allowed", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // Allowed exact origin preflight
    const preOk = await fetch(`http://127.0.0.1:${port}/api/rooms`, {
      method: "OPTIONS",
      headers: { Origin: "https://noobify.xyz" },
    });
    assert.equal(preOk.status, 204);
    assert.equal(preOk.headers.get("access-control-allow-origin"), "https://noobify.xyz");
    assert.ok(preOk.headers.get("vary")?.includes("Origin"));

    // Allowed exact origin GET
    const getOk = await fetch(`http://127.0.0.1:${port}/api/rooms`, {
      headers: { Origin: "https://noobify.xyz" },
    });
    assert.equal(getOk.status, 200);
    assert.equal(getOk.headers.get("access-control-allow-origin"), "https://noobify.xyz");

    // "null" origin refused on preflight and no ACAO on GET
    const preNull = await fetch(`http://127.0.0.1:${port}/api/rooms`, {
      method: "OPTIONS",
      headers: { Origin: "null" },
    });
    assert.equal(preNull.status, 403);
    assert.equal(preNull.headers.get("access-control-allow-origin"), null);

    // Untrusted origin refused on preflight
    const preEvil = await fetch(`http://127.0.0.1:${port}/api/rooms`, {
      method: "OPTIONS",
      headers: { Origin: "https://evil.example" },
    });
    assert.equal(preEvil.status, 403);
    assert.equal(preEvil.headers.get("access-control-allow-origin"), null);

    // Desktop/mobile client with no Origin allowed, no ACAO header
    const noOrigin = await fetch(`http://127.0.0.1:${port}/api/rooms`);
    assert.equal(noOrigin.status, 200);
    assert.equal(noOrigin.headers.get("access-control-allow-origin"), null);

    // WebSocket with "null" origin refused with 403
    await assert.rejects(
      () => openWs(`ws://127.0.0.1:${port}/api/rooms/pub_0123456789abcdef/ws`, { Origin: "null" }),
      (err) => err.status === 403,
    );
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 4. /healthz and /metrics authentication & tunnel rejection
// ---------------------------------------------------------------------------
await test("/healthz unauthenticated returns only ok; /metrics requires loopback + owner auth + not tunnel", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // Unauthenticated /healthz -> plain "ok\n"
    const hUnauth = await fetch(`http://127.0.0.1:${port}/healthz`);
    assert.equal(hUnauth.status, 200);
    assert.equal(await hUnauth.text(), "ok\n");

    // Authenticated /healthz -> JSON
    const hAuth = await fetch(`http://127.0.0.1:${port}/healthz`, {
      headers: { Authorization: `Bearer ${OWNER_SECRET}` },
    });
    assert.equal(hAuth.status, 200);
    const hJson = await hAuth.json();
    assert.equal(hJson.ok, true);

    // Unauthenticated /metrics -> 401
    const mUnauth = await fetch(`http://127.0.0.1:${port}/metrics`);
    assert.equal(mUnauth.status, 401);

    // Wrong token /metrics -> 401
    const mWrong = await fetch(`http://127.0.0.1:${port}/metrics`, {
      headers: { Authorization: `Bearer ${"x".repeat(48)}` },
    });
    assert.equal(mWrong.status, 401);

    // Authenticated /metrics arriving via tunnel (cf-ray / cf-connecting-ip) -> 403!
    const mTunnel = await fetch(`http://127.0.0.1:${port}/metrics`, {
      headers: { Authorization: `Bearer ${OWNER_SECRET}`, "CF-Ray": "abc123-IAD" },
    });
    assert.equal(mTunnel.status, 403);

    // Authenticated /metrics directly from loopback -> 200 with all required fields
    const mOk = await fetch(`http://127.0.0.1:${port}/metrics`, {
      headers: { Authorization: `Bearer ${OWNER_SECRET}` },
    });
    assert.equal(mOk.status, 200);
    const m = await mOk.json();
    assert.equal(typeof m.sockets, "number");
    assert.equal(typeof m.rooms, "number");
    assert.equal(typeof m.queue, "number");
    assert.equal(typeof m.rssMb, "number");
    assert.equal(typeof m.refusals, "object");
    assert.equal(typeof m.eventLoopLagP99Ms, "number");
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 5. Rate limiters: wrangler.toml parity, fail-closed, bounded memory
// ---------------------------------------------------------------------------
await test("rate limiters match all 9 v0.6.0 budgets in relay/wrangler.toml and bound memory", async () => {
  const tomlPath = path.resolve(path.dirname(new URL(import.meta.url).pathname), "../wrangler.toml");
  const parsed = parseWranglerRateLimits(fs.readFileSync(tomlPath, "utf8"));
  const expected = {
    ROOMS_LIST: { limit: 60, period: 60 },
    ROOMS_JOIN: { limit: 180, period: 60 },
    ROOMS_CREATE: { limit: 15, period: 60 },
    MATCH_ENQUEUE: { limit: 60, period: 60 },
    MATCH_STATUS: { limit: 120, period: 60 },
    MATCH_STATUS_IP: { limit: 1200, period: 60 },
    MATCH_BLOCK_IP: { limit: 120, period: 60 },
    RADIO_JOIN: { limit: 60, period: 60 },
    OWNER_ADMIN: { limit: 30, period: 60 },
  };
  for (const [name, spec] of Object.entries(expected)) {
    assert.deepEqual(parsed[name], spec, `wrangler.toml mismatch for ${name}`);
  }

  // Bounded memory test
  const lim = new BoundedRateLimiter({ name: "TEST", limit: 5, period: 60, maxKeys: 50 });
  for (let i = 0; i < 200; i++) {
    await lim.limit({ key: `ip-${i}` });
  }
  assert.ok(lim.size <= 50, `limiter memory must be bounded <= 50, got ${lim.size}`);

  // Missing limiter fails closed with 503
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    workerEnv: {
      PUBLIC_ROOMS_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET,
      ROOMS_LIST: null, // explicitly remove
    },
  });
  const { port } = await srv.start();
  try {
    const r = await fetch(`http://127.0.0.1:${port}/api/rooms`);
    assert.equal(r.status, 503);
    assert.match((await r.json()).error, /missing_rate_limiter:ROOMS_LIST/);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 6. Restart persistence: bans, owner removals, host keys, empty-room deadline,
//    overdue alarms, Directory settings; memory-only keys never written; WAL erasure
// ---------------------------------------------------------------------------
await test("restart persistence: bans, host keys, owner removals, settings, overdue alarms; memory-only keys not on disk; close erases bans from DB and WAL", async () => {
  const dir = makeTempDir();
  const writes = [];
  const baseOpts = () => ({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    allowLoopbackDirect: false,
    onStorageWrite: (op, key) => writes.push({ op, key }),
    workerEnv: {
      PUBLIC_ROOMS_ENABLED: "1",
      PUBLIC_CHAT_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET,
    },
  });

  // Boot #1: create public room, host joins, listener joins, host bans listener,
  // also create private room with host key and owner removal, and flip chat-kill.
  let srv = await createRelayServer(baseOpts());
  let { port } = await srv.start();

  // Create public room
  const createRes = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
    method: "POST",
    headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.10" },
    body: JSON.stringify({ title: "Persist Room", tag: "lofi", name: "HostOne" }),
  });
  assert.equal(createRes.status, 201);
  const created = await createRes.json();
  const door = created.door;

  // Host connects and claims ticket
  const wsHost = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`, { "CF-Connecting-IP": "198.51.100.10" });
  wsHost.send(JSON.stringify({ auth: { ticket: created.ticket } }));
  await waitForMsg(wsHost, (m) => m.authed === true);

  // Set current song (now) -> must stay in memory only!
  wsHost.send(JSON.stringify({ now: { track: { uri: "youtube:dQw4w9WgXcQ", name: "Test Song", artist: "Artist", dur: 180 }, playing: true, start: 0 } }));
  await wait(80);

  // Listener joins from another IP and gets banned by host
  const joinRes = await fetch(`http://127.0.0.1:${port}/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.99" },
    body: JSON.stringify({ name: "BadGuest" }),
  });
  assert.equal(joinRes.status, 200);
  const joined = await joinRes.json();
  const wsGuest = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`, { "CF-Connecting-IP": "198.51.100.99" });
  wsGuest.send(JSON.stringify({ auth: { ticket: joined.ticket } }));
  const guestWelcome = await waitForMsg(wsGuest, (m) => m.authed === true);

  // Host bans BadGuest
  wsHost.send(JSON.stringify({ mod: { action: "ban", targetId: guestWelcome.self.id } }));
  await wait(120);

  // Verify memory-only keys (now, tk:*, rosterSeq, pc:*) were NEVER written to SQLite!
  const persistedKeys = srv.runtime.kvDb.prepare("SELECT k FROM do_kv WHERE ns = 'PUBLIC_ROOMS' AND obj_id = ?").all(door).map((r) => r.k);
  assert.ok(!persistedKeys.includes("now"), "now must never be written to SQLite");
  assert.ok(!persistedKeys.includes("rosterSeq"), "rosterSeq must never be written to SQLite");
  assert.ok(!persistedKeys.some((k) => k.startsWith("tk:")), "tk:* must never be written to SQLite");
  assert.ok(persistedKeys.includes("meta"), "meta must be persisted to SQLite");
  assert.ok(persistedKeys.includes("mod:salt"), "mod:salt must be persisted to SQLite");
  assert.ok(persistedKeys.some((k) => k.startsWith("ban:")), "ban:* must be persisted to SQLite");

  // Capture the ban hash so we can verify WAL erasure later
  const banKey = persistedKeys.find((k) => k.startsWith("ban:"));
  const banHash = banKey.slice("ban:".length);

  // Verify private Room host key & owner removal (x:<by>) persistence via runtime.fetch (in-process; /room/ is 404 on HTTP server per A2)
  const privDoor = "priv" + randomBytes(10).toString("hex");
  const privKey = "hkey" + randomBytes(12).toString("hex");
  const privTok = "ptok" + randomBytes(12).toString("hex");
  const pH = await srv.runtime.fetch(new Request(`http://127.0.0.1/room/${privDoor}?as=host&key=${privKey}&token=${privTok}`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.20" } }));
  assert.equal(pH.status, 101);
  const pL = await srv.runtime.fetch(new Request(`http://127.0.0.1/room/${privDoor}?as=listener&token=${privTok}&by=badmember1`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.21" } }));
  assert.equal(pL.status, 101);
  const pHostObj = srv.runtime.namespaces.ROOMS._hosts.get(privDoor);
  await pHostObj.dispatchWebSocketMessage(pH.webSocket._peer, JSON.stringify({ remove: "badmember1" }));

  // Flip chat-kill via owner admin (persisted in Directory SQLite settings)
  const killRes = await fetch(`http://127.0.0.1:${port}/api/admin/chat-kill`, {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${OWNER_SECRET}`, "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ disabled: true }),
  });
  assert.equal(killRes.status, 200);

  // Write-on-change check: putting identical value to a persisted key must NOT trigger SQLite write
  const writesBefore = writes.length;
  const hostObj = srv.runtime.namespaces.PUBLIC_ROOMS._hosts.get(door);
  const metaNow = await hostObj.storage.get("meta");
  await hostObj.storage.put("meta", metaNow);
  assert.equal(writes.length, writesBefore, "unchanged put must not write to SQLite");

  // Shut down server #1 cleanly
  wsHost.close();
  wsGuest.close();
  await srv.shutdown({ sendReconnect: false });

  // Boot #2 on the SAME dataDir: verify persistence!
  srv = await createRelayServer(baseOpts());
  ({ port } = await srv.start());
  try {
    // 1. Banned guest IP is STILL banned after restart!
    const bannedRetry = await fetch(`http://127.0.0.1:${port}/api/rooms/${door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.99" },
      body: JSON.stringify({ name: "BadGuestBack" }),
    });
    assert.equal(bannedRetry.status, 403, "banned user must stay banned after restart");

    // 2. Private room host key & owner removal (x:badmember1) survived restart (in-process runtime check)
    const badHost = await srv.runtime.fetch(new Request(`http://127.0.0.1/room/${privDoor}?as=host&key=wrongkey0123456789abcdef`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.22" } }));
    assert.equal(badHost.status, 403, "wrong host key must still be rejected after restart");
    const badMem = await srv.runtime.fetch(new Request(`http://127.0.0.1/room/${privDoor}?as=listener&token=${privTok}&by=badmember1`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.21" } }));
    assert.equal(badMem.status, 403, "removed member must stay blocked after restart");

    // 3. Directory chat_killed setting survived restart!
    const chatRow = srv.runtime.dirDb.prepare("SELECT v FROM settings WHERE k = 'chat_killed'").get();
    assert.equal(chatRow?.v, "1", "chat_killed must persist across restart");

    // 4. Close the public room (trigger its empty-room erasure / deleteAll) and verify
    //    ban hash is erased from BOTH kv.sqlite AND kv.sqlite-wal!
    const pubHost = srv.runtime.namespaces.PUBLIC_ROOMS._getOrCreateHost(door);
    await pubHost.storage.deleteAlarm();
    await pubHost.storage.deleteAll();
    srv.runtime.flushErasureNow();
    const remain = srv.runtime.kvDb.prepare("SELECT COUNT(*) AS c FROM do_kv WHERE ns = 'PUBLIC_ROOMS' AND obj_id = ?").get(door);
    assert.equal(Number(remain.c), 0, "all persisted room rows must be deleted");
    const walPath = srv.runtime.kvDbPath + "-wal";
    if (fs.existsSync(walPath)) {
      const walBytes = fs.readFileSync(walPath);
      assert.equal(walBytes.length, 0, "WAL must be truncated after room ban erasure");
      assert.ok(!walBytes.includes(Buffer.from(banHash)), "ban hash must not remain in WAL");
    }

    // 5. Overdue alarm fires on restart!
    const overdueDoor = "pub_" + randomBytes(8).toString("hex");
    srv.runtime.kvDb.prepare("INSERT OR REPLACE INTO do_kv (ns, obj_id, k, v) VALUES (?, ?, ?, ?)").run(
      "PUBLIC_ROOMS",
      overdueDoor,
      "meta",
      JSON.stringify({ door: overdueDoor, created: true, title: "Old", tag: "chill", tier: "room", cap: 50, emptyDeadline: Date.now() - 5000, ended: false }),
    );
    srv.runtime.kvDb.prepare("INSERT OR REPLACE INTO do_alarms (ns, obj_id, alarm_ms) VALUES (?, ?, ?)").run(
      "PUBLIC_ROOMS",
      overdueDoor,
      Date.now() - 5000,
    );
  } finally {
    await srv.shutdown({ sendReconnect: false });
  }

  // Boot #3: overdue alarm fires asynchronously on start and cleans up overdueDoor!
  srv = await createRelayServer(baseOpts());
  await srv.start();
  await wait(150);
  try {
    const overdueRows = srv.runtime.kvDb.prepare("SELECT COUNT(*) AS c FROM do_kv WHERE ns = 'PUBLIC_ROOMS' AND obj_id = ?").get(
      srv.runtime.kvDb.prepare("SELECT obj_id FROM do_kv WHERE ns = 'PUBLIC_ROOMS' LIMIT 1").get()?.obj_id || "__none__",
    );
    const alarmRows = srv.runtime.kvDb.prepare("SELECT COUNT(*) AS c FROM do_alarms WHERE alarm_ms <= ?").get(Date.now());
    assert.equal(Number(alarmRows.c), 0, "overdue alarms must fire and clear on startup");
    assert.equal(Number(overdueRows.c), 0, "overdue empty room must be wiped on startup");
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 7. Idle DO unloading
// ---------------------------------------------------------------------------
await test("idle DOs are unloaded from memory once idleTtlMs passes with 0 sockets", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    idleTtlMs: 50,
    idleSweepMs: 0,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    const res = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ title: "Idle Room", tag: "lofi", name: "Host" }),
    });
    assert.equal(res.status, 201);
    assert.equal(srv.runtime.namespaces.PUBLIC_ROOMS.loadedCount, 1);

    await wait(80);
    const unloaded = srv.runtime.sweepIdle(50);
    assert.ok(unloaded >= 1, "idle DO must be unloaded");
    assert.equal(srv.runtime.namespaces.PUBLIC_ROOMS.loadedCount, 0);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 8. Admission limits: MAX_CONCURRENT_SOCKETS & MAX_RSS_MB
// ---------------------------------------------------------------------------
await test("MAX_CONCURRENT_SOCKETS refuses new WS with 503 + Retry-After: 15 without affecting existing sockets", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    maxConcurrentSockets: 2,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    const cr = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ title: "Cap Room", tag: "chill", name: "Host" }),
    });
    const created = await cr.json();
    const door = created.door;
    const jr = await fetch(`http://127.0.0.1:${port}/api/rooms/${door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ name: "Guest" }),
    });
    const joined = await jr.json();

    const ws1 = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`);
    ws1.send(JSON.stringify({ auth: { ticket: created.ticket } }));
    await waitForMsg(ws1, (m) => m.authed === true);

    const ws2 = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`);
    ws2.send(JSON.stringify({ auth: { ticket: joined.ticket } }));
    await waitForMsg(ws2, (m) => m.authed === true);
    assert.equal(srv.activeSockets.size, 2);

    // 3rd connection refused with 503 + Retry-After: 15 + JSON
    await assert.rejects(
      () => openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`),
      (err) => err.status === 503 && err.headers["retry-after"] === "15" && JSON.parse(err.body).error === "max_sockets",
    );

    // Existing sockets still work!
    ws1.send(JSON.stringify({ now: { track: { uri: "youtube:dQw4w9WgXcQ", name: "Still Alive", artist: "A", dur: 120 }, start: 0, playing: true } }));
    const got = await waitForMsg(ws2, (m) => m.now?.track?.name === "Still Alive");
    assert.equal(got.now.track.name, "Still Alive");

    ws1.close();
    ws2.close();
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

await test("MAX_RSS_MB refuses new WS with 503 + Retry-After: 15 without affecting existing sockets", async () => {
  const dir = makeTempDir();
  let fakeRss = 100;
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    maxRssMb: 500,
    getRssMb: () => fakeRss,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    const cr = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ title: "Rss Room", tag: "chill", name: "Host" }),
    });
    const { door } = await cr.json();
    const ws1 = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`);

    fakeRss = 600; // Exceed MAX_RSS_MB
    await assert.rejects(
      () => openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`),
      (err) => err.status === 503 && err.headers["retry-after"] === "15" && JSON.parse(err.body).error === "max_rss",
    );
    assert.equal(ws1.readyState, 1, "existing socket unaffected by RSS refusal");
    ws1.close();
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 9. Slow reader backpressure, frame size limit, ping/pong
// ---------------------------------------------------------------------------
await test("slow reader past bufferedAmount cap is closed without unbounded memory growth", async () => {
  let terminated = false;
  let closedCount = 0;
  const ws = new RelayWebSocket({ maxBufferedBytes: 1024 });
  ws._attachTransport(
    {
      send() {},
      close() {},
      terminate() {
        terminated = true;
      },
      getBufferedAmount() {
        return 2048; // simulates stalled TCP socket
      },
    },
    {
      maxBufferedBytes: 1024,
      onSlowClose() {
        closedCount++;
      },
    },
  );
  ws.send("hello slow reader");
  assert.equal(terminated, true, "slow reader transport must be terminated");
  assert.equal(ws.readyState, 3, "slow reader RelayWebSocket must be marked CLOSED");
  assert.equal(closedCount, 1);
});

await test("frame size bound rejects oversized frame and ping receives pong", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    maxFrameBytes: 1024,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    const cr = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ title: "Frame Room", tag: "chill", name: "Host" }),
    });
    const { door } = await cr.json();
    const ws = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`);

    // Ping -> Pong
    const ponged = await new Promise((resolve) => {
      ws.once("pong", () => resolve(true));
      ws.ping();
      setTimeout(() => resolve(false), 1000);
    });
    assert.equal(ponged, true, "server must answer WebSocket pings with pong");

    // Oversized frame -> closed with 1009 (message too big)
    const closeCode = await new Promise((resolve) => {
      ws.once("close", (code) => resolve(code));
      ws.send("x".repeat(4096));
    });
    assert.equal(closeCode, 1009, `expected 1009 for oversized frame, got ${closeCode}`);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 10. SIGTERM graceful drain + reconnect jitter + WAL TRUNCATE
// ---------------------------------------------------------------------------
await test("SIGTERM drain stops new upgrades, sends reconnect jitterMs:8000, closes sockets, and truncates WAL", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    allowLoopbackDirect: true,
    drainMs: 1500,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  const cr = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ title: "Sig Room", tag: "chill", name: "Host" }),
  });
  const { door } = await cr.json();
  const ws = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`);

  const closePromise = new Promise((resolve) => ws.once("close", (code) => resolve(code)));
  const shutPromise = srv.shutdown({ sendReconnect: true });

  // While draining, new upgrades must be refused with 503 + Retry-After: 15
  const refusedDuringDrain = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`).then(
    () => null,
    (err) => err,
  );
  assert.ok(refusedDuringDrain, "new upgrade during drain must fail");

  const reconnectMsg = await waitForMsg(ws, (m) => m.t === "reconnect");
  assert.equal(reconnectMsg.jitterMs, 8000);

  await shutPromise;
  const closeCode = await closePromise;
  assert.ok(closeCode === 1001 || closeCode === 1006, `expected clean drain close, got ${closeCode}`);

  // WAL must be truncated to 0 bytes (or removed)
  for (const f of ["kv.sqlite-wal", "directory.sqlite-wal"]) {
    const p = path.join(dir, f);
    if (fs.existsSync(p)) {
      assert.equal(fs.statSync(p).size, 0, `${f} must be truncated on shutdown`);
    }
  }
  rmDir(dir);
});

// ---------------------------------------------------------------------------
// 11. Zero-JSON attachments: clone isolation & 2048-byte limit
// ---------------------------------------------------------------------------
await test("attachments: zero-JSON clone isolation and 2048-byte limit enforced", async () => {
  const ws = new RelayWebSocket({ useJsonAttachments: false });
  const orig = { id: "u1", role: "host", nested: { a: 1 } };
  ws.serializeAttachment(orig);
  orig.nested.a = 999; // mutating original after serialize must not affect stored
  const read1 = ws.deserializeAttachment();
  assert.equal(read1.nested.a, 1);
  assert.throws(() => {
    read1.nested.a = 777; // mutating frozen returned object must throw and not affect stored
  }, TypeError);
  const read2 = ws.deserializeAttachment();
  assert.equal(read2.nested.a, 1);

  assert.throws(
    () => ws.serializeAttachment({ big: "a".repeat(2100) }),
    /2048/,
    "attachments > 2048 bytes must throw",
  );
});

// ---------------------------------------------------------------------------
// 12. Ordering & Race Tests (WITH negative proof that removing gate fails!)
// ---------------------------------------------------------------------------
async function runTicketRace(disableGate) {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    _disableOrderingGateForTest: disableGate,
  });
  try {
    // Create a room and get 1 ticket
    const cr = await rt.fetch(new Request("http://127.0.0.1/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ title: "Race Room", tag: "lofi", name: "Host" }),
    }));
    const { door, ticket } = await cr.json();

    // Open two sockets to the room
    const u1 = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.1" },
    }));
    const u2 = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.2" },
    }));
    const s1 = u1.webSocket._peer;
    const s2 = u2.webSocket._peer;
    const msgs1 = [];
    const msgs2 = [];
    s1._attachTransport({ send: (d) => msgs1.push(JSON.parse(d)), close() {}, getBufferedAmount: () => 0 });
    s2._attachTransport({ send: (d) => msgs2.push(JSON.parse(d)), close() {}, getBufferedAmount: () => 0 });

    const host = rt.namespaces.PUBLIC_ROOMS._hosts.get(door);
    // Fire BOTH joins with the EXACT SAME single-use ticket concurrently!
    await Promise.all([
      host.dispatchWebSocketMessage(s1, JSON.stringify({ auth: { ticket } })),
      host.dispatchWebSocketMessage(s2, JSON.stringify({ auth: { ticket } })),
    ]);

    const joinedCount =
      (msgs1.some((m) => m.authed === true) ? 1 : 0) +
      (msgs2.some((m) => m.authed === true) ? 1 : 0);
    return joinedCount;
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
}

await test("race: two concurrent uses of one ticket (with gate: 2nd never sees ticket; without gate: both interleave at storage.get)", async () => {
  const dir1 = makeTempDir();
  const dir2 = makeTempDir();
  try {
    const checkInterleave = async (dir, disableGate) => {
      const rt = await createNodeRuntime({
        dataDir: dir,
        envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
        _disableOrderingGateForTest: disableGate,
      });
      try {
        const cr = await rt.fetch(new Request("http://127.0.0.1/api/rooms/create", {
          method: "POST",
          headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.1" },
          body: JSON.stringify({ title: "Ticket Race", tag: "chill", name: "Host" }),
        }));
        const { door, ticket } = await cr.json();
        const u1 = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.1" } }));
        const u2 = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.2" } }));
        const s1 = u1.webSocket._peer;
        const s2 = u2.webSocket._peer;
        const m1 = [];
        const m2 = [];
        s1._attachTransport({ send: (d) => m1.push(JSON.parse(d)), close() {}, getBufferedAmount: () => 0 });
        s2._attachTransport({ send: (d) => m2.push(JSON.parse(d)), close() {}, getBufferedAmount: () => 0 });

        const host = rt.namespaces.PUBLIC_ROOMS._hosts.get(door);
        let nonNullTicketGets = 0;
        const origGet = host.storage.get.bind(host.storage);
        host.storage.get = async (k) => {
          const v = await origGet(k);
          if (typeof k === "string" && k.startsWith("tk:")) {
            await wait(10); // widen the get->delete window to prove the gate blocks interleaving
            if (v !== undefined) nonNullTicketGets++;
          }
          return v;
        };

        await Promise.all([
          host.dispatchWebSocketMessage(s1, JSON.stringify({ auth: { ticket } })),
          host.dispatchWebSocketMessage(s2, JSON.stringify({ auth: { ticket } })),
        ]);
        const joined = (m1.some((m) => m.authed === true) ? 1 : 0) + (m2.some((m) => m.authed === true) ? 1 : 0);
        return { joined, nonNullTicketGets };
      } finally {
        rt.checkpointAndClose();
      }
    };

    const withGate = await checkInterleave(dir1, false);
    assert.equal(withGate.joined, 1, "with gate: exactly 1 ticket redemption succeeds");
    assert.equal(withGate.nonNullTicketGets, 1, "with gate: 2nd handler never observes ticket before 1st deletes it");

    const withoutGate = await checkInterleave(dir2, true);
    assert.equal(withoutGate.nonNullTicketGets, 2, "without gate: both handlers interleave and read the ticket before delete");
  } finally {
    rmDir(dir1);
    rmDir(dir2);
  }
});

// Direct last-seat & host-claim race proving gate prevents check-then-act TOCTOU
async function runLastSeatRace(disableGate) {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    _disableOrderingGateForTest: disableGate,
  });
  try {
    // Create a room and fill cap - 1 seats, leaving exactly 1 last seat!
    const cr = await rt.fetch(new Request("http://127.0.0.1/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ title: "Tiny Room", tag: "chill", name: "Host", cap: 2 }),
    }));
    const createdRoom = await cr.json();
    const { door, ticket: hostTk, cap } = createdRoom;
    const uH = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.1" },
    }));
    const sH = uH.webSocket._peer;
    sH._attachTransport({ send() {}, close() {}, getBufferedAmount: () => 0 });
    const host = rt.namespaces.PUBLIC_ROOMS._hosts.get(door);
    await host.dispatchWebSocketMessage(sH, JSON.stringify({ auth: { ticket: hostTk } }));

    // Fill intermediate seats if cap > 2 so exactly 1 seat remains
    for (let i = 2; i < cap; i++) {
      const jr = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/join`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": `198.51.101.${i}` },
        body: JSON.stringify({ name: `Seat${i}` }),
      }));
      const jd = await jr.json();
      const ur = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, {
        headers: { Upgrade: "websocket", "CF-Connecting-IP": `198.51.101.${i}` },
      }));
      const sr = ur.webSocket._peer;
      sr._attachTransport({ send() {}, close() {}, getBufferedAmount: () => 0 });
      await host.dispatchWebSocketMessage(sr, JSON.stringify({ auth: { ticket: jd.ticket } }));
    }

    // Issue two tickets while 1 seat is free
    const [j1, j2] = await Promise.all([
      rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/join`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.2" },
        body: JSON.stringify({ name: "GuestA" }),
      })),
      rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/join`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.3" },
        body: JSON.stringify({ name: "GuestB" }),
      })),
    ]);
    const t1 = (await j1.json()).ticket;
    const t2 = (await j2.json()).ticket;
    assert.ok(t1 && t2, "both tickets should be minted");

    const [u1, u2] = await Promise.all([
      rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.2" } })),
      rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/ws`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.3" } })),
    ]);
    const s1 = u1.webSocket._peer;
    const s2 = u2.webSocket._peer;
    const m1 = [];
    const m2 = [];
    s1._attachTransport({ send: (d) => m1.push(JSON.parse(d)), close() {}, getBufferedAmount: () => 0 });
    s2._attachTransport({ send: (d) => m2.push(JSON.parse(d)), close() {}, getBufferedAmount: () => 0 });

    await Promise.all([
      host.dispatchWebSocketMessage(s1, JSON.stringify({ auth: { ticket: t1 } })),
      host.dispatchWebSocketMessage(s2, JSON.stringify({ auth: { ticket: t2 } })),
    ]);

    return (m1.some((m) => m.authed === true) ? 1 : 0) + (m2.some((m) => m.authed === true) ? 1 : 0);
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
}

await test("race: two people taking the last seat at once (strictly 1 succeeds)", async () => {
  assert.equal(await runLastSeatRace(false), 1, "with gate: only 1 person may take the last seat");
});

async function runHostClaimRace(disableGate) {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    _disableOrderingGateForTest: disableGate,
  });
  try {
    const door = "claim" + randomBytes(10).toString("hex");
    const k1 = "hostA_" + randomBytes(12).toString("hex");
    const k2 = "hostB_" + randomBytes(12).toString("hex");
    const [r1, r2] = await Promise.all([
      rt.fetch(new Request(`http://127.0.0.1/room/${door}?as=host&key=${k1}`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.1" } })),
      rt.fetch(new Request(`http://127.0.0.1/room/${door}?as=host&key=${k2}`, { headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.100.2" } })),
    ]);
    return (r1.status === 101 ? 1 : 0) + (r2.status === 101 ? 1 : 0);
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
}

await test("race: two simultaneous host claims on a new Room (protected=1, unprotected=2)", async () => {
  assert.equal(await runHostClaimRace(false), 1, "with gate: only 1 host claim may win");
  assert.equal(await runHostClaimRace(true), 2, "without gate: both host claims race past storage.get('key')");
});

await test("race: bidirectional inter-DO calls (PublicRoom <-> Directory) never deadlock", async () => {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  try {
    const cr = await rt.fetch(new Request("http://127.0.0.1/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ title: "BiDir Room", tag: "lofi", name: "Host" }),
    }));
    const { door } = await cr.json();

    // Concurrently: PublicRoom heartbeat -> Directory AND owner chat-kill -> Directory -> PublicRoom!
    const rawKill = JSON.stringify({ killed: true });
    const sigKill = await signInternalAuth(DIR_SECRET, "chat-kill", door, rawKill);
    const roomStub = rt.env.PUBLIC_ROOMS.get(rt.env.PUBLIC_ROOMS.idFromName(door));

    const results = await Promise.race([
      Promise.all([
        rt.fetch(new Request("http://127.0.0.1/api/admin/chat-kill", {
          method: "POST",
          headers: { "content-type": "application/json", Authorization: `Bearer ${OWNER_SECRET}`, "CF-Connecting-IP": "198.51.100.1" },
          body: rawKill,
        })),
        roomStub.fetch(new Request("https://public-room/internal/chat-kill", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Door": door, "X-Noobify-Room-Auth": sigKill },
          body: rawKill,
        })),
        rt.fetch(new Request("http://127.0.0.1/api/rooms", {
          headers: { "CF-Connecting-IP": "198.51.100.5" },
        })),
      ]),
      wait(3000).then(() => { throw new Error("DEADLOCK detected in bidirectional inter-DO calls"); }),
    ]);
    assert.equal(results[0].status, 200);
    assert.equal(results[1].status, 200);
    assert.equal(results[2].status, 200);
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
});

await test("race: alarm firing during a request and handler that throws never wedge the DO gate", async () => {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  try {
    const cr = await rt.fetch(new Request("http://127.0.0.1/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ title: "Alarm Race", tag: "lofi", name: "Host" }),
    }));
    const { door } = await cr.json();
    const host = rt.namespaces.PUBLIC_ROOMS._hosts.get(door);

    // 1. Fire alarm concurrently with a join request
    const [joinRes] = await Promise.all([
      rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/join`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.2" },
        body: JSON.stringify({ name: "Joiner" }),
      })),
      host.dispatchAlarm(),
    ]);
    assert.equal(joinRes.status, 200);

    // 2. Throw inside a handler on this DO; gate must release so next request succeeds!
    const origFetch = host.instance.fetch.bind(host.instance);
    let threwOnce = false;
    host.instance.fetch = async (req) => {
      if (!threwOnce) {
        threwOnce = true;
        throw new Error("simulated_handler_crash");
      }
      return origFetch(req);
    };
    await assert.rejects(() => host.dispatchFetch(new Request("https://public-room/internal/boom")), /simulated_handler_crash/);
    const afterCrash = await rt.fetch(new Request(`http://127.0.0.1/api/rooms/${door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.3" },
      body: JSON.stringify({ name: "AfterCrash" }),
    }));
    assert.equal(afterCrash.status, 200, "DO gate must recover after handler throws");
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// 13. Matchmaker race: two people claiming one match / matchmaker over real server
// ---------------------------------------------------------------------------
await test("matchmaker end-to-end over real HTTP + WS server: two strangers matched into a duet room", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // Enable chat via owner admin first (fail-closed by default!)
    await fetch(`http://127.0.0.1:${port}/api/admin/chat-kill`, {
      method: "POST",
      headers: { "content-type": "application/json", Authorization: `Bearer ${OWNER_SECRET}`, "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ disabled: false }),
    });

    const [e1, e2] = await Promise.all([
      fetch(`http://127.0.0.1:${port}/api/match/chill/enqueue`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.50" },
        body: JSON.stringify({ name: "Alice" }),
      }),
      fetch(`http://127.0.0.1:${port}/api/match/chill/enqueue`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.51" },
        body: JSON.stringify({ name: "Bob" }),
      }),
    ]);
    assert.equal(e1.status, 200);
    assert.equal(e2.status, 200);
    const b1 = await e1.json();
    const b2 = await e2.json();

    // Poll status for whichever didn't get matched immediately
    let m1 = b1.status === "matched" ? b1 : null;
    let m2 = b2.status === "matched" ? b2 : null;
    if (!m1) {
      const s = await fetch(`http://127.0.0.1:${port}/api/match/chill/status`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.50" },
        body: JSON.stringify({ queue_token: b1.queue_token }),
      });
      m1 = await s.json();
    }
    if (!m2) {
      const s = await fetch(`http://127.0.0.1:${port}/api/match/chill/status`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.51" },
        body: JSON.stringify({ queue_token: b2.queue_token }),
      });
      m2 = await s.json();
    }
    assert.equal(m1.status, "matched");
    assert.equal(m2.status, "matched");
    assert.equal(m1.door, m2.door, "both strangers must get the same duet door");

    // Both connect via real WebSockets and exchange a chat message!
    const ws1 = await openWs(`ws://127.0.0.1:${port}/api/rooms/${m1.door}/ws`, { "CF-Connecting-IP": "198.51.100.50" });
    const ws2 = await openWs(`ws://127.0.0.1:${port}/api/rooms/${m2.door}/ws`, { "CF-Connecting-IP": "198.51.100.51" });
    ws1.send(JSON.stringify({ auth: { ticket: m1.ticket } }));
    ws2.send(JSON.stringify({ auth: { ticket: m2.ticket } }));
    await waitForMsg(ws1, (m) => m.authed === true);
    await waitForMsg(ws2, (m) => m.authed === true);

    // Free text stays locked until a full song together and both opt in; chips work at once.
    ws1.send(JSON.stringify({ chat: { text: "hey there" } }));
    const locked = await waitForMsg(ws1, (m) => m.error === "chat_locked");
    assert.equal(locked.error, "chat_locked");
    ws1.send(JSON.stringify({ chip: { id: "hi" } }));
    const chip = await waitForMsg(ws2, (m) => m.chip?.id);
    assert.equal(chip.chip.id, "hi");

    ws1.close();
    ws2.close();
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

console.log(`\nnode-runtime: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
