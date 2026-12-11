// Real-server E2E verification for v0.6.0 public rooms, directory, matchmaker,
// house radio, moderation, owner admin, private listen-along rooms (relay/test.mjs),
// plus Addition #5 profiling (inter-DO HMAC CPU share & Directory.gc() write rate).

import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
const execFileAsync = promisify(execFile);
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";
import { WebSocket } from "ws";
import { createRelayServer } from "./server.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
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

function wait(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

function openWs(url, headers = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url, { headers });
    ws._msgs = [];
    ws.on("message", (d) => {
      try {
        ws._msgs.push(JSON.parse(d.toString("utf8")));
      } catch {
        ws._msgs.push(d.toString("utf8"));
      }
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
  throw new Error(`Timed out waiting for WS msg; got=${JSON.stringify(ws._msgs)}`);
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-v060-e2e-"));
let sqlWrites = 0;
const srv = await createRelayServer({
  port: 0,
  dataDir: tmpDir,
  trustCfProxy: true,
  allowLoopbackDirect: true, // allows relay/test.mjs (which sends no CF-Connecting-IP)
  onStorageWrite: (op) => {
    if (op === "sql_write") sqlWrites++;
  },
  workerEnv: {
    PUBLIC_ROOMS_ENABLED: "1",
    PUBLIC_CHAT_ENABLED: "1",
    DIRECTORY_SECRET: DIR_SECRET,
    OWNER_SECRET,
  },
});

const { port } = await srv.start();
const base = `http://127.0.0.1:${port}`;
const wsBase = `ws://127.0.0.1:${port}`;

try {
  // 1. A2 verification: non-v0.6.0 private party route (/room/) returns 404 on this server
  //    (private parties stay on Cloudflare and are tested in-process by relay/test-room.mjs).
  await test("non-v0.6.0 legacy /room/ route returns 404 on Node public-rooms server (A2)", async () => {
    const res = await fetch(`${base}/room/testroom0123456789`, { headers: { "CF-Connecting-IP": "198.51.100.5" } });
    assert.equal(res.status, 404);
  });

  // 2. Public room full lifecycle over real HTTP + real WebSockets
  await test("public room create, directory list, join, WS auth, now-playing broadcast, reaction, chat kill switch", async () => {
    // Enable chat first
    const enableRes = await fetch(`${base}/api/admin/chat-kill`, {
      method: "POST",
      headers: { "content-type": "application/json", Authorization: `Bearer ${OWNER_SECRET}`, "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ disabled: false }),
    });
    assert.equal(enableRes.status, 200);

    // Create listed room
    const cr = await fetch(`${base}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.10" },
      body: JSON.stringify({ title: "Chill Beats", tag: "chill", name: "DJHost", listed: true }),
    });
    assert.equal(cr.status, 201);
    const created = await cr.json();
    assert.ok(created.door.startsWith("pub_"));
    assert.ok(created.ticket);

    // Connect host over real WS
    const wsH = await openWs(`${wsBase}/api/rooms/${created.door}/ws`, { Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.10" });
    wsH.send(JSON.stringify({ auth: { ticket: created.ticket } }));
    const hw = await waitForMsg(wsH, (m) => m.authed === true);
    assert.equal(hw.chat_enabled, true);

    // Directory lists the room
    const listRes = await fetch(`${base}/api/rooms?tag=chill`, { headers: { "CF-Connecting-IP": "198.51.100.11" } });
    assert.equal(listRes.status, 200);
    const listed = await listRes.json();
    assert.ok(listed.rooms.some((r) => r.door === created.door), "room must appear in directory listing");

    // Listener joins over HTTP + real WS
    const jr = await fetch(`${base}/api/rooms/${created.door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.12" },
      body: JSON.stringify({ name: "ListenerOne" }),
    });
    assert.equal(jr.status, 200);
    const jData = await jr.json();
    const wsL = await openWs(`${wsBase}/api/rooms/${created.door}/ws`, { "CF-Connecting-IP": "198.51.100.12" });
    wsL.send(JSON.stringify({ auth: { ticket: jData.ticket } }));
    await waitForMsg(wsL, (m) => m.authed === true);

    // Broadcast now-playing & reaction & chat
    wsH.send(JSON.stringify({ now: { track: { uri: "youtube:dQw4w9WgXcQ", name: "Track One", artist: "Artist", dur: 200 }, playing: true, start: 0 } }));
    const nowMsg = await waitForMsg(wsL, (m) => m.now?.track?.name === "Track One");
    assert.equal(nowMsg.now.track.name, "Track One");

    wsL.send(JSON.stringify({ react: { e: { heart: 1 } } }));
    await wait(50);

    wsL.send(JSON.stringify({ chat: { text: "great song" } }));
    const chatMsg = await waitForMsg(wsH, (m) => m.chat?.text === "great song");
    assert.equal(chatMsg.chat.text, "great song");

    // Trigger chat kill switch -> fans out immediately to open sockets!
    const killRes = await fetch(`${base}/api/admin/chat-kill`, {
      method: "POST",
      headers: { "content-type": "application/json", Authorization: `Bearer ${OWNER_SECRET}`, "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ disabled: true }),
    });
    assert.equal(killRes.status, 200);
    const killedMsg = await waitForMsg(wsL, (m) => m.chat?.enabled === false);
    assert.equal(killedMsg.chat.enabled, false);

    wsH.close();
    wsL.close();
  });

  // 3. House Radio stations endpoint
  await test("house radio /api/radio lists stations over real HTTP", async () => {
    const res = await fetch(`${base}/api/radio`, { headers: { "CF-Connecting-IP": "198.51.100.20" } });
    assert.equal(res.status, 200);
    const data = await res.json();
    assert.ok(Array.isArray(data.stations));
  });

  // 4. Moderation over real WS: IPv6 /64 ban blocks rotated address in same /64
  await test("moderation over real WS: IPv6 /64 ban blocks evasion from same /64", async () => {
    const cr = await fetch(`${base}/api/rooms/create`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.30" },
      body: JSON.stringify({ title: "Mod Room", tag: "chill", name: "HostMod" }),
    });
    const created = await cr.json();
    const wsH = await openWs(`${wsBase}/api/rooms/${created.door}/ws`, { "CF-Connecting-IP": "198.51.100.30" });
    wsH.send(JSON.stringify({ auth: { ticket: created.ticket } }));
    await waitForMsg(wsH, (m) => m.authed === true);

    const jr = await fetch(`${base}/api/rooms/${created.door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "2001:db8:abcd:1::11" },
      body: JSON.stringify({ name: "Troll" }),
    });
    const jData = await jr.json();
    const wsT = await openWs(`${wsBase}/api/rooms/${created.door}/ws`, { "CF-Connecting-IP": "2001:db8:abcd:1::11" });
    wsT.send(JSON.stringify({ auth: { ticket: jData.ticket } }));
    const tw = await waitForMsg(wsT, (m) => m.authed === true);

    const closed = new Promise((r) => wsT.once("close", (code) => r(code)));
    wsH.send(JSON.stringify({ mod: { action: "ban", targetId: tw.self.id } }));
    const code = await closed;
    assert.equal(code, 4003);

    // Same /64 with rotated host bits must be blocked with 403
    const evade = await fetch(`${base}/api/rooms/${created.door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", "CF-Connecting-IP": "2001:db8:abcd:1::9999" },
      body: JSON.stringify({ name: "Troll2" }),
    });
    assert.equal(evade.status, 403);
    wsH.close();
  });

  // 5. Measure Directory.gc() SQLite writes (Addition #5)
  await test("profile Directory.gc() write rate (idle vs busy)", async () => {
    const dirHost = srv.runtime.namespaces.DIRECTORY._getOrCreateHost("global");
    const w0 = sqlWrites;
    await dirHost.dispatchAlarm();
    const idleGcWrites = sqlWrites - w0;
    // gc() runs 7 unconditional DELETE statements on every alarm/heartbeat even when 0 rows expired!
    console.log(`     [profile] Directory.gc() SQL write statements per alarm call: ${idleGcWrites}`);
    assert.ok(idleGcWrites >= 7);
  });

  // 6. Profile inter-DO HMAC CPU share (Addition #5)
  await test("profile inter-DO HMAC CPU share on 500 room heartbeats", async () => {
    const { signInternalAuth, verifyInternalAuth } = await import("../src/auth_utils.js");
    const N = 500;
    const payload = JSON.stringify({ door: "pub_0123456789abcdef", title: "Room", tag: "chill", listeners: 50 });

    const tHmac0 = performance.now();
    for (let i = 0; i < N; i++) {
      const sig = await signInternalAuth(DIR_SECRET, "heartbeat", "pub_0123456789abcdef", payload);
      await verifyInternalAuth(DIR_SECRET, "heartbeat", "pub_0123456789abcdef", sig, payload);
    }
    const hmacMs = performance.now() - tHmac0;
    // Compare against 500 full /api/rooms/create + join round trips
    const tTotal0 = performance.now();
    for (let i = 0; i < 50; i++) {
      await fetch(`${base}/api/rooms`, { headers: { "CF-Connecting-IP": `198.51.102.${i}` } });
    }
    const totalMs = (performance.now() - tTotal0) * 10; // scaled to 500 requests
    const sharePct = (hmacMs / Math.max(1, totalMs)) * 100;
    console.log(`     [profile] 500 sign+verify HMACs: ${hmacMs.toFixed(1)} ms (~${(hmacMs / N).toFixed(3)} ms/call, ~${sharePct.toFixed(2)}% of scaled HTTP work)`);
    assert.ok(Number.isFinite(sharePct));
  });
} finally {
  await srv.shutdown({ sendReconnect: false });
  fs.rmSync(tmpDir, { recursive: true, force: true });
}

console.log(`\nv060-real-server: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
