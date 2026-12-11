// Public room moderation and queue engine:
// - Queue modes: host-dj, round-robin (fair last-played-round rotation), open.
// - Duet tier rules: both strangers may set now and queue; skipping own track passes
//   alone; skipping the other person's track requires both votes.
// - 10-minute track duration cap (unknown duration rejected) and per-user quota.
// - Vote-skip bound to current track; ceil(active * 0.5) unique voters in non-duet rooms
//   with shared-address dedup; broadcasts only when vote count changes.
// - Ephemeral salted IP-hash bans & mutes (IPv4-mapped IPv6 normalized, IPv6 /64) in DO
//   storage (survive hibernation, wiped on closeRoom). Never logs/returns IPs or hashes.
// - Anti-weaponized reports requiring dwell time in room + unique address hashes, wired
//   to Directory delist.
// - Name & chat filtering on clean.js (RTL, zero-width, confusables, XSS, word-boundary
//   profanity filter without Scunthorpe false positives like "Peacock" or "bass hits").

import { clean } from "./clean.js";
import {
  normalizeIp,
  ipv6Slash64,
  sha256Hex,
  randomToken,
  isPlainObject,
  safeString,
} from "./auth_utils.js";

export { normalizeIp, ipv6Slash64 };

export const QUEUE_MODES = new Set(["host-dj", "round-robin", "open"]);
export const MAX_TRACK_DURATION_MS = 10 * 60 * 1000; // 10 minutes
export const MAX_QUEUE_PER_USER = 2;
export const MAX_QUEUE_TOTAL = 50;
export const REPORT_MIN_UNIQUE = 3;
export const REPORT_RATIO = 0.25;
export const REPORT_MIN_DWELL_MS = 30_000;
export const MAX_BACKPRESSURE_PENDING = 200;
export const MAX_CHAT_CHARS = 240;

const STORAGE_SALT_KEY = "mod:salt";
const STORAGE_BAN_PREFIX = "ban:";
const STORAGE_MUTE_PREFIX = "mute:";

const CONFUSABLES = new Map([
  ["\u0430", "a"], ["\u0435", "e"], ["\u043e", "o"], ["\u0440", "p"],
  ["\u0441", "c"], ["\u0443", "y"], ["\u0445", "x"], ["\u0456", "i"],
  ["\u0458", "j"], ["\u0455", "s"], ["\u04bb", "h"], ["\u0501", "d"],
  ["\u03b1", "a"], ["\u03b5", "e"], ["\u03bf", "o"], ["\u03c1", "p"],
  ["\u03b9", "i"], ["\u03ba", "k"], ["\u03bd", "v"], ["\u03c4", "t"],
]);

const BLOCKED_SET = new Set([
  "ZnVjaw==", "c2hpdA==", "Yml0Y2g=", "Y3VudA==", "YXNzaG9sZQ==",
  "YmFzdGFyZA==", "c2x1dA==", "d2hvcmU=", "ZGljaw==", "Y29jaw==",
  "cHVzc3k=", "ZmFn", "bmlnZ2Vy", "bmlnZ2E=", "cmV0YXJk",
].map((b) => atob(b)));

export function foldConfusables(text) {
  const nfkc = safeString(text).normalize("NFKC").toLowerCase();
  let out = "";
  for (const ch of nfkc) {
    out += CONFUSABLES.get(ch) || ch;
  }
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

// Word-boundary profanity check: avoids Scunthorpe false positives ("Peacock",
// "bass hits", "love this hit") while catching leet, confusables, repeated letters,
// and single-letter separated evasion (e.g. "f.u.c.k" or "f u c k").
export function containsBlockedWord(text) {
  const folded = foldConfusables(text);
  // 1. Check whole tokens split on non-alpha boundaries (never substring-matching inside words).
  const rawTokens = folded.split(/[^a-z]+/).filter(Boolean);
  for (const w of rawTokens) {
    const dedup = w.replace(/(.)\1{2,}/g, "$1");
    if (BLOCKED_SET.has(w) || BLOCKED_SET.has(dedup)) return true;
  }
  // 2. Collapse runs of 3+ single-letter tokens separated by punctuation/spaces (e.g. "f.u.c.k" -> "fuck").
  let run = "";
  for (let i = 0; i <= rawTokens.length; i++) {
    const tok = rawTokens[i];
    if (tok && tok.length === 1) {
      run += tok;
    } else {
      if (run.length >= 3) {
        const dedup = run.replace(/(.)\1{2,}/g, "$1");
        if (BLOCKED_SET.has(run) || BLOCKED_SET.has(dedup)) return true;
      }
      run = "";
    }
  }
  return false;
}

export function sanitizePlainText(raw, maxLen) {
  let text = clean(safeString(raw), maxLen * 2);
  text = text.replace(/<[^>]*>/g, "");
  text = text.replace(/[<>]/g, "");
  text = text.replace(/javascript\s*:/gi, "");
  text = text.replace(/data\s*:\s*text\/html/gi, "");
  return clean(text, maxLen);
}

// Stateless token bucket helper operating on plain JSON-serializable state so buckets
// can be stored in WebSocket attachments and survive Durable Object hibernation.
export function takeBucketToken(state, capacity, refillPerSec, now, cost = 1) {
  const ratePerMs = refillPerSec / 1000;
  let tokens = capacity;
  let last = now;
  if (state && typeof state.t === "number" && typeof state.l === "number") {
    const elapsed = Math.max(0, now - state.l);
    tokens = Math.min(capacity, state.t + elapsed * ratePerMs);
    last = now;
  }
  if (tokens < cost) {
    return { allowed: false, state: { t: Math.round(tokens * 100) / 100, l: last } };
  }
  tokens -= cost;
  return { allowed: true, state: { t: Math.round(tokens * 100) / 100, l: last } };
}

export class TokenBucket {
  constructor(capacity, refillRatePerSec) {
    this.capacity = capacity;
    this.refillRatePerSec = refillRatePerSec;
    this.buckets = new Map();
  }

  take(key, now, cost = 1) {
    const res = takeBucketToken(this.buckets.get(key), this.capacity, this.refillRatePerSec, now, cost);
    this.buckets.set(key, res.state);
    return res.allowed;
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
    this.reportMinDwellMs = options.reportMinDwellMs ?? REPORT_MIN_DWELL_MS;
    this.queue = []; // { id, track, by, byName, round, addedAt }
    this.lastPlayedRound = 0;
    this.skipVotes = new Map(); // voterKey -> memberId
    this.skipTrackKey = "";
    this.reports = new Set(); // unique reporter ipHash
    this.delisted = false;
    this.onDelist = options.onDelist || null;
    this.chatBucket = new TokenBucket(options.chatBurst || 5, options.chatRate || 0.75);
    this.reactBucket = new TokenBucket(options.reactBurst || 8, options.reactRate || 4);
    this.pendingPressure = 0;
    this.trackValidator = options.trackValidator || null;
  }

  exportState() {
    return {
      mode: this.mode,
      queue: this.queue,
      lastPlayedRound: this.lastPlayedRound,
      skipVotes: [...this.skipVotes.entries()],
      skipTrackKey: this.skipTrackKey,
      reports: [...this.reports],
      delisted: this.delisted,
    };
  }

  importState(data) {
    if (!isPlainObject(data)) return;
    if (QUEUE_MODES.has(data.mode)) this.mode = data.mode;
    if (Array.isArray(data.queue)) this.queue = data.queue;
    if (typeof data.lastPlayedRound === "number" && Number.isFinite(data.lastPlayedRound)) {
      this.lastPlayedRound = data.lastPlayedRound;
    }
    this.skipVotes = new Map(Array.isArray(data.skipVotes) ? data.skipVotes : []);
    this.skipTrackKey = safeString(data.skipTrackKey);
    this.reports = new Set(Array.isArray(data.reports) ? data.reports : []);
    this.delisted = data.delisted === true;
  }

  // Per-room random salt stored in DO storage so salted IP bans & mutes survive
  // hibernation, and are wiped completely by state.storage.deleteAll() on room close.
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
    const salt = await this.getOrCreateSalt(storage);
    return await sha256Hex(`${salt}\0${norm}`);
  }

  // Read-only IP hash (does NOT write salt if room has no salt yet — keeps unauth /ws write-free).
  async hashIpReadOnly(storage, rawIp) {
    const salt = await storage.get(STORAGE_SALT_KEY);
    if (!salt) return null;
    const norm = normalizeIp(rawIp);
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
    const h = await this.hashIpReadOnly(storage, rawIp);
    if (!h) return false;
    return await this.isHashBanned(storage, h);
  }

  async setMuteIpHash(storage, ipHash, muted) {
    if (!ipHash) return;
    if (muted) await storage.put(STORAGE_MUTE_PREFIX + ipHash, true);
    else await storage.delete(STORAGE_MUTE_PREFIX + ipHash);
  }

  async isHashMuted(storage, ipHash) {
    if (!ipHash) return false;
    return (await storage.get(STORAGE_MUTE_PREFIX + ipHash)) === true;
  }

  filterName(raw) {
    if (typeof raw !== "string") return { ok: false, error: "invalid_name" };
    const text = sanitizePlainText(raw, 32);
    if (!text) return { ok: false, error: "invalid_name" };
    if (containsBlockedWord(text)) return { ok: false, error: "blocked_name" };
    return { ok: true, text };
  }

  async checkChat(member, rawText, now, storage = null, wsAttachment = null) {
    if (this.pendingPressure >= MAX_BACKPRESSURE_PENDING) {
      return { ok: false, error: "backpressure" };
    }
    if (storage && member.ipHash && (await this.isHashMuted(storage, member.ipHash))) {
      return { ok: false, error: "muted" };
    }
    if (wsAttachment) {
      const res = takeBucketToken(wsAttachment.rlChat, 5, 0.75, now, 1);
      wsAttachment.rlChat = res.state;
      if (!res.allowed) return { ok: false, error: "rate_limited" };
    } else if (!this.chatBucket.take(member.id, now, 1)) {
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

  allowReaction(memberId, now, wsAttachment = null) {
    if (this.pendingPressure >= MAX_BACKPRESSURE_PENDING) return false;
    if (wsAttachment) {
      const res = takeBucketToken(wsAttachment.rlReact, 8, 4, now, 1);
      wsAttachment.rlReact = res.state;
      return res.allowed;
    }
    return this.reactBucket.take(memberId, now, 1);
  }

  setMode(mode) {
    if (!QUEUE_MODES.has(mode)) return false;
    this.mode = mode;
    return true;
  }

  bindTrack(trackKey) {
    const k = safeString(trackKey);
    if (k !== this.skipTrackKey) {
      this.skipTrackKey = k;
      this.skipVotes.clear();
    }
  }

  async enqueue(member, track, now, { storage = null, tier = "room", validateTrackFn = null } = {}) {
    const isStaff = member.role === "host" || member.role === "cohost" || (tier === "duet" && member.role === "stranger");
    if (storage && member.ipHash && (await this.isHashMuted(storage, member.ipHash))) {
      return { ok: false, error: "muted" };
    }
    if (this.mode === "host-dj" && !isStaff) {
      return { ok: false, error: "host_dj_only" };
    }
    const validator = validateTrackFn || this.trackValidator;
    const checked = validator ? validator(track) : { ok: isPlainObject(track) && typeof track.name === "string", track };
    if (!checked.ok) return checked;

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
    if (member.role !== "host" && member.role !== "cohost" && userCount >= this.maxPerUser) {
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
      // Fair round-robin using lastPlayedRound: a guest whose queue emptied starts at
      // lastPlayedRound + 1 (not 0, which would jump ahead, and not starved behind heavy
      // queuers who are at lastPlayedRound + 2..N).
      const activeRounds = this.queue.filter((q) => q.by === member.id).map((q) => q.round);
      const nextRound = activeRounds.length === 0
        ? this.lastPlayedRound + 1
        : Math.max(...activeRounds) + 1;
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
    if (next && typeof next.round === "number" && next.round > this.lastPlayedRound) {
      this.lastPlayedRound = next.round;
    }
    this.skipVotes.clear();
    return next;
  }

  voterKey(member, tier = "room") {
    // In a duet, each stranger is an individual seat; in public rooms, same-address shares a vote.
    if (tier === "duet") return `id:${member.id}`;
    return member.ipHash ? `ip:${member.ipHash}` : `id:${member.id}`;
  }

  voteSkip(member, activeCount, { tier = "room", currentTrackOwnerId = null, trackKey = "" } = {}) {
    if (trackKey) this.bindTrack(trackKey);

    // Duet skip rules (signed off):
    // - Anyone may skip their own track alone.
    // - Skipping the other person's track requires both votes (2/2, or 1 if alone).
    if (tier === "duet") {
      if (currentTrackOwnerId && currentTrackOwnerId === member.id) {
        this.skipVotes.clear();
        return { ok: true, changed: true, duplicate: false, votes: 1, needed: 1, skipped: true };
      }
      const needed = Math.max(1, Math.min(2, activeCount));
      const key = this.voterKey(member, "duet");
      if (this.skipVotes.has(key)) {
        return { ok: true, changed: false, duplicate: true, votes: this.skipVotes.size, needed, skipped: false };
      }
      this.skipVotes.set(key, member.id);
      const skipped = this.skipVotes.size >= needed;
      if (skipped) this.skipVotes.clear();
      return { ok: true, changed: true, duplicate: false, votes: skipped ? needed : this.skipVotes.size, needed, skipped };
    }

    if (this.mode === "host-dj" && member.role !== "host" && member.role !== "cohost") {
      return { ok: false, error: "vote_skip_disabled" };
    }
    const key = this.voterKey(member, tier);
    const needed = Math.ceil(Math.max(1, activeCount) * 0.5);
    if (this.skipVotes.has(key)) {
      return { ok: true, changed: false, duplicate: true, votes: this.skipVotes.size, needed, skipped: false };
    }
    this.skipVotes.set(key, member.id);
    const skipped = this.skipVotes.size >= needed;
    if (skipped) this.skipVotes.clear();
    return { ok: true, changed: true, duplicate: false, votes: skipped ? needed : this.skipVotes.size, needed, skipped };
  }

  recomputeSkipAfterLeave(member, remainingActiveCount, { tier = "room" } = {}) {
    let removed = false;
    for (const [k, voterId] of this.skipVotes) {
      if (voterId === member.id) {
        this.skipVotes.delete(k);
        removed = true;
      }
    }
    const needed = tier === "duet"
      ? Math.max(1, Math.min(2, remainingActiveCount))
      : Math.ceil(Math.max(1, remainingActiveCount) * 0.5);
    if (remainingActiveCount <= 0 || this.skipVotes.size === 0) {
      return { skipped: false, changed: removed, votes: this.skipVotes.size, needed };
    }
    if (this.skipVotes.size >= needed) {
      this.skipVotes.clear();
      return { skipped: true, changed: true, votes: needed, needed };
    }
    return { skipped: false, changed: removed, votes: this.skipVotes.size, needed };
  }

  reportRoom(member, activeCount, now) {
    // Require minimum dwell time in the room so drive-by bots cannot instantly delist.
    if (this.reportMinDwellMs > 0 && now - (member.joinedAt || 0) < this.reportMinDwellMs) {
      return { ok: false, error: "report_too_soon" };
    }
    const key = member.ipHash ? `ip:${member.ipHash}` : `id:${member.id}`;
    if (this.reports.has(key)) {
      return { ok: true, duplicate: true, reports: this.reports.size, delisted: this.delisted };
    }
    this.reports.add(key);
    const threshold = Math.max(REPORT_MIN_UNIQUE, Math.ceil(activeCount * REPORT_RATIO));
    let newlyDelisted = false;
    if (!this.delisted && this.reports.size >= threshold) {
      this.delisted = true;
      newlyDelisted = true;
      if (typeof this.onDelist === "function") {
        this.onDelist();
      }
    }
    return { ok: true, duplicate: false, reports: this.reports.size, threshold, delisted: this.delisted, newlyDelisted };
  }

  async onLeave(room, seen) {
    this.chatBucket.delete(seen.id);
    this.reactBucket.delete(seen.id);
    const remaining = room.authedSockets().length;
    const res = this.recomputeSkipAfterLeave(seen, remaining, { tier: room.tier });
    if (res.changed) await room.persistModState();
    if (res.skipped) {
      await room.advanceTrack("vote_skip", Date.now());
    }
  }

  async handleMessage(room, ws, seen, msg, now, validateTrackFn) {
    if (isPlainObject(msg.queue_add)) {
      const res = await this.enqueue(seen, msg.queue_add.track, now, {
        storage: room.state.storage,
        tier: room.tier,
        validateTrackFn,
      });
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      await room.persistModState();
      room.broadcastAuthed({ queue: this.queue });
      return true;
    }

    if (msg.vote_skip === true) {
      const active = room.authedSockets().length;
      const trackKey = room.currentTrackKey();
      const ownerId = room.now?.by || null;
      const res = this.voteSkip(seen, active, {
        tier: room.tier,
        currentTrackOwnerId: ownerId,
        trackKey,
      });
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      if (res.changed) await room.persistModState();
      if (res.skipped) {
        await room.advanceTrack("vote_skip", now);
      } else if (res.changed) {
        // Broadcast only when the vote count actually changed (prevents duplicate rebroadcast spam).
        room.broadcastAuthed({ vote_skip: { votes: res.votes, needed: res.needed } });
      }
      return true;
    }

    if (isPlainObject(msg.report)) {
      const active = room.authedSockets().length;
      const res = this.reportRoom(seen, active, now);
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      await room.persistModState();
      ws.send(JSON.stringify({ reported: true, delisted: res.delisted }));
      if (res.newlyDelisted) {
        await room.delistInDirectory(false);
        room.broadcastAuthed({ room_delisted: true });
      }
      return true;
    }

    if (isPlainObject(msg.mod)) {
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
        await room.persistModState();
        room.broadcastAuthed({ mode: this.mode });
        return true;
      }
      if (action === "mute" || action === "unmute") {
        if (typeof targetId !== "string") return true;
        for (const s of room.authedSockets()) {
          const a = s.deserializeAttachment() || {};
          if (a.id !== targetId) continue;
          if (a.role === "host") {
            ws.send(JSON.stringify({ error: "cannot_mute_host" }));
            return true;
          }
          if (a.ipHash) {
            await this.setMuteIpHash(room.state.storage, a.ipHash, action === "mute");
          }
          room.broadcastAuthed({ mod_event: { action, targetId } });
          return true;
        }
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
            // Preserve pseudonym and all other attachment fields across role change!
            s.serializeAttachment({ ...a, role: newRole });
            room.rosterSeq += 1;
            await room.persistRosterSeq();
            room.broadcastAuthed({
              roster: {
                seq: room.rosterSeq,
                prev: room.rosterSeq - 1,
                delta: {
                  update: [{
                    id: a.id,
                    name: a.name,
                    role: newRole,
                    ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),
                  }],
                },
              },
            });
          }
        }
        return true;
      }
      if (action === "ban") {
        if (typeof targetId !== "string") return true;
        let targetIpHash = null;
        for (const s of room.authedSockets()) {
          const a = s.deserializeAttachment() || {};
          if (a.id !== targetId) continue;
          if (a.role === "host") {
            ws.send(JSON.stringify({ error: "cannot_ban_host" }));
            return true;
          }
          targetIpHash = a.ipHash || null;
          break;
        }
        if (targetIpHash) {
          await this.banIpHash(room.state.storage, targetIpHash);
        }
        // Close the target AND every other open socket from the same banned address!
        for (const s of room.allSockets()) {
          const a = s.deserializeAttachment() || {};
          const sameUser = a.id === targetId;
          const sameIp = targetIpHash && (a.ipHash === targetIpHash || a.pendingIp === targetIpHash);
          if ((sameUser || sameIp) && a.role !== "host") {
            try {
              s.send(JSON.stringify({ banned: true }));
              s.close(4003, "banned");
            } catch {}
            await room.webSocketClose(s);
          }
        }
        return true;
      }
      ws.send(JSON.stringify({ error: "unknown_mod_action" }));
      return true;
    }

    return false;
  }
}
