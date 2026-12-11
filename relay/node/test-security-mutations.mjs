// Security-check mutation verifier for relay/node/.
// Mutates each security & reliability check in an isolated temp copy of server.mjs / runtime.mjs
// and proves that test-node-runtime.mjs or test-audit-r1.mjs FAILS when that check is removed.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const relayDir = path.resolve(__dirname, "..");

const MUTATIONS = [
  // Original 9 security checks
  {
    name: "TRUST_CF_PROXY non-loopback startup guard",
    file: "server.mjs",
    suite: "test-node-runtime.mjs",
    find: "if (trustCfProxy && !isLoopbackHost(host)) {",
    replace: "if (false && trustCfProxy && !isLoopbackHost(host)) {",
  },
  {
    name: "loopback-without-proxy refusal",
    file: "server.mjs",
    suite: "test-node-runtime.mjs",
    find: "if (loopback && !allowLoopbackDirect) {",
    replace: "if (false && loopback && !allowLoopbackDirect) {",
  },
  {
    name: "strip incoming CF-Connecting-IP when TRUST_CF_PROXY is off",
    file: "server.mjs",
    suite: "test-node-runtime.mjs",
    find: 'if (lower === "cf-connecting-ip") continue;',
    replace: 'if (false && lower === "cf-connecting-ip") continue;',
    find2: 'headers.set("CF-Connecting-IP", clientIp);',
    replace2: 'if (!headers.has("CF-Connecting-IP")) headers.set("CF-Connecting-IP", clientIp);',
  },
  {
    name: "CORS/Origin exact allowlist (refuse null/evil origin)",
    file: "server.mjs",
    suite: "test-node-runtime.mjs",
    find: 'const originAllowed = origin !== null && origin !== "null" && allowedOrigins.has(origin);',
    replace: "const originAllowed = true;",
  },
  {
    name: "/metrics tunnel rejection (cf-ray / cf-connecting-ip)",
    file: "server.mjs",
    suite: "test-node-runtime.mjs",
    find: "if (isTunnelRequest(req)) {",
    replace: "if (false && isTunnelRequest(req)) {",
  },
  {
    name: "/metrics Bearer OWNER_SECRET authentication",
    file: "server.mjs",
    suite: "test-node-runtime.mjs",
    find: "if (!isAuthorizedOwner(req, ownerSecret)) {",
    replace: "if (false && !isAuthorizedOwner(req, ownerSecret)) {",
  },
  {
    name: "private 0600 SQLite file permissions",
    file: "runtime.mjs",
    suite: "test-node-runtime.mjs",
    find: "fs.chmodSync(p, 0o600);",
    replace: "fs.chmodSync(p, 0o644);",
  },
  {
    name: "2048-byte WebSocket attachment size limit",
    file: "runtime.mjs",
    suite: "test-node-runtime.mjs",
    find: 'if (Buffer.byteLength(json, "utf8") > MAX_ATTACHMENT_BYTES) {',
    replace: 'if (false && Buffer.byteLength(json, "utf8") > MAX_ATTACHMENT_BYTES) {',
  },
  {
    name: "per-DO FIFO ordering gate",
    file: "runtime.mjs",
    suite: "test-node-runtime.mjs",
    find: "if (!this.locked) {",
    replace: "if (true || !this.locked) {",
  },
  // Round 1 audit protections (T1-T5, A2-A5)
  {
    name: "T1 per-event lock ownership (no double release on parallel cross-DO calls)",
    file: "runtime.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=T1"],
    find: "if (ev.held) {\n      ev.held = false;\n      this.release();\n    }",
    replace: "ev.held = false; this.release();",
  },
  {
    name: "T2 upgrade socket error listener before await",
    file: "server.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=T2"],
    find: 'socket.on("error", () => {',
    replace: 'socket.on("never_fired_error_event", () => {',
  },
  {
    name: "T3 PRAGMA secure_delete=ON on SQLite databases",
    file: "runtime.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=T3"],
    find: 'db.exec("PRAGMA secure_delete = ON;");',
    replace: 'db.exec("PRAGMA secure_delete = OFF;");',
  },
  {
    name: "T4 retain alarm row and retry on handler throw",
    file: "runtime.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=T4"],
    find: "const backoff = Math.min(60_000, this._retryBaseMs * (2 ** Math.min(failCount - 1, 6)));\n        this._scheduleDelay(ns, objId, backoff);",
    replace: "this._stmtDel.run(ns, objId);",
  },
  {
    name: "T5 validate WebSocket upgrade headers before DO dispatch",
    file: "server.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=T5"],
    find: "if (!isValidWsUpgradeRequest(req)) {",
    replace: "if (false && !isValidWsUpgradeRequest(req)) {",
  },
  {
    name: "A2 serve only v0.6.0 public routes (404 legacy routes)",
    file: "server.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=T5"],
    find: "if (!isV060PublicRoute(pathname)) {",
    replace: "if (false && !isV060PublicRoute(pathname)) {",
  },
  {
    name: "A3 full rate limiter never evicts active blocked limits",
    file: "runtime.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=A3"],
    find: "if (oldestUnblocked === undefined) {\n          return { success: false };\n        }",
    replace: "if (oldestUnblocked === undefined) { this._blocked.delete(this._blocked.keys().next().value); }",
  },
  {
    name: "A4 global outbound message byte budget",
    file: "runtime.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=A4"],
    find: "if (this._globalBudget && this._globalBudget.currentBytes() + payloadBytes > this._globalBudget.maxTotalBytes) {",
    replace: "if (false && this._globalBudget && this._globalBudget.currentBytes() + payloadBytes > this._globalBudget.maxTotalBytes) {",
  },
  {
    name: "A5 require explicit DATA_DIR",
    file: "server.mjs",
    suite: "test-audit-r1.mjs",
    args: ["--only=A5"],
    find: "if (!dataDir) {",
    replace: "if (false && !dataDir) {",
  },
  // Round 2 audit protections (R2-1, R2-2, R2-3, B1, B2, B3)
  {
    name: "R2-1 evict oldest unblocked key at limiter cap",
    file: "runtime.mjs",
    suite: "test-audit-r2.mjs",
    args: ["--only=R2-1-limiter"],
    find: "const oldestUnblocked = this._unblocked.keys().next().value;",
    replace: "const oldestUnblocked = undefined;",
  },
  {
    name: "R2-2 DO reset guard requires gate.inFlight === 1",
    file: "runtime.mjs",
    suite: "test-audit-r2.mjs",
    args: ["--only=R2-2"],
    find: "if (this.openSocketCount === 0 && this.gate.inFlight === 1 && this._onPoisoned) {",
    replace: "if (this.openSocketCount === 0 && this._onPoisoned) {",
  },
  {
    name: "R2-3 non-blocking busy_timeout=0 WAL checkpoint",
    file: "runtime.mjs",
    suite: "test-audit-r2.mjs",
    args: ["--only=R2-3"],
    find: '      db.exec("PRAGMA busy_timeout = 0;");',
    replace: '      db.exec("PRAGMA busy_timeout = 5000;");',
  },
  {
    name: "B1 reschedule due alarm in _executeAlarm finally",
    file: "runtime.mjs",
    suite: "test-audit-r2.mjs",
    args: ["--only=B1"],
    find: "if (!this._closed && !this._timers.has(k)) {",
    replace: "if (false && !this._closed && !this._timers.has(k)) {",
  },
  {
    name: "B2 global outbound budget evicts largest slow socket",
    file: "runtime.mjs",
    suite: "test-audit-r2.mjs",
    args: ["--only=B2"],
    find: 'if (typeof this._globalBudget.evictLargest === "function") {',
    replace: 'if (false && typeof this._globalBudget.evictLargest === "function") {',
  },
  {
    name: "B3 parse req.url with fixed dummy host (ignore Host header)",
    file: "server.mjs",
    suite: "test-audit-r2.mjs",
    args: ["--only=B3-B5"],
    find: 'const parsed = new URL(req.url || "/", "http://relay.local");',
    replace: 'const parsed = new URL(req.url || "/", `http://${req.headers.host || "127.0.0.1"}`);',
  },
  // Round 3 audit protections (R3-1, R3-2, A1, A2, A4, A5, A6 + Answer 6 gaps)
  {
    name: "R3-1 break sweepMap at first unexpired entry (O(1) at 50k keys)",
    file: "runtime.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=R3-1"],
    find: "if (now < v.resetAt) break; // Maps are ordered by resetAt ascending (R3-1).",
    replace: "if (now < v.resetAt) continue;",
  },
  {
    name: "R3-2 start kvDirtyForTruncate true on boot",
    file: "runtime.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=R3-2"],
    find: "let kvDirtyForTruncate = true;",
    replace: "let kvDirtyForTruncate = false;",
  },
  {
    name: "R3-2 restore busy_timeout = 5000 after non-blocking checkpoint",
    file: "runtime.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=R3-2"],
    find: '  } finally {\n    db.exec("PRAGMA busy_timeout = 5000;");',
    replace: '  } finally {\n    db.exec("PRAGMA busy_timeout = 0;");',
  },
  {
    name: "A1 early 429 includes exact CORS + Connection: close",
    file: "server.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=A1"],
    find: 'const early429Headers = originAllowed\n        ? { connection: "close", "access-control-allow-origin": origin, vary: "Origin" }\n        : { connection: "close" };',
    replace: "const early429Headers = {};",
  },
  {
    name: "A1 IPv6 /48 pre-check before worker dispatch",
    file: "server.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=A1"],
    find: "if (p48Key !== ipKey && lim.isBlocked({ key: `p48:${p48Key}` })) return true;",
    replace: "if (false && p48Key !== ipKey && lim.isBlocked({ key: `p48:${p48Key}` })) return true;",
  },
  {
    name: "A2 evict largest slow socket including sender when sender is biggest hog",
    file: "runtime.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=A2"],
    find: "const freed = this._globalBudget.evictLargest(null);",
    replace: "const freed = this._globalBudget.evictLargest(this);",
  },
  {
    name: "A4 prune alarm _gen map on deleteAlarm",
    file: "runtime.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=A4-A5"],
    find: "this._gen.delete(k); // A4: prune _gen when alarm is deleted",
    replace: "// _gen not pruned",
  },
  {
    name: "A5 enforce >=100ms floor when alarm handler re-arms itself",
    file: "runtime.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=A4-A5"],
    find: "if (this._running.has(this._key(ns, objId))) {\n      delay = Math.max(100, delay);\n    }",
    replace: "if (false && this._running.has(this._key(ns, objId))) { delay = Math.max(100, delay); }",
  },
  {
    name: "A6 rate-limit busy WAL checkpoint warning and state data still on disk",
    file: "runtime.mjs",
    suite: "test-audit-r3.mjs",
    args: ["--only=A6-A3"],
    find: "if (erasureStats[cKey] >= 2 && (lastBusyLogAt === 0 || now - lastBusyLogAt >= 60_000)) {",
    replace: "if (erasureStats[cKey] >= 2) {",
  },
  // === Round 2 B4 + direct* DO checks + idle salt alarm mutations ===
  {
    name: "B4 subtract closed socket pending immediately on eviction (no closed-address shielding)",
    file: "runtime.mjs",
    suite: "test-round2-b4.mjs",
    find: "  _subtractSocketPending(ws) {\n    const prev = this._socketPending.get(ws) || 0;\n    if (prev <= 0) return 0;",
    replace: "  _subtractSocketPending(ws) {\n    return 0;\n    const prev = this._socketPending.get(ws) || 0;",
  },
  {
    name: "B4 per-IP cap only evicts high-pending sockets (spares 0-pending NAT bystanders)",
    file: "runtime.mjs",
    suite: "test-round2-b4.mjs",
    find: "          if (cnt > HIGH_SOCKET_PENDING) high.push([s, cnt]);",
    replace: "          high.push([s, cnt]);",
  },
  {
    name: "B4 room overflow ranks open sockets by per-socket pending",
    file: "runtime.mjs",
    suite: "test-round2-b4.mjs",
    find: "        if (s.readyState !== 3 && cnt > worstWsCount) {",
    replace: "        if (false && s.readyState !== 3 && cnt > worstWsCount) {",
  },
  {
    name: "R2-1 directGetLiveSalts pulls alarm forward to 2-min salt idle_at",
    file: "../src/directory.js",
    suite: "test-speed-paths.mjs",
    find: "      (saltIdleAt !== null && saltIdleAt + 1 < this._nextAlarmAt)",
    replace: "      false",
  },
  {
    name: "R2-2 directEnqueue enforces Origin allowlist",
    file: "../src/matchmaker.js",
    suite: "test-speed-paths.mjs",
    find: "  async directEnqueue(request, parsed) {\n    const now = Date.now();\n    this.pruneMemory(now);\n    if (!isAllowedOrigin(request, this.env)) {",
    replace: "  async directEnqueue(request, parsed) {\n    const now = Date.now();\n    this.pruneMemory(now);\n    if (false) {",
  },
  {
    name: "R2-2 directInitDuetPair enforces filterName blocked_name check",
    file: "../src/public_room.js",
    suite: "test-speed-paths.mjs",
    find: '    if (!checkA.ok || !checkB.ok) {\n      return { ok: false, status: 400, error: "blocked_name" };',
    replace: '    if (false) {\n      return { ok: false, status: 400, error: "blocked_name" };',
  },
  {
    name: "R2-2 directStoreMatchReceipts enforces 409 salt_expired",
    file: "../src/directory.js",
    suite: "test-speed-paths.mjs",
    find: '        if (!saltRow) {\n          return { ok: false, status: 409, error: "salt_expired" };',
    replace: '        if (false) {\n          return { ok: false, status: 409, error: "salt_expired" };',
  },
  {
    name: "R2-2 directCheckBlockedPairs enforces 140-char pair_key size cap",
    file: "../src/directory.js",
    suite: "test-speed-paths.mjs",
    find: '      ? pairKeys.filter((k) => typeof k === "string" && k.length > 0 && k.length <= 140)',
    replace: '      ? pairKeys.filter((k) => typeof k === "string" && k.length > 0)',
  },
];

let killed = 0;
let survived = 0;

for (const mut of MUTATIONS) {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-mut-"));
  const tmpNode = path.join(tmpRoot, "node");
  fs.mkdirSync(tmpNode, { recursive: true });
  if (mut.file.startsWith("../src/")) {
    const tmpSrc = path.join(tmpRoot, "src");
    fs.cpSync(path.join(relayDir, "src"), tmpSrc, { recursive: true });
    const relSrc = mut.file.slice("../src/".length);
    const srcTarget = path.join(tmpSrc, relSrc);
    let content = fs.readFileSync(srcTarget, "utf8");
    if (!content.includes(mut.find)) {
      console.error(`ERROR: mutation target not found in ${mut.file}: ${mut.name}`);
      process.exit(2);
    }
    content = content.replace(mut.find, mut.replace);
    fs.writeFileSync(srcTarget, content, "utf8");
  } else {
    fs.symlinkSync(path.join(relayDir, "src"), path.join(tmpRoot, "src"));
  }
  fs.symlinkSync(path.join(relayDir, "wrangler.toml"), path.join(tmpRoot, "wrangler.toml"));
  fs.symlinkSync(path.join(__dirname, "node_modules"), path.join(tmpNode, "node_modules"));
  fs.symlinkSync(path.join(__dirname, "deploy"), path.join(tmpNode, "deploy"));

  for (const f of ["runtime.mjs", "server.mjs", "test-node-runtime.mjs", "test-audit-r1.mjs", "test-audit-r2.mjs", "test-audit-r3.mjs", "test-round2-b4.mjs", "test-speed-paths.mjs", "package.json"]) {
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
    execFileSync(process.execPath, [path.join(tmpNode, mut.suite), ...(mut.args || [])], {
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
