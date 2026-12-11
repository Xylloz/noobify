// Shared cryptographic, IP normalization, readiness-gate, and body-parsing helpers
// for v0.6.0 public rooms, directory, matchmaker, and admin routes.

const ENCODER = new TextEncoder();

export const MIN_SECRET_LEN = 32;
export const MAX_JSON_BODY_BYTES = 4096;

export function isPlainObject(v) {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function safeString(v, fallback = "") {
  return typeof v === "string" ? v : fallback;
}

export function randomToken(len = 32) {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
  const bytes = crypto.getRandomValues(new Uint8Array(len));
  let out = "";
  for (let i = 0; i < bytes.length; i++) out += alphabet[bytes[i] & 63];
  return out;
}

export async function sha256Hex(text) {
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

// Separate HMAC domain tags so a heartbeat signature can never be replayed as a delist,
// config, internal-join, or admin call.
export async function signInternalAuth(secret, tag, subject, rawBody, ts = Date.now()) {
  if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) {
    throw new Error("internal_secret_too_short");
  }
  const key = await getHmacKey(secret);
  const sig = await crypto.subtle.sign("HMAC", key, ENCODER.encode(`${tag}\0${subject}\0${ts}\0${rawBody}`));
  const hex = [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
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
  const key = await getHmacKey(secret);
  const sig = await crypto.subtle.sign("HMAC", key, ENCODER.encode(`${tag}\0${subject}\0${ts}\0${rawBody}`));
  const expected = [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
  return constantTimeEqual(mac, expected);
}

// Normalize IPv4, IPv4-mapped IPv6 (both dotted and hex forms), and IPv6 (/64 prefix).
// Missing/empty IP returns "missing" so callers NEVER silently skip rate limits or bans.
export function ipv6Slash64(ip) {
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
    return noZone;
  }
  const first4 = groups.slice(0, 4).map((g) => (g || "0").padStart(4, "0").slice(-4));
  while (first4.length < 4) first4.push("0000");
  return first4.join(":") + "::/64";
}

export function normalizeIp(raw) {
  if (typeof raw !== "string") return "missing";
  const ip = raw.trim().toLowerCase();
  if (!ip) return "missing";
  // Dotted IPv4-mapped IPv6: ::ffff:203.0.113.5 or 0:0:0:0:0:ffff:203.0.113.5
  const v4Dotted = /^(?:::ffff:|(?:0{1,4}:){5}ffff:)(\d{1,3}(?:\.\d{1,3}){3})$/.exec(ip);
  if (v4Dotted) return `v4:${v4Dotted[1]}`;
  // Hex IPv4-mapped IPv6: ::ffff:cb00:7105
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

export function clientIpFromRequest(request) {
  return normalizeIp(request?.headers?.get?.("CF-Connecting-IP") || "");
}

// Fail-closed readiness gate for v0.6.0 public features: every required binding must be
// present and DIRECTORY_SECRET must be at least 32 characters.
export function checkV060Ready(env) {
  if (!env || env.PUBLIC_ROOMS_ENABLED !== "1") return { ok: false, reason: "disabled" };
  if (!env.PUBLIC_ROOMS || !env.DIRECTORY || !env.MATCHMAKER) {
    return { ok: false, reason: "missing_bindings" };
  }
  if (typeof env.DIRECTORY_SECRET !== "string" || env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) {
    return { ok: false, reason: "missing_secret" };
  }
  return { ok: true };
}

// Bounded JSON body reader (4 KB default cap); rejects null, primitives, arrays, and
// oversized bodies without ever throwing.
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

export function jsonResponse(body, status = 200, headers = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers },
  });
}
