// Automated single-rule mutation runner (Blocker 14):
// Copies relay/ into an isolated temp directory, applies each single-rule security/protocol
// mutation one at a time, runs the targeted test file in a subprocess, and expects it to
// FAIL (mutation killed). Leaves the repository completely untouched.
//   nice -n 19 node relay/test-mutations.mjs

import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const RELAY_DIR = fileURLToPath(new URL(".", import.meta.url));
const WORK_DIR = mkdtempSync(join(tmpdir(), "noobify-mut-"));

const MUTATIONS = [
  // 1. Public /join role escalation guard (Blocker 1)
  {
    id: "M01_public_join_role",
    file: "src/public_room.js",
    find: 'let role = "listener";',
    replace: 'let role = body.role || "listener";',
    test: "test-stage-a-security.mjs",
  },
  // 2. Guest steering now (Rule 1)
  {
    id: "M02_guest_steer_now",
    file: "src/public_room.js",
    find: 'const canSetNow = seen.role === "host" || seen.role === "cohost" || (this.tier === "duet" && seen.role === "stranger");',
    replace: "const canSetNow = true;",
    test: "test-rules-coverage.mjs",
  },
  // 3. Guest moderating (Rule 2)
  {
    id: "M03_guest_moderating",
    file: "src/moderation.js",
    find: "if (!isStaff) {\n        ws.send(JSON.stringify({ error: \"forbidden\" }));",
    replace: "if (false) {\n        ws.send(JSON.stringify({ error: \"forbidden\" }));",
    test: "test-rules-coverage.mjs",
  },
  // 4. Co-host promoting (Rule 3)
  {
    id: "M04_cohost_promoting",
    file: "src/moderation.js",
    find: 'if (!isHost || typeof targetId !== "string") {',
    replace: 'if (typeof targetId !== "string") {',
    test: "test-rules-coverage.mjs",
  },
  // 5. Banning the host (Rule 4)
  {
    id: "M05_ban_host",
    file: "src/moderation.js",
    find: 'if (a.role === "host") {\n            ws.send(JSON.stringify({ error: "cannot_ban_host" }));',
    replace: 'if (false) {\n            ws.send(JSON.stringify({ error: "cannot_ban_host" }));',
    test: "test-rules-coverage.mjs",
  },
  // 6. Frame size cap > 8 KB (Rule 5)
  {
    id: "M06_frame_cap",
    file: "src/public_room.js",
    find: 'if (typeof message !== "string" || ENCODER.encode(message).byteLength > MAX_FRAME_BYTES) {',
    replace: 'if (typeof message !== "string") {',
    test: "test-rules-coverage.mjs",
  },
  // 7. 7.6 KB now cap (Rule 6)
  {
    id: "M07_now_7600_cap",
    file: "src/public_room.js",
    find: "if (ENCODER.encode(JSON.stringify({ now })).byteLength > MAX_NOW_BYTES) {",
    replace: "if (false) {",
    test: "test-rules-coverage.mjs",
  },
  // 8. Seat cap at auth (Rule 7)
  {
    id: "M08_seat_cap_at_auth",
    file: "src/public_room.js",
    find: "if (this.authedSockets().length >= this.cap) {\n      ws.send(JSON.stringify({ error: \"room_full\" }));",
    replace: "if (false) {\n      ws.send(JSON.stringify({ error: \"room_full\" }));",
    test: "test-rules-coverage.mjs",
  },
  // 9. Ban check at auth (Rule 8)
  {
    id: "M09_ban_check_at_auth",
    file: "src/public_room.js",
    find: "if (ipHash && (await this.moderation.isHashBanned(this.state.storage, ipHash))) {",
    replace: "if (false) {",
    test: "test-rules-coverage.mjs",
  },
  // 10. Chat & name profanity filter (Rule 9)
  {
    id: "M10_profanity_filter",
    file: "src/moderation.js",
    find: "if (containsBlockedWord(text)) {\n      return { ok: false, error: \"blocked_chat\" };\n    }",
    replace: "if (false) { return { ok: false, error: \"blocked_chat\" }; }",
    test: "test-rules-coverage.mjs",
  },
  // 11. Per-room random salt (Rule 10)
  {
    id: "M11_constant_salt",
    file: "src/moderation.js",
    find: "salt = randomToken(32);",
    replace: 'salt = "constant_salt_value_012345678901";',
    test: "test-rules-coverage.mjs",
  },
  // 12. Reaction token bucket (Rule 11)
  {
    id: "M12_reaction_bucket",
    file: "src/public_room.js",
    find: "if (!this.moderation.allowReaction(seen.id, now, seen)) {",
    replace: "if (false) {",
    test: "test-rules-coverage.mjs",
  },
  // 13. Roster leaking ipHash (Rule 12)
  {
    id: "M13_roster_leak_iphash",
    file: "src/public_room.js",
    find: "role: a.role,\n        ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),",
    replace: "role: a.role,\n        ipHash: a.ipHash,\n        ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),",
    test: "test-rules-coverage.mjs",
  },
  // 14. Matchmaker Origin check (Rule 13)
  {
    id: "M14_matchmaker_origin",
    file: "src/matchmaker.js",
    find: "if (!isAllowedOrigin(request, this.env)) {\n      return jsonResponse({ error: \"origin_not_allowed\" }, 403);",
    replace: "if (false) {\n      return jsonResponse({ error: \"origin_not_allowed\" }, 403);",
    test: "test-rules-coverage.mjs",
  },
  // 15. Restore partner after failed duet mint (Rule 14)
  {
    id: "M15_restore_failed_mint",
    file: "src/matchmaker.js",
    find: "if (!this.cancelledInFlight.has(partner.queueToken)) {\n            this.queue.unshift(partner);\n          }",
    replace: "if (false) { this.queue.unshift(partner); }",
    test: "test-rules-coverage.mjs",
  },
  // 16. Pseudonym nonce check (Rule 15)
  {
    id: "M16_pseudonym_nonce",
    file: "src/pseudonym.js",
    find: 'if (proof.nonce !== ch.nonce) return { ok: false, error: "nonce_mismatch" };',
    replace: "if (false) return { ok: false, error: \"nonce_mismatch\" };",
    test: "test-rules-coverage.mjs",
  },
  // 17. House Radio owner approval gate (Rule 16)
  {
    id: "M17_radio_owner_approval",
    file: "src/house_radio.js",
    find: "if (!this.approved || !check.ok) {",
    replace: "if (!check.ok) {",
    test: "test-rules-coverage.mjs",
  },
  // 18. Ticket expiry check in handleAuth (Rule 17)
  {
    id: "M18_ticket_expiry",
    file: "src/public_room.js",
    find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {",
    replace: "if (!rec || !deleted || rec.room !== this.door) {",
    test: "test-rules-coverage.mjs",
  },
  // 19. Ticket room binding check in handleAuth (Rule 18)
  {
    id: "M19_ticket_room_check",
    file: "src/public_room.js",
    find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {",
    replace: "if (!rec || !deleted || now > rec.exp) {",
    test: "test-rules-coverage.mjs",
  },
  // 20. Empty/short secret fail-closed gate (Rule 19)
  {
    id: "M20_empty_secret",
    file: "src/auth_utils.js",
    find: 'if (typeof env.DIRECTORY_SECRET !== "string" || env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) {',
    replace: "if (false) {",
    test: "test-rules-coverage.mjs",
  },
  // 21. Art URL allowlist (Blocker 11)
  {
    id: "M21_art_allowlist",
    file: "src/public_room.js",
    find: "if (!ALLOWED_ART_HOSTS.has(u.hostname.toLowerCase())) return null;",
    replace: "if (false) return null;",
    test: "test-stage-b-abuse.mjs",
  },
  // 22. Per-IP pending socket cap (Blocker 9)
  {
    id: "M22_per_ip_pending_cap",
    file: "src/public_room.js",
    find: "if (sameIpPending >= MAX_UNAUTH_PER_IP) {",
    replace: "if (false) {",
    test: "test-stage-b-abuse.mjs",
  },
  // 23. Chunked 128-key ticket delete (Blocker 9)
  {
    id: "M23_chunked_ticket_delete",
    file: "src/public_room.js",
    find: "await deleteKeysInChunks(this.state.storage, expired, 128);",
    replace: "await this.state.storage.delete(expired);",
    test: "test-stage-b-abuse.mjs",
  },
  // 24. Relay-wide chat kill switch fail-closed (Blocker 5)
  {
    id: "M24_chat_kill_fail_closed",
    file: "src/public_room.js",
    find: "return false; // fail closed on any error",
    replace: "return true; // fail open",
    test: "test-stage-a-security.mjs",
  },
];

let killed = 0;
let survived = 0;
let applyFailed = 0;

try {
  cpSync(RELAY_DIR, WORK_DIR, { recursive: true });

  for (const m of MUTATIONS) {
    const targetPath = join(WORK_DIR, m.file);
    const orig = readFileSync(targetPath, "utf8").replace(/\r\n/g, "\n");
    if (!orig.includes(m.find)) {
      console.error(`ERR  ${m.id}: pattern not found in ${m.file}`);
      applyFailed++;
      continue;
    }
    const mutated = orig.replace(m.find, m.replace);
    writeFileSync(targetPath, mutated, "utf8");
    const res = spawnSync(process.execPath, [join(WORK_DIR, m.test)], {
      encoding: "utf8",
      timeout: 15_000,
    });
    writeFileSync(targetPath, orig, "utf8");

    if (res.status !== 0) {
      killed++;
      console.log(`ok   KILLED   ${m.id} (${m.test})`);
    } else {
      survived++;
      console.error(`FAIL SURVIVED ${m.id} (${m.test})`);
    }
  }
} finally {
  rmSync(WORK_DIR, { recursive: true, force: true });
}

console.log(`\nmutations: ${killed}/${MUTATIONS.length} killed, ${survived} survived, ${applyFailed} errors`);
if (survived > 0 || applyFailed > 0) process.exit(1);
