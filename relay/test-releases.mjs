// "/releases", with no network at all: the list noobify's downloads would answer with is
// stood in for here, and every address asked for is written down.
//   node relay/test-releases.mjs
import relay, { MANIFEST_KEPT, downloadBase, setupFrom, newer, order } from "./src/index.js";
import { shown, MOST_RELEASES } from "./src/releases.js";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const BASE = "https://downloads.noobify.xyz";
const SUM = "ab".repeat(32);
const setup = (version, base = BASE) => `${base}/v${version}/Noobify-${version}-setup.exe`;
const one = (version, more = {}) => ({ version, url: setup(version), sha256: SUM, prerelease: version.includes("-beta."), published_at: "2026-11-28T12:00:00Z", notes: `What ${version} brings.`, ...more });
const json = (body, status = 200) => new Response(typeof body === "string" ? body : JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

// What is "online": address -> a list, a status, text that isn't JSON, or (missing) a 404.
let online = {};
let asked = [];
let kept = [];
globalThis.fetch = async (url, how = {}) => {
  asked.push(String(url));
  kept.push(how.cf);
  const there = online[String(url)];
  if (there === "down") throw new Error("no network");
  if (there === undefined) return new Response("not found", { status: 404 });
  return typeof there === "number" ? new Response("no", { status: there }) : json(there);
};
const get = async (releases, env = {}, path = "/releases", init = {}) => {
  asked = [];
  kept = [];
  const base = downloadBase(env);
  online = releases === undefined ? {} : { [`${base}/releases.json`]: releases };
  const answer = await relay.fetch(new Request(`https://noobify.xyz${path}`, init), env);
  return { answer, html: await answer.text() };
};
const list = (...releases) => ({ releases });
// Every address the page leads to or loads from, and every tag it has.
const links = (html) => [...html.matchAll(/(?:href|src|action)="([^"]*)"/g)].map((m) => m[1]);
const tags = (html) => [...new Set([...html.matchAll(/<([a-z][a-z0-9]*)/g)].map((m) => m[1]))].sort().join();
const how = { setupFrom, newer, order };

// The page: every version, newest first, with what the list says of each.
{
  const { answer, html } = await get(list(one("0.5.0-beta.16"), one("0.5.0-beta.15", { notes: "Smart shuffle.\nAnd lyrics." }), one("0.4.5.1", { published_at: "2026-10-03T08:30:00Z" }), one("0.4.5")));
  check(answer.status === 200 && (answer.headers.get("content-type") || "") === "text/html; charset=utf-8", "releases: a page");
  check(asked.length === 1 && asked[0] === `${BASE}/releases.json`, "asking only noobify's downloads for releases.json (never GitHub)");
  const by = MANIFEST_KEPT.cacheTtlByStatus;
  check(kept.length === 1 && kept[0] === MANIFEST_KEPT && by["200-299"] === 60 && by["404"] === 10 && by["500-599"] === 0, "the list is kept a minute, a 404 ten seconds, and a failure of the downloads' own not at all");
  check(answer.headers.get("cache-control") === "public, max-age=60", "and the page a minute");
  const at = ["0.5.0-beta.16", "0.5.0-beta.15", "0.4.5.1", "0.4.5"].map((v) => html.indexOf(`<h2>${v}</h2>`));
  check(at.every((a, i) => a > 0 && (i === 0 || a > at[i - 1])), "each version, in the list's order");
  check((html.match(/<span class="badge">Experimental<\/span>/g) || []).length === 2, "the experimental ones say so, the others don't");
  check(html.includes('<time datetime="2026-11-28">28 November 2026</time>') && html.includes('<time datetime="2026-10-03">3 October 2026</time>'), "when each came out");
  check(html.includes('<p class="notes">What 0.4.5 brings.</p>') && html.includes('<p class="notes">Smart shuffle.\nAnd lyrics.</p>'), "what each brought, its lines kept");
  check((html.match(new RegExp(`<code>${SUM}</code>`, "g")) || []).length === 4 && html.includes(`data-copy="${SUM}"`), "each setup program's SHA-256, to read and to copy");
  check(html.includes(`<a class="btn" href="${setup("0.4.5.1")}">Download 0.4.5.1 for Windows</a>`), "and its setup program at noobify's downloads");
  const own = ["https://noobify.xyz/", "https://noobify.xyz/privacy", "https://noobify.xyz/favicon.svg", "https://noobify.xyz/apple-touch-icon.png", "https://noobify.xyz/icon-192.png", "/download"];
  check(links(html).every((l) => own.includes(l) || (l.startsWith(`${BASE}/v`) && l.endsWith("-setup.exe"))), "the page leads nowhere but noobify.xyz and noobify's downloads, and loads nothing from anyone else");
  const csp = answer.headers.get("content-security-policy") || "";
  const nonce = (/script-src 'nonce-([^']+)'/.exec(csp) || [])[1];
  check(csp.startsWith("default-src 'none'") && csp.includes("frame-ancestors 'none'") && csp.includes("form-action 'none'") && csp.includes("base-uri 'none'") && !csp.includes("connect-src"), "nothing on it may run, load or send anything it wasn't given");
  check(!!nonce && (html.match(/<script/g) || []).length === 1 && html.includes(`<script nonce="${nonce}">`), "its one script (the Copy buttons) is the one allowed");
  check(!/fetch\(|XMLHttpRequest|sendBeacon|WebSocket|EventSource|<form|<iframe|<link rel="(?!icon|apple-touch-icon)/.test(html), "and it tells nobody it was read");
  check(answer.headers.get("x-content-type-options") === "nosniff" && answer.headers.get("x-frame-options") === "DENY" && answer.headers.get("referrer-policy") === "no-referrer", "never inside another page, and where it leads isn't told where from");
  const slashed = await get(list(one("0.4.5")), {}, "/releases/");
  check(slashed.answer.status === 200 && slashed.html.includes("<h2>0.4.5</h2>"), "with a slash after it too");
  const head = await get(list(one("0.4.5")), {}, "/releases", { method: "HEAD" });
  check(head.answer.status === 200, "asked for with HEAD");
  const post = await get(list(one("0.4.5")), {}, "/releases", { method: "POST", body: "x" });
  check(post.answer.status === 405 && post.answer.headers.get("allow") === "GET, HEAD" && asked.length === 0, "anything else is a 405, and nothing is asked of anyone");
}

// Newest first, whatever order the list is in; a version once.
{
  const { html } = await get(list(one("0.4.5"), one("0.5.0-beta.2"), one("0.5.0"), one("0.5.0.1"), one("0.5.0-beta.10"), one("0.5.0", { notes: "A second 0.5.0." })));
  const order = [...html.matchAll(/<h2>([^<]+)<\/h2>/g)].map((m) => m[1]);
  check(order.join() === "0.5.0.1,0.5.0,0.5.0-beta.10,0.5.0-beta.2,0.4.5", "releases: newest first (a hotfix after its version, an experimental one before it), each once");
  check(!html.includes("A second 0.5.0."), "the first of a version stands");
  const many = await get(list(...Array.from({ length: MOST_RELEASES + 20 }, (_, i) => one(`0.1.${i}`))));
  check((many.html.match(/<article/g) || []).length === MOST_RELEASES && many.html.includes(`<h2>0.1.${MOST_RELEASES + 19}</h2>`) && !many.html.includes("<h2>0.1.19</h2>"), `at most ${MOST_RELEASES}, the newest`);
}

// Whatever the list says is shown as text: nothing in it becomes part of the page.
{
  const evil = `"><script>alert(1)</script><img src=x onerror=alert(2)>'&`;
  const clean = await get(list(one("0.5.0")));
  const { answer, html } = await get(
    list(
      one("0.5.0", { notes: evil, published_at: evil, sha256: evil, prerelease: evil }),
      one("0.4.9", { notes: `</p></article><a href="https://evil.example">free songs</a>‮\u0000` }),
      { version: evil, url: setup("0.4.8"), sha256: SUM, notes: "a version that isn't one" },
      { version: `0.4.7"><script>`, url: setup("0.4.7"), sha256: SUM, notes: "nor this" },
      one("0.4.6", { sha256: `${SUM}"><b>` }),
      one("0.4.5", { published_at: `2026-11-28T12:00:00Z"><b>` }),
      one("0.4.4", { notes: ["<script>"] }),
      one("0.4.3", { notes: { toString: "<script>" } }),
    ),
  );
  check(answer.status === 200, "releases: a list full of markup is still a page");
  check(tags(html) === tags(clean.html) && (html.match(/<script/g) || []).length === 1 && (html.match(/<a /g) || []).length === (clean.html.match(/<a /g) || []).length + 5, "with no tag the list brought: no script, picture or link of its own");
  check(html.includes("&#60;script&#62;alert(1)&#60;/script&#62;") && html.includes("&#60;/p&#62;&#60;/article&#62;&#60;a href=&#34;https://evil.example&#34;&#62;free songs&#60;/a&#62;"), "notes read as they were written, escaped");
  check(!html.includes("‮") && !html.includes("\u0000"), "without what hides or turns text around");
  check(!html.includes("a version that isn't one") && !html.includes("nor this") && !html.includes("0.4.7"), "an entry whose version isn't one is left out whole");
  check(!links(html).some((l) => l.includes("evil")), "and nothing leads to what the list named");
  const of = (v) => html.slice(html.indexOf(`<h2>${v}</h2>`), html.indexOf("</article>", html.indexOf(`<h2>${v}</h2>`)));
  check(!of("0.5.0").includes("<time") && !of("0.5.0").includes("SHA-256") && !of("0.5.0").includes("badge"), "a date, a checksum or a mark that isn't one isn't shown");
  check(!of("0.4.6").includes("SHA-256") && !of("0.4.5").includes("<time"), "nor one with something after it");
  check(!of("0.4.4").includes("notes") && !of("0.4.3").includes("notes") && of("0.4.4").includes(setup("0.4.4")), "notes that aren't text are none; the rest of the entry stands");
}

// A download link only to that version's setup program at noobify's downloads.
{
  const good = one("0.5.1");
  const bad = [
    ["another site", { ...good, url: "https://evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["a site that only starts the same", { ...good, url: "https://downloads.noobify.xyz.evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["a name before an @", { ...good, url: "https://downloads.noobify.xyz@evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["plain http", { ...good, url: good.url.replace("https://", "http://") }],
    ["no scheme", { ...good, url: "//evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["a script", { ...good, url: "javascript:alert(1)" }],
    ["a data address", { ...good, url: "data:text/html,<script>alert(1)</script>" }],
    ["another version's folder", { ...good, url: `${BASE}/v0.5.0/Noobify-0.5.1-setup.exe` }],
    ["a path that climbs out", { ...good, url: `${BASE}/v0.5.1/../../x/Noobify-0.5.1-setup.exe` }],
    ["another file", { ...good, url: `${BASE}/v0.5.1/Noobify-0.5.1.zip` }],
    ["something after the name", { ...good, url: `${good.url}?to=https://evil.example` }],
    ["a backslash", { ...good, url: `${BASE}\\@evil.example/v0.5.1/Noobify-0.5.1-setup.exe` }],
    ["an address that isn't text", { ...good, url: ["x"] }],
    ["no address", { ...good, url: undefined }],
  ];
  for (const [what, r] of bad) {
    const { answer, html } = await get(list(r, one("0.5.0")));
    const all = links(html);
    check(answer.status === 200 && html.includes("<h2>0.5.1</h2>") && html.includes("there is no link to it") && all.includes(setup("0.5.0")) && all.filter((l) => l.endsWith(".exe") || /evil|javascript|data:|http:/.test(l)).join() === setup("0.5.0"), `releases: a version with ${what} for its setup program is listed without a link`);
  }
  const fine = await get(list(good));
  check(links(fine.html).includes(good.url) && !fine.html.includes("there is no link to it"), "a version as release.sh lists it: its setup program");
  // Another place releases are kept: the list and the links from there, and only there.
  const other = "https://files.example.com/noobify";
  const there = await get(list({ ...good, url: setup("0.5.1", other) }, { ...one("0.5.0") }), { DOWNLOAD_BASE: other });
  check(asked.join() === `${other}/releases.json` && links(there.html).includes(setup("0.5.1", other)) && !links(there.html).includes(setup("0.5.0")), "DOWNLOAD_BASE: the list from the base that was set, and no link to another (noobify's own downloads included)");
  const refused = await get(list(good), { DOWNLOAD_BASE: "http://files.example.com" });
  check(asked.join() === `${BASE}/releases.json` && links(refused.html).includes(good.url), "a DOWNLOAD_BASE that isn't https is not taken");
}

// No list to be had, or one that doesn't read: said so, kept by nobody.
{
  for (const [what, is, status] of [
    ["no list there", undefined, 503],
    ["downloads out of reach", "down", 503],
    ["downloads answering 500", 500, 503],
    ["downloads answering 503", 503, 503],
    ["downloads answering 403", 403, 503],
    ["a list that isn't JSON", "<html><script>alert(1)</script>", 502],
    ["an empty answer", "", 502],
    ["a list that is a list", [one("0.5.0")], 502],
    ["a list that is null", "null", 502],
    ["a list that is a number", "5", 502],
    ["a list with no releases", { versions: [] }, 502],
    ["releases that are text", { releases: "0.5.0" }, 502],
  ]) {
    const { answer, html } = await get(is);
    check(answer.status === status && answer.headers.get("cache-control") === "no-store" && answer.headers.get("retry-after") === "60", `releases: ${what} is a ${status}, not kept`);
    check((answer.headers.get("content-type") || "").startsWith("text/html") && html.includes("Try again in a minute.") && html.includes('href="/download"') && !html.includes("<article") && !html.includes("alert(1)") && (answer.headers.get("content-security-policy") || "").startsWith("default-src 'none'"), `(${what}: a page that says so, with the download beside it)`);
  }
  for (const [what, is] of [
    ["an empty list", list()],
    ["a list of nothing that is a release", list(null, 5, "0.5.0", [], {}, { version: 5 }, { version: "someday" }, { url: setup("0.5.0") })],
  ]) {
    const { answer, html } = await get(is);
    check(answer.status === 200 && html.includes("No version is listed yet.") && !html.includes("<article") && answer.headers.get("cache-control") === "public, max-age=60", `releases: ${what} is a page with no versions`);
  }
}

// `shown`, by itself.
{
  const got = shown([one("0.5.0"), "odd", one("0.5.1", { sha256: SUM.toUpperCase() })], BASE, how);
  check(got.map((r) => r.version).join() === "0.5.1,0.5.0" && got[0].sha256 === SUM && got[0].url === setup("0.5.1") && got[0].early === false && got[0].day.iso === "2026-11-28", "shown: what the page lists of a list");
  check(shown(null, BASE, how).length === 0 && shown({ length: 3 }, BASE, how).length === 0, "nothing of what isn't a list");
  for (const no of ["2026-11-28", "2026-13-45T12:00:00Z", "yesterday", 1795000000, null, "2026-11-28T12:00:00+01:00"]) {
    check(shown([one("0.5.0", { published_at: no })], BASE, how)[0].day === null, `a date of ${no} isn't one`);
  }
}

console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
