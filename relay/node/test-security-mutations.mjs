// Security-check mutation verifier for relay/node/.
// Mutates each security check in an isolated temp copy of server.mjs / runtime.mjs
// and proves that test-node-runtime.mjs FAILS when that check is removed.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const relayDir = path.resolve(__dirname, "..");

const MUTATIONS = [
  {
    name: "TRUST_CF_PROXY non-loopback startup guard",
    file: "server.mjs",
    find: "if (trustCfProxy && !isLoopbackHost(host)) {",
    replace: "if (false && trustCfProxy && !isLoopbackHost(host)) {",
  },
  {
    name: "loopback-without-proxy refusal",
    file: "server.mjs",
    find: "if (loopback && !allowLoopbackDirect) {",
    replace: "if (false && loopback && !allowLoopbackDirect) {",
  },
  {
    name: "strip incoming CF-Connecting-IP when TRUST_CF_PROXY is off",
    file: "server.mjs",
    find: 'if (lower === "cf-connecting-ip") continue;',
    replace: 'if (false && lower === "cf-connecting-ip") continue;',
    find2: 'headers.set("CF-Connecting-IP", clientIp);',
    replace2: 'if (!headers.has("CF-Connecting-IP")) headers.set("CF-Connecting-IP", clientIp);',
  },
  {
    name: "CORS/Origin exact allowlist (refuse null/evil origin)",
    file: "server.mjs",
    find: 'const originAllowed = origin !== null && origin !== "null" && allowedOrigins.has(origin);',
    replace: "const originAllowed = true;",
  },
  {
    name: "/metrics tunnel rejection (cf-ray / cf-connecting-ip)",
    file: "server.mjs",
    find: "if (isTunnelRequest(req)) {",
    replace: "if (false && isTunnelRequest(req)) {",
  },
  {
    name: "/metrics Bearer OWNER_SECRET authentication",
    file: "server.mjs",
    find: "if (!isAuthorizedOwner(req, ownerSecret)) {",
    replace: "if (false && !isAuthorizedOwner(req, ownerSecret)) {",
  },
  {
    name: "private 0600 SQLite file permissions",
    file: "runtime.mjs",
    find: "fs.chmodSync(p, 0o600);",
    replace: "fs.chmodSync(p, 0o644);",
  },
  {
    name: "2048-byte WebSocket attachment size limit",
    file: "runtime.mjs",
    find: "if (Buffer.byteLength(json, \"utf8\") > MAX_ATTACHMENT_BYTES) {",
    replace: "if (false && Buffer.byteLength(json, \"utf8\") > MAX_ATTACHMENT_BYTES) {",
  },
  {
    name: "per-DO FIFO ordering gate",
    file: "runtime.mjs",
    find: "if (!this.locked) {",
    replace: "if (true || !this.locked) {",
  },
];

let killed = 0;
let survived = 0;

for (const mut of MUTATIONS) {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-mut-"));
  const tmpNode = path.join(tmpRoot, "node");
  fs.mkdirSync(tmpNode, { recursive: true });
  // Symlink src, wrangler.toml, and node_modules so relative imports resolve identically.
  fs.symlinkSync(path.join(relayDir, "src"), path.join(tmpRoot, "src"));
  fs.symlinkSync(path.join(relayDir, "wrangler.toml"), path.join(tmpRoot, "wrangler.toml"));
  fs.symlinkSync(path.join(__dirname, "node_modules"), path.join(tmpNode, "node_modules"));

  for (const f of ["runtime.mjs", "server.mjs", "test-node-runtime.mjs", "package.json"]) {
    let content = fs.readFileSync(path.join(__dirname, f), "utf8");
    if (f === mut.file) {
      if (!content.includes(mut.find)) {
        console.error(`ERROR: mutation target not found in ${f}: ${mut.name}`);
        process.exit(2);
      }
      content = content.replace(mut.find, mut.replace);
      if (mut.find2) {
        if (!content.includes(mut.find2)) {
          console.error(`ERROR: mutation target2 not found in ${f}: ${mut.name}`);
          process.exit(2);
        }
        content = content.replace(mut.find2, mut.replace2);
      }
    }
    fs.writeFileSync(path.join(tmpNode, f), content, "utf8");
  }

  let failedAsExpected = false;
  try {
    execFileSync(process.execPath, [path.join(tmpNode, "test-node-runtime.mjs")], {
      stdio: "pipe",
      timeout: 30_000,
    });
  } catch {
    failedAsExpected = true;
  } finally {
    fs.rmSync(tmpRoot, { recursive: true, force: true });
  }

  if (failedAsExpected) {
    killed++;
    console.log(`killed   ${mut.name}`);
  } else {
    survived++;
    console.error(`SURVIVED ${mut.name}`);
  }
}

console.log(`\nsecurity-mutations: ${killed}/${MUTATIONS.length} killed, ${survived} survived`);
if (survived > 0) process.exit(1);
