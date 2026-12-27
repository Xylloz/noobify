// Signs the update manifests a release puts out (scripts/release-manifests.py and
// release.sh write them), so that a copy of noobify takes an update only from whoever
// holds the private key, wherever the manifest and the setup program came from
// (`verified` in src/update.rs checks what this writes). Needs node alone; asks the
// network nothing.
//
//   node scripts/sign-manifest.mjs keygen <file>      once, on a computer you trust: makes
//        the private key in <file>, outside this checkout and readable by you alone, and
//        prints the public one. The public one goes into assets/update-key.pub, and is
//        committed. The private one goes where releases are made from, and nowhere else:
//        the NOOBIFY_SIGNING_KEY secret of the `release` environment on GitHub, and a
//        copy kept offline. Lost, no copy already out there can be updated any more.
//   node scripts/sign-manifest.mjs sign <manifest.json>...     adds each its signature
//   node scripts/sign-manifest.mjs verify <manifest.json>...   checks them, needing no
//        private key
//   node scripts/sign-manifest.mjs ready              whether there is a public key yet
//
// The private key (PEM) is read from NOOBIFY_SIGNING_KEY, or from the file
// NOOBIFY_SIGNING_KEY_FILE names. It is never printed, and never taken from the
// command line, where other programs could read it.
//
// To move to another key: put its public half on a second line, and release that,
// signed with the old one; from the version after, sign with the new one.
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign as signWith, verify as verifyWith } from "node:crypto";
import { existsSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, relative, resolve, isAbsolute, basename, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const KEYS = process.env.NOOBIFY_UPDATE_KEYS_FILE || join(root, "assets", "update-key.pub");

/** What is signed: every field a copy of noobify goes by, each with its length in
 * front, so no two manifests are ever the same bytes. (`signed_bytes` in src/update.rs
 * writes the same.) */
export function signedBytes(m) {
  const parts = [m.version, m.url, String(m.sha256 ?? "").toLowerCase(), m.notes, m.page, m.signed === true ? "1" : "0"];
  return Buffer.from("noobify update manifest 1\n" + parts.map((p) => `${Buffer.byteLength(String(p ?? ""))}:${p ?? ""}\n`).join(""));
}

/** The public keys in a key file: its lines of 64 hex digits. */
export function publicKeys(text) {
  return text.split("\n").map((l) => l.trim()).filter((l) => /^[0-9a-f]{64}$/i.test(l));
}

// (Ed25519's own header for a bare key, as RFC 8410 has it.)
const fromHex = (hex) => createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), Buffer.from(hex, "hex")]), format: "der", type: "spki" });
export const publicHex = (key) => createPublicKey(key).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");

export const signManifest = (m, key) => ({ ...m, signature: signWith(null, signedBytes(m), key).toString("hex") });

export const verifyManifest = (m, keys) =>
  /^[0-9a-f]{128}$/i.test(m.signature ?? "") && keys.some((k) => verifyWith(null, signedBytes(m), fromHex(k), Buffer.from(m.signature, "hex")));

function stop(why) {
  console.error(`sign-manifest: ${why}`);
  process.exit(1);
}

function main([what, ...files]) {
  const keys = existsSync(KEYS) ? publicKeys(readFileSync(KEYS, "utf8")) : [];
  const read = (file) => {
    try {
      return JSON.parse(readFileSync(file, "utf8"));
    } catch (e) {
      stop(`${file} couldn't be read: ${e.message}`);
    }
  };
  const NO_KEY = "assets/update-key.pub has no key in it: make one first (node scripts/sign-manifest.mjs keygen <file>)";
  if (what === "ready") {
    if (!keys.length) stop(NO_KEY);
    return;
  }
  if (what === "keygen") {
    const [file] = files;
    if (!file) stop("keygen needs the file to put the private key in");
    if (!existsSync(dirname(resolve(file)))) stop(`there is no folder ${dirname(resolve(file))}`);
    const at = join(realpathSync(dirname(resolve(file))), basename(file));
    const within = relative(realpathSync(root), at);
    if (!within.startsWith("..") && !isAbsolute(within)) stop("the private key is never put in this checkout: name a file somewhere else");
    const { privateKey } = generateKeyPairSync("ed25519");
    try {
      // (Never over a key that is there already.)
      writeFileSync(at, privateKey.export({ format: "pem", type: "pkcs8" }), { mode: 0o600, flag: "wx" });
    } catch (e) {
      stop(`the key couldn't be written: ${e.message}`);
    }
    console.log(publicHex(privateKey));
    console.error("sign-manifest: the line above is the public key: put it in assets/update-key.pub and commit it. Keep the file you named private.");
    return;
  }
  if (!["sign", "verify"].includes(what) || !files.length) stop("one of: keygen <file>, sign <manifest.json>..., verify <manifest.json>..., ready");
  if (!keys.length) stop(NO_KEY);
  if (what === "sign") {
    let pem = process.env.NOOBIFY_SIGNING_KEY;
    if (!pem && process.env.NOOBIFY_SIGNING_KEY_FILE) {
      try {
        pem = readFileSync(process.env.NOOBIFY_SIGNING_KEY_FILE, "utf8");
      } catch {
        stop("the file NOOBIFY_SIGNING_KEY_FILE names couldn't be read");
      }
    }
    if (!pem) stop("no private key: set NOOBIFY_SIGNING_KEY, or NOOBIFY_SIGNING_KEY_FILE to its file");
    let key;
    try {
      key = createPrivateKey(pem);
    } catch {
      stop("NOOBIFY_SIGNING_KEY is not a private key"); // (Nothing of what it was is said.)
    }
    if (key.asymmetricKeyType !== "ed25519") stop("the private key is not an Ed25519 one");
    if (!keys.includes(publicHex(key))) stop("the private key is not one of those in assets/update-key.pub: copies of noobify would refuse what it signs");
    for (const file of files) writeFileSync(file, JSON.stringify(signManifest(read(file), key), null, 2) + "\n");
  }
  for (const file of files) {
    if (!verifyManifest(read(file), keys)) stop(`${file} is not signed by a key in assets/update-key.pub`);
    console.log(`${file}: signed`);
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) main(process.argv.slice(2));
