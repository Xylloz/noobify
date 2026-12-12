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

// 1. relay/wrangler.toml has a real non-zero SYNC KV namespace id (distinct from PLAYLISTS).
check(
  rawToml.includes('binding = "SYNC"') && !rawToml.includes('id = "00000000000000000000000000000000"'),
  "D1: wrangler.toml has provisioned non-zero SYNC KV id"
);

// 2. checkWranglerToml accepts the current wrangler.toml.
const res = checkWranglerToml(rawToml);
check(res.ok && res.errors.length === 0, "D1: checkWranglerToml accepts provisioned wrangler.toml");

// 3. CLI exits 0 on relay/wrangler.toml.
const liveOut = execFileSync(process.execPath, [scriptPath], { encoding: "utf8", windowsHide: true });
check(liveOut.includes("PREFLIGHT OK"), "D1: CLI exits 0 on provisioned relay/wrangler.toml");

// 4. checkWranglerToml and CLI refuse an all-zero SYNC placeholder (with CRLF normalized).
const dir = mkdtempSync(join(tmpdir(), "noobify-preflight-"));
try {
  const brokenPath = join(dir, "wrangler.toml");
  const brokenToml = rawToml.replace(
    /binding = "SYNC"\nid = "[0-9a-f]+"/,
    'binding = "SYNC"\nid = "00000000000000000000000000000000"'
  ).replace(/\n/g, "\r\n");
  const brokenRes = checkWranglerToml(brokenToml);
  check(!brokenRes.ok && brokenRes.errors.some((e) => e.includes("SYNC")), "D1: checkWranglerToml refuses all-zero SYNC id");
  writeFileSync(brokenPath, brokenToml, "utf8");
  let cliFailed = false;
  try {
    execFileSync(process.execPath, [scriptPath, brokenPath], { stdio: "pipe", windowsHide: true });
  } catch (err) {
    cliFailed = err.status === 1 && String(err.stderr || "").includes("SYNC");
  }
  check(cliFailed, "D1: CLI exits 1 on all-zero SYNC id (CRLF normalized)");
} finally {
  rmSync(dir, { recursive: true, force: true });
}

if (failed) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("all ok");
