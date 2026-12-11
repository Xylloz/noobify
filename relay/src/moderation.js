// Public room moderation and queue engine:
// - Queue modes: host-dj, round-robin (strict 1-per-person rotation), open.
// - 10-minute track duration cap (unknown duration rejected for guests) and per-user quota.
// - Vote-skip: ceil(active * 0.5) unique voters; users behind one address share a vote.
// - Ephemeral salted IP-hash bans (IPv6 normalized to /64) stored in DO storage so they
//   survive hibernation, and wiped completely when the room closes. Never logs or returns
//   any address or hash.
// - Mute, co-host promotion/demotion, anti-weaponized room reports (unique IP hashes).
// - Name & chat filtering building on clean.js (RTL, zero-width, confusables, XSS, profanity).
// - Token buckets for chat & reactions + backpressure shedding.

import { clean } from "./clean.js";
import { validateTrack, MAX_CHAT_CHARS, sha256Hex, randomToken } from "./public_room.js";

export const QUEUE_MODES = new Set(["host-dj", "round-robin", "open"]);
export const MAX_TRACK_DURATION_MS = 10 * 60 * 1000; // 10 minutes
export const MAX_QUEUE_PER_USER = 2;
export const MAX_QUEUE_TOTAL = 50;
export const REPORT_MIN_UNIQUE = 3;
export const REPORT_RATIO = 0.25;
export const MAX_BACKPRESSURE_PENDING = 200;

const STORAGE_SALT_KEY = "mod:salt";
const STORAGE_BAN_PREFIX = "ban:";

// Common Latin lookalikes (Cyrillic/Greek) mapped to ASCII for filter matching only.
const CONFUSABLES = new Map([
  ["\u0430", "a"], ["\u0435", "e"], ["\u043e", "o"], ["\u0440", "p"],
  ["\u0441", "c"], ["\u0443", "y"], ["\u0445", "x"], ["\u0456", "i"],
  ["\u0458", "j"], ["\u0455", "s"], ["\u04bb", "h"], ["\u0501", "d"],
  ["\u03b1", "a"], ["\u03b5", "e"], ["\u03bf", "o"], ["\u03c1", "p"],
  ["\u03b9", "i"], ["\u03ba", "k"], ["\u03bd", "v"], ["\u03c4", "t"],
]);

// Compact blocked-word list (encoded as base64 tokens so source stays clean).
const BLOCKED_TOKENS = [
  "ZnVjaw==", "c2hpdA==", "Yml0Y2g=", "Y3VudA==", "YXNzaG9sZQ==",
  "YmFzdGFyZA==", "c2x1dA==", "d2hvcmU=", "ZGljaw==", "Y29jaw==",
  "cHVzc3k=", "ZmFn", "bmlnZ2Vy", "bmlnZ2E=", "cmV0YXJk",
].map((b) => atob(b));

export function normalizeIp(raw) {
  if (typeof raw !== "string") return "";
  const ip = raw.trim().toLowerCase();
  if (!ip) return "";
  // IPv4-mapped IPv6 (e.g. ::ffff:203.0.113.5) -> treat as IPv4
  const v4Mapped = /^::ffff:(\d{1,3}(?:\.\d{1,3}){3})$/.exec(ip);
  if (v4Mapped) return `v4:${v4Mapped[1]}`;
  if (ip.includes(":")) {
    return `v6:${ipv6Slash64(ip)}`;
  }
  return `v4:${ip}`;
}

export function ipv6Slash64(ip) {
  // Strip zone id if any.
  const noZone = ip.split("%")[0];
  const halves = noZone.split("::");
  let groups = [];
  if (halves.length === 1) {
    groups = halves[0].split(":");
  } else if (halves.length === 2) {
    const left = halves[0] ? halves[0].split(":") : [];
    const right = halves[1] ? halves[1].split(":") : [];
    const missing = Math.max(0, 8 - left.length - right.length);
    groups = left.concat(Array(missing).fill("0"), right);
  } else {
    return noZone;
  }
  const first4 = groups.slice(0, 4).map((g) => (g || "0").padStart(4, "0").slice(-4));
  while (first4.length < 4) first4.push("0000");
  return first4.join(":") + "::/64";
}

export function foldConfusables(text) {
  const nfkc = String(text || "").normalize("NFKC").toLowerCase();
  let out = "";
  for (const ch of nfkc) {
    out += CONFUSABLES.get(ch) || ch;
  }
  // Strip diacritics and fold common leet substitutions for matching.
  return out
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/0/g, "o")
    .replace(/[1!|]/g, "i")
    .replace(/3/g, "e")
    .replace(/[4@]/g, "a")
    .replace(/[5$]/g, "s")
    .replace(/7/g, "t");
}

export function containsBlockedWord(text) {
  const folded = foldConfusables(text);
  // Check both spaced words and collapsed alpha runs (catches f.u.c.k / f_u_c_k).
  const words = folded.split(/[^a-z]+/).filter(Boolean);
  for (const w of words) {
    const dedup = w.replace(/(.)\1{2,}/g, "$1");
    for (const bad of BLOCKED_TOKENS) {
      if (w === bad || dedup === bad) return true;
    }
  }
  const squashed = folded.replace(/[^a-z]/g, "");
  for (const bad of BLOCKED_TOKENS) {
    if (bad.length >= 4 && squashed.includes(bad)) return true;
  }
  return false;
}

export function sanitizePlainText(raw, maxLen) {
  // Build on clean.js (strips RTL overrides, zero-width, control, private-use).
  let text = clean(raw, maxLen * 2);
  // Strip HTML tags and dangerous URI schemes to neutralize XSS payloads.
  text = text.replace(/<[^>]*>/g, "");
  text = text.replace(/[<>]/g, "");
  text = text.replace(/javascript\s*:/gi, "");
  text = text.replace(/data\s*:\s*text\/html/gi, "");
  return clean(text, maxLen);
}

export class TokenBucket {
  constructor(capacity, refillRatePerSec) {
    this.capacity = capacity;
    this.refillRatePerMs = refillRatePerSec / 1000;
    this.buckets = new Map();
  }

  take(key, now, cost = 1) {
    let b = this.buckets.get(key);
    if (!b) {
      b = { tokens: this.capacity, last: now };
      this.buckets.set(key, b);
    } else {
      const elapsed = Math.max(0, now - b.last);
      b.tokens = Math.min(this.capacity, b.tokens + elapsed * this.refillRatePerMs);
      b.last = now;
    }
    if (b.tokens < cost) return false;
    b.tokens -= cost;
    return true;
  }

  delete(key) {
    this.buckets.delete(key);
  }
}

export class RoomModeration {
  constructor(options = {}) {
    this.mode = QUEUE_MODES.has(options.mode) ? options.mode : "host-dj";
    this.maxDurationMs = options.maxDurationMs || MAX_TRACK_DURATION_MS;
    this.maxPerUser = options.maxPerUser || MAX_QUEUE_PER_USER;
    this.maxQueueTotal = options.maxQueueTotal || MAX_QUEUE_TOTAL;
    this.queue = []; // { id, track, by, byName, round, addedAt }
    this.roundCounters = new Map(); // memberId -> next round index for round-robin
    this.muted = new Set(); // memberId
    this.skipVotes = new Map(); // voterKey -> memberId
    this.reports = new Set(); // reporterKey (salted IP hash or memberId fallback)
    this.delisted = false;
    this.onDelist = options.onDelist || null;
    this.chatBucket = new TokenBucket(options.chatBurst || 5, options.chatRate || 0.75);
    this.reactBucket = new TokenBucket(options.reactBurst || 8, options.reactRate || 4);
    this.pendingPressure = 0;
  }

  // Per-room random salt stored in DO storage so salted IP bans survive hibernation,
  // and are completely wiped by state.storage.deleteAll() when the room closes.
  async getOrCreateSalt(storage) {
    let salt = await storage.get(STORAGE_SALT_KEY);
    if (!salt) {
      salt = randomToken(32);
      await storage.put(STORAGE_SALT_KEY, salt);
    }
    return salt;
  }

  async hashIp(storage, rawIp) {
    const norm = normalizeIp(rawIp);
    if (!norm) return null;
    const salt = await this.getOrCreateSalt(storage);
    return await sha256Hex(`${salt}\0${norm}`);
  }

  async banIpHash(storage, ipHash) {
    if (!ipHash) return;
    await storage.put(STORAGE_BAN_PREFIX + ipHash, true);
  }

  async isHashBanned(storage, ipHash) {
    if (!ipHash) return false;
    return (await storage.get(STORAGE_BAN_PREFIX + ipHash)) === true;
  }

  async isIpBanned(storage, rawIp) {
    const salt = await storage.get(STORAGE_SALT_KEY);
    if (!salt) return false;
    const norm = normalizeIp(rawIp);
    if (!norm) return false;
    const h = await sha256Hex(`${salt}\0${norm}`);
    return await this.isHashBanned(storage, h);
  }

  filterName(raw) {
    const text = sanitizePlainText(raw, 32);
    if (!text) return { ok: false, error: "invalid_name" };
    if (containsBlockedWord(text)) return { ok: false, error: "blocked_name" };
    return { ok: true, text };
  }

  checkChat(member, rawText, now) {
    if (this.pendingPressure >= MAX_BACKPRESSURE_PENDING) {
      return { ok: false, error: "backpressure" };
    }
    if (this.muted.has(member.id)) {
      return { ok: false, error: "muted" };
    }
    if (!this.chatBucket.take(member.id, now, 1)) {
      return { ok: false, error: "rate_limited" };
    }
    if (typeof rawText !== "string") {
      return { ok: false, error: "invalid_chat" };
    }
    const text = sanitizePlainText(rawText, MAX_CHAT_CHARS);
    if (!text) return { ok: false, error: "empty_chat" };
    if (containsBlockedWord(text)) {
      return { ok: false, error: "blocked_chat" };
    }
    return { ok: true, text };
  }

  allowReaction(memberId, now) {
    if (this.pendingPressure >= MAX_BACKPRESSURE_PENDING) return false;
    return this.reactBucket.take(memberId, now, 1);
  }

  setMode(mode) {
    if (!QUEUE_MODES.has(mode)) return false;
    this.mode = mode;
    return true;
  }

  enqueue(member, track, now) {
    const isStaff = member.role === "host" || member.role === "cohost";
    if (this.muted.has(member.id)) {
      return { ok: false, error: "muted" };
    }
    if (this.mode === "host-dj" && !isStaff) {
      return { ok: false, error: "host_dj_only" };
    }
    const checked = validateTrack(track);
    if (!checked.ok) return checked;

    // 10-minute cap and unknown-length handling: guests must supply a known positive duration <= 10 min.
    const dur = checked.track.duration_ms;
    if (dur === undefined || dur === null || dur <= 0) {
      return { ok: false, error: "duration_required" };
    }
    if (dur > this.maxDurationMs) {
      return { ok: false, error: "track_too_long" };
    }

    if (this.queue.length >= this.maxQueueTotal) {
      return { ok: false, error: "queue_full" };
    }

    const userCount = this.queue.filter((q) => q.by === member.id).length;
    if (!isStaff && userCount >= this.maxPerUser) {
      return { ok: false, error: "queue_quota" };
    }

    const item = {
      id: randomToken(8),
      track: checked.track,
      by: member.id,
      byName: member.name,
      addedAt: now,
    };

    if (this.mode === "round-robin") {
      // Strict one-per-person rotation: assign each user's k-th queued track to round k,
      // then keep queue ordered by (round, addedAt, insertion order).
      const activeRounds = this.queue.filter((q) => q.by === member.id).map((q) => q.round);
      const nextRound = activeRounds.length === 0 ? 0 : Math.max(...activeRounds) + 1;
      item.round = nextRound;
      this.queue.push(item);
      this.queue.sort((a, b) => (a.round - b.round) || (a.addedAt - b.addedAt));
    } else {
      item.round = 0;
      this.queue.push(item);
    }

    return { ok: true, item, queue: this.queue };
  }

  dequeueNext() {
    const next = this.queue.shift() || null;
    this.skipVotes.clear();
    return next;
  }

  voterKey(member) {
    // People behind one address share a vote.
    return member.ipHash ? `ip:${member.ipHash}` : `id:${member.id}`;
  }

  voteSkip(member, activeCount) {
    if (this.mode === "host-dj" && member.role !== "host" && member.role !== "cohost") {
      return { ok: false, error: "vote_skip_disabled" };
    }
    const key = this.voterKey(member);
    if (this.skipVotes.has(key)) {
      return { ok: true, duplicate: true, votes: this.skipVotes.size, needed: Math.ceil(Math.max(1, activeCount) * 0.5), skipped: false };
    }
    this.skipVotes.set(key, member.id);
    const needed = Math.ceil(Math.max(1, activeCount) * 0.5);
    const skipped = this.skipVotes.size >= needed;
    if (skipped) {
      this.skipVotes.clear();
    }
    return { ok: true, duplicate: false, votes: skipped ? needed : this.skipVotes.size, needed, skipped };
  }

  recomputeSkipAfterLeave(member, remainingActiveCount) {
    // Remove vote if the leaver cast it (and no other active member shares that key).
    for (const [k, voterId] of this.skipVotes) {
      if (voterId === member.id) this.skipVotes.delete(k);
    }
    if (remainingActiveCount <= 0 || this.skipVotes.size === 0) {
      return { skipped: false, votes: this.skipVotes.size, needed: Math.ceil(Math.max(1, remainingActiveCount) * 0.5) };
    }
    const needed = Math.ceil(remainingActiveCount * 0.5);
    if (this.skipVotes.size >= needed) {
      this.skipVotes.clear();
      return { skipped: true, votes: needed, needed };
    }
    return { skipped: false, votes: this.skipVotes.size, needed };
  }

  reportRoom(member, activeCount) {
    // Anti-weaponization: deduplicated by salted IP hash so one address cannot spam
    // reports to delist a room; requires at least REPORT_MIN_UNIQUE unique reporters.
    const key = member.ipHash ? `ip:${member.ipHash}` : `id:${member.id}`;
    if (this.reports.has(key)) {
      return { ok: true, duplicate: true, reports: this.reports.size, delisted: this.delisted };
    }
    this.reports.add(key);
    const threshold = Math.max(REPORT_MIN_UNIQUE, Math.ceil(activeCount * REPORT_RATIO));
    if (!this.delisted && this.reports.size >= threshold) {
      this.delisted = true;
      if (typeof this.onDelist === "function") {
        this.onDelist();
      }
    }
    return { ok: true, duplicate: false, reports: this.reports.size, threshold, delisted: this.delisted };
  }

  onLeave(room, seen) {
    this.chatBucket.delete(seen.id);
    this.reactBucket.delete(seen.id);
    const remaining = room.authedSockets().length;
    const res = this.recomputeSkipAfterLeave(seen, remaining);
    if (res.skipped) {
      const next = this.dequeueNext();
      room.broadcastAuthed({ skip: { reason: "vote_skip", next } });
    }
  }

  async handleMessage(room, ws, seen, msg, now) {
    // Queue submission: { queue_add: { track } }
    if (msg.queue_add && typeof msg.queue_add === "object") {
      const res = this.enqueue(seen, msg.queue_add.track, now);
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      room.broadcastAuthed({ queue: this.queue });
      return true;
    }

    // Vote skip: { vote_skip: true }
    if (msg.vote_skip === true) {
      const active = room.authedSockets().length;
      const res = this.voteSkip(seen, active);
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      if (res.skipped) {
        const next = this.dequeueNext();
        room.broadcastAuthed({ skip: { reason: "vote_skip", next }, queue: this.queue });
      } else {
        room.broadcastAuthed({ vote_skip: { votes: res.votes, needed: res.needed } });
      }
      return true;
    }

    // Report room: { report: { reason? } }
    if (msg.report && typeof msg.report === "object") {
      const active = room.authedSockets().length;
      const res = this.reportRoom(seen, active);
      ws.send(JSON.stringify({ reported: true, delisted: res.delisted }));
      if (res.delisted) {
        room.broadcastAuthed({ room_delisted: true });
      }
      return true;
    }

    // Moderation actions: { mod: { action: "mode"|"mute"|"unmute"|"ban"|"cohost", ... } }
    if (msg.mod && typeof msg.mod === "object") {
      const isHost = seen.role === "host";
      const isStaff = isHost || seen.role === "cohost";
      if (!isStaff) {
        ws.send(JSON.stringify({ error: "forbidden" }));
        return true;
      }
      const { action, targetId } = msg.mod;
      if (action === "mode") {
        if (!isHost || !this.setMode(msg.mod.mode)) {
          ws.send(JSON.stringify({ error: isHost ? "invalid_mode" : "forbidden" }));
          return true;
        }
        room.broadcastAuthed({ mode: this.mode });
        return true;
      }
      if (action === "mute" || action === "unmute") {
        if (typeof targetId !== "string") return true;
        if (action === "mute") this.muted.add(targetId);
        else this.muted.delete(targetId);
        room.broadcastAuthed({ mod_event: { action, targetId } });
        return true;
      }
      if (action === "cohost") {
        if (!isHost || typeof targetId !== "string") {
          ws.send(JSON.stringify({ error: "forbidden" }));
          return true;
        }
        for (const s of room.authedSockets()) {
          const a = s.deserializeAttachment() || {};
          if (a.id === targetId && a.role !== "host") {
            const newRole = msg.mod.enabled === false ? "listener" : "cohost";
            s.serializeAttachment({ ...a, role: newRole });
            room.rosterSeq += 1;
            room.broadcastAuthed({
              roster: { seq: room.rosterSeq, prev: room.rosterSeq - 1, delta: { update: [{ id: a.id, name: a.name, role: newRole }] } },
            });
          }
        }
        return true;
      }
      if (action === "ban") {
        if (typeof targetId !== "string") return true;
        for (const s of room.authedSockets()) {
          const a = s.deserializeAttachment() || {};
          if (a.id !== targetId) continue;
          if (a.role === "host") {
            ws.send(JSON.stringify({ error: "cannot_ban_host" }));
            return true;
          }
          if (a.ipHash) {
            await this.banIpHash(room.state.storage, a.ipHash);
          }
          // Never send or log IP or hash.
          try {
            s.send(JSON.stringify({ banned: true }));
            s.close(4003, "banned");
          } catch {}
          await room.webSocketClose(s);
        }
        return true;
      }
      ws.send(JSON.stringify({ error: "unknown_mod_action" }));
      return true;
    }

    return false;
  }
}
