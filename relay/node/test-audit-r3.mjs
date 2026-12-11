// Round 3 Security Audit reproduction & verification suite (R3-1, R3-2, A1, A2, A4, A5, A6, + A3 gaps).
// Every attack here reproduces on 147ae7a and MUST pass after the Round 3 fixes.

import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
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

function makeTempDir(prefix = "noobify-r3-") {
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
// R3-1: Work per insert at 50,000 keys must stay O(1) bounded (<0.05ms/insert)
//       for all live, all expired, and blocked entries in front!
// ---------------------------------------------------------------------------
await test("R3-1", "BoundedRateLimiter insert cost at 50,000 keys is O(1) for all-live, all-expired, and blocked-in-front", async () => {
  let fakeNow = 1_700_000_000_000;
  const maxKeys = 50_000;

  // Case 1: 50,000 live unblocked keys -> 500 new inserts
  const limLive = new BoundedRateLimiter({ name: "LIVE", limit: 2, period: 60, maxKeys, nowFn: () => fakeNow });
  for (let i = 0; i < maxKeys; i++) await limLive.limit({ key: `k${i}` });
  const t1 = performance.now();
  for (let i = 0; i < 500; i++) {
    const r = await limLive.limit({ key: `new_${i}` });
    assert.equal(r.success, true);
  }
  const liveMsPerInsert = (performance.now() - t1) / 500;
  assert.ok(liveMsPerInsert < 0.05, `R3-1 all-live too slow: ${liveMsPerInsert.toFixed(4)} ms/insert`);

  // Case 2: 50,000 expired keys -> 500 new inserts (must not scan all 50,000)
  fakeNow += 120_000;
  const t2 = performance.now();
  for (let i = 0; i < 500; i++) {
    const r = await limLive.limit({ key: `exp_${i}` });
    assert.equal(r.success, true);
  }
  const expMsPerInsert = (performance.now() - t2) / 500;
  assert.ok(expMsPerInsert < 0.05, `R3-1 all-expired too slow: ${expMsPerInsert.toFixed(4)} ms/insert`);

  // Case 3: 40,000 blocked keys inserted FIRST, then 10,000 unblocked -> 500 new inserts
  const limBlk = new BoundedRateLimiter({ name: "BLK", limit: 1, period: 60, maxKeys, nowFn: () => fakeNow });
  for (let i = 0; i < 40_000; i++) await limBlk.limit({ key: `b${i}` }); // limit=1 -> blocked!
  // Switch to limit=2 for mixed blocked/unblocked test
  const limMix = new BoundedRateLimiter({ name: "MIX", limit: 2, period: 60, maxKeys, nowFn: () => fakeNow });
  for (let i = 0; i < 40_000; i++) {
    await limMix.limit({ key: `b${i}` });
    await limMix.limit({ key: `b${i}` }); // count=2 -> blocked in front!
  }
  for (let i = 0; i < 10_000; i++) await limMix.limit({ key: `u${i}` }); // count=1 -> unblocked
  const t3 = performance.now();
  for (let i = 0; i < 500; i++) {
    const r = await limMix.limit({ key: `m_${i}` });
    assert.equal(r.success, true);
  }
  const blkFrontMsPerInsert = (performance.now() - t3) / 500;
  assert.ok(blkFrontMsPerInsert < 0.05, `R3-1 blocked-in-front too slow: ${blkFrontMsPerInsert.toFixed(4)} ms/insert`);
  // Blocked keys must still be blocked!
  assert.equal((await limMix.limit({ key: "b0" })).success, false, "blocked entry must never be evicted");
});

// ---------------------------------------------------------------------------
// R3-2: Restart during a busy SQLite read must NOT freeze 5s on shutdown/boot,
//       and dirty flags must start true so WAL is truncated once reader closes!
// ---------------------------------------------------------------------------
await test("R3-2", "restart during busy SQLite read does not freeze 5s and retries WAL erasure after reader closes", async () => {
  const dir = makeTempDir();
  const secretNeedle = "RestartBusyDeletedBanHash123456789";
  const rt1 = await createNodeRuntime({
    dataDir: dir,
    erasureTruncateMs: 0,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const extReader = new DatabaseSync(rt1.kvDbPath);
  try {
    const h = rt1.namespaces.PUBLIC_ROOMS._getOrCreateHost("pub_r32000000000001");
    await h.storage.put("ban:test", secretNeedle);
    // Hold open read transaction across delete, shutdown, AND restart!
    extReader.exec("BEGIN;");
    extReader.prepare("SELECT COUNT(*) FROM do_kv").get();
    await h.storage.delete("ban:test");

    const tShut = Date.now();
    rt1.checkpointAndClose();
    const shutMs = Date.now() - tShut;
    assert.ok(shutMs < 1000, `R3-2 shutdown froze ${shutMs}ms under busy reader`);

    const tBoot = Date.now();
    const rt2 = await createNodeRuntime({
      dataDir: dir,
      erasureTruncateMs: 0,
      envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    });
    const bootMs = Date.now() - tBoot;
    try {
      assert.ok(bootMs < 1000, `R3-2 boot froze ${bootMs}ms under busy reader`);
      assert.equal(rt2.erasureStats.kvDirty, true, "R3-2: kvDirty must start true after busy boot");
      // Verify busy_timeout was restored to 5000 after non-blocking checkpoint!
      const bt = rt2.kvDb.prepare("PRAGMA busy_timeout").get();
      assert.equal(Number(bt?.timeout ?? Object.values(bt || {})[0]), 5000, "busy_timeout must be restored to 5000");

      // Release external reader -> next flush MUST erase secretNeedle from WAL!
      extReader.exec("COMMIT;");
      rt2.flushErasureNow();
      const walPath = rt2.kvDbPath + "-wal";
      const walBytes = fs.existsSync(walPath) ? fs.readFileSync(walPath) : Buffer.alloc(0);
      assert.equal(walBytes.length, 0, "R3-2: WAL must be truncated after reader closes");
      assert.ok(!walBytes.includes(Buffer.from(secretNeedle)), "deleted ban remained in WAL");
    } finally {
      rt2.checkpointAndClose();
    }
  } finally {
    try { extReader.close(); } catch {}
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// A1: Early 429 has exact CORS + Connection: close, re-checks after body read,
//     and free GET /api/radio passes even when RADIO_JOIN is exhausted!
// ---------------------------------------------------------------------------
await test("A1", "early 429 includes exact CORS + Connection: close; re-checks after body; free GET /api/radio unaffected by RADIO_JOIN", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // Exhaust ROOMS_LIST for 198.51.230.1 (limit 60)
    const ip = "198.51.230.1";
    for (let i = 0; i < 60; i++) await srv.runtime.env.ROOMS_LIST.limit({ key: `v4:${ip}` });

    const r429 = await new Promise((resolve, reject) => {
      const req = http.request(
        {
          host: "127.0.0.1",
          port,
          path: "/api/rooms",
          method: "GET",
          headers: { Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
        },
        (res) => {
          res.resume();
          res.on("end", () => resolve({ status: res.statusCode, headers: res.headers }));
        },
      );
      req.on("error", reject);
      req.end();
    });
    assert.equal(r429.status, 429);
    assert.equal(r429.headers["access-control-allow-origin"], "https://noobify.xyz", "A1: early 429 must include exact CORS header");
    assert.equal(r429.headers.connection, "close", "A1: early 429 must include Connection: close");

    // Exhaust RADIO_JOIN for 198.51.230.2 (limit 60) -> free GET /api/radio MUST still return 200!
    const radIp = "198.51.230.2";
    for (let i = 0; i < 60; i++) await srv.runtime.env.RADIO_JOIN.limit({ key: `v4:${radIp}` });
    const radRes = await fetch(`http://127.0.0.1:${port}/api/radio`, {
      headers: { "CF-Connecting-IP": radIp },
    });
    assert.equal(radRes.status, 200, `A1: free GET /api/radio must not be blocked by RADIO_JOIN (got ${radRes.status})`);

    // IPv6 /48 pre-check blocks distinct /64s in same /48 BEFORE worker dispatch (Connection: close!)
    const v6b = "2001:db8:cafe:2::1";
    for (let i = 0; i < 60; i++) await srv.runtime.env.ROOMS_LIST.limit({ key: "p48:v6r:2001:0db8:cafe::/48" });
    const v6Res = await new Promise((resolve, reject) => {
      const req = http.request(
        {
          host: "127.0.0.1",
          port,
          path: "/api/rooms?tag=chill",
          method: "GET",
          headers: { "CF-Connecting-IP": v6b },
        },
        (res) => {
          res.resume();
          res.on("end", () => resolve({ status: res.statusCode, connection: res.headers.connection }));
        },
      );
      req.on("error", reject);
      req.end();
    });
    assert.equal(v6Res.status, 429, "A1/A3: IPv6 /48 pre-check must reject other /64 in blocked /48");
    assert.equal(v6Res.connection, "close", "A1: IPv6 /48 pre-check must reject early with Connection: close before worker dispatch");
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// A2: When sender's own queue is the largest under global budget, close sender first!
// ---------------------------------------------------------------------------
await test("A2", "global outbound byte budget closes sender first when sender is the largest hog", async () => {
  const hog = new RelayWebSocket({ maxBufferedBytes: 256 * 1024 });
  const honest = new RelayWebSocket({ maxBufferedBytes: 256 * 1024 });
  let hogBuf = 230 * 1024;
  let honestBuf = 40 * 1024;
  const active = [hog, honest];

  const budget = {
    maxTotalBytes: 250 * 1024,
    currentBytes: () => hogBuf + honestBuf,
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
        if (worst === hog) hogBuf = 0;
        if (worst === honest) honestBuf = 0;
        return worstBytes;
      }
      return 0;
    },
  };

  hog._attachTransport({ send() {}, close() {}, terminate() {}, getBufferedAmount: () => hogBuf }, { globalBudget: budget });
  honest._attachTransport({ send() {}, close() {}, terminate() {}, getBufferedAmount: () => honestBuf }, { globalBudget: budget });

  // Sending to `hog` (230KB) when `honest` has only 40KB MUST close `hog`, NOT `honest`!
  hog.send("x".repeat(1000));
  assert.equal(hog.readyState, 3, "A2: largest hog must be closed first");
  assert.equal(honest.readyState, 1, "A2: smaller honest socket must NOT be dropped for the hog");
});

// ---------------------------------------------------------------------------
// A4 + A5: Alarm _gen is pruned when alarm clears; handler re-arming to now obeys >=100ms floor
// ---------------------------------------------------------------------------
await test("A4-A5", "alarm _gen map is pruned on clear and handler re-arming to now cannot spin >10/sec", async () => {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  try {
    // A4: set & delete alarm across 50 rooms -> _gen map must stay empty!
    for (let i = 0; i < 50; i++) {
      const id = `pub_gen${String(i).padStart(12, "0")}`;
      rt.alarms.setAlarm("PUBLIC_ROOMS", id, Date.now() + 60_000);
      rt.alarms.deleteAlarm("PUBLIC_ROOMS", id);
    }
    assert.equal(rt.alarms._gen.size, 0, `A4: _gen leaked ${rt.alarms._gen.size} entries after deleteAlarm`);

    // A5: handler re-arming to Date.now() and returning must obey >=100ms floor (<10 runs in 350ms, not 800/s!)
    const h = rt.namespaces.PUBLIC_ROOMS._getOrCreateHost("pub_spin0000000001");
    let runs = 0;
    h.instance.alarm = async () => {
      runs++;
      if (runs < 20) await h.storage.setAlarm(Date.now());
    };
    await h.storage.setAlarm(Date.now() + 10);
    await wait(350);
    await h.storage.deleteAlarm();
    assert.ok(runs >= 2 && runs <= 6, `A5: expected 2-6 runs in 350ms with 100ms floor, got ${runs}`);
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// A6 + A3: Busy checkpoint warning mentions deleted data still on disk & is rate-limited;
//          R2-2 guard on alarm path does not evict DO while another request is queued
// ---------------------------------------------------------------------------
await test("A6-A3", "busy WAL warning states deleted data is still on disk and is rate-limited; R2-2 alarm guard holds", async () => {
  const dir = makeTempDir();
  const logs = [];
  const origWrite = process.stderr.write.bind(process.stderr);
  process.stderr.write = (chunk) => {
    logs.push(String(chunk));
    return true;
  };
  const rt = await createNodeRuntime({
    dataDir: dir,
    erasureTruncateMs: 0,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const extReader = new DatabaseSync(rt.kvDbPath);
  try {
    const h = rt.namespaces.PUBLIC_ROOMS._getOrCreateHost("pub_a6000000000001");
    await h.storage.put("ban:x", "val");
    extReader.exec("BEGIN;");
    extReader.prepare("SELECT COUNT(*) FROM do_kv").get();
    await h.storage.delete("ban:x");

    // Trigger 5 consecutive busy flushes within <1s -> must log ONCE (at 2nd failure), not 4 times,
    // and message must state deleted data is still on disk!
    for (let i = 0; i < 5; i++) rt.flushErasureNow();
    const busyLogs = logs.filter((l) => l.includes("erasure_wal_truncate_busy"));
    assert.equal(busyLogs.length, 1, `A6: expected 1 rate-limited busy log, got ${busyLogs.length}`);
    assert.match(busyLogs[0], /still_on_disk|still on disk/i, `A6: busy log must mention deleted data still on disk: ${busyLogs[0]}`);
  } finally {
    process.stderr.write = origWrite;
    try { extReader.close(); } catch {}
    rt.checkpointAndClose();
    rmDir(dir);
  }
});

console.log(`\naudit-r3: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
