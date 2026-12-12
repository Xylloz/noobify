// Comprehensive single-rule mutation runner (Round 5):
// Tests all 160 security rules across all 7 v0.6.0 source files (every signature check,
// role gate, cap, limit, filter, expiry, erase, alarm guard, and fail-closed branch).
// Hardened runner:
//   1. Runs a clean baseline of every referenced test file FIRST (aborts on any baseline failure).
//   2. Missing file, missing target string, no-op replacement, syntax error (`node --check`),
//      or test TIMEOUT (exit 124) is recorded as an ERROR — NEVER counted as KILLED.
//   3. Runs in isolated temp directories (never mutates the working tree).
//   nice -n 19 node relay/test-mutations.mjs

import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const RELAY_DIR = fileURLToPath(new URL(".", import.meta.url));
const CONCURRENCY = 4;

const MUTATIONS = [
  // === auth_utils.js (R01..R10) ===
  { id: "R01_verifyInternalAuth_short_secret", file: "src/auth_utils.js", find: 'if (typeof secret !== "string" || secret.length < MIN_SECRET_LEN) return false;', replace: "if (false) return false;", test: "test-rules-coverage.mjs" },
  { id: "R02_verifyInternalAuth_ts_window", file: "src/auth_utils.js", find: "if (!Number.isFinite(ts) || Math.abs(now - ts) > 30_000) return false;", replace: "if (false) return false;", test: "test-directory.mjs" },
  { id: "R03_verifyInternalAuth_mac_equal", file: "src/auth_utils.js", find: "return constantTimeEqual(mac, expected);", replace: "return true;", test: "test-directory.mjs" },
  { id: "R04_verifySignedPayload_mac_equal", file: "src/auth_utils.js", find: "if (!constantTimeEqual(mac, expected)) return null;", replace: "if (false) return null;", test: "test-r3-coverage.mjs" },
  { id: "R05_checkV060Ready_bindings", file: "src/auth_utils.js", find: "if (!env.PUBLIC_ROOMS || !env.DIRECTORY || !env.MATCHMAKER) {", replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R06_checkV060Ready_secret", file: "src/auth_utils.js", find: 'if (typeof env.DIRECTORY_SECRET !== "string" || env.DIRECTORY_SECRET.length < MIN_SECRET_LEN) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R07_checkV060Ready_same_secret", file: "src/auth_utils.js", find: 'if (typeof env.OWNER_SECRET === "string" && env.OWNER_SECRET.length > 0 && constantTimeEqual(env.OWNER_SECRET, env.DIRECTORY_SECRET)) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R08_readJsonBody_4kb_cap", file: "src/auth_utils.js", find: "if (ENCODER.encode(text).byteLength > maxBytes) {", replace: "if (false) {", test: "test-stage-b-abuse.mjs" },
  { id: "R09_safeSetAlarm_refuse_past", file: "src/auth_utils.js", find: "const due = Math.max(floor, Math.floor(targetMs));", replace: "const due = Math.floor(targetMs);", test: "test-r3-coverage.mjs" },
  { id: "R10_checkRouteRateLimit_enforce", file: "src/auth_utils.js", find: "return (await lim.limit({ key })).success === true;", replace: "return true;", test: "test-r3-coverage.mjs" },

  // === public_room.js (R11..R70) ===
  { id: "R11_isAllowedOrigin", file: "src/public_room.js", find: "if (DEFAULT_ORIGINS.has(origin)) return true;", replace: "return true;", test: "test-public-room.mjs" },
  { id: "R12_validateArtUrl_allowlist", file: "src/public_room.js", find: "if (!ALLOWED_ART_HOSTS.has(u.hostname.toLowerCase())) return null;", replace: "if (false) return null;", test: "test-stage-b-abuse.mjs" },
  { id: "R13_validateSoundCloudUrl", file: "src/public_room.js", find: 'if (u.hostname !== "soundcloud.com" && u.hostname !== "www.soundcloud.com") return null;', replace: "if (false) return null;", test: "test-public-room.mjs" },
  { id: "R14_validateTrack_slur_name", file: "src/public_room.js", find: 'if (containsSlur(name, { joinSpacedLetters: false })) return { ok: false, error: "blocked_text" };', replace: 'if (false) return { ok: false, error: "blocked_text" };', test: "test-stage-b-abuse.mjs" },
  { id: "R15_validateTrack_uri_allowlist", file: "src/public_room.js", find: 'if (typeof track.uri !== "string" || !ALLOWED_URI_RE.test(track.uri)) {', replace: "if (false) {", test: "test-r2-attacks.mjs" },
  { id: "R16_validateTrack_yt_id", file: "src/public_room.js", find: 'if (typeof track.yt_id !== "string" || !YT_ID_RE.test(track.yt_id)) {', replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R17_validateNow_7600_cap", file: "src/public_room.js", find: "if (ENCODER.encode(JSON.stringify({ now })).byteLength > MAX_NOW_BYTES) {", replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R18_validateNow_start_bound", file: "src/public_room.js", find: 'if (typeof now.start !== "number" || !Number.isFinite(now.start) || now.start < 0 || now.start > nowMs + MAX_START_FUTURE_SKEW_MS) {', replace: "if (false) {", test: "test-r2-attacks.mjs" },
  { id: "R19_isChatEnabled_env_flag", file: "src/public_room.js", find: 'if (this.env?.PUBLIC_CHAT_ENABLED !== "1") return false;', replace: "if (false) return false;", test: "test-r3-coverage.mjs" },
  { id: "R20_isChatEnabled_local_killed", file: "src/public_room.js", find: "if (this.chatKilled) {\n        // Recover if relay-wide restore happened strictly after our local kill!", replace: "if (false) {\n        // Recover if relay-wide restore happened strictly after our local kill!", test: "test-rules-coverage.mjs" },
  { id: "R21_isChatEnabled_restore_recovery", file: "src/public_room.js", find: 'if (typeof data.updated_at === "number" && data.updated_at > this.chatKilledAt) {', replace: "if (false) {", test: "test-r3-attacks.mjs" },
  { id: "R22_isChatEnabled_unbound_dir", file: "src/public_room.js", find: "if (!this.env?.DIRECTORY) return false;", replace: "if (!this.env?.DIRECTORY) return true;", test: "test-rules-coverage.mjs" },
  { id: "R23_isChatEnabled_missing_row", file: "src/public_room.js", find: "if (data.missing === true || data.chat_killed !== false) return false;", replace: "if (data.chat_killed === true) return false;", test: "test-rules-coverage.mjs" },
  { id: "R24_isChatEnabled_catch_fail_closed", file: "src/public_room.js", find: "} catch {\n      return false;\n    }", replace: "} catch {\n      return true;\n    }", test: "test-stage-a-security.mjs" },
  { id: "R25_heartbeat_backoff_failures", file: "src/public_room.js", find: "if (this.heartbeatFailures <= 0) return HEARTBEAT_INTERVAL_MS;", replace: "return HEARTBEAT_INTERVAL_MS;", test: "test-r3-coverage.mjs" },
  { id: "R26_radio_track_end_advance", file: "src/public_room.js", find: 'if (this.tier === "radio" && Array.isArray(this.radioTracks) && this.radioTracks.length > 0) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R27_mint_ticket_extend_deadline", file: "src/public_room.js", find: "} else if (this.emptyDeadline < minDeadline) {\n        this.emptyDeadline = minDeadline;", replace: "} else if (false) {\n        this.emptyDeadline = minDeadline;", test: "test-r3-attacks.mjs" },
  { id: "R28_pr_internal_create_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "create", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R29_pr_create_title_filter", file: "src/public_room.js", find: 'if (containsBlockedWord(cleanTitle)) return jsonResponse({ error: "blocked_text" }, 400);', replace: 'if (false) return jsonResponse({ error: "blocked_text" }, 400);', test: "test-r3-coverage.mjs" },
  { id: "R30_pr_create_tag_filter", file: "src/public_room.js", find: 'if (rawTag && containsBlockedWord(rawTag)) return jsonResponse({ error: "blocked_text" }, 400);', replace: 'if (false) return jsonResponse({ error: "blocked_text" }, 400);', test: "test-r3-coverage.mjs" },
  { id: "R31_pr_internal_duet_init_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "duet-init", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R32_pr_duet_init_name_filter", file: "src/public_room.js", find: 'if (!checkA.ok || !checkB.ok) return jsonResponse({ error: "blocked_name" }, 400);', replace: 'if (false) return jsonResponse({ error: "blocked_name" }, 400);', test: "test-r3-coverage.mjs" },
  { id: "R33_pr_internal_config_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "config", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R34_pr_radio_config_clear_deadline", file: "src/public_room.js", find: "if (this.ended) {\n          this.ended = false;\n          this.emptySince = null;\n        }\n        this.emptyDeadline = null;", replace: "if (this.ended) {\n          this.ended = false;\n          this.emptySince = null;\n        }", test: "test-r3-coverage.mjs" },
  { id: "R35_pr_internal_join_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "internal-join", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R36_pr_internal_chat_kill_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "chat-kill", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R37_pr_internal_close_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "close", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R38_pr_internal_review_reset_hmac", file: "src/public_room.js", find: 'if (!(await verifyInternalAuth(secret, "review-reset", this.door || "", auth, parsed.raw, now))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R39_join_ignore_client_role", file: "src/public_room.js", find: 'let role = "listener";', replace: 'let role = body.role || "listener";', test: "test-stage-a-security.mjs" },
  { id: "R40_join_refuse_duet", file: "src/public_room.js", find: 'if (this.tier === "duet") {\n        return jsonResponse({ error: "duet_join_forbidden" }, 403);', replace: "if (false) {\n        return jsonResponse({ error: \"duet_join_forbidden\" }, 403);", test: "test-public-room.mjs" },
  { id: "R41_join_host_key_check", file: "src/public_room.js", find: "if (constantTimeEqual(suppliedHash, this.hostKeyHash)) {", replace: "if (true) {", test: "test-stage-a-security.mjs" },
  { id: "R42_join_ip_ban_check", file: "src/public_room.js", find: "if (await this.moderation.isHashBanned(this.state.storage, ipHash)) {\n          return jsonResponse({ error: \"banned\" }, 403);", replace: "if (false) {\n          return jsonResponse({ error: \"banned\" }, 403);", test: "test-moderation.mjs" },
  { id: "R43_ws_ticket_in_url", file: "src/public_room.js", find: 'if (url.searchParams.has("ticket") || url.searchParams.has("token") || url.searchParams.has("t")) {', replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R44_ws_uncreated_404", file: "src/public_room.js", find: 'if (!this.created) {\n        return jsonResponse({ error: "room_not_found" }, 404);\n      }\n      this.expireUnauthSockets(now);', replace: 'if (false) {\n        return jsonResponse({ error: "room_not_found" }, 404);\n      }\n      this.expireUnauthSockets(now);', test: "test-r3-attacks.mjs" },
  { id: "R45_ws_global_pending_cap", file: "src/public_room.js", find: "if (pending.length >= MAX_UNAUTH_SOCKETS) {", replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R46_ws_per_ip_pending_cap", file: "src/public_room.js", find: "if (sameIpPending >= MAX_UNAUTH_PER_IP) {", replace: "if (false) {", test: "test-stage-b-abuse.mjs" },
  { id: "R47_ws_closed_guard", file: "src/public_room.js", find: "if (seen.closed) return;", replace: "if (false) return;", test: "test-rules-coverage.mjs" },
  { id: "R48_ws_frame_8kb_cap", file: "src/public_room.js", find: 'if (typeof message !== "string" || ENCODER.encode(message).byteLength > MAX_FRAME_BYTES) {', replace: 'if (typeof message !== "string") {', test: "test-rules-coverage.mjs" },
  { id: "R49_ws_unauth_block", file: "src/public_room.js", find: 'if (!isPlainObject(msg.auth) || typeof msg.auth.ticket !== "string") {', replace: "if (false) {", test: "test-public-room.mjs" },
  { id: "R50_ws_double_auth_guard", file: "src/public_room.js", find: "if (this.authingSockets.has(ws)) {", replace: "if (false) {", test: "test-r3-attacks.mjs" },
  { id: "R51_ws_frame_bucket", file: "src/public_room.js", find: "if (!frameRes.allowed) {", replace: "if (false) {", test: "test-stage-b-abuse.mjs" },
  { id: "R52_ws_guest_steer_now", file: "src/public_room.js", find: 'const canSetNow = seen.role === "host" || seen.role === "cohost" || (this.tier === "duet" && seen.role === "stranger");', replace: "const canSetNow = true;", test: "test-rules-coverage.mjs" },
  { id: "R53_ws_duet_non_owner_now", file: "src/public_room.js", find: 'if (this.tier === "duet" && this.now?.playing === true && this.now.by && this.now.by !== seen.id) {', replace: "if (false) {", test: "test-r2-attacks.mjs" },
  { id: "R54_auth_ticket_deleted_bool", file: "src/public_room.js", find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {", replace: "if (!rec || rec.room !== this.door || now > rec.exp) {", test: "test-rules-coverage.mjs" },
  { id: "R55_auth_ticket_room_check", file: "src/public_room.js", find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {", replace: "if (!rec || !deleted || now > rec.exp) {", test: "test-rules-coverage.mjs" },
  { id: "R56_auth_ticket_expiry", file: "src/public_room.js", find: "if (!rec || !deleted || rec.room !== this.door || now > rec.exp) {", replace: "if (!rec || !deleted || rec.room !== this.door) {", test: "test-rules-coverage.mjs" },
  { id: "R57_auth_ip_ban_check", file: "src/public_room.js", find: 'if (ipHash && rec.role !== "host" && (await this.moderation.isHashBanned(this.state.storage, ipHash))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R58_auth_seat_cap", file: "src/public_room.js", find: 'if (authedNow.length >= this.cap) {\n      ws.send(JSON.stringify({ error: "room_full" }));', replace: 'if (false) {\n      ws.send(JSON.stringify({ error: "room_full" }));', test: "test-rules-coverage.mjs" },
  { id: "R59_auth_name_filter", file: "src/public_room.js", find: "if (!filtered.ok) {\n        ws.send(JSON.stringify({ error: filtered.error }));", replace: "if (false) {\n        ws.send(JSON.stringify({ error: filtered.error }));", test: "test-rules-coverage.mjs" },
  { id: "R60_chat_sync_token_before_dir", file: "src/public_room.js", find: "if (!tok.ok) {\n      ws.send(JSON.stringify({ error: tok.error }));", replace: "if (false) {\n      ws.send(JSON.stringify({ error: tok.error }));", test: "test-r3-attacks.mjs" },
  { id: "R61_react_token_bucket", file: "src/public_room.js", find: "if (!this.moderation.allowReaction(seen.id, now, rlCopy)) {", replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R62_roster_no_iphash_leak", file: "src/public_room.js", find: "role: a.role,\n        ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),", replace: "role: a.role,\n        ipHash: a.ipHash,\n        ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),", test: "test-rules-coverage.mjs" },
  { id: "R63_deploy_drop_empty_deadline", file: "src/public_room.js", find: "if (this.emptyDeadline === null) {\n        this.emptyDeadline = Math.min(now + EMPTY_GRACE_MS, this.emptySince + MAX_EMPTY_LIFETIME_MS);", replace: "if (false) {\n        this.emptyDeadline = Math.min(now + EMPTY_GRACE_MS, this.emptySince + MAX_EMPTY_LIFETIME_MS);", test: "test-r3-coverage.mjs" },
  { id: "R64_expireTickets_chunk_128", file: "src/public_room.js", find: "await deleteKeysInChunks(this.state.storage, expired, 128);", replace: "await this.state.storage.delete(expired);", test: "test-stage-b-abuse.mjs" },
  { id: "R65_closeRoom_deleteAll", file: "src/public_room.js", find: "await this.state.storage.deleteAll();", replace: "// deleted wipe", test: "test-stage-a-security.mjs" },
  { id: "R66_route_rooms_create_rate_limit", file: "src/public_room.js", find: 'if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_CREATE", ipKey: ip, prefix48Key: p48 }))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R67_route_rooms_join_rate_limit", file: "src/public_room.js", find: 'if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_JOIN", ipKey: ip, prefix48Key: p48 }))) {\n      return jsonResponse({ error: "rate_limited" }, 429);\n    }\n    const parsed = await readJsonBody(request);', replace: 'if (false) {\n      return jsonResponse({ error: "rate_limited" }, 429);\n    }\n    const parsed = await readJsonBody(request);', test: "test-r3-coverage.mjs" },

  // === moderation.js (R68..R84) ===
  { id: "R68_mod_allowlist", file: "src/moderation.js", find: "if (!alpha || CLEAN_ALLOWLIST.has(alpha)) return false;", replace: "if (!alpha) return false;", test: "test-r3-coverage.mjs" },
  { id: "R69_mod_suffix_stem", file: "src/moderation.js", find: "if (rootSet.has(stem)) return true;", replace: "if (false) return true;", test: "test-r3-coverage.mjs" },
  { id: "R70_mod_sanitize_fixed_point", file: "src/moderation.js", find: "for (let i = 0; i < 5 && text !== prev; i++) {", replace: "for (let i = 0; i < 1 && text !== prev; i++) {", test: "test-r3-coverage.mjs" },
  { id: "R71_random_room_salt", file: "src/moderation.js", find: "salt = randomToken(32);", replace: 'salt = "constant_salt_value_012345678901";', test: "test-rules-coverage.mjs" },
  { id: "R72_checkChat_muted", file: "src/moderation.js", find: "if (storage && member.ipHash && (await this.isHashMuted(storage, member.ipHash))) {\n      return { ok: false, error: \"muted\" };", replace: "if (false) {\n      return { ok: false, error: \"muted\" };", test: "test-moderation.mjs" },
  { id: "R73_checkChat_profanity", file: "src/moderation.js", find: 'if (containsBlockedWord(text)) {\n      return { ok: false, error: "blocked_chat" };\n    }', replace: 'if (false) { return { ok: false, error: "blocked_chat" }; }', test: "test-rules-coverage.mjs" },
  { id: "R74_enqueue_radio_disabled", file: "src/moderation.js", find: 'return { ok: false, error: "radio_queue_disabled" };', replace: 'return { ok: true };', test: "test-r3-attacks.mjs" },
  { id: "R75_enqueue_host_dj_block", file: "src/moderation.js", find: 'if (this.mode === "host-dj" && !isStaff) {', replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R76_enqueue_10m_cap", file: "src/moderation.js", find: "if (dur > this.maxDurationMs) {", replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R77_enqueue_user_quota", file: "src/moderation.js", find: 'if (member.role !== "host" && member.role !== "cohost" && userCount >= this.maxPerUser) {', replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R78_report_dwell_time", file: "src/moderation.js", find: "if (this.reportMinDwellMs > 0 && now - (member.joinedAt || 0) < this.reportMinDwellMs) {", replace: "if (false) {", test: "test-moderation.mjs" },
  { id: "R79_report_dedupe_addr", file: "src/moderation.js", find: "const key = member.reportHash\n      ? `rep:${member.reportHash}`\n      : member.ipHash\n        ? `ip:${member.ipHash}`\n        : `id:${member.id}`;", replace: "const key = `id:${member.id}`;", test: "test-moderation.mjs" },
  { id: "R80_queue_respect_host_paused", file: "src/moderation.js", find: "if (!room.now?.playing && (!room.hostPaused || isHostOrCohost)) {", replace: "if (!room.now?.playing) {", test: "test-r3-attacks.mjs" },
  { id: "R81_mod_guest_gate", file: "src/moderation.js", find: 'if (!isStaff) {\n        ws.send(JSON.stringify({ error: "forbidden" }));', replace: 'if (false) {\n        ws.send(JSON.stringify({ error: "forbidden" }));', test: "test-rules-coverage.mjs" },
  { id: "R82_mod_cohost_promote_gate", file: "src/moderation.js", find: 'if (!isHost || typeof targetId !== "string") {', replace: 'if (typeof targetId !== "string") {', test: "test-rules-coverage.mjs" },
  { id: "R83_mod_ban_host_gate", file: "src/moderation.js", find: 'if (a.role === "host") {\n            ws.send(JSON.stringify({ error: "cannot_ban_host" }));', replace: 'if (false) {\n            ws.send(JSON.stringify({ error: "cannot_ban_host" }));', test: "test-rules-coverage.mjs" },

  // === directory.js (R84..R109) ===
  { id: "R84_dir_chat_status_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "chat-status", "global", authHeader, "", now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R85_dir_chat_kill_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "admin-chat-kill", "global", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R86_dir_active_room_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "active-room", door, authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R87_dir_review_list_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "admin-review", "global", authHeader, "", now))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R88_dir_room_review_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "admin-review", "global", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R89_dir_match_salt_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "salt", authHeader, "", now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R90_dir_match_receipt_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "receipt", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R91_dir_match_block_by_receipt_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "by-receipt", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R92_dir_match_block_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "add", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R93_dir_match_block_check_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "match-block", "check", authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R94_dir_heartbeat_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "heartbeat", door, authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R95_dir_hide_review_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "hide-review", door, authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R96_dir_delist_hmac", file: "src/directory.js", find: 'if (!(await verifyInternalAuth(secret, "delist", door, authHeader, parsed.raw, now))) {', replace: "if (false) {", test: "test-rules-coverage.mjs" },
  { id: "R97_dir_prune_match_blocks", file: "src/directory.js", find: 'this.sql.exec("DELETE FROM match_blocks WHERE expires_at <= ?", now);', replace: "// skipped block delete", test: "test-r2-attacks.mjs" },
  { id: "R98_dir_prune_block_salts", file: "src/directory.js", find: "`DELETE FROM match_block_salts\n       WHERE (expires_at <= ? OR (idle_at > 0 AND idle_at <= ?))\n         AND salt_id NOT IN (SELECT DISTINCT salt_id FROM match_blocks)\n         AND salt_id NOT IN (SELECT DISTINCT salt_id FROM match_receipts)`", replace: '"SELECT 1 WHERE 0 = ? AND 0 = ?"', test: "test-r2-attacks.mjs" },
  { id: "R99_dir_reblock_no_extend", file: "src/directory.js", find: "if (existing) {\n        return jsonResponse({ ok: true, expires_at: Number(existing.expires_at), extended: false });", replace: "if (false) {\n        return jsonResponse({ ok: true, expires_at: 0, extended: false });", test: "test-r2-attacks.mjs" },
  { id: "R100_dir_delist_tombstone_blocks_hb", file: "src/directory.js", find: "if (tomb) {\n        this.sql.exec(\"DELETE FROM rooms WHERE door = ?\", door);", replace: "if (false) {\n        this.sql.exec(\"DELETE FROM rooms WHERE door = ?\", door);", test: "test-r3-coverage.mjs" },
  { id: "R101_dir_list_excludes_room_hides", file: "src/directory.js", find: 'const baseWhere = "WHERE delisted = 0 AND door NOT IN (SELECT door FROM room_hides WHERE expires_at > ?)";', replace: 'const baseWhere = "WHERE delisted = 0 AND 1 = (? * 0 + 1)";', test: "test-r3-coverage.mjs" },
  { id: "R102_dir_quick_join_excludes_hides", file: "src/directory.js", find: 'const baseWhere = "WHERE delisted = 0 AND door NOT IN (SELECT door FROM room_hides WHERE expires_at > ?) AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80)";', replace: 'const baseWhere = "WHERE delisted = 0 AND 1 = (? * 0 + 1) AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80)";', test: "test-r3-coverage.mjs" },
  { id: "R103_dir_owner_bearer", file: "src/directory.js", find: "if (!auth.startsWith(prefix) || !constantTimeEqual(auth.slice(prefix.length), ownerSecret)) {", replace: "if (false) {", test: "test-stage-a-security.mjs" },
  { id: "R104_dir_rooms_list_rate_limit", file: "src/directory.js", find: 'if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_LIST", ipKey: ip, prefix48Key: p48 }))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R105_dir_owner_admin_rate_limit", file: "src/directory.js", find: 'if (!(await checkLayeredRateLimit(env, { ipBinding: "OWNER_ADMIN", ipKey: ip, prefix48Key: p48 }))) {\n      return jsonResponse({ error: "rate_limited" }, 429);\n    }\n    const authCheck = checkOwnerBearer(request, env);\n    if (!authCheck.ok) return jsonResponse({ error: authCheck.error }, authCheck.status);\n\n    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));\n    if (request.method === "GET") {\n      const sig = await signInternalAuth(env.DIRECTORY_SECRET, "admin-review", "global", "");', replace: 'if (false) {\n      return jsonResponse({ error: "rate_limited" }, 429);\n    }\n    const authCheck = checkOwnerBearer(request, env);\n    if (!authCheck.ok) return jsonResponse({ error: authCheck.error }, authCheck.status);\n\n    const stub = env.DIRECTORY.get(env.DIRECTORY.idFromName(DIRECTORY_NAME));\n    if (request.method === "GET") {\n      const sig = await signInternalAuth(env.DIRECTORY_SECRET, "admin-review", "global", "");', test: "test-r3-coverage.mjs" },

  // === matchmaker.js (R106..R114) ===
  { id: "R106_mm_origin", file: "src/matchmaker.js", find: 'if (!isAllowedOrigin(request, this.env)) {\n      return jsonResponse({ error: "origin_not_allowed" }, 403);', replace: 'if (false) {\n      return jsonResponse({ error: "origin_not_allowed" }, 403);', test: "test-rules-coverage.mjs" },
  { id: "R107_mm_per_ip_rate_limit", file: "src/matchmaker.js", find: "if (!ipRes.allowed) {", replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R108_mm_circuit_breaker", file: "src/matchmaker.js", find: "if (cb.open) {", replace: "if (false) {", test: "test-matchmaker.mjs" },
  { id: "R109_mm_max_queue_slots_per_ip", file: "src/matchmaker.js", find: "if (sameIpSlots >= MAX_QUEUE_SLOTS_PER_IP) {", replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R110_mm_bad_name_no_breaker_trip", file: "src/matchmaker.js", find: "if (err && err.clientError) {", replace: "if (false) {", test: "test-r3-coverage.mjs" },
  { id: "R111_mm_restore_failed_mint", file: "src/matchmaker.js", find: "if (!this.cancelledInFlight.has(partner.queueToken)) {\n            this.queue.unshift(partner);\n          }", replace: "if (false) { this.queue.unshift(partner); }", test: "test-rules-coverage.mjs" },
  { id: "R112_mm_route_rate_limit", file: "src/matchmaker.js", find: "if (!allowed) {\n    return jsonResponse({ error: \"rate_limited\" }, 429);", replace: "if (false) {\n    return jsonResponse({ error: \"rate_limited\" }, 429);", test: "test-r3-coverage.mjs" },

  // === house_radio.js (R113..R116) ===
  { id: "R113_radio_owner_approval", file: "src/house_radio.js", find: "if (!this.approved || !check.ok) {", replace: "if (!check.ok) {", test: "test-rules-coverage.mjs" },
  { id: "R114_radio_placeholder_check", file: "src/house_radio.js", find: "if (track.placeholder === true) return true;", replace: "if (false) return true;", test: "test-rules-coverage.mjs" },
  { id: "R115_radio_10m_track_cap", file: "src/house_radio.js", find: 'if (typeof t.duration_ms !== "number" || t.duration_ms < MIN_RADIO_TRACK_MS || t.duration_ms > MAX_TRACK_DURATION_MS) {', replace: "if (false) {", test: "test-house-radio.mjs" },
  { id: "R116_radio_join_rate_limit", file: "src/house_radio.js", find: 'if (!(await checkLayeredRateLimit(env, { ipBinding: "RADIO_JOIN", ipKey: ip, prefix48Key: p48 }))) {', replace: "if (false) {", test: "test-r3-coverage.mjs" },

  // === pseudonym.js (R117..R121) ===
  { id: "R117_pseudo_forbidden_seed", file: "src/pseudonym.js", find: 'if (f in proof) return { ok: false, error: "secret_material_forbidden" };', replace: 'if (false) return { ok: false, error: "secret_material_forbidden" };', test: "test-pseudonym.mjs" },
  { id: "R118_pseudo_expiry", file: "src/pseudonym.js", find: 'if (now > ch.exp) return { ok: false, error: "challenge_expired" };', replace: 'if (false) return { ok: false, error: "challenge_expired" };', test: "test-pseudonym.mjs" },
  { id: "R119_pseudo_room_relay_mismatch", file: "src/pseudonym.js", find: 'if (ch.room !== roomDoor || ch.relay !== this.relayOrigin) return { ok: false, error: "challenge_mismatch" };', replace: 'if (false) return { ok: false, error: "challenge_mismatch" };', test: "test-pseudonym.mjs" },
  { id: "R120_pseudo_nonce", file: "src/pseudonym.js", find: 'if (proof.nonce !== ch.nonce) return { ok: false, error: "nonce_mismatch" };', replace: 'if (false) return { ok: false, error: "nonce_mismatch" };', test: "test-rules-coverage.mjs" },
  { id: "R121_pseudo_canonical_b64", file: "src/pseudonym.js", find: "if (base64UrlEncode(bytes) !== str) return null;", replace: "if (false) return null;", test: "test-pseudonym.mjs" },

  // === Round 4 & Blocker 9 rules (R122..R145) ===
  { id: "R122_checkV060Ready_limiters", file: "src/auth_utils.js", find: 'if (!env[name] || typeof env[name].limit !== "function") {', replace: "if (false) {", test: "test-r4-attacks.mjs" },
  { id: "R123_checkRouteRateLimit_fail_closed", file: "src/auth_utils.js", find: "} catch {\n    return false;\n  }", replace: "} catch {\n    return true;\n  }", test: "test-r4-attacks.mjs" },
  { id: "R124_dir_receipt_30m_cap", file: "src/directory.js", find: "const exp = now + Math.min(ttl, MATCH_RECEIPT_TTL_MS);", replace: "const exp = now + ttl;", test: "test-r4-attacks.mjs" },
  { id: "R125_dir_salt_alarm_future_only", file: "src/directory.js", find: 'const r4 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_block_salts WHERE expires_at > ?", now).toArray()[0];', replace: 'const r4 = this.sql.exec("SELECT MIN(expires_at) AS min_exp FROM match_block_salts WHERE ? >= 0", now).toArray()[0];', test: "test-r4-goals-and-coverage.mjs" },
  { id: "R126_dir_block_receipt_peer_match_id", file: "src/directory.js", find: "if (!rec || rec.peer_match_id !== peerMatchId) {", replace: "if (!rec) {", test: "test-r4-goals-and-coverage.mjs" },
  { id: "R127_dir_prune_match_receipts", file: "src/directory.js", find: 'this.sql.exec("DELETE FROM match_receipts WHERE expires_at <= ?", now);', replace: "// skipped receipt prune", test: "test-r4-attacks.mjs" },
  { id: "R128_dir_owner_delist_permanent", file: "src/directory.js", find: 'this.sql.exec("DELETE FROM delist_tombstones WHERE expires_at > 0 AND expires_at <= ?", now);', replace: 'this.sql.exec("DELETE FROM delist_tombstones WHERE expires_at <= ?", now);', test: "test-r4-attacks.mjs" },
  { id: "R129_dir_owner_approve_restores", file: "src/directory.js", find: 'this.sql.exec("DELETE FROM room_hides WHERE door = ?", door);', replace: "// skipped unhide", test: "test-r3-coverage.mjs" },
  { id: "R130_dir_quick_join_rate_limit", file: "src/directory.js", find: 'if (!(await checkLayeredRateLimit(env, { ipBinding: "ROOMS_JOIN", ipKey: ip, prefix48Key: p48 }))) {\n      return jsonResponse({ error: "rate_limited" }, 429);\n    }\n    const parsed = await readJsonBody(request);', replace: 'if (false) {\n      return jsonResponse({ error: "rate_limited" }, 429);\n    }\n    const parsed = await readJsonBody(request);', test: "test-r4-goals-and-coverage.mjs" },
  { id: "R131_dir_quick_join_delisted_check", file: "src/directory.js", find: 'const baseWhere = "WHERE delisted = 0 AND door NOT IN (SELECT door FROM room_hides WHERE expires_at > ?) AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80)";', replace: 'const baseWhere = "WHERE delisted >= 0 AND door NOT IN (SELECT door FROM room_hides WHERE expires_at > ?) AND playing = 1 AND listeners >= ? AND (listeners * 100) < (cap * 80)";', test: "test-r4-goals-and-coverage.mjs" },
  { id: "R132_pr_heartbeat_attempt_time", file: "src/public_room.js", find: "this.lastHeartbeatAttemptAt = now;", replace: "// skipped attempt timestamp", test: "test-r4-goals-and-coverage.mjs" },
  { id: "R133_pr_empty_hard_cap", file: "src/public_room.js", find: "const minDeadline = Math.min(exp + 5_000, hardCap);", replace: "const minDeadline = exp + 5_000;", test: "test-r4-attacks.mjs" },
  { id: "R134_pr_ip_seat_cap", file: "src/public_room.js", find: "if (sameIpSeats >= MAX_SEATS_PER_IP) {", replace: "if (false) {", test: "test-r4-attacks.mjs" },
  { id: "R135_pr_host_exempt_from_ban", file: "src/public_room.js", find: 'if (salt && role !== "host") {', replace: "if (salt) {", test: "test-r4-attacks.mjs" },
  { id: "R136_pr_join_name_filter", file: "src/public_room.js", find: "const nameCheck = this.moderation.filterName(rawName);\n      if (!nameCheck.ok) {", replace: "const nameCheck = this.moderation.filterName(rawName);\n      if (false) {", test: "test-r4-goals-and-coverage.mjs" },
  { id: "R137_pr_radio_config_64kb", file: "src/public_room.js", find: "const parsed = await readJsonBody(request, 65_536);", replace: "const parsed = await readJsonBody(request);", test: "test-r4-attacks.mjs" },
  { id: "R138_mod_ip_chat_bucket", file: "src/moderation.js", find: "if (!ipRes.allowed) return { ok: false, error: \"rate_limited\" };", replace: "if (false) return { ok: false, error: \"rate_limited\" };", test: "test-r4-attacks.mjs" },
  { id: "R139_mod_radio_skip_disabled", file: "src/moderation.js", find: 'if (tier === "radio") return { ok: false, error: "radio_skip_disabled" };', replace: "if (false) return { ok: false, error: \"radio_skip_disabled\" };", test: "test-r4-goals-and-coverage.mjs" },
  { id: "R140_mm_prefix48_rate_limit", file: "src/matchmaker.js", find: "if (!p48Res.allowed) {", replace: "if (false) {", test: "test-r4-goals-and-coverage.mjs" },
  { id: "R141_mm_name_filter", file: "src/matchmaker.js", find: 'if (containsBlockedWord(name)) {\n        return jsonResponse({ error: "blocked_name" }, 400);', replace: 'if (false) {\n        return jsonResponse({ error: "blocked_name" }, 400);', test: "test-r4-goals-and-coverage.mjs" },
  { id: "R142_mm_refresh_same_ip_check", file: "src/matchmaker.js", find: "const idx = this.queue.findIndex((q) => q.ipHash === ipHash && constantTimeEqual(suppliedTok, q.queueToken));", replace: "const idx = this.queue.findIndex((q) => constantTimeEqual(suppliedTok, q.queueToken));", test: "test-r4-goals-and-coverage.mjs" },
  { id: "R143_mm_inflight_matching_status", file: "src/matchmaker.js", find: 'if (this.inFlight.has(queueToken)) {\n        return jsonResponse({ status: "matching", epoch: this.epoch });', replace: 'if (false) {\n        return jsonResponse({ status: "matching", epoch: this.epoch });', test: "test-r4-attacks.mjs" },
  { id: "R144_mm_session_block_enforce", file: "src/matchmaker.js", find: "if (this.sessionBlocks.has(k)) blocked.add(k);", replace: "if (false) blocked.add(k);", test: "test-r4-goals-and-coverage.mjs" },
  { id: "R145_mm_ttl_zero_no_receipt", file: "src/matchmaker.js", find: "if (getBlockTtlMs(this.env) <= 0) {\n      return randomToken(32);", replace: "if (false) {\n      return randomToken(32);", test: "test-r4-attacks.mjs" },

  // === Round 5 rules & follow-ups (R146..R160) ===
  { id: "R146_layered_rl_ip_check", file: "src/auth_utils.js", find: "if (!(await checkRouteRateLimit(env, ipBinding, ipKey))) return false;", replace: "if (false) return false;", test: "test-r5-attacks.mjs" },
  { id: "R147_layered_rl_token_check", file: "src/auth_utils.js", find: "if (!(await checkRouteRateLimit(env, tokenBinding, tokenKey))) return false;", replace: "if (false) return false;", test: "test-r3-coverage.mjs" },
  { id: "R148_dir_salt_idle_prune", file: "src/directory.js", find: "WHERE (expires_at <= ? OR (idle_at > 0 AND idle_at <= ?))", replace: "WHERE (expires_at <= ? OR (idle_at < 0 AND idle_at <= ?))", test: "test-r5-attacks.mjs" },
  { id: "R149_dir_receipt_refuse_erased_salt", file: "src/directory.js", find: 'if (!saltRow) {\n        return jsonResponse({ error: "salt_expired" }, 409);', replace: 'if (false) {\n        return jsonResponse({ error: "salt_expired" }, 409);', test: "test-r5-attacks.mjs" },
  { id: "R150_dir_owner_approve_deletes_tombstone", file: "src/directory.js", find: 'this.sql.exec("DELETE FROM delist_tombstones WHERE door = ?", door);', replace: "// skipped tombstone delete", test: "test-r5-attacks.mjs" },
  { id: "R151_pr_pending_48_cap", file: "src/public_room.js", find: "if (same48Pending >= MAX_UNAUTH_PER_48) {", replace: "if (false) {", test: "test-r5-attacks.mjs" },
  { id: "R152_pr_seat_48_cap", file: "src/public_room.js", find: "if (same48Seats >= max48Seats) {", replace: "if (false) {", test: "test-r5-attacks.mjs" },
  { id: "R153_pr_heartbeat_failure_increment", file: "src/public_room.js", find: "this.heartbeatFailures = Math.min(10, this.heartbeatFailures + 1);", replace: "this.heartbeatFailures = 1;", test: "test-r5-attacks.mjs" },
  { id: "R154_pr_radio_preserve_empty_since", file: "src/public_room.js", find: "if (this.ended) {\n          this.ended = false;\n          this.emptySince = null;\n        }", replace: "this.ended = false;\n        this.emptySince = null;", test: "test-r5-attacks.mjs" },
  { id: "R155_pr_quiet_room_active_refresh", file: "src/public_room.js", find: "if (!this.listed && now - this.lastActiveRefreshAt >= ACTIVE_REFRESH_INTERVAL_MS) {", replace: "if (false) {", test: "test-r5-attacks.mjs" },
  { id: "R156_mod_dotted_split_slur", file: "src/moderation.js", find: "if (joined.length >= 4 && matchesRootSet(joined, rootSet)) return true;", replace: "if (false) return true;", test: "test-r5-attacks.mjs" },
  { id: "R157_mod_chat_scale_by_seats", file: "src/moderation.js", find: "const seats = Math.max(1, Math.min(32, Number(opts.sameIpSeated) || 1));", replace: "const seats = 1;", test: "test-r5-attacks.mjs" },
  { id: "R158_mm_leave_during_failed_receipt", file: "src/matchmaker.js", find: "if (!this.cancelledInFlight.has(partner.queueToken)) {\n              this.queue.unshift(partner);\n            }", replace: "this.queue.unshift(partner);", test: "test-r5-attacks.mjs" },
  { id: "R159_mm_status_ip_limiter", file: "src/matchmaker.js", find: 'ipBinding: "MATCH_STATUS_IP",', replace: 'ipBinding: "MATCH_STATUS",', test: "test-r5-attacks.mjs" },
  { id: "R160_mm_block_ip_limiter", file: "src/matchmaker.js", find: 'ipBinding: "MATCH_BLOCK_IP",', replace: 'ipBinding: "MATCH_ENQUEUE",', test: "test-r5-attacks.mjs" },
];

function runProc(args, timeoutMs = 15_000) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, args, { stdio: "ignore", windowsHide: true });
    const timer = setTimeout(() => {
      try { child.kill("SIGKILL"); } catch {}
      resolve(124);
    }, timeoutMs);
    child.on("close", (code) => {
      clearTimeout(timer);
      resolve(code ?? 1);
    });
  });
}

// Step 1: Clean baseline of every referenced test file before any mutation.
const uniqueTests = [...new Set(MUTATIONS.map((m) => m.test))];
for (const tf of uniqueTests) {
  const full = join(RELAY_DIR, tf);
  if (!existsSync(full)) {
    console.error(`BASELINE ERROR: missing test file ${tf}`);
    process.exit(1);
  }
  const code = await runProc([full], 20_000);
  if (code !== 0) {
    console.error(`BASELINE ERROR: ${tf} failed unmutated (exit ${code})`);
    process.exit(1);
  }
}
console.log(`Baseline passed cleanly (${uniqueTests.length} test files). Running ${MUTATIONS.length} mutations...`);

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
      const testPath = join(workDir, m.test);
      if (!existsSync(targetPath) || !existsSync(testPath)) {
        results[idx] = { id: m.id, status: "ERR_MISSING", test: m.test };
        continue;
      }
      const orig = readFileSync(targetPath, "utf8").replace(/\r\n/g, "\n");
      if (!orig.includes(m.find)) {
        results[idx] = { id: m.id, status: "ERR_NOT_FOUND", test: m.test };
        continue;
      }
      const mutated = orig.replace(m.find, m.replace);
      if (mutated === orig) {
        results[idx] = { id: m.id, status: "ERR_NOOP", test: m.test };
        continue;
      }
      writeFileSync(targetPath, mutated, "utf8");
      const synCode = await runProc(["--check", targetPath], 5_000);
      if (synCode !== 0) {
        writeFileSync(targetPath, orig, "utf8");
        results[idx] = { id: m.id, status: "ERR_SYNTAX", test: m.test };
        continue;
      }
      const code = await runProc([testPath], 15_000);
      writeFileSync(targetPath, orig, "utf8");
      // R4-B9: timeout (124) is an ERROR, NEVER counted as KILLED!
      const status = code === 124 ? "ERR_TIMEOUT" : code !== 0 ? "KILLED" : "SURVIVED";
      results[idx] = { id: m.id, status, test: m.test };
    }
  } finally {
    rmSync(workDir, { recursive: true, force: true });
  }
}

await Promise.all(Array.from({ length: CONCURRENCY }, () => workerLoop()));

let killed = 0;
let survived = 0;
let errors = 0;
for (const r of results) {
  if (r.status === "KILLED") {
    killed++;
  } else if (r.status === "SURVIVED") {
    survived++;
    console.error(`SURVIVED ${r.id} (${r.test})`);
  } else {
    errors++;
    console.error(`${r.status} ${r.id} (${r.test})`);
  }
}

console.log(`\nMutations: ${killed}/${MUTATIONS.length} killed, ${survived} survived, ${errors} errors`);
process.exit(survived === 0 && errors === 0 ? 0 : 1);
