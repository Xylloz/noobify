// What noobify.xyz hands to the relay, with no network at all: the site's worker in this
// process, the relay's own handler behind it (its KV store stood in for), the site's
// files answered here as "a file". Checks that every path the relay answers reaches it
// through the site (a shared playlist kept, read, opened as its page and deleted, by
// noobify.xyz's own name: the app asks nowhere else), that the site's own pages don't,
// and that the two lists that decide it say the same: `RELAY_PATHS` (src/index.js) and
// `run_worker_first` (wrangler.toml: a path missing there never reaches the script, and
// Cloudflare answers it with the site's "not found" page):
//   node test-routes.mjs
import { readFileSync, readdirSync } from "node:fs";
import site from "./src/index.js";
import relay from "../relay/src/index.js";
import { openLimits, openBudget } from "../relay/fake-limits.mjs";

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
const relayEnv = { ...openLimits(), STATS: openBudget, PLAYLISTS: new Kv() };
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
for (const path of ["/play", "/p/AbCdEfGh", "/song", "/download", "/get", "/releases", "/releases/", "/discord/widget", "/room/AbCdEfGh", "/api/lists", "/api/lists/", "/api/lists/AbCdEfGh_-", "/api/feedback", "/l/AbCdEfGh_-", "/l/AbCdEfGh_-/"]) {
  const { by } = await ask(path);
  check(by === "relay" && runs(path), `${path} goes to the relay`);
}

// The feedback form, posted to noobify.xyz/api/feedback as the app will: the relay's
// answer comes back as it is (here with no webhook set: a 503 that says so, as JSON).
{
  const sent = await ask("/api/feedback", { method: "POST", body: JSON.stringify({ category: "bug", message: "it broke" }), headers: { "content-type": "application/json" } });
  check(sent.by === "relay" && runs("/api/feedback") && sent.answer.status === 503 && (await sent.answer.json()).ok === false, "noobify.xyz/api/feedback goes to the relay's feedback form");
  const got = await ask("/api/feedback");
  check(got.by === "relay" && got.answer.status === 405, "a GET of it is the relay's 405, not the site's 404 page");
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

// The page of every version, asked for at noobify.xyz: the relay's, made from the list
// at noobify's downloads (relay/test-releases.mjs has the rest); and the site's own
// links to what's new lead there, not to GitHub.
{
  const was = globalThis.fetch;
  const base = "https://downloads.noobify.xyz";
  const asked = [];
  const release = (version, more = {}) => ({ version, url: `${base}/v${version}/Noobify-${version}-setup.exe`, sha256: "ab".repeat(32), prerelease: false, published_at: "2026-11-28T12:00:00Z", notes: "Faster starts.", ...more });
  let there = () => new Response(JSON.stringify({ releases: [release("0.5.1", { notes: "<script>alert(1)</script>" }), release("0.5.0", { url: "https://evil.example/v0.5.0/Noobify-0.5.0-setup.exe" })] }), { status: 200 });
  globalThis.fetch = async (url) => {
    asked.push(String(url));
    return String(url) === `${base}/releases.json` ? there() : new Response("not found", { status: 404 });
  };
  const got = await ask("/releases");
  const html = await got.answer.text();
  check(got.by === "relay" && got.answer.status === 200 && (got.answer.headers.get("content-type") || "").startsWith("text/html") && html.includes("<h2>0.5.1</h2>") && html.includes(`href="${base}/v0.5.1/Noobify-0.5.1-setup.exe"`), "noobify.xyz/releases is the page of every version, each with its setup program at noobify's downloads");
  check(asked.length === 1 && asked[0] === `${base}/releases.json`, "asking nobody else for the list");
  check(got.answer.headers.get("cache-control") === "public, max-age=60, s-maxage=3600" && (got.answer.headers.get("content-security-policy") || "").startsWith("default-src 'none'"), "kept a minute, with nothing on it allowed that it wasn't given");
  check(!html.includes("<script>alert(1)") && html.includes("&#60;script&#62;alert(1)") && html.includes("<h2>0.5.0</h2>") && !html.includes("evil.example"), "what the list says is shown as text, and a setup program named elsewhere gets no link");
  const slash = await ask("/releases/");
  check(slash.by === "relay" && runs("/releases/") && slash.answer.status === 200 && (await slash.answer.text()).includes("<h2>0.5.1</h2>"), "noobify.xyz/releases/ (a slash after it) is the same page, not the site's \"not found\"");
  there = () => new Response("down", { status: 500 });
  const off = await ask("/releases");
  check(off.by === "relay" && off.answer.status === 503 && off.answer.headers.get("cache-control") === "no-store" && (await off.answer.text()).includes("Try again in a minute."), "the list out of reach: a page that says so, kept by nobody");
  there = () => new Response("{", { status: 200 });
  const odd = await ask("/releases");
  check(odd.by === "relay" && odd.answer.status === 502 && odd.answer.headers.get("cache-control") === "no-store", "a list that doesn't read: the same, a 502");
  globalThis.fetch = was;
  // The site's pages, as written: "What's new" (beside the download) and both footers'
  // "Releases". GitHub's release page is linked only for the macOS and Linux files, by
  // name, and always its newest release.
  const [home, privacy] = ["./public/index.html", "./public/privacy.html"].map((f) => readFileSync(here(f), "utf8"));
  const to = (page, text) => [...page.matchAll(/<a[^>]*href="([^"]*)"[^>]*>([^<]*)<\/a>/g)].filter((m) => m[2] === text).map((m) => m[1]);
  const all = (links) => links.length > 0 && links.every((l) => l === "/releases");
  check(all(to(home, "What's new")) && all(to(home, "Releases")) && all(to(privacy, "Releases")), "the site's \"What's new\" and \"Releases\" links lead to noobify.xyz/releases");
  const github = [...home.matchAll(/href="(https:\/\/github\.com\/Xylloz\/noobify-releases[^"]*)"/g)].map((m) => m[1]);
  check(!privacy.includes("noobify-releases/releases") && github.length > 0 && github.every((u) => u === "https://github.com/Xylloz/noobify-releases/releases/latest"), "none of them to GitHub's list; GitHub's newest release only for the macOS and Linux files");
  check(to(home, "Ask on GitHub").join() === "https://github.com/Xylloz/noobify/issues" && to(home, "Report a problem").join() === to(home, "Ask on GitHub").join() && to(privacy, "Report a problem").join() === to(home, "Ask on GitHub").join(), "questions and problems still go to GitHub's issues");
  // Primary Windows .exe installer CTA + smaller portable .zip (/releases) + Chrome .crdownload hint.
  const heroSec = (/<section class="hero"[\s\S]*?<\/section>/.exec(home) || [""])[0];
  const getSec = (/<section class="get" id="download"[\s\S]*?<\/section>/.exec(home) || [""])[0];
  const exeCta = /<a class="btn btn-lg dl" href="\/download">(?:(?!<\/a>)[\s\S])*?\.exe(?:(?!<\/a>)[\s\S])*?<\/a>/i;
  const zipAlt = /<p class="dl-alt">(?:(?!<\/p>)[\s\S])*?href="\/releases"(?:(?!<\/p>)[\s\S])*?Portable(?:(?!<\/p>)[\s\S])*?\.zip(?:(?!<\/p>)[\s\S])*?<\/p>/i;
  const crHint = /<p class="dl-hint">(?:(?!<\/p>)[\s\S])*?\.crdownload(?:(?!<\/p>)[\s\S])*?Ctrl\+J(?:(?!<\/p>)[\s\S])*?Keep(?:(?!<\/p>)[\s\S])*?<\/p>/i;
  check(exeCta.test(heroSec) && exeCta.test(getSec), "hero and #download primary /download CTAs name the Windows .exe installer");
  check(zipAlt.test(heroSec) && zipAlt.test(getSec), "hero and #download offer the portable .zip option on /releases underneath the primary CTA");
  check(crHint.test(heroSec) && crHint.test(getSec), "hero and #download show the Chrome .crdownload (Ctrl+J -> Keep) helper hint");
}

// And the site's own don't.
for (const path of ["/", "/privacy.html", "/v/d/", "/release", "/releases.json", "/releases/x", "/api", "/api/other", "/l", "/lists", "/songs", "/playlist"]) {
  const { by } = await ask(path);
  check(by === "site" && !runs(path), `${path} is the site's`);
}

// The iPhone app's pages: files of the site's (public/ios/: /ios/ its index, /ios/support
// and /ios/privacy beside it), never the relay's, each naming its own address, linked to
// one another, listed in the sitemap, and unfurling with the iPhone card (og-ios.jpg).
{
  const IOS = { "/ios/": "./public/ios/index.html", "/ios/support": "./public/ios/support.html", "/ios/privacy": "./public/ios/privacy.html" };
  for (const path of ["/ios", ...Object.keys(IOS), "/ios/support.html", "/ios/privacy.html"]) {
    const { by } = await ask(path);
    check(by === "site" && !runs(path), `${path} is the site's`);
  }
  const sitemap = readFileSync(here("./public/sitemap.xml"), "utf8");
  for (const [path, file] of Object.entries(IOS)) {
    let html = "";
    try {
      html = readFileSync(here(file), "utf8");
    } catch {
      /* missing: said below */
    }
    const url = `https://noobify.xyz${path}`;
    const links = new Set([...html.matchAll(/href="([^"#]+)/g)].map((m) => m[1]));
    check(html.includes(`<link rel="canonical" href="${url}">`) && html.includes(`<meta property="og:url" content="${url}">`), `${path}: ${file.slice(9)} is there and names ${url} as its address`);
    check(Object.keys(IOS).every((p) => links.has(p)), `${path}: links the other iPhone pages`);
    check(sitemap.includes(`<loc>${url}</loc>`), `${path}: in the sitemap`);
    const ld = [...html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)].map((m) => JSON.parse(m[1]));
    check(ld.length === 1 && ld[0]["@type"] === "WebPage" && ld[0].url === url, `${path}: its structured data is a WebPage at its own address`);
  }
  check(readFileSync(here("./public/index.html"), "utf8").includes('href="/ios/"'), "the home page's iPhone tile links /ios/");
}

// What search engines and AI search read: robots.txt, the sitemap and llms.txt are the
// site's own files, said in UTF-8 with the type _headers gives them (Cloudflare serves a
// file with the headers _headers names over its own; the file being there in public/ and
// reaching ASSETS is what makes it a 200), and the page's structured data says what the
// page says.
{
  const read = (f) => readFileSync(here(f), "utf8");
  for (const path of ["/robots.txt", "/sitemap.xml", "/llms.txt"]) {
    const { by } = await ask(path);
    check(by === "site" && !runs(path) && read(`./public${path}`).length > 0, `${path} is a file of the site's`);
  }
  // _headers: each path's block, its lines indented under it.
  const blocks = new Map();
  let at = null;
  for (const line of read("./public/_headers").split(/\r?\n/)) {
    if (!line.trim() || line.trim().startsWith("#")) continue;
    if (!/^\s/.test(line)) blocks.set((at = line.trim()), []);
    else blocks.get(at).push(line.trim());
  }
  const typed = { "/robots.txt": "text/plain; charset=utf-8", "/sitemap.xml": "application/xml; charset=utf-8", "/llms.txt": "text/plain; charset=utf-8" };
  for (const [path, type] of Object.entries(typed)) {
    check((blocks.get(path) || []).filter((l) => /^content-type:/i.test(l)).join() === `Content-Type: ${type}`, `${path} is served as ${type}`);
  }

  // Security headers on /*: exact CSP directives and transport/framing/MIME headers.
  const rootHeaders = new Map();
  for (const line of blocks.get("/*") || []) {
    const colon = line.indexOf(":");
    if (colon < 0) continue;
    const name = line.slice(0, colon).trim().toLowerCase();
    const value = line.slice(colon + 1).trim();
    rootHeaders.set(name, (rootHeaders.get(name) || []).concat(value));
  }
  const singleHeader = (name) => {
    const vals = rootHeaders.get(name) || [];
    return vals.length === 1 ? vals[0] : "";
  };
  const cspRaw = singleHeader("content-security-policy");
  const cspDirs = new Map();
  let cspDup = false;
  for (const part of cspRaw.split(";").map((s) => s.trim()).filter(Boolean)) {
    const sp = part.search(/\s/);
    const k = (sp < 0 ? part : part.slice(0, sp)).toLowerCase();
    const v = sp < 0 ? "" : part.slice(sp + 1).trim();
    if (cspDirs.has(k)) cspDup = true;
    cspDirs.set(k, v);
  }
  check(!cspDup && cspDirs.get("default-src") === "'none'" && cspDirs.get("script-src") === "'self'", "/* CSP pins default-src 'none' and exact script-src 'self'");
  check(cspDirs.get("base-uri") === "'none'" && cspDirs.get("form-action") === "'none'" && cspDirs.get("frame-ancestors") === "'none'", "/* CSP pins base-uri 'none', form-action 'none', and frame-ancestors 'none'");
  check(singleHeader("x-content-type-options") === "nosniff", "/* sets X-Content-Type-Options: nosniff");
  check(singleHeader("strict-transport-security") === "max-age=31536000; includeSubDomains", "/* sets Strict-Transport-Security: max-age=31536000; includeSubDomains");
  check(singleHeader("referrer-policy") === "strict-origin-when-cross-origin", "/* sets Referrer-Policy: strict-origin-when-cross-origin");
  check(singleHeader("cross-origin-opener-policy") === "same-origin", "/* sets Cross-Origin-Opener-Policy: same-origin");

  const robots = read("./public/robots.txt");
  const agents = [...robots.matchAll(/^User-agent:\s*(\S+)\s*\nAllow: \/\s*$/gm)].map((m) => m[1]);
  check(["*", "Googlebot", "Bingbot", "OAI-SearchBot", "PerplexityBot", "ClaudeBot", "Claude-SearchBot"].every((a) => agents.includes(a)) && !/^Disallow/im.test(robots), "robots.txt welcomes every crawler, search and AI search by name, and turns none away");
  check(/^Sitemap: https:\/\/noobify\.xyz\/sitemap\.xml$/m.test(robots), "robots.txt names the sitemap");

  const sitemap = read("./public/sitemap.xml");
  const urls = [...sitemap.matchAll(/<url><loc>([^<]+)<\/loc><lastmod>([^<]+)<\/lastmod><\/url>/g)];
  check(sitemap.startsWith('<?xml version="1.0" encoding="UTF-8"?>') && sitemap.includes('<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">') && sitemap.trim().endsWith("</urlset>") && (sitemap.match(/<url>/g) || []).length === urls.length, "sitemap.xml is a sitemap, every entry whole");
  const locs = urls.map((m) => m[1]);
  check(["https://noobify.xyz/", "https://noobify.xyz/releases", "https://noobify.xyz/privacy", "https://noobify.xyz/llms.txt"].every((u) => locs.includes(u)) && urls.every((m) => m[1].startsWith("https://noobify.xyz/")), "sitemap.xml lists the home page, releases, privacy and llms.txt, at noobify.xyz");
  // Its dates are whatever day the site last changed: real days, one for every page, none to come.
  const lastmod = urls[0]?.[2] ?? "";
  const day = /^(\d{4})-(\d{2})-(\d{2})$/.exec(lastmod);
  const real = day && new Date(`${lastmod}T00:00:00Z`).toISOString().startsWith(lastmod);
  check(real && urls.every((m) => m[2] === lastmod) && lastmod <= new Date().toISOString().slice(0, 10), `sitemap.xml dates every page the same real day, not one to come (${lastmod})`);

  const llms = read("./public/llms.txt");
  check(/^# noobify\r?\n/.test(llms) &&/^> /m.test(llms) && ["https://noobify.xyz/", "https://noobify.xyz/download", "https://noobify.xyz/releases", "https://github.com/Xylloz/noobify"].every((u) => llms.includes(`(${u})`)), "llms.txt is a fact sheet with the site, download, releases and source links");

  // The page's head, and its structured data.
  const home = read("./public/index.html");
  check(home.includes('<link rel="canonical" href="https://noobify.xyz/">') && /<meta name="description" content="[^"]{50,}">/.test(home), "the page names its canonical address and describes itself");
  const image = (home.match(/<meta property="og:image" content="https:\/\/noobify\.xyz(\/[^"]+)">/) || [])[1];
  const isFile = (f) => {
    try {
      return read(f).length > 0;
    } catch {
      return false;
    }
  };
  check(image && isFile(`./public${image}`) && home.includes(`<meta name="twitter:image" content="https://noobify.xyz${image}">`), "its share picture is a file of the site's");
  const ld = [...home.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)].map((m) => JSON.parse(m[1]));
  const graph = ld.flatMap((d) => d["@graph"] || [d]);
  const app = graph.find((n) => n["@type"] === "SoftwareApplication") || {};
  const cargo = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");
  // A stable Cargo.toml is the site's version exactly; an experimental one (0.5.4-beta.1)
  // keeps the site on the newest stable version in CHANGELOG.md, so a beta never leaks there.
  const cargoVersion = (cargo.match(/^version = "([^"]+)"\r?$/m) || [])[1];
  const changelog = readFileSync(new URL("../CHANGELOG.md", import.meta.url), "utf8");
  const stable = (changelog.match(/^## (\d+\.\d+\.\d+)\r?$/m) || [])[1];
  const siteWants = cargoVersion?.includes("-") ? stable : cargoVersion;
  const want = { name: "Noobify", softwareVersion: siteWants, operatingSystem: "Windows 10, Windows 11, macOS (Apple Silicon, preview), Linux (x86_64, glibc 2.39+)", applicationCategory: "MultimediaApplication", license: "https://www.gnu.org/licenses/gpl-3.0.html", url: "https://noobify.xyz", downloadUrl: "https://noobify.xyz/download", codeRepository: "https://github.com/Xylloz/noobify" };
  check(Object.entries(want).every(([k, v]) => app[k] === v) && JSON.stringify(app.sameAs) === '["https://github.com/Xylloz/noobify"]' && app.offers?.["@type"] === "Offer" && app.offers.price === "0" && app.offers.priceCurrency === "USD", `its SoftwareApplication data names noobify ${siteWants}, free, GPL-3.0, with its download and source`);
  check(siteWants && app.softwareVersion === siteWants, cargoVersion?.includes("-") ? "the version it gives is CHANGELOG.md's newest stable one, not Cargo.toml's experimental one" : "the version it gives is Cargo.toml's");
  check(llms.includes(`- Current version: ${app.softwareVersion} `), "llms.txt gives the same current version");
  const readme = readFileSync(new URL("../README.md", import.meta.url), "utf8");
  check(readme.includes(`badge/version-v${siteWants}-`) && readme.includes(`alt="Version ${siteWants}"`), `the README's version badge says ${siteWants}, as the site does`);
  // Every question in the data is one the page shows, answered the same, word for word.
  const text = (html) => html.replace(/<[^>]+>/g, "").replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/\s+/g, " ").trim();
  const shown = new Map([...home.matchAll(/<summary>([^<]*)<svg[\s\S]*?<\/summary>\s*<p>([\s\S]*?)<\/p>\s*<\/details>/g)].map((m) => [text(m[1]), text(m[2])]));
  const faq = graph.find((n) => n["@type"] === "FAQPage")?.mainEntity || [];
  check(faq.length >= 5 && faq.every((q) => q["@type"] === "Question" && shown.get(q.name) === q.acceptedAnswer?.text), `its FAQPage data (${faq.length} questions) matches the page's own questions and answers`);
  for (const q of faq) if (shown.get(q.name) !== q.acceptedAnswer?.text) console.log("     differs:", q.name);

  // Every address the site's own text files name is on a public host it means to name:
  // nothing staging or internal slips in.
  const hosts = new Set(["noobify.xyz", "downloads.noobify.xyz", "live.noobify.xyz", "github.com", "www.gnu.org", "openfontlicense.org", "scripts.sil.org", "schema.org", "www.sitemaps.org", "www.w3.org", "www.cloudflare.com", "www.youtube.com", "s.ytimg.com", "i.ytimg.com", "img.youtube.com", "www.youtube-nocookie.com", "i.scdn.co", "i1.sndcdn.com", "i2.sndcdn.com", "i3.sndcdn.com", "i4.sndcdn.com", "is1-ssl.mzstatic.com", "is2-ssl.mzstatic.com", "is3-ssl.mzstatic.com", "is4-ssl.mzstatic.com", "is5-ssl.mzstatic.com", "e-cdns-images.dzcdn.net", "e-cdn-images.dzcdn.net", "cdn-images.dzcdn.net"]);
  const textual = /\.(html|txt|xml|css|js|json|webmanifest|svg)$|\/_headers$/;
  const files = readdirSync(here("./public/"), { recursive: true }).map((f) => `./public/${String(f).replace(/\\/g, "/")}`).filter((f) => textual.test(f));
  const strays = files.flatMap((f) => [...read(f).matchAll(/https?:\/\/([a-z0-9.-]+)/gi)].map((m) => m[1].toLowerCase()).filter((h) => !hosts.has(h)).map((h) => `${f}: ${h}`));
  check(files.length > 5 && strays.length === 0, `every address in the site's ${files.length} text files is on a known public host${strays.length ? ": " + strays.join(", ") : ""}`);
}

// The two lists say the same, and every route in relay/src/index.js is accounted for:
// either forwarded by the site or explicitly non-site (workers.dev-only or downloads-only).
{
  check(script.length > 0 && first.length === script.length && new Set(script).size === script.length && script.every((p) => first.includes(p)), "RELAY_PATHS and run_worker_first name the same paths");

  const relaySource = readFileSync(here("../relay/src/index.js"), "utf8");
  const fetchStart = relaySource.indexOf("export default {");
  const fetchEnd = relaySource.indexOf("\n};", fetchStart);
  const fetchBody = fetchStart >= 0 && fetchEnd > fetchStart ? relaySource.slice(fetchStart, fetchEnd) : "";

  // Extract every route matched in relay/src/index.js's fetch() handler.
  const relayRoutes = new Set();
  for (const m of fetchBody.matchAll(/url\.pathname\s*===\s*"([^"]+)"/g)) relayRoutes.add(m[1]);
  for (const m of fetchBody.matchAll(/url\.pathname\.startsWith\("([^"]+)"\)/g)) {
    relayRoutes.add(m[1].endsWith("/") ? `${m[1]}*` : `${m[1]}/*`);
  }
  for (const m of fetchBody.matchAll(/url\.pathname\.match\(\/\^((?:\\\/[A-Za-z0-9_.-]+)+)\\\//g)) {
    relayRoutes.add(`${m[1].replace(/\\\//g, "/")}/*`);
  }

  const WORKERS_DEV_ONLY = ["/api/stats", "/api/stats/sync"];
  const DOWNLOADS_ONLY = ["/latest.json", "/latest-experimental.json"];
  const SITE_OWNED = ["/"];
  // Public rooms on the web are Coming: their routes answer only where PUBLIC_ROOMS_ENABLED
  // is set, so the site doesn't forward them until they launch.
  const PUBLIC_ROOMS_GATED = ["/api/rooms", "/api/rooms/", "/api/rooms/*", "/api/match/*", "/api/live/handoff", "/api/admin/chat-kill", "/api/admin/room-review"];
  // The live pages' own routes (work token, song list, search, link lookup, lyrics) are asked of the live service
  // directly, as the room routes are; the site does not forward them until the live pages launch on this name.
  const LIVE_PAGES_ONLY = ["/api/pow", "/api/catalog", "/api/search", "/api/resolve", "/api/resolve/report", "/api/lyrics"];
  const nonSite = new Set([...WORKERS_DEV_ONLY, ...DOWNLOADS_ONLY, ...SITE_OWNED, ...PUBLIC_ROOMS_GATED, ...LIVE_PAGES_ONLY]);

  const matchesList = (route, list) =>
    list.some((p) => {
      if (route.endsWith("/*")) return p === route || (p.endsWith("/*") && route.startsWith(p.slice(0, -1)));
      return p.endsWith("/*") ? route.startsWith(p.slice(0, -1)) : route === p;
    });

  const unaccounted = [...relayRoutes].filter((r) => !matchesList(r, script) && !nonSite.has(r));
  check(relayRoutes.size > 0 && unaccounted.length === 0, `every route in relay/src/index.js (${relayRoutes.size}) is either forwarded by site or explicitly non-site${unaccounted.length ? ": " + unaccounted.join(", ") : ""}`);

  const staleNonSite = [...nonSite].filter((r) => !relayRoutes.has(r));
  check(staleNonSite.length === 0, `every explicitly non-site route exists in relay/src/index.js${staleNonSite.length ? ": " + staleNonSite.join(", ") : ""}`);

  const staleForwarded = script.filter((p) => ![...relayRoutes].some((r) => matchesList(r, [p])));
  check(staleForwarded.length === 0, `every entry in RELAY_PATHS matches a route in relay/src/index.js${staleForwarded.length ? ": " + staleForwarded.join(", ") : ""}`);

  // Intentionally workers.dev-only: never forwarded on public noobify.xyz, even with Bearer auth.
  for (const path of WORKERS_DEV_ONLY) {
    const { by, answer } = await ask(path, { method: path.endsWith("/sync") ? "POST" : "GET", headers: { authorization: "Bearer test-token" } });
    check(by === "site" && !runs(path) && !script.includes(path) && answer.status === 404, `${path} stays workers.dev-only (404 on public noobify.xyz)`);
  }
  for (const path of DOWNLOADS_ONLY) {
    const { by } = await ask(path);
    check(by === "site" && !runs(path) && !script.includes(path), `${path} stays downloads.noobify.xyz-only (not forwarded on noobify.xyz)`);
  }
}

// The share picture: every page that unfurls names the same one, under a versioned path
// (/img/vN/…: scrapers keep a picture by its address, so a new one gets a new name and
// is never written over an old one), and it is a 1200x630 JPEG under 250 KB, as the
// platforms want it. The site's pages as written, and the relay's that have no cover of
// their own to show (/releases, a shared playlist, a song with no art).
{
  const read = (f) => readFileSync(here(f));
  const metas = (html) => ({
    og: (html.match(/<meta property="og:image" content="([^"]+)">/) || [])[1],
    tw: (html.match(/<meta name="twitter:image" content="([^"]+)">/) || [])[1],
    card: (html.match(/<meta name="twitter:card" content="([^"]+)">/) || [])[1],
    w: (html.match(/<meta property="og:image:width" content="(\d+)">/) || [])[1],
    h: (html.match(/<meta property="og:image:height" content="(\d+)">/) || [])[1],
  });
  // A JPEG's size, from its frame header (SOF0..SOF15, not DHT/JPG/DAC).
  const jpegSize = (b) => {
    if (b[0] !== 0xff || b[1] !== 0xd8) return null;
    for (let i = 2; i + 9 < b.length; ) {
      if (b[i] !== 0xff) return null;
      const m = b[i + 1];
      const len = b.readUInt16BE(i + 2);
      if (m >= 0xc0 && m <= 0xcf && m !== 0xc4 && m !== 0xc8 && m !== 0xcc) return { h: b.readUInt16BE(i + 5), w: b.readUInt16BE(i + 7) };
      i += 2 + len;
    }
    return null;
  };
  const was = globalThis.fetch;
  globalThis.fetch = async (url) => (String(url) === "https://downloads.noobify.xyz/releases.json" ? new Response(JSON.stringify({ releases: [{ version: "0.5.5", url: "https://downloads.noobify.xyz/v0.5.5/Noobify-0.5.5-setup.exe", sha256: "ab".repeat(32), prerelease: false, published_at: "2026-12-10T12:00:00Z", notes: "x" }] })) : new Response("{}", { status: 404 }));
  const made = await ask("/api/lists", { method: "POST", body: JSON.stringify({ title: "Mine", ttl: 86400, tracks: [{ u: "soundcloud:123456", t: "A", a: "B" }] }), headers: { "content-type": "application/json" } });
  const listId = made.answer.status === 201 ? (await made.answer.json()).id : "none";
  const pages = [
    ["/", read("./public/index.html").toString()],
    ["/privacy", read("./public/privacy.html").toString()],
    ["/404", read("./public/404.html").toString()],
    ["/releases", await (await ask("/releases")).answer.text()],
    ["/l/<id> with no cover", await (await ask(`/l/${listId}`)).answer.text()],
    ["/song with no cover", await (await ask("/song?u=soundcloud:123456&t=A&a=B")).answer.text()],
  ];
  globalThis.fetch = was;
  const seen = new Set();
  for (const [route, html] of pages) {
    const m = metas(html);
    const path = (m.og || "").replace(/^https:\/\/noobify\.xyz/, "");
    seen.add(path);
    const versioned = /^\/img\/v\d+\/[a-z0-9-]+\.jpg$/.test(path) && m.og.startsWith("https://noobify.xyz/");
    check(versioned && m.tw === m.og && m.card === "summary_large_image" && m.w === "1200" && m.h === "630", `${route}: its share picture is versioned (${path || "none"}), the same for X, a large card, said to be 1200x630`);
    let file = null;
    try {
      file = read(`./public${path}`);
    } catch {
      /* missing: said below */
    }
    const size = file && jpegSize(file);
    check(!!file && size && size.w === 1200 && size.h === 630 && file.length < 250_000, `${route}: that picture is a 1200x630 JPEG under 250 KB (${file ? `${size ? `${size.w}x${size.h}` : "not a JPEG"}, ${file.length} B` : "missing"})`);
  }
  check(seen.size === 1, `every route names the same share picture (${[...seen].join(", ")})`);
  // The iPhone pages unfurl with their own card, not the home page's music video.
  for (const f of ["ios/index.html", "ios/support.html", "ios/privacy.html"]) {
    const m = metas(read(`./public/${f}`).toString());
    let file = null;
    try {
      file = read("./public/img/v6/og-ios.jpg");
    } catch {
      /* missing: said below */
    }
    const size = file && jpegSize(file);
    check(m.og === "https://noobify.xyz/img/v6/og-ios.jpg" && m.tw === m.og && m.card === "summary_large_image" && m.w === "1200" && m.h === "630" && !!size && size.w === 1200 && size.h === 630 && file.length < 250_000, `${f}: unfurls with /img/v6/og-ios.jpg, a 1200x630 JPEG under 250 KB (${file ? `${file.length} B` : "missing"})`);
  }
  // The old address, already in chats' unfurls, still answers.
  check(read("./public/img/og.jpg").length > 0, "the old share picture's address (/img/og.jpg) still answers, for links shared before");
}

// No page asks for a file that isn't there: every address of the site's own in its pages,
// styles and scripts, the relay's pages, the films /js/clips.js builds from a clip's
// data-clip / data-src (with its phone cut, -m or -p), and the README's pictures.
{
  const pub = here("./public/");
  const textual = /\.(html|css|js|webmanifest)$/;
  const files = readdirSync(pub, { recursive: true }).map((f) => String(f).replace(/\\/g, "/")).filter((f) => textual.test(f));
  const relayFiles = readdirSync(here("../relay/src/")).filter((f) => f.endsWith(".js")).map((f) => `../relay/src/${f}`);
  const missing = new Set();
  const exists = (p) => {
    try {
      return readFileSync(new URL(`./public${p}`, import.meta.url)) && true;
    } catch {
      return false;
    }
  };
  const want = (p, from) => {
    p = decodeURIComponent(p.split(/[?#]/)[0]);
    if (!p || p === "/" || p.endsWith("/")) return;
    if (!/\.[a-z0-9]+$/i.test(p)) return; // a page or a relay path, not a file
    if (!exists(p)) missing.add(`${p} (${from})`);
  };
  let named = 0;
  const scan = (text, from, base) => {
    const urls = [
      ...[...text.matchAll(/(?:href|src|content)="([^"]+)"/g)].map((m) => m[1]),
      ...[...text.matchAll(/srcset="([^"]+)"/g)].flatMap((m) => m[1].split(",").map((s) => s.trim().split(/\s+/)[0])),
      ...[...text.matchAll(/url\(["']?([^"')]+)["']?\)/g)].map((m) => m[1]),
      ...[...text.matchAll(/["'`](https:\/\/noobify\.xyz\/[^"'`$\s]+)["'`]/g)].map((m) => m[1]),
    ];
    for (let u of urls) {
      if (u.startsWith("https://noobify.xyz/")) u = u.slice("https://noobify.xyz".length);
      else if (/^[a-z]+:|^\/\/|^#|\$\{/.test(u)) continue;
      else if (!u.startsWith("/")) u = `/${base}${u}`;
      named++;
      want(u, from);
    }
    // The clips' films, as /js/clips.js names them.
    for (const m of from.endsWith(".html") ? text.matchAll(/<div class="clip[^"]*"([^>]*data-clip=[^>]*)>/g) : []) {
      const attr = (n) => (m[1].match(new RegExp(`${n}="([^"]*)"`)) || [])[1];
      const src = attr("data-src");
      const base = src || `/img/clips/${attr("data-clip")}-${attr("data-tone") || "dark"}`;
      const cuts = ["", "-m"].concat(m[1].includes("data-phone") ? ["-p"] : []);
      for (const cut of cuts) for (const ext of cut === "-p" ? ["mp4"] : ["webm", "mp4"]) {
        named++;
        want(`${base}${cut}.${ext}`, from);
      }
    }
  };
  for (const f of files) scan(readFileSync(new URL(`./public/${f}`, import.meta.url), "utf8"), f, f.includes("/") ? f.slice(0, f.lastIndexOf("/") + 1) : "");
  for (const f of relayFiles) scan(readFileSync(here(f), "utf8"), f.replace("../", ""), "");
  const readme = readFileSync(new URL("../README.md", import.meta.url), "utf8");
  for (const m of readme.matchAll(/(?:src|href)="site\/public(\/[^"]+)"/g)) {
    named++;
    want(m[1], "README.md");
  }
  check(named > 300 && missing.size === 0, `every one of the ${named} files the site, the relay and the README name is there${missing.size ? ": missing " + [...missing].join(", ") : ""}`);
}

console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
