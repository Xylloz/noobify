// Wave B routes through the real Node server (relay/node/server.mjs), not worker.fetch:
// B1: POST /api/live/handoff is routed, answers, does a full web -> desktop seat swap, and
//     has the per-address limit (ROOMS_JOIN) like the other join paths;
//     every other new or renamed route answers here too (six vibes and "anything" at the
//     matchmaker with old names, the six radio stations, room tags);
// B4: a duet report keeps the pair apart in every vibe and after a server restart.
//   node relay/node/test-wave-b-node.mjs

import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { WebSocket } from "ws";
import { createRelayServer } from "./server.mjs";
// A real restart starts a new process; in this one test process the in-memory pair blocks
// must be cleared by hand, or they would hide a missing Directory row.
const _resetProcessPairBlocks = (await import("../src/pair_blocks.js").catch(() => ({})))._resetProcessPairBlocks || (() => {});

const DIR_SECRET = randomBytes(24).toString("hex");
const OWNER_SECRET = randomBytes(24).toString("hex");
const ORIGIN = "https://noobify.xyz";

let passed = 0;
let failed = 0;
async function test(name, fn) {
  try {
    await fn();
    passed++;
    console.log(`ok   ${name}`);
  } catch (err) {
    failed++;
    console.error(`FAIL ${name}: ${err?.message || err}`);
  }
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

function openWs(url, headers = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url, { headers });
    ws._msgs = [];
    ws.on("message", (d) => {
      try { ws._msgs.push(JSON.parse(d.toString("utf8"))); } catch { ws._msgs.push(d.toString("utf8")); }
    });
    ws.once("open", () => resolve(ws));
    ws.once("unexpected-response", (_req, res) => reject(Object.assign(new Error(`WS HTTP ${res.statusCode}`), { status: res.statusCode })));
    ws.once("error", reject);
  });
}
async function waitForMsg(ws, pred, timeoutMs = 4000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const hit = ws._msgs.find(pred);
    if (hit) return hit;
    await wait(15);
  }
  throw new Error(`timed out waiting for a message; got=${JSON.stringify(ws._msgs).slice(0, 400)}`);
}
async function waitClosed(ws, timeoutMs = 4000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline && ws.readyState !== WebSocket.CLOSED) await wait(15);
  return ws.readyState === WebSocket.CLOSED;
}

async function startServer(dir, extra = {}) {
  const srv = await createRelayServer({
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "1", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    ...extra,
  });
  const { port } = await srv.start();
  return { srv, base: `http://127.0.0.1:${port}`, wsBase: `ws://127.0.0.1:${port}` };
}
const H = (ip, more = {}) => Object.fromEntries(Object.entries({ "content-type": "application/json", Origin: ORIGIN, "CF-Connecting-IP": ip, ...more }).filter(([, v]) => v !== undefined));
const post = async (base, p, ip, body, more) => {
  const r = await fetch(`${base}${p}`, { method: "POST", headers: H(ip, more), body: JSON.stringify(body) });
  let data = null;
  try { data = await r.json(); } catch {}
  return { status: r.status, data };
};
async function matchPair(base, vibe, ipA, ipB) {
  const a = await post(base, `/api/match/${vibe}/enqueue`, ipA, { name: "Alice" });
  const b = await post(base, `/api/match/${vibe}/enqueue`, ipB, { name: "Bob" });
  return { a, b, matched: b.data?.status === "matched" || a.data?.status === "matched" };
}
async function leaveBoth(base, vibe, m, ipA, ipB) {
  for (const [r, ip] of [[m.a, ipA], [m.b, ipB]]) {
    if (r.data?.queue_token) await post(base, `/api/match/${vibe}/leave`, ip, { queue_token: r.data.queue_token, epoch: r.data.epoch });
  }
}

// Lets a test move the server's clock forward (the server runs in this process).
let clockOffset = 0;
const realNow = Date.now.bind(Date);
Date.now = () => realNow() + clockOffset;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-waveb-node-"));
let S = await startServer(dir);

try {
  // ---------- B1: the handoff route on the real server ----------
  await test("B1: POST /api/live/handoff is routed (not 404) and answers invalid_code for a bad code", async () => {
    const r = await post(S.base, "/api/live/handoff", "198.51.100.30", { x: "not-a-code", client: "desktop" });
    assert.notEqual(r.status, 404);
    assert.equal(r.status, 400);
    assert.equal(r.data?.error, "invalid_code");
  });
  await test("B1: the handoff route refuses non-desktop clients (403) and GET (405) here too", async () => {
    const r = await post(S.base, "/api/live/handoff", "198.51.100.31", { x: "x", client: "ios" });
    assert.equal(r.status, 403);
    assert.equal(r.data?.error, "mobile_handoff_disabled");
    const g = await fetch(`${S.base}/api/live/handoff`, { headers: { "CF-Connecting-IP": "198.51.100.31" } });
    assert.equal(g.status, 405);
  });
  await test("B1: a full web -> desktop seat swap works through the Node server", async () => {
    const cr = await post(S.base, "/api/rooms/create", "198.51.100.40", { title: "Swap test", tag: "study", name: "Host", listed: false });
    assert.equal(cr.status, 201);
    const web = await openWs(`${S.wsBase}/api/rooms/${cr.data.door}/ws`, { Origin: ORIGIN, "CF-Connecting-IP": "198.51.100.40" });
    web.send(JSON.stringify({ auth: { ticket: cr.data.ticket } }));
    const authed = await waitForMsg(web, (m) => m.authed === true);
    web.send(JSON.stringify({ handoff_mint: true }));
    const { handoff } = await waitForMsg(web, (m) => m.handoff?.code);
    const red = await post(S.base, "/api/live/handoff", "198.51.100.41", { x: handoff.code, client: "desktop" }, { Origin: undefined });
    assert.equal(red.status, 200, JSON.stringify(red.data));
    assert.equal(red.data.door, cr.data.door);
    const again = await post(S.base, "/api/live/handoff", "198.51.100.41", { x: handoff.code, client: "desktop" });
    assert.equal(again.status, 410, "a replayed code is refused");
    const desk = await openWs(`${S.wsBase}/api/rooms/${cr.data.door}/ws`, { Origin: ORIGIN, "CF-Connecting-IP": "198.51.100.41" });
    desk.send(JSON.stringify({ auth: { ticket: red.data.ticket } }));
    const dAuth = await waitForMsg(desk, (m) => m.authed === true);
    assert.equal(dAuth.self.id, authed.self.id, "same seat");
    assert.ok(await waitClosed(web), "the web socket is closed after the swap");
    desk.close();
  });

  // ---------- Every other new or renamed route answers on this server ----------
  await test("routes: the matchmaker takes all six vibes, 'anything' and the old names", async () => {
    const vibes = ["study", "afterhours", "hiphop", "club", "indie", "hype", "anything", "chill", "house", "citypop", "rock", "phonk"];
    for (let i = 0; i < vibes.length; i++) {
      const ip = `198.51.100.${60 + i}`;
      const r = await post(S.base, `/api/match/${vibes[i]}/enqueue`, ip, { name: "Solo" });
      assert.equal(r.status, 200, `${vibes[i]}: ${r.status} ${JSON.stringify(r.data)}`);
      await post(S.base, `/api/match/${vibes[i]}/leave`, ip, { queue_token: r.data.queue_token, epoch: r.data.epoch });
    }
    const bad = await post(S.base, "/api/match/nope/enqueue", "198.51.100.90", { name: "Solo" });
    assert.notEqual(bad.status, 200);
  });
  await test("routes: GET /api/radio lists the six stations; each station route answers (unapproved = 503, never 404)", async () => {
    const r = await fetch(`${S.base}/api/radio`, { headers: { "CF-Connecting-IP": "198.51.100.91" } });
    assert.equal(r.status, 200);
    const j = await r.json();
    assert.deepEqual(j.stations.map((s) => s.id).sort(), ["afterhours", "club", "hiphop", "hype", "indie", "study"]);
    for (const id of ["study", "hype", "chill"]) {
      const s = await fetch(`${S.base}/api/radio/${id}`, { headers: { "CF-Connecting-IP": "198.51.100.92" } });
      assert.equal(s.status, 503, `${id}: ${s.status}`);
    }
  });
  await test("routes: room list by new and old tag names answers", async () => {
    for (const tag of ["study", "club", "chill"]) {
      const r = await fetch(`${S.base}/api/rooms?tag=${tag}`, { headers: { "CF-Connecting-IP": "198.51.100.93" } });
      assert.equal(r.status, 200);
    }
  });
  // ---------- B4 through the real server, across vibes and a restart ----------
  const IPA = "198.51.100.110";
  const IPB = "203.0.113.111";
  await test("B4: after a duet report the pair is not matched in another vibe", async () => {
    const m = await matchPair(S.base, "hiphop", IPA, IPB);
    assert.ok(m.matched, "the pair matched in hiphop");
    const aStatus = m.a.data.status === "matched" ? m.a : await post(S.base, "/api/match/hiphop/status", IPA, { queue_token: m.a.data.queue_token, epoch: m.a.data.epoch });
    const wsA = await openWs(`${S.wsBase}/api/rooms/${m.b.data.door}/ws`, { Origin: ORIGIN, "CF-Connecting-IP": IPA });
    const wsB = await openWs(`${S.wsBase}/api/rooms/${m.b.data.door}/ws`, { Origin: ORIGIN, "CF-Connecting-IP": IPB });
    wsA.send(JSON.stringify({ auth: { ticket: aStatus.data.ticket } }));
    wsB.send(JSON.stringify({ auth: { ticket: m.b.data.ticket } }));
    await waitForMsg(wsA, (x) => x.authed === true);
    await waitForMsg(wsB, (x) => x.authed === true);
    wsA.send(JSON.stringify({ report: {} }));
    await waitForMsg(wsA, (x) => x.reported === true);
    assert.ok(await waitClosed(wsB), "the reported partner is closed");
    for (const v of ["anything", "study", "club"]) {
      const again = await matchPair(S.base, v, IPA, IPB);
      assert.equal(again.matched, false, `${v}: the pair must not match again`);
      await leaveBoth(S.base, v, again, IPA, IPB);
    }
  });
  await test("B4: after a server restart (same data) the pair is still not matched", async () => {
    await S.srv.shutdown({ sendReconnect: false });
    _resetProcessPairBlocks();
    S = await startServer(dir);
    for (const v of ["indie", "hype", "hiphop"]) {
      const again = await matchPair(S.base, v, IPA, IPB);
      assert.equal(again.matched, false, `${v}: the pair must not match after restart`);
      await leaveBoth(S.base, v, again, IPA, IPB);
    }
    const other = await matchPair(S.base, "indie", IPA, "192.0.2.150");
    assert.ok(other.matched, "the reporter still matches someone else");
  });
} finally {
  await S.srv.shutdown({ sendReconnect: false });
}

const dir3 = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-waveb-node-salt-"));
let R = await startServer(dir3);
try {
  // R2-B4: a report 36 minutes into a duet (past the receipt and its salt grace), then a
  // restart and a second server on the same data. Fresh data, so no older block holds the salt.
  const IPC = "198.51.100.120";
  const IPD = "203.0.113.121";
  await test("R2-B4: a report 36 minutes in keeps the pair apart after a restart and on a second server", async () => {
    const m = await matchPair(R.base, "study", IPC, IPD);
    assert.ok(m.matched, "the pair matched in study");
    const cStatus = m.a.data.status === "matched" ? m.a : await post(R.base, "/api/match/study/status", IPC, { queue_token: m.a.data.queue_token, epoch: m.a.data.epoch });
    const wsC = await openWs(`${R.wsBase}/api/rooms/${m.b.data.door}/ws`, { Origin: ORIGIN, "CF-Connecting-IP": IPC });
    const wsD = await openWs(`${R.wsBase}/api/rooms/${m.b.data.door}/ws`, { Origin: ORIGIN, "CF-Connecting-IP": IPD });
    wsC.send(JSON.stringify({ auth: { ticket: cStatus.data.ticket } }));
    wsD.send(JSON.stringify({ auth: { ticket: m.b.data.ticket } }));
    await waitForMsg(wsC, (x) => x.authed === true);
    await waitForMsg(wsD, (x) => x.authed === true);
    clockOffset += 36 * 60_000; // nobody else matches meanwhile, so nothing refreshes the salt
    wsD.send(JSON.stringify({ report: {} }));
    await waitForMsg(wsD, (x) => x.reported === true);
    assert.ok(await waitClosed(wsC), "the reported partner is closed");
    clockOffset += 6 * 60_000; // past the re-pair cooldown
    await R.srv.shutdown({ sendReconnect: false });
    _resetProcessPairBlocks();
    R = await startServer(dir3);
    for (const v of ["study", "anything"]) {
      const again = await matchPair(R.base, v, IPC, IPD);
      assert.equal(again.matched, false, `${v}: the pair must not match after restart`);
      await leaveBoth(R.base, v, again, IPC, IPD);
    }
    _resetProcessPairBlocks();
    const S2 = await startServer(dir3);
    try {
      for (const v of ["hype", "afterhours"]) {
        const again = await matchPair(S2.base, v, IPC, IPD);
        assert.equal(again.matched, false, `${v}: the pair must not match on a second server`);
        await leaveBoth(S2.base, v, again, IPC, IPD);
      }
    } finally {
      await S2.srv.shutdown({ sendReconnect: false });
    }
  });
} finally {
  await R.srv.shutdown({ sendReconnect: false });
}

// ---------- B1: the per-address limit on the handoff route ----------
const dir2 = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-waveb-node-rl-"));
const L = await startServer(dir2, { rateLimitOverrides: { ROOMS_JOIN: { limit: 3, period: 60 } }, drainMs: 0, hardShutdownMs: 2000 });
try {
  await test("B1: the handoff route is limited per address (ROOMS_JOIN) on the Node server", async () => {
    const codes = [];
    for (let i = 0; i < 6; i++) codes.push((await post(L.base, "/api/live/handoff", "198.51.100.200", { x: "bad", client: "desktop" })).status);
    assert.deepEqual(codes.slice(0, 3), [400, 400, 400], codes.join(","));
    assert.ok(codes.slice(3).every((c) => c === 429), codes.join(","));
    // Once limited, the server itself refuses before reading the body and closes the connection.
    const pre = await fetch(`${L.base}/api/live/handoff`, { method: "POST", headers: H("198.51.100.200"), body: JSON.stringify({ x: "bad", client: "desktop" }) });
    assert.equal(pre.status, 429);
    assert.equal(pre.headers.get("connection"), "close", "the early per-address refusal closes the connection");
    await pre.arrayBuffer().catch(() => {});
    const other = await post(L.base, "/api/live/handoff", "198.51.100.201", { x: "bad", client: "desktop" });
    assert.equal(other.status, 400, "another address is not limited");
  });
} finally {
  await L.srv.shutdown({ sendReconnect: false });
}
for (const d of [dir, dir2, dir3]) fs.rmSync(d, { recursive: true, force: true });

console.log(`\nwave-b-node: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
