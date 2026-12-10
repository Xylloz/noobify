// The other side of src/sync.rs's cross-language round trip: given a pairing key and a
// library Rust sealed under a random nonce (as JSON on stdin), it works out the keys
// with Node's own crypto, opens Rust's library, and seals one of its own under a fresh
// random nonce, for Rust to open (as JSON on stdout). Run by `cargo test`, not by hand:
//   echo '{"key":"…","wire":"…","plaintext":"…"}' | node sync-peer.mjs
import { createCipheriv, createDecipheriv, hkdfSync, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";

const asked = JSON.parse(readFileSync(0, "utf8"));
const key = Buffer.from(asked.key, "hex");
if (key.length !== 16) throw new Error("a pairing key is 16 bytes");
const derive = (info, len) => Buffer.from(hkdfSync("sha256", key, Buffer.from("noobify-sync-v2", "ascii"), Buffer.from(info, "ascii"), len));
const id = derive("noobify-sync-v2-id", 16).toString("hex");
const aesKey = derive("noobify-sync-v2-enc", 32);
const aad = Buffer.from(`${id}|v:2`, "utf8");

let opened = null;
try {
  const wire = Buffer.from(asked.wire, "hex");
  const d = createDecipheriv("aes-256-gcm", aesKey, wire.subarray(0, 12));
  d.setAAD(aad);
  d.setAuthTag(wire.subarray(wire.length - 16));
  opened = Buffer.concat([d.update(wire.subarray(12, wire.length - 16)), d.final()]).toString("utf8");
} catch {
  opened = null;
}

const nonce = randomBytes(12);
const c = createCipheriv("aes-256-gcm", aesKey, nonce);
c.setAAD(aad);
const sealed = Buffer.concat([nonce, c.update(asked.plaintext, "utf8"), c.final(), c.getAuthTag()]);

process.stdout.write(JSON.stringify({ id, write_token: derive("noobify-sync-v2-write", 32).toString("hex"), aes_key: aesKey.toString("hex"), opened, wire: sealed.toString("hex") }));
