// "Two Strangers, One Aux" 1-on-1 Matchmaker Durable Object:
// - Server-minted random queue_token returned in POST /enqueue body; required in POST
//   bodies for /status, /leave, and /block (never in URLs). Never handed to a neighbor
//   at the same IP unless they already present the exact token.
// - Partners see only a per-match opaque peer_match_id and a signed match_receipt
//   (survives Matchmaker eviction for /block).
// - Keyed HMAC-SHA256 address hashing with Directory's rotating salt (24h block TTL,
//   re-block does not extend expiry); candidate checks batched by 25 and exact pair
//   re-checked after final await.
// - In-flight pairing lock + post-await re-check prevents pairing races.
// - Fail-closed when PUBLIC_ROOMS, DIRECTORY, or DIRECTORY_SECRET (< 32 chars) is missing.
// - Per-address rate limit (pruned in pruneMemory) + global circuit breaker (503 + Retry-After).

import { isAllowedOrigin } from "./public_room.js";
import { sanitizePlainText, containsBlockedWord, takeBucketToken } from "./moderation.js";
import { DIRECTORY_NAME, MATCH_BLOCK_TTL_MS } from "./directory.js";
import {
  MIN_SECRET_LEN,
  randomToken,
  hmacSha256Hex,
  constantTimeEqual,
  signInternalAuth,
  signSignedPayload,
  verifySignedPayload,
  clientIpFromRequest,
  readJsonBody,
  jsonResponse,
  safeString,
} from "./auth_utils.js";

export const VIBES = Object.freeze(["anything", "chill", "hiphop", "house", "citypop", "phonk", "rock"]);
export const VIBE_SET = new Set(VIBES);

export const WAIT_TIMEOUT_MS = 30_000;
export const REPAIR_COOLDOWN_MS = 5 * 60_000;
export const MAX_QUEUE_DEPTH = 500;
export const MAX_ENQUEUES_PER_WINDOW = 250;
export const RATE_WINDOW_MS = 1_000;
export const CIRCUIT_RETRY_AFTER_S = 5;
export const PER_IP_ENQUEUE_BURST = 6;
export const PER_IP_ENQUEUE_RATE = 1;
const BLOCK_CHECK_BATCH = 25;

const TOKEN_RE = /^[A-Za-z0-9_-]{24,64}$/;

export function pairKey(a, b) {
  return a < b ? `${a}\0${b}` : `${b}\0${a}`;
}

export class Matchmaker {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    this.epoch = randomToken(12);
    this.queue = []; // Array<{ queueToken, ipHash, saltId, name, enqueuedAt, expiresAt }>
    this.inFlight = new Set();
    this.cancelledInFlight = new Set();
    this.pendingResults = new Map();
    this.matchReceipts = new Map();
    this.recentPairs = new Map();
    this.ipBuckets = new Map();
    this.windowTimestamps = [];
    this.circuitOpenUntil = 0;
    this.maxQueueDepth = Number(this.env.MATCH_MAX_QUEUE) || MAX_QUEUE_DEPTH;
    this.maxEnqueuesPerWindow = Number(this.env.MATCH_MAX_RATE) || MAX_ENQUEUES_PER_WINDOW;
    this._saltInfo = null; // { salt_id, salt, expires_at }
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

  async _getBlockSalt(now) {
    if (this._saltInfo && now < this._saltInfo.expires_at) return this._saltInfo;
    const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "match-block", "salt", "", now);
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    const res = await stub.fetch(new Request("https://directory/internal/match-salt", {
      method: "GET",
      headers: { "X-Noobify-Room-Auth": sig },
    }));
    if (!res.ok) throw new Error("salt_unavailable");
    const data = await res.json();
    if (typeof data.salt !== "string" || data.salt.length < 16) throw new Error("salt_invalid");
    this._saltInfo = {
      salt_id: Number(data.salt_id),
      salt: data.salt,
      expires_at: Number(data.expires_at),
    };
    return this._saltInfo;
  }

  // Keyed HMAC-SHA256 with Worker secret + rotating salt (prevents offline IPv4 brute force).
  async _hashIp(rawNormIp, now) {
    const info = await this._getBlockSalt(now);
    const ipHash = await hmacSha256Hex(this.env.DIRECTORY_SECRET, `mb:${info.salt}\0${rawNormIp}`);
    return { ipHash, saltId: info.salt_id };
  }

  // Batches candidate block checks by 25 so large queues NEVER exceed Directory's 4 KB body cap.
  async _checkBlockedPairs(keys, now) {
    const blocked = new Set();
    if (keys.length === 0) return blocked;
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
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

  async _addBlock(pairKeyStr, blockerHash, saltId, now) {
    const raw = JSON.stringify({ pair_key: pairKeyStr, blocker_hash: blockerHash, salt_id: saltId });
    const sig = await signInternalAuth(this.env.DIRECTORY_SECRET, "match-block", "add", raw, now);
    const stub = this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(DIRECTORY_NAME));
    return await stub.fetch(new Request("https://directory/internal/match-block", {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig },
      body: raw,
    }));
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
    // Prune stale per-IP rate buckets so memory never grows unbounded.
    for (const [k, b] of this.ipBuckets) {
      if (!b || now - b.l > 60_000) this.ipBuckets.delete(k);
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
    if (this.inFlight.has(a.queueToken) || this.inFlight.has(b.queueToken)) return false;
    const key = pairKey(a.ipHash, b.ipHash);
    const cooldownExp = this.recentPairs.get(key);
    if (cooldownExp && now < cooldownExp) return false;
    return true;
  }

  async mintDuetPair(a, b, now) {
    if (!this._isReady()) {
      throw new Error("not_configured");
    }
    const door = "duet_" + randomToken(16);
    const stub = this.env.PUBLIC_ROOMS.get(this.env.PUBLIC_ROOMS.idFromName(door));
    const secret = this.env.DIRECTORY_SECRET;

    const raw = JSON.stringify({ door, name_a: a.name, name_b: b.name });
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

  async scheduleAlarm() {
    if (this.queue.length === 0) {
      if (this.state?.storage?.deleteAlarm) await this.state.storage.deleteAlarm();
      return;
    }
    const nextExp = Math.min(...this.queue.map((q) => q.expiresAt));
    if (this.state?.storage?.setAlarm) await this.state.storage.setAlarm(nextExp);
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

    // POST /enqueue: enter FIFO queue or pair immediately; returns server-minted queue_token.
    if (url.pathname === "/enqueue" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);

      const normIp = clientIpFromRequest(request);
      let ipHash;
      let saltId;
      try {
        ({ ipHash, saltId } = await this._hashIp(normIp, now));
      } catch {
        return jsonResponse({ error: "not_configured" }, 503);
      }

      const ipBurst = Number(this.env.MATCH_IP_BURST) || PER_IP_ENQUEUE_BURST;
      const ipRate = Number(this.env.MATCH_IP_RATE) || PER_IP_ENQUEUE_RATE;
      const ipRes = takeBucketToken(this.ipBuckets.get(ipHash), ipBurst, ipRate, now, 1);
      this.ipBuckets.set(ipHash, ipRes.state);
      if (!ipRes.allowed) {
        return jsonResponse({ error: "rate_limited", retry_after: 2 }, 429, { "retry-after": "2" });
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
      if (containsBlockedWord(name)) {
        return jsonResponse({ error: "blocked_name" }, 400);
      }

      this.windowTimestamps.push(now);

      // Blocker 3 fix: NEVER hand an existing waiter's queue_token to another caller at the same IP!
      // Only refresh if the caller already presents the exact existing queue_token.
      const existingIdx = this.queue.findIndex((q) => q.ipHash === ipHash);
      if (existingIdx !== -1) {
        const suppliedTok = safeString(parsed.body.queue_token);
        if (suppliedTok && constantTimeEqual(suppliedTok, this.queue[existingIdx].queueToken)) {
          this.queue[existingIdx].name = name;
          this.queue[existingIdx].expiresAt = now + WAIT_TIMEOUT_MS;
          return jsonResponse({
            status: "waiting",
            queue_token: this.queue[existingIdx].queueToken,
            epoch: this.epoch,
            position: existingIdx + 1,
            expires_at: this.queue[existingIdx].expiresAt,
          });
        }
        return jsonResponse({ error: "already_queued" }, 409);
      }

      const queueToken = randomToken(32);
      const entry = { queueToken, ipHash, saltId, name, enqueuedAt: now, expiresAt: now + WAIT_TIMEOUT_MS };

      // Check ALL eligible local candidates in batches of 25 (never > 4 KB).
      const localCandidates = this.queue.filter((q) => this.canPairLocal(q, entry, now));
      let blockedKeys = new Set();
      if (localCandidates.length > 0) {
        const candidateKeys = localCandidates.map((c) => pairKey(c.ipHash, ipHash));
        try {
          blockedKeys = await this._checkBlockedPairs(candidateKeys, now);
        } catch {
          return jsonResponse({ error: "matchmaker_busy", retry_after: CIRCUIT_RETRY_AFTER_S }, 503, { "retry-after": String(CIRCUIT_RETRY_AFTER_S) });
        }
      }

      // Re-scan live queue after async check.
      const partnerIdx = this.queue.findIndex(
        (q) => this.canPairLocal(q, entry, now) && !blockedKeys.has(pairKey(q.ipHash, ipHash)),
      );

      if (partnerIdx !== -1) {
        const [partner] = this.queue.splice(partnerIdx, 1);
        this.inFlight.add(partner.queueToken);
        this.inFlight.add(entry.queueToken);

        // Final exact-pair block check if partner arrived while we were awaiting!
        const exactKey = pairKey(partner.ipHash, entry.ipHash);
        if (!localCandidates.some((c) => c.queueToken === partner.queueToken)) {
          try {
            const finalBlocked = await this._checkBlockedPairs([exactKey], now);
            if (finalBlocked.has(exactKey)) {
              this.inFlight.delete(partner.queueToken);
              this.inFlight.delete(entry.queueToken);
              if (!this.cancelledInFlight.has(partner.queueToken)) this.queue.unshift(partner);
              this.cancelledInFlight.delete(partner.queueToken);
              this.cancelledInFlight.delete(entry.queueToken);
              this.queue.push(entry);
              await this.scheduleAlarm();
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
        } catch {
          this.inFlight.delete(partner.queueToken);
          this.inFlight.delete(entry.queueToken);
          if (!this.cancelledInFlight.has(partner.queueToken)) {
            this.queue.unshift(partner);
          }
          this.cancelledInFlight.delete(partner.queueToken);
          this.cancelledInFlight.delete(entry.queueToken);
          this.circuitOpenUntil = now + CIRCUIT_RETRY_AFTER_S * 1000;
          return jsonResponse(
            { error: "matchmaker_busy", retry_after: CIRCUIT_RETRY_AFTER_S },
            503,
            { "retry-after": String(CIRCUIT_RETRY_AFTER_S) },
          );
        }

        this.inFlight.delete(partner.queueToken);
        this.inFlight.delete(entry.queueToken);

        if (this.cancelledInFlight.has(partner.queueToken)) {
          this.cancelledInFlight.delete(partner.queueToken);
          this.cancelledInFlight.delete(entry.queueToken);
          this.queue.push(entry);
          await this.scheduleAlarm();
          return jsonResponse({
            status: "waiting",
            queue_token: entry.queueToken,
            epoch: this.epoch,
            position: this.queue.length,
            expires_at: entry.expiresAt,
          });
        }
        this.cancelledInFlight.delete(entry.queueToken);

        const aPeerMatchId = randomToken(12);
        const bPeerMatchId = randomToken(12);
        const receiptExp = now + MATCH_BLOCK_TTL_MS;

        // Signed receipts survive Matchmaker DO eviction so /block always works for participants!
        const [aReceipt, bReceipt] = await Promise.all([
          signSignedPayload(this.env.DIRECTORY_SECRET, "match-receipt", {
            peer_match_id: aPeerMatchId,
            my_hash: partner.ipHash,
            peer_hash: entry.ipHash,
            salt_id: partner.saltId,
            exp: receiptExp,
          }),
          signSignedPayload(this.env.DIRECTORY_SECRET, "match-receipt", {
            peer_match_id: bPeerMatchId,
            my_hash: entry.ipHash,
            peer_hash: partner.ipHash,
            salt_id: entry.saltId,
            exp: receiptExp,
          }),
        ]);

        this.recentPairs.set(exactKey, now + REPAIR_COOLDOWN_MS);
        this.matchReceipts.set(partner.queueToken, {
          peerMatchId: aPeerMatchId,
          myIpHash: partner.ipHash,
          peerIpHash: entry.ipHash,
          saltId: partner.saltId,
          at: now,
        });
        this.matchReceipts.set(entry.queueToken, {
          peerMatchId: bPeerMatchId,
          myIpHash: entry.ipHash,
          peerIpHash: partner.ipHash,
          saltId: entry.saltId,
          at: now,
        });

        this.pendingResults.set(partner.queueToken, {
          matched: true,
          door: pair.door,
          ticket: pair.aTicket,
          expires_at: pair.aExp,
          peer_match_id: aPeerMatchId,
          match_receipt: aReceipt,
          peer_name: entry.name,
          at: now,
          epoch: this.epoch,
        });

        await this.scheduleAlarm();
        return jsonResponse({
          status: "matched",
          queue_token: entry.queueToken,
          epoch: this.epoch,
          door: pair.door,
          ticket: pair.bTicket,
          expires_at: pair.bExp,
          peer_match_id: bPeerMatchId,
          match_receipt: bReceipt,
          peer_name: partner.name,
        });
      }

      this.queue.push(entry);
      await this.scheduleAlarm();
      return jsonResponse({
        status: "waiting",
        queue_token: entry.queueToken,
        epoch: this.epoch,
        position: this.queue.length,
        expires_at: entry.expiresAt,
      });
    }

    // POST /status (token in JSON body, NEVER in URL)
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

      return jsonResponse({ status: "not_queued", recover: "rejoin", epoch: this.epoch }, 404);
    }

    // POST /leave (token in JSON body)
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
      await this.scheduleAlarm();
      return jsonResponse({ ok: true, removed: this.queue.length < before });
    }

    // POST /block: participant-only (verified via in-memory receipt OR signed match_receipt
    // that survives Matchmaker DO eviction!).
    if (url.pathname === "/block" && request.method === "POST") {
      const parsed = await readJsonBody(request);
      if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);
      const queueToken = safeString(parsed.body.queue_token);
      const peerMatchId = safeString(parsed.body.peer_match_id);
      const signedReceipt = safeString(parsed.body.match_receipt);
      if (!peerMatchId) return jsonResponse({ error: "invalid_block_request" }, 400);

      let myIpHash = null;
      let peerIpHash = null;
      let saltId = null;

      if (TOKEN_RE.test(queueToken)) {
        const rec = this.matchReceipts.get(queueToken);
        if (rec && rec.peerMatchId === peerMatchId) {
          myIpHash = rec.myIpHash;
          peerIpHash = rec.peerIpHash;
          saltId = rec.saltId;
        }
      }
      if (!myIpHash && signedReceipt) {
        const verified = await verifySignedPayload(this.env.DIRECTORY_SECRET, "match-receipt", signedReceipt);
        if (verified && verified.peer_match_id === peerMatchId && typeof verified.exp === "number" && now <= verified.exp) {
          myIpHash = safeString(verified.my_hash);
          peerIpHash = safeString(verified.peer_hash);
          saltId = Number.isInteger(verified.salt_id) ? verified.salt_id : null;
        }
      }

      if (!myIpHash || !peerIpHash) {
        return jsonResponse({ error: "not_a_match_participant" }, 403);
      }
      const key = pairKey(myIpHash, peerIpHash);
      const addRes = await this._addBlock(key, myIpHash, saltId, now);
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
    await this.scheduleAlarm();
  }
}

export async function routeMatchmaker(request, env, url) {
  const m = url.pathname.match(/^\/api\/match\/([a-z]+)\/(enqueue|status|leave|block)$/);
  if (!m) return null;
  const [, vibe, action] = m;
  if (!VIBE_SET.has(vibe)) {
    return jsonResponse({ error: "invalid_vibe", vibes: VIBES }, 400);
  }
  const lim = env?.KNOCKS;
  if (lim && typeof lim.limit === "function") {
    try {
      const ip = clientIpFromRequest(request);
      if (!(await lim.limit({ key: ip })).success) {
        return jsonResponse({ error: "rate_limited" }, 429);
      }
    } catch {}
  }
  const parsed = request.method === "POST" ? await readJsonBody(request) : null;
  if (parsed && !parsed.ok) {
    return jsonResponse({ error: parsed.error }, parsed.status);
  }
  const stub = env.MATCHMAKER.get(env.MATCHMAKER.idFromName(`vibe:${vibe}`));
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
