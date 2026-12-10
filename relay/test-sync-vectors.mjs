// The phone sync's cross-language test vectors (docs/mobile-sync-v2-vectors.json),
// worked out afresh with Node's own crypto, as a phone app would: HKDF-SHA256 from the
// test key to the id, write token and AES key; AES-256-GCM under the fixed nonce with
// the id and "v:2" as the AAD; the pairing code and QR text. src/sync.rs checks the
// same file with ring, so both sides agree byte for byte. No tools, no network:
//   node test-sync-vectors.mjs
import { createCipheriv, createDecipheriv, createHash, hkdfSync } from "node:crypto";
import { readFileSync } from "node:fs";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const v = JSON.parse(readFileSync(new URL("../docs/mobile-sync-v2-vectors.json", import.meta.url), "utf8"));
const key = Buffer.from(v.key, "hex");
check(key.length === 16, "the key is 128 bits");
const derive = (info, len) => Buffer.from(hkdfSync("sha256", key, Buffer.from(v.hkdf.salt, "ascii"), Buffer.from(info, "ascii"), len));
check(v.hkdf.salt === "noobify-sync-v2" && v.hkdf.info_id === "noobify-sync-v2-id" && v.hkdf.info_write === "noobify-sync-v2-write" && v.hkdf.info_enc === "noobify-sync-v2-enc", "the salt and info strings are the protocol's");
const id = derive(v.hkdf.info_id, 16).toString("hex");
const write = derive(v.hkdf.info_write, 32).toString("hex");
const aesKey = derive(v.hkdf.info_enc, 32);
check(id === v.id, `id ${id}`);
check(write === v.write_token, "write token");
check(aesKey.toString("hex") === v.aes_key, "AES key");
check(createHash("sha256").update(write, "utf8").digest("hex") === v.write_token_sha256, "the write token's SHA-256, as the relay keeps it");
const aad = `${id}|v:2`;
check(aad === v.aad, "AAD");
const nonce = Buffer.from(v.nonce, "hex");
check(nonce.length === 12, "a 96-bit nonce");
const cipher = createCipheriv("aes-256-gcm", aesKey, nonce);
cipher.setAAD(Buffer.from(aad, "utf8"));
const ct = Buffer.concat([cipher.update(v.plaintext, "utf8"), cipher.final()]);
const tag = cipher.getAuthTag();
check(ct.toString("hex") === v.ciphertext && tag.toString("hex") === v.tag, "ciphertext and tag");
const wire = Buffer.concat([nonce, ct, tag]);
check(wire.toString("hex") === v.wire, "the wire: nonce || ciphertext || tag");
// Opened back from the wire alone.
const got = Buffer.from(v.wire, "hex");
const opener = createDecipheriv("aes-256-gcm", aesKey, got.subarray(0, 12));
opener.setAAD(Buffer.from(aad, "utf8"));
opener.setAuthTag(got.subarray(got.length - 16));
const plain = Buffer.concat([opener.update(got.subarray(12, got.length - 16)), opener.final()]).toString("utf8");
check(plain === v.plaintext, "opened back to the plaintext");
const payload = JSON.parse(plain);
check(payload.v === 2 && Number.isInteger(payload.rev) && Array.isArray(payload.lists) && Array.isArray(payload.liked), "a v:2 payload");
// Another id in the AAD doesn't open.
let refused = false;
try {
  const wrong = createDecipheriv("aes-256-gcm", aesKey, got.subarray(0, 12));
  wrong.setAAD(Buffer.from(`${"0".repeat(32)}|v:2`, "utf8"));
  wrong.setAuthTag(got.subarray(got.length - 16));
  wrong.update(got.subarray(12, got.length - 16));
  wrong.final();
} catch {
  refused = true;
}
check(refused, "sealed for one id, it won't open for another");
check(v.pairing_code === v.key.toUpperCase().match(/.{4}/g).join("-"), "pairing code: 8 groups of 4");
check(v.qr_text === `NOOBIFY:SYNC2:${v.key.toUpperCase()}`, "QR text");
check(!/local:|file:/.test(v.plaintext), "the vector's payload carries no file of the listener's own");

if (failed) {
  console.log(`${failed} failed`);
  process.exit(1);
}
