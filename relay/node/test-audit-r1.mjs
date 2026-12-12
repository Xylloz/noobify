// Round 1 Security Audit reproduction & verification suite (T1-T7 + A1-A11 + Answer 7 items 1-6).
// Every attack here reproduces on be27ea5 and MUST pass after the Round 1 fixes.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { WebSocket } from "ws";
import { createRelayServer, DEFAULT_KEEP_ALIVE_TIMEOUT_MS } from "./server.mjs";
import { BoundedRateLimiter, createNodeRuntime, RelayWebSocket } from "./runtime.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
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

function makeTempDir(prefix = "noobify-r1-") {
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

function rawScanDir(dir, needles) {
  const hits = [];
  for (const fname of fs.readdirSync(dir)) {
    const full = path.join(dir, fname);
    if (!fs.statSync(full).isFile()) continue;
    const buf = fs.readFileSync(full);
    for (const needle of needles) {
      if (!needle) continue;
      const nb = Buffer.from(needle, "utf8");
      if (buf.includes(nb)) {
        hits.push({ file: fname, needle: needle.slice(0, 16) });
      }
    }
  }
  return hits;
}

function openWs(url, headers = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url, { headers });
    ws._msgs = [];
    ws.on("message", (d) => {
      try {
        ws._msgs.push(JSON.parse(d.toString("utf8")));
      } catch {}
    });
    ws.once("open", () => resolve(ws));
    ws.once("unexpected-response", (_req, res) => {
      let body = "";
      res.on("data", (c) => (body += c));
      res.on("end", () => reject(Object.assign(new Error(`WS HTTP ${res.statusCode}`), { status: res.statusCode, body })));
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
  throw new Error(`Timed out waiting for WS msg`);
}

// ---------------------------------------------------------------------------
// T1: N=30 parallel same-vibe matchmaking must not deadlock
// ---------------------------------------------------------------------------
await test("T1", "N=30 simultaneous same-vibe matchmaker enqueues + follow-up complete without deadlock", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: {
      PUBLIC_ROOMS_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET,
      MATCH_MAX_RATE: "200",
    },
  });
  const { port } = await srv.start();
  try {
    const N = 30;
    const reqs = Array.from({ length: N }, (_, i) =>
      fetch(`http://127.0.0.1:${port}/api/match/chill/enqueue`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": `198.51.110.${i + 1}` },
        body: JSON.stringify({ name: `User${i}` }),
      }).then((r) => r.status),
    );
    const statuses = await Promise.race([
      Promise.all(reqs),
      wait(6000).then(() => { throw new Error("T1 DEADLOCK: 30 parallel enqueues hung"); }),
    ]);
    assert.equal(statuses.length, N);
    assert.ok(statuses.every((s) => s === 200), `expected all 200, got ${statuses}`);

    // B6: also verify ZERO ordering overlap inside ObjectGate when one event issues parallel
    // cross-DO calls (kills the T1 double-release mutation survivor!).
    const mmHost = srv.runtime.namespaces.MATCHMAKER._getOrCreateHost("vibe:chill");
    let activeHolders = 0;
    let overlapViolations = 0;
    const dirStub = srv.runtime.env.DIRECTORY.get(srv.runtime.env.DIRECTORY.idFromName("global"));
    const checkOrderEvent = () =>
      mmHost.gate.run(mmHost, async () => {
        if (++activeHolders > 1) overlapViolations++;
        await Promise.resolve();
        // Parallel cross-DO calls inside one event
        activeHolders--;
        await Promise.all([
          dirStub.fetch(new Request("https://directory/rooms")),
          dirStub.fetch(new Request("https://directory/rooms")),
        ]);
        if (++activeHolders > 1) overlapViolations++;
        await Promise.resolve();
        activeHolders--;
      });
    await Promise.all(Array.from({ length: 24 }, () => checkOrderEvent()));
    assert.equal(overlapViolations, 0, `T1 ORDERING VIOLATION: ${overlapViolations} concurrent overlaps`);

    // Subsequent request to the same shard must also complete immediately
    const followUp = await Promise.race([
      fetch(`http://127.0.0.1:${port}/api/match/chill/enqueue`, {
        method: "POST",
        headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.111.99" },
        body: JSON.stringify({ name: "AfterBurst" }),
      }),
      wait(3000).then(() => { throw new Error("T1 DEADLOCK: follow-up request hung"); }),
    ]);
    assert.equal(followUp.status, 200);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// T2: ECONNRESET mid-WebSocket-upgrade must never crash real server child process
// ---------------------------------------------------------------------------
await test("T2", "200 rapid TCP ECONNRESET resets mid-WS-upgrade do not crash real server.mjs child process", async () => {
  const dir = makeTempDir();
  const child = spawn(process.execPath, [path.join(__dirname, "server.mjs")], {
    env: {
      ...process.env,
      HOST: "127.0.0.1",
      PORT: "0",
      DATA_DIR: dir,
      TRUST_CF_PROXY: "1",
      PUBLIC_ROOMS_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET,
    },
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: true,
  });
  let stderr = "";
  child.stderr.on("data", (d) => (stderr += d.toString()));
  let exitedCode = null;
  child.on("exit", (code) => {
    exitedCode = code;
  });

  const port = await new Promise((resolve, reject) => {
    let out = "";
    child.stdout.on("data", (d) => {
      out += d.toString();
      const m = /listening on [^:]+:(\d+)/.exec(out);
      if (m) resolve(Number(m[1]));
    });
    child.once("exit", (c) => reject(new Error(`server exited early (${c}): ${stderr}`)));
  });

  try {
    // Create one real public room so upgrade enters DO async fetch path
    const cr = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.120.1" },
      body: JSON.stringify({ title: "Reset Test", tag: "chill", name: "Host" }),
    });
    const { door } = await cr.json();

    // Fire 400 concurrent upgrades + RSTs (distinct IPs) so ObjectGate queues upgrades while RSTs arrive!
    const key = randomBytes(16).toString("base64");
    await Promise.all(Array.from({ length: 400 }, (_, i) => new Promise((resolve) => {
      const sock = net.connect(port, "127.0.0.1", () => {
        const reset = () => {
          try {
            sock.resetAndDestroy();
          } catch {
            sock.destroy();
          }
          resolve();
        };
        const ip = `198.51.${121 + Math.floor(i / 200)}.${(i % 200) + 1}`;
        sock.write(
          `GET /api/rooms/${door}/ws HTTP/1.1\r\n` +
          `Host: 127.0.0.1:${port}\r\n` +
          `Upgrade: websocket\r\n` +
          `Connection: Upgrade\r\n` +
          `Sec-WebSocket-Key: ${key}\r\n` +
          `Sec-WebSocket-Version: 13\r\n` +
          `CF-Connecting-IP: ${ip}\r\n\r\n`,
          () => {
            if (i % 5 === 0) reset();
            else setTimeout(reset, i % 5);
          },
        );
      });
      sock.on("error", () => resolve());
    })));
    await wait(100);
    assert.equal(exitedCode, null, `T2 CRASH: server exited with code ${exitedCode}: ${stderr}`);
    const hz = await fetch(`http://127.0.0.1:${port}/healthz`);
    assert.equal(hz.status, 200);

    // Also prove deterministically that the upgrade handler attaches a socket "error" listener
    // synchronously BEFORE any await (so ECONNRESET mid-upgrade can never become uncaught).
    const dir2 = makeTempDir();
    const srv2 = await createRelayServer({
      port: 0,
      dataDir: dir2,
      trustCfProxy: true,
      workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    });
    try {
      const { EventEmitter } = await import("node:events");
      const fakeSock = new EventEmitter();
      fakeSock.destroyed = false;
      fakeSock.write = () => {};
      fakeSock.destroy = () => { fakeSock.destroyed = true; };
      const fakeReq = {
        method: "GET",
        url: `/api/rooms/${door}/ws`,
        headers: {
          upgrade: "websocket",
          "sec-websocket-version": "13",
          "sec-websocket-key": key,
          "cf-connecting-ip": "198.51.125.1",
        },
        socket: { remoteAddress: "127.0.0.1" },
      };
      srv2.server.emit("upgrade", fakeReq, fakeSock, Buffer.alloc(0));
      assert.ok(fakeSock.listenerCount("error") >= 1, "T2: upgrade handler must attach socket error listener before await");
      fakeSock.emit("error", Object.assign(new Error("read ECONNRESET"), { code: "ECONNRESET" }));
    } finally {
      await srv2.shutdown({ sendReconnect: false });
      rmDir(dir2);
    }
  } finally {
    if (exitedCode === null) {
      child.kill("SIGTERM");
      await new Promise((r) => child.once("exit", r));
    }
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// T3 + A1: Raw byte scan erasure across .sqlite, -wal, -shm after single-key
//          delete, room close, Directory prune, SIGTERM, and kill -9 + restart
// ---------------------------------------------------------------------------
await test("T3", "raw byte scan of .sqlite, -wal, -shm is clean after single-key delete, room close, and Directory prune", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: {
      PUBLIC_ROOMS_ENABLED: "1",
      PUBLIC_CHAT_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET,
    },
  });
  const { port } = await srv.start();
  try {
    // 1. Create room, join host + guest, mute guest then unmute (single-key delete), then ban guest
    const cr = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.130.1" },
      body: JSON.stringify({ title: "UniqueSecretRoomTitleXYZ", tag: "chill", name: "Host" }),
    });
    const created = await cr.json();
    const door = created.door;
    const wsH = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`, { "CF-Connecting-IP": "198.51.130.1" });
    wsH.send(JSON.stringify({ auth: { ticket: created.ticket } }));
    await waitForMsg(wsH, (m) => m.authed === true);

    const jr = await fetch(`http://127.0.0.1:${port}/api/rooms/${door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.130.99" },
      body: JSON.stringify({ name: "TargetGuest" }),
    });
    const jd = await jr.json();
    const wsG = await openWs(`ws://127.0.0.1:${port}/api/rooms/${door}/ws`, { "CF-Connecting-IP": "198.51.130.99" });
    wsG.send(JSON.stringify({ auth: { ticket: jd.ticket } }));
    const gw = await waitForMsg(wsG, (m) => m.authed === true);

    // Mute -> capture mute hash -> unmute (single-key delete!)
    wsH.send(JSON.stringify({ mod: { action: "mute", targetId: gw.self.id } }));
    await wait(80);
    const muteRow = srv.runtime.kvDb.prepare("SELECT k FROM do_kv WHERE ns = 'PUBLIC_ROOMS' AND obj_id = ? AND k LIKE 'mute:%'").get(door);
    const saltRow = srv.runtime.kvDb.prepare("SELECT v FROM do_kv WHERE ns = 'PUBLIC_ROOMS' AND obj_id = ? AND k = 'mod:salt'").get(door);
    assert.ok(muteRow && saltRow, "mute and salt must exist");
    const muteHash = muteRow.k.slice("mute:".length);
    const saltVal = JSON.parse(saltRow.v);

    wsH.send(JSON.stringify({ mod: { action: "unmute", targetId: gw.self.id } }));
    await wait(80);
    srv.runtime.flushErasureNow();
    const unmuteLeaks = rawScanDir(dir, [muteHash]);
    assert.deepEqual(unmuteLeaks, [], `T3 RAW BYTE LEAK after single-key unmute: ${JSON.stringify(unmuteLeaks)}`);

    // Ban -> capture ban hash -> real closeRoom() (delists from Directory + deleteAll)
    wsH.send(JSON.stringify({ mod: { action: "ban", targetId: gw.self.id } }));
    await wait(80);
    const banRow = srv.runtime.kvDb.prepare("SELECT k FROM do_kv WHERE ns = 'PUBLIC_ROOMS' AND obj_id = ? AND k LIKE 'ban:%'").get(door);
    assert.ok(banRow, "ban must exist");
    const banHash = banRow.k.slice("ban:".length);

    const pubHost = srv.runtime.namespaces.PUBLIC_ROOMS._getOrCreateHost(door);
    await pubHost.gate.run(pubHost, () => pubHost.instance.closeRoom("test_close"));

    // Directory match_blocks + salt delete check
    const dirHost = srv.runtime.namespaces.DIRECTORY._getOrCreateHost("global");
    const fakeSalt = "UniqueMatchBlockSaltValue987654321";
    const fakePair = "UniqueMatchPairKey1234567890abcdef";
    dirHost.storage.sql.exec(
      "INSERT OR REPLACE INTO match_block_salts (salt_id, salt, created_at, expires_at, idle_at) VALUES (?, ?, ?, ?, ?)",
      999, fakeSalt, Date.now() - 20000, Date.now() - 10000, Date.now() - 10000,
    );
    dirHost.storage.sql.exec(
      "INSERT OR REPLACE INTO match_blocks (pair_key, blocker_hash, salt_id, expires_at) VALUES (?, ?, ?, ?)",
      fakePair, "UniqueBlockerHash111111111111", 999, Date.now() - 10000,
    );
    await dirHost.dispatchAlarm();

    // Flush batched WAL truncation (runs automatically every 5s in prod, <=10s deadline)
    srv.runtime.flushErasureNow();

    const leaks = rawScanDir(dir, [
      banHash,
      muteHash,
      saltVal,
      "UniqueSecretRoomTitleXYZ",
      fakeSalt,
      fakePair,
      "UniqueBlockerHash111111111111",
    ]);
    assert.deepEqual(leaks, [], `T3 RAW BYTE LEAK after room close & Directory prune: ${JSON.stringify(leaks)}`);

    wsH.close();
    wsG.close();
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// T3 crash-restart (kill -9 mid-write/delete + restart)
await test("T3-crash", "kill -9 after delete followed by restart erases deleted bytes from WAL and DB on boot", async () => {
  const dir = makeTempDir();
  const secretNeedle = "CrashTestDeletedSecretHash99999999";
  // Child writes and deletes a key WITHOUT flushing WAL, then gets SIGKILLed!
  const child = spawn(process.execPath, [
    "-e",
    `import(${JSON.stringify(path.join(__dirname, "runtime.mjs"))}).then(async ({ createNodeRuntime }) => {
      const rt = await createNodeRuntime({ dataDir: ${JSON.stringify(dir)}, erasureTruncateMs: 0, envVars: {} });
      const h = rt.namespaces.PUBLIC_ROOMS._getOrCreateHost("pub_crash0000000001");
      await h.storage.put("ban:test", ${JSON.stringify(secretNeedle)});
      await h.storage.delete("ban:test");
      process.stdout.write("READY\\n");
      setInterval(() => {}, 1000);
    });`,
  ], { stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
  await new Promise((resolve, reject) => {
    child.stdout.on("data", (d) => { if (d.toString().includes("READY")) resolve(); });
    child.once("exit", (c) => reject(new Error(`child exited early: ${c}`)));
  });
  child.kill("SIGKILL");
  await new Promise((r) => child.once("exit", r));

  // Restart runtime on the same dataDir -> boot checkpoint truncates WAL!
  const rt2 = await createNodeRuntime({ dataDir: dir, envVars: {} });
  try {
    const leaks = rawScanDir(dir, [secretNeedle]);
    assert.deepEqual(leaks, [], `T3-crash leak after kill -9 + restart: ${JSON.stringify(leaks)}`);
  } finally {
    rt2.checkpointAndClose();
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// T4: Throwing alarm is retried (not lost), and hanging boot alarm doesn't block listen()
// ---------------------------------------------------------------------------
await test("T4", "throwing alarm retains row and retries; slow overdue alarm does not block server.start()", async () => {
  const dir = makeTempDir();
  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    alarmRetryBaseMs: 40,
  });
  try {
    const door = "pub_alarmretry0001";
    const host = rt.namespaces.PUBLIC_ROOMS._getOrCreateHost(door);
    // Keep a socket attached so A7 poisoned-DO eviction does not replace our monkey-patched instance.
    host.state.acceptWebSocket(new RelayWebSocket(), ["conn"]);
    let attempts = 0;
    host.instance.alarm = async () => {
      attempts++;
      if (attempts === 1) throw new Error("transient_alarm_failure");
    };
    await host.storage.setAlarm(Date.now() + 20);
    await wait(350);
    assert.ok(attempts >= 2, `T4: throwing alarm must be retried, got attempts=${attempts}`);
    const remaining = await host.storage.getAlarm();
    assert.equal(remaining, null, "alarm row must be cleared only after handler succeeds");
  } finally {
    rt.checkpointAndClose();
    rmDir(dir);
  }

  // Verify slow overdue alarm at boot does NOT block server.start() listening!
  const dir2 = makeTempDir();
  const rtSetup = await createNodeRuntime({
    dataDir: dir2,
    envVars: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  rtSetup.kvDb.prepare("INSERT OR REPLACE INTO do_alarms (ns, obj_id, alarm_ms) VALUES (?, ?, ?)").run("DIRECTORY", "global", Date.now() - 5000);
  rtSetup.checkpointAndClose();

  const srv = await createRelayServer({
    port: 0,
    dataDir: dir2,
    trustCfProxy: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const dirHost = srv.runtime.namespaces.DIRECTORY._getOrCreateHost("global");
  dirHost.instance.alarm = async () => {
    await wait(2000); // slow hanging alarm
  };
  const t0 = Date.now();
  await srv.start();
  const listenMs = Date.now() - t0;
  try {
    assert.ok(listenMs < 1000, `T4: slow overdue alarm blocked server.start() for ${listenMs}ms`);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir2);
  }
});

// ---------------------------------------------------------------------------
// T5 + A2: Bad WS handshake / Upgrade on normal HTTP leaves 0 ghosts; non-v0.6.0 routes 404
// ---------------------------------------------------------------------------
await test("T5", "broken upgrades leave zero ghost sockets and non-v0.6.0 routes return 404 (A2)", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    // A2: legacy routes must return 404
    const privRes = await fetch(`http://127.0.0.1:${port}/room/abcdef0123456789`, {
      headers: { "CF-Connecting-IP": "198.51.140.1" },
    });
    assert.equal(privRes.status, 404, `A2: /room/ must return 404, got ${privRes.status}`);
    const listRes = await fetch(`http://127.0.0.1:${port}/api/lists`, {
      method: "POST",
      headers: { "CF-Connecting-IP": "198.51.140.1" },
    });
    assert.equal(listRes.status, 404, `A2: /api/lists must return 404, got ${listRes.status}`);

    // Create a real public room and send a malformed WS upgrade (missing Sec-WebSocket-Key)
    const cr = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.140.2" },
      body: JSON.stringify({ title: "Ghost Test", tag: "chill", name: "Host" }),
    });
    const { door } = await cr.json();

    // 1. Raw upgrade without Sec-WebSocket-Key -> MUST be rejected immediately with HTTP 400 (kills T5 mutation!)
    const rawResp = await new Promise((resolve) => {
      let data = "";
      const sock = net.connect(port, "127.0.0.1", () => {
        sock.write(
          `GET /api/rooms/${door}/ws HTTP/1.1\r\n` +
          `Host: 127.0.0.1:${port}\r\n` +
          `Upgrade: websocket\r\n` +
          `Connection: Upgrade\r\n` +
          `CF-Connecting-IP: 198.51.140.3\r\n\r\n`,
        );
      });
      sock.on("data", (c) => (data += c.toString("utf8")));
      sock.on("close", () => resolve(data));
      sock.on("error", () => resolve(data));
      setTimeout(() => { sock.destroy(); resolve(data); }, 500);
    });
    assert.ok(rawResp.startsWith("HTTP/1.1 400") && rawResp.includes("bad_websocket_handshake"), `T5: malformed upgrade must return 400 bad_websocket_handshake before DO dispatch, got ${rawResp.slice(0, 80)}`);

    // 2. Normal HTTP request with Upgrade: websocket but NO Connection: Upgrade
    const badHttpStatus = await new Promise((resolve, reject) => {
      const req = http.request(
        {
          host: "127.0.0.1",
          port,
          path: `/api/rooms/${door}/ws`,
          method: "GET",
          headers: { Upgrade: "websocket", "CF-Connecting-IP": "198.51.140.4" },
        },
        (res) => {
          res.resume();
          resolve(res.statusCode);
        },
      );
      req.on("error", reject);
      req.end();
    });
    assert.ok(badHttpStatus === 400 || badHttpStatus === 426, `expected 400/426, got ${badHttpStatus}`);

    await wait(50);
    const host = srv.runtime.namespaces.PUBLIC_ROOMS._hosts.get(door);
    assert.equal(host.openSocketCount, 0, `T5 GHOST SOCKET: expected 0 open sockets, got ${host.openSocketCount}`);
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

// ---------------------------------------------------------------------------
// T6 + T7 + A10: Deploy templates & Node keepAliveTimeout checks
// ---------------------------------------------------------------------------
await test("T6", "Node keepAliveTimeout exceeds cloudflared keepAliveTimeout", async () => {
  const cfYml = fs.readFileSync(path.join(__dirname, "deploy/cloudflared-config.example.yml"), "utf8");
  const cfKaMatch = /keepAliveTimeout:\s*(\d+)s/.exec(cfYml);
  assert.ok(cfKaMatch, "cloudflared keepAliveTimeout must be configured");
  const nodeKaSec = DEFAULT_KEEP_ALIVE_TIMEOUT_MS / 1000;
  const cfKaSec = Number(cfKaMatch[1]);
  assert.ok(nodeKaSec > cfKaSec, `T6 mismatch: Node keepAliveTimeout (${nodeKaSec}s) must exceed cloudflared (${cfKaSec}s)`);
});

await test("T7", "package.json requires Node >=24 and systemd unit has setup steps + A10 hardening", async () => {
  const pkg = JSON.parse(fs.readFileSync(path.join(__dirname, "package.json"), "utf8"));
  assert.match(pkg.engines.node, />=24/, `T7: expected Node >=24 in engines.node, got ${pkg.engines.node}`);
  const unit = fs.readFileSync(path.join(__dirname, "deploy/noobify-live.service"), "utf8");
  assert.match(unit, /useradd|adduser/, "T7: unit header must document noobify user creation");
  assert.match(unit, /npm ci --omit=dev/, "T7: unit header must document npm ci --omit=dev");
  assert.match(unit, /CapabilityBoundingSet=/, "A10: missing CapabilityBoundingSet=");
  assert.match(unit, /RestrictAddressFamilies=/, "A10: missing RestrictAddressFamilies=");
  assert.match(unit, /SystemCallFilter=/, "A10: missing SystemCallFilter=");
});

// ---------------------------------------------------------------------------
// A3 + R2-1: Full rate limiter refuses newcomers when all slots are blocked,
//            and NEVER evicts an active blocked key
// ---------------------------------------------------------------------------
await test("A3", "full rate limiter refuses newcomers when all slots are blocked and never evicts active blocked key", async () => {
  const lim = new BoundedRateLimiter({ name: "TEST", limit: 1, period: 60, maxKeys: 10 });
  assert.equal((await lim.limit({ key: "attacker" })).success, true);
  assert.equal((await lim.limit({ key: "attacker" })).success, false, "attacker must be blocked");
  // Fill remaining 9 slots with blocked keys (count === limit === 1)
  for (let i = 0; i < 9; i++) assert.equal((await lim.limit({ key: `k${i}` })).success, true);
  assert.equal((await lim.limit({ key: "newcomer_over_cap" })).success, false, "A3: newcomer past cap when all slots blocked must be refused");
  // Attacker MUST STILL be blocked (never evicted!)
  assert.equal((await lim.limit({ key: "attacker" })).success, false, "A3: active limit must never be evicted");
});

// ---------------------------------------------------------------------------
// A4: Global outbound byte budget protects memory against bulk slow readers
// ---------------------------------------------------------------------------
await test("A4", "global outbound byte budget closes slow readers past total cap", async () => {
  const sockets = [];
  let totalBuffered = 0;
  const budget = { maxTotalBytes: 4096, currentBytes: () => totalBuffered };
  for (let i = 0; i < 4; i++) {
    const ws = new RelayWebSocket({ maxBufferedBytes: 64 * 1024, globalBudget: budget });
    ws._attachTransport({
      send() { totalBuffered += 1500; },
      close() {},
      terminate() {},
      getBufferedAmount() { return 1500; },
    });
    sockets.push(ws);
  }
  // Each socket is well below its 64KB per-socket limit, but 4 x 1500 = 6000 > 4096 global budget!
  for (const ws of sockets) {
    try { ws.send("x".repeat(1500)); } catch {}
  }
  assert.ok(sockets.some((ws) => ws.readyState === 3), "A4: global byte budget must close slow readers");
});

// ---------------------------------------------------------------------------
// A5: DATA_DIR is required (never falls back to predictable /tmp path)
// ---------------------------------------------------------------------------
await test("A5", "createRelayServer refuses to start without explicit DATA_DIR", async () => {
  await assert.rejects(
    () => createRelayServer({ port: 0, env: {} }),
    /DATA_DIR/,
  );
});

// ---------------------------------------------------------------------------
// A11: >64KB HTTP body returns clean 413 without premature TCP reset
// ---------------------------------------------------------------------------
await test("A11", "oversized >64KB HTTP body receives clean 413 response", async () => {
  const dir = makeTempDir();
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
  });
  const { port } = await srv.start();
  try {
    const res = await fetch(`http://127.0.0.1:${port}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.150.1" },
      body: JSON.stringify({ title: "x".repeat(70 * 1024) }),
    });
    assert.equal(res.status, 413);
    const body = await res.json();
    assert.equal(body.error, "body_too_large");
  } finally {
    await srv.shutdown({ sendReconnect: false });
    rmDir(dir);
  }
});

console.log(`\naudit-r1: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
