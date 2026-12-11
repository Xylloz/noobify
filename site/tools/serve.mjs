// noobify.xyz on this computer, with no network: the site's files as Cloudflare serves
// them (public/, its _headers, the 404 page) and the relay's paths through
// site/src/index.js to the relay itself, its downloads and stores stood in for.
//   node site/tools/serve.mjs [port]        (then open http://localhost:8790)
// site/tools/shots.mjs starts one of its own.
import http from "node:http";
import { readFileSync, existsSync, statSync } from "node:fs";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";

const pub = fileURLToPath(new URL("../public/", import.meta.url));
const TYPES = { ".html": "text/html; charset=utf-8", ".css": "text/css; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".mjs": "text/javascript", ".svg": "image/svg+xml", ".png": "image/png", ".webp": "image/webp", ".avif": "image/avif", ".jpg": "image/jpeg", ".woff2": "font/woff2", ".txt": "text/plain; charset=utf-8", ".xml": "application/xml; charset=utf-8", ".webmanifest": "application/manifest+json", ".mp4": "video/mp4", ".webm": "video/webm", ".ico": "image/x-icon", ".json": "application/json" };

// _headers, as Cloudflare reads it: a path (or a prefix ending in *), its lines under it.
function headersFor(path) {
  const blocks = [];
  let at = null;
  for (const line of readFileSync(join(pub, "_headers"), "utf8").split(/\r?\n/)) {
    if (!line.trim() || line.trim().startsWith("#")) continue;
    if (!/^\s/.test(line)) blocks.push((at = { path: line.trim(), lines: [] }));
    else at.lines.push(line.trim());
  }
  const h = new Headers();
  for (const b of blocks) {
    const hit = b.path === path || (b.path.endsWith("*") && path.startsWith(b.path.slice(0, -1)));
    if (!hit) continue;
    for (const l of b.lines) {
      if (l.startsWith("!")) h.delete(l.slice(1).trim());
      else h.set(l.slice(0, l.indexOf(":")), l.slice(l.indexOf(":") + 1).trim());
    }
  }
  // (Plain http here: nothing to upgrade, no HSTS.)
  h.delete("Strict-Transport-Security");
  if (h.has("Content-Security-Policy")) h.set("Content-Security-Policy", h.get("Content-Security-Policy").replace(/;\s*upgrade-insecure-requests/, ""));
  return h;
}

function file(path) {
  let f = join(pub, decodeURIComponent(path));
  if (!f.startsWith(pub.slice(0, -1))) return null;
  if (existsSync(f) && statSync(f).isDirectory()) f = join(f, "index.html");
  if (!existsSync(f) && existsSync(`${f}.html`)) f += ".html";
  return existsSync(f) && statSync(f).isFile() ? f : null;
}

export async function serve(port = 8790) {
  const site = (await import("../src/index.js")).default;
  const relay = (await import("../../relay/src/index.js")).default;
  // The relay's outside world: noobify's downloads list, and nothing else.
  const base = "https://downloads.noobify.xyz";
  const release = (version, more = {}) => ({ version, url: `${base}/v${version}/Noobify-${version}-setup.exe`, sha256: "3899d6a6906eb37793cacd38dc727917a73d5125c46c0591aa1331b3f4da66bc", prerelease: false, published_at: "2026-12-10T20:43:52Z", notes: "Crates with real covers, Auto (DJ) and Playlist Mix, 11 themes, native macOS and Linux builds.", changes: [{ group: "New", items: [{ name: "Crates", about: "real covers, compact filters" }, { name: "Playlist Mix", about: "custom DJ transitions" }] }, { group: "Fixed", items: [{ name: "Listening party sync", about: "host handover" }] }], ...more });
  const real = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    url = String(url instanceof Request ? url.url : url);
    // (This computer's own: as it is, for a test asking the site itself.)
    if (url.startsWith("http://localhost:") || url.startsWith("http://127.0.0.1:")) return real(url, init);
    if (url === `${base}/releases.json`) return new Response(JSON.stringify({ releases: [release("0.5.5"), release("0.5.4-beta.5", { prerelease: true, notes: "Experimental." }), release("0.5.4", { notes: "Steadier parties." }), release("0.5.3", { sha256: undefined, notes: "Listed with no checksum, as some older versions are." })] }));
    if (url === `${base}/latest.json`) return new Response(JSON.stringify(release("0.5.5")));
    return new Response("not here", { status: 404 });
  };
  class Kv {
    kept = new Map();
    async get(k) { return this.kept.get(k) ?? null; }
    async put(k, v) { this.kept.set(k, v); }
    async delete(k) { this.kept.delete(k); }
  }
  // Three listening parties' rooms, for /p/<door>: one playing, one between songs, and
  // one whose room doesn't answer (the page then knows nothing of it, and says nothing).
  const PARTIES = {
    LiveParty0123456789ab: { party: true, here: true, size: 4, host: "Kay", title: "Friday night", playing: true, song: { uri: "youtube:dQw4w9WgXcQ", name: "Never Gonna Give You Up", artists: "Rick Astley", art: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg" } },
    IdleParty0123456789ab: { party: true, here: true, size: 2, host: "Kay", playing: false },
  };
  const ROOMS = {
    idFromName: (n) => n,
    get: (id) => ({ fetch: async () => (PARTIES[id] ? Response.json(PARTIES[id]) : Promise.reject(new Error("no room here"))) }),
  };
  const relayEnv = { PLAYLISTS: new Kv(), DOWNLOAD: "stable", ROOMS };
  const env = {
    RELAY: { fetch: (r) => relay.fetch(r, relayEnv, { waitUntil() {}, passThroughOnException() {} }) },
    ASSETS: {
      fetch: async (r) => {
        const { pathname } = new URL(r.url);
        const f = file(pathname);
        const h = headersFor(pathname);
        if (!f) {
          h.set("content-type", "text/html; charset=utf-8");
          return new Response(readFileSync(join(pub, "404.html")), { status: 404, headers: h });
        }
        if (!h.has("content-type")) h.set("content-type", TYPES[extname(f)] || "application/octet-stream");
        return new Response(readFileSync(f), { headers: h });
      },
    },
  };
  const server = http.createServer(async (req, res) => {
    const chunks = [];
    for await (const c of req) chunks.push(c);
    const body = chunks.length ? Buffer.concat(chunks) : undefined;
    const answer = await site.fetch(new Request(`http://localhost:${server.address().port}${req.url}`, { method: req.method, headers: req.headers, body: req.method === "GET" || req.method === "HEAD" ? undefined : body }), env);
    const h = {};
    answer.headers.forEach((v, k) => (h[k] = v));
    res.writeHead(answer.status, h);
    res.end(Buffer.from(await answer.arrayBuffer()));
  });
  await new Promise((ok) => server.listen(port, "127.0.0.1", ok));
  return server;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const port = +process.argv[2] || 8790;
  await serve(port);
  console.log(`http://localhost:${port}`);
}
