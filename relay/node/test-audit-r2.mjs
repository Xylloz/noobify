// Round 2 Security Audit reproduction & verification suite (R2-1, R2-2, R2-3, B1, B2, B3, B5).
// Every attack here reproduces on f908db8 and MUST pass after the Round 2 fixes.

import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { createRelayServer } from "./server.mjs";
import { BoundedRateLimiter, createNodeRuntime, RelayWebSocket } from "./runtime.mjs";

const DIR_SECRET = randomBytes(24).toString("hex");
const OWNER_SECRET = randomBytes(24).toString("hex");

const filterArg = process.argv.find((a) => a.startsWith("--only="));
const onlyFilter = filterArg ? filterArg.slice(7).split(",") : null;

let passed = 0;
let failed = 0;

async function test(id, name, fn) {
  if (onlyFilter && !onlyFilter.includes(id)) return;
  try {
    await fn();
    passed++;
    console.log(`ok   [${id}] ${name}`);
  } catch (err) {
    failed++;
    console.error(`FAIL [${id}] ${name}: ${err?.message || err}`);
  }
}

function makeTempDir(prefix = "noobify-r2-") {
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

// ---------------------------------------------------------------------------
// R2-1: One IP flooding random tokens must NOT lock out newcomers OR evict active blocks,
//       and 30 honest users behind one address must NOT be double-charged!
// ---------------------------------------------------------------------------
await test("R2-1-limiter", "BoundedRateLimiter at cap evicts oldest unblocked key, never evicts blocked key, lets fresh user through", async () => {
  const lim = new BoundedRateLimiter({ name: "TEST", limit: 2, period: 60, maxKeys: 50 });
  // Attacker hits limit (count=2, blocked)
  assert.equal((await lim.limit({ key: "blocked_attacker" })).success, true);
  assert.equal((await lim.limit({ key: "blocked_attacker" })).success, true);
  assert.equal((await lim.limit({ key: "blocked_attacker" })).success, false);

  // Flood 200 distinct count=1 keys past maxKeys=50
  for (let i = 0; i < 200; i++) {
    const r = await lim.limit({ key: `flood_${i}` });
    assert.equal(r.success, true, `R2-1: fresh key ${i} must not be globally locked out`);
  }
  assert.ok(lim.size <= 50, `size must stay <= 50, got ${lim.size}`);
  // Attacker MUST STILL be blocked!
  assert.equal((await lim.limit({ key: "blocked_attacker" })).success, false, "blocked attacker must never be evicted");
});

await test("R2-1-server", "60,000 random tokens from one IP cannot lock out fresh user; 30 honest users at one IP pass without double-charge", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    rateLimitMaxKeys: 500, // scaled cap to test full-map flood quickly
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // 1. Pre-block one attacker on MATCH_ENQUEUE
    const attackerIp = "198.51.200.5";
    for (let i = 0; i < 60; i++) {
      await srv.runtime.env.MATCH_ENQUEUE.limit({ key: `v4:${attackerIp}` });
    }
    assert.equal((await srv.runtime.env.MATCH_ENQUEUE.limit({ key: `v4:${attackerIp}` })).success, false);

    // 2. Flood 1,000 random match_receipt tokens from ONE IP to /api/match/chill/block
    const floodIp = "198.51.200.99";
    for (let i = 0; i < 1000; i += 20) {
      await Promise.all(
        Array.from({ length: 20 }, (_, j) =>
          fetch(`http://127.0.0.1:${port}/api/match/chill/block`, {
            method: "POST",
            headers: { "content-type": "application/json", "CF-Connecting-IP": floodIp },
            body: JSON.stringify({ match_receipt: `randtok_${String(i + j).padStart(24, "0")}` }),
          }),
        ),
      );
    }

    // 3. A fresh legitimate user MUST STILL get 200 on /api/match/chill/enqueue!
    const freshRes = await fetch(`http://127.0.0.1:${port}/api/match/chill/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.201.1" },
      body: JSON.stringify({ name: "FreshUser" }),
    });
    assert.equal(freshRes.status, 200, `R2-1: fresh user got ${freshRes.status} instead of 200`);

    // 4. Pre-blocked attacker MUST STILL be blocked (429)!
    const blkRes = await fetch(`http://127.0.0.1:${port}/api/match/chill/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": attackerIp },
      body: JSON.stringify({ name: "Attacker" }),
    });
    assert.equal(blkRes.status, 429, `R2-1: blocked attacker must stay 429, got ${blkRes.status}`);

    // 5. 30 honest users behind ONE NAT IP must all get through /api/rooms (limit 60/min -> 30 must not be double-charged!)
    const natIp = "198.51.202.10";
    for (let i = 0; i < 60; i++) {
      const r = await fetch(`http://127.0.0.1:${port}/api/rooms`, {
        headers: { "CF-Connecting-IP": natIp },
      });
      assert.equal(r.status, 200, `R2-1 double-charge: honest request #${i + 1}/60 failed with ${r.status}`);
    }
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// R2-2: Error while another request is queued must NOT reset/split the DO
// ---------------------------------------------------------------------------
await test("R2-2", "storage error while another request is queued on DO does not orphan/split the object", async () => {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  try {
    const cr = await rt.fetch(new Request("http://relay.local/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.210.1" },
      body: JSON.stringify({ title: "Split Test", tag: "chill", name: "Host" }),
    }));
    const { door } = await cr.json();
    const hostBefore = rt.namespaces.PUBLIC_ROOMS._hosts.get(door);
    assert.ok(hostBefore);

    // Inject a transient error on the 1st concurrent call while a 2nd call is queued behind it!
    const origFetch = hostBefore.instance.fetch.bind(hostBefore.instance);
    let failFirst = true;
    hostBefore.instance.fetch = async (req) => {
      if (failFirst) {
        failFirst = false;
        await wait(30); // ensure 2nd request is queued in gate while 1st throws!
        throw new Error("SQLITE_FULL");
      }
      return origFetch(req);
    };

    const p1 = rt.fetch(new Request(`http://relay.local/api/rooms/${door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.210.2" },
      body: JSON.stringify({ name: "First" }),
    })).catch((e) => e);

    const p2 = rt.fetch(new Request(`http://relay.local/api/rooms/${door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.210.3" },
      body: JSON.stringify({ name: "Second" }),
    }));

    const [r1, r2] = await Promise.all([p1, p2]);
    assert.ok(r1 instanceof Error);
    assert.equal(r2.status, 200);
    const hostAfter = rt.namespaces.PUBLIC_ROOMS._hosts.get(door);
    assert.equal(hostAfter, hostBefore, "R2-2 SPLIT BRAIN: DO was evicted while another request was queued!");
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// R2-3: Busy external SQLite reader must NOT freeze server 5s or silently drop dirty flag
// ---------------------------------------------------------------------------
await test("R2-3", "busy SQLite reader does not block flushErasureNow for 5s and retries erasure once reader closes", async () => {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    erasureTruncateMs: 0,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const extReader = new DatabaseSync(rt.kvDbPath);
  try {
    const secretVal = "BusyReaderDeletedBanHash9876543210";
    const h = rt.namespaces.PUBLIC_ROOMS._getOrCreateHost("pub_busy0000000001");
    await h.storage.put("ban:test", secretVal);
    // External process opens a read transaction, pinning WAL
    extReader.exec("BEGIN;");
    extReader.prepare("SELECT COUNT(*) FROM do_kv").get();

    await h.storage.delete("ban:test");

    // Flush while reader holds lock: MUST NOT freeze 5,000 ms AND MUST keep dirty flag!
    const t0 = Date.now();
    rt.flushErasureNow();
    const elapsedMs = Date.now() - t0;
    assert.ok(elapsedMs < 1000, `R2-3 FREEZE: flushErasureNow blocked for ${elapsedMs}ms under busy reader`);
    assert.ok(rt.erasureStats.busyCount >= 1, "R2-3: busy checkpoint must be counted");

    // Release external reader -> next flush MUST succeed and erase secretVal from WAL!
    extReader.exec("COMMIT;");
    rt.flushErasureNow();

    const walPath = rt.kvDbPath + "-wal";
    const walBytes = fs.existsSync(walPath) ? fs.readFileSync(walPath) : Buffer.alloc(0);
    assert.equal(walBytes.length, 0, "R2-3 SILENT FAILURE: WAL was not truncated after busy reader closed");
    assert.ok(!walBytes.includes(Buffer.from(secretVal)), "deleted secret remained in WAL");
  } finally {
    try { extReader.close(); } catch {}
    rt.checkpointAndClose();
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// B1: Alarm that comes due while its own handler is still running is not lost
// ---------------------------------------------------------------------------
await test("B1", "alarm rescheduled while its own handler is running still fires after handler completes", async () => {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  try {
    const h = rt.namespaces.PUBLIC_ROOMS._getOrCreateHost("pub_b1test00000001");
    let runs = 0;
    h.instance.alarm = async () => {
      runs++;
      if (runs === 1) {
        // Re-arm alarm to "now" while handler is still executing, and wait long enough
        // for the 0ms timer to fire and bounce off `_running.has(k)` so ONLY the finally
        // block can reschedule it!
        await h.storage.setAlarm(Date.now() - 10);
        await wait(120);
      }
    };
    await h.storage.setAlarm(Date.now() + 10);
    await wait(350);
    assert.ok(runs >= 2, `B1: rescheduled alarm while running was lost (runs=${runs})`);
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// B2: Global outbound byte budget evicts the largest slow reader, not an honest user
// ---------------------------------------------------------------------------
await test("B2", "global outbound byte budget evicts largest stuck socket, sparing honest socket", async () => {
  const stuck = new RelayWebSocket({ maxBufferedBytes: 256 * 1024 });
  const honest = new RelayWebSocket({ maxBufferedBytes: 256 * 1024 });
  let stuckBuf = 200 * 1024;
  let honestBuf = 200;
  const active = [stuck, honest];

  const budget = {
    maxTotalBytes: 200 * 1024,
    currentBytes: () => stuckBuf + honestBuf,
    evictLargest(excludeWs) {
      let worst = null;
      let worstBytes = 0;
      for (const s of active) {
        if (s === excludeWs || s.readyState !== 1) continue;
        const b = s._transport?.getBufferedAmount() || 0;
        if (b > worstBytes) {
          worstBytes = b;
          worst = s;
        }
      }
      if (worst) {
        worst.close(1008, "slow_reader");
        if (worst === stuck) stuckBuf = 0;
        return worstBytes;
      }
      return 0;
    },
  };

  stuck._attachTransport({ send() {}, close() {}, terminate() {}, getBufferedAmount: () => stuckBuf }, { globalBudget: budget });
  honest._attachTransport({ send() {}, close() {}, terminate() {}, getBufferedAmount: () => honestBuf }, { globalBudget: budget });

  // Honest user sends 100 bytes when global budget is full due to `stuck`
  honest.send("x".repeat(100));
  assert.equal(honest.readyState, 1, "B2: honest socket with 200B queue must NOT be dropped");
  assert.equal(stuck.readyState, 3, "B2: largest stuck socket (200KB) must be evicted instead");
});

// ---------------------------------------------------------------------------
// B3 & B5: Crafted Host header cannot bypass A2 route filter; 404 sets Connection: close
// ---------------------------------------------------------------------------
await test("B3-B5", "crafted Host header cannot bypass A2 route filter and 404 returns Connection: close", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // B3: crafted Host: x/room/abcdef0123456789? with path /api/rooms/zz must NOT reach /room/!
    const res = await new Promise((resolve, reject) => {
      const req = http.request(
        {
          host: "127.0.0.1",
          port,
          path: "/api/rooms/zz",
          method: "GET",
          headers: { Host: "x/room/abcdef0123456789?", "CF-Connecting-IP": "198.51.220.1" },
        },
        (r) => {
          let body = "";
          r.on("data", (c) => (body += c));
          r.on("end", () => resolve({ status: r.statusCode, headers: r.headers, body }));
        },
      );
      req.on("error", reject);
      req.end();
    });
    assert.notEqual(res.status, 426, "B3: crafted Host header bypassed A2 filter to reach /room/");

    // B3: invalid Host header must NOT crash URL parsing in buildWorkerRequest (must ignore Host header).
    const resBadHost = await new Promise((resolve, reject) => {
      const req = http.request(
        {
          host: "127.0.0.1",
          port,
          path: "/api/rooms",
          method: "GET",
          headers: { Host: "evil.example:notaport", "CF-Connecting-IP": "198.51.220.3" },
        },
        (r) => {
          r.resume();
          r.on("end", () => resolve({ status: r.statusCode }));
        },
      );
      req.on("error", reject);
      req.end();
    });
    assert.equal(resBadHost.status, 200, `B3: invalid Host header must be ignored via dummy host, got ${resBadHost.status}`);

    // B5: 404 route must include Connection: close
    const res404 = await new Promise((resolve, reject) => {
      const req = http.request(
        {
          host: "127.0.0.1",
          port,
          path: "/nonexistent-route",
          method: "POST",
          headers: { "CF-Connecting-IP": "198.51.220.2" },
        },
        (r) => {
          r.resume();
          r.on("end", () => resolve({ status: r.statusCode, connection: r.headers.connection }));
        },
      );
      req.on("error", reject);
      req.end("hello");
    });
    assert.equal(res404.status, 404);
    assert.equal(res404.connection, "close", `B5: 404 must set Connection: close, got ${res404.connection}`);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

console.log(`\naudit-r2: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
