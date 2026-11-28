#!/usr/bin/env node
// Loopback-only HTTP fault-injection proxy for Noobify QA chaos testing.
// Pure Node.js built-ins only; strictly binds 127.0.0.1 and never proxies externally.
import assert from "node:assert/strict";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const PROFILES = ["ok", "rate-limit", "502", "503", "5xx-burst", "captive-portal", "truncated-json", "slow-drip", "random-seeded"];
export const FORBIDDEN_PORTS = new Set([47886]);
const RANDOM_POOL = ["ok", "rate-limit", "502", "503", "captive-portal", "truncated-json", "slow-drip"];
const PNG_1X1 = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
const CAPTIVE_HTML = '<!doctype html><html><head><meta charset="utf-8"><title>Guest Wi-Fi Sign In</title></head><body><h1>Sign in to Guest Wi-Fi</h1><form method="post" action="/portal/login"><input type="hidden" name="accept" value="1"><button type="submit">Continue</button></form></body></html>';
const TRUNCATED_JSON = '{"ok":true,"items":[{"id":"trun';
const IMAGE_HINT_RE = /\.(png|jpe?g|webp|gif)(\?|$)|\/(cover|art|image|thumb|img)(\/|$|\?)/i;

function parseStrictNumber(name, raw, { integer = false, min = 0, max = Infinity } = {}) {
  if (raw === undefined || raw === null || raw === "") throw new Error(`Missing value for ${name}`);
  const n = typeof raw === "number" ? raw : Number(String(raw).trim());
  if (!Number.isFinite(n) || (integer && !Number.isInteger(n)) || n < min || n > max) {
    throw new Error(`Invalid ${name}="${raw}": expected ${integer ? "integer" : "number"} in [${min}, ${max}]`);
  }
  return n;
}

export function mulberry32(seed) {
  let a = (Number(seed) >>> 0) || 1;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export async function createChaosProxy(options = {}) {
  const host = "127.0.0.1";
  const requestedPort = options.port !== undefined ? parseStrictNumber("port", options.port, { integer: true, min: 0, max: 65535 }) : 0;
  if (FORBIDDEN_PORTS.has(requestedPort)) {
    throw new Error(`Refusing to bind port ${requestedPort}: reserved for live Noobify feed`);
  }
  let state = { profile: "ok", seed: 1337, dripMs: 35, dripChunks: 5, retryAfter: 5, rng: mulberry32(1337), burstCount: 0 };
  const requests = [], sockets = new Set(), timers = new Set();

  function setProfile(profile, opts = {}) {
    const p = String(profile);
    if (!PROFILES.includes(p)) throw new Error(`Unknown profile "${p}". Expected: ${PROFILES.join(", ")}`);
    const seed = opts.seed !== undefined ? (parseStrictNumber("seed", opts.seed, { integer: true, min: 0, max: 0xffffffff }) >>> 0) : state.seed;
    const dripMs = opts.dripMs !== undefined ? parseStrictNumber("dripMs", opts.dripMs, { min: 1 }) : state.dripMs;
    const dripChunks = opts.dripChunks !== undefined ? parseStrictNumber("dripChunks", opts.dripChunks, { integer: true, min: 2 }) : state.dripChunks;
    const retryAfter = opts.retryAfter !== undefined ? parseStrictNumber("retryAfter", opts.retryAfter, { integer: true, min: 1 }) : state.retryAfter;
    state = { profile: p, seed, rng: mulberry32(seed), burstCount: 0, dripMs, dripChunks, retryAfter };
  }
  setProfile(options.profile ?? "ok", options);

  const sendJson = (res, status, obj, extra = {}) => {
    const body = JSON.stringify(obj);
    res.writeHead(status, { "Content-Type": "application/json; charset=utf-8", "Content-Length": Buffer.byteLength(body), Connection: "close", ...extra });
    res.end(body);
  };

  const server = http.createServer((req, res) => {
    req.resume();
    const reqPath = req.url || "/", method = req.method || "GET";
    const chosen = state.profile === "random-seeded" ? RANDOM_POOL[Math.floor(state.rng() * RANDOM_POOL.length)] : state.profile;
    const record = (status) => requests.push({ index: requests.length, method, path: reqPath, headers: { ...req.headers }, profileApplied: chosen, status, ts: Date.now() });

    if (chosen === "ok") {
      if (IMAGE_HINT_RE.test(reqPath)) {
        record(200);
        res.writeHead(200, { "Content-Type": "image/png", "Content-Length": PNG_1X1.length, Connection: "close" });
        return res.end(PNG_1X1);
      }
      const isCreate = method === "POST" && reqPath.startsWith("/api/lists");
      const status = isCreate ? 201 : 200;
      record(status);
      return sendJson(res, status, isCreate
        ? { id: "AbCdEfGh_-", url: `http://${host}:${server.address().port}/l/AbCdEfGh_-`, expires_at: Math.floor(Date.now() / 1000) + 86400, delete_token: "AbCdEfGhIjKlMnOpQrStUvWxYz012345" }
        : { ok: true, path: reqPath, items: [{ id: "mock-1", title: "Chaos Stub" }] });
    }
    if (chosen === "rate-limit") {
      record(429);
      return sendJson(res, 429, { error: "rate_limited", retry_after: state.retryAfter }, { "Retry-After": String(state.retryAfter) });
    }
    if (chosen === "502" || chosen === "503" || chosen === "5xx-burst") {
      const status = chosen === "5xx-burst" ? (state.burstCount++ % 2 === 0 ? 502 : 503) : Number(chosen);
      record(status);
      return sendJson(res, status, { error: status === 502 ? "bad_gateway" : "service_unavailable", status });
    }
    if (chosen === "captive-portal") {
      record(200);
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Content-Length": Buffer.byteLength(CAPTIVE_HTML), Connection: "close" });
      return res.end(CAPTIVE_HTML);
    }
    if (chosen === "truncated-json") {
      record(200);
      res.writeHead(200, { "Content-Type": "application/json; charset=utf-8", "Content-Length": 256, Connection: "close" });
      res.flushHeaders();
      return res.write(TRUNCATED_JSON, () => { res.socket?.destroy(); });
    }
    if (chosen === "slow-drip") {
      record(200);
      const full = JSON.stringify({ ok: true, profile: "slow-drip", path: reqPath, items: [{ id: "drip-1" }] });
      const size = Math.max(1, Math.ceil(full.length / state.dripChunks));
      res.writeHead(200, { "Content-Type": "application/json; charset=utf-8", Connection: "close" });
      let offset = 0;
      const step = () => {
        if (res.destroyed || res.writableEnded) return;
        const chunk = full.slice(offset, offset + size);
        offset += size;
        if (chunk) res.write(chunk);
        if (offset >= full.length) return res.end();
        const t = setTimeout(() => { timers.delete(t); step(); }, state.dripMs);
        timers.add(t);
      };
      step();
    }
  });

  server.on("connection", (s) => { sockets.add(s); s.on("close", () => sockets.delete(s)); });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(requestedPort, host, () => { server.off("error", reject); resolve(); });
  });
  const { port } = server.address();
  if (FORBIDDEN_PORTS.has(port)) {
    await new Promise((resolve) => server.close(() => resolve()));
    throw new Error(`OS assigned forbidden port ${port}; refusing to run`);
  }
  return {
    url: `http://${host}:${port}`, port, setProfile,
    getRequests: () => requests.map((r) => ({ ...r, headers: { ...r.headers } })),
    resetRequests: () => { requests.length = 0; },
    close: async () => {
      for (const t of timers) clearTimeout(t);
      timers.clear();
      for (const s of sockets) s.destroy();
      sockets.clear();
      await new Promise((resolve) => server.close(() => resolve()));
    },
  };
}

const rawGet = (url) => new Promise((resolve, reject) => {
  http.get(url, (res) => {
    const bufs = [];
    res.on("data", (c) => bufs.push(c));
    res.on("end", () => resolve({ status: res.statusCode, headers: res.headers, body: Buffer.concat(bufs) }));
    res.on("error", reject);
  }).on("error", reject);
});

async function runSelfTest() {
  let passed = 0, failed = 0;
  const check = async (name, fn) => {
    try { await fn(); passed++; console.log(`PASS  ${name}`); }
    catch (err) { failed++; console.error(`FAIL  ${name}: ${err.message}`); }
  };
  const proxy = await createChaosProxy({ profile: "ok", port: 0, dripMs: 15, dripChunks: 4 });
  try {
    await check("binds strictly to 127.0.0.1 ephemeral port", () => {
      assert.match(proxy.url, /^http:\/\/127\.0\.0\.1:\d+$/);
      assert.ok(proxy.port > 0);
    });
    await check("ok profile returns valid JSON and PNG for cover art", async () => {
      const r1 = await rawGet(`${proxy.url}/api/meta`);
      assert.equal(r1.status, 200);
      assert.equal(JSON.parse(r1.body.toString("utf8")).ok, true);
      const r2 = await rawGet(`${proxy.url}/cover/album.png`);
      assert.equal(r2.headers["content-type"], "image/png");
      assert.deepEqual(r2.body.subarray(0, 8), Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
    });
    await check("rate-limit returns 429 with Retry-After and JSON error", async () => {
      proxy.setProfile("rate-limit", { retryAfter: 7 });
      const r = await rawGet(`${proxy.url}/api/lists`);
      assert.equal(r.status, 429);
      assert.equal(r.headers["retry-after"], "7");
      assert.equal(JSON.parse(r.body.toString("utf8")).error, "rate_limited");
    });
    await check("502, 503, and 5xx-burst profiles emit expected 5xx statuses", async () => {
      proxy.setProfile("502"); assert.equal((await rawGet(`${proxy.url}/a`)).status, 502);
      proxy.setProfile("503"); assert.equal((await rawGet(`${proxy.url}/b`)).status, 503);
      proxy.setProfile("5xx-burst");
      assert.deepEqual([(await rawGet(`${proxy.url}/c1`)).status, (await rawGet(`${proxy.url}/c2`)).status, (await rawGet(`${proxy.url}/c3`)).status], [502, 503, 502]);
    });
    await check("captive-portal returns 200 text/html login page", async () => {
      proxy.setProfile("captive-portal");
      const r = await rawGet(`${proxy.url}/api/lists`);
      assert.equal(r.status, 200);
      assert.match(r.headers["content-type"], /^text\/html/i);
      assert.match(r.body.toString("utf8"), /Guest Wi-Fi/i);
    });
    await check("truncated-json aborts socket mid-body", async () => {
      proxy.setProfile("truncated-json");
      let aborted = false;
      try { JSON.parse((await rawGet(`${proxy.url}/api/lists`)).body.toString("utf8")); } catch { aborted = true; }
      assert.equal(aborted, true);
    });
    await check("slow-drip streams chunked JSON with delay", async () => {
      proxy.setProfile("slow-drip", { dripMs: 20, dripChunks: 4 });
      const t0 = Date.now(), r = await rawGet(`${proxy.url}/api/slow`);
      assert.ok(Date.now() - t0 >= 45 && JSON.parse(r.body.toString("utf8")).profile === "slow-drip");
    });
    await check("random-seeded produces deterministic sequences for identical seeds", async () => {
      const sample = async (seed) => {
        proxy.resetRequests();
        proxy.setProfile("random-seeded", { seed, dripMs: 5, dripChunks: 2 });
        for (let i = 0; i < 12; i++) { try { await rawGet(`${proxy.url}/r/${i}`); } catch {} }
        return proxy.getRequests().map((r) => `${r.profileApplied}:${r.status}`);
      };
      const seqA = await sample(424242), seqB = await sample(424242), seqC = await sample(999999);
      assert.deepEqual(seqA, seqB);
      assert.notDeepEqual(seqA, seqC);
    });
    await check("getRequests() and resetRequests() accurately track request metadata", async () => {
      proxy.resetRequests();
      proxy.setProfile("ok");
      await rawGet(`${proxy.url}/api/check?x=1`);
      const [rec] = proxy.getRequests();
      assert.equal(proxy.getRequests().length, 1);
      assert.equal(rec.index, 0);
      assert.equal(rec.method, "GET");
      assert.equal(rec.path, "/api/check?x=1");
      assert.equal(rec.profileApplied, "ok");
      assert.equal(rec.status, 200);
      assert.equal(typeof rec.ts, "number");
    });
    await check("refuses live Noobify port 47886 and invalid numeric options", async () => {
      await assert.rejects(() => createChaosProxy({ port: 47886 }), /47886/);
      await assert.rejects(() => createChaosProxy({ port: -1 }), /Invalid port/);
      await assert.rejects(() => createChaosProxy({ port: Number.NaN }), /Invalid port/);
      await assert.rejects(() => createChaosProxy({ seed: -5 }), /Invalid seed/);
      await assert.rejects(() => createChaosProxy({ seed: "abc" }), /Invalid seed/);
    });
  } finally {
    await proxy.close();
  }
  console.log(`\nchaos-proxy self-test: ${passed} passed, ${failed} failed`);
  process.exit(failed ? 1 : 0);
}

if (process.argv[1] && path.resolve(fileURLToPath(import.meta.url)) === path.resolve(process.argv[1])) {
  const args = process.argv.slice(2);
  const flag = (k, d) => {
    const i = args.indexOf(k);
    if (i < 0) return d;
    if (i + 1 >= args.length) throw new Error(`Missing value for ${k}`);
    return args[i + 1];
  };
  if (args.includes("--self-test")) await runSelfTest();
  else {
    try {
      const profile = flag("--profile", "ok");
      const seed = parseStrictNumber("--seed", flag("--seed", "1337"), { integer: true, min: 0, max: 0xffffffff });
      const port = parseStrictNumber("--port", flag("--port", "0"), { integer: true, min: 0, max: 65535 });
      const proxy = await createChaosProxy({ profile, seed, port });
      console.log(JSON.stringify({ url: proxy.url, port: proxy.port, profile, seed }));
      const stop = async () => { await proxy.close(); process.exit(0); };
      process.on("SIGINT", stop);
      process.on("SIGTERM", stop);
    } catch (err) {
      console.error(`[chaos-proxy] ERROR: ${err.message}`);
      process.exit(2);
    }
  }
}
