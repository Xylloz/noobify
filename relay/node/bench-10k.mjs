// 10,000+ connection benchmark for Noobify's Node.js relay runtime.
// Runs our REAL relay/src/ + relay/node/runtime.mjs code under both `ws` and `uWebSockets.js`,
// with the server pinned to 2 cores (taskset -c 0,1) under `nice -n 10` and load generated
// in separate client processes so client CPU/RSS is never counted against the server.
//
// Usage:
//   node relay/node/bench-10k.mjs --runs 3 --uws-path /path/to/uws-bench/node_modules/uWebSockets.js

import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";
import { WebSocket } from "ws";
import { createRelayServer } from "./server.mjs";
import { createNodeRuntime, DEFAULT_MAX_BUFFERED_BYTES } from "./runtime.mjs";
import { signInternalAuth } from "../src/auth_utils.js";

const __filename = fileURLToPath(import.meta.url);

function parseArgs(argv) {
  const out = {
    mode: "orchestrator",
    transport: "ws",
    port: 0,
    host: "127.0.0.1",
    runs: 3,
    mix: "10k", // "10k" (10,000 conns) or "15k" (200x50 + 2000x2 + 4x250 = 15,000 conns)
    workers: 4,
    maxSockets: 20000,
    jsonAttachments: false,
    uwsPath: "",
    dataDir: "",
    dirSecret: "",
    ownerSecret: "",
    startRoom: 0,
    endRoom: 0,
    seatsPerRoom: 50,
    duetStart: 0,
    duetEnd: 0,
    radioStart: 0,
    radioEnd: 0,
    radioSeats: 250,
    broadcastRounds: 3,
    workerId: 0,
    testDefaultCap: false,
    compareAttachments: true,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => argv[++i];
    if (a === "--mode") out.mode = next();
    else if (a === "--transport") out.transport = next();
    else if (a === "--port") out.port = Number(next());
    else if (a === "--runs") out.runs = Number(next());
    else if (a === "--mix") out.mix = next();
    else if (a === "--workers") out.workers = Number(next());
    else if (a === "--max-sockets") out.maxSockets = Number(next());
    else if (a === "--json-attachments") out.jsonAttachments = true;
    else if (a === "--uws-path") out.uwsPath = next();
    else if (a === "--data-dir") out.dataDir = next();
    else if (a === "--dir-secret") out.dirSecret = next();
    else if (a === "--owner-secret") out.ownerSecret = next();
    else if (a === "--start-room") out.startRoom = Number(next());
    else if (a === "--end-room") out.endRoom = Number(next());
    else if (a === "--seats-per-room") out.seatsPerRoom = Number(next());
    else if (a === "--duet-start") out.duetStart = Number(next());
    else if (a === "--duet-end") out.duetEnd = Number(next());
    else if (a === "--radio-start") out.radioStart = Number(next());
    else if (a === "--radio-end") out.radioEnd = Number(next());
    else if (a === "--radio-seats") out.radioSeats = Number(next());
    else if (a === "--broadcast-rounds") out.broadcastRounds = Number(next());
    else if (a === "--worker-id") out.workerId = Number(next());
    else if (a === "--test-default-cap") out.testDefaultCap = true;
    else if (a === "--no-compare-attachments") out.compareAttachments = false;
  }
  return out;
}

function readProcStats(pid) {
  let rssKb = 0;
  let openFds = 0;
  let cpuTicks = 0;
  try {
    const status = fs.readFileSync(`/proc/${pid}/status`, "utf8");
    const m = /^VmRSS:\s+(\d+)\s+kB/m.exec(status);
    if (m) rssKb = Number(m[1]);
  } catch {}
  try {
    openFds = fs.readdirSync(`/proc/${pid}/fd`).length;
  } catch {}
  try {
    const stat = fs.readFileSync(`/proc/${pid}/stat`, "utf8");
    const rparen = stat.lastIndexOf(")");
    const fields = stat.slice(rparen + 2).split(" ");
    // fields[11] = utime, fields[12] = stime (clock ticks, typically 100 Hz)
    cpuTicks = Number(fields[11] || 0) + Number(fields[12] || 0);
  } catch {}
  return { rssKb, rssMb: rssKb / 1024, openFds, cpuSec: cpuTicks / 100 };
}

function percentile(sorted, p) {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length));
  return sorted[idx];
}

function wait(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function provisionRadioStations(runtime, dirSecret, count = 4) {
  for (let i = 0; i < count; i++) {
    const door = `pub_radiobench000${i}`;
    const raw = JSON.stringify({ door, tier: "radio", cap: 500, title: `Radio ${i}`, tag: "chill", listed: false });
    const sig = await signInternalAuth(dirSecret, "config", door, raw);
    const stub = runtime.env.PUBLIC_ROOMS.get(runtime.env.PUBLIC_ROOMS.idFromName(door));
    const res = await stub.fetch(new Request("https://public-room/internal/config", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Door": door, "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
    if (!res.ok) throw new Error(`radio provision failed for ${door}: ${res.status}`);
  }
}

// ---------------------------------------------------------------------------
// MODE 1: Benchmark Server (either `ws` via server.mjs OR `uWebSockets.js`
// running the exact same relay/src/ + relay/node/runtime.mjs code!)
// ---------------------------------------------------------------------------
async function runServerMode(args) {
  const workerEnv = {
    PUBLIC_ROOMS_ENABLED: "1",
    PUBLIC_CHAT_ENABLED: "1",
    DIRECTORY_SECRET: args.dirSecret,
    OWNER_SECRET: args.ownerSecret,
  };

  if (args.transport === "ws") {
    const srv = await createRelayServer({
      host: "127.0.0.1",
      port: args.port,
      dataDir: args.dataDir,
      trustCfProxy: true,
      allowLoopbackDirect: false,
      maxConcurrentSockets: args.maxSockets,
      maxRssMb: 3500,
      wsPingIntervalMs: 0, // disable background ping churn during tight bench window
      drainMs: 8000,
      hardShutdownMs: 12000,
      useJsonAttachments: args.jsonAttachments,
      // Raise per-IP rate limits only for rooms/create so 1,000+ rooms can be provisioned quickly;
      // socket & runtime logic remain 100% unmodified.
      rateLimitOverrides: {
        ROOMS_CREATE: { limit: 100_000, period: 60 },
        ROOMS_JOIN: { limit: 100_000, period: 60 },
      },
      workerEnv,
    });
    const bound = await srv.start();
    await provisionRadioStations(srv.runtime, args.dirSecret, 4);
    process.stdout.write(JSON.stringify({ ready: true, port: bound.port, pid: process.pid, transport: "ws" }) + "\n");

    let exiting = false;
    const onTerm = async () => {
      if (exiting) return;
      exiting = true;
      await srv.shutdown({ sendReconnect: true });
      process.exit(0);
    };
    process.on("SIGTERM", onTerm);
    process.on("SIGINT", onTerm);
    return;
  }

  // uWebSockets.js transport running the EXACT SAME createNodeRuntime + relay/src/ code!
  const require = createRequire(import.meta.url);
  const uWS = require(args.uwsPath);
  const runtime = await createNodeRuntime({
    dataDir: args.dataDir,
    envVars: workerEnv,
    useJsonAttachments: args.jsonAttachments,
    rateLimitOverrides: {
      ROOMS_CREATE: { limit: 100_000, period: 60 },
      ROOMS_JOIN: { limit: 100_000, period: 60 },
    },
  });
  await runtime.startAlarms();
  await provisionRadioStations(runtime, args.dirSecret, 4);

  const activeSockets = new Set();
  let draining = false;
  let listenSocket = null;

  const app = uWS.App();

  app.ws("/*", {
    maxPayloadLength: 16 * 1024,
    maxBackpressure: DEFAULT_MAX_BUFFERED_BYTES,
    idleTimeout: 120,
    compression: uWS.DISABLED,

    async upgrade(res, req, context) {
      let aborted = false;
      res.onAborted(() => {
        aborted = true;
      });
      const url = req.getUrl();
      const query = req.getQuery();
      const fullUrl = `http://127.0.0.1${url}${query ? "?" + query : ""}`;
      const secWsKey = req.getHeader("sec-websocket-key");
      const secWsProto = req.getHeader("sec-websocket-protocol");
      const secWsExt = req.getHeader("sec-websocket-extensions");
      const cfIp = req.getHeader("cf-connecting-ip") || "127.0.0.1";
      const origin = req.getHeader("origin");

      if (draining || activeSockets.size >= args.maxSockets) {
        if (!aborted) {
          res.cork(() => {
            res.writeStatus("503 Service Unavailable");
            res.writeHeader("Retry-After", "15");
            res.writeHeader("Content-Type", "application/json");
            res.end(JSON.stringify({ error: draining ? "draining" : "max_sockets" }));
          });
        }
        return;
      }

      const headers = new Headers({
        Upgrade: "websocket",
        "CF-Connecting-IP": cfIp,
      });
      if (origin) headers.set("Origin", origin);

      const workerRes = await runtime.fetch(new Request(fullUrl, { method: "GET", headers }));
      if (aborted) return;

      if (workerRes.status !== 101 || !workerRes.webSocket || !workerRes.webSocket._peer) {
        const text = await workerRes.text().catch(() => "");
        if (!aborted) {
          res.cork(() => {
            res.writeStatus(`${workerRes.status} Error`);
            res.end(text);
          });
        }
        return;
      }

      const relayWs = workerRes.webSocket._peer;
      const doHost = relayWs._doHost;

      res.cork(() => {
        res.upgrade(
          { relayWs, doHost, closed: false },
          secWsKey,
          secWsProto,
          secWsExt,
          context,
        );
      });
    },

    open(ws) {
      activeSockets.add(ws);
      const data = ws.getUserData();
      data.relayWs._attachTransport(
        {
          send(payload) {
            if (!data.closed) ws.send(payload, false);
          },
          close(code, reason) {
            if (!data.closed) {
              data.closed = true;
              ws.end(code, reason);
            }
          },
          terminate() {
            if (!data.closed) {
              data.closed = true;
              ws.close();
            }
          },
          getBufferedAmount() {
            return data.closed ? 0 : ws.getBufferedAmount();
          },
        },
        { maxBufferedBytes: DEFAULT_MAX_BUFFERED_BYTES },
      );
    },

    message(ws, msgBuf, isBinary) {
      const data = ws.getUserData();
      if (!data.doHost || data.closed) return;
      const msg = isBinary ? msgBuf.slice(0) : Buffer.from(msgBuf).toString("utf8");
      data.doHost.dispatchWebSocketMessage(data.relayWs, msg).catch(() => {});
    },

    close(ws, code, msgBuf) {
      const data = ws.getUserData();
      data.closed = true;
      activeSockets.delete(ws);
      if (data.doHost) {
        const reason = msgBuf ? Buffer.from(msgBuf).toString("utf8") : "";
        data.doHost.dispatchWebSocketClose(data.relayWs, code || 1006, reason, code === 1000).catch(() => {});
      }
    },
  });

  app.any("/*", (res, req) => {
    let aborted = false;
    res.onAborted(() => {
      aborted = true;
    });
    const method = req.getMethod().toUpperCase();
    const url = req.getUrl();
    const query = req.getQuery();
    const fullUrl = `http://127.0.0.1${url}${query ? "?" + query : ""}`;
    const headers = new Headers();
    req.forEach((k, v) => headers.set(k, v));
    if (!headers.has("cf-connecting-ip")) headers.set("CF-Connecting-IP", "127.0.0.1");

    const handleBody = async (bodyBuf) => {
      try {
        const init = { method, headers };
        if (method !== "GET" && method !== "HEAD" && bodyBuf && bodyBuf.length > 0) {
          init.body = bodyBuf;
        }
        const workerRes = await runtime.fetch(new Request(fullUrl, init));
        const outBuf = Buffer.from(await workerRes.arrayBuffer());
        if (aborted) return;
        res.cork(() => {
          res.writeStatus(`${workerRes.status} OK`);
          workerRes.headers.forEach((v, k) => {
            if (k.toLowerCase() !== "content-length") res.writeHeader(k, v);
          });
          res.end(outBuf);
        });
      } catch {
        if (!aborted) {
          res.cork(() => {
            res.writeStatus("500 Internal Server Error");
            res.end(JSON.stringify({ error: "internal_error" }));
          });
        }
      }
    };

    if (method === "GET" || method === "HEAD") {
      handleBody(null);
      return;
    }
    const chunks = [];
    res.onData((chunk, isLast) => {
      chunks.push(Buffer.from(chunk.slice(0)));
      if (isLast) handleBody(Buffer.concat(chunks));
    });
  });

  app.listen("127.0.0.1", args.port, (sock) => {
    if (!sock) {
      process.stderr.write("uWS failed to listen\n");
      process.exit(1);
    }
    listenSocket = sock;
    const boundPort = uWS.us_socket_local_port(sock);
    process.stdout.write(JSON.stringify({ ready: true, port: boundPort, pid: process.pid, transport: "uws" }) + "\n");
  });

  let exiting = false;
  const onTerm = async () => {
    if (exiting) return;
    exiting = true;
    draining = true;
    if (listenSocket) {
      uWS.us_listen_socket_close(listenSocket);
      listenSocket = null;
    }
    const msg = JSON.stringify({ t: "reconnect", jitterMs: 8000 });
    for (const ws of activeSockets) {
      try {
        ws.send(msg, false);
      } catch {}
    }
    await wait(250);
    for (const ws of [...activeSockets]) {
      try {
        ws.end(1001, "server_restarting");
      } catch {}
    }
    const deadline = Date.now() + 8000;
    while (activeSockets.size > 0 && Date.now() < deadline) {
      await wait(25);
    }
    await runtime.drainWaitUntil(1000);
    runtime.checkpointAndClose();
    process.exit(0);
  };
  process.on("SIGTERM", onTerm);
  process.on("SIGINT", onTerm);
}

// ---------------------------------------------------------------------------
// MODE 2: Load Generator Worker (runs in separate processes)
// ---------------------------------------------------------------------------
async function runWorkerMode(args) {
  const base = `http://127.0.0.1:${args.port}`;
  const wsBase = `ws://127.0.0.1:${args.port}`;
  const allSockets = [];
  const hostSockets = [];
  const latencies = [];
  let reconnectCount = 0;
  let closedCount = 0;
  let ipSeq = args.workerId * 10000 + 1;

  const nextIp = () => {
    const n = ipSeq++;
    const a = 10 + ((n >> 16) & 127);
    const b = (n >> 8) & 255;
    const c = (n & 255) || 1;
    return `198.${a}.${b}.${c}`;
  };

  function connectClient(door, ticket, ip, isHost) {
    return new Promise((resolve, reject) => {
      const ws = new WebSocket(`${wsBase}/api/rooms/${door}/ws`, {
        headers: { "CF-Connecting-IP": ip },
      });
      let authed = false;
      ws.on("open", () => {
        ws.send(JSON.stringify({ auth: { ticket } }));
      });
      ws.on("message", (buf) => {
        const str = buf.toString("utf8");
        if (!authed && str.includes('"authed":true')) {
          authed = true;
          allSockets.push(ws);
          if (isHost) hostSockets.push(ws);
          resolve(ws);
          return;
        }
        if (str.includes('"t":"reconnect"')) {
          reconnectCount++;
          return;
        }
        // Check stamped broadcast latency (plain ASCII marker avoids JSON quote escaping)
        const idx = str.indexOf("BENCHTS:");
        if (idx !== -1) {
          const rest = str.slice(idx + 8);
          const end = rest.indexOf(":END");
          const ts = Number(end === -1 ? rest : rest.slice(0, end));
          if (ts > 0) {
            const delta = Date.now() - ts;
            if (delta >= 0 && delta < 30_000) latencies.push(delta);
          }
        }
      });
      ws.on("close", (code) => {
        closedCount++;
        if (!authed) reject(new Error(`WS closed before auth (code=${code}) on ${door}`));
      });
      ws.on("error", (err) => {
        if (!authed) reject(err);
      });
    });
  }

  async function spinRoomGroup(count, seats, prefix) {
    // Provision rooms in small parallel batches to stay fast without overwhelming handshake queue.
    const batchSize = 8;
    for (let i = 0; i < count; i += batchSize) {
      const batch = [];
      for (let j = i; j < Math.min(count, i + batchSize); j++) {
        batch.push(
          (async () => {
            const hostIp = nextIp();
            const cr = await fetch(`${base}/api/rooms/create`, {
              method: "POST",
              headers: { "content-type": "application/json", "CF-Connecting-IP": hostIp },
              body: JSON.stringify({ title: `${prefix}-${args.workerId}-${j}`, tag: "chill", name: "Host", cap: Math.max(50, seats), listed: false }),
            });
            if (!cr.ok) throw new Error(`create failed: ${cr.status}`);
            const { door, ticket } = await cr.json();
            await connectClient(door, ticket, hostIp, true);

            // Connect listeners in sub-batches of 25
            for (let s = 1; s < seats; s += 25) {
              const lBatch = [];
              for (let k = s; k < Math.min(seats, s + 25); k++) {
                lBatch.push(
                  (async () => {
                    const ip = nextIp();
                    const jr = await fetch(`${base}/api/rooms/${door}/join`, {
                      method: "POST",
                      headers: { "content-type": "application/json", "CF-Connecting-IP": ip },
                      body: JSON.stringify({ name: `L${k}` }),
                    });
                    if (!jr.ok) throw new Error(`join failed: ${jr.status}`);
                    const jd = await jr.json();
                    await connectClient(door, jd.ticket, ip, false);
                  })(),
                );
              }
              await Promise.all(lBatch);
            }
          })(),
        );
      }
      await Promise.all(batch);
    }
  }

  async function joinRadioGroup(startIdx, endIdx, seats) {
    for (let j = startIdx; j < endIdx; j++) {
      const door = `pub_radiobench000${j}`;
      for (let s = 0; s < seats; s += 25) {
        const batch = [];
        for (let k = s; k < Math.min(seats, s + 25); k++) {
          batch.push(
            (async () => {
              const ip = nextIp();
              const jr = await fetch(`${base}/api/rooms/${door}/join`, {
                method: "POST",
                headers: { "content-type": "application/json", "CF-Connecting-IP": ip },
                body: JSON.stringify({ name: `RadL${k}` }),
              });
              if (!jr.ok) throw new Error(`radio join failed: ${jr.status}`);
              const jd = await jr.json();
              await connectClient(door, jd.ticket, ip, false);
            })(),
          );
        }
        await Promise.all(batch);
      }
    }
  }

  const roomCount = Math.max(0, args.endRoom - args.startRoom);
  const duetCount = Math.max(0, args.duetEnd - args.duetStart);

  if (roomCount > 0) await spinRoomGroup(roomCount, args.seatsPerRoom, "rm");
  if (duetCount > 0) await spinRoomGroup(duetCount, 2, "duet");
  if (args.radioEnd > args.radioStart) await joinRadioGroup(args.radioStart, args.radioEnd, args.radioSeats);

  process.send({ type: "connected", workerId: args.workerId, sockets: allSockets.length, hosts: hostSockets.length });

  process.on("message", async (msg) => {
    if (msg.type === "broadcast") {
      latencies.length = 0;
      for (let r = 0; r < args.broadcastRounds; r++) {
        const ts = Date.now();
        const payload = JSON.stringify({
          now: {
            track: { uri: `youtube:dQw4w9WgXcQ`, name: `Song ${r} BENCHTS:${ts}:END`, artist: "Bench", dur: 180 },
            playing: true,
            start: 0,
          },
        });
        for (let i = 0; i < hostSockets.length; i++) {
          if (hostSockets[i].readyState === 1) {
            hostSockets[i].send(payload);
          }
        }
        await wait(250);
      }
      await wait(400);
      process.send({ type: "broadcast_done", workerId: args.workerId, latencies });
    } else if (msg.type === "report_storm") {
      const deadline = Date.now() + 8000;
      while (closedCount < allSockets.length && Date.now() < deadline) {
        await wait(50);
      }
      process.send({
        type: "storm_done",
        workerId: args.workerId,
        total: allSockets.length,
        reconnectCount,
        closedCount,
      });
      process.exit(0);
    }
  });
}

// ---------------------------------------------------------------------------
// MODE 3: Orchestrator
// ---------------------------------------------------------------------------
async function runSingleBench({ transport, mix, workers, uwsPath, jsonAttachments }) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), `noobify-bench-${transport}-`));
  const dirSecret = randomBytes(24).toString("hex");
  const ownerSecret = randomBytes(24).toString("hex");

  // Target mixes:
  // "10k": 140 rooms x 50 (7,000) + 1,000 duets x 2 (2,000) + 4 radio x 250 (1,000) = 10,000 sockets
  // "15k": 200 rooms x 50 (10,000) + 2,000 duets x 2 (4,000) + 4 radio x 250 (1,000) = 15,000 sockets
  const cfg = mix === "15k"
    ? { rooms: 200, seats: 50, duets: 2000, radios: 4, radioSeats: 250 }
    : { rooms: 140, seats: 50, duets: 1000, radios: 4, radioSeats: 250 };

  const loadBefore = os.loadavg()[0];

  // Spawn server pinned to 2 cores (0,1) with nice -n 10
  const srvArgs = [
    "-n", "10",
    "taskset", "-c", "0,1",
    process.execPath,
    __filename,
    "--mode", "server",
    "--transport", transport,
    "--port", "0",
    "--max-sockets", "20000",
    "--data-dir", dir,
    "--dir-secret", dirSecret,
    "--owner-secret", ownerSecret,
  ];
  if (jsonAttachments) srvArgs.push("--json-attachments");
  if (transport === "uws") srvArgs.push("--uws-path", uwsPath);

  const srvProc = spawn("nice", srvArgs, { stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
  let srvStderr = "";
  srvProc.stderr.on("data", (d) => (srvStderr += d.toString()));

  const readyInfo = await new Promise((resolve, reject) => {
    let buf = "";
    srvProc.stdout.on("data", (d) => {
      buf += d.toString();
      const nl = buf.indexOf("\n");
      if (nl !== -1) {
        try {
          resolve(JSON.parse(buf.slice(0, nl)));
        } catch (e) {
          reject(e);
        }
      }
    });
    srvProc.once("exit", (code) => reject(new Error(`Server exited early (${code}): ${srvStderr}`)));
  });

  const serverPid = readyInfo.pid;
  const port = readyInfo.port;

  // Spawn separate load-generator worker processes
  const children = [];
  const connectedPromises = [];
  for (let w = 0; w < workers; w++) {
    const rStart = Math.floor((cfg.rooms * w) / workers);
    const rEnd = Math.floor((cfg.rooms * (w + 1)) / workers);
    const dStart = Math.floor((cfg.duets * w) / workers);
    const dEnd = Math.floor((cfg.duets * (w + 1)) / workers);
    const radStart = Math.floor((cfg.radios * w) / workers);
    const radEnd = Math.floor((cfg.radios * (w + 1)) / workers);

    const child = spawn(
      "nice",
      [
        "-n", "10",
        process.execPath,
        __filename,
        "--mode", "worker",
        "--port", String(port),
        "--worker-id", String(w),
        "--start-room", String(rStart),
        "--end-room", String(rEnd),
        "--seats-per-room", String(cfg.seats),
        "--duet-start", String(dStart),
        "--duet-end", String(dEnd),
        "--radio-start", String(radStart),
        "--radio-end", String(radEnd),
        "--radio-seats", String(cfg.radioSeats),
        "--broadcast-rounds", "3",
      ],
      { stdio: ["ignore", "inherit", "inherit", "ipc"], windowsHide: true },
    );
    children.push(child);
    connectedPromises.push(
      new Promise((resolve, reject) => {
        child.on("message", (m) => {
          if (m.type === "connected") resolve(m);
        });
        child.once("exit", (code) => {
          if (code !== 0) reject(new Error(`Worker ${w} exited with ${code}`));
        });
      }),
    );
  }

  const tConnect0 = performance.now();
  const connRes = await Promise.all(connectedPromises);
  const connectMs = performance.now() - tConnect0;
  const totalSockets = connRes.reduce((s, r) => s + r.sockets, 0);

  // Measure steady-state RSS, open FDs, and CPU before broadcast storm
  const statsPreBcast = readProcStats(serverPid);
  const loadDuring = os.loadavg()[0];

  // Broadcast storm
  const tBcast0 = performance.now();
  const bcastPromises = children.map(
    (c) =>
      new Promise((resolve) => {
        const handler = (m) => {
          if (m.type === "broadcast_done") {
            c.off("message", handler);
            resolve(m.latencies);
          }
        };
        c.on("message", handler);
        c.send({ type: "broadcast" });
      }),
  );
  const latArrays = await Promise.all(bcastPromises);
  const bcastWallSec = (performance.now() - tBcast0) / 1000;
  const statsPostBcast = readProcStats(serverPid);

  const allLats = [];
  for (const arr of latArrays) {
    for (let i = 0; i < arr.length; i++) allLats.push(arr[i]);
  }
  allLats.sort((a, b) => a - b);

  // SIGTERM reconnect storm
  const tStorm0 = performance.now();
  const stormPromises = children.map(
    (c) =>
      new Promise((resolve) => {
        const handler = (m) => {
          if (m.type === "storm_done") {
            c.off("message", handler);
            resolve(m);
          }
        };
        c.on("message", handler);
        c.send({ type: "report_storm" });
      }),
  );
  const srvExitPromise = new Promise((resolve) => srvProc.once("exit", (code) => resolve(code)));
  process.kill(serverPid, "SIGTERM");
  const [stormRes, srvExitCode] = await Promise.all([Promise.all(stormPromises), srvExitPromise]);
  const stormMs = performance.now() - tStorm0;
  const reconnectGot = stormRes.reduce((s, r) => s + r.reconnectCount, 0);
  const closedGot = stormRes.reduce((s, r) => s + r.closedCount, 0);

  const loadAfter = os.loadavg()[0];
  fs.rmSync(dir, { recursive: true, force: true });

  const bcastCpuSec = Math.max(0, statsPostBcast.cpuSec - statsPreBcast.cpuSec);

  return {
    transport,
    mix,
    jsonAttachments,
    sockets: totalSockets,
    connectSec: Math.round((connectMs / 1000) * 100) / 100,
    rssMb: Math.round(statsPostBcast.rssMb * 10) / 10,
    kbPerConn: Math.round((statsPostBcast.rssKb / Math.max(1, totalSockets)) * 10) / 10,
    openFds: statsPostBcast.openFds,
    bcastCpuSec: Math.round(bcastCpuSec * 100) / 100,
    bcastCpuPct: Math.round((bcastCpuSec / Math.max(0.01, bcastWallSec)) * 100),
    p50Ms: percentile(allLats, 50),
    p95Ms: percentile(allLats, 95),
    p99Ms: percentile(allLats, 99),
    samples: allLats.length,
    stormMs: Math.round(stormMs),
    reconnectGot,
    closedGot,
    srvExitCode,
    load: {
      before: Math.round(loadBefore * 100) / 100,
      during: Math.round(loadDuring * 100) / 100,
      after: Math.round(loadAfter * 100) / 100,
    },
  };
}

// Separate test verifying the 8,000 default MAX_CONCURRENT_SOCKETS refuses at 8,001!
async function testDefault8kCap() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-cap8k-"));
  const dirSecret = randomBytes(24).toString("hex");
  const ownerSecret = randomBytes(24).toString("hex");
  const srv = await createRelayServer({
    host: "127.0.0.1",
    port: 0,
    dataDir: dir,
    trustCfProxy: true,
    allowLoopbackDirect: false,
    // Explicitly omit maxConcurrentSockets to verify the 8000 default!
    maxRssMb: 3500,
    wsPingIntervalMs: 0,
    rateLimitOverrides: { ROOMS_CREATE: { limit: 100_000, period: 60 }, ROOMS_JOIN: { limit: 100_000, period: 60 } },
    workerEnv: { PUBLIC_ROOMS_ENABLED: "1", DIRECTORY_SECRET: dirSecret, OWNER_SECRET: ownerSecret },
  });
  const { port } = await srv.start();
  try {
    // Verify the default is 8000 by creating 160 rooms x 50 seats = 8000 sockets, then attempting #8001!
    const sockets = [];
    const base = `http://127.0.0.1:${port}`;
    const wsBase = `ws://127.0.0.1:${port}`;
    let ipN = 1;
    const nextIp = () => `198.18.${(ipN >> 8) & 255}.${(ipN++ & 255) || 1}`;

    let lastDoor = "";
    for (let r = 0; r < 160; r += 8) {
      await Promise.all(
        Array.from({ length: 8 }, async (_, idx) => {
          const hostIp = nextIp();
          const cr = await fetch(`${base}/api/rooms/create`, {
            method: "POST",
            headers: { "content-type": "application/json", "CF-Connecting-IP": hostIp },
            body: JSON.stringify({ title: `Cap-${r + idx}`, tag: "chill", name: "H", cap: 50, listed: false }),
          });
          const { door } = await cr.json();
          lastDoor = door;
          await Promise.all(
            Array.from({ length: 50 }, () =>
              new Promise((resolve, reject) => {
                const ws = new WebSocket(`${wsBase}/api/rooms/${door}/ws`, { headers: { "CF-Connecting-IP": nextIp() } });
                ws.once("open", () => {
                  sockets.push(ws);
                  resolve();
                });
                ws.once("error", reject);
              }),
            ),
          );
        }),
      );
    }

    // Socket #8001 MUST be refused with 503 + Retry-After: 15 + max_sockets!
    const refused = await new Promise((resolve) => {
      const ws = new WebSocket(`${wsBase}/api/rooms/${lastDoor}/ws`, { headers: { "CF-Connecting-IP": nextIp() } });
      ws.once("unexpected-response", (_req, res) => {
        let body = "";
        res.on("data", (c) => (body += c));
        res.on("end", () => resolve({ status: res.statusCode, retryAfter: res.headers["retry-after"], body }));
      });
      ws.once("open", () => resolve({ status: 101 }));
    });
    for (const s of sockets) s.terminate();
    return { activeAtLimit: sockets.length, refused };
  } finally {
    await srv.shutdown({ sendReconnect: false });
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

async function runOrchestrator(args) {
  const results = [];
  const transports = args.uwsPath ? ["ws", "uws"] : ["ws"];

  // Alternate transports (ws, uws, ws, uws, ...) to eliminate drift bias across runs.
  for (let r = 1; r <= args.runs; r++) {
    for (const transport of transports) {
      console.error(`[bench] transport=${transport} mix=${args.mix} run=${r}/${args.runs} load=${os.loadavg()[0].toFixed(2)}`);
      const res = await runSingleBench({
        transport,
        mix: args.mix,
        workers: args.workers,
        uwsPath: args.uwsPath,
        jsonAttachments: false,
      });
      results.push({ run: r, ...res });
      console.error(
        `  -> sockets=${res.sockets} rss=${res.rssMb}MB (${res.kbPerConn}KB/c) p50=${res.p50Ms}ms p95=${res.p95Ms}ms p99=${res.p99Ms}ms cpu=${res.bcastCpuSec}s fds=${res.openFds} storm=${res.stormMs}ms (${res.reconnectGot}/${res.sockets}) load=${res.load.before}/${res.load.during}/${res.load.after}`,
      );
      await wait(1000);
    }
  }

  let attachmentCompare = null;
  if (args.compareAttachments) {
    console.error(`[bench] attachment CPU comparison (ws, JSON.parse vs in-memory object clone)`);
    const jsonRes = await runSingleBench({
      transport: "ws",
      mix: "10k",
      workers: args.workers,
      uwsPath: args.uwsPath,
      jsonAttachments: true,
    });
    attachmentCompare = {
      jsonAttachmentsCpuSec: jsonRes.bcastCpuSec,
      jsonAttachmentsP99Ms: jsonRes.p99Ms,
      objectAttachmentsCpuSec: results.find((x) => x.transport === "ws")?.bcastCpuSec ?? 0,
      objectAttachmentsP99Ms: results.find((x) => x.transport === "ws")?.p99Ms ?? 0,
    };
  }

  let defaultCapCheck = null;
  if (args.testDefaultCap) {
    console.error(`[bench] verifying 8,000 default MAX_CONCURRENT_SOCKETS refusal...`);
    defaultCapCheck = await testDefault8kCap();
  }

  console.log(JSON.stringify({ results, attachmentCompare, defaultCapCheck }, null, 2));
}

const args = parseArgs(process.argv.slice(2));
if (args.mode === "server") {
  await runServerMode(args);
} else if (args.mode === "worker") {
  await runWorkerMode(args);
} else {
  await runOrchestrator(args);
}
