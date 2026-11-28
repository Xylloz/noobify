// What noobify.xyz hands to the relay, with no network at all: the site's worker in this
// process, the relay's own handler behind it (its KV store stood in for), the site's
// files answered here as "a file". Checks that every path the relay answers reaches it
// through the site (a shared playlist kept, read, opened as its page and deleted, by
// noobify.xyz's own name: the app asks nowhere else), that the site's own pages don't,
// and that the two lists that decide it say the same: `RELAY_PATHS` (src/index.js) and
// `run_worker_first` (wrangler.toml: a path missing there never reaches the script, and
// Cloudflare answers it with the site's "not found" page):
//   node test-routes.mjs
import { readFileSync } from "node:fs";
import site from "./src/index.js";
import relay from "../relay/src/index.js";

globalThis.fetch = async () => new Response(JSON.stringify({ thumbnail_url: "https://i.scdn.co/image/abc" }), { status: 200 });

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

class Kv {
  kept = new Map();
  async get(k) {
    return this.kept.has(k) ? this.kept.get(k) : null;
  }
  async put(k, v) {
    this.kept.set(k, v);
  }
  async delete(k) {
    this.kept.delete(k);
  }
}

// Which of them a request reached.
let reached = [];
const relayEnv = { PLAYLISTS: new Kv() };
const env = {
  RELAY: {
    fetch: async (request) => {
      reached.push("relay");
      return relay.fetch(request, relayEnv);
    },
  },
  ASSETS: {
    fetch: async () => {
      reached.push("site");
      return new Response("<!doctype html><title>Not found · noobify</title>", { status: 404, headers: { "content-type": "text/html" } });
    },
  },
};
const origin = "https://noobify.xyz";
const ask = async (path, init = {}) => {
  reached = [];
  const answer = await site.fetch(new Request(`${origin}${path}`, init), env);
  return { answer, by: reached.join() };
};

// The two lists, as written.
const here = (name) => new URL(name, import.meta.url);
const listed = (text, opens) => {
  const from = text.indexOf(opens);
  return from < 0 ? [] : [...text.slice(from, text.indexOf("]", from)).matchAll(/"([^"]+)"/g)].map((m) => m[1]);
};
const script = listed(readFileSync(here("./src/index.js"), "utf8"), "const RELAY_PATHS = [");
const first = listed(readFileSync(here("./wrangler.toml"), "utf8"), "run_worker_first = [");
// Whether Cloudflare runs the script for `path` (an exact path, or all under "/x/*").
const runs = (path) => first.some((p) => (p.endsWith("/*") ? path.startsWith(p.slice(0, -1)) : path === p));

// A shared playlist, by noobify.xyz's own name, as the app asks (src/share.rs).
{
  const body = JSON.stringify({ title: "Friday", ttl: 86400, tracks: [{ u: "youtube:dQw4w9WgXcQ", t: "Never Gonna Give You Up", a: "Rick Astley" }] });
  const made = await ask("/api/lists", { method: "POST", body, headers: { "content-type": "application/json" } });
  const said = made.answer.status === 201 ? await made.answer.json() : {};
  check(made.by === "relay" && made.answer.status === 201 && /^[A-Za-z0-9_-]{10}$/.test(said.id || ""), "a playlist shared at noobify.xyz/api/lists is kept by the relay");
  check(said.url === `${origin}/l/${said.id}`, "and its link is noobify.xyz/l/<id>");
  const id = said.id;
  const read = await ask(`/api/lists/${id}`);
  check(read.by === "relay" && read.answer.status === 200 && (await read.answer.json()).title === "Friday", "read back from noobify.xyz/api/lists/<id>");
  const page = await ask(`/l/${id}`);
  check(page.by === "relay" && page.answer.status === 200 && (await page.answer.text()).includes("<h1>Friday</h1>"), "noobify.xyz/l/<id> is its page");
  const slashed = await ask(`/l/${id}/`);
  check(slashed.by === "relay" && slashed.answer.status === 200, "with a slash after it too");
  const gone = await ask(`/api/lists/${id}`, { method: "DELETE", headers: { "X-Noobify-Delete": said.delete_token || "" } });
  check(gone.by === "relay" && gone.answer.status === 204, "and deleted there with its token");
  const after = await ask(`/api/lists/${id}`);
  check(after.by === "relay" && after.answer.status === 404 && (after.answer.headers.get("content-type") || "").includes("application/json"), "a list gone is the relay's own 404, in JSON (not the site's page)");
  const listing = await ask("/api/lists");
  check(listing.by === "relay" && listing.answer.status === 405, "noobify.xyz/api/lists asked for is the relay's 405");
}

// Every path the relay answers (relay/src/index.js) reaches it, by both lists.
for (const path of ["/play", "/p/AbCdEfGh", "/song", "/download", "/get", "/discord/widget", "/room/AbCdEfGh", "/api/lists", "/api/lists/", "/api/lists/AbCdEfGh_-", "/l/AbCdEfGh_-", "/l/AbCdEfGh_-/"]) {
  const { by } = await ask(path);
  check(by === "relay" && runs(path), `${path} goes to the relay`);
}

// The download link, asked for at noobify.xyz: the relay's answer comes back as it is,
// the setup program noobify's downloads name (relay/test-download.mjs has the rest).
{
  const was = globalThis.fetch;
  const base = "https://downloads.noobify.xyz";
  const asked = [];
  let manifest = { version: "0.5.1", url: `${base}/v0.5.1/Noobify-0.5.1-setup.exe`, sha256: "ab".repeat(32) };
  globalThis.fetch = async (url) => {
    asked.push(String(url));
    return String(url) === `${base}/latest.json` ? new Response(JSON.stringify(manifest), { status: 200 }) : new Response("not found", { status: 404 });
  };
  const got = await ask("/download");
  check(got.by === "relay" && got.answer.status === 302 && got.answer.headers.get("location") === manifest.url, "noobify.xyz/download goes to the setup program at noobify's downloads");
  check(asked.length > 0 && asked.every((a) => a.startsWith(`${base}/`)), "asking nobody else for it");
  manifest = { ...manifest, url: "https://evil.example/v0.5.1/Noobify-0.5.1-setup.exe" };
  const off = await ask("/download");
  check(off.by === "relay" && off.answer.status === 502 && !off.answer.headers.get("location"), "a manifest naming another site sends nobody anywhere");
  const page = await ask("/get");
  check(page.by === "relay" && page.answer.status === 302 && page.answer.headers.get("location") === "https://noobify.xyz/", "noobify.xyz/get is the landing page");
  globalThis.fetch = was;
}

// And the site's own don't.
for (const path of ["/", "/privacy.html", "/v/d/", "/api", "/api/other", "/l", "/lists", "/songs", "/playlist"]) {
  const { by } = await ask(path);
  check(by === "site" && !runs(path), `${path} is the site's`);
}

// The two lists say the same.
{
  const asGlob = (p) => (p.endsWith("/") ? `${p}*` : p);
  check(script.length > 0 && first.length === script.length && script.every((p) => first.includes(asGlob(p))), "RELAY_PATHS and run_worker_first name the same paths");
}

console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
