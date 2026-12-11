// "Two Strangers, One Aux" 1-on-1 Matchmaker Durable Object:
// - In-memory FIFO pairing, sharded by vibe (zero database writes per pairing).
// - Pairs receive a dedicated 2-person duet PublicRoom and short-lived single-use tickets.
// - Handles: leaving while queued, duplicate self-enqueue, lone waiter timeout,
//   recent-pair anti-repeat cooldown, blocked/reported pair exclusion, eviction/redeploy
//   recovery (epoch mismatch -> rejoin), and a circuit breaker shedding overload with
//   503 + Retry-After before anything fails.

import { clean } from "./clean.js";
import { randomToken, isAllowedOrigin } from "./public_room.js";

export const VIBES = Object.freeze(["anything", "chill", "hiphop", "house", "citypop", "phonk", "rock"]);
export const VIBE_SET = new Set(VIBES);

export const WAIT_TIMEOUT_MS = 30_000;
export const REPAIR_COOLDOWN_MS = 5 * 60_000;
export const MAX_QUEUE_DEPTH = 500;
export const MAX_ENQUEUES_PER_WINDOW = 250;
export const RATE_WINDOW_MS = 1_000;
export const CIRCUIT_RETRY_AFTER_S = 5;

const CLIENT_ID_RE = /^[A-Za-z0-9_-]{6,64}$/;

function jsonResponse(body, status = 200, headers = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers },
  });
}

export function pairKey(a, b) {
  return a < b ? `${a}\0${b}` : `${b}\0${a}`;
}

export class Matchmaker {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    // Random per-instance epoch so clients detect eviction/redeploy and recover by rejoining.
    this.epoch = randomToken(12);
    // Purely in-memory structures: zero storage/SQLite writes per pairing!
    this.queue = []; // Array<{ clientId, name, enqueuedAt, expiresAt }>
    this.pendingResults = new Map(); // clientId -> { matched, door, ticket, expires_at, peer_name, at }
    this.recentPairs = new Map(); // pairKey -> expiresAt
    this.blockedPairs = new Set(); // pairKey
    this.windowTimestamps = []; // timestamps in last RATE_WINDOW_MS
    this.circuitOpenUntil = 0;
    this.maxQueueDepth = Number(this.env.MATCH_MAX_QUEUE) || MAX_QUEUE_DEPTH;
    this.maxEnqueuesPerWindow = Number(this.env.MATCH_MAX_RATE) || MAX_ENQUEUES_PER_WINDOW;
  }

  pruneMemory(now) {
    // Expire lone waiters.
    let i = 0;
    while (i < this.queue.length) {
      if (now >= this.queue[i].expiresAt) {
        const [expired] = this.queue.splice(i, 1);
        this.pendingResults.set(expired.clientId, {
          matched: false,
          reason: "timeout",
          at: now,
          epoch: this.epoch,
        });
      } else {
        i++;
      }
    }
    // Prune expired recent-pair cooldowns.
    for (const [k, exp] of this.recentPairs) {
      if (now >= exp) this.recentPairs.delete(k);
    }
    // Prune stale pending results (> 60 s).
    for (const [cid, res] of this.pendingResults) {
      if (now - res.at > 60_000) this.pendingResults.delete(cid);
    }
    // Prune sliding rate window.
    while (this.windowTimestamps.length > 0 && now - this.windowTimestamps[0] >= RATE_WINDOW_MS) {
      this.windowTimestamps.shift();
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

  canPair(aId, bId, now) {
    if (aId === bId) return false;
    const key = pairKey(aId, bId);
    if (this.blockedPairs.has(key)) return false;
    const cooldownExp = this.recentPairs.get(key);
    if (cooldownExp && now < cooldownExp) return false;
    return true;
  }

  async mintDuetPair(a, b, now) {
    const door = "duet_" + randomToken(16);
    if (this.env.PUBLIC_ROOMS) {
      const stub = this.env.PUBLIC_ROOMS.get(this.env.PUBLIC_ROOMS.idFromName(door));
      await stub.fetch(new Request("https://public-room/internal/config", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Door": door },
        body: JSON.stringify({ door, tier: "duet", cap: 2 }),
      }));
      const [rA, rB] = await Promise.all([
        stub.fetch(new Request("https://public-room/join", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Door": door },
          body: JSON.stringify({ role: "stranger", name: a.name, tier: "duet" }),
        })),
        stub.fetch(new Request("https://public-room/join", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Door": door },
          body: JSON.stringify({ role: "stranger", name: b.name, tier: "duet" }),
        })),
      ]);
      const [dA, dB] = await Promise.all([rA.json(), rB.json()]);
      if (rA.status !== 200 || rB.status !== 200) {
        throw new Error("ticket_mint_failed");
      }
      return {
        door,
        aTicket: dA.ticket,
        aExp: dA.expires_at,
        bTicket: dB.ticket,
        bExp: dB.expires_at,
      };
    }
    // Fallback for standalone unit tests without PUBLIC_ROOMS bound.
    const exp = now + 30_000;
    return {
      door,
      aTicket: randomToken(32),
      aExp: exp,
      bTicket: randomToken(32),
      bExp: exp,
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

    // POST /enqueue: enter FIFO queue or pair immediately.
    if (url.pathname === "/enqueue" && request.method === "POST") {
      const cb = this.checkCircuit(now);
      if (cb.open) {
        return jsonResponse(
          { error: "matchmaker_busy", retry_after: cb.retryAfter },
          503,
          { "retry-after": String(cb.retryAfter) },
        );
      }

      let body = {};
      try {
        body = await request.json();
      } catch {
        return jsonResponse({ error: "bad_json" }, 400);
      }
      const clientId = typeof body.client_id === "string" ? body.client_id : "";
      if (!CLIENT_ID_RE.test(clientId)) {
        return jsonResponse({ error: "invalid_client_id" }, 400);
      }
      const name = clean(body.name || "Stranger", 32) || "Stranger";
      this.windowTimestamps.push(now);

      // Deduplicate: if same person is already queued, refresh their entry instead of
      // pairing them with themselves.
      const existingIdx = this.queue.findIndex((q) => q.clientId === clientId);
      if (existingIdx !== -1) {
        this.queue[existingIdx].name = name;
        this.queue[existingIdx].expiresAt = now + WAIT_TIMEOUT_MS;
        return jsonResponse({
          status: "waiting",
          epoch: this.epoch,
          position: existingIdx + 1,
          expires_at: this.queue[existingIdx].expiresAt,
        });
      }

      // FIFO scan for first eligible partner.
      const partnerIdx = this.queue.findIndex((q) => this.canPair(q.clientId, clientId, now));
      if (partnerIdx !== -1) {
        const [partner] = this.queue.splice(partnerIdx, 1);
        const entry = { clientId, name, enqueuedAt: now, expiresAt: now + WAIT_TIMEOUT_MS };
        let pair;
        try {
          pair = await this.mintDuetPair(partner, entry, now);
        } catch {
          // Put partner back at head and open circuit briefly.
          this.queue.unshift(partner);
          this.circuitOpenUntil = now + CIRCUIT_RETRY_AFTER_S * 1000;
          return jsonResponse(
            { error: "matchmaker_busy", retry_after: CIRCUIT_RETRY_AFTER_S },
            503,
            { "retry-after": String(CIRCUIT_RETRY_AFTER_S) },
          );
        }

        // Record recent pair cooldown in memory.
        this.recentPairs.set(pairKey(partner.clientId, clientId), now + REPAIR_COOLDOWN_MS);

        // Store match result for the waiting partner to pick up on status poll.
        this.pendingResults.set(partner.clientId, {
          matched: true,
          door: pair.door,
          ticket: pair.aTicket,
          expires_at: pair.aExp,
          peer_id: clientId,
          peer_name: name,
          at: now,
          epoch: this.epoch,
        });

        await this.scheduleAlarm();
        return jsonResponse({
          status: "matched",
          epoch: this.epoch,
          door: pair.door,
          ticket: pair.bTicket,
          expires_at: pair.bExp,
          peer_id: partner.clientId,
          peer_name: partner.name,
        });
      }

      // No eligible partner right now: enqueue in FIFO order.
      const expiresAt = now + WAIT_TIMEOUT_MS;
      this.queue.push({ clientId, name, enqueuedAt: now, expiresAt });
      this.pendingResults.delete(clientId);
      await this.scheduleAlarm();
      return jsonResponse({
        status: "waiting",
        epoch: this.epoch,
        position: this.queue.length,
        expires_at: expiresAt,
      });
    }

    // GET /status?client_id=...&epoch=...
    if (url.pathname === "/status" && request.method === "GET") {
      const clientId = url.searchParams.get("client_id") || "";
      const clientEpoch = url.searchParams.get("epoch") || "";
      if (!CLIENT_ID_RE.test(clientId)) return jsonResponse({ error: "invalid_client_id" }, 400);

      // Eviction / redeploy detection: epoch mismatch tells client to recover by rejoining.
      if (clientEpoch && clientEpoch !== this.epoch) {
        return jsonResponse({
          error: "matchmaker_restarted",
          recover: "rejoin",
          epoch: this.epoch,
        }, 409);
      }

      const res = this.pendingResults.get(clientId);
      if (res) {
        this.pendingResults.delete(clientId);
        if (res.matched) {
          return jsonResponse({ status: "matched", ...res });
        }
        return jsonResponse({ status: "timeout", reason: res.reason, epoch: this.epoch });
      }

      const idx = this.queue.findIndex((q) => q.clientId === clientId);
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

    // POST /leave: remove from queue while waiting.
    if (url.pathname === "/leave" && request.method === "POST") {
      let body = {};
      try {
        body = await request.json();
      } catch {
        return jsonResponse({ error: "bad_json" }, 400);
      }
      const clientId = typeof body.client_id === "string" ? body.client_id : "";
      if (!CLIENT_ID_RE.test(clientId)) return jsonResponse({ error: "invalid_client_id" }, 400);
      const before = this.queue.length;
      this.queue = this.queue.filter((q) => q.clientId !== clientId);
      this.pendingResults.delete(clientId);
      await this.scheduleAlarm();
      return jsonResponse({ ok: true, removed: this.queue.length < before });
    }

    // POST /block: block or report a peer so they are never paired again.
    if (url.pathname === "/block" && request.method === "POST") {
      let body = {};
      try {
        body = await request.json();
      } catch {
        return jsonResponse({ error: "bad_json" }, 400);
      }
      const clientId = typeof body.client_id === "string" ? body.client_id : "";
      const peerId = typeof body.peer_id === "string" ? body.peer_id : "";
      if (!CLIENT_ID_RE.test(clientId) || !CLIENT_ID_RE.test(peerId) || clientId === peerId) {
        return jsonResponse({ error: "invalid_pair" }, 400);
      }
      this.blockedPairs.add(pairKey(clientId, peerId));
      return jsonResponse({ ok: true });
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
  // /api/match/<vibe>/(enqueue|status|leave|block)
  const m = url.pathname.match(/^\/api\/match\/([a-z]+)\/(enqueue|status|leave|block)$/);
  if (!m) return null;
  const [, vibe, action] = m;
  if (!VIBE_SET.has(vibe)) {
    return jsonResponse({ error: "invalid_vibe", vibes: VIBES }, 400);
  }
  if (!env.MATCHMAKER) return jsonResponse({ error: "not_configured" }, 503);
  const stub = env.MATCHMAKER.get(env.MATCHMAKER.idFromName(`vibe:${vibe}`));
  const target = new URL(`https://matchmaker/${action}`);
  target.search = url.search;
  const init = {
    method: request.method,
    headers: new Headers(request.headers),
  };
  if (request.method === "POST") {
    init.body = await request.text();
  }
  return await stub.fetch(new Request(target.toString(), init));
}
