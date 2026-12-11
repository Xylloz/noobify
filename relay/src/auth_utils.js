// Shared cryptographic, IP normalization, readiness-gate, and body-parsing helpers
// for v0.6.0 public rooms, directory, matchmaker, and admin routes.

const ENCODER = new TextEncoder();

// C-07: use synchronous node:crypto.createHmac / createHash on Node.js (avoids libuv WebCrypto
// threadpool jobPromise overhead) while keeping WebCrypto on Cloudflare Workers.
let _nodeCreateHmac = null;
let _nodeCreateHash = null;
if (typeof process !== "undefined" && process.versions?.node) {
  try {
    const mod = await import("node:crypto");
    if (typeof mod.createHmac === "function") _nodeCreateHmac = mod.createHmac;
    if (typeof mod.createHash === "function") _nodeCreateHash = mod.createHash;
  } catch {}
}

export const MIN_SECRET_LEN = 32;
export const MAX_JSON_BODY_BYTES = 4096;

export function isPlainObject(v) {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function safeString(v, fallback = "") {
  return typeof v === "string" ? v : fallback;
}

const TOKEN_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
let _randPool = null;
let _randPoolPos = 0;

export function randomToken(len = 32) {
  let bytes;
  let offset = 0;
  if (len <= 256) {
    if (!_randPool || _randPoolPos + len > _randPool.length) {
      if (!_randPool) _randPool = new Uint8Array(4096);
      crypto.getRandomValues(_randPool);
      _randPoolPos = 0;
    }
    bytes = _randPool;
    offset = _randPoolPos;
    _randPoolPos += len;
  } else {
    bytes = crypto.getRandomValues(new Uint8Array(len));
  }
  let out = "";
  for (let i = 0; i < len; i++) out += TOKEN_ALPHABET[bytes[offset + i] & 63];
  return out;
}

export async function sha256Hex(text) {
  if (_nodeCreateHash) {
    return _nodeCreateHash("sha256").update(String(text)).digest("hex");
  }
  const digest = await crypto.subtle.digest("SHA-256", ENCODER.encode(String(text)));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function constantTimeEqual(a, b) {
  if (typeof a !== "string" || typeof b !== "string") return false;
  const maxLen = Math.max(a.length, b.length);
  let diff = a.length ^ b.length;
  for (let i = 0; i < maxLen; i++) {
    diff |= (a.charCodeAt(i) || 0) ^ (b.charCodeAt(i) || 0);
  }
  return diff === 0;
}

const _hmacKeyCache = new Map();
async function getHmacKey(secret) {
  let key = _hmacKeyCache.get(secret);
  if (!key) {
    key = await crypto.subtle.importKey(
      "raw",
      ENCODER.encode(secret),
      { name: "HMAC", hash: "SHA-256" },
      false,
      ["sign"],
    );
    if (_hmacKeyCache.size > 16) _hmacKeyCache.clear();
    _hmacKeyCache.set(secret, key);
  }
  return key;
}

// Keyed HMAC-SHA256 hex digest (used for address hashing with Worker secret + salt).
export async function hmacSha256Hex(secret, message) {
  if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) {
    throw new Error("internal_secret_too_short");
  }
  if (_nodeCreateHmac) {
    return _nodeCreateHmac("sha256", secret).update(String(message)).digest("hex");
  }
  const key = await getHmacKey(secret);
  const sig = await crypto.subtle.sign("HMAC", key, ENCODER.encode(String(message)));
  return [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// Separate HMAC domain tags so a heartbeat signature can never be replayed as a delist,
// config, internal-join, or admin call.
export async function signInternalAuth(secret, tag, subject, rawBody, ts = Date.now()) {
  if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) {
    throw new Error("internal_secret_too_short");
  }
  const hex = await hmacSha256Hex(secret, `${tag}\0${subject}\0${ts}\0${rawBody}`);
  return `${ts}.${hex}`;
}

export async function verifyInternalAuth(secret, tag, subject, header, rawBody, now = Date.now()) {
  if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return false;
  if (typeof header !== "string") return false;
  const dot = header.indexOf(".");
  if (dot <= 0) return false;
  const ts = Number(header.slice(0, dot));
  const mac = header.slice(dot + 1);
  if (!Number.isFinite(ts) || Math.abs(now - ts) > 30_000) return false;
  if (!/^[0-9a-f]{64}$/.test(mac)) return false;
  const expected = await hmacSha256Hex(secret, `${tag}\0${subject}\0${ts}\0${rawBody}`);
  return constantTimeEqual(mac, expected);
}

// Signed opaque token (e.g. match receipt) using HMAC-SHA256 with domain tag.
export async function signSignedPayload(secret, tag, payloadObj) {
  const json = JSON.stringify(payloadObj);
  const b64 = btoa(unescape(encodeURIComponent(json))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  const mac = await hmacSha256Hex(secret, `${tag}\0${b64}`);
  return `${b64}.${mac}`;
}

export async function verifySignedPayload(secret, tag, token) {
  if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return null;
  if (typeof token !== "string") return null;
  const dot = token.indexOf(".");
  if (dot <= 0) return null;
  const b64 = token.slice(0, dot);
  const mac = token.slice(dot + 1);
  if (!/^[A-Za-z0-9_-]+$/.test(b64) || !/^[0-9a-f]{64}$/.test(mac)) return null;
  const expected = await hmacSha256Hex(secret, `${tag}\0${b64}`);
  if (!constantTimeEqual(mac, expected)) return null;
  try {
    const pad = b64.length % 4 === 0 ? "" : "=".repeat(4 - (b64.length % 4));
    const json = decodeURIComponent(escape(atob(b64.replace(/-/g, "+").replace(/_/g, "/") + pad)));
    const obj = JSON.parse(json);
    return isPlainObject(obj) ? obj : null;
  } catch {
    return null;
  }
}

function expandIpv6Groups(ip) {
  const noZone = ip.split("%")[0];
  const halves = noZone.split("::");
  let groups = [];
  if (halves.length === 1) {
    groups = halves[0].split(":");
  } else if (halves.length === 2) {
    const left = halves[0] ? halves[0].split(":") : [];
    const right = halves[1] ? halves[1].split(":") : [];
    const missing = Math.max(0, 8 - left.length - right.length);
    groups = left.concat(Array(missing).fill("0"), right);
  } else {
    return null;
  }
  return groups.map((g) => (g || "0").padStart(4, "0").slice(-4));
}

export function ipv6Slash64(ip) {
  const groups = expandIpv6Groups(ip);
  if (!groups) return ip;
  const first4 = groups.slice(0, 4);
  while (first4.length < 4) first4.push("0000");
  return first4.join(":") + "::/64";
}

export function ipv6Slash48(ip) {
  const groups = expandIpv6Groups(ip);
  if (!groups) return ip;
  const first3 = groups.slice(0, 3);
  while (first3.length < 3) first3.push("0000");
  return first3.join(":") + "::/48";
}

// Idempotent IP normalizer: safe if called once or twice (never re-parses v4:/v6: prefixes!).
// Missing/empty IP returns "missing" so callers NEVER silently skip rate limits or bans.
export function normalizeIp(raw) {
  if (typeof raw !== "string") return "missing";
  const ip = raw.trim().toLowerCase();
  if (!ip) return "missing";
  if (ip === "missing" || ip.startsWith("v4:") || ip.startsWith("v6:") || ip.startsWith("v6r:")) {
    return ip;
  }
  if (ip.indexOf(":") === -1) {
    return `v4:${ip}`;
  }
  const v4Dotted = /^(?:::ffff:|(?:0{1,4}:){5}ffff:)(\d{1,3}(?:\.\d{1,3}){3})$/.exec(ip);
  if (v4Dotted) return `v4:${v4Dotted[1]}`;
  const v4Hex = /^(?:::ffff:|(?:0{1,4}:){5}ffff:)([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(ip);
  if (v4Hex) {
    const hi = parseInt(v4Hex[1], 16);
    const lo = parseInt(v4Hex[2], 16);
    return `v4:${(hi >> 8) & 255}.${hi & 255}.${(lo >> 8) & 255}.${lo & 255}`;
  }
  if (ip.includes(":")) {
    return `v6:${ipv6Slash64(ip)}`;
  }
  return `v4:${ip}`;
}

// Reports-only IP normalizer: counts IPv6 by /48 (prevents one home connection using
// multiple /64 subnets from delisting a room).
export function normalizeIpForReport(raw) {
  const norm = normalizeIp(raw);
  if (norm.startsWith("v6:")) {
    return `v6r:${ipv6Slash48(norm.slice(3))}`;
  }
  return norm;
}

export function clientIpFromRequest(request) {
  return normalizeIp(request?.headers?.get?.("CF-Connecting-IP") || "");
}

export const REQUIRED_V060_LIMITERS = [
  "ROOMS_LIST",
  "ROOMS_JOIN",
  "ROOMS_CREATE",
  "MATCH_ENQUEUE",
  "MATCH_STATUS",
  "MATCH_STATUS_IP",
  "MATCH_BLOCK_IP",
  "RADIO_JOIN",
  "OWNER_ADMIN",
];

// Fail-closed readiness gate for v0.6.0 public features: every required binding and rate limiter
// must be present, DIRECTORY_SECRET >= 32 chars, and OWNER_SECRET (when set) must differ from DIRECTORY_SECRET.
export function checkV060Ready(env) {
  if (!env || env.PUBLIC_ROOMS_ENABLED !== "1") return { ok: false, reason: "disabled" };
  if (!env.PUBLIC_ROOMS || !env.DIRECTORY || !env.MATCHMAKER) {
    return { ok: false, reason: "missing_bindings" };
  }
  if (typeof env.DIRECTORY_SECRET !== "string" || env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) {
    return { ok: false, reason: "missing_secret" };
  }
  if (typeof env.OWNER_SECRET === "string" && env.OWNER_SECRET.length > 0 && constantTimeEqual(env.OWNER_SECRET, env.DIRECTORY_SECRET)) {
    return { ok: false, reason: "secrets_must_differ" };
  }
  for (const name of REQUIRED_V060_LIMITERS) {
    if (!env[name] || typeof env[name].limit !== "function") {
      return { ok: false, reason: `missing_rate_limiter:${name}` };
    }
  }
  return { ok: true };
}

export async function readJsonBody(request, maxBytes = MAX_JSON_BODY_BYTES) {
  const cl = Number(request?.headers?.get?.("content-length"));
  if (Number.isFinite(cl) && cl > maxBytes) {
    return { ok: false, status: 413, error: "body_too_large" };
  }
  let text;
  try {
    text = await request.text();
  } catch {
    return { ok: false, status: 400, error: "bad_body" };
  }
  if (ENCODER.encode(text).byteLength > maxBytes) {
    return { ok: false, status: 413, error: "body_too_large" };
  }
  if (!text.trim()) return { ok: true, body: {}, raw: "" };
  let parsed;
  try {
    parsed = JSON.parse(text);
  } catch {
    return { ok: false, status: 400, error: "bad_json" };
  }
  if (!isPlainObject(parsed)) {
    return { ok: false, status: 400, error: "expected_object" };
  }
  return { ok: true, body: parsed, raw: text };
}

export async function deleteKeysInChunks(storage, keys, chunkSize = 128) {
  for (let i = 0; i < keys.length; i += chunkSize) {
    await storage.delete(keys.slice(i, i + chunkSize));
  }
}

// Safe alarm scheduler: refuses past timestamps and enforces a minimum floor (default 1000 ms
// unless an explicit smaller positive delay is requested) so no Durable Object can ever enter
// a tight `now + 1` runaway alarm loop.
export async function safeSetAlarm(storage, targetMs, now = Date.now(), minDelayMs = 1000) {
  if (!storage || typeof storage.setAlarm !== "function") return null;
  if (typeof targetMs !== "number" || !Number.isFinite(targetMs)) return null;
  const floor = now + Math.max(100, minDelayMs);
  const due = Math.max(floor, Math.floor(targetMs));
  await storage.setAlarm(due);
  return due;
}

// Per-route Cloudflare rate limit helper (uses dedicated route binding; fails CLOSED if
// the limiter binding is missing or throws).
export async function checkRouteRateLimit(env, bindingName, key) {
  const lim = env?.[bindingName];
  if (!lim || typeof lim.limit !== "function") return false;
  try {
    return (await lim.limit({ key })).success === true;
  } catch {
    return false;
  }
}

// 3-tier rate limit helper (R5-B1): checks (1) caller token/user limit first when supplied,
// (2) per-address limit (sized for 30 honest users), and (3) per-/48 prefix limit for IPv6.
// A caller-supplied token NEVER decides alone!
export async function checkLayeredRateLimit(env, { tokenBinding, tokenKey, ipBinding, ipKey, prefix48Key }) {
  if (tokenBinding && tokenKey) {
    if (!(await checkRouteRateLimit(env, tokenBinding, tokenKey))) return false;
  }
  if (!(await checkRouteRateLimit(env, ipBinding, ipKey))) return false;
  if (prefix48Key && prefix48Key !== ipKey) {
    if (!(await checkRouteRateLimit(env, ipBinding, `p48:${prefix48Key}`))) return false;
  }
  return true;
}

export function jsonResponse(body, status = 200, headers = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers },
  });
}
