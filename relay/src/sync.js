// A listener's library, synced to their phone: end-to-end encrypted, protocol v:2
// (docs/mobile-sync-v2-protocol.md, src/sync.rs). The relay keeps an opaque sealed
// blob it can't read, by an id worked out from a key only the listener's devices hold.
//
// What is kept of each library, and nothing else: its id (the KV key), the sealed bytes
// (the value), the SHA-256 of its write token and its revision (the value's metadata).
// No address, no account, no user id, nothing logged. Unlike PLAYLISTS (lists.js),
// nothing in it is public or plain: it is a namespace of its own, SYNC.
//
// "PUT /api/sync/<id>": the sealed library (at most `MOST_BYTES`, at least a nonce and a
// tag), with `X-Sync-Write-Token`. The first write keeps the token's SHA-256; every later
// write and delete must bring a token of the same hash (403 otherwise, compared in
// constant time). Writes go in turn by revision: `If-Match: "<rev>"` must name the one
// kept (409 when stale, 428 when a kept library is written without it); the first may
// say `"0"` or nothing. Answered 201 (first) or 200, `ETag: "<new rev>"` and
// `{ "rev": n }`. Each write keeps it 30 days more (`KEEP`, a sliding expirationTtl):
// a library no device has written for 30 days is forgotten by Cloudflare itself.
//
// "GET /api/sync/<id>" (and HEAD): the sealed bytes, `ETag: "<rev>"`; 304 when
// `If-None-Match` names it; 404 when none is kept.
//
// "DELETE /api/sync/<id>": with the write token: 204, 403 for another token, 404 for
// none kept.
//
// An id that isn't one is 400. How often one address may ask is counted by Cloudflare's
// rate limit (SYNCS, as SHARES counts sharing), which forgets it: 429 past it.
//
// KV is eventually consistent across Cloudflare's locations: two writes over the same
// revision from far apart within a few seconds can both be taken. Version 2 has one
// writer (the desktop), for which that never happens; see the protocol doc.

export const SYNC_ID = /^[0-9a-f]{32}$/;
const TOKEN = /^[0-9a-f]{64}$/;
// The most a sealed library may be, and the least (a 12-byte nonce and a 16-byte tag).
export const MOST_BYTES = 1024 * 1024;
export const LEAST_BYTES = 12 + 16;
// How long a library is kept after its last write: 30 days.
import { upToBytes } from "./cards.js";

export const KEEP = 30 * 86400;

const headers = (more = {}) => ({ "cache-control": "no-store", "x-content-type-options": "nosniff", ...more });
const json = (body, status = 200, more = {}) => new Response(JSON.stringify(body), { status, headers: headers({ "content-type": "application/json; charset=utf-8", ...more }) });

async function sha256(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// Two hashes compared in the same time whatever they hold.
function same(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) return false;
  let differ = 0;
  for (let i = 0; i < a.length; i++) differ |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return differ === 0;
}

const etag = (rev) => `"${rev}"`;

// The revisions an If-Match or If-None-Match names ("*" for any), or null for none.
function named(header) {
  if (header === null) return null;
  return header.split(",").map((t) => t.trim().replace(/^W\//, "").replace(/^"(.*)"$/, "$1")).filter(Boolean);
}

// Whether the address this came from may ask again now (see SYNCS in wrangler.toml).
// Without it set up (a test, `wrangler dev`), it may.
async function allowed(env, request) {
  const from = request.headers.get("CF-Connecting-IP");
  if (!env.SYNCS || !from) return true;
  try {
    return (await env.SYNCS.limit({ key: from })).success;
  } catch {
    return true;
  }
}

async function kept(env, id) {
  const { value, metadata } = await env.SYNC.getWithMetadata(id, { type: "arrayBuffer" });
  if (value === null || !metadata || !Number.isInteger(metadata.rev) || typeof metadata.wh !== "string") return null;
  return { bytes: value, rev: metadata.rev, wh: metadata.wh };
}

export async function sync(request, env, id) {
  if (!SYNC_ID.test(id)) return json({ error: "not a sync id" }, 400);
  const method = request.method;
  if (!["GET", "HEAD", "PUT", "DELETE"].includes(method)) return json({ error: "GET, HEAD, PUT or DELETE only" }, 405, { allow: "GET, HEAD, PUT, DELETE" });
  if (!env.SYNC) return json({ error: "sync isn't kept here" }, 503);
  if (!(await allowed(env, request))) return json({ error: "too many syncs just now: try again in a minute" }, 429, { "retry-after": "60" });

  if (method === "GET" || method === "HEAD") {
    const library = await kept(env, id);
    if (!library) return json({ error: "no such library" }, 404);
    const tag = etag(library.rev);
    const asked = named(request.headers.get("If-None-Match"));
    if (asked && (asked.includes("*") || asked.includes(String(library.rev)))) return new Response(null, { status: 304, headers: headers({ etag: tag }) });
    return new Response(method === "HEAD" ? null : library.bytes, { status: 200, headers: headers({ etag: tag, "content-type": "application/octet-stream", "content-length": String(library.bytes.byteLength) }) });
  }

  const token = request.headers.get("X-Sync-Write-Token") || "";
  if (!TOKEN.test(token)) return json({ error: "a write token is needed" }, 400);
  const hash = await sha256(token);

  if (method === "DELETE") {
    const library = await kept(env, id);
    if (!library) return json({ error: "no such library" }, 404);
    if (!same(hash, library.wh)) return json({ error: "not yours" }, 403);
    await env.SYNC.delete(id);
    return new Response(null, { status: 204, headers: headers() });
  }

  // PUT.
  const said = Number(request.headers.get("content-length") || 0);
  if (said > MOST_BYTES) return json({ error: "too big" }, 413);
  const asked = named(request.headers.get("If-Match"));
  const checkWrite = (existing) => {
    if (existing) {
      if (!same(hash, existing.wh)) return json({ error: "not yours" }, 403);
      if (!asked) return json({ error: "If-Match is needed", rev: existing.rev }, 428, { etag: etag(existing.rev) });
      if (!asked.includes(String(existing.rev)) && !asked.includes("*")) return json({ error: "stale revision", rev: existing.rev }, 409, { etag: etag(existing.rev) });
    } else if (asked && !asked.includes("0") && !asked.includes("*")) {
      // (Written over a revision that isn't kept any more: expired, or deleted.)
      return json({ error: "stale revision", rev: 0 }, 409);
    }
    return null;
  };
  // Verify write token and If-Match before buffering the upload body.
  const before = await kept(env, id);
  const preErr = checkWrite(before);
  if (preErr) return preErr;
  let bytes;
  try {
    bytes = await upToBytes(request, MOST_BYTES);
  } catch {
    return json({ error: "unreadable" }, 400);
  }
  if (bytes === null) return json({ error: "too big" }, 413);
  if (bytes.byteLength < LEAST_BYTES) return json({ error: "not a sealed library" }, 400);
  // Re-check write token and If-Match right before writing so a slow upload cannot overwrite a newer revision.
  const library = await kept(env, id);
  const postErr = checkWrite(library);
  if (postErr) return postErr;
  const rev = (library ? library.rev : 0) + 1;
  await env.SYNC.put(id, bytes.buffer, { expirationTtl: KEEP, metadata: { rev, wh: hash } });
  return json({ rev }, library ? 200 : 201, { etag: etag(rev) });
}
