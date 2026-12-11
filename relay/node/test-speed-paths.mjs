// Regression tests for the Round 1 speed optimizations:
// - GET /api/rooms ready-made Buffer fast-path (CORS, 429 pre-block, instant delist invalidation)
// - Direct in-process DO calls for matching (keeps all name/block/salt checks intact)
// - Pre-framed RFC 6455 shared text frame broadcast + cork/uncork on real WebSockets

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import WebSocket from "ws";
import { createRelayServer } from "./server.mjs";
import { DIRECT_DO_CALL } from "./runtime.mjs";
import { DIRECTORY_NAME } from "../src/directory.js";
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

console.log(`\nSpeed-path tests: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
