// Round 2 B4 regressions at DEFAULT limits (maxObjectQueue=256, maxSocketQueue=64, maxIpQueue=128):
//   a) No attacker: 30 honest users on one NAT address send 5 frames each while one sends a valid
//      pseudonym proof -> 0/30 honest users disconnected.
//   b) One bad classmate: 8 sockets on the same NAT address as 20 honest listeners send 136 frames
//      + 8 proofs inside per-socket budgets -> 0/20 honest listeners cut.
//   c) Outside attacker: 28 sockets across /64s of one IPv6 /48 send 18 frames each while 20 honest
//      listeners on one NAT address send in step -> 0/20 honest listeners cut.
//   d) Closed-address shielding: a closed/evicted flooder must immediately release its pending count
//      so it cannot keep winning "worst flooder" and shield a second flooder.
//   e) Many sockets just under the per-socket line: 24 sockets on one IP sending 16 frames each
//      (total 384 > 256, each < 64) -> flooders cut/bounded, 0/20 honest listeners lost.
//   B3 guard: 1-socket, 48-socket, and 2-address malformed floods are cut, 0/20 honest listeners lost.

import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import WebSocket from "ws";
import { createRelayServer } from "./server.mjs";

const DIR_SECRET = "r2-b4-dir-secret-0123456789abcdef0123456";
const OWNER_SECRET = "r2-b4-own-secret-0123456789abcdef0123457";
const ORIGIN = "https://noobify.xyz";

// Hard overall timeout so this test can never hang.
const HARD_TIMEOUT = setTimeout(() => {
  console.error("FAIL: test-round2-b4.mjs exceeded 45s hard timeout");
  process.exit(2);
}, 45_000);
HARD_TIMEOUT.unref();

const ONLY_ARG = process.argv.find((a) => a.startsWith("--only="));
const ONLY_SET = ONLY_ARG ? new Set(ONLY_ARG.slice("--only=".length).split(",").filter(Boolean)) : null;

let passed = 0;
let failed = 0;
async function runCase(name, fn) {
  if (ONLY_SET) {
    const id = name.split(":")[0].trim();
    if (!ONLY_SET.has(id)) return;
  }
  try {
    await fn();
    passed++;
    console.log(`ok   ${name}`);
  } catch (err) {
    failed++;
    console.error(`FAIL ${name}: ${err?.message || err}`);
  }
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function generateEd25519Keypair() {
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const spki = publicKey.export({ type: "spki", format: "der" });
  const rawPub = spki.subarray(spki.length - 32);
  return { pubB64: rawPub.toString("base64url"), privateKey };
}

function signChallenge(privateKey, challenge) {
  const sig = crypto.sign(null, Buffer.from(challenge, "utf8"), privateKey);
  return sig.toString("base64url");
}

async function startRoom(cap = 50) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-r2b4-"));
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
    },
  });
  const { port } = await srv.start();
  const base = `http://127.0.0.1:${port}`;
  const wsBase = `ws://127.0.0.1:${port}`;

  // Enable chat.
  await fetch(`${base}/api/admin/chat-kill`, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${OWNER_SECRET}`, "cf-connecting-ip": "198.51.100.1" },
    body: JSON.stringify({ disabled: false }),
  });

  const cr = await fetch(`${base}/api/rooms/create`, {
    method: "POST",
    headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.2" },
    body: JSON.stringify({ title: "B4 Room", tag: "chill", name: "Host", cap: Math.min(50, cap), listed: false }),
  });
  const cd = await cr.json();
  assert.equal(cr.status, 201, `create failed: ${JSON.stringify(cd)}`);
  if (cap > 50) {
    const roomHost = srv.runtime.env.PUBLIC_ROOMS._hosts.get(cd.door);
    if (roomHost?.instance) roomHost.instance.cap = cap;
  }

  const connectTicket = (ticket, ip, name) =>
    new Promise((resolve, reject) => {
      const ws = new WebSocket(`${wsBase}/api/rooms/${cd.door}/ws`, {
        headers: { origin: ORIGIN, "cf-connecting-ip": ip },
      });
      let settled = false;
      const timer = setTimeout(() => {
        if (!settled) {
          settled = true;
          try { ws.terminate(); } catch {}
          reject(new Error(`connectTicket timeout for ${name} (${ip})`));
        }
      }, 5000);
      ws.closedInfo = null;
      ws.challenge = null;
      ws.on("close", (code, reason) => {
        ws.closedInfo = { code, reason: reason ? reason.toString("utf8") : "" };
        if (!settled) {
          settled = true;
          clearTimeout(timer);
          reject(new Error(`ws closed before auth for ${name} (${ip}): ${code} ${ws.closedInfo.reason}`));
        }
      });
      ws.once("open", () => {
        ws.send(JSON.stringify({ auth: { ticket, name } }));
      });
      const onMsg = (d) => {
        try {
          const m = JSON.parse(d.toString("utf8"));
          if (m.authed) {
            ws.challenge = m.pseudonym_challenge || m.challenge || null;
            ws.off("message", onMsg);
            if (!settled) {
              settled = true;
              clearTimeout(timer);
              resolve(ws);
            }
          }
        } catch {}
      };
      ws.on("message", onMsg);
      ws.once("error", (err) => {
        if (!settled) {
          settled = true;
          clearTimeout(timer);
          reject(err);
        }
      });
    });

  const hostWs = await connectTicket(cd.ticket, "198.51.100.2", "Host");

  const join = async (ip, name) => {
    const jr = await fetch(`${base}/api/rooms/${cd.door}/join`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": ip },
      body: JSON.stringify({ name }),
    });
    const jd = await jr.json();
    assert.equal(jr.status, 200, `join failed for ${name}: ${jr.status} ${JSON.stringify(jd)}`);
    return await connectTicket(jd.ticket, ip, name);
  };

  return {
    srv,
    port,
    door: cd.door,
    hostWs,
    join,
    async close(sockets = []) {
      for (const s of [hostWs, ...sockets]) {
        try { s.terminate(); } catch {}
      }
      await srv.shutdown({ sendReconnect: false });
      fs.rmSync(dir, { recursive: true, force: true });
    },
  };
}

// Inject a brief async stall on the room DO's webSocketMessage when a proof frame arrives
// (simulating real Ed25519 verification / busy-host latency that stalls the room FIFO gate).
function installProofStall(ctx, stallMs = 35) {
  const host = ctx.srv.runtime.env.PUBLIC_ROOMS._hosts.get(ctx.door);
  assert.ok(host, "room DO host must exist");
  const orig = host.instance.webSocketMessage.bind(host.instance);
  host.instance.webSocketMessage = async (ws, msg) => {
    if (typeof msg === "string" && msg.includes('"pseudonym"')) {
      await sleep(stallMs);
    }
    return await orig(ws, msg);
  };
  return host;
}

// ---- Case (a): No attacker — 30 honest classmates on one NAT send 5 frames each while one sends a proof ----
await runCase("B4-a: 30 honest NAT classmates sending 5 frames each + 1 proof -> 0/30 disconnected", async () => {
  const ctx = await startRoom(50);
  const honest = [];
  try {
    const natIp = "203.0.113.10";
    for (let i = 0; i < 30; i++) {
      honest.push(await ctx.join(natIp, `Classmate${i}`));
    }
    installProofStall(ctx, 40);
    const kp = generateEd25519Keypair();
    const chal = honest[0].challenge || "test-challenge";
    honest[0].send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, chal) } }));
    for (const ws of honest) {
      for (let f = 0; f < 5; f++) {
        ws.send(JSON.stringify({ react: { e: { heart: 1 } } }));
      }
    }
    await sleep(300);
    const lost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(lost, 0, `expected 0/30 honest classmates lost, got ${lost}/30`);
  } finally {
    await ctx.close(honest);
  }
});

// ---- Case (b): One bad classmate — 8 bad sockets on same NAT as 20 honest listeners (0 pending) ----
await runCase("B4-b: 8 bad sockets on same NAT as 20 honest listeners -> 0/20 honest lost, bad cut", async () => {
  const ctx = await startRoom(50);
  const honest = [];
  const bad = [];
  try {
    const natIp = "203.0.113.20";
    for (let i = 0; i < 20; i++) honest.push(await ctx.join(natIp, `Honest${i}`));
    for (let i = 0; i < 8; i++) bad.push(await ctx.join(natIp, `Bad${i}`));
    installProofStall(ctx, 30);
    const kp = generateEd25519Keypair();
    for (const ws of bad) {
      ws.send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, ws.challenge || "c") } }));
      for (let f = 0; f < 17; f++) {
        ws.send(JSON.stringify({ react: { e: { fire: 1 } } }));
      }
    }
    await sleep(450);
    const honestLost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    const badCut = bad.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(honestLost, 0, `expected 0/20 honest listeners lost, got ${honestLost}/20`);
    assert.ok(badCut >= 1, `expected bad classmate sockets to be cut, got ${badCut}/8`);
  } finally {
    await ctx.close([...honest, ...bad]);
  }
});

// ---- Case (c): Outside attacker across /64s of one /48 (28 sockets x 18 frames) vs 20 honest NAT listeners ----
await runCase("B4-c: 28 /64 attacker sockets (18 frames each) vs 20 honest NAT listeners -> 0/20 honest lost", async () => {
  const ctx = await startRoom(50);
  const honest = [];
  const attackers = [];
  try {
    const natIp = "203.0.113.30";
    for (let i = 0; i < 20; i++) honest.push(await ctx.join(natIp, `Honest${i}`));
    for (let i = 0; i < 28; i++) {
      attackers.push(await ctx.join(`2001:db8:abcd:${i.toString(16)}::1`, `Att${i}`));
    }
    installProofStall(ctx, 40);
    const kp = generateEd25519Keypair();
    attackers[0].send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, attackers[0].challenge || "c") } }));
    for (const ws of attackers) {
      for (let f = 0; f < 18; f++) {
        ws.send(JSON.stringify({ react: { e: { fire: 1 } } }));
      }
    }
    for (const ws of honest) {
      for (let f = 0; f < 4; f++) {
        ws.send(JSON.stringify({ react: { e: { heart: 1 } } }));
      }
    }
    await sleep(500);
    const honestLost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    const attCut = attackers.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(honestLost, 0, `expected 0/20 honest listeners lost, got ${honestLost}/20`);
    assert.ok(attCut >= 1, `expected attacker sockets to be evicted on overflow, got ${attCut}/28`);
  } finally {
    await ctx.close([...honest, ...attackers]);
  }
});

// ---- Case (d): Closed-address shielding — evicted flooder 1 must not shield flooder 2 ----
await runCase("B4-d: evicted flooder immediately releases pending count and cannot shield flooder 2", async () => {
  const ctx = await startRoom(50);
  const honest = [];
  const f1 = [];
  const f2 = [];
  let releaseStall = null;
  try {
    for (let i = 0; i < 10; i++) honest.push(await ctx.join("203.0.113.40", `Honest${i}`));
    for (let i = 0; i < 6; i++) f1.push(await ctx.join("198.51.100.41", `F1_${i}`));
    // Spread Flooder 2 across distinct /64s so its per-IP count stays < 128 and ONLY
    // room-queue overflow eviction can catch it; on 8517a13, already-closed F1 keeps
    // winning "worstIp" (132 > 15) and shields F2 completely!
    for (let i = 0; i < 12; i++) f2.push(await ctx.join(`2001:db8:cafe:${i.toString(16)}::1`, `F2_${i}`));
    const host = ctx.srv.runtime.env.PUBLIC_ROOMS._hosts.get(ctx.door);
    const stallGate = new Promise((r) => { releaseStall = r; });
    const orig = host.instance.webSocketMessage.bind(host.instance);
    host.instance.webSocketMessage = async (ws, msg) => {
      if (typeof msg === "string" && msg.includes('"pseudonym"')) {
        await stallGate;
      }
      return await orig(ws, msg);
    };
    const kp = generateEd25519Keypair();
    f1[0].send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, f1[0].challenge || "c") } }));
    // F1 sends 132 frames (22 per socket -> trips ipPending >= 128 and gets evicted while stall holds gate).
    for (const ws of f1) {
      for (let k = 0; k < 22; k++) ws.send(JSON.stringify({ react: { e: { fire: 1 } } }));
    }
    // F2 then sends 12 * 24 = 288 frames (> maxObjectQueue 256) while F1's dead callbacks are still in gate.queue.
    for (const ws of f2) {
      for (let k = 0; k < 24; k++) ws.send(JSON.stringify({ react: { e: { fire: 1 } } }));
    }
    // Wait until F1 eviction has occurred while stallGate STILL holds the DO gate deterministically.
    const deadline = Date.now() + 3000;
    while (Date.now() < deadline && f1.every((w) => w.readyState === 1)) {
      await sleep(10);
    }
    await sleep(30);
    const f1IpPendingMidStall = host._ipPending.get("v4:198.51.100.41") || 0;
    assert.ok(f1IpPendingMidStall < 128, `evicted F1 must release _ipPending immediately during stall, got ${f1IpPendingMidStall}`);
    for (const ws of honest) {
      ws.send(JSON.stringify({ react: { e: { heart: 1 } } }));
    }
    releaseStall();
    await sleep(400);
    const honestLost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    const f1Cut = f1.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    const f2Cut = f2.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(honestLost, 0, `expected 0/10 honest lost, got ${honestLost}`);
    assert.ok(f1Cut >= 1, `expected flooder 1 cut, got ${f1Cut}/6`);
    assert.ok(f2Cut >= 1, `expected flooder 2 cut (not shielded by closed flooder 1), got ${f2Cut}/12`);
    assert.equal(host._socketPending.size, 0, "no stale socket pending entries after drain");
    assert.equal(host._ipPending.size, 0, "no stale ip pending entries after drain");
  } finally {
    if (releaseStall) releaseStall();
    await ctx.close([...honest, ...f1, ...f2]);
  }
});

// ---- Case (e): Many sockets just under per-socket line (24 sockets x 16 frames = 384) ----
await runCase("B4-e: 24 sockets just under per-socket line (16 frames each) -> flooders cut, 0/20 honest lost", async () => {
  const ctx = await startRoom(50);
  const honest = [];
  const flooders = [];
  try {
    for (let i = 0; i < 20; i++) honest.push(await ctx.join("203.0.113.50", `Honest${i}`));
    for (let i = 0; i < 24; i++) flooders.push(await ctx.join("198.51.100.51", `Flood${i}`));
    installProofStall(ctx, 40);
    const kp = generateEd25519Keypair();
    flooders[0].send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, flooders[0].challenge || "c") } }));
    for (const ws of flooders) {
      for (let k = 0; k < 16; k++) ws.send(JSON.stringify({ react: { e: { fire: 1 } } }));
    }
    for (const ws of honest) {
      ws.send(JSON.stringify({ react: { e: { heart: 1 } } }));
    }
    await sleep(500);
    const honestLost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    const floodCut = flooders.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(honestLost, 0, `expected 0/20 honest lost, got ${honestLost}/20`);
    assert.ok(floodCut >= 12, `expected majority of 24 flooder sockets cut, got ${floodCut}/24`);
  } finally {
    await ctx.close([...honest, ...flooders]);
  }
});

// ---- B3 guard: malformed floods from 1 socket, 48 sockets, and 2 addresses cut with 0/20 honest lost ----
await runCase("B3 guard: 1-socket, 48-socket, and 2-address malformed floods cut, 0/20 honest lost", async () => {
  // 1-socket flood
  {
    const ctx = await startRoom(50);
    const honest = [];
    let att = null;
    try {
      for (let i = 0; i < 20; i++) honest.push(await ctx.join("203.0.113.60", `H${i}`));
      att = await ctx.join("198.51.100.61", "Att1");
      for (let k = 0; k < 60; k++) {
        if (att.readyState === 1) att.send("{");
      }
      await sleep(300);
      assert.equal(honest.filter((w) => w.readyState !== 1).length, 0, "1-socket flood must lose 0/20 honest");
      assert.ok(att.readyState !== 1 && att.closedInfo?.code === 1008, "1-socket flooder must be cut 1008");
    } finally {
      await ctx.close([...honest, att]);
    }
  }
  // 2-address (24 + 24 = 48 flooder sockets) across room cap 50? Use 28 flooders (14+14) + 20 honest = 49 <= 50!
  // Plus a 48-socket single-address flood with 1 honest host (49 <= 50) + 20 honest in a 50-cap room would exceed cap 50,
  // so test 48 flooder sockets in a 500-cap radio? No, test 28 flooder sockets (14+14 across 2 IPs) + 20 honest in cap 50,
  // AND 48 flooder sockets on 1 IP with 1 honest host in cap 50!
  {
    const ctx = await startRoom(50);
    const honest = [];
    const flooders = [];
    try {
      for (let i = 0; i < 20; i++) honest.push(await ctx.join("203.0.113.70", `H${i}`));
      for (let i = 0; i < 14; i++) flooders.push(await ctx.join("198.51.100.71", `A1_${i}`));
      for (let i = 0; i < 14; i++) flooders.push(await ctx.join("198.51.100.72", `A2_${i}`));
      for (let k = 0; k < 50; k++) {
        for (const ws of flooders) {
          if (ws.readyState === 1) ws.send("{");
        }
      }
      await sleep(500);
      assert.equal(honest.filter((w) => w.readyState !== 1).length, 0, "2-address flood must lose 0/20 honest");
      assert.equal(flooders.filter((w) => w.readyState !== 1).length, flooders.length, "all 28 2-address flooders must be cut");
    } finally {
      await ctx.close([...honest, ...flooders]);
    }
  }
  {
    // 48 concurrent sockets from 1 IP (29 authed + 19 unauthed = DEFAULT_MAX_SOCKETS_PER_IP=48)
    // flooding malformed frames in the same room as 20 honest authed listeners -> all 48 cut, 0/20 honest lost.
    const ctx = await startRoom(50);
    const honest = [];
    const flooders = [];
    try {
      for (let i = 0; i < 20; i++) honest.push(await ctx.join("203.0.113.80", `H48_${i}`));
      for (let i = 0; i < 29; i++) flooders.push(await ctx.join("198.51.100.81", `FA_${i}`));
      const wsBase = `ws://127.0.0.1:${ctx.port}`;
      for (let i = 0; i < 19; i++) {
        const ws = await new Promise((resolve, reject) => {
          const s = new WebSocket(`${wsBase}/api/rooms/${ctx.door}/ws`, {
            headers: { origin: ORIGIN, "cf-connecting-ip": "198.51.100.81" },
          });
          s.closedInfo = null;
          s.on("close", (code, reason) => { s.closedInfo = { code, reason: reason ? reason.toString("utf8") : "" }; });
          s.once("open", () => resolve(s));
          s.once("error", reject);
        });
        flooders.push(ws);
      }
      assert.equal(flooders.length, 48);
      for (let k = 0; k < 50; k++) {
        for (const ws of flooders) {
          if (ws.readyState === 1) ws.send("{");
        }
      }
      await sleep(700);
      assert.equal(honest.filter((w) => w.readyState !== 1).length, 0, "48-socket malformed flood must lose 0/20 honest");
      assert.equal(flooders.filter((w) => w.readyState !== 1).length, 48, "all 48 flooder sockets must be cut");
    } finally {
      await ctx.close([...honest, ...flooders]);
    }
  }
});

// ---- Case (f): 68 attacker sockets (4 frames each) + 17 honest on one NAT (5 frames each, honest first) -> 0/17 honest cut ----
await runCase("B4-f: 68 attacker sockets (4 frames each) + 17 honest NAT (5 frames each) -> 0/17 honest cut", async () => {
  const ctx = await startRoom(200);
  const honest = [];
  const attackers = [];
  let releaseStall = null;
  try {
    const natIp = "203.0.113.90";
    for (let i = 0; i < 17; i++) honest.push(await ctx.join(natIp, `H17_${i}`));
    for (let i = 0; i < 68; i++) {
      attackers.push(await ctx.join(`2001:db8:${(0x1000 + i).toString(16)}::1`, `A68_${i}`));
    }
    const host = ctx.srv.runtime.env.PUBLIC_ROOMS._hosts.get(ctx.door);
    const stallGate = new Promise((r) => { releaseStall = r; });
    const orig = host.instance.webSocketMessage.bind(host.instance);
    host.instance.webSocketMessage = async (ws, msg) => {
      if (typeof msg === "string" && msg.includes('"pseudonym"')) {
        await stallGate;
      }
      return await orig(ws, msg);
    };
    const kp = generateEd25519Keypair();
    honest[0].send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, honest[0].challenge || "c") } }));
    // Honest listeners send 5 frames each first (85 total), then 68 attackers send 4 frames each (272 total -> >256).
    for (const ws of honest) {
      for (let k = 0; k < 5; k++) ws.send(JSON.stringify({ react: { e: { heart: 1 } } }));
    }
    await sleep(30);
    for (const ws of attackers) {
      for (let k = 0; k < 4; k++) ws.send(JSON.stringify({ react: { e: { fire: 1 } } }));
    }
    await sleep(60);
    releaseStall();
    await sleep(350);
    const honestLost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(honestLost, 0, `expected 0/17 honest cut, got ${honestLost}/17`);
  } finally {
    if (releaseStall) releaseStall();
    await ctx.close([...honest, ...attackers]);
  }
});

// ---- Case (g): 49 honest listeners on separate addresses sending 6 frames each + 1 proof -> 0/49 cut ----
await runCase("B4-g: 49 honest listeners on separate addresses (6 frames each + 1 proof) -> 0/49 cut", async () => {
  const ctx = await startRoom(50);
  const honest = [];
  let releaseStall = null;
  try {
    for (let i = 0; i < 49; i++) {
      honest.push(await ctx.join(`198.51.101.${i + 1}`, `Hon49_${i}`));
    }
    const host = ctx.srv.runtime.env.PUBLIC_ROOMS._hosts.get(ctx.door);
    const stallGate = new Promise((r) => { releaseStall = r; });
    const orig = host.instance.webSocketMessage.bind(host.instance);
    host.instance.webSocketMessage = async (ws, msg) => {
      if (typeof msg === "string" && msg.includes('"pseudonym"')) {
        await stallGate;
      }
      return await orig(ws, msg);
    };
    const kp = generateEd25519Keypair();
    honest[0].send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, honest[0].challenge || "c") } }));
    for (const ws of honest) {
      for (let k = 0; k < 6; k++) ws.send(JSON.stringify({ react: { e: { heart: 1 } } }));
    }
    await sleep(60);
    releaseStall();
    await sleep(350);
    const honestLost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(honestLost, 0, `expected 0/49 honest cut, got ${honestLost}/49`);
  } finally {
    if (releaseStall) releaseStall();
    await ctx.close(honest);
  }
});

// ---- Case (h): Accounting — room-initiated close (kick/auth failure) subtracts _liveQueued immediately & exactly once ----
await runCase("B4-h: room-initiated close (5 kicked sockets x 50 frames) subtracts _liveQueued immediately, 0 honest cut/dropped", async () => {
  const ctx = await startRoom(50);
  const kicked = [];
  const honest = [];
  let releaseStall = null;
  try {
    for (let i = 0; i < 5; i++) kicked.push(await ctx.join(`198.51.102.${i + 1}`, `Kick${i}`));
    for (let i = 0; i < 5; i++) honest.push(await ctx.join(`203.0.113.${i + 100}`, `HonK${i}`));
    const host = ctx.srv.runtime.env.PUBLIC_ROOMS._hosts.get(ctx.door);
    const stallGate = new Promise((r) => { releaseStall = r; });
    const orig = host.instance.webSocketMessage.bind(host.instance);
    host.instance.webSocketMessage = async (ws, msg) => {
      if (typeof msg === "string" && msg.includes('"pseudonym"')) {
        await stallGate;
      }
      return await orig(ws, msg);
    };
    const kp = generateEd25519Keypair();
    ctx.hostWs.send(JSON.stringify({ pseudonym: { pub: kp.pubB64, sig: signChallenge(kp.privateKey, ctx.hostWs.challenge || "c") } }));
    // 5 sockets each queue 50 frames (250 total, right at room queue cap 256) under held gate.
    for (const ws of kicked) {
      for (let k = 0; k < 50; k++) ws.send(JSON.stringify({ react: { e: { fire: 1 } } }));
    }
    const waitDeadline = Date.now() + 2000;
    while (Date.now() < waitDeadline && host._liveQueued < 240) {
      await sleep(10);
    }
    assert.ok(host._liveQueued >= 240, `expected >=240 live queued before kick, got ${host._liveQueued}`);

    // Simulate room-initiated close (kick / auth failure) directly on the 5 server RelayWebSockets while gate is held!
    const kickedRelaySockets = [...host.sockets].filter((s) => {
      const a = s.deserializeAttachment() || {};
      return typeof a.name === "string" && a.name.startsWith("Kick");
    });
    assert.equal(kickedRelaySockets.length, 5, "should locate all 5 kicked RelayWebSockets");
    for (const rws of kickedRelaySockets) {
      rws.close(4003, "kicked");
    }
    // Immediately after room-initiated close (while stallGate STILL holds the DO gate):
    // _liveQueued must drop to <= 1 (only host's proof), NOT remain stuck at ~250!
    assert.ok(host._liveQueued <= 5, `room-initiated close must subtract _liveQueued immediately, got ${host._liveQueued}`);

    // Honest listeners send 4 frames each while stall is still held -> none dropped, none closed!
    for (const ws of honest) {
      for (let k = 0; k < 4; k++) ws.send(JSON.stringify({ react: { e: { heart: 1 } } }));
    }
    await sleep(40);
    assert.ok(host._liveQueued >= 20, `honest frames must be accepted onto queue after kicks freed space, got ${host._liveQueued}`);

    releaseStall();
    await sleep(400);
    const honestLost = honest.filter((ws) => ws.readyState !== 1 || ws.closedInfo !== null).length;
    assert.equal(honestLost, 0, `expected 0/5 honest lost, got ${honestLost}`);
    assert.equal(host._liveQueued, 0, `_liveQueued must return to exactly 0 after drain, got ${host._liveQueued}`);
    assert.equal(host._socketPending.size, 0, "_socketPending must be empty after drain");
    assert.equal(host._ipPending.size, 0, "_ipPending must be empty after drain");
  } finally {
    if (releaseStall) releaseStall();
    await ctx.close([...kicked, ...honest]);
  }
});

console.log(`\nround2-b4: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
