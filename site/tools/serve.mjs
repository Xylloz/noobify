// noobify.xyz on this computer, with no network: the site's files as Cloudflare serves
// them (public/, its _headers, the 404 page) and the relay's paths through
// site/src/index.js to the relay itself, its downloads and stores stood in for.
//   node site/tools/serve.mjs [port] [--staging-relay http://127.0.0.1:8787]
// site/tools/shots.mjs starts one of its own.
import http from "node:http";
import { readFileSync, existsSync, statSync } from "node:fs";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { AsyncLocalStorage } from "node:async_hooks";

// Set while this server answers a request: only then does its fetch stub speak.
const serving = new AsyncLocalStorage();

const pub = fileURLToPath(new URL("../public/", import.meta.url));
const TYPES = { ".html": "text/html; charset=utf-8", ".css": "text/css; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".mjs": "text/javascript", ".svg": "image/svg+xml", ".png": "image/png", ".webp": "image/webp", ".avif": "image/avif", ".jpg": "image/jpeg", ".woff2": "font/woff2", ".txt": "text/plain; charset=utf-8", ".xml": "application/xml; charset=utf-8", ".webmanifest": "application/manifest+json", ".mp4": "video/mp4", ".webm": "video/webm", ".ico": "image/x-icon", ".json": "application/json" };

// Strict loopback-only relay address: http://127.0.0.<1-254>:<1-65535>, no credentials,
// no percent-encoding, no path, query, or fragment.
const LOOPBACK_RELAY_RE = /^http:\/\/(127\.0\.0\.(?:[1-9]|[1-9]\d|1\d\d|2[0-4]\d|25[0-4])):(\d{1,5})$/;

export function parseLoopbackRelayUrl(raw) {
  if (typeof raw !== "string") return null;
  const s = raw.trim();
  if (!s || s.length > 64 || /[%@\s\\?#]/.test(s)) return null;
  const m = LOOPBACK_RELAY_RE.exec(s);
  if (!m) return null;
  const port = Number(m[2]);
  if (!Number.isInteger(port) || port < 1 || port > 65535 || String(port) !== m[2]) return null;
  try {
    const u = new URL(s);
    if (u.protocol !== "http:" || u.origin !== s || u.hostname !== m[1] || u.port !== m[2]) return null;
    if (u.username || u.password || u.pathname !== "/" || u.search || u.hash) return null;
    return u.origin;
  } catch {
    return null;
  }
}

// Strict anchored loopback check for internal serve.mjs fetch pass-through:
// allows http://localhost:<1-65535>/... or http://127.0.0.<1-254>:<1-65535>/... only.
export function isLocalLoopbackFetchUrl(raw) {
  if (typeof raw !== "string") return false;
  try {
    const u = new URL(raw);
    if (u.protocol !== "http:" || u.username || u.password) return false;
    if (u.hostname === "localhost") {
      const p = Number(u.port);
      return Boolean(u.port && /^\d{1,5}$/.test(u.port) && String(p) === u.port && p >= 1 && p <= 65535);
    }
    return parseLoopbackRelayUrl(u.origin) !== null;
  } catch {
    return false;
  }
}

export function parseServeArgs(argv) {
  let port = 8790;
  let stagingRelay = null;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--staging-relay") {
      const val = argv[++i];
      const ok = parseLoopbackRelayUrl(val);
      if (!ok) throw new Error(`--staging-relay accepts http://127.0.0.x:<port> only, not ${JSON.stringify(val)}`);
      stagingRelay = ok;
    } else if (arg.startsWith("--staging-relay=")) {
      const val = arg.slice("--staging-relay=".length);
      const ok = parseLoopbackRelayUrl(val);
      if (!ok) throw new Error(`--staging-relay accepts http://127.0.0.x:<port> only, not ${JSON.stringify(val)}`);
      stagingRelay = ok;
    } else if (/^\d+$/.test(arg)) {
      const p = Number(arg);
      if (!Number.isInteger(p) || p < 0 || p > 65535) throw new Error(`invalid port: ${arg}`);
      port = p;
    } else {
      throw new Error(`unknown argument: ${arg}`);
    }
  }
  return { port, stagingRelay };
}

function isLivePath(pathname) {
  return pathname === "/live" || pathname === "/live/" || pathname.startsWith("/live/");
}

function applyStagingCsp(csp, stagingRelay) {
  const u = new URL(stagingRelay);
  const wsRelay = `ws://${u.host}`;
  const loopbackConnect = [
    stagingRelay,
    wsRelay,
    `http://127.0.0.1:${u.port}`,
    `ws://127.0.0.1:${u.port}`,
    `http://127.0.0.2:${u.port}`,
    `ws://127.0.0.2:${u.port}`,
    "http://127.0.0.1:*",
    "ws://127.0.0.1:*",
    "http://127.0.0.2:*",
    "ws://127.0.0.2:*",
  ];
  const connectExtra = [...new Set(loopbackConnect)].join(" ");
  const artHosts = "https://i.ytimg.com https://img.youtube.com https://i.scdn.co https://i1.sndcdn.com https://i2.sndcdn.com https://i3.sndcdn.com https://i4.sndcdn.com https://is1-ssl.mzstatic.com https://is2-ssl.mzstatic.com https://is3-ssl.mzstatic.com https://is4-ssl.mzstatic.com https://is5-ssl.mzstatic.com https://e-cdns-images.dzcdn.net https://e-cdn-images.dzcdn.net https://cdn-images.dzcdn.net";
  let out = csp
    .replace(/script-src 'self'/, "script-src 'self' https://www.youtube.com https://s.ytimg.com")
    .replace(/img-src 'self'/, `img-src 'self' ${artHosts}`)
    .replace(/media-src 'self'/, "media-src 'self' blob:")
    .replace(/connect-src ([^;]+)/, (_, cur) => `connect-src ${cur} ${connectExtra}`);
  if (!/frame-src\b/.test(out)) {
    out += "; frame-src https://www.youtube.com https://www.youtube-nocookie.com";
  }
  return out;
}

// _headers, as Cloudflare reads it: a path (or a prefix ending in *), its lines under it.
function headersFor(path, stagingRelay = null) {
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
  if (h.has("Content-Security-Policy")) {
    let csp = h.get("Content-Security-Policy").replace(/;\s*upgrade-insecure-requests/, "");
    if (stagingRelay && isLivePath(path)) {
      csp = applyStagingCsp(csp, stagingRelay);
    }
    h.set("Content-Security-Policy", csp);
  }
  return h;
}

function file(path) {
  let f = join(pub, decodeURIComponent(path));
  if (!f.startsWith(pub.slice(0, -1))) return null;
  if (existsSync(f) && statSync(f).isDirectory()) f = join(f, "index.html");
  if (!existsSync(f) && existsSync(`${f}.html`)) f += ".html";
  return existsSync(f) && statSync(f).isFile() ? f : null;
}

export async function serve(port = 8790, options = {}) {
  let stagingRelay = null;
  if (options && options.stagingRelay !== undefined && options.stagingRelay !== null && options.stagingRelay !== "") {
    stagingRelay = parseLoopbackRelayUrl(options.stagingRelay);
    if (!stagingRelay) {
      throw new Error(`stagingRelay accepts http://127.0.0.x:<port> only, not ${JSON.stringify(options.stagingRelay)}`);
    }
  }
  const site = (await import("../src/index.js")).default;
  const relay = (await import("../../relay/src/index.js")).default;
  // The relay's outside world: noobify's downloads list, and nothing else.
  const base = "https://downloads.noobify.xyz";
  const release = (version, more = {}) => ({ version, url: `${base}/v${version}/Noobify-${version}-setup.exe`, sha256: "3899d6a6906eb37793cacd38dc727917a73d5125c46c0591aa1331b3f4da66bc", prerelease: false, published_at: "2026-12-10T20:43:52Z", notes: "Crates with real covers, Auto (DJ) and Playlist Mix, 11 themes, native macOS and Linux builds.", changes: [{ group: "New", items: [{ name: "Crates", about: "real covers, compact filters" }, { name: "Playlist Mix", about: "custom DJ transitions" }] }, { group: "Fixed", items: [{ name: "Listening party sync", about: "host handover" }] }], ...more });
  // The relay code reads the global fetch, so the stub has to sit there; but it answers only for
  // what this server itself is serving (its requests run inside `serving`). Anything else in the
  // same process, such as a staging relay started beside it, gets the real fetch.
  const real = globalThis.fetch;
  const stub = async (url, init) => {
    if (!serving.getStore()) return real(url, init);
    url = String(url instanceof Request ? url.url : url);
    // (This computer's own: as it is, for a test asking the site itself.)
    if (isLocalLoopbackFetchUrl(url)) return real(url, init);
    if (url === `${base}/releases.json`) return new Response(JSON.stringify({ releases: [release("0.5.5"), release("0.5.4-beta.5", { prerelease: true, notes: "Experimental." }), release("0.5.4", { notes: "Steadier parties." }), release("0.5.3", { sha256: undefined, notes: "Listed with no checksum, as some older versions are." })] }));
    if (url === `${base}/latest.json`) return new Response(JSON.stringify(release("0.5.5")));
    return new Response("not here", { status: 404 });
  };
  globalThis.fetch = stub;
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
        const h = headersFor(pathname, stagingRelay);
        if (!f) {
          h.set("content-type", "text/html; charset=utf-8");
          return new Response(readFileSync(join(pub, "404.html")), { status: 404, headers: h });
        }
        const ext = extname(f);
        if (!h.has("content-type")) h.set("content-type", TYPES[ext] || "application/octet-stream");
        if (stagingRelay && ext === ".html" && (isLivePath(pathname) || pathname === "/" || pathname === "/index.html")) {
          h.set("cache-control", "no-store");
          const html = readFileSync(f, "utf8").replace("</head>", `<meta name="noobify-staging-relay" content="${stagingRelay}">\n</head>`);
          return new Response(html, { headers: h });
        }
        return new Response(readFileSync(f), { headers: h });
      },
    },
  };
  const server = http.createServer(async (req, res) => {
    const chunks = [];
    for await (const c of req) chunks.push(c);
    const body = chunks.length ? Buffer.concat(chunks) : undefined;
    const answer = await serving.run(true, () => site.fetch(new Request(`http://localhost:${server.address().port}${req.url}`, { method: req.method, headers: req.headers, body: req.method === "GET" || req.method === "HEAD" ? undefined : body }), env));
    const h = {};
    answer.headers.forEach((v, k) => (h[k] = v));
    res.writeHead(answer.status, h);
    res.end(Buffer.from(await answer.arrayBuffer()));
  });
  await new Promise((ok) => server.listen(port, "127.0.0.1", ok));
  // Closing the server gives the process its fetch back (when nothing has wrapped it since).
  server.on("close", () => {
    if (globalThis.fetch === stub) globalThis.fetch = real;
  });
  return server;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  let opts;
  try {
    opts = parseServeArgs(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`${err?.message || err}\n`);
    process.exit(2);
  }
  await serve(opts.port, { stagingRelay: opts.stagingRelay });
  console.log(`http://localhost:${opts.port}${opts.stagingRelay ? ` (staging relay: ${opts.stagingRelay})` : ""}`);
}
