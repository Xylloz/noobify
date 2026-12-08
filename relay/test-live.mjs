// The live stats message (one Discord message, edited in place at most once a minute)
// and the owner's /api/stats and /api/stats/sync. No network: Discord's webhook is
// stood in for, and the clock is ours.
//   node relay/test-live.mjs
import relay, { StatsCounter } from "./src/index.js";
import { LIVE_EDIT_MIN_MS, SUMMARY_MAX_RETRIES, SUMMARY_RETRY_MS, liveSummary, liveUrls, nextLook, summary, bearerIs } from "./src/stats.js";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const HOOK = "https://hooks.example/api/webhooks/1/abc";
const TOKEN = "s3cret-read-token-for-tests";

// The clock: noon EST on a fixed day (2026-12-03), moved by hand.
const realNow = Date.now;
let clock = Date.UTC(2026, 11, 3, 17, 0, 0);
Date.now = () => clock;

// Discord's webhook: every call written down; `answer` says what Discord says.
let calls = [];
let nextId = 200000000000000001n;
const discord = async (method, url) => {
  if (method === "POST" && url.includes("wait=true")) return Response.json({ id: String(nextId++) });
  if (method === "POST") return new Response(null, { status: 204 });
  return Response.json({ id: url.split("/messages/")[1].split("?")[0] });
};
let answer = discord;
globalThis.fetch = async (input, how = {}) => {
  const url = typeof input === "string" ? input : input.url;
  if (!url.startsWith("https://hooks.example/")) throw new Error(`unexpected fetch ${url}`);
  const body = JSON.parse(how.body);
  calls.push({ method: how.method, url, content: body.content, allowed_mentions: body.allowed_mentions });
  return answer(how.method, url);
};
const reset = () => {
  calls = [];
  answer = discord;
  nextId = 200000000000000001n;
};
const creates = () => calls.filter((c) => c.method === "POST" && c.url.includes("wait=true"));
const edits = () => calls.filter((c) => c.method === "PATCH");
const archives = () => calls.filter((c) => c.method === "POST" && !c.url.includes("wait=true"));

function counter(env = { STATS_WEBHOOK_URL: HOOK }) {
  const kept = new Map();
  const alarms = [];
  const storage = {
    kept,
    alarms,
    get: async (k) => structuredClone(kept.get(k)),
    put: async (k, v) => void kept.set(k, structuredClone(v)),
    delete: async (k) => kept.delete(k),
    setAlarm: async (t) => void alarms.push(t),
  };
  const object = new StatsCounter({ storage }, env);
  const ns = { idFromName: (n) => n, get: () => ({ fetch: (url, init) => object.fetch(new Request(url, init)) }) };
  return { object, storage, ns };
}

// URLs for the webhook, with and without a query of its own.
{
  const a = liveUrls(HOOK, "123456789012345678");
  check(a.create === `${HOOK}?wait=true` && a.edit === `${HOOK}/messages/123456789012345678`, "create: ?wait=true; edit: …/messages/<id>");
  const b = liveUrls(`${HOOK}/?thread_id=123`, "123456789012345678");
  check(b.create === `${HOOK}/?thread_id=123&wait=true` && b.edit === `${HOOK}/messages/123456789012345678?thread_id=123`, "a webhook with ?thread_id=123 (and a trailing slash): the thread kept on both");
  check(liveUrls(HOOK, null).edit === undefined, "no id: nothing to edit");
}

// liveSummary's shape.
{
  const t = { day: "2026-12-03", users: { "0.5.1": 2, "0.5.0": 1 }, downloadsToday: 4, downloadsTotal: 40 };
  const now = Date.UTC(2026, 11, 3, 17, 0, 0, 999);
  check(liveSummary(t, now) === `**Noobify Live Stats — 2026-12-03 (since 9 AM ET)**\nUsers today: 3 (0.5.1: 2 · 0.5.0: 1)\nDownloads: +4 today (40 total)\nUpdated <t:${Math.floor(now / 1000)}:R>`, "the live message's text");
  check(summary(t) === "**Noobify Daily Stats — 2026-12-03 (9 AM–9 AM ET)**\nUsers today: 3 (0.5.1: 2 · 0.5.0: 1)\nDownloads: +4 today (40 total)", "the day's message shape");
}

// The first hit posts the live message (?wait=true) and keeps its id; a hit a minute
// later edits it.
{
  reset();
  const { object, storage } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  check(creates().length === 1 && edits().length === 0 && calls.length === 1, "the first hit: one POST ?wait=true, nothing else");
  check(storage.kept.get("liveMessageId") === "200000000000000001" && object.liveMessageId === "200000000000000001", "the new message's id kept in storage");
  check(calls[0].content.startsWith("**Noobify Live Stats — 2026-12-03 (since 9 AM ET)**\nUsers today: 1 (0.5.1: 1)") && JSON.stringify(calls[0].allowed_mentions) === '{"parse":[]}', "it shows the count, and pings no one");
  check(storage.alarms.at(-1) === nextLook(clock), "nothing waiting: the alarm at the next day's look");
  clock += LIVE_EDIT_MIN_MS;
  await object.hit("203.0.113.2", "0.5.1");
  check(creates().length === 1 && edits().length === 1 && edits()[0].url === `${HOOK}/messages/200000000000000001`, "a hit a minute later: a PATCH of …/messages/<id>, no new message");
  check(edits()[0].content.includes("Users today: 2 (0.5.1: 2)"), "the edit shows 2 users");
  // A fresh object over the same storage edits the kept message.
  const again = new StatsCounter({ storage }, { STATS_WEBHOOK_URL: HOOK });
  calls = [];
  clock += LIVE_EDIT_MIN_MS;
  await again.download();
  check(edits().length === 1 && creates().length === 0 && edits()[0].url.endsWith("/messages/200000000000000001"), "after a restart, the kept id is edited (no second message)");
  check(edits()[0].content.includes("Downloads: +1 today (1 total)"), "a download counts as a change");
}

// A webhook into a thread: its ?thread_id is kept on the edit.
{
  reset();
  const hook = `${HOOK}?thread_id=123`;
  const { object } = counter({ STATS_WEBHOOK_URL: hook });
  await object.hit("203.0.113.1", "0.5.1");
  clock += LIVE_EDIT_MIN_MS;
  await object.hit("203.0.113.2", "0.5.1");
  check(creates()[0].url === `${HOOK}?thread_id=123&wait=true`, "into a thread: POST …?thread_id=123&wait=true");
  check(edits().length === 1 && edits()[0].url === `${HOOK}/messages/${object.liveMessageId}?thread_id=123`, "into a thread: PATCH …/messages/<id>?thread_id=123");
}

// A burst: 5 hits in 10 s make one edit at once, and the alarm a minute after it shows
// the rest.
{
  reset();
  const { object, storage } = counter();
  const start = clock;
  for (let i = 0; i < 5; i++) {
    await object.hit(`198.51.100.${i}`, "0.5.1");
    clock += 2000;
  }
  check(calls.length === 1 && creates().length === 1, "5 hits in 10 s: one call to Discord, not 5");
  check(object.dirtyLive === true && object.lastLiveEdit === start, "the other 4 wait (dirty), the last edit at the first hit");
  check(storage.alarms.at(-1) === start + LIVE_EDIT_MIN_MS, "the alarm set for the end of that minute (lastLiveEdit + 60 s)");
  clock = start + LIVE_EDIT_MIN_MS;
  await object.alarm();
  check(calls.length === 2 && edits().length === 1 && edits()[0].content.includes("Users today: 5 (0.5.1: 5)"), "the alarm edits once, with all 5");
  check(object.dirtyLive === false && storage.alarms.at(-1) === nextLook(clock), "then nothing waits: the alarm back at the next day's look");
  await object.alarm();
  check(calls.length === 2, "an alarm with nothing changed calls Discord not at all");

  // The same address and version again: not a change.
  calls = [];
  clock += LIVE_EDIT_MIN_MS * 5;
  await object.hit("198.51.100.0", "0.5.1");
  check(calls.length === 0 && object.dirtyLive === false, "a repeat (same address, same version): no edit, nothing marked");
  // At the cap of hashes: not a change either.
  object.maxSeen = object.seenCount;
  await object.hit("198.51.100.200", "0.5.1");
  check(calls.length === 0 && object.dirtyLive === false, "past the day's cap: no edit, nothing marked");
}

// Concurrent hits on a cold object (no message yet): one POST ?wait=true, not two.
{
  reset();
  let release;
  const gate = new Promise((r) => (release = r));
  answer = async (method, url) => {
    if (method === "POST" && url.includes("wait=true")) await gate;
    return discord(method, url);
  };
  const { object, storage } = counter();
  const hits = [object.hit("192.0.2.1", "0.5.1"), object.hit("192.0.2.2", "0.5.1"), object.hit("192.0.2.3", "0.5.0")];
  // And two forced syncs while the POST is still out (as /api/stats/sync could).
  await new Promise((r) => setTimeout(r, 10));
  const forced = [object.syncLive(clock), object.syncLive(clock)];
  release();
  await Promise.all([...hits, ...forced]);
  check(creates().length === 1, `three hits and two syncs at once on a cold object: ${creates().length} POST ?wait=true (one)`);
  check(edits().length <= 1 && storage.kept.get("liveMessageId") === "200000000000000001", "the queued follow-up is an edit of that one message");
}

// The message deleted in Discord: the PATCH's 404 forgets it, and a new one is posted.
{
  reset();
  const { object, storage } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  const first = object.liveMessageId;
  answer = async (method, url) => (method === "PATCH" ? new Response('{"message":"Unknown Message"}', { status: 404 }) : discord(method, url));
  calls = [];
  clock += LIVE_EDIT_MIN_MS;
  await object.hit("203.0.113.2", "0.5.1");
  check(calls.map((c) => c.method).join() === "PATCH,POST" && calls[1].url === `${HOOK}?wait=true`, "PATCH 404: then a POST ?wait=true");
  check(object.liveMessageId !== first && storage.kept.get("liveMessageId") === object.liveMessageId && /^\d{15,25}$/.test(object.liveMessageId), "the new message's id replaces the old one in storage");
  // Discord busy (429): tried again at the minute's alarm.
  answer = async (method, url) => (method === "PATCH" ? new Response("{}", { status: 429 }) : discord(method, url));
  calls = [];
  clock += LIVE_EDIT_MIN_MS;
  await object.hit("203.0.113.3", "0.5.1");
  check(object.dirtyLive === true && storage.alarms.at(-1) === clock + LIVE_EDIT_MIN_MS && storage.kept.get("liveMessageId") === object.liveMessageId, "a 429: the message kept, and tried again a minute later");
  answer = discord;
  nextId = 200000000000000001n;
  clock += LIVE_EDIT_MIN_MS;
  await object.alarm();
  check(edits().length === 2 && edits()[1].content.includes("Users today: 3") && object.dirtyLive === false, "the alarm's retry goes through");
  // An id that isn't one: not kept.
  answer = async () => Response.json({ id: "../../x" });
  object.liveMessageId = null;
  storage.kept.delete("liveMessageId");
  check((await object.syncLive(clock)) === false && !storage.kept.has("liveMessageId"), "an answer without a real message id: nothing kept");
}

// Midnight: yesterday's day message posted, and the live message reset to today from 0.
{
  reset();
  const { object, storage } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  await object.download();
  const yesterday = object.t.day;
  const id = object.liveMessageId;
  calls = [];
  clock = nextLook(clock);
  await object.alarm();
  check(archives().length === 1 && archives()[0].url === HOOK && archives()[0].content === `**Noobify Daily Stats — ${yesterday} (9 AM–9 AM ET)**\nUsers today: 1 (0.5.1: 1)\nDownloads: +1 today (1 total)`, "the alarm at 9 AM ET posts yesterday's day message (a plain POST)");
  check(edits().length === 1 && edits()[0].url.endsWith(`/messages/${id}`) && edits()[0].content.startsWith(`**Noobify Live Stats — ${object.t.day} (since 9 AM ET)**\nUsers today: 0\nDownloads: +0 today (1 total)`), "and edits the live message to the new day, from 0");
  check(creates().length === 0 && storage.alarms.at(-1) === nextLook(clock), "no second live message; the next alarm the next day");
}

// The object evicted inside the minute: the waiting edit is kept in storage, and the
// alarm that wakes a fresh object over it still makes it.
{
  reset();
  const { object, storage } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  check(!storage.kept.has("liveDirty"), "an edit made at once leaves no liveDirty in storage");
  clock += 5000;
  await object.hit("203.0.113.2", "0.5.1");
  check(storage.kept.get("liveDirty") === true, "a hit within the minute: liveDirty kept in storage");
  const woken = new StatsCounter({ storage }, { STATS_WEBHOOK_URL: HOOK });
  calls = [];
  clock += LIVE_EDIT_MIN_MS;
  await woken.alarm();
  check(edits().length === 1 && edits()[0].content.includes("Users today: 2 (0.5.1: 2)"), "a fresh object's alarm makes the waiting edit, with both users");
  check(!storage.kept.has("liveDirty") && storage.alarms.at(-1) === nextLook(clock), "then liveDirty is gone from storage, the alarm back at the next day's look");
}

// Midnight seen first by /api/stats, with Discord busy: the live edit is tried again in
// a minute, not tomorrow.
{
  reset();
  const { object, storage } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  answer = async (method, url) => (method === "PATCH" ? new Response("{}", { status: 429 }) : discord(method, url));
  clock = nextLook(clock);
  await object.peek();
  check(archives().length === 1 && object.dirtyLive === true, "after midnight, peek posts the day message; the live edit, a 429, waits");
  check(storage.alarms.at(-1) === clock + LIVE_EDIT_MIN_MS && storage.kept.get("liveDirty") === true, "the alarm a minute later (not tomorrow 00:05 UTC)");
  answer = discord;
  calls = [];
  clock += LIVE_EDIT_MIN_MS;
  await object.alarm();
  check(edits().length === 1 && edits()[0].content.includes("Users today: 0") && !storage.kept.has("liveDirty"), "the retry shows the new day from 0");
}

// A failing edit slower than the minute: the retry alarm is still a minute ahead, never
// already past.
{
  reset();
  const { object, storage } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  answer = async (method, url) => {
    if (method !== "PATCH") return discord(method, url);
    clock += 90_000;
    return new Response("{}", { status: 503 });
  };
  clock += LIVE_EDIT_MIN_MS;
  await object.hit("203.0.113.2", "0.5.1");
  const at = storage.alarms.at(-1);
  check(object.dirtyLive === true && at >= clock + LIVE_EDIT_MIN_MS && at > clock, `a 503 after 90 s: the retry alarm ${(at - clock) / 1000} s ahead (>= 60 s), not in the past`);
  object.lastLiveEdit = 0;
  await object.arm(clock);
  check(storage.alarms.at(-1) >= clock + 1000, "any waiting alarm is at least a second ahead");
}

// liveUrls never builds an edit URL from something that isn't a message id.
check(liveUrls(HOOK, "../../x").edit === undefined && liveUrls(HOOK, "123").edit === undefined, "liveUrls: no edit URL for an id that isn't one");

// No webhook: counting as before, nothing sent.
{
  reset();
  const { object } = counter({});
  await object.hit("203.0.113.1", "0.5.1");
  await object.download();
  await object.alarm();
  check(calls.length === 0 && object.t.users["0.5.1"] === 1, "no STATS_WEBHOOK_URL: counted, nothing sent");
}

// The constant-time token check on its own.
check((await bearerIs(`Bearer ${TOKEN}`, TOKEN)) && (await bearerIs(`bearer  ${TOKEN} `, TOKEN)), "Bearer <token>: yes");
check(!(await bearerIs(`Bearer ${TOKEN}x`, TOKEN)) && !(await bearerIs(TOKEN, TOKEN)) && !(await bearerIs("Basic " + TOKEN, TOKEN)) && !(await bearerIs("", TOKEN)) && !(await bearerIs(null, TOKEN)) && !(await bearerIs("Bearer ", "")), "anything else: no");

// /api/stats and /api/stats/sync.
const ask = (path, { method = "GET", headers = {}, env } = {}) => relay.fetch(new Request(`https://relay.example${path}`, { method, headers }), env, { waitUntil() {} });
const auth = { authorization: `Bearer ${TOKEN}` };
{
  reset();
  const { object, storage, ns } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  await object.hit("203.0.113.2", "0.5.0");
  await object.download();
  const env = { STATS: ns, STATS_READ_TOKEN: TOKEN };

  for (const [path, method] of [["/api/stats", "GET"], ["/api/stats/sync", "POST"]]) {
    const off = await ask(path, { method, headers: auth, env: { STATS: ns } });
    const blank = await ask(path, { method, headers: auth, env: { STATS: ns, STATS_READ_TOKEN: "" } });
    const spaces = await ask(path, { method, headers: { authorization: "Bearer  " }, env: { STATS: ns, STATS_READ_TOKEN: "  \t " } });
    check(off.status === 404 && blank.status === 404 && spaces.status === 404 && off.headers.get("cache-control") === "no-store", `${path}: 404 when STATS_READ_TOKEN is unset, empty or only spaces`);
    const wrongMethod = method === "GET" ? "POST" : "GET";
    const offOther = await ask(path, { method: wrongMethod, env: { STATS: ns } });
    check(offOther.status === 404, `${path}: ${wrongMethod} unconfigured is a 404 too (not a 405)`);
    const none = await ask(path, { method, env });
    const wrong = await ask(path, { method, headers: { authorization: "Bearer nope" }, env });
    const query = await ask(`${path}?token=${TOKEN}`, { method, env });
    const cookie = await ask(path, { method, headers: { cookie: `token=${TOKEN}` }, env });
    check([none, wrong, query, cookie].every((r) => r.status === 401 && r.headers.get("cache-control") === "no-store"), `${path}: 401 with no token, a wrong one, ?token= or a cookie`);
    const notAllowed = await ask(path, { method: wrongMethod, headers: auth, env });
    check(notAllowed.status === 405 && notAllowed.headers.get("allow") === method && notAllowed.headers.get("cache-control") === "no-store", `${path}: ${wrongMethod} with the token is a 405, Allow: ${method}`);
    const noAuthWrong = await ask(path, { method: wrongMethod, env });
    check(noAuthWrong.status === 401, `${path}: ${wrongMethod} without the token is a 401 (the method isn't told)`);
  }

  const before = JSON.stringify([...storage.kept.entries()]);
  const seenBefore = object.seenCount;
  calls = [];
  const r = await ask("/api/stats", { headers: auth, env });
  const text = await r.text();
  const got = JSON.parse(text);
  check(r.status === 200 && r.headers.get("cache-control") === "no-store" && r.headers.get("content-type") === "application/json", "GET /api/stats with the token: 200 JSON, no-store");
  check(JSON.stringify(got) === JSON.stringify({ day: object.t.day, users: { "0.5.1": 1, "0.5.0": 1 }, usersTotal: 2, downloadsToday: 1, downloadsTotal: 1, text: summary(object.t), liveMessage: true }), "today's numbers exactly:\n" + text);
  check(JSON.stringify([...storage.kept.entries()]) === before && object.seenCount === seenBefore && calls.length === 0, "looking changes nothing, and calls Discord not at all");
  check(!text.includes(object.salt) && !text.includes(object.liveMessageId) && !/203\.0\.113/.test(text) && ![...object.seen.keys()].some((h) => text.includes(h)) && !/seen|salt/.test(text), "no address, hash, salt or message id in it");

  // /api/stats/sync: within the minute, still edits now.
  calls = [];
  clock += 1000;
  await object.hit("203.0.113.3", "0.5.1");
  check(calls.length === 0 && object.dirtyLive === true, "a hit within the minute waits");
  const s = await ask("/api/stats/sync", { method: "POST", headers: auth, env });
  const synced = await s.json();
  check(s.status === 200 && s.headers.get("cache-control") === "no-store" && synced.ok === true && synced.synced === true && synced.usersTotal === 3 && synced.liveMessage === true && !("text" in synced), "POST /api/stats/sync: {ok, synced: true, …today's numbers}");
  check(edits().length === 1 && edits()[0].content.includes("Users today: 3") && object.dirtyLive === false && storage.alarms.at(-1) === nextLook(clock), "it edits at once, whatever the minute");
  check(!JSON.stringify(synced).includes(object.liveMessageId), "the message id isn't in the answer");

  // On a fresh object with no message yet: sync posts it (to pin).
  reset();
  const fresh = counter();
  const s2 = await ask("/api/stats/sync", { method: "POST", headers: auth, env: { STATS: fresh.ns, STATS_READ_TOKEN: TOKEN } });
  const j2 = await s2.json();
  check(creates().length === 1 && j2.synced === true && j2.liveMessage === true && j2.usersTotal === 0 && fresh.storage.kept.get("liveMessageId") === "200000000000000001", "sync on a fresh object: the live message posted, its id kept");
  const s3 = await ask("/api/stats/sync", { method: "POST", headers: auth, env: { STATS: counter({}).ns, STATS_READ_TOKEN: TOKEN } });
  const j3 = await s3.json();
  check(s3.status === 200 && j3.synced === false && j3.liveMessage === false, "sync with no webhook: synced false");
  const unbound = await ask("/api/stats", { headers: auth, env: { STATS_READ_TOKEN: TOKEN } });
  check(unbound.status === 503 && unbound.headers.get("cache-control") === "no-store", "no counter bound: 503, no-store");
}

// Midnight summary failure (429 / 5xx / network): preserved in storage as pendingSummary,
// retried cleanly across alarms (even after a DO restart), bounded by SUMMARY_MAX_RETRIES,
// and never retried on permanent 4xx.
{
  // 429 on midnight roll: preserved across restart, delivered on retry alarm.
  reset();
  const { object, storage } = counter();
  await object.hit("203.0.113.1", "0.5.1");
  await object.download();
  const yesterday = object.t.day;
  const want = `**Noobify Daily Stats — ${yesterday} (9 AM–9 AM ET)**\nUsers today: 1 (0.5.1: 1)\nDownloads: +1 today (1 total)`;
  answer = async (method, url) => (method === "POST" && !url.includes("wait=true") ? new Response("{}", { status: 429 }) : discord(method, url));
  calls = [];
  clock = nextLook(clock);
  await object.alarm();
  check(archives().length === 1 && storage.kept.get("pendingSummary")?.content === want && storage.kept.get("pendingSummary")?.retries === 0, "midnight 429: daily archive kept in storage as pendingSummary");
  check(storage.alarms.at(-1) === clock + SUMMARY_RETRY_MS, "midnight 429: retry alarm armed a minute later (not tomorrow)");
  // A fresh object after eviction retries once backoff elapses, and clears storage on success.
  const woken = new StatsCounter({ storage }, { STATS_WEBHOOK_URL: HOOK });
  answer = discord;
  calls = [];
  clock += SUMMARY_RETRY_MS / 2;
  await woken.alarm();
  check(archives().length === 0 && storage.kept.has("pendingSummary"), "an early alarm before backoff elapses waits instead of hammering Discord");
  clock += SUMMARY_RETRY_MS / 2;
  await woken.alarm();
  check(archives().length === 1 && archives()[0].content === want && !storage.kept.has("pendingSummary") && woken.pendingSummary === null, "after restart, the retry alarm delivers yesterday's exact summary and clears pendingSummary");
  check(storage.alarms.at(-1) === nextLook(clock), "once delivered, alarm returns to next day's 00:05 UTC");

  // Persistent 503: retries with exponential backoff up to SUMMARY_MAX_RETRIES, then drops cleanly.
  reset();
  const bounded = counter();
  await bounded.object.hit("203.0.113.2", "0.5.1");
  answer = async (method, url) => (method === "POST" && !url.includes("wait=true") ? new Response("{}", { status: 503 }) : discord(method, url));
  calls = [];
  clock = nextLook(clock);
  await bounded.object.alarm();
  check(archives().length === 1 && bounded.storage.kept.has("pendingSummary"), "midnight 503: pendingSummary queued after initial failure");
  let expectedRetries = 0;
  while (bounded.storage.kept.has("pendingSummary") && expectedRetries < SUMMARY_MAX_RETRIES + 3) {
    const nextAt = bounded.storage.alarms.at(-1);
    check(nextAt > clock, `retry ${expectedRetries + 1}: alarm scheduled in the future`);
    clock = nextAt;
    await bounded.object.alarm();
    expectedRetries++;
  }
  check(expectedRetries === SUMMARY_MAX_RETRIES && archives().length === 1 + SUMMARY_MAX_RETRIES && !bounded.storage.kept.has("pendingSummary") && bounded.object.pendingSummary === null, `persistent 503: bounded to ${SUMMARY_MAX_RETRIES} retries (${1 + SUMMARY_MAX_RETRIES} total attempts), then dropped cleanly`);
  check(bounded.storage.alarms.at(-1) === nextLook(clock), "after exhausting retries, alarm returns to next day's 00:05 UTC (no infinite loop)");

  // Permanent 404 (webhook deleted): not queued for infinite retry.
  reset();
  const gone = counter();
  await gone.object.hit("203.0.113.3", "0.5.1");
  answer = async (method, url) => (method === "POST" && !url.includes("wait=true") ? new Response("{}", { status: 404 }) : discord(method, url));
  calls = [];
  clock = nextLook(clock);
  await gone.object.alarm();
  check(archives().length === 1 && !gone.storage.kept.has("pendingSummary") && gone.storage.alarms.at(-1) === nextLook(clock), "midnight 404: permanent webhook failure is not retried");
}

// The webhook's URL never leaks, whatever fails.
{
  reset();
  answer = async () => {
    throw new Error(`fetch failed for ${HOOK}`);
  };
  const { ns } = counter();
  const s = await ask("/api/stats/sync", { method: "POST", headers: auth, env: { STATS: ns, STATS_READ_TOKEN: TOKEN } });
  const text = await s.text();
  check(s.status === 200 && JSON.parse(text).synced === false && !text.includes("hooks.example"), "Discord failing: synced false, and the webhook's URL nowhere in the answer");
}

Date.now = realNow;
console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
