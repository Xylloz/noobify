// How many people use noobify each day, by version, and how many fresh downloads the
// site hands out: one message a day to a private Discord channel (STATS_WEBHOOK_URL,
// a Worker secret), and nothing else kept.
//
// What is counted, and how little is kept:
// - An update check (latest.json, latest-experimental.json, see `manifestFile`) counts
//   its address once a day for the version it says it is (its User-Agent,
//   "noobify/<version>", else "unknown"). The address is never kept: it is hashed with a
//   salt made at random for the day, in memory only, with the version, and only the
//   first 16 hex characters of the hash are kept, in memory, to tell a second check
//   that day from a first. At midnight UTC the day's counts are posted and the hashes
//   and the salt are dropped: nothing ties one day's checks to another's.
// - A download is the Download link (/download) sending someone to the setup program.
// - What is written to storage is numbers alone: today's users by version, today's
//   downloads and all-time downloads, so a restart of the object doesn't lose them.
//   (Its hashes and salt are gone with a restart: a check after one, from an address
//   already counted that day, is counted again. The day's figure is approximate.)
//
// Counting never holds up or changes an answer: it runs after the answer is made, in
// `ctx.waitUntil`, and any failure of it is dropped (`tally`).

// One object counts everything ("stats"); another, by another name, keeps the feedback
// form's hourly limit (see feedback.js), with a salt of its own.
export const STATS_NAME = "stats";
export const FEEDBACK_NAME = "feedback";

// Feedback sent from one address in an hour, at most.
export const FEEDBACK_PER_HOUR = 3;
const HOUR_MS = 3600 * 1000;
// Versions told apart in a day; any more (a flood of made-up User-Agents) count as "other".
const VERSIONS_KEPT = 20;
// Hashes held in memory in a day, across every version: past this (a flood from ever
// new addresses), no more are added or counted until the next UTC day, so memory and
// work stay bounded whatever comes.
export const MAX_SEEN = 50_000;
// Addresses the feedback limit holds at once, and how often expired ones are swept out
// (a sweep walks them all, so not on every ask).
export const MAX_SENT = 10_000;
const SWEEP_MS = 60_000;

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

// When the counter next looks at the day: 00:05 UTC after `ms`.
export function nextLook(ms) {
  const d = new Date(ms);
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate() + 1, 0, 5);
}

const hex = (bytes) => [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");

// The first 16 hex characters of SHA-256(salt "\0" parts joined by "\0").
async function hashOf(salt, ...parts) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode([salt, ...parts].join("\0")));
  return hex(new Uint8Array(digest)).slice(0, 16);
}

const newSalt = () => hex(crypto.getRandomValues(new Uint8Array(32)));

// The day's message, as posted.
export function summary(t) {
  const versions = Object.entries(t.users).sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1));
  const total = versions.reduce((n, [, c]) => n + c, 0);
  const by = versions.length ? ` (${versions.map(([v, c]) => `${v}: ${c}`).join(" · ")})` : "";
  return `**Noobify Daily Stats — ${t.day}**\nUsers today: ${total}${by}\nDownloads: +${t.downloadsToday} today (${t.downloadsTotal} total)`;
}

export class StatsCounter {
  constructor(state, env) {
    this.state = state;
    this.env = env;
    // Kept (numbers alone): the day, its users by version, downloads.
    this.t = null;
    // In memory alone: the day's salt and the hashes seen, by version.
    this.salt = null;
    this.seen = new Map();
    this.seenCount = 0;
    this.maxSeen = MAX_SEEN;
    // The feedback limit, in memory alone: hash of an address -> when it sent.
    this.feedbackSalt = null;
    this.sent = new Map();
    this.maxSent = MAX_SENT;
    this.swept = 0;
    this.loading = null;
  }

  async load() {
    if (!this.loading) {
      this.loading = (async () => {
        const kept = await this.state.storage.get("tally");
        this.t = kept && typeof kept === "object" ? kept : null;
      })();
    }
    await this.loading;
  }

  async save() {
    await this.state.storage.put("tally", this.t);
  }

  // Starts the day when there is none, and moves to a new one when `now` is in it: the
  // day before is posted, its hashes and salt dropped.
  async roll(now) {
    await this.load();
    const today = utcDay(now);
    if (this.t && this.t.day === today) {
      if (!this.salt) this.salt = newSalt();
      return;
    }
    // (All of this before the first await: a second call meanwhile finds the new day.)
    const before = this.t;
    this.t = { day: today, users: {}, downloadsToday: 0, downloadsTotal: before ? before.downloadsTotal : 0 };
    this.seen = new Map();
    this.seenCount = 0;
    this.salt = newSalt();
    await this.save();
    await this.state.storage.setAlarm(nextLook(now));
    if (before) await this.post(summary(before));
  }

  async post(content) {
    const url = this.env && this.env.STATS_WEBHOOK_URL;
    if (!url) return;
    try {
      await fetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ content, allowed_mentions: { parse: [] } }) });
    } catch {}
  }

  async alarm() {
    await this.roll(Date.now());
    await this.state.storage.setAlarm(nextLook(Date.now()));
  }

  async hit(ip, version) {
    await this.roll(Date.now());
    if (!ip) return;
    let v = typeof version === "string" && version ? version : "unknown";
    if (!this.seen.has(v) && !(v in this.t.users) && Object.keys(this.t.users).length >= VERSIONS_KEPT) v = "other";
    // (At the cap, nothing new is counted, so nothing is hashed either.)
    if (this.seenCount >= this.maxSeen) return;
    const h = await hashOf(this.salt, ip, v);
    let set = this.seen.get(v);
    if (!set) this.seen.set(v, (set = new Set()));
    if (set.has(h)) return;
    set.add(h);
    this.seenCount++;
    this.t.users[v] = (this.t.users[v] || 0) + 1;
    await this.save();
  }

  async download() {
    await this.roll(Date.now());
    this.t.downloadsToday++;
    this.t.downloadsTotal++;
    await this.save();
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
    if (pathname === "/feedback-allow") {
      return Response.json(await this.allowFeedback(body.ip));
    }
    return new Response("not found\n", { status: 404 });
  }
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
    const counted = request.method === "GET" && (answer.ok || answer.status === 304) && !request.headers.get("cf-worker");
    if (counted) tally(env, ctx, "hit", { ip: request.headers.get("cf-connecting-ip") || "", version: versionFrom(request.headers.get("user-agent")) });
  } catch {}
  return answer;
}

async function fromBucket(request, env, key) {
  if (!env || !env.RELEASES) return null;
  if (request.method !== "GET" && request.method !== "HEAD") return null;
  const object = await env.RELEASES.get(key, { onlyIf: request.headers });
  if (!object) return new Response("Not Found", { status: 404 });
  const headers = new Headers();
  object.writeHttpMetadata(headers);
  headers.set("etag", object.httpEtag);
  if (!("body" in object) || !object.body) return new Response(null, { status: 304, headers });
  return new Response(request.method === "HEAD" ? null : object.body, { status: 200, headers });
}
