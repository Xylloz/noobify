// Web -> desktop handoff ("Join in Noobify app"):
// - A seated web socket asks its room for a transfer code ({handoff_mint:true}). The code
//   is sealed (AES-GCM under a key derived from DIRECTORY_SECRET) around the room's door
//   and a random secret part; the room keeps only a hash of the secret part, bound to the
//   seat, for HANDOFF_TTL_MS. The page opens noobify://live?x=<code>.
// - The desktop app redeems it once at POST /api/live/handoff {x, client:"desktop"} and
//   gets a fresh 30 s seat ticket for the same door, seat and member id. Redeeming deletes
//   the record atomically, so a replay, a second use, a late use or another room's object
//   all fail. When the desktop's socket is in, the web socket is told and closed: one
//   socket per seat at any moment.
// - Only the desktop app may redeem: phones stay in the browser's foreground player.
// - The code never appears in a log, an error or another seat's frames.

import {
  MIN_SECRET_LEN,
  signInternalAuth,
  readJsonBody,
  jsonResponse,
  isPlainObject,
  safeString,
  clientIpFromRequest,
  normalizeIpForReport,
  checkLayeredRateLimit,
} from "./auth_utils.js";
import { isAllowedOrigin, DOOR_ID } from "./public_room.js";

export const HANDOFF_TTL_MS = 60_000;
export const HANDOFF_CLIENTS = new Set(["desktop"]);
const SECRET_PART_RE = /^[A-Za-z0-9_-]{24,64}$/;
const CODE_RE = /^[A-Za-z0-9_-]{40,200}$/;
const ENCODER = new TextEncoder();
const DECODER = new TextDecoder();

const b64url = (bytes) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const unb64url = (s) => {
  const bin = atob(s.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
};

async function sealKey(secret) {
  const digest = await crypto.subtle.digest("SHA-256", ENCODER.encode(`noobify-live-handoff\0${secret}`));
  return await crypto.subtle.importKey("raw", digest, { name: "AES-GCM" }, false, ["encrypt", "decrypt"]);
}

export async function sealHandoffCode(secret, door, r) {
  if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return null;
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv }, await sealKey(secret), ENCODER.encode(`${door}\0${r}`)));
  const out = new Uint8Array(iv.length + ct.length);
  out.set(iv, 0);
  out.set(ct, iv.length);
  return b64url(out);
}

// { door, r } for a genuine code, null for anything else (no detail either way).
export async function unsealHandoffCode(secret, code) {
  if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return null;
  if (typeof code !== "string" || !CODE_RE.test(code)) return null;
  try {
    const raw = unb64url(code);
    if (raw.length < 12 + 16 + 10) return null;
    const pt = await crypto.subtle.decrypt({ name: "AES-GCM", iv: raw.slice(0, 12) }, await sealKey(secret), raw.slice(12));
    const [door, r] = DECODER.decode(pt).split("\0");
    if (!DOOR_ID.test(door || "") || !SECRET_PART_RE.test(r || "")) return null;
    return { door, r };
  } catch {
    return null;
  }
}

export async function routeLiveHandoff(request, env, url) {
  if (url.pathname !== "/api/live/handoff") return null;
  if (request.method !== "POST") {
    return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
  }
  if (!isAllowedOrigin(request, env)) {
    return jsonResponse({ error: "origin_not_allowed" }, 403);
  }
  const ip = clientIpFromRequest(request);
  const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
  if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_JOIN", ipKey: ip, prefix48Key: p48 }))) {
    return jsonResponse({ error: "rate_limited" }, 429);
  }
  const parsed = await readJsonBody(request);
  if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
  const body = isPlainObject(parsed.body) ? parsed.body : {};
  if (!HANDOFF_CLIENTS.has(safeString(body.client))) {
    return jsonResponse({ error: "mobile_handoff_disabled" }, 403);
  }
  const opened = await unsealHandoffCode(env.DIRECTORY_SECRET, body.x);
  if (!opened) return jsonResponse({ error: "invalid_code" }, 400);
  const raw = JSON.stringify({ r: opened.r });
  const sig = await signInternalAuth(env.DIRECTORY_SECRET, "handoff-redeem", opened.door, raw);
  const stub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(opened.door));
  return await stub.fetch(new Request("https://public-room/internal/handoff-redeem", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Door": opened.door, "X-Noobify-Room-Auth": sig },
    body: raw,
  }));
}
