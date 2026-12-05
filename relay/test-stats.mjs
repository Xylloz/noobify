// The daily stats (StatsCounter, src/stats.js) and the two hooks that feed it: the update
// checks' manifests (latest.json, latest-experimental.json) and the Download link. No
// network at all: the bucket, Discord's webhook and the downloads are stood in for here.
//   node relay/test-stats.mjs
import relay, { StatsCounter } from "./src/index.js";
import { versionFrom, summary, nextLook, utcDay } from "./src/stats.js";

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
  const storage = { kept, alarms, get: async (k) => structuredClone(kept.get(k)), put: async (k, v) => void kept.set(k, structuredClone(v)), delete: async (k) => kept.delete(k), setAlarm: async (t) => void alarms.push(t) };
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

// One person checking five times in a day is one user.
{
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
  // Two versions, and an address on two versions.
  await check1("/latest.json", { env, ip: "203.0.113.6", agent: "noobify/0.5.1" });
  await check1("/latest-experimental.json", { env, ip: "203.0.113.7", agent: "noobify/0.5.1" });
  await check1("/latest.json", { env, ip: "203.0.113.5", agent: "noobify/0.5.1" });
  await check1("/latest.json", { env, ip: "203.0.113.8", agent: "ureq/3.5.2" });
  await check1("/latest.json", { env, ip: "203.0.113.8", agent: null });
  check(JSON.stringify(object.t.users) === '{"0.5.0":1,"0.5.1":3,"unknown":1}', "two versions counted apart (0.5.0: 1, 0.5.1: 3), and no noobify User-Agent as unknown");
  // Not counted: HEAD, a Worker's own subrequest, and a request with no address.
  await check1("/latest.json", { env, ip: "203.0.113.9", method: "HEAD" });
  await check1("/latest.json", { env, ip: "203.0.113.10", headers: { "cf-worker": "noobify.xyz" } });
  await check1("/latest.json", { env, ip: "" });
  check(JSON.stringify(object.t.users) === '{"0.5.0":1,"0.5.1":3,"unknown":1}', "HEAD, a Worker's own subrequest, and no address: not counted");

  // What is written down: numbers alone; no address, no hash, no salt.
  const written = JSON.stringify([...storage.kept.entries()]);
  check(!/203\.0\.113/.test(written) && !written.includes(object.salt) && ![...object.seen.values()].some((s) => [...s].some((h) => written.includes(h))), "storage holds no address, hash or salt");
  // (Plus the live message's id, and "liveDirty" while an edit waits for its minute: here,
  // after several checks inside one minute, it does.)
  check([...storage.kept.keys()].sort().join() === "liveDirty,liveMessageId,tally" && storage.kept.get("liveDirty") === true && /^\d{15,25}$/.test(storage.kept.get("liveMessageId")) && Object.keys(storage.kept.get("tally")).sort().join() === "day,downloadsToday,downloadsTotal,users", "storage holds only the day, users by version and download counts (and the live message's id and waiting flag)");
  check([...object.seen.values()].every((s) => [...s].every((h) => /^[0-9a-f]{16}$/.test(h))), "in memory, 16-hex-char salted hashes only");
  check(storage.alarms.length >= 1 && storage.alarms[0] === nextLook(Date.now()) && new Date(storage.alarms[0]).toISOString().endsWith("T00:05:00.000Z"), "an alarm at 00:05 UTC the next day");

  // The Download link, counted.
  const manifests = { STATS: ns, DOWNLOAD: "experimental" };
  const ctx = later();
  const d = await relay.fetch(new Request("https://noobify.xyz/download"), manifests, ctx);
  await ctx.done();
  const ctx2 = later();
  await relay.fetch(new Request("https://noobify.xyz/download"), manifests, ctx2);
  await ctx2.done();
  check(d.status === 302 && d.headers.get("location") === `${BASE}/v0.5.0/Noobify-0.5.0-setup.exe`, "the Download link still sends to the setup program");
  check(object.t.downloadsToday === 2 && object.t.downloadsTotal === 2, "two downloads: +2 today, 2 in all");

  // Midnight: the day posted, its hashes and salt gone.
  const saltBefore = object.salt;
  const dayBefore = object.t.day;
  const real = Date.now;
  Date.now = () => real() + 24 * 3600 * 1000;
  posts = [];
  try {
    await check1("/latest.json", { env, ip: "203.0.113.5", agent: "noobify/0.5.0" });
  } finally {
    Date.now = real;
  }
  const want = `**Noobify Daily Stats — ${dayBefore}**\nUsers today: 5 (0.5.1: 3 · 0.5.0: 1 · unknown: 1)\nDownloads: +2 today (2 total)`;
  check(posts.length === 1 && posts[0].content === want, "the first check after midnight posts yesterday's summary:\n" + (posts[0] ? posts[0].content : "(nothing)"));
  check(posts.length === 1 && JSON.stringify(posts[0].allowed_mentions) === JSON.stringify({ parse: [] }), "the summary pings no one (allowed_mentions { parse: [] })");
  check(object.salt !== saltBefore && /^[0-9a-f]{64}$/.test(object.salt), "a new random 32-byte salt for the new day");
  check(object.t.day !== dayBefore && JSON.stringify(object.t.users) === '{"0.5.0":1}' && [...object.seen.values()].reduce((n, s) => n + s.size, 0) === 1, "yesterday's hashes wiped: the same address is a new user of the new day");
  check(object.t.downloadsToday === 0 && object.t.downloadsTotal === 2, "downloads today back to 0, all-time kept");

  // The alarm, a day later still with no check: posts that day, once.
  posts = [];
  const dayTwo = object.t.day;
  Date.now = () => real() + 2 * 24 * 3600 * 1000 + 6 * 60 * 1000;
  try {
    await object.alarm();
    await object.alarm();
  } finally {
    Date.now = real;
  }
  check(posts.length === 1 && posts[0].content === `**Noobify Daily Stats — ${dayTwo}**\nUsers today: 1 (0.5.0: 1)\nDownloads: +0 today (2 total)`, "the 00:05 UTC alarm posts the day before, once (a second alarm the same day posts nothing)");
}

// A restart of the object (its memory gone): the day's numbers are still there, a new
// day still posts them.
{
  const { object, storage, ns } = counter();
  const env = { STATS: ns, RELEASES: bucket() };
  await check1("/latest.json", { env, ip: "198.51.100.1" });
  await check1("/latest.json", { env, ip: "198.51.100.2" });
  const again = new StatsCounter({ storage }, { STATS_WEBHOOK_URL: HOOK });
  posts = [];
  const real = Date.now;
  Date.now = () => real() + 24 * 3600 * 1000;
  try {
    await again.alarm();
  } finally {
    Date.now = real;
  }
  check(posts.length === 1 && posts[0].content.includes("Users today: 2 (0.5.0: 2)"), "after a restart, the day's kept counts are still posted at midnight");
  void object;
}

// Made-up versions can't make the message endless.
{
  const { object, ns } = counter();
  const env = { STATS: ns, RELEASES: bucket() };
  for (let i = 0; i < 30; i++) await check1("/latest.json", { env, ip: `192.0.2.${i}`, agent: `noobify/9.9.${i}` });
  check(Object.keys(object.t.users).length === 21 && object.t.users.other === 10, "past 20 versions in a day, the rest count as \"other\"");
}

// summary() on its own, and with nobody.
check(summary({ day: "2026-12-01", users: {}, downloadsToday: 0, downloadsTotal: 7 }) === "**Noobify Daily Stats — 2026-12-01**\nUsers today: 0\nDownloads: +0 today (7 total)", "a day with nobody: \"Users today: 0\"");
check(utcDay(Date.UTC(2026, 11, 1, 23, 59, 59)) === "2026-12-01" && new Date(nextLook(Date.UTC(2026, 11, 31, 12))).toISOString() === "2027-01-01T00:05:00.000Z", "UTC days, and the next look at 00:05 UTC (across a year's end)");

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
// the next UTC day.
{
  const { object, ns } = counter();
  const env = { STATS: ns, RELEASES: bucket() };
  check(object.maxSeen === 50000, "at most 50,000 hashes held in a day");
  object.maxSeen = 3;
  for (let i = 1; i <= 5; i++) await check1("/latest.json", { env, ip: `198.51.100.${i}`, agent: i % 2 ? "noobify/0.5.0" : "noobify/0.5.1" });
  await check1("/latest.json", { env, ip: "198.51.100.1", agent: "noobify/0.5.0" });
  const held = [...object.seen.values()].reduce((n, s) => n + s.size, 0);
  const counted = Object.values(object.t.users).reduce((n, c) => n + c, 0);
  check(held === 3 && object.seenCount === 3 && counted === 3, "five addresses with a cap of 3: 3 held and counted, the rest not");
  const real = Date.now;
  Date.now = () => real() + 24 * 3600 * 1000;
  try {
    await check1("/latest.json", { env, ip: "198.51.100.9" });
  } finally {
    Date.now = real;
  }
  check(object.seenCount === 1 && JSON.stringify(object.t.users) === '{"0.5.0":1}', "the next UTC day starts the count over");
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
