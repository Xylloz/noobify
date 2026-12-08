// The daily stats (StatsCounter, src/stats.js) and the two hooks that feed it: the update
// checks' manifests (latest.json, latest-experimental.json) and the Download link. No
// network at all: the bucket, Discord's webhook and the downloads are stood in for here.
//   node relay/test-stats.mjs
import relay, { StatsCounter } from "./src/index.js";
import { LIVE_EDIT_MIN_MS, versionFrom, summary, liveSummary, nextLook, statsDay, utcDay, hasNoStats, isPreviewBot } from "./src/stats.js";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const BASE = "https://downloads.noobify.xyz";
const HOOK = "https://hooks.example/stats";
const MANIFEST = JSON.stringify({ version: "0.5.0", url: `${BASE}/v0.5.0/Noobify-0.5.0-setup.exe`, sha256: "ab".repeat(32), notes: "", page: "https://noobify.xyz/" });

// Everything "online": Discord's webhook (written down) and the downloads' own domain.
// The day's message is a plain POST to the webhook (`posts`); the live message is a POST
// with ?wait=true or a PATCH of …/messages/<id> (`live`), answered by `liveAnswer`.
let posts = [];
let asked = [];
let live = [];
let nextId = 100000000000000001n;
const discordLive = async (method, url) => {
  if (method === "POST") return Response.json({ id: String(nextId++), content: "" });
  return Response.json({ id: url.split("/messages/")[1].split("?")[0] });
};
let liveAnswer = discordLive;
globalThis.fetch = async (input, how = {}) => {
  const url = typeof input === "string" ? input : input.url;
  if (url === HOOK) {
    posts.push(JSON.parse(how.body));
    return new Response(null, { status: 204 });
  }
  if (url.startsWith("https://hooks.example/")) {
    const body = JSON.parse(how.body);
    live.push({ method: how.method, url, content: body.content, allowed_mentions: body.allowed_mentions });
    return liveAnswer(how.method, url);
  }
  asked.push(url);
  if (url === `${BASE}/latest.json` || url === `${BASE}/latest-experimental.json`) return new Response(MANIFEST, { status: 200, headers: { "content-type": "application/json" } });
  return new Response("not found", { status: 404 });
};

// The bucket, holding the two manifests.
const bucket = (fail = false) => ({
  got: [],
  async get(key, opts) {
    this.got.push(key);
    if (fail) throw new Error("bucket down");
    if (key !== "latest.json" && key !== "latest-experimental.json") return null;
    const meta = { httpEtag: '"e1"', writeHttpMetadata: (h) => (h.set("content-type", "application/json"), h.set("cache-control", "public, max-age=60, must-revalidate")) };
    if (opts && opts.onlyIf && opts.onlyIf.get("if-none-match") === '"e1"') return meta;
    return { ...meta, body: MANIFEST };
  },
});

// The one StatsCounter, over storage held here (so what it writes can be looked at).
function counter(hook = HOOK) {
  const kept = new Map();
  const alarms = [];
  const puts = [];
  const deletes = [];
  const storage = {
    kept,
    alarms,
    puts,
    deletes,
    get: async (k) => structuredClone(kept.get(k)),
    put: async (k, v) => {
      puts.push(k);
      kept.set(k, structuredClone(v));
    },
    delete: async (k) => {
      deletes.push(k);
      return kept.delete(k);
    },
    setAlarm: async (t) => void alarms.push(t),
  };
  const object = new StatsCounter({ storage }, { STATS_WEBHOOK_URL: hook });
  let names = [];
  const ns = { names, idFromName: (n) => (names.push(n), n), get: () => ({ fetch: (url, init) => object.fetch(new Request(url, init)) }) };
  return { object, storage, ns };
}

// A request's waitUntil, whose work is waited for before looking.
const later = () => {
  const work = [];
  return { work, waitUntil: (p) => work.push(p), done: () => Promise.allSettled(work) };
};

const check1 = async (path, { ip = "203.0.113.5", agent = "noobify/0.5.0", env, ctx = later(), method = "GET", headers = {} } = {}) => {
  const h = { "cf-connecting-ip": ip, ...headers };
  if (agent) h["user-agent"] = agent;
  const answer = await relay.fetch(new Request(`${BASE}${path}`, { method, headers: h }), env, ctx);
  const body = method === "HEAD" ? "" : await answer.text();
  await ctx.done();
  return { answer, body, ctx };
};

// What User-Agent says.
check(versionFrom("noobify/0.5.0") === "0.5.0" && versionFrom("noobify/0.5.1-beta.3 (Windows)") === "0.5.1-beta.3" && versionFrom("Mozilla/5.0 noobify/1.2.3.4") === "1.2.3.4", "the version from \"noobify/<version>\"");
check(versionFrom("ureq/3.5.2") === "unknown" && versionFrom("") === "unknown" && versionFrom(null) === "unknown" && versionFrom("noobify/<script>") === "unknown" && versionFrom("notnoobify/0.5.0") === "unknown", "anything else (ureq's own, none, junk): \"unknown\"");

// One person checking five times in a day is one user; upgrading moves version without
// doubling total; non-app "unknown", bots, and X-Noobify-No-Stats: 1 are ignored.
{
  const real = Date.now;
  let now = Date.UTC(2026, 11, 8, 17, 0, 0); // 2026-12-08 12:00:00 EST -> statsDay "2026-12-08"
  Date.now = () => now;
  try {
    const { object, storage, ns } = counter();
    const env = { STATS: ns, RELEASES: bucket() };
    let all200 = true;
    for (let i = 0; i < 5; i++) {
      const { answer, body } = await check1("/latest.json", { env });
      all200 &&= answer.status === 200 && body === MANIFEST;
    }
    check(all200, "latest.json, five times: the manifest every time, from the bucket");
    check(asked.length === 0, "the bucket answered: nothing fetched from anywhere else");
    check(JSON.stringify(object.t.users) === '{"0.5.0":1}', "the same address and version five times in a day: 1 user, not 5");
    check(ns.names.every((n) => n === "stats"), "counted by the object named \"stats\"");

    // Repeat hit with same IP & same version: zero storage writes, zero Discord live edits.
    const putsBeforeRepeat = storage.puts.length;
    const liveBeforeRepeat = live.length;
    await check1("/latest.json", { env, ip: "203.0.113.5", agent: "noobify/0.5.0" });
    check(storage.puts.length === putsBeforeRepeat && live.length === liveBeforeRepeat, "repeat hit (same IP, same version): zero storage writes and zero live edits");

    // Two more users on 0.5.1, plus IP .5 upgrading from 0.5.0 -> 0.5.1 (total stays 3, 0.5.0 deleted!).
    await check1("/latest.json", { env, ip: "203.0.113.6", agent: "noobify/0.5.1" });
    await check1("/latest-experimental.json", { env, ip: "203.0.113.7", agent: "noobify/0.5.1" });
    const putsBeforeMove = storage.puts.length;
    await check1("/latest.json", { env, ip: "203.0.113.5", agent: "noobify/0.5.1" });
    const movePuts = storage.puts.slice(putsBeforeMove).filter((k) => k.startsWith("seen:"));
    check(JSON.stringify(object.t.users) === '{"0.5.1":3}' && object.seenCount === 3 && object.seen.size === 3, "same IP upgrading 0.5.0 -> 0.5.1 moves version cleanly (total stays 3, old 0-count key removed)");
    check(movePuts.length === 1, "version upgrade writes only the single touched seen:<nibble> bucket");

    // Another user starts on 0.5.4-beta.3, then upgrades to 0.5.4-beta.4 while another stays on 0.5.4-beta.3.
    await check1("/latest-experimental.json", { env, ip: "203.0.113.20", agent: "noobify/0.5.4-beta.3" });
    await check1("/latest-experimental.json", { env, ip: "203.0.113.21", agent: "noobify/0.5.4-beta.3" });
    await check1("/latest-experimental.json", { env, ip: "203.0.113.20", agent: "noobify/0.5.4-beta.4" });
    check(JSON.stringify(object.t.users) === '{"0.5.1":3,"0.5.4-beta.3":1,"0.5.4-beta.4":1}' && object.seenCount === 5, "upgrade when others remain on old version decrements old version by 1 and increments new version by 1");

    // Dropped: non-Noobify "unknown" UAs, preview bots/crawlers (even with noobify UA),
    // X-Noobify-No-Stats: 1, HEAD, a Worker's own subrequest, and no address.
    const usersBeforeIgnored = JSON.stringify(object.t.users);
    const rUreq = await check1("/latest.json", { env, ip: "203.0.113.8", agent: "ureq/3.5.2" });
    const rNone = await check1("/latest.json", { env, ip: "203.0.113.8", agent: null });
    const rBrowser = await check1("/latest.json", { env, ip: "203.0.113.11", agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" });
    const rBot = await check1("/latest.json", { env, ip: "203.0.113.12", agent: "Discordbot/2.0 noobify/0.5.4-beta.4" });
    const rGoogle = await check1("/latest-experimental.json", { env, ip: "203.0.113.13", agent: "Mozilla/5.0 (compatible; Googlebot/2.1; noobify/0.5.4-beta.4)" });
    const rOptOut = await check1("/latest.json", { env, ip: "203.0.113.14", agent: "noobify/0.5.4-beta.4", headers: { "X-Noobify-No-Stats": "1" } });
    const rOptOutTrim = await check1("/latest-experimental.json", { env, ip: "203.0.113.15", agent: "noobify/0.5.4-beta.4", headers: { "x-noobify-no-stats": " 1 " } });
    await check1("/latest.json", { env, ip: "203.0.113.9", method: "HEAD" });
    await check1("/latest.json", { env, ip: "203.0.113.10", headers: { "cf-worker": "noobify.xyz" } });
    await check1("/latest.json", { env, ip: "" });
    check(
      [rUreq, rNone, rBrowser, rBot, rGoogle, rOptOut, rOptOutTrim].every((r) => r.answer.status === 200 && r.body === MANIFEST),
      "ignored requests (unknown UA, bots, X-Noobify-No-Stats: 1) still receive 200 manifest",
    );
    check(JSON.stringify(object.t.users) === usersBeforeIgnored && object.seenCount === 5, "unknown UAs, preview bots, X-Noobify-No-Stats: 1, HEAD, cf-worker, and empty IP: none counted");
    // X-Noobify-No-Stats: 0 is NOT an opt-out.
    await check1("/latest.json", { env, ip: "203.0.113.16", agent: "noobify/0.5.4-beta.4", headers: { "X-Noobify-No-Stats": "0" } });
    check(object.t.users["0.5.4-beta.4"] === 2 && object.seenCount === 6, "X-Noobify-No-Stats: 0 is still counted");

    // Storage holds NO raw IP address; holds seenSalt (64 hex) + sharded seen:<nibble> buckets
    // with 16-hex-char salted hashes + lastLiveEdit + tally + liveMessageId + liveDirty.
    const written = JSON.stringify([...storage.kept.entries()]);
    check(!/203\.0\.113/.test(written), "storage never holds any raw IP address");
    check(/^[0-9a-f]{64}$/.test(storage.kept.get("seenSalt")) && storage.kept.get("seenSalt") === object.salt, "storage persists the active day's 32-byte seenSalt");
    check(typeof storage.kept.get("lastLiveEdit") === "number" && storage.kept.get("lastLiveEdit") === now, "storage persists lastLiveEdit epoch ms");
    const shardKeys = [...storage.kept.keys()].filter((k) => k.startsWith("seen:"));
    check(shardKeys.length >= 1 && shardKeys.every((k) => /^seen:[0-9a-f]$/.test(k)), "storage persists touched seen:<nibble> shards");
    check([...object.seen.keys()].every((h) => /^[0-9a-f]{16}$/.test(h)) && object.seen.size === object.seenCount, "seen map holds 16-hex-char salted hashes -> version with seenCount === seen.size");
    const nonShardKeys = [...storage.kept.keys()].filter((k) => !k.startsWith("seen:")).sort().join();
    check(nonShardKeys === "lastLiveEdit,liveDirty,liveMessageId,seenSalt,tally" && storage.kept.get("liveDirty") === true && /^\d{15,25}$/.test(storage.kept.get("liveMessageId")) && Object.keys(storage.kept.get("tally")).sort().join() === "day,downloadsToday,downloadsTotal,users", "storage holds only expected keys (tally, seenSalt, seen:<nibble>, lastLiveEdit, liveMessageId, liveDirty)");
    check(storage.alarms.length >= 1 && storage.alarms[0] === nextLook(now) && new Date(storage.alarms[0]).toISOString() === "2026-12-09T14:00:00.000Z", "alarm scheduled for next 9:00 AM America/New_York (2026-12-09T14:00:00Z in EST)");

    // The Download link: normal counted, X-Noobify-No-Stats: 1 ignored (still 302).
    const manifests = { STATS: ns, DOWNLOAD: "experimental" };
    const ctx = later();
    const d = await relay.fetch(new Request("https://noobify.xyz/download"), manifests, ctx);
    await ctx.done();
    const ctx2 = later();
    await relay.fetch(new Request("https://noobify.xyz/download"), manifests, ctx2);
    await ctx2.done();
    const ctxOpt = later();
    const dOpt = await relay.fetch(new Request("https://noobify.xyz/download", { headers: { "X-Noobify-No-Stats": "1" } }), manifests, ctxOpt);
    await ctxOpt.done();
    check(d.status === 302 && d.headers.get("location") === `${BASE}/v0.5.0/Noobify-0.5.0-setup.exe`, "the Download link still sends to the setup program");
    check(dOpt.status === 302 && dOpt.headers.get("location") === `${BASE}/v0.5.0/Noobify-0.5.0-setup.exe`, "download with X-Noobify-No-Stats: 1 still redirects 302");
    check(object.t.downloadsToday === 2 && object.t.downloadsTotal === 2, "two normal downloads counted, opted-out download skipped (+2 today, 2 in all)");

    // 9:00 AM ET rollover: yesterday posted, seenSalt + ALL seen:0..f hard-deleted, fresh salt made.
    const saltBefore = object.salt;
    const dayBefore = object.t.day;
    now = nextLook(now); // 2026-12-09 09:00:00 EST -> statsDay "2026-12-09"
    posts = [];
    storage.deletes.length = 0;
    await check1("/latest.json", { env, ip: "203.0.113.5", agent: "noobify/0.5.0" });
    const want = `**Noobify Daily Stats — ${dayBefore} (9 AM–9 AM ET)**\nUsers today: 6 (0.5.1: 3 · 0.5.4-beta.4: 2 · 0.5.4-beta.3: 1)\nDownloads: +2 today (2 total)`;
    check(posts.length === 1 && posts[0].content === want, "the first check at/after 9 AM ET posts yesterday's summary:\n" + (posts[0] ? posts[0].content : "(nothing)"));
    check(posts.length === 1 && JSON.stringify(posts[0].allowed_mentions) === JSON.stringify({ parse: [] }), "the summary pings no one (allowed_mentions { parse: [] })");
    const deletedSet = new Set(storage.deletes);
    const allShardsDeleted = deletedSet.has("seenSalt") && [..."0123456789abcdef"].every((n) => deletedSet.has(`seen:${n}`));
    check(allShardsDeleted, "9 AM ET rollover hard-deletes seenSalt and all 16 seen:0..seen:f keys");
    check(object.salt !== saltBefore && /^[0-9a-f]{64}$/.test(object.salt) && storage.kept.get("seenSalt") === object.salt, "a new random 32-byte salt generated and saved for the new day");
    const storedShardsAfter = [...storage.kept.keys()].filter((k) => k.startsWith("seen:"));
    check(object.t.day === "2026-12-09" && JSON.stringify(object.t.users) === '{"0.5.0":1}' && object.seen.size === 1 && object.seenCount === 1 && storedShardsAfter.length === 1, "yesterday's hashes wiped: the same address is a new user of the new day");
    check(object.t.downloadsToday === 0 && object.t.downloadsTotal === 2, "downloads today back to 0, all-time kept");

    // The 9 AM ET alarm a day later with no check: posts that day once, leaves ZERO seen:* keys.
    posts = [];
    const dayTwo = object.t.day;
    now = nextLook(now); // 2026-12-10 09:00:00 EST
    await object.alarm();
    await object.alarm();
    check(posts.length === 1 && posts[0].content === `**Noobify Daily Stats — ${dayTwo} (9 AM–9 AM ET)**\nUsers today: 1 (0.5.0: 1)\nDownloads: +0 today (2 total)`, "the 9 AM ET alarm posts the day before once (a second alarm the same day posts nothing)");
    check([...storage.kept.keys()].filter((k) => k.startsWith("seen:")).length === 0 && object.seen.size === 0, "after an empty-day rollover, zero seen:* keys remain in storage");
  } finally {
    Date.now = real;
  }
}

// Durable Object idle eviction / restart within the same stats day:
// - seenSalt, seen:0..seen:f, tally, liveMessageId, and lastLiveEdit all survive
// - repeat hit from same IP is NOT double-counted
// - upgrade hit from same IP after restart moves version cleanly without doubling total
// - cold wake within 60s respects persisted lastLiveEdit (no early Discord edit)
{
  const real = Date.now;
  let now = Date.UTC(2026, 11, 8, 17, 0, 0); // 2026-12-08 12:00:00 EST
  Date.now = () => now;
  try {
    const { storage, ns } = counter();
    const env = { STATS: ns, RELEASES: bucket() };
    live = [];
    await check1("/latest.json", { env, ip: "198.51.100.1", agent: "noobify/0.5.4-beta.3" });
    await check1("/latest.json", { env, ip: "198.51.100.2", agent: "noobify/0.5.4-beta.3" });
    check(live.length === 1, "initial hit created live message once");

    // Simulate DO idle eviction 10 seconds later (within LIVE_EDIT_MIN_MS = 60s).
    now += 10_000;
    const again = new StatsCounter({ storage }, { STATS_WEBHOOK_URL: HOOK });
    const nsAgain = { idFromName: (n) => n, get: () => ({ fetch: (url, init) => again.fetch(new Request(url, init)) }) };
    const envAgain = { STATS: nsAgain, RELEASES: bucket() };

    // Same IP & same version after restart: deduplicated (NOT counted again!).
    live = [];
    await check1("/latest.json", { env: envAgain, ip: "198.51.100.1", agent: "noobify/0.5.4-beta.3" });
    check(JSON.stringify(again.t.users) === '{"0.5.4-beta.3":2}' && again.seenCount === 2 && live.length === 0, "after DO eviction, same IP & same version is deduplicated (not double-counted)");

    // Same IP upgrading after restart: moves version cleanly without doubling total, AND
    // respects persisted lastLiveEdit (only 10s elapsed < 60s -> no early Discord edit!).
    await check1("/latest-experimental.json", { env: envAgain, ip: "198.51.100.1", agent: "noobify/0.5.4-beta.4" });
    check(JSON.stringify(again.t.users) === '{"0.5.4-beta.3":1,"0.5.4-beta.4":1}' && again.seenCount === 2, "after DO eviction, same IP upgrading moves version without doubling daily total");
    check(live.length === 0 && again.dirtyLive === true && storage.alarms.at(-1) === Date.UTC(2026, 11, 8, 17, 0, 0) + LIVE_EDIT_MIN_MS, "after DO eviction within 60s, persisted lastLiveEdit prevents early Discord edit and arms alarm at lastLiveEdit + 60s");

    // At 9 AM ET rollover on another cold DO instance: yesterday's exact counts are posted.
    const third = new StatsCounter({ storage }, { STATS_WEBHOOK_URL: HOOK });
    posts = [];
    now = nextLook(now);
    await third.alarm();
    check(posts.length === 1 && posts[0].content.includes("Users today: 2 (0.5.4-beta.3: 1 · 0.5.4-beta.4: 1)"), "after restart, the day's accurate counts are posted at 9 AM ET rollover");
  } finally {
    Date.now = real;
  }
}

// First-deploy upgrade path from legacy UTC-stored tally (no seenSalt / seen:* / lastLiveEdit):
// preserves tally, downloadsTotal, and liveMessageId without resetting mid-day.
{
  const real = Date.now;
  let now = Date.UTC(2026, 11, 8, 18, 0, 0); // 2026-12-08 13:00:00 EST -> statsDay "2026-12-08"
  Date.now = () => now;
  try {
    const { object, storage } = counter();
    storage.kept.set("tally", { day: "2026-12-08", users: { "0.5.4-beta.3": 12 }, downloadsToday: 3, downloadsTotal: 99 });
    storage.kept.set("liveMessageId", "987654321098765432");
    await object.hit("198.51.100.50", "0.5.4-beta.4");
    check(
      object.t.day === "2026-12-08" &&
        object.t.users["0.5.4-beta.3"] === 12 &&
        object.t.users["0.5.4-beta.4"] === 1 &&
        object.t.downloadsToday === 3 &&
        object.t.downloadsTotal === 99 &&
        object.liveMessageId === "987654321098765432" &&
        /^[0-9a-f]{64}$/.test(storage.kept.get("seenSalt")),
      "upgrade from legacy tally without seenSalt preserves counts, downloadsTotal, and liveMessageId and saves fresh seenSalt",
    );
  } finally {
    Date.now = real;
  }
}

// Backward-rollover guard: when legacy UTC `tally.day` is ahead of `statsDay(now)`
// (e.g. first wake after deploying 9 AM ET rollover between 7 PM and 9 AM ET, or a
// backward clock step), clamp `tally.day = today` without posting a bogus archive,
// preserve counts/downloads/liveMessageId, persist seenSalt, and roll cleanly at 9 AM ET.
{
  const real = Date.now;
  let now = Date.UTC(2026, 11, 9, 3, 0, 0); // 2026-12-08 22:00:00 EST -> statsDay "2026-12-08", UTC day "2026-12-09"
  Date.now = () => now;
  try {
    const { object, storage } = counter();
    storage.kept.set("tally", { day: "2026-12-09", users: { "0.5.4-beta.4": 7 }, downloadsToday: 2, downloadsTotal: 50 });
    storage.kept.set("liveMessageId", "111222333444555666");
    posts = [];
    await object.hit("198.51.100.60", "0.5.4-beta.4");
    check(
      posts.length === 0 &&
        object.t.day === "2026-12-08" &&
        storage.kept.get("tally").day === "2026-12-08" &&
        object.t.users["0.5.4-beta.4"] === 8 &&
        object.t.downloadsToday === 2 &&
        object.t.downloadsTotal === 50 &&
        object.liveMessageId === "111222333444555666" &&
        /^[0-9a-f]{64}$/.test(storage.kept.get("seenSalt")),
      "legacy UTC day > statsDay(now) clamps day to today without posting a bogus archive or wiping counts",
    );
    // At the real 9 AM ET boundary (2026-12-09 09:00:00 EST), rolls forward and posts once.
    now = nextLook(now);
    posts = [];
    await object.alarm();
    check(
      posts.length === 1 &&
        posts[0].content === "**Noobify Daily Stats — 2026-12-08 (9 AM–9 AM ET)**\nUsers today: 8 (0.5.4-beta.4: 8)\nDownloads: +2 today (50 total)" &&
        object.t.day === "2026-12-09",
      "after backward clamp, real 9 AM ET alarm rolls forward and posts the clamped day cleanly",
    );
  } finally {
    Date.now = real;
  }
}

// Concurrent hits during rollover: Day 1 archive is posted exactly once with Day 1's
// counts, Day 2 hits are never double-counted or mixed into Day 1, and stored seen shards
// match Day 2's in-memory seen map cleanly.
{
  const real = Date.now;
  let now = Date.UTC(2026, 11, 8, 17, 0, 0); // 2026-12-08 12:00:00 EST
  Date.now = () => now;
  try {
    const { object, storage } = counter();
    await object.hit("203.0.113.1", "0.5.4-beta.3");
    await object.hit("203.0.113.2", "0.5.4-beta.3");
    now = nextLook(now); // 2026-12-09 09:00:00 EST
    posts = [];
    await Promise.all([
      object.alarm(),
      object.hit("203.0.113.50", "0.5.4-beta.4"),
      object.hit("203.0.113.50", "0.5.4-beta.4"),
      object.hit("203.0.113.51", "0.5.4-beta.4"),
    ]);
    const storedHashes = [];
    for (const [k, v] of storage.kept.entries()) {
      if (k.startsWith("seen:")) storedHashes.push(...Object.keys(v));
    }
    check(
      posts.length === 1 &&
        posts[0].content === "**Noobify Daily Stats — 2026-12-08 (9 AM–9 AM ET)**\nUsers today: 2 (0.5.4-beta.3: 2)\nDownloads: +0 today (0 total)",
      "concurrent hits during rollover post Day 1 archive exactly once with untouched Day 1 counts",
    );
    check(
      object.t.day === "2026-12-09" &&
        JSON.stringify(object.t.users) === '{"0.5.4-beta.4":2}' &&
        object.seenCount === 2 &&
        object.seen.size === 2 &&
        storedHashes.length === 2 &&
        storedHashes.every((h) => object.seen.has(h)),
      "concurrent hits during rollover count Day 2 users accurately with zero double-counting or stale Day 1 shards",
    );
  } finally {
    Date.now = real;
  }
}

// Concurrent same-IP hit serialization (e.g. latest.json + latest-experimental.json arriving together):
// never double-counts and never corrupts version counts on simultaneous upgrade.
{
  const real = Date.now;
  Date.now = () => Date.UTC(2026, 11, 8, 17, 0, 0);
  try {
    const { object, ns } = counter();
    const env = { STATS: ns, RELEASES: bucket() };
    await Promise.all([
      check1("/latest.json", { env, ip: "203.0.113.77", agent: "noobify/0.5.4-beta.4" }),
      check1("/latest-experimental.json", { env, ip: "203.0.113.77", agent: "noobify/0.5.4-beta.4" }),
      check1("/latest.json", { env, ip: "203.0.113.77", agent: "noobify/0.5.4-beta.4" }),
      check1("/latest-experimental.json", { env, ip: "203.0.113.77", agent: "noobify/0.5.4-beta.4" }),
    ]);
    check(JSON.stringify(object.t.users) === '{"0.5.4-beta.4":1}' && object.seenCount === 1, "concurrent same-IP same-version hits serialize cleanly (1 user, never double-counted)");

    // Simultaneous hits from same IP across two versions: total stays 1, counts stay consistent.
    await Promise.all([
      object.hit("203.0.113.88", "0.5.4-beta.3"),
      object.hit("203.0.113.88", "0.5.4-beta.4"),
    ]);
    const total = Object.values(object.t.users).reduce((n, c) => n + c, 0);
    check(total === 2 && object.seenCount === 2 && object.t.users["0.5.4-beta.4"] === 2 && !("0.5.4-beta.3" in object.t.users), "concurrent same-IP upgrade hits serialize cleanly without corrupting version counts");
  } finally {
    Date.now = real;
  }
}

// Made-up versions can't make the message endless, and tracked <-> "other" version moves
// keep totals and bucket counts accurate.
{
  const { object, ns } = counter();
  const env = { STATS: ns, RELEASES: bucket() };
  for (let i = 0; i < 30; i++) await check1("/latest.json", { env, ip: `192.0.2.${i}`, agent: `noobify/9.9.${i}` });
  check(Object.keys(object.t.users).length === 21 && object.t.users.other === 10, "past 20 versions in a day, the rest count as \"other\"");
  // An existing user switching to another unkept version stays in "other" without doubling.
  await check1("/latest.json", { env, ip: "192.0.2.25", agent: "noobify/9.9.99" });
  check(Object.keys(object.t.users).length === 21 && object.t.users.other === 10 && object.seenCount === 30, "already-other user switching to another unkept version is a no-op");
  // Tracked -> "other": add a second user on tracked 9.9.0, then move one of them to an unkept version.
  await check1("/latest.json", { env, ip: "192.0.2.200", agent: "noobify/9.9.0" });
  check(object.t.users["9.9.0"] === 2 && object.seenCount === 31, "second user on tracked 9.9.0 counted");
  await check1("/latest.json", { env, ip: "192.0.2.200", agent: "noobify/9.9.88" });
  check(object.t.users["9.9.0"] === 1 && object.t.users.other === 11 && object.seenCount === 31 && Object.values(object.t.users).reduce((a, b) => a + b, 0) === 31, "tracked -> \"other\" move decrements tracked version and increments \"other\" without changing total");
  // "other" -> tracked: move that user from "other" to tracked 9.9.1.
  await check1("/latest.json", { env, ip: "192.0.2.200", agent: "noobify/9.9.1" });
  check(object.t.users["9.9.1"] === 2 && object.t.users.other === 10 && object.seenCount === 31 && Object.values(object.t.users).reduce((a, b) => a + b, 0) === 31, "\"other\" -> tracked move decrements \"other\" and increments tracked version without changing total");
  // Draining "other" to 0 deletes the "other" key cleanly.
  for (let i = 20; i < 30; i++) await check1("/latest.json", { env, ip: `192.0.2.${i}`, agent: "noobify/9.9.1" });
  check(!("other" in object.t.users) && object.t.users["9.9.1"] === 12 && object.seenCount === 31 && Object.keys(object.t.users).length === 20, "moving all \"other\" users to tracked versions removes the \"other\" key cleanly");
  // Sole user on tracked 9.9.0 upgrading to brand-new 9.9.50 frees its slot (no spill to "other").
  await check1("/latest.json", { env, ip: "192.0.2.0", agent: "noobify/9.9.50" });
  check(!("9.9.0" in object.t.users) && object.t.users["9.9.50"] === 1 && !("other" in object.t.users) && Object.keys(object.t.users).length === 20 && object.seenCount === 31, "sole user on a tracked version upgrading to a new version frees its slot cleanly");
}

// summary(), liveSummary(), statsDay(), and nextLook() — EST, EDT, DST spring-forward
// (2026-03-08, 23h day) and fall-back (2026-11-01, 25h day), plus year/leap boundaries.
check(
  summary({ day: "2026-12-01", users: {}, downloadsToday: 0, downloadsTotal: 7 }) === "**Noobify Daily Stats — 2026-12-01 (9 AM–9 AM ET)**\nUsers today: 0\nDownloads: +0 today (7 total)",
  "a day with nobody: \"Users today: 0\" and 9 AM–9 AM ET label",
);
check(
  liveSummary({ day: "2026-12-08", users: { "0.5.4-beta.4": 2 }, downloadsToday: 1, downloadsTotal: 10 }, Date.UTC(2026, 11, 8, 17, 0, 0)) ===
    `**Noobify Live Stats — 2026-12-08 (since 9 AM ET)**\nUsers today: 2 (0.5.4-beta.4: 2)\nDownloads: +1 today (10 total)\nUpdated <t:${Math.floor(Date.UTC(2026, 11, 8, 17, 0, 0) / 1000)}:R>`,
  "liveSummary uses \"(since 9 AM ET)\" wording",
);
check(utcDay(Date.UTC(2026, 11, 1, 23, 59, 59)) === "2026-12-01", "utcDay still exported and accurate");
{
  // EST (UTC-5): 9:00 AM EST === 14:00 UTC.
  const beforeEst = Date.UTC(2026, 11, 8, 13, 59, 59, 999); // Dec 8 08:59:59.999 EST
  const atEst = Date.UTC(2026, 11, 8, 14, 0, 0, 0); // Dec 8 09:00:00.000 EST
  check(statsDay(beforeEst) === "2026-12-07" && statsDay(atEst) === "2026-12-08", "EST 9 AM boundary: 08:59:59 ET -> prev day, 09:00:00 ET -> current day");
  check(nextLook(beforeEst) === atEst && nextLook(atEst) === Date.UTC(2026, 11, 9, 14, 0, 0), "EST nextLook: 14:00:00Z");

  // EDT (UTC-4): 9:00 AM EDT === 13:00 UTC.
  const beforeEdt = Date.UTC(2026, 6, 8, 12, 59, 59, 999); // Jul 8 08:59:59.999 EDT
  const atEdt = Date.UTC(2026, 6, 8, 13, 0, 0, 0); // Jul 8 09:00:00.000 EDT
  check(statsDay(beforeEdt) === "2026-07-07" && statsDay(atEdt) === "2026-07-08", "EDT 9 AM boundary: 08:59:59 ET -> prev day, 09:00:00 ET -> current day");
  check(nextLook(beforeEdt) === atEdt && nextLook(atEdt) === Date.UTC(2026, 6, 9, 13, 0, 0), "EDT nextLook: 13:00:00Z");

  // Spring forward (2026-03-08): 2026-03-07 09:00 EST (14:00Z) -> 2026-03-08 09:00 EDT (13:00Z) = 23 hours!
  const springStart = Date.UTC(2026, 2, 7, 14, 0, 0);
  const springNext = nextLook(springStart);
  check(
    springNext === Date.UTC(2026, 2, 8, 13, 0, 0) &&
      springNext - springStart === 23 * 3600 * 1000 &&
      statsDay(springStart) === "2026-03-07" &&
      statsDay(springNext - 1) === "2026-03-07" &&
      statsDay(springNext) === "2026-03-08",
    "DST spring-forward (2026-03-08): 23-hour stats day, nextLook lands at 2026-03-08T13:00:00Z (09:00 EDT)",
  );

  // Fall back (2026-11-01): 2026-10-31 09:00 EDT (13:00Z) -> 2026-11-01 09:00 EST (14:00Z) = 25 hours!
  const fallStart = Date.UTC(2026, 9, 31, 13, 0, 0);
  const fallNext = nextLook(fallStart);
  const fallRepeat1 = Date.UTC(2026, 10, 1, 5, 30, 0); // 01:30 EDT (first 1 AM)
  const fallRepeat2 = Date.UTC(2026, 10, 1, 6, 30, 0); // 01:30 EST (second 1 AM)
  check(
    fallNext === Date.UTC(2026, 10, 1, 14, 0, 0) &&
      fallNext - fallStart === 25 * 3600 * 1000 &&
      statsDay(fallStart) === "2026-10-31" &&
      statsDay(fallRepeat1) === "2026-10-31" &&
      statsDay(fallRepeat2) === "2026-10-31" &&
      nextLook(fallRepeat1) === fallNext &&
      nextLook(fallRepeat2) === fallNext &&
      statsDay(fallNext - 1) === "2026-10-31" &&
      statsDay(fallNext) === "2026-11-01",
    "DST fall-back (2026-11-01): 25-hour stats day including repeated 1 AM hour, nextLook lands at 2026-11-01T14:00:00Z (09:00 EST)",
  );

  // Year boundary & leap-year boundary.
  const jan1Early = Date.UTC(2027, 0, 1, 13, 0, 0); // 2027-01-01 08:00 EST -> "2026-12-31"
  check(statsDay(jan1Early) === "2026-12-31" && nextLook(jan1Early) === Date.UTC(2027, 0, 1, 14, 0, 0) && statsDay(nextLook(jan1Early)) === "2027-01-01", "year rollover: Jan 1 08:00 ET belongs to Dec 31, rolls at Jan 1 09:00 ET");
  const mar1LeapEarly = Date.UTC(2024, 2, 1, 13, 0, 0); // 2024-03-01 08:00 EST -> "2024-02-29"
  check(statsDay(mar1LeapEarly) === "2024-02-29", "leap-year rollover: Mar 1 08:00 ET belongs to Feb 29");
  check(hasNoStats(new Request(BASE, { headers: { "X-Noobify-No-Stats": " 1 " } })) && !hasNoStats(new Request(BASE, { headers: { "X-Noobify-No-Stats": "0" } })) && !hasNoStats(new Request(BASE)), "hasNoStats trims and matches \"1\" only");
  check(isPreviewBot("Discordbot/2.0") && !isPreviewBot("noobify/0.5.4-beta.4"), "isPreviewBot exported from stats.js");
}

// Fail-open: whatever the counter does, the manifest is answered as before.
{
  const throwsOnGet = { idFromName: (n) => n, get: () => { throw new Error("no object"); } };
  const throwsOnFetch = { idFromName: (n) => n, get: () => ({ fetch: async () => { throw new Error("object down"); } }) };
  const throwsOnName = { idFromName: () => { throw new Error("bad name"); } };
  const hangs = { idFromName: (n) => n, get: () => ({ fetch: () => new Promise(() => {}) }) };
  for (const [what, STATS] of [["get() throwing", throwsOnGet], ["its fetch throwing", throwsOnFetch], ["idFromName throwing", throwsOnName]]) {
    const ctx = later();
    const { answer, body } = await check1("/latest.json", { env: { STATS, RELEASES: bucket() }, ctx });
    const settled = await ctx.done();
    check(answer.status === 200 && body === MANIFEST && settled.every((s) => s.status === "fulfilled"), `the counter's ${what}: latest.json still 200 with the manifest, nothing rejected`);
  }
  {
    const ctx = { work: [], waitUntil(p) { this.work.push(p); }, done: async () => {} };
    const answer = await relay.fetch(new Request(`${BASE}/latest.json`, { headers: { "user-agent": "noobify/0.5.0" } }), { STATS: hangs, RELEASES: bucket() }, ctx);
    check(answer.status === 200 && (await answer.text()) === MANIFEST && ctx.work.length === 1, "the counter never answering: latest.json answered at once (the count waits in waitUntil)");
  }
  {
    const throwingCtx = { waitUntil() { throw new Error("no waitUntil"); } };
    const answer = await relay.fetch(new Request(`${BASE}/latest.json`), { STATS: throwsOnFetch, RELEASES: bucket() }, throwingCtx);
    check(answer.status === 200 && (await answer.text()) === MANIFEST, "waitUntil itself throwing: still 200");
    const none = await relay.fetch(new Request(`${BASE}/latest-experimental.json`), { RELEASES: bucket() });
    check(none.status === 200 && (await none.text()) === MANIFEST, "no counter and no ctx at all: still 200");
  }
  {
    const ctx = later();
    const d = await relay.fetch(new Request("https://noobify.xyz/download"), { STATS: throwsOnFetch }, ctx);
    await ctx.done();
    check(d.status === 302 && d.headers.get("location") === `${BASE}/v0.5.0/Noobify-0.5.0-setup.exe`, "the counter failing: the Download link still a 302 to the setup program");
  }
}

// The bucket's answer, as its own domain would give it.
{
  const b = bucket();
  const { answer } = await check1("/latest.json", { env: { RELEASES: b } });
  check(answer.headers.get("content-type") === "application/json" && answer.headers.get("cache-control") === "public, max-age=60, must-revalidate" && answer.headers.get("etag") === '"e1"', "the bucket's Content-Type, Cache-Control and ETag");
  check(b.got.join() === "latest.json", "only latest.json asked of the bucket");
  const same = await check1("/latest.json", { env: { RELEASES: b }, headers: { "if-none-match": '"e1"' } });
  check(same.answer.status === 304 && same.body === "", "If-None-Match the same: 304");
  const head = await check1("/latest-experimental.json", { env: { RELEASES: b }, method: "HEAD" });
  check(head.answer.status === 200 && head.answer.headers.get("etag") === '"e1"', "HEAD: 200 with the headers");
  // R2 HEAD hardening: uses RELEASES.head() when available (zero body stream opened),
  // and cleanly cancels object.body when falling back to get() (e.g. conditional HEAD).
  {
    const headed = [];
    const got = [];
    let cancelled = 0;
    const meta = { httpEtag: '"e2"', writeHttpMetadata: (h) => h.set("content-type", "application/json") };
    const r2 = {
      async head(key) {
        headed.push(key);
        return key === "latest.json" ? meta : null;
      },
      async get(key, opts) {
        got.push(key);
        if (key !== "latest.json") return null;
        if (opts?.onlyIf?.get("if-none-match") === '"e2"') return meta;
        return {
          ...meta,
          body: new ReadableStream({
            start(c) {
              c.enqueue(new TextEncoder().encode(MANIFEST));
              c.close();
            },
            cancel() {
              cancelled++;
            },
          }),
        };
      },
    };
    const h1 = await check1("/latest.json", { env: { RELEASES: r2 }, method: "HEAD" });
    check(h1.answer.status === 200 && h1.answer.headers.get("etag") === '"e2"' && headed.join() === "latest.json" && got.length === 0, "unconditional HEAD /latest.json uses RELEASES.head() without opening a body stream");
    const hMiss = await check1("/latest-experimental.json", { env: { RELEASES: r2 }, method: "HEAD" });
    check(hMiss.answer.status === 404 && headed.length === 2 && got.length === 0, "HEAD on missing manifest uses RELEASES.head() and answers 404");
    const h304 = await check1("/latest.json", { env: { RELEASES: r2 }, method: "HEAD", headers: { "if-none-match": '"e2"' } });
    check(h304.answer.status === 304 && got.length === 1 && cancelled === 0, "conditional HEAD matching ETag returns 304");
    const h200 = await check1("/latest.json", { env: { RELEASES: r2 }, method: "HEAD", headers: { "if-none-match": '"old"' } });
    check(h200.answer.status === 200 && h200.answer.headers.get("etag") === '"e2"' && got.length === 2 && cancelled === 1, "conditional HEAD returning a body cancels object.body cleanly (no stream leak)");
    const noHead = { get: r2.get };
    const hFallback = await check1("/latest.json", { env: { RELEASES: noHead }, method: "HEAD" });
    check(hFallback.answer.status === 200 && cancelled === 2, "HEAD without RELEASES.head() cancels object.body cleanly");
  }
  // No bucket bound, or the bucket failing: the same file from the downloads' domain.
  asked = [];
  const off = await check1("/latest.json", { env: {} });
  check(off.answer.status === 200 && off.body === MANIFEST && asked.join() === `${BASE}/latest.json`, "no bucket bound: fetched from noobify's downloads as it came");
  asked = [];
  const down = await check1("/latest-experimental.json", { env: { RELEASES: bucket(true) } });
  check(down.answer.status === 200 && down.body === MANIFEST && asked.join() === `${BASE}/latest-experimental.json`, "the bucket failing: fetched from noobify's downloads");
  // Anything else at that domain never reaches this code (only the two routes do), and
  // the relay's own paths are as they were.
  asked = [];
  const exe = await relay.fetch(new Request(`${BASE}/v0.5.0/Noobify-0.5.0-setup.exe`), { RELEASES: b });
  check(exe.status === 404 && b.got.length === 3 && asked.length === 0, "a setup program's path isn't served by the relay (the bucket's domain serves it)");
}

// The day's hashes are bounded: past the cap, nothing new is held or counted until
// the next 9 AM ET rollover.
{
  const real = Date.now;
  let now = Date.UTC(2026, 11, 8, 17, 0, 0);
  Date.now = () => now;
  try {
    const { object, ns } = counter();
    const env = { STATS: ns, RELEASES: bucket() };
    check(object.maxSeen === 50000, "at most 50,000 hashes held in a day");
    object.maxSeen = 3;
    for (let i = 1; i <= 5; i++) await check1("/latest.json", { env, ip: `198.51.100.${i}`, agent: i % 2 ? "noobify/0.5.0" : "noobify/0.5.1" });
    await check1("/latest.json", { env, ip: "198.51.100.1", agent: "noobify/0.5.0" });
    const held = object.seen.size;
    const counted = Object.values(object.t.users).reduce((n, c) => n + c, 0);
    check(held === 3 && object.seenCount === 3 && counted === 3, "five addresses with a cap of 3: 3 held and counted, the rest not");
    // An existing address changing version while at MAX_SEEN still moves version cleanly without increasing seenCount or total.
    await check1("/latest-experimental.json", { env, ip: "198.51.100.1", agent: "noobify/0.5.2" });
    const countedAfterMove = Object.values(object.t.users).reduce((n, c) => n + c, 0);
    check(
      object.seen.size === 3 &&
        object.seenCount === 3 &&
        countedAfterMove === 3 &&
        object.t.users["0.5.0"] === 1 &&
        object.t.users["0.5.1"] === 1 &&
        object.t.users["0.5.2"] === 1,
      "existing address upgrading version while at MAX_SEEN moves version cleanly without increasing seenCount or total",
    );
    now = nextLook(now);
    await check1("/latest.json", { env, ip: "198.51.100.9" });
    check(object.seenCount === 1 && JSON.stringify(object.t.users) === '{"0.5.0":1}', "the next 9 AM ET day starts the count over");
  } finally {
    Date.now = real;
  }
}

// Only GET and HEAD reach the bucket or the downloads' domain.
for (const method of ["POST", "PUT", "DELETE"]) {
  const b = bucket();
  const { ns } = counter();
  asked = [];
  const ctx = later();
  const answer = await relay.fetch(new Request(`${BASE}/latest.json`, { method, headers: { "cf-connecting-ip": "203.0.113.5" } }), { STATS: ns, RELEASES: b }, ctx);
  check(answer.status === 405 && answer.headers.get("allow") === "GET, HEAD" && b.got.length === 0 && asked.length === 0 && ctx.work.length === 0, `${method} /latest.json: 405, Allow: GET, HEAD, nothing fetched or counted`);
}

console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
