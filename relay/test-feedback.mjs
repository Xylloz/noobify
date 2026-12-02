// POST /api/feedback, with no network at all: Discord's webhook is stood in for here and
// every post to it written down, and the StatsCounter object that keeps the hourly limit
// runs in this process.
//   node relay/test-feedback.mjs
import relay, { StatsCounter } from "./src/index.js";
import { scrub, unfenced, clamp } from "./src/feedback.js";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const HOOK = "https://hooks.example/feedback";
let posts = [];
let hookStatus = 204;
globalThis.fetch = async (url, how = {}) => {
  posts.push({ url: String(url), body: JSON.parse(how.body) });
  return new Response(null, { status: hookStatus });
};

// Durable Objects by name, each a real StatsCounter over storage held here.
function namespace() {
  const objects = new Map();
  return {
    idFromName: (name) => name,
    get: (name) => {
      if (!objects.has(name)) {
        const kept = new Map();
        const storage = { get: async (k) => kept.get(k), put: async (k, v) => void kept.set(k, structuredClone(v)), setAlarm: async () => {} };
        objects.set(name, new StatsCounter({ storage }, {}));
      }
      const o = objects.get(name);
      return { fetch: (url, init) => o.fetch(new Request(url, init)) };
    },
  };
}

let env;
const fresh = () => (env = { FEEDBACK_WEBHOOK_URL: HOOK, STATS: namespace() });
fresh();
const send = async (body, { ip = "203.0.113.7", method = "POST", type = "application/json", raw } = {}) => {
  posts = [];
  const init = { method, headers: { "cf-connecting-ip": ip } };
  if (type) init.headers["content-type"] = type;
  if (method !== "GET" && method !== "HEAD") init.body = raw !== undefined ? raw : JSON.stringify(body);
  const answer = await relay.fetch(new Request("https://noobify.xyz/api/feedback", init), env, { waitUntil() {} });
  let said = null;
  try {
    said = await answer.json();
  } catch {}
  return { status: answer.status, said, answer };
};

// The three kinds, each its own colour, with no one pinged.
for (const [category, title, color, ip] of [
  ["bug", "Bug report", 0xe05252, "198.51.100.1"],
  ["feature", "Feature request", 0xecb870, "198.51.100.2"],
  ["feedback", "Feedback", 0x80a0dc, "198.51.100.3"],
]) {
  const { status, said } = await send({ category, message: `  a ${category} @everyone <@&123>  `, contact: "  me@example.com ", diagnostics: "noobify 0.5.0\nWindows 11" }, { ip });
  const p = posts[0];
  const e = p && p.body.embeds && p.body.embeds[0];
  check(status === 200 && said && said.ok === true, `${category}: 200 { ok: true }`);
  check(posts.length === 1 && p.url === HOOK, `${category}: posted once, to FEEDBACK_WEBHOOK_URL`);
  check(p && JSON.stringify(p.body.allowed_mentions) === JSON.stringify({ parse: [] }), `${category}: allowed_mentions { parse: [] } (no @everyone, @here or role pings)`);
  check(e && e.title === title && e.color === color, `${category}: titled "${title}", colour 0x${color.toString(16)}`);
  check(e && e.description.startsWith(`a ${category} @everyone <@&123>`) && e.description.includes("**Diagnostics**\n```\nnoobify 0.5.0\nWindows 11\n```"), `${category}: message trimmed, diagnostics in a code block`);
  check(e && e.fields && e.fields.length === 1 && e.fields[0].name === "Contact" && e.fields[0].value === "me@example.com", `${category}: contact trimmed, as a field`);
  check(e && !Number.isNaN(Date.parse(e.timestamp)) && e.timestamp.endsWith("Z"), `${category}: a UTC timestamp`);
}

// Only the message is needed.
{
  const { status } = await send({ category: "feedback", message: "hi" }, { ip: "198.51.100.9" });
  const e = posts[0] && posts[0].body.embeds[0];
  check(status === 200 && e && e.description === "hi" && !e.fields, "no contact or diagnostics: the message alone");
}

// Turned away.
{
  check((await send(null, { method: "GET", type: null })).status === 405, "GET: 405");
  check((await send({ category: "bug", message: "x" }, { method: "PUT" })).status === 405, "PUT: 405");
  const big = await send(null, { raw: JSON.stringify({ category: "bug", message: "x".repeat(1900), contact: "", diagnostics: "y".repeat(2300) }) });
  check(big.status === 413 && posts.length === 0, "a body over 4096 bytes: 413, nothing posted");
  const stream = new ReadableStream({ start(c) { c.enqueue(new TextEncoder().encode("{" + " ".repeat(5000) + "}")); c.close(); } });
  const r = await relay.fetch(new Request("https://noobify.xyz/api/feedback", { method: "POST", headers: { "content-type": "application/json" }, body: stream, duplex: "half" }), env, { waitUntil() {} });
  check(r.status === 413, "a body over 4096 bytes with no Content-Length: 413");
  check((await send(null, { raw: "{not json" })).status === 400, "not JSON: 400");
  check((await send(null, { raw: "[1,2]" })).status === 400, "JSON that isn't an object: 400");
  check((await send({ category: "bug", message: "x" }, { type: "text/plain" })).status === 415, "not application/json: 415");
  check((await send({ category: "complaint", message: "x" })).status === 400, "an unknown category: 400");
  check((await send({ message: "x" })).status === 400, "no category: 400");
  check((await send({ category: "bug", message: "   " })).status === 400, "an empty message (after trimming): 400");
  check((await send({ category: "bug" })).status === 400, "no message: 400");
  check((await send({ category: "bug", message: "é".repeat(2001) })).status === 400, "a message over 2000 characters: 400");
  check((await send({ category: "bug", message: "é".repeat(2000) }, { ip: "198.51.100.10" })).status === 200, "a message of exactly 2000 characters (4000 bytes): 200");
  check((await send({ category: "bug", message: "x", contact: "c".repeat(121) })).status === 400, "contact over 120 characters: 400");
  check((await send({ category: "bug", message: "x", diagnostics: "d".repeat(1501) })).status === 400, "diagnostics over 1500 characters: 400");
  check((await send({ category: "bug", message: "x", contact: 5 })).status === 400, "contact that isn't text: 400");
  check(posts.length === 0, "none of those posted");
}

// The trap: answered as sent, and sent nowhere.
{
  const { status, said } = await send({ category: "bug", message: "buy now", website: "http://spam.example" }, { ip: "198.51.100.20" });
  check(status === 200 && said.ok === true && posts.length === 0, "the hidden website field filled in: a silent 200, nothing posted");
  const bad = await send({ category: "nope", website: "x" }, { ip: "198.51.100.20" });
  check(bad.status === 200 && posts.length === 0, "the trap filled in and the rest invalid: still a silent 200");
  const empty = await send({ category: "bug", message: "real", website: "" }, { ip: "198.51.100.21" });
  check(empty.status === 200 && posts.length === 1, "the hidden field left empty: posted");
}

// Three an hour from one address.
{
  fresh();
  const ip = "192.0.2.50";
  const codes = [];
  for (let i = 0; i < 4; i++) codes.push((await send({ category: "feedback", message: `n${i}` }, { ip })).status);
  const fourth = await send({ category: "feedback", message: "n4" }, { ip });
  check(codes.join() === "200,200,200,429", "the 4th from one address in an hour: 429");
  check(fourth.status === 429 && fourth.said.ok === false && typeof fourth.said.error === "string" && Number(fourth.answer.headers.get("retry-after")) > 0, "429 says why, as JSON, with Retry-After");
  check(posts.length === 0, "a 429 posts nothing");
  check((await send({ category: "feedback", message: "other" }, { ip: "192.0.2.51" })).status === 200, "another address is not held back");
  // An hour on, the same address may send again.
  const real = Date.now;
  Date.now = () => real() + 3600 * 1000 + 1000;
  try {
    check((await send({ category: "feedback", message: "later" }, { ip })).status === 200, "an hour later: allowed again");
  } finally {
    Date.now = real;
  }
}

// The limiter holds no address: only salted hashes, in memory.
{
  const o = new StatsCounter({ storage: { get: async () => undefined, put: async () => {}, setAlarm: async () => {} } }, {});
  await o.allowFeedback("192.0.2.77");
  const inside = JSON.stringify([...o.sent.keys()]) + JSON.stringify(o.t);
  check(!inside.includes("192.0.2.77") && [...o.sent.keys()].every((k) => /^[0-9a-f]{16}$/.test(k)), "the limit is kept by a 16-hex-char salted hash, never the address");
}

// Backticks and secrets.
{
  fresh();
  const diagnostics = "log ``` end\nAuthorization: Bearer abc.def-ghi\nhook https://discord.com/api/webhooks/123/XYZtoken\nkey " + "A".repeat(40) + "\npath C:/Users/someone/AppData/Roaming/noobify/noobify.log";
  const { status } = await send({ category: "bug", message: "msg with ``` fence and https://discordapp.com/api/v10/webhooks/9/abc", diagnostics }, { ip: "192.0.2.90" });
  const d = posts[0] && posts[0].body.embeds[0].description;
  const inBlock = d ? d.slice(d.indexOf("```\n") + 4, d.lastIndexOf("\n```")) : "";
  check(status === 200 && d && !inBlock.includes("```") && inBlock.includes("`\u200b`\u200b`"), "triple backticks in diagnostics can't close its code block");
  check(d && (d.match(/```/g) || []).length === 2, "the description has exactly the one code block's two fences");
  check(d && !d.includes("abc.def-ghi") && d.includes("Bearer [removed]"), "a Bearer token is removed");
  check(d && !/discord(app)?\.com\/api/.test(d) && d.includes("[removed webhook]"), "Discord webhook addresses are removed (diagnostics and message)");
  check(d && !d.includes("A".repeat(32)) && d.includes("key [removed]"), "a 32+ character secret-looking run is removed");
  check(d && d.includes("C:/Users/[user]/AppData/Roaming/noobify/noobify.log") && !d.includes("someone"), "a path keeps its shape, its user name removed");
  check(unfenced("````") === "`\u200b`\u200b`\u200b`" && scrub("Bearer x") === "Bearer [removed]", "unfenced and scrub on their own");
}

// Home folders: the user name taken out, on Windows, macOS and Linux.
const raw = String.raw;
check(scrub(raw`C:\Users\Alice\AppData\Roaming\noobify\noobify.log`) === raw`C:\Users\[user]\AppData\Roaming\noobify\noobify.log`, raw`Windows: C:\Users\<name>\ -> C:\Users\[user]\ `);
check(scrub("D:/users/bob/Music") === "D:/users/[user]/Music" && scrub(raw`c:\\Users\\carol\\x`) === raw`c:\\Users\\[user]\\x`, "any drive, either slash (doubled too, as in JSON), any case");
check(scrub("/Users/dana/Library/Logs/noobify.log") === "/Users/[user]/Library/Logs/noobify.log", "macOS: /Users/<name>/ -> /Users/[user]/");
check(scrub("/home/erin/.config/noobify and /home/frank/x") === "/home/[user]/.config/noobify and /home/[user]/x", "Linux: /home/<name>/ -> /home/[user]/, every one");
check(scrub(raw`C:\Program Files\noobify\noobify.exe`) === raw`C:\Program Files\noobify\noobify.exe`, "a path outside home folders is left as it is");

// Whatever scrubbing and unfencing make of a valid ask, Discord's limits hold.
{
  const fences = (d) => (d.match(/```/g) || []).length;
  const largest = async (body, ip, what) => {
    fresh();
    const bytes = new TextEncoder().encode(JSON.stringify(body)).length;
    const { status } = await send(body, { ip });
    const e = posts[0] && posts[0].body.embeds[0];
    check(bytes <= 4096 && status === 200 && e, `${what}: a valid ask (${bytes} bytes) is posted`);
    if (!e) return;
    check(e.description.length <= 4096, `${what}: description ${e.description.length} <= 4096`);
    check(fences(e.description) === (body.diagnostics ? 2 : 0) && (!body.diagnostics || e.description.endsWith("\n```")), `${what}: the code block opens and closes, once`);
    check(!e.fields || e.fields.every((f) => f.value.length <= 1024), `${what}: every field <= 1024`);
  };
  await largest({ category: "bug", message: "`".repeat(2000), contact: "`".repeat(120), diagnostics: "`".repeat(1500) }, "192.0.2.110", "backticks at every limit");
  await largest({ category: "bug", message: "Bearer x ".repeat(222), contact: "Bearer x ".repeat(13), diagnostics: "Bearer x\n".repeat(166) }, "192.0.2.111", "Bearer bursts");
  await largest({ category: "bug", message: "`Bearer x ".repeat(200), diagnostics: "``Bearer y`".repeat(136) }, "192.0.2.112", "both at once");
  check(clamp("ab😀cd", 4) === "ab…" && clamp("abc", 3) === "abc" && clamp("abcd", 3) === "ab…", "clamp cuts with an ellipsis, never inside a surrogate pair");
}

// The limit's memory is bounded: a flood of new addresses is turned away, not kept.
{
  const o = new StatsCounter({ storage: { get: async () => undefined, put: async () => {}, setAlarm: async () => {} } }, {});
  check(o.maxSent === 10000, "at most 10,000 addresses held");
  o.maxSent = 2;
  const t0 = 1_000_000_000_000;
  const okA = await o.allowFeedback("10.0.0.1", t0);
  const okB = await o.allowFeedback("10.0.0.2", t0);
  const full = await o.allowFeedback("10.0.0.3", t0 + 1000);
  check(okA.ok && okB.ok && full.ok === false && full.retryAfter === 60 && o.sent.size === 2, "full: a new address is turned away (retry in 60 s), none evicted");
  check((await o.allowFeedback("10.0.0.1", t0 + 2000)).ok === true, "an address already held is still judged by its own limit");
  // Expired, but swept less than a minute ago: no sweep yet.
  const t1 = t0 + 3600 * 1000 + 5000;
  o.swept = t1 - 1000;
  check((await o.allowFeedback("10.0.0.4", t1)).ok === false && o.sent.size === 2, "expired entries aren't swept again within a minute of the last sweep");
  check((await o.allowFeedback("10.0.0.4", t1 + 60_000)).ok === true && o.sent.size === 1, "a minute later the sweep clears them and the new address is let in");
}

// Without the webhook (dev, tests), or the limiter: 503, nothing thrown.
{
  const saved = env;
  env = { STATS: namespace() };
  const a = await send({ category: "bug", message: "x" });
  check(a.status === 503 && a.said.ok === false && posts.length === 0, "no FEEDBACK_WEBHOOK_URL: 503");
  env = { FEEDBACK_WEBHOOK_URL: HOOK };
  const b = await send({ category: "bug", message: "x" });
  check(b.status === 503 && posts.length === 0, "no limiter bound: 503, nothing posted");
  env = { FEEDBACK_WEBHOOK_URL: HOOK, STATS: { idFromName: () => "x", get: () => ({ fetch: async () => { throw new Error("down"); } }) } };
  const c = await send({ category: "bug", message: "x" });
  check(c.status === 503 && posts.length === 0, "the limiter failing: 503, nothing posted");
  env = saved;
}

// Discord refusing: 502, said as JSON.
{
  fresh();
  hookStatus = 500;
  const r = await send({ category: "bug", message: "x" }, { ip: "192.0.2.99" });
  hookStatus = 204;
  check(r.status === 502 && r.said.ok === false, "Discord refusing the post: 502");
}

console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
