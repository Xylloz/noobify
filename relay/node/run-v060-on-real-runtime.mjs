// Runs all 16 harness-backed v0.6.0 test suites (476 checks) UNMODIFIED against
// the REAL relay/node/runtime.mjs (real node:sqlite, real AlarmScheduler, real ObjectGate).

import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const relayDir = path.resolve(__dirname, "..");
const hookPath = path.join(__dirname, "redirect-harness-hook.mjs");

const SUITES = [
  "test-directory.mjs",
  "test-fuzz.mjs",
  "test-matchmaker.mjs",
  "test-moderation.mjs",
  "test-pseudonym.mjs",
  "test-public-room.mjs",
  "test-r2-attacks.mjs",
  "test-r3-attacks.mjs",
  "test-r3-coverage.mjs",
  "test-r4-attacks.mjs",
  "test-r4-goals-and-coverage.mjs",
  "test-r5-attacks.mjs",
  "test-rules-coverage.mjs",
  "test-scale.mjs",
  "test-stage-a-security.mjs",
  "test-stage-b-abuse.mjs",
];

let totalPassed = 0;
let totalFailed = 0;
let suiteFailures = 0;

for (const file of SUITES) {
  const fullPath = path.join(relayDir, file);
  try {
    const out = execFileSync(process.execPath, ["--import", hookPath, fullPath], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 60_000,
      windowsHide: true,
    });
    const last = out.trim().split("\n").at(-1) || "";
    const m = /(\d+)\s+passed,\s+(\d+)\s+failed/.exec(last);
    const p = m ? Number(m[1]) : 0;
    const f = m ? Number(m[2]) : 0;
    totalPassed += p;
    totalFailed += f;
    console.log(`ok   ${file.padEnd(32)} -> ${last}`);
  } catch (err) {
    suiteFailures++;
    const stderr = (err.stderr || err.stdout || err.message || "").toString().trim().split("\n").slice(-5).join(" | ");
    console.error(`FAIL ${file.padEnd(32)} -> ${stderr}`);
  }
}

console.log(`\nreal-runtime-v060: ${totalPassed} passed, ${totalFailed} failed, ${suiteFailures} suite failures across ${SUITES.length} files`);
if (totalFailed > 0 || suiteFailures > 0) process.exit(1);
