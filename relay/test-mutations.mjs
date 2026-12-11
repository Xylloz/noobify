// Comprehensive single-rule mutation runner (Blocker 11):
// Tests ALL 87 security rules across all 7 v0.6.0 source files (every signature check,
// role gate, cap, limit, filter, expiry, erase, and fail-closed branch — NOT a subset).
// Runs in isolated temp directories (never mutates the working tree) and reports all survivors.
//   nice -n 19 node relay/test-mutations.mjs

import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const RELAY_DIR = fileURLToPath(new URL(".", import.meta.url));
const CONCURRENCY = 4;

const MUTATIONS = [
  // === auth_utils.js (R01..R08) ===
  { id: "R01_verifyInternalAuth_short_secret", file: "src/auth_utils.js", find: 'if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return false;', replace: "if (false) return false;", test: "test-rules-coverage.mjs" },
  { id: "R02_verifyInternalAuth_ts_window", file: "src/auth_utils.js", find: "if (!Number.isFinite(ts) || Math.abs(now - ts) > 30_000) return false;", replace: "if (false) return false;", test: "test-directory.mjs" },
  { id: "R03_verifyInternalAuth_mac_equal", file: "src/auth_utils.js", find: "return constantTimeEqual(mac, expected);", replace: "return true;", test: "test-directory.mjs" },
  { id: "R04_verifySignedPayload_mac_equal", file: "src/auth_utils.js", find: "if (!constantTimeEqual(mac, expected)) return null;", replace: "if (false) return null;", test: "test-rules-coverage.mjs" },
  { id: "R05_checkV060Ready_bindings", file: "src/auth_utils.js", find: "if (!env.PUBLIC_ROOMS || !env.DIRECTORY || !env.MATCHMAKER) {", replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R06_checkV060Ready_secret", file: "src/auth_utils.js", find: 'if (typeof env.DIRECTORY_SECRET !== "string" || env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R07_checkV060Ready_same_secret", file: "src/auth_utils.js", find: 'if (typeof env.OWNER_SECRET === "string" && env.OWNER_SECRET.length > 0 && constantTimeEqual(env.OWNER_SECRET, env.DIRECTORY_SECRET)) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R08_readJsonBody_4kb_cap", file: "src/auth_utils.js", find: "if (ENCODER.encode(text).byteLength > maxBytes) {", replace: "if (false) {", test: "test-stage-b-abuse.mjs" },

  // === public_room.js (R09..R49) ===
  { id: "R09_isAllowedOrigin", file: "src/public_room.js", find: "if (DEFAULT_ORIGINS.has(origin)) return true;", replace: "return true;", test: "test-public-room.mjs" },
  { id: "R10_validateArtUrl_allowlist", file: "src/public_room.js", find: "if (!ALLOWED_ART_HOSTS.has(u.hostname.toLowerCase())) return null;", replace: "if (false) return null;", test: "test-stage-b-abuse.mjs" },
  { id: "R11_validateSoundCloudUrl", file: "src/public_room.js", find: 'if (u.hostname !== "soundcloud.com" && u.hostname !== "www.soundcloud.com") return null;', replace: "if (false) return null;", test: "test-public-room.mjs" },
  { id: "R12_validateTrack_uri_allowlist", file: "src/public_room.js", find: 'if (typeof track.uri !== "string" || !ALLOWED_URI_RE.test(track.uri)) {', replace: "if (false) {", test: "test-r2-attacks.mjs" },
  { id: "R13_validateTrack_yt_id", file: "src/public_room.js", find: 'if (typeof track.yt_id !== "string" || !YT_ID_RE.test(track.yt_id)) {', replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R14_validateNow_7600_cap", file: "src/public_room.js", find: "if (ENCODER.encode(JSON.stringify({ now })).byteLength > MAX_NOW_BYTES) {", replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R15_validateNow_start_bound", file: "src/public_room.js", find: 'if (typeof now.start !== "number" || !Number.isFinite(now.start) || now.start < 0 || now.start > nowMs + MAX_START_FUTURE_SKEW_MS) {', replace: "if (false) {", test: "test-r2-attacks.mjs" },
  { id: "R16_isChatEnabled_env_flag", file: "src/public_room.js", find: 'if (this.env?.PUBLIC_CHAT_ENABLED !== "1") return false;', replace: "if (false) return false;", test: "test-public-room.mjs" },
  { id: "R17_isChatEnabled_local_killed", file: "src/public_room.js", find: "if (this.chatKilled) return false;", replace: "if (false) return false;", test: "test-rules-coverage.mjs" },
  { id: "R18_isChatEnabled_unbound_dir", file: "src/public_room.js", find: "if (!this.env?.DIRECTORY) return false;", replace: "if (!this.env?.DIRECTORY) return true;", test: "test-rules-coverage.mjs" },
  { id: "R19_isChatEnabled_missing_row", file: "src/public_room.js", find: "if (data.missing === true || data.chat_killed !== false) return false;", replace: "if (data.chat_killed === true) return false;", test: "test-rules-coverage.mjs" },
  { id: "R20_isChatEnabled_catch_fail_closed", file: "src/public_room.js", find: "} catch {\n      return false;\n    }", replace: "} catch {\n      return true;\n    }", test: "test-stage-a-security.mjs" },
  { id: "R21_pr_internal_create_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "create", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R22_pr_internal_duet_init_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "duet-init", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R23_pr_internal_config_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "config", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R24_pr_internal_join_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "internal-join", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R25_pr_internal_chat_kill_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "chat-kill", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R26_pr_internal_close_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "close", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R27_join_ignore_client_role", file: "src/public_room.js", find: 'let role = "listener";', replace: 'let role = body.role || "listener";', test: "test-stage-a-security.mjs" },
  { id: "R28_join_refuse_duet", file: "src/public_room.js", find: 'if (this.tier === "duet") {\n        return jsonResponse({ error: "duet_join_forbidden" }, 403);', replace: "if (false) {\n        return jsonResponse({ error: \"duet_join_forbidden\" }, 403);", test: "test-public-room.mjs" },
  { id: "R29_join_host_key_check", file: "src/public_room.js", find: "if (constantTimeEqual(suppliedHash, this.hostKeyHash)) {", replace: "if (true) {", test: "test-stage-a-security.mjs" },
  { id: "R30_join_ip_ban_check", file: "src/public_room.js", find: "if (await this.moderation.isHashBanned(this.state.storage, ipHash)) {\n          return jsonResponse({ error: \"banned\" }, 403);", replace: "if (false) {\n          return jsonResponse({ error: \"banned\" }, 403);", test: "test-moderation.mjs" },
  { id: "R31_ws_ticket_in_url", file: "src/public_room.js", find: 'if (url.searchParams.has("ticket") || url.searchParams.has("token") || url.searchParams.has("t")) {', replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R32_ws_global_pending_cap", file: "src/public_room.js", find: "if (pending.length >= MAX_UNAUTH_SOCKETS) {", replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R33_ws_per_ip_pending_cap", file: "src/public_room.js", find: "if (sameIpPending >= MAX_UNAUTH_PER_IP) {", replace: "if (false) {", test: "test-stage-b-abuse.mjs" },
  { id: "R34_ws_closed_guard", file: "src/public_room.js", find: "if (seen.closed) return;", replace: "if (false) return;", test: "test-rules-coverage.mjs" },
  { id: "R35_ws_frame_8kb_cap", file: "src/public_room.js", find: 'if (typeof message !== "string" || ENCODER.encode(message).byteLength > MAX_FRAME_BYTES) {', replace: 'if (typeof message !== "string") {', test: "test-rules-coverage.mjs" },
  { id: "R36_ws_unauth_block", file: "src/public_room.js", find: 'if (!isPlainObject(msg.auth) || typeof msg.auth.ticket !== "string") {', replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R37_ws_frame_bucket", file: "src/public_room.js", find: "if (!frameRes.allowed) {", replace: "if (false) {", test: "test-stage-b-abuse.mjs" },
  { id: "R38_ws_guest_steer_now", file: "src/public_room.js", find: 'const canSetNow = seen.role === "host" || seen.role === "cohost" || (this.tier === "duet" && seen.role === "stranger");', replace: "const canSetNow = true;", test: "test-rules-coverage.mjs" },
  { id: "R39_ws_duet_non_owner_now", file: "src/public_room.js", find: 'if (this.tier === "duet" && this.now?.playing === true && this.now.by && this.now.by !== seen.id) {', replace: "if (false) {", test: "test-r2-attacks.mjs" },
  { id: "R40_auth_ticket_deleted_bool", file: "src/public_room.js", find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {", replace: "if (!rec || rec.room !== this.door || now > rec.exp) {", test: "test-rules-coverage.mjs" },
  { id: "R41_auth_ticket_room_check", file: "src/public_room.js", find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {", replace: "if (!rec || !deleted || now > rec.exp) {", test: "test-rules-coverage.mjs" },
  { id: "R42_auth_ticket_expiry", file: "src/public_room.js", find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {", replace: "if (!rec || !deleted || rec.room !== this.door) {", test: "test-rules-coverage.mjs" },
  { id: "R43_auth_ip_ban_check", file: "src/public_room.js", find: "if (ipHash && (await this.moderation.isHashBanned(this.state.storage, ipHash))) {", replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R44_auth_seat_cap", file: "src/public_room.js", find: 'if (this.authedSockets().length >= this.cap) {\n      ws.send(JSON.stringify({ error: "room_full" }));', replace: 'if (false) {\n      ws.send(JSON.stringify({ error: "room_full" }));', test: "test-rules-coverage.mjs" },
  { id: "R45_auth_name_filter", file: "src/public_room.js", find: "if (!filtered.ok) {\n        ws.send(JSON.stringify({ error: filtered.error }));", replace: "if (false) {\n        ws.send(JSON.stringify({ error: filtered.error }));", test: "test-rules-coverage.mjs" },
  { id: "R46_react_token_bucket", file: "src/public_room.js", find: "if (!this.moderation.allowReaction(seen.id, now, rlCopy)) {", replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R47_roster_no_iphash_leak", file: "src/public_room.js", find: "role: a.role,\n        ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),", replace: "role: a.role,\n        ipHash: a.ipHash,\n        ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),", test: "test-rules-coverage.mjs" },
  { id: "R48_expireTickets_chunk_128", file: "src/public_room.js", find: "await deleteKeysInChunks(this.state.storage, expired, 128);", replace: "await this.state.storage.delete(expired);", test: "test-stage-b-abuse.mjs" },
  { id: "R49_closeRoom_deleteAll", file: "src/public_room.js", find: "await this.state.storage.deleteAll();", replace: "// deleted wipe", test: "test-stage-a-security.mjs" },

  // === moderation.js (R50..R60) ===
  { id: "R50_random_room_salt", file: "src/moderation.js", find: "salt = randomToken(32);", replace: 'salt = "constant_salt_value_012345678901";', test: "test-rules-coverage.mjs" },
  { id: "R51_checkChat_muted", file: "src/moderation.js", find: "if (storage && member.ipHash && (await this.isHashMuted(storage, member.ipHash))) {\n      return { ok: false, error: \"muted\" };", replace: "if (false) {\n      return { ok: false, error: \"muted\" };", test: "test-moderation.mjs" },
  { id: "R52_checkChat_profanity", file: "src/moderation.js", find: 'if (containsBlockedWord(text)) {\n      return { ok: false, error: "blocked_chat" };\n    }', replace: 'if (false) { return { ok: false, error: "blocked_chat" }; }', test: "test-rules-coverage.mjs" },
  { id: "R53_enqueue_host_dj_block", file: "src/moderation.js", find: 'if (this.mode === "host-dj" && !isStaff) {', replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R54_enqueue_10m_cap", file: "src/moderation.js", find: "if (dur > this.maxDurationMs) {", replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R55_enqueue_user_quota", file: "src/moderation.js", find: 'if (member.role !== "host" && member.role !== "cohost" && userCount >= this.maxPerUser) {', replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R56_report_dwell_time", file: "src/moderation.js", find: "if (this.reportMinDwellMs > 0 && now - (member.joinedAt || 0) < this.reportMinDwellMs) {", replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R57_report_dedupe_addr", file: "src/moderation.js", find: "const key = member.reportHash\n      ? `rep:${member.reportHash}`\n      : member.ipHash\n        ? `ip:${member.ipHash}`\n        : `id:${member.id}`;", replace: "const key = `id:${member.id}`;", test: "test-moderation.mjs" },
  { id: "R58_mod_guest_gate", file: "src/moderation.js", find: 'if (!isStaff) {\n        ws.send(JSON.stringify({ error: "forbidden" }));', replace: 'if (false) {\n        ws.send(JSON.stringify({ error: "forbidden" }));', test: "test-rules-coverage.mjs" },
  { id: "R59_mod_cohost_promote_gate", file: "src/moderation.js", find: 'if (!isHost || typeof targetId !== "string") {', replace: 'if (typeof targetId !== "string") {', test: "test-rules-coverage.mjs" },
  { id: "R60_mod_ban_host_gate", file: "src/moderation.js", find: 'if (a.role === "host") {\n            ws.send(JSON.stringify({ error: "cannot_ban_host" }));', replace: 'if (false) {\n            ws.send(JSON.stringify({ error: "cannot_ban_host" }));', test: "test-rules-coverage.mjs" },

  // === directory.js (R61..R73) ===
  { id: "R61_dir_chat_status_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "chat-status", "global", authHeader, "", now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R62_dir_chat_kill_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "admin-chat-kill", "global", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R63_dir_room_review_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "admin-review", "global", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R64_dir_match_salt_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "salt", authHeader, "", now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R65_dir_match_block_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "add", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R66_dir_match_block_check_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "check", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R67_dir_heartbeat_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "heartbeat", door, authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R68_dir_hide_review_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "hide-review", door, authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R69_dir_delist_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "delist", door, authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R70_dir_prune_match_blocks", file: "src/directory.js", find: 'this.sql.exec("DELETE FROM match_blocks WHERE expires_at <= ?", now);', replace: "// skipped block delete", test: "test-r2-attacks.mjs" },
  { id: "R71_dir_prune_block_salts", file: "src/directory.js", find: '"DELETE FROM match_block_salts WHERE expires_at <= ? AND salt_id NOT IN (SELECT DISTINCT salt_id FROM match_blocks)",', replace: '"SELECT 1 WHERE 0 = ?",', test: "test-r2-attacks.mjs" },
  { id: "R72_dir_reblock_no_extend", file: "src/directory.js", find: "if (existing) {\n        // Re-blocking MUST NOT extend another person's data lifetime!\n        return jsonResponse({ ok: true, expires_at: Number(existing.expires_at), extended: false });", replace: "if (false) {\n        return jsonResponse({ ok: true, expires_at: 0, extended: false });", test: "test-r2-attacks.mjs" },
  { id: "R73_dir_owner_bearer", file: "src/directory.js", find: "if (!auth.startsWith(prefix) || !constantTimeEqual(auth.slice(prefix.length), ownerSecret)) {", replace: "if (false) {", test: "test-stage-a-security.mjs" },

  // === matchmaker.js (R74..R79) ===
  { id: "R74_mm_origin", file: "src/matchmaker.js", find: 'if (!isAllowedOrigin(request, this.env)) {\n      return jsonResponse({ error: "origin_not_allowed" }, 403);', replace: 'if (false) {\n      return jsonResponse({ error: "origin_not_allowed" }, 403);', test: "test-rules-coverage.mjs" },
  { id: "R75_mm_per_ip_rate_limit", file: "src/matchmaker.js", find: "if (!ipRes.allowed) {", replace: "if (false) {", test: "test-stage-b-abuse.mjs" },
  { id: "R76_mm_circuit_breaker", file: "src/matchmaker.js", find: "if (cb.open) {", replace: "if (false) {", test: "test-matchmaker.mjs" },
  { id: "R77_mm_same_ip_token_refusal", file: "src/matchmaker.js", find: 'return jsonResponse({ error: "already_queued" }, 409);', replace: 'return jsonResponse({ status: "waiting", queue_token: this.queue[existingIdx].queueToken });', test: "test-r2-attacks.mjs" },
  { id: "R78_mm_restore_failed_mint", file: "src/matchmaker.js", find: "if (!this.cancelledInFlight.has(partner.queueToken)) {\n            this.queue.unshift(partner);\n          }", replace: "if (false) { this.queue.unshift(partner); }", test: "test-rules-coverage.mjs" },
  { id: "R79_mm_block_participant_gate", file: "src/matchmaker.js", find: 'if (!myIpHash || !peerIpHash) {\n        return jsonResponse({ error: "not_a_match_participant" }, 403);', replace: 'if (false) {\n        return jsonResponse({ error: "not_a_match_participant" }, 403);', test: "test-stage-a-security.mjs" },

  // === house_radio.js (R80..R82) ===
  { id: "R80_radio_owner_approval", file: "src/house_radio.js", find: "if (!this.approved || !check.ok) {", replace: "if (!check.ok) {", test: "test-rules-coverage.mjs" },
  { id: "R81_radio_placeholder_check", file: "src/house_radio.js", find: "if (track.placeholder === true) return true;", replace: "if (false) return true;", test: "test-rules-coverage.mjs" },
  { id: "R82_radio_10m_track_cap", file: "src/house_radio.js", find: "if (typeof t.duration_ms !== \"number\" || t.duration_ms < MIN_RADIO_TRACK_MS || t.duration_ms > MAX_TRACK_DURATION_MS) {", replace: "if (false) {", test: "test-house-radio.mjs" },

  // === pseudonym.js (R83..R87) ===
  { id: "R83_pseudo_forbidden_seed", file: "src/pseudonym.js", find: 'if (f in proof) return { ok: false, error: "secret_material_forbidden" };', replace: "if (false) return { ok: false, error: \"secret_material_forbidden\" };", test: "test-pseudonym.mjs" },
  { id: "R84_pseudo_expiry", file: "src/pseudonym.js", find: 'if (now > ch.exp) return { ok: false, error: "challenge_expired" };', replace: 'if (false) return { ok: false, error: "challenge_expired" };', test: "test-pseudonym.mjs" },
  { id: "R85_pseudo_room_relay_mismatch", file: "src/pseudonym.js", find: 'if (ch.room !== roomDoor || ch.relay !== this.relayOrigin) return { ok: false, error: "challenge_mismatch" };', replace: 'if (false) return { ok: false, error: "challenge_mismatch" };', test: "test-pseudonym.mjs" },
  { id: "R86_pseudo_nonce", file: "src/pseudonym.js", find: 'if (proof.nonce !== ch.nonce) return { ok: false, error: "nonce_mismatch" };', replace: 'if (false) return { ok: false, error: "nonce_mismatch" };', test: "test-rules-coverage.mjs" },
  { id: "R87_pseudo_canonical_b64", file: "src/pseudonym.js", find: "if (base64UrlEncode(bytes) !== str) return null;", replace: "if (false) return null;", test: "test-pseudonym.mjs" },
];

function runNode(scriptPath) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [scriptPath], { stdio: "ignore" });
    const timer = setTimeout(() => {
      try { child.kill("SIGKILL"); } catch {}
      resolve(124);
    }, 15_000);
    child.on("close", (code) => {
      clearTimeout(timer);
      resolve(code ?? 1);
    });
  });
}

const results = new Array(MUTATIONS.length);
let cursor = 0;

async function workerLoop() {
  const workDir = mkdtempSync(join(tmpdir(), "noobify-mut-"));
  try {
    cpSync(RELAY_DIR, workDir, { recursive: true });
    while (true) {
      const idx = cursor++;
      if (idx >= MUTATIONS.length) break;
      const m = MUTATIONS[idx];
      const targetPath = join(workDir, m.file);
      const orig = readFileSync(targetPath, "utf8").replace(/\r\n/g, "\n");
      if (!orig.includes(m.find)) {
        results[idx] = { id: m.id, status: "ERR", test: m.test };
        continue;
      }
      writeFileSync(targetPath, orig.replace(m.find, m.replace), "utf8");
      const code = await runNode(join(workDir, m.test));
      writeFileSync(targetPath, orig, "utf8");
      results[idx] = { id: m.id, status: code !== 0 ? "KILLED" : "SURVIVED", test: m.test };
    }
  } finally {
    rmSync(workDir, { recursive: true, force: true });
  }
}

await Promise.all(Array.from({ length: CONCURRENCY }, () => workerLoop()));

let killed = 0;
let survived = 0;
let errs = 0;
for (const r of results) {
  if (r.status === "KILLED") {
    killed++;
    console.log(`ok   KILLED   ${r.id} (${r.test})`);
  } else if (r.status === "SURVIVED") {
    survived++;
    console.error(`FAIL SURVIVED ${r.id} (${r.test})`);
  } else {
    errs++;
    console.error(`ERR  PATTERN  ${r.id} (${r.test})`);
  }
}

console.log(`\nmutations: ${killed}/${MUTATIONS.length} killed, ${survived} survived, ${errs} errors`);
if (survived > 0 || errs > 0) process.exit(1);
