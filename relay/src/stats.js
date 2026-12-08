// How many people use noobify each day, by version, and how many fresh downloads the
// site hands out: one message a day to a private Discord channel (STATS_WEBHOOK_URL,
// a Worker secret), and nothing else kept.
//
// What is counted, and how little is kept:
// - An update check (latest.json, latest-experimental.json, see `manifestFile`) from a
//   real noobify client (User-Agent "noobify/<version>", not a preview bot/crawler, not
//   opted out via `X-Noobify-No-Stats: 1`) counts its address once per stats day
//   (9:00 AM–9:00 AM America/New_York, DST-aware). The address is never kept: it is
//   hashed with a random 32-byte salt made for the active stats day only
//   (`SHA-256(seenSalt + "\0" + ip)`), and only the first 16 hex characters mapped to
//   that address's current version are stored across 16 sharded buckets (`seen:0`..`seen:f`)
//   so Durable Object idle evictions within the same day don't double-count. If the same
//   address checks again that day on a newer/different version, its version bucket moves
//   without increasing the daily total. At 9:00 AM ET the day's counts are posted and
//   `seenSalt` plus every `seen:0`..`seen:f` bucket are hard-deleted from storage: nothing
//   ties one day's checks to another's.
// - A download is the Download link (/download) sending someone to the setup program.
// - Daily counts (users by version, downloads today and all-time) and live-edit state
//   (`liveMessageId`, `liveDirty`, `lastLiveEdit`, `pendingSummary`) survive restarts.
//
// Counting never holds up or changes an answer: it runs after the answer is made, in
// `ctx.waitUntil`, and any failure of it is dropped (`tally`).
//
// Besides the day's message, one more message in the same channel shows today's numbers
// as they are (`liveSummary`): posted once, then edited in place (no ping, no new
// message), so it can be pinned. An edit is made at most once a minute
// (LIVE_EDIT_MIN_MS): a count in between waits for an alarm at the end of that minute.
// Its Discord message id is kept in storage ("liveMessageId"); it is no one's data.

// One object counts everything ("stats"); another, by another name, keeps the feedback
// form's hourly limit (see feedback.js), with a salt of its own.
export const STATS_NAME = "stats";
export const FEEDBACK_NAME = "feedback";

// Feedback sent from one address in an hour, at most.
export const FEEDBACK_PER_HOUR = 3;
const HOUR_MS = 3600 * 1000;
// Versions told apart in a day; any more (a flood of made-up User-Agents) count as "other".
const VERSIONS_KEPT = 20;
// Hashes held in a stats day: past this (a flood from ever new addresses), no more are
// added or counted until the next 9 AM ET rollover, so storage, memory, and work stay
// bounded whatever comes.
export const MAX_SEEN = 50_000;
// Stats day boundary: 9:00 AM America/New_York (DST-aware).
export const STATS_TZ = "America/New_York";
export const ROLLOVER_HOUR = 9;
const SEEN_SHARDS = [..."0123456789abcdef"].map((n) => `seen:${n}`);
const HEX16 = /^[0-9a-f]{16}$/;
const HEX64 = /^[0-9a-f]{64}$/;
// Link-preview unfurlers and web crawlers, by their User-Agent: they fetch a link to
// show or index it, not to download or check for updates.
const PREVIEW_BOT = /discordbot|slackbot|twitterbot|facebookexternalhit|facebot|linkedinbot|whatsapp|telegrambot|redditbot|embedly|applebot|googlebot|bingbot|duckduckbot|meta-externalagent|pinterestbot|skypeuripreview|iframely/i;
export function isPreviewBot(agent) {
  return typeof agent === "string" && PREVIEW_BOT.test(agent);
}
// Silent opt-out header for owner / dev-QA builds (`X-Noobify-No-Stats: 1`).
export function hasNoStats(request) {
  const v = request?.headers?.get?.("x-noobify-no-stats");
  return typeof v === "string" && v.trim() === "1";
}
// Addresses the feedback limit holds at once, and how often expired ones are swept out
// (a sweep walks them all, so not on every ask).
export const MAX_SENT = 10_000;
const SWEEP_MS = 60_000;
// The live message is edited at most this often.
export const LIVE_EDIT_MIN_MS = 60_000;
// A 9 AM ET rollover summary that failed transiently (429, 5xx, network) is retried with
// exponential backoff (1 m, 2 m, 4 m, 8 m, 16 m), bounded so it never loops forever.
export const SUMMARY_RETRY_MS = LIVE_EDIT_MIN_MS;
export const SUMMARY_MAX_RETRIES = 5;
// A Discord message id.
const SNOWFLAKE = /^\d{15,25}$/;

// Hands `what` to the counter after the answer, if there is one to hand it to; never
// throws, never waits.
export function tally(env, ctx, what, body) {
  try {
    if (!env || !env.STATS || !ctx || typeof ctx.waitUntil !== "function") return;
    ctx.waitUntil(
      (async () => {
        try {
          const stub = env.STATS.get(env.STATS.idFromName(STATS_NAME));
          await stub.fetch(`https://stats/${what}`, { method: "POST", body: JSON.stringify(body) });
        } catch {}
      })(),
    );
  } catch {}
}

// The version an update check says it is: "noobify/0.5.1" -> "0.5.1", else "unknown".
export function versionFrom(agent) {
  const m = /(?:^|[\s(;])noobify\/(\d{1,4}(?:\.\d{1,4}){1,3}(?:-beta\.\d{1,4})?)(?=$|[\s);])/i.exec(agent || "");
  return m ? m[1] : "unknown";
}

// The day a moment is in, UTC: "2026-12-02".
export function utcDay(ms) {
  return new Date(ms).toISOString().slice(0, 10);
}

const ET_PARTS = new Intl.DateTimeFormat("en-US", {
  timeZone: STATS_TZ,
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hourCycle: "h23",
});

function etParts(ms) {
  const out = {};
  for (const p of ET_PARTS.formatToParts(new Date(ms))) {
    if (p.type !== "literal") out[p.type] = Number(p.value);
  }
  return {
    year: out.year,
    month: out.month,
    day: out.day,
    hour: out.hour % 24,
    minute: out.minute,
    second: out.second,
  };
}

// Convert a wall-clock date/time in America/New_York to its exact UTC epoch ms (no
// hardcoded UTC offsets; handles EST/EDT and spring-forward / fall-back transitions).
function etWallToUtc(year, month, day, hour = 0, minute = 0, second = 0) {
  const target = Date.UTC(year, month - 1, day, hour, minute, second);
  let t = target;
  for (let i = 0; i < 3; i++) {
    const p = etParts(t);
    const actual = Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second);
    const diff = target - actual;
    if (diff === 0) break;
    t += diff;
  }
  return t;
}

// The stats day a moment belongs to (9:00 AM America/New_York rollover):
// Dec 8 09:00 ET through Dec 9 08:59:59 ET all belong to "2026-12-08".
export function statsDay(ms) {
  const p = etParts(ms);
  const d = p.hour >= ROLLOVER_HOUR ? p.day : p.day - 1;
  return new Date(Date.UTC(p.year, p.month - 1, d)).toISOString().slice(0, 10);
}

// The exact UTC epoch ms of the next 09:00:00 America/New_York strictly after `ms`.
export function nextLook(ms) {
  const p = etParts(ms);
  const targetDay = p.hour >= ROLLOVER_HOUR ? p.day + 1 : p.day;
  return etWallToUtc(p.year, p.month, targetDay, ROLLOVER_HOUR, 0, 0);
}

const hex = (bytes) => [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");

// The first 16 hex characters of SHA-256(salt "\0" parts joined by "\0").
async function hashOf(salt, ...parts) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode([salt, ...parts].join("\0")));
  return hex(new Uint8Array(digest)).slice(0, 16);
}

const newSalt = () => hex(crypto.getRandomValues(new Uint8Array(32)));

// "Users today: 5 (0.5.1: 3 · 0.5.0: 1 · unknown: 1)" and the downloads' line.
function lines(t) {
  const versions = Object.entries(t.users).sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1));
  const total = versions.reduce((n, [, c]) => n + c, 0);
  const by = versions.length ? ` (${versions.map(([v, c]) => `${v}: ${c}`).join(" · ")})` : "";
  return `Users today: ${total}${by}\nDownloads: +${t.downloadsToday} today (${t.downloadsTotal} total)`;
}

// The day's message, as posted at 9 AM ET.
export function summary(t) {
  return `**Noobify Daily Stats — ${t.day} (9 AM–9 AM ET)**\n${lines(t)}`;
}

// The live message, as it is edited: today so far, and when (Discord shows "<t:…:R>"
// as "2 minutes ago").
export function liveSummary(t, now) {
  return `**Noobify Live Stats — ${t.day} (since 9 AM ET)**\n${lines(t)}\nUpdated <t:${Math.floor(now / 1000)}:R>`;
}

// Today's numbers alone, as /api/stats answers them.
export function figures(t) {
  return { day: t.day, users: { ...t.users }, usersTotal: Object.values(t.users).reduce((n, c) => n + c, 0), downloadsToday: t.downloadsToday, downloadsTotal: t.downloadsTotal };
}

// The webhook's URL for creating the live message (?wait=true, so Discord answers with
// it) and for editing it (…/messages/<id>), any query it has (?thread_id=…) kept.
export function liveUrls(webhook, id) {
  const create = new URL(webhook);
  create.searchParams.set("wait", "true");
  if (!id || !SNOWFLAKE.test(String(id))) return { create: create.toString() };
  const edit = new URL(webhook);
  edit.pathname = `${edit.pathname.replace(/\/+$/, "")}/messages/${id}`;
  return { create: create.toString(), edit: edit.toString() };
}

export class StatsCounter {
  constructor(state, env) {
    this.state = state;
    this.env = env;
    // Kept (numbers alone): the day, its users by version, downloads.
    this.t = null;
    // Kept: the active day's random salt ("seenSalt") and 16 sharded seen buckets
    // ("seen:0".."seen:f") mapping hash -> version; hard-deleted on 9 AM ET rollover.
    this.salt = null;
    this.seen = new Map();
    this.seenBuckets = new Map();
    this.seenCount = 0;
    this.maxSeen = MAX_SEEN;
    // Serializes roll/hit/download mutations so concurrent requests never double-count
    // or interleave storage writes.
    this.queue = Promise.resolve();
    // The feedback limit, in memory alone: hash of an address -> when it sent.
    this.feedbackSalt = null;
    this.sent = new Map();
    this.maxSent = MAX_SENT;
    this.swept = 0;
    this.loading = null;
    // The live message: its id, when it was last edited, whether today's numbers have
    // changed since, and the edit under way (one at a time).
    this.liveMessageId = null;
    this.lastLiveEdit = 0;
    this.dirtyLive = false;
    // Whether storage says the live message is waiting ("liveDirty"), so an alarm that
    // wakes a fresh object still shows the minute's last counts.
    this.dirtyKept = false;
    this.livePromise = null;
    this.liveAgain = false;
    // A rollover summary waiting to be retried after a transient Discord failure.
    this.pendingSummary = null;
    this.summaryPromise = null;
  }

  enqueue(fn) {
    const run = this.queue.then(fn, fn);
    this.queue = run.then(() => {}, () => {});
    return run;
  }

  async load() {
    if (!this.loading) {
      this.loading = (async () => {
        const [kept, id, dirty, pending, lastEdit, salt] = await Promise.all([
          this.state.storage.get("tally"),
          this.state.storage.get("liveMessageId"),
          this.state.storage.get("liveDirty"),
          this.state.storage.get("pendingSummary"),
          this.state.storage.get("lastLiveEdit"),
          this.state.storage.get("seenSalt"),
        ]);
        this.t = kept && typeof kept === "object" ? kept : null;
        this.liveMessageId = typeof id === "string" && SNOWFLAKE.test(id) ? id : null;
        this.dirtyKept = Boolean(dirty);
        this.dirtyLive = this.dirtyLive || this.dirtyKept;
        this.pendingSummary =
          pending &&
          typeof pending === "object" &&
          typeof pending.content === "string" &&
          Number.isInteger(pending.retries) &&
          pending.retries >= 0 &&
          pending.retries < SUMMARY_MAX_RETRIES &&
          Number.isFinite(pending.nextAt)
            ? pending
            : null;
        this.lastLiveEdit = typeof lastEdit === "number" && Number.isFinite(lastEdit) && lastEdit >= 0 ? lastEdit : 0;
        this.salt = typeof salt === "string" && HEX64.test(salt) ? salt : null;
        this.seen = new Map();
        this.seenBuckets = new Map();
        if (this.salt) {
          const shards = await Promise.all(SEEN_SHARDS.map((k) => this.state.storage.get(k)));
          for (let i = 0; i < SEEN_SHARDS.length; i++) {
            const raw = shards[i];
            if (!raw || typeof raw !== "object" || Array.isArray(raw)) continue;
            const nibble = SEEN_SHARDS[i].slice(5);
            const cleanBucket = {};
            let any = false;
            for (const [h, v] of Object.entries(raw)) {
              if (HEX16.test(h) && h[0] === nibble && typeof v === "string" && v) {
                this.seen.set(h, v);
                cleanBucket[h] = v;
                any = true;
              }
            }
            if (any) this.seenBuckets.set(nibble, cleanBucket);
          }
        }
        this.seenCount = this.seen.size;
      })();
    }
    await this.loading;
  }

  async save() {
    await this.state.storage.put("tally", this.t);
  }

  async saveLastLiveEdit() {
    await this.state.storage.put("lastLiveEdit", this.lastLiveEdit);
  }

  // Internal state+storage rollover (must run inside `enqueue`).
  async rollLocked(now) {
    await this.load();
    const today = statsDay(now);
    if (this.t && this.t.day === today) {
      if (!this.salt) {
        this.salt = newSalt();
        await this.state.storage.put("seenSalt", this.salt);
      }
      return null;
    }
    if (this.t && typeof this.t.day === "string" && this.t.day > today) {
      // Never roll backward or post a bogus archive (e.g. first wake after deploying
      // 9 AM ET rollover between 7 PM and 9 AM ET when legacy UTC `day` is ahead of
      // `statsDay(now)`, or on a backward clock step): clamp to `today` and roll at 9 AM ET.
      this.t.day = today;
      const writes = [this.save()];
      if (!this.salt) {
        this.salt = newSalt();
        writes.push(this.state.storage.put("seenSalt", this.salt));
      }
      await Promise.all(writes);
      return null;
    }
    const before = this.t;
    this.t = { day: today, users: {}, downloadsToday: 0, downloadsTotal: before ? before.downloadsTotal : 0 };
    this.seen = new Map();
    this.seenBuckets = new Map();
    this.seenCount = 0;
    this.salt = newSalt();
    await Promise.all([
      this.state.storage.delete("seenSalt"),
      ...SEEN_SHARDS.map((k) => this.state.storage.delete(k)),
    ]);
    await Promise.all([
      this.state.storage.put("seenSalt", this.salt),
      this.save(),
    ]);
    return { before };
  }

  async finishRoll(rolled, now) {
    if (!rolled) return false;
    if (rolled.before) {
      await this.sendSummary(summary(rolled.before));
      if (this.webhook()) {
        this.dirtyLive = false;
        this.lastLiveEdit = now;
        await this.saveLastLiveEdit();
        await this.syncLive(now);
      }
    }
    // (After the summary and live edit: any failure is tried again soon, not tomorrow.)
    await this.arm(Date.now());
    return true;
  }

  // Starts the day when there is none, and moves to a new one when `now` is in it: the
  // day before is posted, its hashes and salt hard-deleted, and the live message shows the
  // new day from 0. True when it moved to a new day.
  async roll(now) {
    const rolled = await this.enqueue(() => this.rollLocked(now));
    return await this.finishRoll(rolled, now);
  }

  webhook() {
    return (this.env && this.env.STATS_WEBHOOK_URL) || "";
  }

  async post(content) {
    const url = this.webhook();
    if (!url) return { ok: true, retryable: false };
    try {
      const r = await fetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ content, allowed_mentions: { parse: [] } }) });
      try {
        await r.body?.cancel?.();
      } catch {}
      if (r.ok) return { ok: true, retryable: false };
      return { ok: false, retryable: r.status === 429 || r.status >= 500 };
    } catch {
      return { ok: false, retryable: true };
    }
  }

  // Posts yesterday's daily archive; on a transient Discord failure (429, 5xx, network),
  // keeps it in storage as `pendingSummary` so alarms retry it cleanly without dropping it.
  async sendSummary(content) {
    if (!this.webhook()) return true;
    if (this.pendingSummary) {
      const stale = this.pendingSummary.content;
      this.pendingSummary = null;
      await this.state.storage.delete("pendingSummary");
      await this.post(stale);
    }
    const res = await this.post(content);
    if (res.ok) return true;
    if (res.retryable) {
      this.pendingSummary = { content, retries: 0, nextAt: Date.now() + SUMMARY_RETRY_MS };
      await this.state.storage.put("pendingSummary", this.pendingSummary);
    }
    return false;
  }

  // Retries a failed rollover summary when its backoff has elapsed; bounded by
  // SUMMARY_MAX_RETRIES so a permanently failing webhook never loops infinitely.
  flushPendingSummary(now = Date.now()) {
    if (!this.pendingSummary || !this.webhook() || now < this.pendingSummary.nextAt) {
      return Promise.resolve(false);
    }
    if (this.summaryPromise) return this.summaryPromise;
    this.summaryPromise = (async () => {
      try {
        const pending = this.pendingSummary;
        if (!pending || !this.webhook() || now < pending.nextAt) return false;
        const res = await this.post(pending.content);
        if (res.ok) {
          this.pendingSummary = null;
          await this.state.storage.delete("pendingSummary");
          return true;
        }
        const retries = pending.retries + 1;
        if (res.retryable && retries < SUMMARY_MAX_RETRIES) {
          const delay = SUMMARY_RETRY_MS * 2 ** retries;
          this.pendingSummary = { content: pending.content, retries, nextAt: Date.now() + delay };
          await this.state.storage.put("pendingSummary", this.pendingSummary);
        } else {
          this.pendingSummary = null;
          await this.state.storage.delete("pendingSummary");
        }
        return false;
      } finally {
        this.summaryPromise = null;
      }
    })();
    return this.summaryPromise;
  }

  // The live message, made to show today as it is now: edited, or posted when there is
  // none yet (or it was deleted in Discord). One at a time: a call while one is under
  // way waits for it, and one more runs after it, so two calls at once never post two
  // messages. True when Discord took it.
  // (The minute is kept by the callers, `changed` and `alarm`; /api/stats/sync skips it.)
  syncLive(now = Date.now()) {
    if (this.livePromise) {
      this.liveAgain = true;
      return this.livePromise;
    }
    this.livePromise = (async () => {
      let ok = false;
      let at = now;
      try {
        do {
          this.liveAgain = false;
          ok = await this.pushLive(at);
          at = Date.now();
        } while (this.liveAgain);
      } finally {
        this.livePromise = null;
      }
      return ok;
    })();
    return this.livePromise;
  }

  async pushLive(now) {
    const hook = this.webhook();
    if (!hook) return false;
    await this.load();
    if (!this.t) return false;
    let urls;
    try {
      urls = liveUrls(hook, this.liveMessageId);
    } catch {
      return false;
    }
    const how = (method) => ({ method, headers: { "content-type": "application/json" }, body: JSON.stringify({ content: liveSummary(this.t, now), allowed_mentions: { parse: [] } }) });
    try {
      if (urls.edit) {
        const r = await fetch(urls.edit, how("PATCH"));
        if (r.ok) return true;
        if (r.status !== 404) return await this.failed(r.status);
        // Deleted in Discord: forgotten, and a new one posted.
        this.liveMessageId = null;
        await this.state.storage.delete("liveMessageId");
      }
      const r = await fetch(urls.create, how("POST"));
      if (!r.ok) return await this.failed(r.status);
      let id = "";
      try {
        const made = await r.json();
        id = made && made.id != null ? String(made.id) : "";
      } catch {}
      if (!SNOWFLAKE.test(id)) return false;
      this.liveMessageId = id;
      await this.state.storage.put("liveMessageId", id);
      return true;
    } catch {
      return await this.failed(0);
    }
  }

  // Discord busy or unreachable (429, 5xx, a network failure): tried again at the next
  // minute's alarm. Anything else (the webhook gone) is not retried until the next count.
  // The minute counts from when the try ended, so a slow failure never arms an alarm
  // already past.
  async failed(status) {
    this.lastLiveEdit = Date.now();
    await this.saveLastLiveEdit();
    if (status === 0 || status === 429 || status >= 500) this.dirtyLive = true;
    return false;
  }

  // The next alarm: the earliest of a pending summary retry, the live message's minute
  // when today's numbers wait to be shown (always in the future), or the next day's look.
  // Storage is told whether the live message waits ("liveDirty", only while it does), for
  // an object woken by that alarm.
  async arm(now) {
    let next = nextLook(now);
    const waiting = Boolean(this.dirtyLive && this.webhook());
    if (waiting !== this.dirtyKept) {
      if (waiting) await this.state.storage.put("liveDirty", true);
      else await this.state.storage.delete("liveDirty");
      this.dirtyKept = waiting;
    }
    if (waiting) next = Math.min(Math.max(now + 1000, this.lastLiveEdit + LIVE_EDIT_MIN_MS), next);
    if (this.pendingSummary && this.webhook()) {
      next = Math.min(Math.max(now + 1000, this.pendingSummary.nextAt), next);
    }
    await this.state.storage.setAlarm(next);
  }

  // Today's numbers changed: the live message edited now, or at the end of its minute.
  async changed(now) {
    this.dirtyLive = true;
    if (!this.webhook()) return;
    if (now - this.lastLiveEdit >= LIVE_EDIT_MIN_MS) {
      this.lastLiveEdit = now;
      this.dirtyLive = false;
      await this.saveLastLiveEdit();
      await this.syncLive(now);
    }
    await this.arm(now);
  }

  async alarm() {
    const now = Date.now();
    const rolled = await this.roll(now);
    if (this.pendingSummary && this.webhook() && now >= this.pendingSummary.nextAt) {
      await this.flushPendingSummary(now);
    }
    if (!rolled && this.dirtyLive && this.webhook()) {
      this.lastLiveEdit = now;
      this.dirtyLive = false;
      await this.saveLastLiveEdit();
      await this.syncLive(now);
    }
    await this.arm(Date.now());
  }

  // Today's numbers, for /api/stats: nothing counted, nothing private.
  async peek() {
    await this.roll(Date.now());
    return { ...figures(this.t), text: summary(this.t), liveMessage: Boolean(this.liveMessageId) };
  }

  // The live message made now, whatever the minute (for /api/stats/sync, to post it
  // once to pin it).
  async syncNow() {
    const now = Date.now();
    await this.roll(now);
    this.lastLiveEdit = now;
    this.dirtyLive = false;
    await this.saveLastLiveEdit();
    const synced = await this.syncLive(now);
    await this.arm(Date.now());
    return { ok: true, synced, ...figures(this.t), liveMessage: Boolean(this.liveMessageId) };
  }

  bucketVersion(raw, removingPrev = null) {
    const v = typeof raw === "string" && raw ? raw : "unknown";
    if (v in this.t.users) return v;
    const count = Object.keys(this.t.users).length - (removingPrev && this.t.users[removingPrev] === 1 ? 1 : 0);
    return count >= VERSIONS_KEPT ? "other" : v;
  }

  async hit(ip, version) {
    const now = Date.now();
    const { rolled, changed } = await this.enqueue(async () => {
      const rolled = await this.rollLocked(now);
      if (!ip) return { rolled, changed: false };
      const raw = typeof version === "string" && version ? version : "unknown";
      const h = await hashOf(this.salt, ip);
      const had = this.seen.has(h);
      const prev = had ? this.seen.get(h) : null;
      if (had && prev === raw) return { rolled, changed: false };
      if (!had && this.seenCount >= this.maxSeen) return { rolled, changed: false };
      const v = this.bucketVersion(raw, prev);
      if (had && prev === v) return { rolled, changed: false };
      if (had) {
        const nextPrev = (this.t.users[prev] || 0) - 1;
        if (nextPrev <= 0) delete this.t.users[prev];
        else this.t.users[prev] = nextPrev;
      }
      this.t.users[v] = (this.t.users[v] || 0) + 1;
      this.seen.set(h, v);
      this.seenCount = this.seen.size;
      const shard = h[0];
      let bucket = this.seenBuckets.get(shard);
      if (!bucket) this.seenBuckets.set(shard, (bucket = {}));
      bucket[h] = v;
      await Promise.all([
        this.save(),
        this.state.storage.put(`seen:${shard}`, bucket),
      ]);
      return { rolled, changed: true };
    });
    await this.finishRoll(rolled, now);
    if (changed && !(rolled && rolled.before)) await this.changed(Date.now());
  }

  async download() {
    const now = Date.now();
    const rolled = await this.enqueue(async () => {
      const rolled = await this.rollLocked(now);
      this.t.downloadsToday++;
      this.t.downloadsTotal++;
      await this.save();
      return rolled;
    });
    await this.finishRoll(rolled, now);
    if (!(rolled && rolled.before)) await this.changed(Date.now());
  }

  // Whether one more feedback from `ip` is allowed this hour (and counts it if so).
  async allowFeedback(ip, now = Date.now()) {
    if (!this.feedbackSalt) this.feedbackSalt = newSalt();
    const h = await hashOf(this.feedbackSalt, "feedback", ip || "");
    const times = (this.sent.get(h) || []).filter((t) => now - t < HOUR_MS);
    if (!this.sent.has(h) && this.sent.size >= this.maxSent) {
      if (now - this.swept >= SWEEP_MS) {
        this.swept = now;
        for (const [k, ts] of this.sent) if (!ts.some((t) => now - t < HOUR_MS)) this.sent.delete(k);
      }
      // Still full: feedback from that many addresses in an hour is a flood, not people
      // writing in. Turned away (not evicting anyone, which would let a flood reset an
      // address's own limit), which also keeps the webhook under Discord's own limits.
      if (this.sent.size >= this.maxSent) return { ok: false, retryAfter: 60 };
    }
    if (times.length >= FEEDBACK_PER_HOUR) {
      this.sent.set(h, times);
      return { ok: false, retryAfter: Math.max(1, Math.ceil((times[0] + HOUR_MS - now) / 1000)) };
    }
    times.push(now);
    this.sent.set(h, times);
    return { ok: true };
  }

  async fetch(request) {
    const { pathname } = new URL(request.url);
    let body = {};
    try {
      body = await request.json();
    } catch {}
    if (pathname === "/hit") {
      await this.hit(body.ip, body.version);
      return new Response(null, { status: 204 });
    }
    if (pathname === "/download") {
      await this.download();
      return new Response(null, { status: 204 });
    }
    if (pathname === "/peek") {
      return Response.json(await this.peek());
    }
    if (pathname === "/sync-live") {
      return Response.json(await this.syncNow());
    }
    if (pathname === "/feedback-allow") {
      return Response.json(await this.allowFeedback(body.ip));
    }
    return new Response("not found\n", { status: 404 });
  }
}

// /api/stats (GET: today's numbers) and /api/stats/sync (POST: the live message made
// now), for the owner alone: `Authorization: Bearer <STATS_READ_TOKEN>` (a Worker
// secret), and only that header (never a query or a cookie). With no secret set both
// are a 404, as if they weren't there. Only today's counts ever come out: never an
// address, a hash, a salt, or the live message's id.
export async function statsRoute(request, env, path) {
  const plain = (status, text, more = {}) => new Response(text, { status, headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store", ...more } });
  const token = env && typeof env.STATS_READ_TOKEN === "string" ? env.STATS_READ_TOKEN.trim() : "";
  if (!token) return plain(404, "not found\n");
  if (!(await bearerIs(request.headers.get("authorization"), token))) return plain(401, "unauthorized\n", { "www-authenticate": "Bearer" });
  const method = path === "/api/stats" ? "GET" : "POST";
  if (request.method !== method) return plain(405, `${method} only\n`, { allow: method });
  if (!env.STATS) return plain(503, "stats aren't counted here\n");
  try {
    const stub = env.STATS.get(env.STATS.idFromName(STATS_NAME));
    const r = await stub.fetch(`https://stats/${path === "/api/stats" ? "peek" : "sync-live"}`, { method: "POST" });
    if (!r.ok) return plain(503, "stats can't be reached right now\n");
    return new Response(await r.text(), { status: 200, headers: { "content-type": "application/json", "cache-control": "no-store" } });
  } catch {
    return plain(503, "stats can't be reached right now\n");
  }
}

// Whether `header` is "Bearer <token>", compared in constant time: both sides hashed
// first, so the comparison is always of 32 bytes whatever their lengths.
export async function bearerIs(header, token) {
  const m = /^Bearer[ \t]+(\S+)[ \t]*$/i.exec(header || "");
  const given = m ? m[1] : "";
  const digest = async (s) => new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s)));
  const [a, b] = await Promise.all([digest(given), digest(token)]);
  let same;
  if (typeof crypto.subtle.timingSafeEqual === "function") {
    same = crypto.subtle.timingSafeEqual(a, b);
  } else {
    let diff = 0;
    for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
    same = diff === 0;
  }
  return Boolean(m) && same;
}

// latest.json and latest-experimental.json at noobify's downloads, when the relay is
// routed in front of them (see wrangler.toml): the file from the bucket (RELEASES), as
// the bucket's own domain would answer it, and the check counted after. Without the
// bucket bound, or the bucket failing, the request goes on to the same file at `base`
// (the bucket's own domain). Every other file there (the setup programs, the zips)
// never reaches this.
export async function manifestFile(request, env, ctx, key, base) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("GET or HEAD only\n", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  let answer;
  try {
    answer = await fromBucket(request, env, key);
  } catch {
    answer = null;
  }
  if (!answer) answer = await fetch(new Request(`${base}/${key}`, request));
  try {
    const agent = request.headers.get("user-agent");
    const version = versionFrom(agent);
    const counted =
      request.method === "GET" &&
      (answer.ok || answer.status === 304) &&
      !request.headers.get("cf-worker") &&
      version !== "unknown" &&
      !isPreviewBot(agent) &&
      !hasNoStats(request);
    if (counted) tally(env, ctx, "hit", { ip: request.headers.get("cf-connecting-ip") || "", version });
  } catch {}
  return answer;
}

const CONDITIONAL = ["if-match", "if-none-match", "if-modified-since", "if-unmodified-since"];

async function fromBucket(request, env, key) {
  if (!env || !env.RELEASES) return null;
  if (request.method !== "GET" && request.method !== "HEAD") return null;
  const conditional = CONDITIONAL.some((h) => request.headers.has(h));
  if (request.method === "HEAD" && !conditional && typeof env.RELEASES.head === "function") {
    const object = await env.RELEASES.head(key);
    if (!object) return new Response("Not Found", { status: 404 });
    const headers = new Headers();
    object.writeHttpMetadata(headers);
    headers.set("etag", object.httpEtag);
    return new Response(null, { status: 200, headers });
  }
  const object = await env.RELEASES.get(key, { onlyIf: request.headers });
  if (!object) return new Response("Not Found", { status: 404 });
  const headers = new Headers();
  object.writeHttpMetadata(headers);
  headers.set("etag", object.httpEtag);
  if (!("body" in object) || !object.body) return new Response(null, { status: 304, headers });
  if (request.method === "HEAD") {
    try {
      await object.body?.cancel?.();
    } catch {}
    return new Response(null, { status: 200, headers });
  }
  return new Response(object.body, { status: 200, headers });
}
