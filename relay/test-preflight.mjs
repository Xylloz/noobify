// Tests for relay/preflight-deploy.mjs (D1).
//   node relay/test-preflight.mjs

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { checkWranglerToml } from "./preflight-deploy.mjs";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const scriptPath = fileURLToPath(new URL("./preflight-deploy.mjs", import.meta.url));
const tomlPath = fileURLToPath(new URL("./wrangler.toml", import.meta.url));
const rawToml = readFileSync(tomlPath, "utf8").replace(/\r\n/g, "\n");

// 1. Placeholder is still present in relay/wrangler.toml.
check(rawToml.includes('binding = "SYNC"') && rawToml.includes('id = "00000000000000000000000000000000"'), "D1: wrangler.toml keeps all-zero SYNC placeholder");

// 2. checkWranglerToml refuses the current wrangler.toml.
const res = checkWranglerToml(rawToml);
check(!res.ok && res.errors.some((e) => e.includes("SYNC")), "D1: checkWranglerToml refuses all-zero SYNC id");

// 3. CLI exits non-zero on relay/wrangler.toml.
let cliFailed = false;
try {
  execFileSync(process.execPath, [scriptPath], { stdio: "pipe" });
} catch (err) {
  cliFailed = err.status === 1 && String(err.stderr || "").includes("SYNC");
}
check(cliFailed, "D1: CLI exits 1 on relay/wrangler.toml with all-zero SYNC id");

// 4. CLI exits 0 when SYNC id is a real non-zero id (and normalizes CRLF).
const dir = mkdtempSync(join(tmpdir(), "noobify-preflight-"));
try {
  const fixedPath = join(dir, "wrangler.toml");
  const fixedToml = rawToml.replace('id = "00000000000000000000000000000000"', 'id = "a1b2c3d4e5f60718293a4b5c6d7e8f90"').replace(/\n/g, "\r\n");
  writeFileSync(fixedPath, fixedToml, "utf8");
  const out = execFileSync(process.execPath, [scriptPath, fixedPath], { encoding: "utf8" });
  check(out.includes("PREFLIGHT OK"), "D1: CLI exits 0 when SYNC id is non-zero (CRLF normalized)");
} finally {
  rmSync(dir, { recursive: true, force: true });
}

if (failed) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("all ok");
