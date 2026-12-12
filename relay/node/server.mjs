// Production Node.js HTTP + WebSocket server for Noobify's relay (relay/src/).
// Supports loopback-only default binding, strict CF-Connecting-IP trust boundaries,
// exact Origin / CORS allowlisting, concurrency & RSS admission caps, slow-reader
// backpressure protection, authenticated loopback /metrics & /healthz, and SIGTERM drain.

import http from "node:http";
import path from "node:path";
import { monitorEventLoopDelay } from "node:perf_hooks";
import { fileURLToPath } from "node:url";
import { WebSocketServer } from "ws";
import { constantTimeEqual, MIN_SECRET_LEN, normalizeIp, normalizeIpForReport } from "../src/auth_utils.js";
import { getCachedRoomsBuffer } from "../src/directory.js";
import {
  createNodeRuntime,
  DEFAULT_MAX_BUFFERED_BYTES,
  DEFAULT_MAX_GLOBAL_BUFFERED_BYTES,
  DEFAULT_MAX_OBJECT_QUEUE,
  DEFAULT_MAX_SOCKET_QUEUE,
  DEFAULT_MAX_IP_QUEUE,
} from "./runtime.mjs";

export const DEFAULT_HOST = "127.0.0.1";
export const DEFAULT_PORT = 8787;
export const DEFAULT_LISTEN_BACKLOG = 4096;
export const DEFAULT_MAX_CONCURRENT_SOCKETS = 8000;
export const DEFAULT_MAX_SOCKETS_PER_IP = 48;
export const DEFAULT_MAX_SOCKETS_PER_48 = 128;

export function parsePositiveInt(raw, fallback) {
  if (raw === undefined || raw === null) return fallback;
  if (typeof raw === "string" && raw.trim() === "") return fallback;
  const n = Number(raw);
  return Number.isInteger(n) && n > 0 ? n : fallback;
}

export function parseNonNegativeInt(raw, fallback) {
  if (raw === undefined || raw === null) return fallback;
  if (typeof raw === "string" && raw.trim() === "") return fallback;
  const n = Number(raw);
  return Number.isInteger(n) && n >= 0 ? n : fallback;
}
export const DEFAULT_MAX_RSS_MB = 2500;
export const DEFAULT_MAX_FRAME_BYTES = 16 * 1024;
export const DEFAULT_MAX_HTTP_BODY_BYTES = 64 * 1024;
export const DEFAULT_MAX_HEADER_BYTES = 8 * 1024;
export const DEFAULT_KEEP_ALIVE_TIMEOUT_MS = 100_000; // > cloudflared 90s keepAliveTimeout (T6)
export const DEFAULT_DRAIN_MS = 10_000;
export const DEFAULT_HARD_SHUTDOWN_MS = 15_000;
export const DEFAULT_RECONNECT_JITTER_MS = 8000;
export const DEFAULT_WS_PING_INTERVAL_MS = 30_000;

const WS_KEY_RE = /^[A-Za-z0-9+/]{22}==$/;

// A2: this server serves ONLY v0.6.0 public routes (private parties, lists, sync stay on Cloudflare).
export function isV060PublicRoute(pathname) {
  return (
    pathname === "/api/rooms" ||
    pathname === "/api/rooms/" ||
    pathname.startsWith("/api/rooms/") ||
    pathname.startsWith("/api/match/") ||
    pathname === "/api/radio" ||
    pathname === "/api/radio/" ||
    pathname.startsWith("/api/radio/") ||
    pathname === "/api/live/handoff" ||
    pathname === "/api/admin/chat-kill" ||
    pathname === "/api/admin/room-review"
  );
}

function isValidWsUpgradeRequest(req) {
  if (req.method !== "GET") return false;
  if (String(req.headers.upgrade || "").trim().toLowerCase() !== "websocket") return false;
  if (String(req.headers["sec-websocket-version"] || "").trim() !== "13") return false;
  const key = req.headers["sec-websocket-key"];
  if (typeof key !== "string" || !WS_KEY_RE.test(key.trim())) return false;
  return true;
}

const DEFAULT_ALLOWED_ORIGINS = ["https://noobify.xyz", "https://www.noobify.xyz"];
const CORS_ALLOW_METHODS = "GET, POST, PUT, DELETE, OPTIONS";
const CORS_ALLOW_HEADERS = [
  "Content-Type",
  "Authorization",
  "X-Noobify-Host-Key",
  "X-Noobify-Token",
  "X-Noobify-Pass",
  "X-Noobify-Name",
  "X-Noobify-By",
  "X-Noobify-Acks",
].join(", ");

export function isLoopbackHost(host) {
  if (typeof host !== "string") return false;
  const h = host.trim().toLowerCase();
  return h === "127.0.0.1" || h === "::1" || h === "localhost";
}

export function isLoopbackPeer(addr) {
  if (typeof addr !== "string") return false;
  const a = addr.trim().toLowerCase();
  return a === "127.0.0.1" || a === "::1" || a === "::ffff:127.0.0.1";
}

export function buildAllowedOriginSet(extraCsv) {
  const set = new Set(DEFAULT_ALLOWED_ORIGINS);
  if (typeof extraCsv === "string" && extraCsv.trim()) {
    for (const raw of extraCsv.split(",")) {
      const origin = raw.trim();
      if (!origin || origin === "*" || origin === "null") continue;
      set.add(origin);
    }
  }
  return set;
}

function isAuthorizedOwner(req, ownerSecret) {
  if (typeof ownerSecret !== "string" || ownerSecret.length < MIN_SECRET_LEN) return false;
  const auth = req.headers.authorization;
  if (typeof auth !== "string" || !auth.startsWith("Bearer ")) return false;
  const token = auth.slice(7);
  if (token.length < MIN_SECRET_LEN) return false;
  return constantTimeEqual(token, ownerSecret);
}

function isTunnelRequest(req) {
  return Boolean(req.headers["cf-ray"] || req.headers["cf-connecting-ip"]);
}

function writeJsonResponse(res, status, body, extraHeaders = {}) {
  const payload = JSON.stringify(body);
  res.writeHead(status, {
    "content-type": "application/json; charset=utf-8",
    "cache-control": "no-store",
    "content-length": Buffer.byteLength(payload),
    ...extraHeaders,
  });
  res.end(payload);
}

function writeRawUpgradeError(socket, status, reasonText, bodyObj, extraHeaders = {}) {
  const payload = JSON.stringify(bodyObj);
  const lines = [
    `HTTP/1.1 ${status} ${reasonText}`,
    "Content-Type: application/json; charset=utf-8",
    "Cache-Control: no-store",
    `Content-Length: ${Buffer.byteLength(payload)}`,
    "Connection: close",
  ];
  for (const [k, v] of Object.entries(extraHeaders)) {
    lines.push(`${k}: ${v}`);
  }
  socket.write(lines.join("\r\n") + "\r\n\r\n" + payload);
  socket.destroy();
}

function readNodeRequestBody(req, maxBytes) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    let tooLarge = false;
    req.on("data", (chunk) => {
      total += chunk.length;
      if (total > maxBytes) {
        if (!tooLarge) {
          tooLarge = true;
          // A11: do not call req.destroy() mid-upload, which can send TCP RST before the
          // client reads our 413 response; stop buffering and let end/close finish cleanly.
          chunks.length = 0;
          reject(Object.assign(new Error("body_too_large"), { status: 413 }));
        }
        return;
      }
      if (!tooLarge) chunks.push(chunk);
    });
    req.on("end", () => {
      if (!tooLarge) resolve(Buffer.concat(chunks));
    });
    req.on("error", (err) => {
      if (!tooLarge) reject(err);
    });
  });
}

export async function createRelayServer(options = {}) {
  const env = options.env || process.env;
  const host = options.host ?? env.HOST ?? DEFAULT_HOST;
  const port = parseNonNegativeInt(options.port ?? env.PORT, DEFAULT_PORT);
  const trustCfProxy = (options.trustCfProxy ?? env.TRUST_CF_PROXY) === "1" || options.trustCfProxy === true;
  const allowLoopbackDirect = (options.allowLoopbackDirect ?? env.ALLOW_LOOPBACK_DIRECT) === "1" || options.allowLoopbackDirect === true;

  // Refuse to start if TRUST_CF_PROXY=1 on a non-loopback bind address.
  if (trustCfProxy && !isLoopbackHost(host)) {
    throw new Error("Refusing to start: TRUST_CF_PROXY=1 requires a loopback bind address (127.0.0.1 or ::1)");
  }

  const maxConcurrentSockets = parsePositiveInt(options.maxConcurrentSockets ?? env.MAX_CONCURRENT_SOCKETS, DEFAULT_MAX_CONCURRENT_SOCKETS);
  const maxSocketsPerIp = parsePositiveInt(options.maxSocketsPerIp ?? env.MAX_SOCKETS_PER_IP, DEFAULT_MAX_SOCKETS_PER_IP);
  const maxSocketsPer48 = parsePositiveInt(options.maxSocketsPer48 ?? env.MAX_SOCKETS_PER_48, DEFAULT_MAX_SOCKETS_PER_48);
  const maxObjectQueue = parsePositiveInt(options.maxObjectQueue ?? env.MAX_OBJECT_QUEUE, DEFAULT_MAX_OBJECT_QUEUE);
  const maxSocketQueue = parsePositiveInt(options.maxSocketQueue ?? env.MAX_SOCKET_QUEUE, DEFAULT_MAX_SOCKET_QUEUE);
  const maxIpQueue = parsePositiveInt(options.maxIpQueue ?? env.MAX_IP_QUEUE, DEFAULT_MAX_IP_QUEUE);
  const maxRssMb = parsePositiveInt(options.maxRssMb ?? env.MAX_RSS_MB, DEFAULT_MAX_RSS_MB);
  const maxFrameBytes = parsePositiveInt(options.maxFrameBytes ?? env.MAX_FRAME_BYTES, DEFAULT_MAX_FRAME_BYTES);
  const maxBufferedBytes = parsePositiveInt(options.maxBufferedBytes ?? env.MAX_BUFFERED_BYTES, DEFAULT_MAX_BUFFERED_BYTES);
  const maxGlobalBufferedBytes = parsePositiveInt(options.maxGlobalBufferedBytes ?? env.MAX_GLOBAL_BUFFERED_BYTES, DEFAULT_MAX_GLOBAL_BUFFERED_BYTES);
  const listenBacklog = parsePositiveInt(options.listenBacklog ?? env.LISTEN_BACKLOG, DEFAULT_LISTEN_BACKLOG);
  const drainMs = parseNonNegativeInt(options.drainMs ?? env.DRAIN_MS, DEFAULT_DRAIN_MS);
  const hardShutdownMs = parsePositiveInt(options.hardShutdownMs ?? env.HARD_SHUTDOWN_MS, DEFAULT_HARD_SHUTDOWN_MS);
  const wsPingIntervalMs = parseNonNegativeInt(options.wsPingIntervalMs ?? env.WS_PING_INTERVAL_MS, DEFAULT_WS_PING_INTERVAL_MS);
  const reconnectJitterMs = parseNonNegativeInt(options.reconnectJitterMs, DEFAULT_RECONNECT_JITTER_MS);

  // A5: require explicit DATA_DIR instead of falling back to a predictable /tmp path.
  const dataDir = options.dataDir || env.DATA_DIR || "";
  if (!dataDir) {
    throw new Error("Refusing to start: DATA_DIR must be explicitly configured");
  }
  const allowedOrigins = buildAllowedOriginSet(options.allowedOrigins ?? env.ALLOWED_ORIGINS);

  // Worker env vars: keep everything OFF by default.
  const workerEnvVars = {
    PUBLIC_ROOMS_ENABLED: "0",
    PUBLIC_CHAT_ENABLED: "0",
    ...options.workerEnv,
  };
  for (const key of [
    "PUBLIC_ROOMS_ENABLED",
    "PUBLIC_CHAT_ENABLED",
    "DIRECTORY_SECRET",
    "OWNER_SECRET",
    "ALLOWED_ORIGINS",
    "RELAY_ORIGIN",
    "REQUIRE_ORIGIN",
    "DOWNLOAD",
    "DOWNLOAD_BASE",
    "EMPTY_MS",
    "MATCH_MAX_QUEUE",
    "MATCH_MAX_RATE",
    "MATCH_IP_RATE",
    "MATCH_IP_BURST",
    "MATCH_BLOCK_TTL_MS",
    "DISCORD_CLIENT_ID",
    "DISCORD_CLIENT_SECRET",
    "DISCORD_BOT_TOKEN",
    "STATS_READ_TOKEN",
    "STATS_WEBHOOK_URL",
    "FEEDBACK_WEBHOOK_URL",
  ]) {
    if (options.workerEnv && key in options.workerEnv) continue;
    if (env[key] !== undefined) workerEnvVars[key] = env[key];
  }

  const runtime = await createNodeRuntime({
    dataDir,
    envVars: workerEnvVars,
    wranglerTomlPath: options.wranglerTomlPath,
    idleTtlMs: options.idleTtlMs,
    idleSweepMs: options.idleSweepMs,
    useJsonAttachments: options.useJsonAttachments === true,
    rateLimitMaxKeys: options.rateLimitMaxKeys,
    rateLimitOverrides: options.rateLimitOverrides,
    maxObjectQueue,
    maxSocketQueue,
    maxIpQueue,
    onStorageWrite: options.onStorageWrite,
    _disableOrderingGateForTest: options._disableOrderingGateForTest === true,
  });

  const ownerSecret = workerEnvVars.OWNER_SECRET || "";
  const startedAt = Date.now();
  let draining = false;
  let drainPromise = null;

  const activeSockets = new Set(); // ws instances
  const socketsByIp = new Map(); // normalized IPv4 or IPv6 /64 -> concurrent count
  const socketsBy48 = new Map(); // normalized IPv6 /48 -> concurrent count (only when distinct from /64)
  const slowSockets = new Set(); // RelayWebSocket instances with bufferedAmount > 0 (O(1) when healthy)
  const globalBudget = {
    maxTotalBytes: maxGlobalBufferedBytes,
    noteSocket(relayWs) {
      const b = relayWs._transport?.getBufferedAmount() || 0;
      if (b > 0 && relayWs.readyState === 1) slowSockets.add(relayWs);
      else slowSockets.delete(relayWs);
    },
    currentBytes() {
      let total = 0;
      for (const s of slowSockets) {
        if (s.readyState !== 1) {
          slowSockets.delete(s);
          continue;
        }
        const b = s._transport?.getBufferedAmount() || 0;
        if (b <= 0) slowSockets.delete(s);
        else total += b;
      }
      return total;
    },
    evictLargest(excludeWs) {
      let worst = null;
      let worstBytes = 0;
      for (const s of slowSockets) {
        if (s === excludeWs || s.readyState !== 1) continue;
        const b = s._transport?.getBufferedAmount() || 0;
        if (b > worstBytes) {
          worstBytes = b;
          worst = s;
        }
      }
      if (worst) {
        slowSockets.delete(worst);
        worst._closeAsSlowReader();
        return worstBytes;
      }
      return 0;
    },
  };
  const refusals = {
    maxSockets: 0,
    perIpSockets: 0,
    maxRss: 0,
    draining: 0,
    untrustedProxy: 0,
    badOrigin: 0,
    slowReader: 0,
    badUpgrade: 0,
    queueOverflow: 0,
  };
  const wsHandlerErrors = { message: 0, close: 0, error: 0 };
  const logOperationalError = (scope, err) => {
    // A9: count and log error type only; never log addresses, tokens, or chat text.
    wsHandlerErrors[scope] = (wsHandlerErrors[scope] || 0) + 1;
    if (options.logErrors !== false && wsHandlerErrors[scope] <= 20) {
      process.stderr.write(`[relay-node] ws_${scope}_error type=${err?.name || "Error"} count=${wsHandlerErrors[scope]}\n`);
    }
  };

  // Sample RSS periodically (or override in tests) to avoid calling memoryUsage on every frame.
  let cachedRssMb = process.memoryUsage().rss / (1024 * 1024);
  const getRssMb = options.getRssMb || (() => cachedRssMb);
  const rssTimer = setInterval(() => {
    cachedRssMb = process.memoryUsage().rss / (1024 * 1024);
  }, 250);
  if (typeof rssTimer.unref === "function") rssTimer.unref();

  const elMonitor = monitorEventLoopDelay({ resolution: 20 });
  elMonitor.enable();

  // Resolve client IP according to trust boundaries.
  // Returns { ok: true, ip } or { ok: false, status, error }.
  function resolveClientIp(req) {
    const peer = req.socket?.remoteAddress || "";
    const loopback = isLoopbackPeer(peer);
    const cfHeader = typeof req.headers["cf-connecting-ip"] === "string"
      ? req.headers["cf-connecting-ip"].trim()
      : "";

    if (trustCfProxy) {
      if (loopback) {
        if (cfHeader) return { ok: true, ip: cfHeader };
        if (allowLoopbackDirect) return { ok: true, ip: peer };
        refusals.untrustedProxy++;
        return { ok: false, status: 503, error: "missing_cf_connecting_ip" };
      }
      // Non-loopback peer even with TRUST_CF_PROXY=1: never believe CF-Connecting-IP.
      return { ok: true, ip: peer };
    }

    // TRUST_CF_PROXY is NOT enabled: always strip client-supplied CF-Connecting-IP.
    if (loopback && !allowLoopbackDirect) {
      // Behind a tunnel without TRUST_CF_PROXY=1, all users would share 127.0.0.1 rate limits.
      refusals.untrustedProxy++;
      return { ok: false, status: 503, error: "loopback_proxy_untrusted" };
    }
    return { ok: true, ip: peer };
  }

  function reserveAddressSlot(clientIp) {
    const ipKey = normalizeIp(clientIp);
    const p48Key = normalizeIpForReport(clientIp);
    const has48 = p48Key !== ipKey;
    const curIp = socketsByIp.get(ipKey) || 0;
    if (curIp >= maxSocketsPerIp) {
      refusals.perIpSockets++;
      return { ok: false, error: "too_many_sockets_per_ip" };
    }
    const cur48 = has48 ? socketsBy48.get(p48Key) || 0 : 0;
    if (has48 && cur48 >= maxSocketsPer48) {
      refusals.perIpSockets++;
      return { ok: false, error: "too_many_sockets_per_subnet" };
    }
    socketsByIp.set(ipKey, curIp + 1);
    if (has48) socketsBy48.set(p48Key, cur48 + 1);
    let released = false;
    return {
      ok: true,
      release() {
        if (released) return;
        released = true;
        const nextIp = (socketsByIp.get(ipKey) || 1) - 1;
        if (nextIp <= 0) socketsByIp.delete(ipKey);
        else socketsByIp.set(ipKey, nextIp);
        if (has48) {
          const next48 = (socketsBy48.get(p48Key) || 1) - 1;
          if (next48 <= 0) socketsBy48.delete(p48Key);
          else socketsBy48.set(p48Key, next48);
        }
      },
    };
  }

  function checkAdmission() {
    if (draining) {
      refusals.draining++;
      return { ok: false, status: 503, error: "draining" };
    }
    if (activeSockets.size >= maxConcurrentSockets) {
      refusals.maxSockets++;
      return { ok: false, status: 503, error: "max_sockets" };
    }
    const rss = getRssMb();
    if (rss >= maxRssMb) {
      refusals.maxRss++;
      return { ok: false, status: 503, error: "max_rss" };
    }
    return { ok: true };
  }

  // R2-1 + A1: read-only address & /48 pre-check before dispatching to worker so made-up tokens
  // cannot consume limiter slots for free; never charges honest callers twice.
  // Free GET /api/radio is not gated by RADIO_JOIN (matches Cloudflare).
  function isPreBlockedByIp(pathname, method, clientIp) {
    let binding = null;
    if (pathname === "/api/rooms" || pathname === "/api/rooms/") binding = "ROOMS_LIST";
    else if (pathname === "/api/rooms/create") binding = "ROOMS_CREATE";
    else if (pathname.startsWith("/api/rooms/") || pathname === "/api/live/handoff") binding = "ROOMS_JOIN";
    else if (pathname.startsWith("/api/match/")) {
      if (pathname.endsWith("/block")) binding = "MATCH_BLOCK_IP";
      else if (pathname.endsWith("/status") || pathname.endsWith("/leave")) binding = "MATCH_STATUS_IP";
      else binding = "MATCH_ENQUEUE";
    } else if (pathname.startsWith("/api/radio/") && method === "POST") {
      binding = "RADIO_JOIN";
    } else if (pathname === "/api/admin/chat-kill" || pathname === "/api/admin/room-review") {
      binding = "OWNER_ADMIN";
    }
    if (!binding) return false;
    const lim = runtime.env[binding];
    if (!lim || typeof lim.isBlocked !== "function") return false;
    const ipKey = normalizeIp(clientIp);
    if (lim.isBlocked({ key: ipKey })) return true;
    const p48Key = normalizeIpForReport(clientIp);
    if (p48Key !== ipKey && lim.isBlocked({ key: `p48:${p48Key}` })) return true;
    return false;
  }

  function buildWorkerRequest(req, clientIp, bodyBuffer) {
    // B3: always parse req.url against a fixed dummy host so a crafted Host header
    // can never inject path segments or query strings to bypass route filters.
    const parsed = new URL(req.url || "/", "http://relay.local");
    const url = parsed.toString();
    const headers = new Headers();
    for (const [k, v] of Object.entries(req.headers)) {
      if (v === undefined) continue;
      const lower = k.toLowerCase();
      // Strip incoming CF-Connecting-IP; we stamp the verified address below.
      if (lower === "cf-connecting-ip") continue;
      if (Array.isArray(v)) {
        for (const item of v) headers.append(k, item);
      } else {
        headers.set(k, v);
      }
    }
    headers.set("CF-Connecting-IP", clientIp);

    const method = req.method || "GET";
    const init = { method, headers };
    if (method !== "GET" && method !== "HEAD" && bodyBuffer && bodyBuffer.length > 0) {
      init.body = bodyBuffer;
    }
    return new Request(url, init);
  }

  const wss = new WebSocketServer({
    noServer: true,
    maxPayload: maxFrameBytes,
    perMessageDeflate: false,
  });

  // C-11: staggered WebSocket ping/pong liveness check across 10 buckets (spreads 8K-10K
  // pings evenly over wsPingIntervalMs instead of one synchronous 30s burst).
  const PING_BUCKETS = 10;
  const pingBuckets = Array.from({ length: PING_BUCKETS }, () => new Set());
  let nextPingBucket = 0;
  let currentPingBucket = 0;
  let pingTimer = null;
  if (wsPingIntervalMs > 0) {
    const tickMs = Math.max(10, Math.floor(wsPingIntervalMs / PING_BUCKETS));
    pingTimer = setInterval(() => {
      const bucket = pingBuckets[currentPingBucket];
      currentPingBucket = (currentPingBucket + 1) % PING_BUCKETS;
      for (const ws of bucket) {
        if (ws._isAlive === false) {
          bucket.delete(ws);
          try {
            ws.terminate();
          } catch {}
          continue;
        }
        ws._isAlive = false;
        try {
          ws.ping();
        } catch {}
      }
    }, tickMs);
    if (typeof pingTimer.unref === "function") pingTimer.unref();
  }

  const server = http.createServer({
    maxHeaderSize: DEFAULT_MAX_HEADER_BYTES,
  });
  server.headersTimeout = 10_000;
  server.requestTimeout = 15_000;
  // T6: keepAliveTimeout > cloudflared's 90s keepAliveTimeout to prevent random 502s.
  server.keepAliveTimeout = DEFAULT_KEEP_ALIVE_TIMEOUT_MS;

  server.on("request", async (req, res) => {
    try {
      // B3: fixed dummy host prevents Host-header path injection.
      const parsedUrl = new URL(req.url || "/", "http://relay.local");
      const pathname = parsedUrl.pathname;
      const peer = req.socket?.remoteAddress || "";
      const loopback = isLoopbackPeer(peer);

      // /healthz: loopback only. Unauthenticated returns only "ok\n".
      // Authenticated (Bearer OWNER_SECRET, not via tunnel) returns JSON status.
      if (pathname === "/healthz") {
        if (!loopback) {
          res.writeHead(404, { "content-type": "text/plain" });
          res.end("not found\n");
          return;
        }
        if (!isTunnelRequest(req) && isAuthorizedOwner(req, ownerSecret)) {
          writeJsonResponse(res, draining ? 503 : 200, {
            ok: !draining,
            draining,
            sockets: activeSockets.size,
            rssMb: Math.round(getRssMb() * 10) / 10,
            uptimeSec: Math.floor((Date.now() - startedAt) / 1000),
          });
          return;
        }
        res.writeHead(200, { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" });
        res.end("ok\n");
        return;
      }

      // /metrics: loopback AND owner-authenticated AND never through tunnel.
      if (pathname === "/metrics") {
        if (!loopback) {
          res.writeHead(404, { "content-type": "text/plain" });
          res.end("not found\n");
          return;
        }
        if (isTunnelRequest(req)) {
          writeJsonResponse(res, 403, { error: "tunnel_forbidden" });
          return;
        }
        if (!isAuthorizedOwner(req, ownerSecret)) {
          writeJsonResponse(res, 401, { error: "unauthorized" });
          return;
        }
        const rtMetrics = runtime.getMetrics();
        const mem = process.memoryUsage();
        const lagP99Ms = Math.round((elMonitor.percentile(99) / 1e6) * 100) / 100;
        writeJsonResponse(res, 200, {
          sockets: activeSockets.size,
          socketsByIpSize: socketsByIp.size,
          socketsBy48Size: socketsBy48.size,
          rooms: rtMetrics.rooms,
          publicRooms: rtMetrics.publicRooms,
          privateRooms: rtMetrics.privateRooms,
          matchmakerShards: rtMetrics.matchmakerShards,
          queue: rtMetrics.queue,
          waitUntilPending: rtMetrics.waitUntilPending,
          rssMb: Math.round((mem.rss / (1024 * 1024)) * 10) / 10,
          heapUsedMb: Math.round((mem.heapUsed / (1024 * 1024)) * 10) / 10,
          refusals: { ...refusals },
          wsHandlerErrors: { ...wsHandlerErrors },
          alarmErrors: runtime.errorCounts.alarm,
          erasure: {
            busyCount: runtime.erasureStats.busyCount,
            consecutiveBusyKv: runtime.erasureStats.consecutiveBusyKv,
            consecutiveBusyDir: runtime.erasureStats.consecutiveBusyDir,
            kvDirty: runtime.erasureStats.kvDirty,
            dirDirty: runtime.erasureStats.dirDirty,
          },
          eventLoopLagP99Ms: Number.isFinite(lagP99Ms) ? lagP99Ms : 0,
          uptimeSec: Math.floor((Date.now() - startedAt) / 1000),
          draining,
        });
        return;
      }

      // A2 + B5: serve ONLY v0.6.0 public routes; close connection on 404 so refused bodies are not drained.
      if (!isV060PublicRoute(pathname)) {
        writeJsonResponse(res, 404, { error: "not_found" }, { connection: "close" });
        return;
      }

      // T5: refuse Upgrade header on the normal HTTP path (missing Connection: Upgrade).
      if (req.headers.upgrade !== undefined) {
        refusals.badUpgrade++;
        writeJsonResponse(res, 426, { error: "upgrade_required" }, { upgrade: "websocket" });
        return;
      }

      // Origin & CORS handling: exact allowlist only, no wildcards, no "null", no reflection.
      const origin = typeof req.headers.origin === "string" ? req.headers.origin : null;
      const originAllowed = origin !== null && origin !== "null" && allowedOrigins.has(origin);

      if (req.method === "OPTIONS") {
        if (!originAllowed) {
          refusals.badOrigin++;
          writeJsonResponse(res, 403, { error: "forbidden_origin" });
          return;
        }
        res.writeHead(204, {
          "access-control-allow-origin": origin,
          "access-control-allow-methods": CORS_ALLOW_METHODS,
          "access-control-allow-headers": CORS_ALLOW_HEADERS,
          "access-control-max-age": "600",
          vary: "Origin",
        });
        res.end();
        return;
      }

      // Proxy / loopback address trust check.
      const ipRes = resolveClientIp(req);
      if (!ipRes.ok) {
        writeJsonResponse(res, ipRes.status, { error: ipRes.error });
        return;
      }

      // R2-1 + A1: reject already-blocked IP / /48 before body read with exact CORS + Connection: close.
      const method = req.method || "GET";
      const early429Headers = originAllowed
        ? { connection: "close", "access-control-allow-origin": origin, vary: "Origin" }
        : { connection: "close" };
      if (isPreBlockedByIp(pathname, method, ipRes.ip)) {
        writeJsonResponse(res, 429, { error: "rate_limited" }, early429Headers);
        return;
      }

      // Fast-path GET /api/rooms: serve ready-made UTF-8 Buffer directly after address
      // rate-limit, CORS, and route checks, avoiding Request/Response/Headers plumbing.
      if (
        method === "GET" &&
        (pathname === "/api/rooms" || pathname === "/api/rooms/") &&
        runtime.env.PUBLIC_ROOMS_ENABLED === "1"
      ) {
        const cached = getCachedRoomsBuffer(runtime.env.DIRECTORY, parsedUrl);
        if (cached && cached.headers) {
          let hdrs = cached.headers;
          if (originAllowed) {
            hdrs = cached.originHeaders.get(origin);
            if (!hdrs) {
              hdrs = { ...cached.headers, "access-control-allow-origin": origin, vary: "Origin" };
              cached.originHeaders.set(origin, hdrs);
            }
          }
          res.writeHead(200, hdrs);
          res.end(cached.buf);
          return;
        }
      }

      let bodyBuf = null;
      if (method !== "GET" && method !== "HEAD") {
        try {
          bodyBuf = await readNodeRequestBody(req, DEFAULT_MAX_HTTP_BODY_BYTES);
        } catch (err) {
          const st = err?.status === 413 ? 413 : 400;
          writeJsonResponse(res, st, { error: st === 413 ? "body_too_large" : "bad_body" }, { connection: "close" });
          return;
        }
        // A1: re-check read-only IP / /48 block after body read so held-open uploads cannot slip past.
        if (isPreBlockedByIp(pathname, method, ipRes.ip)) {
          writeJsonResponse(res, 429, { error: "rate_limited" }, early429Headers);
          return;
        }
      }

      const workerReq = buildWorkerRequest(req, ipRes.ip, bodyBuf);
      const workerRes = await runtime.fetch(workerReq);

      const outHeaders = {};
      workerRes.headers.forEach((v, k) => {
        outHeaders[k] = v;
      });
      if (originAllowed) {
        outHeaders["access-control-allow-origin"] = origin;
        outHeaders.vary = outHeaders.vary ? `${outHeaders.vary}, Origin` : "Origin";
      }

      const outBuf = Buffer.from(await workerRes.arrayBuffer());
      outHeaders["content-length"] = String(outBuf.length);
      res.writeHead(workerRes.status, outHeaders);
      res.end(method === "HEAD" ? undefined : outBuf);
    } catch {
      if (!res.headersSent) {
        writeJsonResponse(res, 500, { error: "internal_error" });
      } else {
        res.end();
      }
    }
  });

  server.on("upgrade", async (req, socket, head) => {
    // T2: attach socket error handler immediately before any await so ECONNRESET
    // mid-upgrade never becomes an uncaught exception that crashes the server.
    let socketClosed = false;
    socket.on("error", () => {
      socketClosed = true;
      try {
        socket.destroy();
      } catch {}
    });
    socket.once("close", () => {
      socketClosed = true;
    });
    try {
      // A2 + B3: only v0.6.0 public routes are served here; parse with fixed dummy host.
      const parsedUrl = new URL(req.url || "/", "http://relay.local");
      if (!isV060PublicRoute(parsedUrl.pathname)) {
        writeRawUpgradeError(socket, 404, "Not Found", { error: "not_found" });
        return;
      }

      // T5: validate WebSocket upgrade headers BEFORE dispatching into a DO.
      if (!isValidWsUpgradeRequest(req)) {
        refusals.badUpgrade++;
        writeRawUpgradeError(socket, 400, "Bad Request", { error: "bad_websocket_handshake" });
        return;
      }

      // 1. Admission cap & drain check (existing sockets stay unaffected).
      const adm = checkAdmission();
      if (!adm.ok) {
        writeRawUpgradeError(socket, 503, "Service Unavailable", { error: adm.error }, { "Retry-After": "15" });
        return;
      }

      // 2. Origin check for WebSockets: missing Origin allowed (desktop/mobile),
      //    present Origin must be in exact allowlist ("null" refused).
      const origin = typeof req.headers.origin === "string" ? req.headers.origin : null;
      if (origin !== null && (origin === "null" || !allowedOrigins.has(origin))) {
        refusals.badOrigin++;
        writeRawUpgradeError(socket, 403, "Forbidden", { error: "forbidden_origin" });
        return;
      }

      // 3. Proxy / loopback IP trust check.
      const ipRes = resolveClientIp(req);
      if (!ipRes.ok) {
        writeRawUpgradeError(socket, ipRes.status, "Service Unavailable", { error: ipRes.error });
        return;
      }

      // R2-1: reject already-blocked IP / /48 before worker dispatch.
      if (isPreBlockedByIp(parsedUrl.pathname, req.method || "GET", ipRes.ip)) {
        writeRawUpgradeError(socket, 429, "Too Many Requests", { error: "rate_limited" });
        return;
      }

      // T1: per-IP (/64 or IPv4) and per-/48 concurrent socket cap across rooms.
      const addrSlot = reserveAddressSlot(ipRes.ip);
      if (!addrSlot.ok) {
        writeRawUpgradeError(socket, 429, "Too Many Requests", { error: addrSlot.error }, { "Retry-After": "15" });
        return;
      }

      let upgraded = false;
      try {
        // 4. Dispatch upgrade request through relay/src worker.
        const workerReq = buildWorkerRequest(req, ipRes.ip, null);
        const workerRes = await runtime.fetch(workerReq);

        if (workerRes.status !== 101 || !workerRes.webSocket || !workerRes.webSocket._peer) {
          if (!socketClosed && !socket.destroyed) {
            const text = await workerRes.text().catch(() => "");
            const extra = {};
            workerRes.headers.forEach((v, k) => {
              extra[k] = v;
            });
            const lines = [
              `HTTP/1.1 ${workerRes.status} Error`,
              `Content-Length: ${Buffer.byteLength(text)}`,
              "Connection: close",
            ];
            for (const [k, v] of Object.entries(extra)) {
              if (k.toLowerCase() === "content-length" || k.toLowerCase() === "connection") continue;
              lines.push(`${k}: ${v}`);
            }
            socket.write(lines.join("\r\n") + "\r\n\r\n" + text);
            socket.destroy();
          }
          return;
        }

        const relayWs = workerRes.webSocket._peer;
        relayWs._clientIpKey = normalizeIp(ipRes.ip);
        const doHost = relayWs._doHost;
        const cleanupGhost = (code, reason) => {
          relayWs.close(code, reason);
          if (doHost) {
            doHost.dispatchWebSocketClose(relayWs, code, reason, false).catch((err) => logOperationalError("close", err));
          }
        };

        // T5: if client dropped during async worker.fetch, clean up the accepted DO socket immediately.
        if (socketClosed || socket.destroyed) {
          cleanupGhost(1006, "aborted_upgrade");
          return;
        }

        // Re-check admission in case limits tripped while worker.fetch was running.
        const adm2 = checkAdmission();
        if (!adm2.ok) {
          cleanupGhost(1013, "overloaded");
          writeRawUpgradeError(socket, 503, "Service Unavailable", { error: adm2.error }, { "Retry-After": "15" });
          return;
        }

        try {
          wss.handleUpgrade(req, socket, head, (ws) => {
            upgraded = true;
            ws._isAlive = true;
            const myPingBucket = pingBuckets[nextPingBucket];
            nextPingBucket = (nextPingBucket + 1) % PING_BUCKETS;
            myPingBucket.add(ws);
            activeSockets.add(ws);
            ws.on("pong", () => {
              ws._isAlive = true;
            });

            relayWs._attachTransport(
              {
                send(data, preFramed) {
                  if (ws.readyState === 1) {
                    if (
                      preFramed &&
                      Buffer.isBuffer(preFramed) &&
                      ws._socket &&
                      ws._socket.writable &&
                      !ws._extensions?.["permessage-deflate"] &&
                      !(ws._sender && ws._sender._bufferedBytes > 0)
                    ) {
                      const sock = ws._socket;
                      sock.cork();
                      sock.write(preFramed);
                      sock.uncork();
                    } else if (Buffer.isBuffer(data)) {
                      ws.send(data, { binary: false });
                    } else {
                      ws.send(data);
                    }
                  }
                },
                close(code, reason) {
                  if (ws.readyState === 0 || ws.readyState === 1) {
                    ws.close(code, reason);
                  }
                },
                terminate(code, reason) {
                  try {
                    ws.close(code, reason);
                  } catch {}
                  ws.terminate();
                },
                getBufferedAmount() {
                  return ws.bufferedAmount || 0;
                },
              },
              {
                maxBufferedBytes,
                globalBudget,
                onSlowClose() {
                  refusals.slowReader++;
                },
              },
            );

            let closed = false;
            const handleClose = (code, reasonBuf) => {
              if (closed) return;
              closed = true;
              myPingBucket.delete(ws);
              activeSockets.delete(ws);
              addrSlot.release();
              const reason = Buffer.isBuffer(reasonBuf) ? reasonBuf.toString("utf8") : String(reasonBuf || "");
              if (doHost) {
                doHost.dispatchWebSocketClose(relayWs, code || 1006, reason, code === 1000).catch((err) => logOperationalError("close", err));
              }
            };

            ws.on("message", (data, isBinary) => {
              ws._isAlive = true;
              if (!doHost) return;
              const msg = isBinary
                ? data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength)
                : data.toString("utf8");
              doHost
                .dispatchWebSocketMessage(relayWs, msg)
                .then((res) => {
                  if (res && res.dropped && (res.reason === "frame_flood" || res.reason === "queue_overflow")) {
                    refusals.queueOverflow++;
                  }
                })
                .catch((err) => logOperationalError("message", err));
            });

            ws.on("close", handleClose);

            ws.on("error", (err) => {
              if (closed) return;
              closed = true;
              myPingBucket.delete(ws);
              activeSockets.delete(ws);
              addrSlot.release();
              if (doHost) {
                doHost.dispatchWebSocketError(relayWs, err).catch((e) => logOperationalError("error", e));
              }
            });
          });
        } catch {
          if (!upgraded) cleanupGhost(1006, "upgrade_failed");
          try { socket.destroy(); } catch {}
          return;
        }
        // If wss.handleUpgrade rejected synchronously without invoking the callback, clean up the DO socket.
        if (!upgraded) {
          cleanupGhost(1006, "upgrade_rejected");
        }
      } finally {
        if (!upgraded) {
          addrSlot.release();
        }
      }
    } catch {
      try {
        writeRawUpgradeError(socket, 500, "Internal Server Error", { error: "internal_error" });
      } catch {
        socket.destroy();
      }
    }
  });

  async function start() {
    // T4: schedule alarms and fire overdue alarms asynchronously in background so a slow
    // alarm never prevents server.listen() from binding.
    runtime.startAlarms();
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      // A6: pass explicit backlog so net.core.somaxconn takes effect.
      server.listen({ port, host, backlog: listenBacklog }, () => {
        server.removeListener("error", reject);
        resolve();
      });
    });
    const addr = server.address();
    return {
      host: typeof addr === "object" && addr ? addr.address : host,
      port: typeof addr === "object" && addr ? addr.port : port,
    };
  }

  async function shutdown({ sendReconnect = true } = {}) {
    if (drainPromise) return drainPromise;
    draining = true;

    drainPromise = (async () => {
      const hardTimer = setTimeout(() => {
        for (const ws of activeSockets) {
          try {
            ws.terminate();
          } catch {}
        }
      }, hardShutdownMs);
      if (typeof hardTimer.unref === "function") hardTimer.unref();

      // 1. Stop accepting new HTTP / WebSocket connections.
      const closeHttp = new Promise((resolve) => server.close(() => resolve()));

      // 2. Notify all connected WebSocket clients to reconnect with jitter.
      if (sendReconnect) {
        const msg = JSON.stringify({ t: "reconnect", jitterMs: reconnectJitterMs });
        for (const ws of activeSockets) {
          if (ws.readyState === 1) {
            try {
              ws.send(msg);
            } catch {}
          }
        }
      }

      // 3. Give clients a short moment to flush/close, then close remaining sockets cleanly.
      const drainDeadline = Date.now() + drainMs;
      if (activeSockets.size > 0 && drainMs > 0) {
        const waitGrace = Math.min(250, Math.floor(drainMs / 4));
        await new Promise((r) => setTimeout(r, waitGrace));
        for (const ws of activeSockets) {
          if (ws.readyState === 1) {
            try {
              ws.close(1001, "server_restarting");
            } catch {}
          }
        }
        while (activeSockets.size > 0 && Date.now() < drainDeadline) {
          await new Promise((r) => setTimeout(r, 25));
        }
        for (const ws of activeSockets) {
          try {
            ws.terminate();
          } catch {}
        }
      }

      if (pingTimer) clearInterval(pingTimer);
      clearInterval(rssTimer);
      elMonitor.disable();
      await runtime.drainWaitUntil(Math.min(2000, Math.max(200, drainDeadline - Date.now())));
      await Promise.race([closeHttp, new Promise((r) => setTimeout(r, 1000))]);
      wss.close();
      runtime.checkpointAndClose();
      clearTimeout(hardTimer);
    })();

    return drainPromise;
  }

  return {
    server,
    wss,
    runtime,
    activeSockets,
    refusals,
    start,
    shutdown,
  };
}

// CLI entrypoint: run directly with `node relay/node/server.mjs`
const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const instance = await createRelayServer();
  const bound = await instance.start();
  process.stdout.write(`noobify-relay-node listening on ${bound.host}:${bound.port}\n`);

  let exiting = false;
  const onSignal = async () => {
    if (exiting) return;
    exiting = true;
    const hardExit = setTimeout(() => process.exit(0), DEFAULT_HARD_SHUTDOWN_MS);
    if (typeof hardExit.unref === "function") hardExit.unref();
    try {
      await instance.shutdown({ sendReconnect: true });
    } finally {
      clearTimeout(hardExit);
      process.exit(0);
    }
  };
  process.on("SIGTERM", onSignal);
  process.on("SIGINT", onSignal);
}
