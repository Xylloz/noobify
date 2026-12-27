// scripts/sign-manifest.mjs, run on manifests and keys made up in a folder thrown away:
// what it signs and refuses, and that the manifest src/update.rs is tested with is
// what it writes.
//   node scripts/test-sign-manifest.mjs            (check.sh runs it)
//   node scripts/test-sign-manifest.mjs --write    makes that manifest again
import { createPrivateKey } from "node:crypto";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { publicHex, signManifest, verifyManifest } from "./sign-manifest.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const script = join(here, "sign-manifest.mjs");
const fixture = join(here, "..", "src", "fixtures", "update-manifest-signed.json");
let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) failed++;
};

// The tests' key, from a number anyone can write down (as in src/update.rs): nothing
// real is signed with it. (Ed25519's header for a bare private key, as RFC 8410 has it.)
const keyOf = (n) => createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.alloc(32, n)]), format: "der", type: "pkcs8" });
const testKey = keyOf(7);
const example = {
  version: "9.1.0-beta.2",
  url: "https://downloads.noobify.xyz/v9.1.0-beta.2/Noobify-9.1.0-beta.2-setup.exe",
  sha256: "0123456789ABCDEF".repeat(4),
  notes: "Fünf neue Räume, “faster” search → and 日本語 too.",
  signed: true,
  page: "https://noobify.xyz/",
};
const made = JSON.stringify(signManifest(example, testKey), null, 2) + "\n";
if (process.argv.includes("--write")) writeFileSync(fixture, made);
check(readFileSync(fixture, "utf8").replaceAll("\r", "") === made, "the manifest src/update.rs is tested with is what the script signs");
check(verifyManifest(JSON.parse(made), [publicHex(testKey)]), "what it signs, it finds signed");
check(!verifyManifest(JSON.parse(made), [publicHex(keyOf(8))]), "but not by another key");
for (const [field, other] of [["version", "9.1.0"], ["url", "https://evil.example/x.exe"], ["sha256", "0".repeat(64)], ["notes", ""], ["page", ""], ["signed", false], ["signature", ""]])
  check(!verifyManifest({ ...JSON.parse(made), [field]: other }, [publicHex(testKey)]), `nor with its ${field} changed`);

const work = mkdtempSync(join(tmpdir(), "sign-manifest-"));
try {
  const keys = join(work, "keys.pub");
  const manifest = join(work, "manifest.json");
  const run = (args, env = {}) => {
    const { NOOBIFY_SIGNING_KEY, NOOBIFY_SIGNING_KEY_FILE, ...rest } = process.env;
    return spawnSync(process.execPath, [script, ...args], { env: { ...rest, NOOBIFY_UPDATE_KEYS_FILE: keys, ...env }, encoding: "utf8", windowsHide: true });
  };
  const fresh = () => writeFileSync(manifest, JSON.stringify(example));
  writeFileSync(keys, "# none yet\n");
  fresh();
  check(run(["ready"]).status !== 0 && run(["verify", manifest]).status !== 0, "with no public key: not ready, and nothing passes");

  const secret = join(work, "private.pem");
  const keygen = run(["keygen", secret]);
  const pub = keygen.stdout.trim();
  check(keygen.status === 0 && /^[0-9a-f]{64}$/.test(pub), "keygen prints the public key alone");
  check(process.platform === "win32" || (statSync(secret).mode & 0o777) === 0o600, "and keeps the private one for its owner");
  const pem = readFileSync(secret, "utf8");
  check(!keygen.stdout.includes("PRIVATE") && !keygen.stderr.includes(pem.split("\n")[1]), "which it never says");
  check(run(["keygen", secret]).status !== 0 && readFileSync(secret, "utf8") === pem, "nor writes over");
  const inside = join(here, "never.pem");
  check(run(["keygen", inside]).status !== 0 && !statSync(inside, { throwIfNoEntry: false }), "nor puts in the checkout");

  writeFileSync(keys, `# ours\n${pub}\n`);
  check(run(["ready"]).status === 0, "with a public key: ready");
  check(run(["sign", manifest]).status !== 0, "no private key: nothing is signed");
  check(run(["verify", manifest]).status !== 0, "an unsigned manifest doesn't pass");
  check(run(["sign", manifest], { NOOBIFY_SIGNING_KEY: pem }).status === 0 && run(["verify", manifest]).status === 0, "signed with the key in the environment, it passes");
  fresh();
  check(run(["sign", manifest], { NOOBIFY_SIGNING_KEY_FILE: secret }).status === 0 && run(["verify", manifest]).status === 0, "and with the key's file");
  fresh();
  const wrong = run(["sign", manifest], { NOOBIFY_SIGNING_KEY: testKey.export({ format: "pem", type: "pkcs8" }) });
  check(wrong.status !== 0 && !("signature" in JSON.parse(readFileSync(manifest, "utf8"))), "a private key that isn't the public one's signs nothing");
  const junk = run(["sign", manifest], { NOOBIFY_SIGNING_KEY: "not-a-key-4711" });
  check(junk.status !== 0 && !junk.stderr.includes("4711"), "one that doesn't read is refused, and not repeated");
} finally {
  rmSync(work, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
