// "Two Strangers, One Aux" 1-on-1 Matchmaker Durable Object:
// - Server-minted random queue_token returned in POST /enqueue body; required in POST
//   bodies for /status, /leave, and /block (never in URLs).
// - Multiple queue slots per shared address (MAX_QUEUE_SLOTS_PER_IP = 32) so 30 honest
//   users behind one NAT/school/carrier can queue concurrently without stealing each
//   other's tokens (neighbor never receives another user's token).
// - Opaque random 32-char match_receipt stored server-side in Directory (no hash or
//   salt_id ever reaches a client).
// - Single configurable block lifetime (getBlockTtlMs, default 24h; 0 = session-only
//   in memory with zero SQLite writes). Checks candidate pairs under EVERY live salt
//   so blocks always last their full lifetime across salt rotation.
// - Crafted-name / 400 client errors drop the offending user without tripping the vibe
//   circuit breaker. Uses safeSetAlarm and dedicated per-route rate limiters.

import { isAllowedOrigin } from "./public_room.js";
import { sanitizePlainText, containsBlockedWord, containsContactPivot, containsMediaUrl, takeBucketToken } from "./moderation.js";
import { isProcessPairBlocked } from "./pair_blocks.js";
import { DIRECTORY_NAME, getBlockTtlMs } from "./directory.js";
import { MATCH_VIBES, canonicalVibe } from "./vibes.js";
import {
  MIN_SECRET_LEN,
  randomToken,
  hmacSha256Hex,
  constantTimeEqual,
  signInternalAuth,
  clientIpFromRequest,
  normalizeIpForReport,
  readJsonBody,
  jsonResponse,
  safeString,
  safeSetAlarm,
  checkLayeredRateLimit,
} from "./auth_utils.js";

// "anything" plus the six shared vibes (vibes.js); older names map onto them.
export const VIBES = MATCH_VIBES;
export const VIBE_SET = new Set(VIBES);

export const WAIT_TIMEOUT_MS = 30_000;
export const REPAIR_COOLDOWN_MS = 5 * 60_000;
export const MAX_QUEUE_DEPTH = 500;
export const MAX_QUEUE_SLOTS_PER_IP = 32;
export const MAX_QUEUE_SLOTS_PER_48 = 32;
export const MAX_ENQUEUES_PER_WINDOW = 250;
export const RATE_WINDOW_MS = 1_000;
export const CIRCUIT_RETRY_AFTER_S = 5;
export const PER_IP_ENQUEUE_BURST = 35;
export const PER_IP_ENQUEUE_RATE = 5;
// Next cooldown: pairings per address (per vibe) in a rolling minute before its enqueues
// are refused with next_cooldown. Sized for a shared address, not one person.
export const NEXT_WINDOW_MS = 60_000;
export const NEXT_MAX_PER_WINDOW = 30;
const BLOCK_CHECK_BATCH = 25;

const TOKEN_RE = /^[A-Za-z0-9_-]{24,64}$/;
const DIRECT_DO_CALL = Symbol.for("noobify.directDoCall");

export function pairKey(a, b) {
  return a < b ? `${a}\0${b}` : `${b}\0${a}`;
}

export class Matchmaker {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    this.epoch = randomToken(12);
    this.queue = []; // Array<{ queueToken, ipHash, hashesBySalt, saltId, name, enqueuedAt, expiresAt }>
    this.inFlight = new Set();
    this.cancelledInFlight = new Set();
    this.pendingResults = new Map();
    this.matchReceipts = new Map(); // fallback for session-only mode (blockTtlMs === 0)
    this.sessionBlocks = new Set(); // used ONLY when blockTtlMs === 0 (nothing written to SQLite)
    this.recentPairs = new Map();
    this.ipBuckets = new Map();
    this.recentMatches = new Map(); // ipHash -> pairing times in the last NEXT_WINDOW_MS
    this.prefix48Buckets = new Map();
    this.windowTimestamps = [];
    this.circuitOpenUntil = 0;
    this.maxQueueDepth = Number(this.env.MATCH_MAX_QUEUE) || MAX_QUEUE_DEPTH;
    this.maxEnqueuesPerWindow = Number(this.env.MATCH_MAX_RATE) || MAX_ENQUEUES_PER_WINDOW;
    this._saltsCache = null; // { active, salts, fetchedAt }
    this._lastMapPrune = 0;
  }

  _isReady() {
    return !!(
      this.env?.PUBLIC_ROOMS &&
      this.env?.DIRECTORY &&
      typeof this.env?.DIRECTORY_SECRET === "string" &&
      this.env.DIRECTORY_SECRET.length >= MIN_SECRET_LEN
    );
  }

  async _getLiveSalts(now) {
    const ttl = getBlockTtlMs(this.env);
    if (ttl <= 0) return { active: null, salts: [] };
    if (this._saltsCache && this._saltsCache.active && now < this._saltsCache.active.expires_at && now - this._saltsCache.fetchedAt < 60_000) {
      return this._saltsCache;
    }
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    let data;
    if (typeof stub[DIRECT_DO_CALL] === "function") {
      data = await stub[DIRECT_DO_CALL]("directGetLiveSalts", now);
    } else {
      const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "match-block", "salt", "", now);
      const res = await stub.fetch(new Request("https://directory/internal/match-salts", {
        method: "GET",
        headers: { "X-Noobify-Room-Auth": sig },
      }));
      if (!res.ok) throw new Error("salt_unavailable");
      data = await res.json();
    }
    if (!data || !data.active || typeof data.active.salt !== "string") throw new Error("salt_invalid");
    this._saltsCache = { active: data.active, salts: Array.isArray(data.salts) ? data.salts : [data.active], fetchedAt: now };
    return this._saltsCache;
  }

  // Computes keyed HMAC-SHA256 under ALL live salts so a pair blocked under a previous
  // still-live salt is ALWAYS detected across salt rotation (Blocker 3 fix)!
  async _hashIpAllLiveSalts(rawNormIp, now) {
    const ttl = getBlockTtlMs(this.env);
    if (ttl <= 0) {
      const h = await hmacSha256Hex(this.env.DIRECTORY_SECRET, `mb-session:${this.epoch}\0${rawNormIp}`);
      return { ipHash: h, saltId: 0, hashesBySalt: { 0: h } };
    }
    const { active, salts } = await this._getLiveSalts(now);
    const hashesBySalt = {};
    for (const s of salts) {
      hashesBySalt[s.salt_id] = await hmacSha256Hex(this.env.DIRECTORY_SECRET, `mb:${s.salt}\0${rawNormIp}`);
    }
    return { ipHash: hashesBySalt[active.salt_id], saltId: active.salt_id, hashesBySalt };
  }

  // Computes all candidate pairKeys across every shared live salt between two entries.
  _pairKeysAcrossSalts(a, b) {
    const keys = [];
    const seen = new Set();
    for (const [sid, hA] of Object.entries(a.hashesBySalt || {})) {
      const hB = b.hashesBySalt?.[sid];
      if (hA && hB) {
        const k = pairKey(hA, hB);
        if (!seen.has(k)) {
          seen.add(k);
          keys.push(k);
        }
      }
    }
    if (keys.length === 0) keys.push(pairKey(a.ipHash, b.ipHash));
    return keys;
  }

  async _checkBlockedPairs(keys, now) {
    const blocked = new Set();
    if (keys.length === 0) return blocked;
    if (getBlockTtlMs(this.env) <= 0) {
      for (const k of keys) {
        if (this.sessionBlocks.has(k)) blocked.add(k);
      }
      return blocked;
    }
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    if (typeof stub[DIRECT_DO_CALL] === "function") {
      const list = await stub[DIRECT_DO_CALL]("directCheckBlockedPairs", keys, now);
      if (Array.isArray(list)) {
        for (let i = 0; i < list.length; i++) blocked.add(list[i]);
      }
      return blocked;
    }
    for (let i = 0; i < keys.length; i += BLOCK_CHECK_BATCH) {
      const chunk = keys.slice(i, i + BLOCK_CHECK_BATCH);
      const raw = JSON.stringify({ pair_keys: chunk });
      const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "match-block", "check", raw, now);
      const res = await stub.fetch(new Request("https://directory/internal/match-block-check", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
        body: raw,
      }));
      if (!res.ok) throw new Error("block_check_failed");
      const data = await res.json();
      if (Array.isArray(data.blocked)) {
        for (const k of data.blocked) blocked.add(k);
      }
    }
    return blocked;
  }

  async _storeOpaqueReceipt(myHash, peerHash, peerMatchId, saltId, now, activeDoor = null, pinSaltIds = []) {
    if (getBlockTtlMs(this.env) <= 0) {
      return randomToken(32);
    }
    const body = { my_hash: myHash, peer_hash: peerHash, peer_match_id: peerMatchId, salt_id: saltId };
    if (activeDoor) {
      body.active_door = activeDoor;
      body.pin_salts = pinSaltIds;
    }
    const raw = JSON.stringify(body);
    const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "match-block", "receipt", raw, now);
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const res = await stub.fetch(new Request("https://directory/internal/match-receipt", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
    if (!res.ok) throw new Error("receipt_store_failed");
    const data = await res.json();
    return data.receipt_id;
  }

  async _storeOpaqueReceiptsPair(items, now, activeDoor = null, pinSaltIds = []) {
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    if (typeof stub[DIRECT_DO_CALL] === "function") {
      const res = await stub[DIRECT_DO_CALL]("directStoreMatchReceipts", items, now, activeDoor, pinSaltIds);
      if (!res || !res.ok || !Array.isArray(res.receipt_ids)) {
        throw new Error("receipt_store_failed");
      }
      return res.receipt_ids;
    }
    return await Promise.all(
      items.map((it) => this._storeOpaqueReceipt(it.my_hash, it.peer_hash, it.peer_match_id, it.salt_id, now, activeDoor, pinSaltIds)),
    );
  }

  pruneMemory(now) {
    let i = 0;
    while (i < this.queue.length) {
      if (now >= this.queue[i].expiresAt) {
        const [expired] = this.queue.splice(i, 1);
        this.pendingResults.set(expired.queueToken, {
          matched: false,
          reason: "timeout",
          at: now,
          epoch: this.epoch,
        });
      } else {
        i++;
      }
    }
    while (this.windowTimestamps.length > 0 && now - this.windowTimestamps[0] >= RATE_WINDOW_MS) {
      this.windowTimestamps.shift();
    }
    if (now - this._lastMapPrune < 5_000) return;
    this._lastMapPrune = now;
    for (const [k, exp] of this.recentPairs) {
      if (now >= exp) this.recentPairs.delete(k);
    }
    for (const [tok, res] of this.pendingResults) {
      if (now - res.at > 60_000) this.pendingResults.delete(tok);
    }
    for (const [tok, rec] of this.matchReceipts) {
      if (now - rec.at > 30 * 60_000) this.matchReceipts.delete(tok);
    }
    for (const [k, b] of this.ipBuckets) {
      if (!b || now - b.l > 60_000) this.ipBuckets.delete(k);
    }
    for (const [k, times] of this.recentMatches) {
      if (!times.length || now - times[times.length - 1] >= NEXT_WINDOW_MS) this.recentMatches.delete(k);
    }
    for (const [k, b] of this.prefix48Buckets) {
      if (!b || now - b.l > 60_000) this.prefix48Buckets.delete(k);
    }
  }

  checkCircuit(now) {
    if (now < this.circuitOpenUntil) {
      const retry = Math.max(1, Math.ceil((this.circuitOpenUntil - now) / 1000));
      return { open: true, retryAfter: retry };
    }
    if (this.queue.length >= this.maxQueueDepth || this.windowTimestamps.length >= this.maxEnqueuesPerWindow) {
      this.circuitOpenUntil = now + CIRCUIT_RETRY_AFTER_S * 1000;
      return { open: true, retryAfter: CIRCUIT_RETRY_AFTER_S };
    }
    return { open: false, retryAfter: 0 };
  }

  canPairLocal(a, b, now) {
    if (a.queueToken === b.queueToken) return false;
    if (a.ipHash === b.ipHash) return false;
    // Advisory fix: also check in-memory normalized IP so a daily salt rotation never pairs
    // someone with their own address!
    if (a.normIp && b.normIp && a.normIp === b.normIp) return false;
    if (this.inFlight.has(a.queueToken) || this.inFlight.has(b.queueToken)) return false;
    const key = pairKey(a.ipHash, b.ipHash);
    const cooldownExp = this.recentPairs.get(key);
    if (cooldownExp && now < cooldownExp) return false;
    // A pair one of them reported in a duet (any vibe) is never matched again in this process.
    if (a.procHash && b.procHash && isProcessPairBlocked(pairKey(a.procHash, b.procHash), now)) return false;
    return true;
  }

  // What the duet room needs to block this pair if one reports the other: the pair key and
  // each side's hash under every live salt they share, and the process-wide pair key.
  _duetBlockInfo(a, b) {
    const keys = [];
    for (const [sid, hA] of Object.entries(a.hashesBySalt || {})) {
      const hB = b.hashesBySalt?.[sid];
      if (hA && hB) keys.push({ k: pairKey(hA, hB), s: Number(sid), a: hA, b: hB });
    }
    return { keys: keys.slice(0, 8), proc: a.procHash && b.procHash ? pairKey(a.procHash, b.procHash) : "" };
  }

  async mintDuetPair(a, b, now) {
    if (!this._isReady()) {
      throw new Error("not_configured");
    }
    const door = "duet_" + randomToken(16);
    const stub = this.env.PUBLIC_ROOMS.get(this.env.PUBLIC_ROOMS.idFromName(door));
    if (typeof stub[DIRECT_DO_CALL] === "function") {
      const dirStub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
      const d = await stub[DIRECT_DO_CALL]("directInitDuetPair", {
        door,
        nameA: a.name,
        nameB: b.name,
        block: this._duetBlockInfo(a, b),
        now,
        skipDirectoryRegister: typeof dirStub[DIRECT_DO_CALL] === "function",
      });
      if (d && d.status === 400) {
        const err = new Error("client_rejected");
        err.clientError = true;
        throw err;
      }
      if (!d || !d.ok) throw new Error("ticket_mint_failed");
      return {
        door,
        aTicket: d.a_ticket,
        aExp: d.expires_at,
        bTicket: d.b_ticket,
        bExp: d.expires_at,
      };
    }
    const secret = this.env.DIRECTORY_SECRET;

    const raw = JSON.stringify({ door, name_a: a.name, name_b: b.name, block: this._duetBlockInfo(a, b) });
    const sig = await signInternalAuth(secret, "duet-init", door, raw, now);
    const res = await stub.fetch(new Request("https://public-room/internal/duet-init", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "X-Noobify-Door": door,
        "X-Noobify-Room-Auth": sig,
      },
      body: raw,
    }));
    if (res.status === 400) {
      const err = new Error("client_rejected");
      err.clientError = true;
      throw err;
    }
    if (!res.ok) throw new Error("ticket_mint_failed");
    const d = await res.json();
    return {
      door,
      aTicket: d.a_ticket,
      aExp: d.expires_at,
      bTicket: d.b_ticket,
      bExp: d.expires_at,
    };
  }

  async scheduleAlarm(now = Date.now()) {
    if (this.queue.length === 0) {
      if (this.state?.storage?.deleteAlarm) await this.state.storage.deleteAlarm();
      return;
    }
    const nextExp = Math.min(...this.queue.map((q) => q.expiresAt));
    await safeSetAlarm(this.state?.storage, nextExp, now, 1000);
  }

  async fetch(request) {
    const url = new URL(request.url);
    const now = Date.now();
    this.pruneMemory(now);

    if (!isAllowedOrigin(request, this.env)) {
      return jsonResponse({ error: "origin_not_allowed" }, 403);
    }

    if (!this._isReady()) {
      return jsonResponse({ error: "not_configured" }, 503);
    }

    if (url.pathname === "/enqueue" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      return await this._handleEnqueue(request, parsed, now);
    }

    return await this._fetchOther(request, url, now);
  }

  async directEnqueue(request, parsed) {
    const now = Date.now();
    this.pruneMemory(now);
    if (!isAllowedOrigin(request, this.env)) {
      return jsonResponse({ error: "origin_not_allowed" }, 403);
    }
    if (!this._isReady()) {
      return jsonResponse({ error: "not_configured" }, 503);
    }
    return await this._handleEnqueue(request, parsed, now);
  }

  async _handleEnqueue(request, parsed, now) {

      const normIp = clientIpFromRequest(request);
      const prefix48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
      let ipHash;
      let saltId;
      let hashesBySalt;
      try {
        ({ ipHash, saltId, hashesBySalt } = await this._hashIpAllLiveSalts(normIp, now));
      } catch {
        return jsonResponse({ error: "not_configured" }, 503);
      }

      const nextMax = Number(this.env.MATCH_NEXT_MAX) || NEXT_MAX_PER_WINDOW;
      const recent = (this.recentMatches.get(ipHash) || []).filter((t) => now - t < NEXT_WINDOW_MS);
      if (recent.length >= nextMax) {
        const retry = Math.max(1, Math.ceil((recent[0] + NEXT_WINDOW_MS - now) / 1000));
        return jsonResponse({ error: "next_cooldown", retry_after: retry }, 429, { "retry-after": String(retry) });
      }

      const ipBurst = Number(this.env.MATCH_IP_BURST) || PER_IP_ENQUEUE_BURST;
      const ipRate = Number(this.env.MATCH_IP_RATE) || PER_IP_ENQUEUE_RATE;
      const ipRes = takeBucketToken(this.ipBuckets.get(ipHash), ipBurst, ipRate, now, 1);
      this.ipBuckets.set(ipHash, ipRes.state);
      if (!ipRes.allowed) {
        return jsonResponse({ error: "rate_limited", retry_after: 2 }, 429, { "retry-after": "2" });
      }
      // R4-B2a: also rate-limit per IPv6 /48 so 1 abuser with 8 /64s in one home prefix
      // cannot flood the vibe or trip the circuit breaker!
      if (prefix48 && prefix48 !== normIp) {
        const p48Res = takeBucketToken(this.prefix48Buckets.get(prefix48), ipBurst, ipRate, now, 1);
        this.prefix48Buckets.set(prefix48, p48Res.state);
        if (!p48Res.allowed) {
          return jsonResponse({ error: "rate_limited", retry_after: 2 }, 429, { "retry-after": "2" });
        }
      }

      const cb = this.checkCircuit(now);
      if (cb.open) {
        return jsonResponse(
          { error: "matchmaker_busy", retry_after: cb.retryAfter },
          503,
          { "retry-after": String(cb.retryAfter) },
        );
      }

      const rawName = safeString(parsed.body.name, "Stranger");
      const name = sanitizePlainText(rawName, 32) || "Stranger";
      if (containsBlockedWord(name) || containsContactPivot(name) || containsMediaUrl(name)) {
        return jsonResponse({ error: "blocked_name" }, 400);
      }

      // If caller presents their own existing queue_token, refresh their slot.
      const suppliedTok = safeString(parsed.body.queue_token);
      if (suppliedTok) {
        const idx = this.queue.findIndex((q) => q.ipHash === ipHash && constantTimeEqual(suppliedTok, q.queueToken));
        if (idx !== -1) {
          this.queue[idx].name = name;
          this.queue[idx].expiresAt = now + WAIT_TIMEOUT_MS;
          return jsonResponse({
            status: "waiting",
            queue_token: this.queue[idx].queueToken,
            epoch: this.epoch,
            position: idx + 1,
            expires_at: this.queue[idx].expiresAt,
          });
        }
      }

      // Blocker 5 + R4-B2a fix: allow up to 32 concurrent slots per shared address AND per /48
      // so 30 honest classmates behind one IP succeed while 8 /64s in one /48 cannot shut a vibe!
      const sameIpSlots = this.queue.filter((q) => q.ipHash === ipHash).length;
      if (sameIpSlots >= MAX_QUEUE_SLOTS_PER_IP) {
        return jsonResponse({ error: "too_many_queued_from_ip" }, 429);
      }
      if (prefix48 && prefix48 !== normIp) {
        const same48Slots = this.queue.filter((q) => q.prefix48 === prefix48).length;
        if (same48Slots >= MAX_QUEUE_SLOTS_PER_48) {
          return jsonResponse({ error: "too_many_queued_from_prefix" }, 429);
        }
      }

      // R4-B2a: count ONLY accepted enqueues toward the vibe circuit breaker!
      this.windowTimestamps.push(now);

      const queueToken = randomToken(32);
      // Same in every vibe and across salts: the key a reported pair is blocked under in this process.
      const procHash = await hmacSha256Hex(this.env.DIRECTORY_SECRET, `mb-proc\0${normIp}`);
      const entry = { queueToken, ipHash, normIp, prefix48, saltId, hashesBySalt, procHash, name, enqueuedAt: now, expiresAt: now + WAIT_TIMEOUT_MS };

      // Check ALL eligible local candidates across ALL live salts in batches of 25!
      const localCandidates = this.queue.filter((q) => this.canPairLocal(q, entry, now));
      let blockedKeys = new Set();
      if (localCandidates.length > 0) {
        const allKeys = [];
        for (const c of localCandidates) {
          for (const k of this._pairKeysAcrossSalts(c, entry)) allKeys.push(k);
        }
        try {
          blockedKeys = await this._checkBlockedPairs(allKeys, now);
        } catch {
          return jsonResponse({ error: "matchmaker_busy", retry_after: CIRCUIT_RETRY_AFTER_S }, 503, { "retry-after": String(CIRCUIT_RETRY_AFTER_S) });
        }
      }

      const isPairBlocked = (cand) => this._pairKeysAcrossSalts(cand, entry).some((k) => blockedKeys.has(k));
      const partnerIdx = this.queue.findIndex((q) => this.canPairLocal(q, entry, now) && !isPairBlocked(q));

      if (partnerIdx !== -1) {
        const [partner] = this.queue.splice(partnerIdx, 1);
        this.inFlight.add(partner.queueToken);
        this.inFlight.add(entry.queueToken);

        const exactKeys = this._pairKeysAcrossSalts(partner, entry);
        if (!localCandidates.some((c) => c.queueToken === partner.queueToken)) {
          try {
            const finalBlocked = await this._checkBlockedPairs(exactKeys, now);
            if (exactKeys.some((k) => finalBlocked.has(k))) {
              this.inFlight.delete(partner.queueToken);
              this.inFlight.delete(entry.queueToken);
              if (!this.cancelledInFlight.has(partner.queueToken)) this.queue.unshift(partner);
              this.cancelledInFlight.delete(partner.queueToken);
              this.cancelledInFlight.delete(entry.queueToken);
              this.queue.push(entry);
              await this.scheduleAlarm(now);
              return jsonResponse({
                status: "waiting",
                queue_token: entry.queueToken,
                epoch: this.epoch,
                position: this.queue.length,
                expires_at: entry.expiresAt,
              });
            }
          } catch {
            this.inFlight.delete(partner.queueToken);
            this.inFlight.delete(entry.queueToken);
            if (!this.cancelledInFlight.has(partner.queueToken)) this.queue.unshift(partner);
            this.cancelledInFlight.delete(partner.queueToken);
            this.cancelledInFlight.delete(entry.queueToken);
            return jsonResponse({ error: "matchmaker_busy", retry_after: CIRCUIT_RETRY_AFTER_S }, 503, { "retry-after": String(CIRCUIT_RETRY_AFTER_S) });
          }
        }

        let pair;
        try {
          pair = await this.mintDuetPair(partner, entry, now);
        } catch (err) {
          this.inFlight.delete(partner.queueToken);
          this.inFlight.delete(entry.queueToken);
          if (!this.cancelledInFlight.has(partner.queueToken)) {
            this.queue.unshift(partner);
          }
          this.cancelledInFlight.delete(partner.queueToken);
          this.cancelledInFlight.delete(entry.queueToken);
          // Blocker 6 fix: client 400 error drops offending user WITHOUT tripping the circuit breaker!
          if (err && err.clientError) {
            return jsonResponse({ error: "invalid_request" }, 400);
          }
          this.circuitOpenUntil = now + CIRCUIT_RETRY_AFTER_S * 1000;
          return jsonResponse(
            { error: "matchmaker_busy", retry_after: CIRCUIT_RETRY_AFTER_S },
            503,
            { "retry-after": String(CIRCUIT_RETRY_AFTER_S) },
          );
        }

        // R4-B3: keep partner & entry in inFlight through receipt storage so /status reports
        // "matching", /leave during receipt storage cancels cleanly, and receipt failures
        // catch and restore partner to the queue!
        const aPeerMatchId = randomToken(12);
        const bPeerMatchId = randomToken(12);

        let aReceiptId;
        let bReceiptId;
        const sharedSaltId = entry.saltId;
        let finalPartnerHash = partner.ipHash;
        if (!this.cancelledInFlight.has(partner.queueToken)) {
          try {
            // Round 6 item 2 fix: always hash both users under ONE shared salt so a salt
            // rotation between two waiters never mixes hashes from different salts!
            let partnerHashForShared = partner.saltId === sharedSaltId
              ? partner.ipHash
              : partner.hashesBySalt?.[sharedSaltId] || null;
            if (!partnerHashForShared && sharedSaltId != null && sharedSaltId !== 0) {
              const { salts } = await this._getLiveSalts(now);
              const sharedSaltObj = salts.find((s) => s.salt_id === sharedSaltId);
              if (sharedSaltObj) {
                partnerHashForShared = await hmacSha256Hex(this.env.DIRECTORY_SECRET, `mb:${sharedSaltObj.salt}\0${partner.normIp}`);
              }
            }
            if (partnerHashForShared) finalPartnerHash = partnerHashForShared;
            [aReceiptId, bReceiptId] = await this._storeOpaqueReceiptsPair([
              { my_hash: finalPartnerHash, peer_hash: entry.ipHash, peer_match_id: aPeerMatchId, salt_id: sharedSaltId },
              { my_hash: entry.ipHash, peer_hash: finalPartnerHash, peer_match_id: bPeerMatchId, salt_id: sharedSaltId },
            ], now, pair.door, this._duetBlockInfo(entry, partner).keys.map((x) => x.s));
          } catch {
            this.inFlight.delete(partner.queueToken);
            this.inFlight.delete(entry.queueToken);
            if (!this.cancelledInFlight.has(partner.queueToken)) {
              this.queue.unshift(partner);
            }
            this.cancelledInFlight.delete(partner.queueToken);
            this.cancelledInFlight.delete(entry.queueToken);
            return jsonResponse(
              { error: "matchmaker_busy", retry_after: CIRCUIT_RETRY_AFTER_S },
              503,
              { "retry-after": String(CIRCUIT_RETRY_AFTER_S) },
            );
          }
        }

        this.inFlight.delete(partner.queueToken);
        this.inFlight.delete(entry.queueToken);

        if (this.cancelledInFlight.has(partner.queueToken)) {
          this.cancelledInFlight.delete(partner.queueToken);
          this.cancelledInFlight.delete(entry.queueToken);
          this.queue.push(entry);
          await this.scheduleAlarm(now);
          return jsonResponse({
            status: "waiting",
            queue_token: entry.queueToken,
            epoch: this.epoch,
            position: this.queue.length,
            expires_at: entry.expiresAt,
          });
        }
        this.cancelledInFlight.delete(entry.queueToken);

        this.recentPairs.set(pairKey(finalPartnerHash, entry.ipHash), now + REPAIR_COOLDOWN_MS);
        for (const h of [finalPartnerHash, entry.ipHash]) {
          const times = (this.recentMatches.get(h) || []).filter((t) => now - t < NEXT_WINDOW_MS);
          times.push(now);
          this.recentMatches.set(h, times);
        }
        this.matchReceipts.set(partner.queueToken, {
          receiptId: aReceiptId,
          peerMatchId: aPeerMatchId,
          myIpHash: finalPartnerHash,
          peerIpHash: entry.ipHash,
          saltId: sharedSaltId,
          at: now,
        });
        this.matchReceipts.set(entry.queueToken, {
          receiptId: bReceiptId,
          peerMatchId: bPeerMatchId,
          myIpHash: entry.ipHash,
          peerIpHash: finalPartnerHash,
          saltId: sharedSaltId,
          at: now,
        });

        this.pendingResults.set(partner.queueToken, {
          matched: true,
          door: pair.door,
          ticket: pair.aTicket,
          expires_at: pair.aExp,
          peer_match_id: aPeerMatchId,
          match_receipt: aReceiptId,
          peer_name: entry.name,
          at: now,
          epoch: this.epoch,
        });

        await this.scheduleAlarm(now);
        return jsonResponse({
          status: "matched",
          queue_token: entry.queueToken,
          epoch: this.epoch,
          door: pair.door,
          ticket: pair.bTicket,
          expires_at: pair.bExp,
          peer_match_id: bPeerMatchId,
          match_receipt: bReceiptId,
          peer_name: partner.name,
        });
      }

      this.queue.push(entry);
      await this.scheduleAlarm(now);
      return jsonResponse({
        status: "waiting",
        queue_token: entry.queueToken,
        epoch: this.epoch,
        position: this.queue.length,
        expires_at: entry.expiresAt,
      });
  }

  async _fetchOther(request, url, now) {
    if (url.pathname === "/status") {
      if (request.method !== "POST") {
        return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
      }
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const queueToken = safeString(parsed.body.queue_token);
      const clientEpoch = safeString(parsed.body.epoch);
      if (!TOKEN_RE.test(queueToken)) return jsonResponse({ error: "invalid_queue_token" }, 400);

      if (clientEpoch && clientEpoch !== this.epoch) {
        return jsonResponse({
          error: "matchmaker_restarted",
          recover: "rejoin",
          epoch: this.epoch,
        }, 409);
      }

      const res = this.pendingResults.get(queueToken);
      if (res) {
        this.pendingResults.delete(queueToken);
        if (res.matched) {
          return jsonResponse({ status: "matched", ...res });
        }
        return jsonResponse({ status: "timeout", reason: res.reason, epoch: this.epoch });
      }

      const idx = this.queue.findIndex((q) => q.queueToken === queueToken);
      if (idx !== -1) {
        return jsonResponse({
          status: "waiting",
          epoch: this.epoch,
          position: idx + 1,
          expires_at: this.queue[idx].expiresAt,
        });
      }

      // R4-B3: report "matching" while partner is in-flight so polling never returns not_queued!
      if (this.inFlight.has(queueToken)) {
        return jsonResponse({ status: "matching", epoch: this.epoch });
      }

      return jsonResponse({ status: "not_queued", recover: "rejoin", epoch: this.epoch }, 404);
    }

    if (url.pathname === "/leave" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const queueToken = safeString(parsed.body.queue_token);
      if (!TOKEN_RE.test(queueToken)) return jsonResponse({ error: "invalid_queue_token" }, 400);
      if (this.inFlight.has(queueToken)) {
        this.cancelledInFlight.add(queueToken);
        return jsonResponse({ ok: true, removed: true });
      }
      const before = this.queue.length;
      this.queue = this.queue.filter((q) => q.queueToken !== queueToken);
      this.pendingResults.delete(queueToken);
      await this.scheduleAlarm(now);
      return jsonResponse({ ok: true, removed: this.queue.length < before });
    }

    // POST /block: resolves opaque match_receipt server-side in Directory (or in-memory if TTL === 0).
    if (url.pathname === "/block" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const queueToken = safeString(parsed.body.queue_token);
      const peerMatchId = safeString(parsed.body.peer_match_id);
      const receiptId = safeString(parsed.body.match_receipt);
      if (!peerMatchId) return jsonResponse({ error: "invalid_block_request" }, 400);

      // Session-only mode (MATCH_BLOCK_TTL_MS === 0): zero SQLite writes!
      if (getBlockTtlMs(this.env) <= 0) {
        const rec = TOKEN_RE.test(queueToken) ? this.matchReceipts.get(queueToken) : null;
        if (!rec || rec.peerMatchId !== peerMatchId) {
          return jsonResponse({ error: "not_a_match_participant" }, 403);
        }
        this.sessionBlocks.add(pairKey(rec.myIpHash, rec.peerIpHash));
        return jsonResponse({ ok: true, expires_at: 0, session_only: true });
      }

      // Look up opaque receipt_id (from caller or in-memory receipt cache) in Directory!
      const effectiveReceipt = receiptId || (TOKEN_RE.test(queueToken) ? this.matchReceipts.get(queueToken)?.receiptId : "") || "";
      if (!TOKEN_RE.test(effectiveReceipt)) {
        return jsonResponse({ error: "not_a_match_participant" }, 403);
      }
      const raw = JSON.stringify({ receipt_id: effectiveReceipt, peer_match_id: peerMatchId });
      const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "match-block", "by-receipt", raw, now);
      const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
      const addRes = await stub.fetch(new Request("https://directory/internal/match-block-by-receipt", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
        body: raw,
      }));
      if (!addRes.ok) {
        const err = await addRes.json().catch(() => ({ error: "block_failed" }));
        return jsonResponse(err, addRes.status);
      }
      const data = await addRes.json();
      return jsonResponse({ ok: true, expires_at: data.expires_at, ...(data.extended === false ? { extended: false } : {}) });
    }

    return jsonResponse({ error: "not_found" }, 404);
  }

  async alarm() {
    const now = Date.now();
    this.pruneMemory(now);
    await this.scheduleAlarm(now);
  }
}

export async function routeMatchmaker(request, env, url) {
  const m = url.pathname.match(/^\/api\/match\/([a-z]+)\/(enqueue|status|leave|block)$/);
  if (!m) return null;
  const [, rawVibe, action] = m;
  // Older names (chill, house, citypop, rock, phonk) share the queue of their new vibe.
  const vibe = canonicalVibe(rawVibe);
  if (!vibe || !VIBE_SET.has(vibe)) {
    return jsonResponse({ error: "invalid_vibe", vibes: VIBES }, 400);
  }
  const parsed = request.method === "POST" ? await readJsonBody(request) : null;
  if (parsed && !parsed.ok) {
    return jsonResponse({ error: parsed.error }, parsed.status);
  }
  // R5-B1: 3-tier rate limiting (1) caller token limit, (2) per-IP limit sized for 30 users,
  // (3) per-/48 prefix limit for IPv6. A caller-supplied random token NEVER decides alone!
  const ip = clientIpFromRequest(request);
  const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
  let allowed = false;
  if (action === "status" || action === "leave") {
    const tok = parsed?.body && TOKEN_RE.test(safeString(parsed.body.queue_token))
      ? `tok:${parsed.body.queue_token}`
      : null;
    allowed = await checkLayeredRateLimit(env, {
      tokenBinding: tok ? "MATCH_STATUS" : null,
      tokenKey: tok,
      ipBinding: "MATCH_STATUS_IP",
      ipKey: ip,
      prefix48Key: p48,
    });
  } else if (action === "block") {
    const rKey = parsed?.body && TOKEN_RE.test(safeString(parsed.body.match_receipt || parsed.body.queue_token))
      ? `blk:${parsed.body.match_receipt || parsed.body.queue_token}`
      : null;
    allowed = await checkLayeredRateLimit(env, {
      tokenBinding: rKey ? "MATCH_ENQUEUE" : null,
      tokenKey: rKey,
      ipBinding: "MATCH_BLOCK_IP",
      ipKey: ip,
      prefix48Key: p48,
    });
  } else {
    allowed = await checkLayeredRateLimit(env, {
      ipBinding: "MATCH_ENQUEUE",
      ipKey: ip,
      prefix48Key: p48,
    });
  }
  if (!allowed) {
    return jsonResponse({ error: "rate_limited" }, 429);
  }
  const stub = env.MATCHMAKER.get(env.MATCHMAKER.idFromName(`vibe:${vibe}`));
  if (action === "enqueue" && request.method === "POST" && typeof stub[DIRECT_DO_CALL] === "function") {
    return await stub[DIRECT_DO_CALL]("directEnqueue", request, parsed);
  }
  const target = new URL(`https://matchmaker/${action}`);
  const init = {
    method: request.method,
    headers: new Headers(request.headers),
  };
  if (request.method === "POST") {
    init.body = parsed.raw || "{}";
  }
  return await stub.fetch(new Request(target.toString(), init));
}
