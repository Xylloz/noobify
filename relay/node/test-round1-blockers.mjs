// Round 1 audit blocker regression & 5-run attack verification suite:
// - B3: malformed JSON / non-object / repeated auth frames charged & disconnected (5 runs, 0 honest lost)
// - B4: room queue overflow evicts flooding address across 24 sockets, NEVER honest listeners (5 runs, 0 honest lost)
// - B5: route hit <=1s after receipt/block expiry forces pruneStale in scheduleAlarm (0 expired rows left)
// - T1: parsePositiveInt rejects empty/NaN/0/negative env values and defaults to 48 / 128
//   node relay/node/test-round1-blockers.mjs

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { WebSocket } from "ws";
import {
  createRelayServer,
  parsePositiveInt,
  DEFAULT_MAX_SOCKETS_PER_IP,
  DEFAULT_MAX_SOCKETS_PER_48,
} from "./server.mjs";
import { createNodeRuntime } from "./runtime.mjs";

const DIR_SECRET = "r1-blocker-dir-secret-0123456789abcdef01";
const OWNER_SECRET = "r1-blocker-own-secret-0123456789abcdef02";
const ORIGIN = "https://noobify.xyz";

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
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- T1: parsePositiveInt & raised limits ----
check(DEFAULT_MAX_SOCKETS_PER_IP === 48 && DEFAULT_MAX_SOCKETS_PER_48 === 128, "T1: defaults raised to 48 (/64) and 128 (/48)");
check(
  parsePositiveInt("", 48) === 48 &&
    parsePositiveInt("   ", 48) === 48 &&
    parsePositiveInt("abc", 48) === 48 &&
    parsePositiveInt("0", 48) === 48 &&
    parsePositiveInt("-10", 48) === 48 &&
    parsePositiveInt(NaN, 48) === 48 &&
    parsePositiveInt("32", 48) === 32,
  "T1: parsePositiveInt falls back to default on missing/empty/NaN/0/negative",
);

// ---- B5: route hit <=1s after receipt/block expiry must NOT lose Directory erase alarm ----
{
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-b5-"));
  let fakeNow = 1_780_500_000_000;
  const origNow = Date.now;
  Date.now = () => fakeNow;
  const rt = await createNodeRuntime({
    dataDir: tmpDir,
    nowFn: () => fakeNow,
    idleSweepMs: 0,
    erasureTruncateMs: 0,
    envVars: {
      PUBLIC_ROOMS_ENABLED: "1",
      MATCH_BLOCK_TTL_MS: "5000",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET: OWNER_SECRET,
    },
  });
  try {
    // Match two users so a receipt is written (expires at fakeNow + 5000).
    const e1 = await rt.fetch(new Request("https://relay.local/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.1" },
      body: JSON.stringify({ name: "A" }),
    }));
    await e1.json();
    const e2 = await rt.fetch(new Request("https://relay.local/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.2" },
      body: JSON.stringify({ name: "B" }),
    }));
    const d2 = await e2.json();
    // Create a block too (expires at fakeNow + 5000).
    const blk = await rt.fetch(new Request("https://relay.local/api/match/chill/block", {
      method: "POST",
      headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.2" },
      body: JSON.stringify({ peer_match_id: d2.peer_match_id, match_receipt: d2.match_receipt }),
    }));
    check(blk.status === 200, "B5: seeded match receipt and block (TTL=5s)");

    // Advance 4500ms and hit /api/rooms so pruneStale runs and sets _lastPruneAt = T+4500.
    fakeNow += 4500;
    await rt.fetch(new Request("https://relay.local/api/rooms?tag=chill", {
      headers: { "cf-connecting-ip": "198.51.100.3" },
    }));

    // Advance 1000ms (now T+5500 = 500ms past expiry, ONLY 1s after _lastPruneAt -> within 5s throttle!)
    // Trigger a route that calls scheduleAlarm (e.g. a new room create + heartbeat or /internal/match-salt).
    fakeNow += 1000;
    const dirHost = rt.namespaces.DIRECTORY._getOrCreateHost("global");
    await dirHost.instance.scheduleAlarm(fakeNow);

    const remReceipts = dirHost.instance.sql.exec("SELECT COUNT(*) AS c FROM match_receipts WHERE expires_at <= ?", fakeNow).toArray()[0].c;
    const remBlocks = dirHost.instance.sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE expires_at <= ?", fakeNow).toArray()[0].c;
    check(Number(remReceipts) === 0 && Number(remBlocks) === 0, `B5: scheduleAlarm force-pruned expired rows within 5s throttle (receipts=${remReceipts}, blocks=${remBlocks})`);
  } finally {
    Date.now = origNow;
    rt.checkpointAndClose();
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

// Helper for B3 and B4 real-server attack runs
async function openAuthedWs(base, wsBase, door, ip, name) {
  const jr = await fetch(`${base}/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": ip },
    body: JSON.stringify({ name }),
  });
  const jd = await jr.json();
  if (jr.status !== 200) throw new Error(`join failed ${jr.status}: ${JSON.stringify(jd)}`);
  return await new Promise((resolve, reject) => {
    const ws = new WebSocket(`${wsBase}/api/rooms/${door}/ws`, {
      headers: { origin: ORIGIN, "cf-connecting-ip": ip },
    });
    ws.closedInfo = null;
    ws.on("close", (code, reason) => {
      ws.closedInfo = { code, reason: reason ? reason.toString("utf8") : "" };
    });
    ws.once("open", () => {
      ws.send(JSON.stringify({ auth: { ticket: jd.ticket, name } }));
    });
    const onMsg = (d) => {
      try {
        const m = JSON.parse(d.toString("utf8"));
        if (m.authed) {
          ws.off("message", onMsg);
          resolve(ws);
        }
      } catch {}
    };
    ws.on("message", onMsg);
    ws.once("error", reject);
  });
}

// ---- B3: 5 runs of malformed-frame flood (invalid JSON, non-object, repeated auth) with honest listeners ----
{
  let totalHonestLost = 0;
  let totalFloodersCut = 0;
  let totalFlooders = 0;
  for (let run = 1; run <= 5; run++) {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), `noobify-b3-r${run}-`));
    const srv = await createRelayServer({
      host: "127.0.0.1",
      port: 0,
      dataDir: tmpDir,
      trustCfProxy: true,
      logErrors: false,
      workerEnv: { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "0", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    });
    try {
      const { port } = await srv.start();
      const base = `http://127.0.0.1:${port}`;
      const wsBase = `ws://127.0.0.1:${port}`;
      const cr = await (await fetch(`${base}/api/rooms/create`, {
        method: "POST",
        headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.1" },
        body: JSON.stringify({ title: `B3 Run ${run}`, tag: "chill", cap: 50 }),
      })).json();
      const door = cr.door;

      // 10 honest listeners on distinct IPs.
      const honest = [];
      for (let i = 0; i < 10; i++) {
        honest.push(await openAuthedWs(base, wsBase, door, `198.51.101.${i + 1}`, `Honest${i}`));
      }

      // 6 attacker sockets from one IP sending malformed JSON, non-objects, and repeated auth frames.
      const flooders = [];
      for (let i = 0; i < 6; i++) {
        flooders.push(await openAuthedWs(base, wsBase, door, "203.0.113.55", `Bad${i}`));
      }
      totalFlooders += flooders.length;

      // Honest listeners send periodic benign pings/reactions while attackers blast malformed frames.
      const payloads = ["{", "123", JSON.stringify({ auth: { ticket: "x".repeat(32) } })];
      for (let wave = 0; wave < 45; wave++) {
        for (let i = 0; i < flooders.length; i++) {
          if (flooders[i].readyState === 1) flooders[i].send(payloads[i % payloads.length]);
        }
        if (wave % 15 === 0) {
          for (const h of honest) if (h.readyState === 1) h.send(JSON.stringify({ react: { e: { fire: 1 } } }));
        }
        if (wave % 10 === 0) await sleep(5);
      }

      const dl = Date.now() + 2000;
      while (flooders.some((f) => !f.closedInfo) && Date.now() < dl) await sleep(20);

      const cut = flooders.filter((f) => f.closedInfo && f.closedInfo.code === 1008).length;
      const lost = honest.filter((h) => h.readyState !== 1 || h.closedInfo !== null).length;
      totalFloodersCut += cut;
      totalHonestLost += lost;

      for (const s of [...honest, ...flooders]) {
        try { s.close(); } catch {}
      }
    } finally {
      await srv.shutdown({ sendReconnect: false });
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }
  check(
    totalFloodersCut === totalFlooders && totalHonestLost === 0,
    `B3 (5 runs): malformed-frame flooders disconnected (${totalFloodersCut}/${totalFlooders}), honest listeners lost=${totalHonestLost}/50`,
  );
}

// ---- B4: 5 runs of 24-socket distributed flood from 1 IP alongside 20 honest listeners (0 honest lost!) ----
{
  let totalHonestLost = 0;
  let totalFloodersCut = 0;
  for (let run = 1; run <= 5; run++) {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), `noobify-b4-r${run}-`));
    const srv = await createRelayServer({
      host: "127.0.0.1",
      port: 0,
      dataDir: tmpDir,
      trustCfProxy: true,
      maxObjectQueue: 64,
      maxSocketQueue: 40,
      maxIpQueue: 48,
      logErrors: false,
      workerEnv: { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "0", DIRECTORY_SECRET: DIR_SECRET, OWNER_SECRET },
    });
    try {
      const { port } = await srv.start();
      const base = `http://127.0.0.1:${port}`;
      const wsBase = `ws://127.0.0.1:${port}`;
      const cr = await (await fetch(`${base}/api/rooms/create`, {
        method: "POST",
        headers: { "content-type": "application/json", origin: ORIGIN, "cf-connecting-ip": "198.51.100.1" },
        body: JSON.stringify({ title: `B4 Run ${run}`, tag: "chill", cap: 50 }),
      })).json();
      const door = cr.door;

      // 20 honest listeners on distinct IPs.
      const honest = [];
      for (let i = 0; i < 20; i++) {
        honest.push(await openAuthedWs(base, wsBase, door, `198.51.102.${i + 1}`, `Honest${i}`));
      }

      // 24 attacker sockets from ONE IPv4 address (203.0.113.66) blasting 30 frames each (720 total >> 64 queue).
      const flooders = [];
      for (let i = 0; i < 24; i++) {
        flooders.push(await openAuthedWs(base, wsBase, door, "203.0.113.66", `Flood${i}`));
      }

      // Blast synchronously from all 24 attacker sockets AND interleave honest frames!
      for (let burst = 0; burst < 30; burst++) {
        for (const f of flooders) {
          if (f.readyState === 1) f.send(JSON.stringify({ roster_sync: { last_seq: 0 } }));
        }
        if (burst % 10 === 0) {
          for (const h of honest) {
            if (h.readyState === 1) h.send(JSON.stringify({ react: { e: { heart: 1 } } }));
          }
        }
      }

      const dl = Date.now() + 2000;
      while (flooders.some((f) => !f.closedInfo) && Date.now() < dl) await sleep(20);

      const cut = flooders.filter((f) => f.closedInfo !== null).length;
      const lost = honest.filter((h) => h.readyState !== 1 || h.closedInfo !== null).length;
      totalFloodersCut += cut;
      totalHonestLost += lost;

      for (const s of [...honest, ...flooders]) {
        try { s.close(); } catch {}
      }
    } finally {
      await srv.shutdown({ sendReconnect: false });
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }
  check(
    totalFloodersCut >= 100 && totalHonestLost === 0,
    `B4 (5 runs): 24-socket flooder evicted (${totalFloodersCut}/120 sockets cut), honest listeners lost=${totalHonestLost}/100`,
  );
}

console.log(`\nround1-blockers: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
