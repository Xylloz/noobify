// The phone app's reads of a synced library, held against the relay and Node's crypto
// (docs/mobile-sync-v2-parity.json; src/sync.rs checks the same file with ring): a
// pairing code or QR text read as protocol §7 says; a forged tag refused; the ETag read
// strictly; the 1 MiB cap at the relay; and the relay answering a phone's GET as it
// expects (200 with the bytes and a quoted ETag, 304 for If-None-Match, 404 after a
// delete, 400 for an id that isn't one, 429 past the rate limit), with each payload's
// rev the ETag the relay gives it. A library Node sealed is opened here too. No network:
//   node test-sync-parity.mjs
import worker from "./src/index.js";
import { MOST_BYTES, LEAST_BYTES } from "./src/sync.js";
import { createCipheriv, createDecipheriv, hkdfSync, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const read = (name) => JSON.parse(readFileSync(new URL(`../docs/${name}`, import.meta.url), "utf8"));
const p = read("mobile-sync-v2-parity.json");
const v = read("mobile-sync-v2-vectors.json");

// Protocol §7, as a phone reads a code: trim, an optional prefix in any case, spaces and
// dashes dropped, exactly 32 hex digits.
function parse(text) {
  let t = text.trim();
  if (t.slice(0, 14).toUpperCase() === "NOOBIFY:SYNC2:") t = t.slice(14);
  t = t.replace(/[ -]/g, "");
  return /^[0-9a-fA-F]{32}$/.test(t) ? Buffer.from(t, "hex") : null;
}
// As the phone reads an ETag: an optional W/, quoted once, a decimal of 0 or more.
function revision(header) {
  let t = header.trim();
  if (t.startsWith("W/")) t = t.slice(2);
  if (t.length < 3 || !t.startsWith('"') || !t.endsWith('"')) return null;
  const inner = t.slice(1, -1);
  return /^[0-9]+$/.test(inner) ? Number(inner) : null;
}
const keysOf = (key) => {
  const d = (info, len) => Buffer.from(hkdfSync("sha256", key, Buffer.from("noobify-sync-v2", "ascii"), Buffer.from(info, "ascii"), len));
  return { id: d("noobify-sync-v2-id", 16).toString("hex"), write: d("noobify-sync-v2-write", 32).toString("hex"), aes: d("noobify-sync-v2-enc", 32) };
};
function seal(k, plain, nonce = randomBytes(12)) {
  const c = createCipheriv("aes-256-gcm", k.aes, nonce);
  c.setAAD(Buffer.from(`${k.id}|v:2`, "utf8"));
  return Buffer.concat([nonce, c.update(plain, "utf8"), c.final(), c.getAuthTag()]);
}
// What a phone does with the bytes: refuse past the cap, then open, or null.
function open(k, wire) {
  if (wire.length < LEAST_BYTES || wire.length > p.max_wire) return null;
  try {
    const d = createDecipheriv("aes-256-gcm", k.aes, wire.subarray(0, 12));
    d.setAAD(Buffer.from(`${k.id}|v:2`, "utf8"));
    d.setAuthTag(wire.subarray(wire.length - 16));
    return Buffer.concat([d.update(wire.subarray(12, wire.length - 16)), d.final()]).toString("utf8");
  } catch {
    return null;
  }
}

// Pairing.
for (const c of p.pairing.valid) {
  const key = parse(c.text);
  check(key && key.toString("hex") === c.key && keysOf(key).id === c.id, `pairs: ${JSON.stringify(c.text)}`);
}
for (const bad of p.pairing.invalid) check(parse(bad) === null, `not a pairing code: ${JSON.stringify(bad)}`);
check(parse(v.pairing_code)?.toString("hex") === v.key && parse(v.qr_text)?.toString("hex") === v.key, "the vectors' code and QR text pair to their key");

// A forged tag.
const vk = keysOf(Buffer.from(v.key, "hex"));
const wire = Buffer.from(v.wire, "hex");
check(open(vk, wire) === v.plaintext, "the vectors' wire opens");
const forged = Buffer.from(wire);
forged[forged.length - 1] ^= 0x80;
check((open(vk, forged) !== null) === p.forged_tag.opens, "a forged tag (last byte ^ 0x80) doesn't open");

// The ETag.
for (const c of p.etag) check(revision(c.header) === c.rev, `ETag ${JSON.stringify(c.header)} -> ${c.rev}`);
check(p.max_wire === MOST_BYTES && p.min_wire === LEAST_BYTES, "the relay's caps are the phones' (1 MiB, 28 bytes)");

// What Node sealed opens with the keys the fixture names.
const n = p.node_sealed;
const nk = keysOf(Buffer.from(n.key, "hex"));
check(nk.id === n.id && nk.write === n.write_token, "the Node-sealed fixture's id and write token");
const nPlain = open(nk, Buffer.from(n.wire, "hex"));
check(nPlain === n.plaintext && JSON.parse(nPlain).rev === 4, "the Node-sealed fixture opens");

// The relay, as a desktop writes and a phone reads.
class Kv {
  constructor() {
    this.kept = new Map();
  }
  async getWithMetadata(k) {
    const e = this.kept.get(k);
    return e ? { value: e.value.slice(0), metadata: e.metadata } : { value: null, metadata: null };
  }
  async put(k, value, opts) {
    this.kept.set(k, { value, metadata: opts.metadata });
  }
  async delete(k) {
    this.kept.delete(k);
  }
}
let left = Infinity;
const env = { SYNC: new Kv(), SYNCS: { limit: async () => ({ success: left-- > 0 }) } };
const ask = (path, init = {}) => worker.fetch(new Request(`https://relay.example${path}`, { ...init, headers: { "CF-Connecting-IP": "203.0.113.9", ...(init.headers || {}) } }), env);
const payload = (rev) => JSON.stringify({ ...JSON.parse(v.plaintext), rev });
const put = (rev, over) => ask(`/api/sync/${vk.id}`, { method: "PUT", body: seal(vk, payload(rev)), headers: { "X-Sync-Write-Token": vk.write, "content-type": "application/octet-stream", ...(over ? { "If-Match": `"${over}"` } : {}) } });
// (A phone's GET: no write token, Accept octet-stream, If-None-Match only once it holds one.)
const get = (held, id = vk.id) => ask(`/api/sync/${id}`, { headers: { Accept: "application/octet-stream", ...(held ? { "If-None-Match": `"${held}"` } : {}) } });

check((await get()).status === 404, "nothing written yet: 404");
const first = await put(1);
check(first.status === 201 && revision(first.headers.get("etag")) === 1, "the first write is rev 1");
let r = await get();
const body = Buffer.from(await r.arrayBuffer());
check(r.status === 200 && r.headers.get("content-type") === "application/octet-stream" && Number(r.headers.get("content-length")) === body.length, "a phone's read: 200, octet-stream, its length");
check(revision(r.headers.get("etag")) === JSON.parse(open(vk, body)).rev, "the payload's rev is the ETag's");
check((await get(1)).status === 304, "If-None-Match the held rev: 304");
const second = await put(2, 1);
r = await get(1);
const body2 = Buffer.from(await r.arrayBuffer());
check(second.status === 200 && r.status === 200 && revision(r.headers.get("etag")) === 2 && JSON.parse(open(vk, body2)).rev === 2, "written over: the phone holding rev 1 gets rev 2, payload and ETag alike");
check((await get(undefined, vk.id.toUpperCase())).status === 400, "an id that isn't lower-case hex: 400");
const exact = await ask(`/api/sync/${vk.id}`, { method: "PUT", body: Buffer.alloc(MOST_BYTES), headers: { "X-Sync-Write-Token": vk.write, "If-Match": '"2"' } });
check(exact.status === 200, "exactly 1 MiB is taken");
const over = await ask(`/api/sync/${vk.id}`, { method: "PUT", body: Buffer.alloc(MOST_BYTES + 1), headers: { "X-Sync-Write-Token": vk.write, "If-Match": '"3"' } });
check(over.status === 413, "1 MiB and a byte: 413");
const gone = await ask(`/api/sync/${vk.id}`, { method: "DELETE", headers: { "X-Sync-Write-Token": vk.write } });
check(gone.status === 204 && (await get(3)).status === 404, "deleted (unlinked or rotated): the phone gets 404");
const again = await put(1);
check(again.status === 201 && revision(again.headers.get("etag")) === 1, "written again after: rev 1, as a phone that saw the 404 accepts");
left = 0;
const limited = await get();
check(limited.status === 429, "past the rate limit: 429");

if (failed) {
  console.log(`${failed} failed`);
  process.exit(1);
}
