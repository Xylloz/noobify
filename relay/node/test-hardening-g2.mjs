// Group 2 pre-launch hardening tests: T1 (per-IP & /48 concurrent socket caps),
// T2 (frame-flood disconnect + bounded per-object queue + honest client proof),
// T3 (privacy.html), T4 (site _headers connect-src), T5 (deploy configs).
//   node relay/node/test-hardening-g2.mjs

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { WebSocket } from "ws";
import {
  createRelayServer,
  DEFAULT_MAX_SOCKETS_PER_IP,
  DEFAULT_MAX_SOCKETS_PER_48,
} from "./server.mjs";

const DIR_SECRET = "g2-test-directory-secret-0123456789abcdef";
const OWNER_SECRET = "g2-test-owner-secret-0123456789abcdef0123";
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

const readNorm = (rel) => fs.readFileSync(new URL(rel, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function createRoom(base, ip, title = "Test Room") {
  const res = await fetch(`${base}/api/rooms/create`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      origin: ORIGIN,
      "cf-connecting-ip": ip,
    },
    body: JSON.stringify({ title, tag: "chill", listed: true, cap: 50 }),
  });
  return { status: res.status, data: await res.json() };
}

async function joinRoom(base, door, ip) {
  const res = await fetch(`${base}/api/rooms/${door}/join`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      origin: ORIGIN,
      "cf-connecting-ip": ip,
    },
    body: JSON.stringify({}),
  });
  return { status: res.status, data: await res.json() };
}

function openWs(wsUrl, ip) {
  return new Promise((resolve) => {
    const ws = new WebSocket(wsUrl, {
      headers: { origin: ORIGIN, "cf-connecting-ip": ip },
    });
    ws.msgs = [];
    ws.closedInfo = null;
    ws.on("message", (d) => {
      try {
        ws.msgs.push(JSON.parse(d.toString("utf8")));
      } catch {}
    });
    ws.on("close", (code, reason) => {
      ws.closedInfo = { code, reason: reason ? reason.toString("utf8") : "" };
    });
    ws.once("open", () => resolve({ ok: true, ws }));
    ws.once("unexpected-response", (_req, res) => {
      let body = "";
      res.on("data", (c) => (body += c.toString("utf8")));
      res.on("end", () => resolve({ ok: false, status: res.statusCode, headers: res.headers, body }));
    });
    ws.once("error", (err) => resolve({ ok: false, error: err.message }));
  });
}

async function authWs(ws, ticket, name) {
  ws.send(JSON.stringify({ auth: { ticket, name } }));
  const deadline = Date.now() + 3000;
  while (Date.now() < deadline) {
    const found = ws.msgs.find((m) => m.authed || m.error);
    if (found) return found;
    await sleep(15);
  }
  return null;
}

async function getMetrics(base) {
  const res = await fetch(`${base}/metrics`, {
    headers: { authorization: `Bearer ${OWNER_SECRET}` },
  });
  return await res.json();
}

// ---- T1: per-IP (/64 or IPv4) and per-/48 concurrent socket caps ----
check(DEFAULT_MAX_SOCKETS_PER_IP === 48, "T1: DEFAULT_MAX_SOCKETS_PER_IP is 48");
check(DEFAULT_MAX_SOCKETS_PER_48 === 128, "T1: DEFAULT_MAX_SOCKETS_PER_48 is 128");

{
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-g2-t1-"));
  const srv = await createRelayServer({
    host: "127.0.0.1",
    port: 0,
    dataDir: tmpDir,
    trustCfProxy: true,
    maxSocketsPerIp: 4,
    maxSocketsPer48: 6,
    logErrors: false,
    workerEnv: {
      PUBLIC_ROOMS_ENABLED: "1",
      PUBLIC_CHAT_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET: OWNER_SECRET,
    },
  });
  try {
    const { port } = await srv.start();
    const base = `http://127.0.0.1:${port}`;
    const wsBase = `ws://127.0.0.1:${port}`;

    const r1 = await createRoom(base, "198.51.100.1", "Room One");
    const r2 = await createRoom(base, "198.51.100.2", "Room Two");
    check(r1.status === 201 && r2.status === 201, "T1: created two rooms");

    const ipA = "203.0.113.10";
    const ipB = "203.0.113.11";
    const openA = [];

    // Failed upgrade (non-existent room -> 404) must NOT leak a slot.
    for (let i = 0; i < 6; i++) {
      const bad = await openWs(`${wsBase}/api/rooms/nonexistentroom1234/ws`, ipA);
      if (bad.ok) bad.ws.close();
    }
    const mAfterBad = await getMetrics(base);
    check(mAfterBad.socketsByIpSize === 0, "T1: failed upgrades release address slots (socketsByIpSize === 0)");

    // Open 4 sockets from ipA across 2 rooms (2 in r1, 2 in r2).
    for (let i = 0; i < 4; i++) {
      const door = i < 2 ? r1.data.door : r2.data.door;
      const j = await joinRoom(base, door, ipA);
      const c = await openWs(`${wsBase}/api/rooms/${door}/ws`, ipA);
      if (c.ok) {
        await authWs(c.ws, j.data.ticket, `A${i}`);
        openA.push(c.ws);
      }
    }
    check(openA.length === 4, "T1: ipA opened 4 sockets across 2 rooms");

    // 5th socket from ipA is refused with 429 too_many_sockets_per_ip.
    const refA = await openWs(`${wsBase}/api/rooms/${r1.data.door}/ws`, ipA);
    check(
      !refA.ok && refA.status === 429 && refA.body.includes("too_many_sockets_per_ip") && refA.headers["retry-after"] === "15",
      "T1: 5th socket from ipA refused with 429 too_many_sockets_per_ip",
    );

    // Different address ipB is unaffected.
    const jB = await joinRoom(base, r1.data.door, ipB);
    const cB = await openWs(`${wsBase}/api/rooms/${r1.data.door}/ws`, ipB);
    const authB = cB.ok ? await authWs(cB.ws, jB.data.ticket, "HonestB") : null;
    check(cB.ok && authB?.authed, "T1: different IPv4 address is unaffected");

    // Closing one socket from ipA releases its slot so ipA can connect again.
    openA[0].close();
    await sleep(60);
    const jA5 = await joinRoom(base, r2.data.door, ipA);
    const cA5 = await openWs(`${wsBase}/api/rooms/${r2.data.door}/ws`, ipA);
    check(cA5.ok && (await authWs(cA5.ws, jA5.data.ticket, "A5"))?.authed, "T1: closing socket releases slot for same IP");

    for (const s of [...openA.slice(1), cA5.ws, cB.ws]) {
      try { s.close(); } catch {}
    }
    await sleep(80);
    const mEmpty = await getMetrics(base);
    check(mEmpty.socketsByIpSize === 0 && mEmpty.socketsBy48Size === 0, "T1: address tables return to 0 after all sockets close");

    // IPv6 /48 cap (maxSocketsPerIp=4, maxSocketsPer48=6): 3 from ::1::1 + 3 from ::2::1 = 6 -> ::3::1 refused.
    const v6Sockets = [];
    for (const v6 of ["2001:db8:aaaa:1::1", "2001:db8:aaaa:2::1"]) {
      for (let i = 0; i < 3; i++) {
        const j = await joinRoom(base, r1.data.door, v6);
        const c = await openWs(`${wsBase}/api/rooms/${r1.data.door}/ws`, v6);
        if (c.ok) {
          await authWs(c.ws, j.data.ticket, `V6_${i}`);
          v6Sockets.push(c.ws);
        }
      }
    }
    check(v6Sockets.length === 6, "T1: opened 6 sockets across two /64s in same /48");

    const ref48 = await openWs(`${wsBase}/api/rooms/${r1.data.door}/ws`, "2001:db8:aaaa:3::1");
    check(
      !ref48.ok && ref48.status === 429 && ref48.body.includes("too_many_sockets_per_subnet"),
      "T1: 7th socket in same /48 refused with 429 too_many_sockets_per_subnet",
    );

    // Different /48 is unaffected.
    const jOther48 = await joinRoom(base, r1.data.door, "2001:db8:bbbb:1::1");
    const cOther48 = await openWs(`${wsBase}/api/rooms/${r1.data.door}/ws`, "2001:db8:bbbb:1::1");
    check(cOther48.ok && (await authWs(cOther48.ws, jOther48.data.ticket, "Other48"))?.authed, "T1: different /48 is unaffected");

    for (const s of [...v6Sockets, cOther48.ws]) {
      try { s.close(); } catch {}
    }
    await sleep(80);
    const mFinal = await getMetrics(base);
    check(mFinal.socketsByIpSize === 0 && mFinal.socketsBy48Size === 0, "T1: IPv6 /64 and /48 tables return to 0");
  } finally {
    await srv.shutdown({ sendReconnect: false });
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

// ---- T2: frame-flood disconnect + bounded per-object queue + honest client proof ----
{
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-g2-t2-"));
  const srv = await createRelayServer({
    host: "127.0.0.1",
    port: 0,
    dataDir: tmpDir,
    trustCfProxy: true,
    maxSocketQueue: 12,
    maxObjectQueue: 24,
    logErrors: false,
    workerEnv: {
      PUBLIC_ROOMS_ENABLED: "1",
      PUBLIC_CHAT_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET: OWNER_SECRET,
    },
  });
  try {
    const { port } = await srv.start();
    const base = `http://127.0.0.1:${port}`;
    const wsBase = `ws://127.0.0.1:${port}`;

    const r = await createRoom(base, "198.51.100.20", "Flood Room");
    const door = r.data.door;
    const hostConn = await openWs(`${wsBase}/api/rooms/${door}/ws`, "198.51.100.20");
    const hostAuth = await authWs(hostConn.ws, r.data.ticket, "Host");
    check(hostAuth?.authed, "T2: host authenticated");

    // Honest listener on a slow link (sends a burst of 15 frames inside the 20-frame bucket).
    const jHonest = await joinRoom(base, door, "198.51.100.21");
    const honestConn = await openWs(`${wsBase}/api/rooms/${door}/ws`, "198.51.100.21");
    const honestAuth = await authWs(honestConn.ws, jHonest.data.ticket, "Honest");
    check(honestAuth?.authed, "T2: honest listener authenticated");
    for (let i = 0; i < 15; i++) {
      honestConn.ws.send(JSON.stringify({ react: "fire" }));
    }
    await sleep(100);
    check(honestConn.ws.readyState === 1 && !honestConn.ws.closedInfo, "T2: honest client sending 15-frame slow-link clump stays connected");

    // Reconnecting honest client catches up (close, rejoin, auth, roster_sync + reactions).
    honestConn.ws.close();
    await sleep(50);
    const jReconn = await joinRoom(base, door, "198.51.100.21");
    const reconn = await openWs(`${wsBase}/api/rooms/${door}/ws`, "198.51.100.21");
    const reconnAuth = await authWs(reconn.ws, jReconn.data.ticket, "HonestBack");
    reconn.ws.send(JSON.stringify({ roster_sync: { last_seq: 0 } }));
    for (let i = 0; i < 8; i++) reconn.ws.send(JSON.stringify({ react: "heart" }));
    await sleep(100);
    check(reconnAuth?.authed && reconn.ws.readyState === 1 && !reconn.ws.closedInfo, "T2: reconnecting client catching up stays connected");

    // Flooder #1: repeated frame-flood strikes (paced slightly so it hits PublicRoom strike limit).
    const jFlood1 = await joinRoom(base, door, "198.51.100.30");
    const flood1 = await openWs(`${wsBase}/api/rooms/${door}/ws`, "198.51.100.30");
    await authWs(flood1.ws, jFlood1.data.ticket, "Flood1");
    for (let i = 0; i < 40; i++) {
      if (flood1.ws.readyState !== 1) break;
      flood1.ws.send(JSON.stringify({ roster_sync: { last_seq: 0 } }));
      if (i % 5 === 0) await sleep(5);
    }
    const deadline1 = Date.now() + 2000;
    while (!flood1.ws.closedInfo && Date.now() < deadline1) await sleep(20);
    check(
      flood1.ws.closedInfo && flood1.ws.closedInfo.code === 1008,
      `T2: frame-flooder disconnected with 1008 (got ${JSON.stringify(flood1.ws.closedInfo)})`,
    );

    // Flooder #2: 200-frame synchronous burst overflows per-socket/object queue and is cut immediately.
    const jFlood2 = await joinRoom(base, door, "198.51.100.31");
    const flood2 = await openWs(`${wsBase}/api/rooms/${door}/ws`, "198.51.100.31");
    await authWs(flood2.ws, jFlood2.data.ticket, "Flood2");
    for (let i = 0; i < 200; i++) {
      if (flood2.ws.readyState !== 1) break;
      flood2.ws.send(JSON.stringify({ roster_sync: { last_seq: 0 } }));
    }
    const deadline2 = Date.now() + 2000;
    while (!flood2.ws.closedInfo && Date.now() < deadline2) await sleep(20);
    check(
      flood2.ws.closedInfo !== null,
      `T2: 200-frame burst flooder lost connection (got ${JSON.stringify(flood2.ws.closedInfo)})`,
    );

    // Room keeps working for host and honest listener!
    reconn.ws.msgs.length = 0;
    hostConn.ws.send(JSON.stringify({
      now: {
        track: { uri: "youtube:dQw4w9WgXcQ", name: "Still Alive", artists: "Host", duration_ms: 180_000 },
        start: Date.now(),
        playing: true,
      },
    }));
    const dlNow = Date.now() + 2000;
    while (!reconn.ws.msgs.some((m) => m.now?.track?.name === "Still Alive") && Date.now() < dlNow) {
      await sleep(20);
    }
    check(
      reconn.ws.readyState === 1 && reconn.ws.msgs.some((m) => m.now?.track?.name === "Still Alive"),
      "T2: room keeps working for honest listener after flooders are cut",
    );

    hostConn.ws.close();
    reconn.ws.close();
  } finally {
    await srv.shutdown({ sendReconnect: false });
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

// ---- T3, T4, T5: privacy.html, site _headers, deploy configs (CRLF-normalized) ----
{
  const privacy = readNorm("../../site/public/privacy.html");
  check(
    privacy.includes("live.noobify.xyz") &&
      privacy.includes("Public rooms") &&
      privacy.includes("matchmaker") &&
      privacy.includes("house radio") &&
      privacy.includes("SQLite") &&
      privacy.includes("off by default") &&
      privacy.includes("30-second grace period") &&
      privacy.includes("normalized network addresses") &&
      privacy.includes("keyed hashes") &&
      privacy.includes("owner-delist tombstones") &&
      privacy.includes("requester display names") &&
      privacy.includes("pseudonym public key"),
    "T3/B2: privacy.html accurately covers public rooms, matchmaker, radio, Linux SQLite server, and in-memory vs disk IP handling",
  );

  const headers = readNorm("../../site/public/_headers");
  check(
    headers.includes("connect-src 'self' https://live.noobify.xyz wss://live.noobify.xyz"),
    "T4: site/public/_headers includes connect-src for live.noobify.xyz",
  );

  const svc = readNorm("./deploy/noobify-live.service");
  check(
    svc.includes("Environment=PUBLIC_ROOMS_ENABLED=0") &&
      !svc.includes("Environment=PUBLIC_ROOMS_ENABLED=1") &&
      svc.includes("Environment=PUBLIC_CHAT_ENABLED=0"),
    "T5: noobify-live.service defaults PUBLIC_ROOMS_ENABLED=0 and PUBLIC_CHAT_ENABLED=0",
  );

  const dropin = readNorm("./deploy/cloudflared-limits.conf");
  check(dropin.includes("LimitNOFILE=65536"), "T5: cloudflared drop-in sets LimitNOFILE=65536");

  const cf = readNorm("./deploy/cloudflared-config.example.yml");
  check(
    cf.includes("/api/admin") && cf.includes("http_status:404") && !cf.includes("(T6)") && !cf.includes("(A6)"),
    "T5: cloudflared config blocks /api/admin/* and drops audit tags",
  );

  const caddy = readNorm("./deploy/Caddyfile.example");
  check(
    caddy.includes("header_up CF-Connecting-IP {remote_host}") &&
      caddy.includes("TRUST_CF_PROXY=1") &&
      caddy.includes("loopback only") &&
      caddy.includes("/api/admin"),
    "T5: Caddyfile.example stamps CF-Connecting-IP, requires TRUST_CF_PROXY=1 + loopback only, blocks /api/admin",
  );

  const sysctl = readNorm("./deploy/99-noobify-ws.conf");
  check(sysctl.includes("net.ipv4.tcp_tw_reuse = 2"), "T5: 99-noobify-ws.conf sets tcp_tw_reuse = 2");
}

console.log(`\nhardening-g2: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
