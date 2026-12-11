// Public room moderation and queue engine:
// - Queue modes: host-dj, round-robin (fair last-played-round rotation), open.
// - Radio tier refuses listener queueing (radio_queue_disabled).
// - Duet tier rules: both strangers may set now (when idle/own track) and queue;
//   skipping own track passes alone; skipping partner's track requires both votes.
// - 10-minute track duration cap (unknown duration rejected) and per-user quota.
// - Vote-skip bound to current track; ceil(active * 0.5) unique voters in non-duet rooms
//   with shared-address dedup; broadcasts only when vote count changes.
// - Ephemeral salted HMAC IP bans & mutes (IPv4-mapped IPv6 normalized, IPv6 /64) in DO
//   storage (survive hibernation, wiped on closeRoom). Never logs/returns IPs or hashes.
// - Reports count IPv6 by /48, expire after 1 hour, require 30 s dwell time, and hide
//   rooms pending owner review; approval/expiry resets reviewPending cleanly.
// - Separate slur filter (names, chat, room titles, AND track titles/artists) and
//   ordinary profanity filter (names and chat ONLY, not track titles/artists), using
//   exact or suffix-only matching with a clean-word allowlist.

import { clean } from "./clean.js";
import { SLUR_ROOTS, PROFANITY_ROOTS } from "./slurs.js";
import {
  normalizeIp,
  normalizeIpForReport,
  ipv6Slash64,
  ipv6Slash48,
  sha256Hex,
  hmacSha256Hex,
  randomToken,
  isPlainObject,
  safeString,
} from "./auth_utils.js";

export { normalizeIp, normalizeIpForReport, ipv6Slash64, ipv6Slash48 };

export const QUEUE_MODES = new Set(["host-dj", "round-robin", "open"]);
export const MAX_TRACK_DURATION_MS = 10 * 60 * 1000; // 10 minutes
export const MAX_QUEUE_PER_USER = 2;
export const MAX_QUEUE_TOTAL = 50;
export const REPORT_MIN_UNIQUE = 3;
export const REPORT_RATIO = 0.25;
export const REPORT_MIN_DWELL_MS = 30_000;
export const REPORT_EXPIRY_MS = 60 * 60_000; // 1 hour cool-off / expiry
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

const SLUR_SET = new Set(SLUR_ROOTS);
const ALL_BLOCKED_SET = new Set([...SLUR_ROOTS, ...PROFANITY_ROOTS]);
const SUFFIXES = ["ing", "ers", "ies", "ed", "er", "es", "ez", "ry", "s", "z", "y", "in"];

const CLEAN_PHRASES = [
  /\bcripple\s+creek\b/gi,
  /\bvan\s+dyke\b/gi,
  /\bdoo\s+wop\b/gi,
  /\bdago\s+red\b/gi,
];

const CLEAN_ALLOWLIST = new Set([
  "peacock", "peacocks", "cockpit", "cockpits", "cocktail", "cocktails",
  "hitchcock", "woodcock", "shuttlecock", "weathercock", "poppycock",
  "scunthorpe", "classic", "classics", "bass", "pass", "passes", "passing",
  "assassin", "assassins", "compass", "bypass", "harass", "brass", "grass",
  "glass", "mass", "class", "hit", "hits", "hitting", "this", "shitake",
  "shiitake", "dickens", "dickinson", "cocker", "pussycat", "predict",
  "verdict", "addict", "benedict", "snigger", "sniggers", "retardant",
  "raccoon", "raccoons", "tycoon", "tycoons", "cocoon", "cocoons",
  "spices", "spicy", "spiced", "spice", "chinks", // wait: keep ethnic slur blocked, allow "spice"/"spicy"
]);
CLEAN_ALLOWLIST.delete("chinks");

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

// Exact or suffix-only matching against `rootSet` (no blind prefix matching that
// false-positives on "Pussycat", "Cocker", "Dickinson", "Peacock", etc.).
function matchesRootSet(rawWord, rootSet) {
  if (!rawWord) return false;
  const alpha = rawWord.replace(/[0-9]+$/g, "");
  if (!alpha || CLEAN_ALLOWLIST.has(alpha)) return false;
  const dedup = alpha.replace(/(.)\1{2,}/g, "$1");
  if (rootSet.has(alpha) || rootSet.has(dedup)) return true;

  // Strip decorative x-padding (e.g. "xxx<word>xxx") when wrapped in x's.
  if (alpha.length >= 6 && (alpha.startsWith("x") || alpha.endsWith("x"))) {
    const unpadded = alpha.replace(/^x+|x+$/g, "");
    if (unpadded.length >= 3 && unpadded !== alpha && matchesRootSet(unpadded, rootSet)) return true;
  }

  for (const suf of SUFFIXES) {
    if (alpha.length > suf.length + 2 && alpha.endsWith(suf)) {
      const stem = alpha.slice(0, -suf.length);
      if (rootSet.has(stem)) return true;
      // Handle doubled final consonant (e.g. shitting -> shitt -> shit)
      if (stem.length >= 4 && stem[stem.length - 1] === stem[stem.length - 2]) {
        if (rootSet.has(stem.slice(0, -1))) return true;
      }
      // Handle silent-e drop (e.g. whoring -> whor -> whore)
      if (rootSet.has(stem + "e")) return true;
      // Handle y -> ies plural (e.g. trannies -> trann + y -> tranny)
      if (suf === "ies" && rootSet.has(stem + "y")) return true;
    }
  }

  // Doubled root (e.g. "fuckfuck", "shitshit")
  if (alpha.length >= 6 && alpha.length % 2 === 0) {
    const half = alpha.slice(0, alpha.length / 2);
    if (half === alpha.slice(alpha.length / 2) && rootSet.has(half)) return true;
  }
  return false;
}

function checkTextAgainstSet(text, rootSet, { joinSpacedLetters = true } = {}) {
  let scrubbed = safeString(text);
  for (const re of CLEAN_PHRASES) {
    scrubbed = scrubbed.replace(re, " ");
  }
  const folded = foldConfusables(scrubbed);
  const rawTokens = folded.split(/[^a-z0-9]+/).filter(Boolean);
  for (const w of rawTokens) {
    if (matchesRootSet(w, rootSet)) return true;
  }
  // Also check tokens with trailing digits stripped BEFORE leet-folding (so e.g. "<word>1" or "<word>0"
  // isn't turned into "<word>i" / "<word>o" and missed).
  const preTokens = scrubbed.normalize("NFKC").toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
  for (const w of preTokens) {
    const stripped = w.replace(/[0-9]+$/g, "");
    if (stripped && stripped !== w && matchesRootSet(foldConfusables(stripped), rootSet)) return true;
  }
  if (joinSpacedLetters) {
    // Catch dotted/underscored splits within a word (e.g. "n.igger", "f_ag") in names & chat.
    const spaceTokens = folded.split(/\s+/).filter(Boolean);
    for (const st of spaceTokens) {
      if (/[._-]/.test(st)) {
        const joined = st.replace(/[^a-z0-9]/g, "");
        if (joined.length >= 4 && matchesRootSet(joined, rootSet)) return true;
      }
    }
    // Collapse runs of 3+ single-letter tokens separated by punctuation/spaces (e.g. "f.u.c.k").
    // Disabled for track titles/artists so e.g. "Prelude in F, A, G" is never false-positived!
    let run = "";
    for (let i = 0; i <= rawTokens.length; i++) {
      const tok = rawTokens[i];
      if (tok && tok.length === 1 && /^[a-z]$/.test(tok)) {
        run += tok;
      } else {
        if (run.length >= 3 && matchesRootSet(run, rootSet)) return true;
        run = "";
      }
    }
  }
  return false;
}

// Slurs only (used for room titles, track titles, track artists, plus names & chat).
export function containsSlur(text, opts) {
  return checkTextAgainstSet(text, SLUR_SET, opts);
}

// Full filter: slurs + ordinary profanity (used for user names and chat).
export function containsBlockedWord(text, opts) {
  return checkTextAgainstSet(text, ALL_BLOCKED_SET, opts);
}

// Fixed-point plain-text sanitizer (Blocker 6 fix): loops until stable (max 5 passes) so
// nested constructions like "javasjavascript:cript:" are completely neutralized on pass 1!
export function sanitizePlainText(raw, maxLen) {
  let prev = "";
  let text = clean(safeString(raw), maxLen * 2);
  for (let i = 0; i < 5 && text !== prev; i++) {
    prev = text;
    text = text.replace(/<[^>]*>/g, "");
    text = text.replace(/[<>]/g, "");
    text = text.replace(/javascript\s*:/gi, "");
    text = text.replace(/data\s*:\s*text\/html/gi, "");
    text = clean(text, maxLen * 2);
  }
  return clean(text, maxLen);
}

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
    this.queue = [];
    this.lastPlayedRound = 0;
    this.skipVotes = new Map();
    this.skipTrackKey = "";
    this.reports = new Map();
    this.reviewPending = false;
    this.reviewExpiresAt = 0;
    this.delisted = false;
    this.onDelist = options.onDelist || null;
    this.chatBucket = new TokenBucket(options.chatBurst || 5, options.chatRate || 0.75);
    // R5-B2: dynamic per-address (/64) and per-/48 chat bucket states scaled by seated members,
    // checked AFTER the individual socket bucket so spammer refusals never drain housemates!
    this.ipChatStates = new Map();
    this.p48ChatStates = new Map();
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
      reports: [...this.reports.entries()],
      reviewPending: this.reviewPending,
      reviewExpiresAt: this.reviewExpiresAt,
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
    this.reports = new Map();
    if (Array.isArray(data.reports)) {
      for (const entry of data.reports) {
        if (Array.isArray(entry) && entry.length === 2) {
          this.reports.set(entry[0], Number(entry[1]) || 0);
        } else if (typeof entry === "string") {
          this.reports.set(entry, Date.now());
        }
      }
    }
    this.reviewPending = data.reviewPending === true;
    this.reviewExpiresAt = typeof data.reviewExpiresAt === "number" ? data.reviewExpiresAt : 0;
    this.delisted = data.delisted === true;
  }

  resetReview() {
    this.reviewPending = false;
    this.reviewExpiresAt = 0;
    this.reports.clear();
  }

  async getOrCreateSalt(storage) {
    let salt = await storage.get(STORAGE_SALT_KEY);
    if (!salt) {
      salt = randomToken(32);
      await storage.put(STORAGE_SALT_KEY, salt);
    }
    return salt;
  }

  async hashPreKeyed(storage, preKeyedOrIp, secret = "") {
    const salt = await this.getOrCreateSalt(storage);
    if (secret && secret.length >= 32) {
      return await hmacSha256Hex(secret, `${salt}\0${preKeyedOrIp}`);
    }
    return await sha256Hex(`${salt}\0${preKeyedOrIp}`);
  }

  async hashIp(storage, rawIp, secret = "") {
    const norm = normalizeIp(rawIp);
    const salt = await this.getOrCreateSalt(storage);
    if (secret && secret.length >= 32) {
      return await hmacSha256Hex(secret, `${salt}\0${norm}`);
    }
    return await sha256Hex(`${salt}\0${norm}`);
  }

  async hashIpReadOnly(storage, rawIp, secret = "") {
    const salt = await storage.get(STORAGE_SALT_KEY);
    if (!salt) return null;
    const norm = normalizeIp(rawIp);
    if (secret && secret.length >= 32) {
      return await hmacSha256Hex(secret, `${salt}\0${norm}`);
    }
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

  async isIpBanned(storage, rawIp, secret = "") {
    const h = await this.hashIpReadOnly(storage, rawIp, secret);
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

  // Synchronous chat token consumption (called BEFORE awaiting Directory!).
  // R5-B2 3-tier order: (1) individual socket bucket FIRST (so refused spam from 1 spammer
  // never drains housemates' bucket), (2) per-IP (/64) bucket scaled by seated members at that IP,
  // (3) per-/48 bucket scaled by seated members at that /48 (capped at 32x).
  takeChatToken(memberId, now, wsAttachment = null, ipHash = null, opts = {}) {
    if (this.pendingPressure >= MAX_BACKPRESSURE_PENDING) {
      return { ok: false, error: "backpressure" };
    }
    if (wsAttachment) {
      const res = takeBucketToken(wsAttachment.rlChat, 5, 0.75, now, 1);
      wsAttachment.rlChat = res.state;
      if (!res.allowed) return { ok: false, error: "rate_limited" };
    } else if (!this.chatBucket.take(memberId, now, 1)) {
      return { ok: false, error: "rate_limited" };
    }
    if (ipHash) {
      const seats = Math.max(1, Math.min(32, Number(opts.sameIpSeated) || 1));
      const ipRes = takeBucketToken(this.ipChatStates.get(ipHash), 5 * seats, 0.75 * seats, now, 1);
      this.ipChatStates.set(ipHash, ipRes.state);
      if (!ipRes.allowed) return { ok: false, error: "rate_limited" };
    }
    const p48 = opts.reportHash;
    if (p48 && p48 !== ipHash) {
      const seats48 = Math.max(1, Math.min(32, Number(opts.same48Seated) || 1));
      const p48Res = takeBucketToken(this.p48ChatStates.get(p48), 5 * seats48, 0.75 * seats48, now, 1);
      this.p48ChatStates.set(p48, p48Res.state);
      if (!p48Res.allowed) return { ok: false, error: "rate_limited" };
    }
    return { ok: true };
  }

  async checkChatText(member, rawText, storage = null) {
    if (storage && member.ipHash && (await this.isHashMuted(storage, member.ipHash))) {
      return { ok: false, error: "muted" };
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

  async checkChat(member, rawText, now, storage = null, wsAttachment = null) {
    const tok = this.takeChatToken(member.id, now, wsAttachment);
    if (!tok.ok) return tok;
    return await this.checkChatText(member, rawText, storage);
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
    // Blocker 7 decision: listeners cannot queue on radio stations for now.
    if (tier === "radio") {
      return { ok: false, error: "radio_queue_disabled" };
    }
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
    if (tier === "duet") return `id:${member.id}`;
    return member.ipHash ? `ip:${member.ipHash}` : `id:${member.id}`;
  }

  voteSkip(member, activeCount, { tier = "room", currentTrackOwnerId = null, trackKey = "" } = {}) {
    if (tier === "radio") return { ok: false, error: "radio_skip_disabled" };
    if (trackKey) this.bindTrack(trackKey);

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

  pruneExpiredReports(now) {
    for (const [k, ts] of this.reports) {
      if (now - ts >= REPORT_EXPIRY_MS) this.reports.delete(k);
    }
    if (this.reviewPending && this.reviewExpiresAt > 0 && now >= this.reviewExpiresAt) {
      this.reviewPending = false;
      this.reviewExpiresAt = 0;
    }
  }

  reportRoom(member, activeCount, now) {
    if (this.reportMinDwellMs > 0 && now - (member.joinedAt || 0) < this.reportMinDwellMs) {
      return { ok: false, error: "report_too_soon" };
    }
    this.pruneExpiredReports(now);
    const key = member.reportHash
      ? `rep:${member.reportHash}`
      : member.ipHash
        ? `ip:${member.ipHash}`
        : `id:${member.id}`;
    if (this.reports.has(key)) {
      return { ok: true, duplicate: true, reports: this.reports.size, reviewPending: this.reviewPending, delisted: this.delisted };
    }
    this.reports.set(key, now);
    const threshold = Math.max(REPORT_MIN_UNIQUE, Math.ceil(activeCount * REPORT_RATIO));
    let newlyHidden = false;
    if (!this.reviewPending && !this.delisted && this.reports.size >= threshold) {
      this.reviewPending = true;
      this.reviewExpiresAt = now + REPORT_EXPIRY_MS;
      newlyHidden = true;
      if (typeof this.onDelist === "function") {
        this.onDelist();
      }
    }
    return {
      ok: true,
      duplicate: false,
      reports: this.reports.size,
      threshold,
      reviewPending: this.reviewPending,
      delisted: this.delisted,
      newlyHidden,
    };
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
      // Advisory fix: in open mode, a guest's queue_add must NOT override an explicit host pause!
      const isHostOrCohost = seen.role === "host" || seen.role === "cohost";
      if (!room.now?.playing && (!room.hostPaused || isHostOrCohost)) {
        await room.advanceTrack("queue_auto_start", now);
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
      ws.send(JSON.stringify({ reported: true, review_pending: res.reviewPending, delisted: res.delisted }));
      if (res.newlyHidden) {
        await room.hideForReviewInDirectory();
        room.broadcastAuthed({ room_hidden_for_review: true });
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
