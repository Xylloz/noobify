// "/releases", with no network at all: the list noobify's downloads would answer with is
// stood in for here, and every address asked for is written down.
//   node relay/test-releases.mjs
import relay, { MANIFEST_KEPT, downloadBase, setupFrom, newer, order } from "./src/index.js";
import { shown, zipFrom, MOST_RELEASES } from "./src/releases.js";
import { readFileSync } from "node:fs";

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
  check(answer.headers.get("cache-control") === "public, max-age=60, s-maxage=3600", "and the page a minute (1h s-maxage at edge)");
  // (The newest stable version leads the page; the timeline under it is the rest, newest first.)
  const at = ["0.4.5.1", "0.5.0-beta.16", "0.5.0-beta.15", "0.4.5"].map((v) => html.indexOf(`<h2>${v}</h2>`));
  check(at.every((a, i) => a > 0 && (i === 0 || a > at[i - 1])), "the newest stable version first, then each other version in the list's order");
  check(html.indexOf('class="rel lead"') < at[0] && html.indexOf('<ol class="timeline">') > at[0] && html.indexOf('<ol class="timeline">') < at[1], "the newest stable one in the card up top, the rest in the timeline");
  check((html.match(/<span class="badge early">Experimental<\/span>/g) || []).length === 2 && (html.match(/<span class="badge stable">Latest stable<\/span>/g) || []).length === 1 && (html.match(/<span class="badge">Stable<\/span>/g) || []).length === 1, "the experimental ones say so, the newest stable one says it is, the other says stable");
  check(html.includes('<time datetime="2026-11-28">28 November 2026</time>') && html.includes('<time datetime="2026-10-03">3 October 2026</time>'), "when each came out");
  check(html.includes('<p class="notes">What 0.4.5 brings.</p>') && html.includes('<p class="notes">Smart shuffle.\nAnd lyrics.</p>'), "what each brought, its lines kept");
  check((html.match(new RegExp(`<code>${SUM}</code>`, "g")) || []).length === 4 && (html.match(new RegExp(`data-copy="${SUM}"`, "g")) || []).length === 4, "each setup program's SHA-256, to read and to copy");
  check((html.match(/<details class="sha"><summary>SHA-256 <code>abababab…abababab<\/code><\/summary>/g) || []).length === 4, "shown short (its first and last eight digits), the whole of it folded away");
  check(html.includes(`<a class="btn" href="${setup("0.4.5.1")}"><span class="os">Windows</span>Installer (.exe)</a>`) && html.includes(`<a href="${setup("0.4.5")}">Installer</a>`), "and its setup program at noobify's downloads: up top as the button, in the timeline as a quiet link");
  check(html.includes(`<a class="btn btn-ghost" href="${BASE}/v0.4.5.1/Noobify-0.4.5.1.zip"><span class="os">Windows</span>Portable (.zip)</a>`) && (html.match(/\.zip"/g) || []).length === 1, "the newest stable one's portable zip, where release.sh puts it; the others' only when the list names theirs");
  check((html.match(/<a class="btn/g) || []).length === 3, "the only buttons: Download up top, and the newest stable one's two");
  const own = ["https://noobify.xyz/", "https://noobify.xyz/privacy", "https://noobify.xyz/favicon.svg", "https://noobify.xyz/apple-touch-icon.png", "https://github.com/Xylloz/noobify", "/download", "/releases", "/releases?channel=stable", "/releases?channel=experimental", "https://github.com/Xylloz/noobify-releases/releases/latest"];
  check(links(html).every((l) => own.includes(l) || /^https:\/\/github\.com\/Xylloz\/noobify\/releases\/tag\/v\d+\.\d+\.\d+(\.\d+)?(-beta\.\d+)?$/.test(l) || (l.startsWith(`${BASE}/v`) && (l.endsWith("-setup.exe") || l.endsWith(".zip"))) || /^https:\/\/www\.virustotal\.com\/gui\/file\/[0-9a-f]{64}$/.test(l)), "the page leads nowhere but noobify.xyz, its source (a version's tag there, the GitHub release beside the newest), noobify's downloads and VirusTotal's page for a listed checksum, and loads nothing from anyone else");
  check(["0.4.5.1", "0.5.0-beta.16", "0.5.0-beta.15", "0.4.5"].every((v) => html.includes(`<div class="prov"><a href="https://github.com/Xylloz/noobify/releases/tag/v${v}" rel="noopener">Tag v${v} on GitHub ↗</a>`)), "every version: where it came from, its tag (release.sh's v<version>) on GitHub");
  check((html.match(/>Look it up on VirusTotal ↗<\/a>/g) || []).length === 4 && !/VirusTotal[^<]*(clean|safe|0\/|scanned)/i.test(html), "and a VirusTotal lookup by its checksum, never a verdict");
  check(["Windows</span>Installer (.exe)", "Windows</span>Portable (.zip)", "macOS · preview</span>Apple Silicon (.zip)", "Linux</span>x86_64 (.tar.gz)"].every((s) => html.includes(s)), "the newest stable one: Windows' two files, macOS's and Linux's, side by side");
  check(html.includes(`href="https://www.virustotal.com/gui/file/${"ab".repeat(32)}"`) && html.includes("If nobody has sent VirusTotal this file yet, it says so"), "each checksum links to VirusTotal's page for that file, said plainly as a lookup");
  check(html.includes('<nav class="filter" aria-label="Show versions"><a href="/releases" data-channel="all" aria-current="true">All <small>3</small></a><a href="/releases?channel=stable" data-channel="stable">Stable <small>1</small></a><a href="/releases?channel=experimental" data-channel="experimental">Experimental <small>2</small></a></nav>'), "the filter: All, Stable and Experimental, as links that work with no script, each with how many");
  check(html.includes('<a class="brand" href="https://noobify.xyz/"><img src="https://noobify.xyz/favicon.svg" alt="" width="26" height="26"><b>noob<span>ify</span></b></a>') && html.includes(".brand b span{color:var(--accent-ink)}"), "the brand: the icon, then noobify as one word, so the gap is only between them");
  {
    // noobify.xyz's own colours: its tokens.css, Midnight's block, the same as the page's.
    const site = readFileSync(new URL("../site/public/css/tokens.css", import.meta.url), "utf8");
    const token = (css, scope, name) => (css.slice(css.indexOf(scope)).match(new RegExp(`--${name}:\\s*([^;]+);`)) || [])[1];
    const same = (v) => v && v.replace(/\s/g, "").replace(/\b0\./g, ".");
    const ok = ["bg", "bg-alt", "border", "border-strong", "text", "dim", "accent", "accent-2", "accent-ink", "on-accent"].every((n) => same(token(html, ':root, :root[data-theme="midnight"]', n)) === same(token(site, ':root, :root[data-theme="midnight"]', n)));
    check(ok && !html.includes("prefers-color-scheme") && !/#ff8a40|#ffca7a|#b23f0c|linear-gradient\(135deg/.test(html.replace(/:root\[data-theme="ember"\] \{[^}]*\}/, "").replace(/\.dot-ember\{[^}]*\}/, "")), "the page's colours are noobify.xyz's own (Midnight), and the old orange only as Ember, a theme to pick");
  }
  check(html.includes('if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button) return;\n  e.preventDefault();'), "a filter link clicked with a modifier or the middle button opens as a link, in a new tab");
  check(!/<li [^>]*hidden/.test(html) && html.includes('<p class="none" hidden>'), "with All, every version is in the timeline");
  for (const [channel, hiddenKind] of [["stable", "experimental"], ["experimental", "stable"]]) {
    const f = await get(list(one("0.5.0-beta.16"), one("0.5.0-beta.15"), one("0.4.5.1"), one("0.4.5")), {}, `/releases?channel=${channel}`);
    const lis = [...f.html.matchAll(/<li class="(\w+)" data-channel="(\w+)"( hidden)?>/g)];
    check(f.answer.status === 200 && lis.length === 3 && lis.every((m) => (m[2] === hiddenKind) === !!m[3]) && f.html.includes(`<a href="/releases?channel=${channel}" data-channel="${channel}" aria-current="true">`) && f.html.includes("<h2>0.4.5.1</h2>"), `?channel=${channel}: only those versions in the timeline, with no script, the newest stable still up top`);
  }
  const odd = await get(list(one("0.4.5"), one("0.4.4")), {}, "/releases?channel=<script>");
  check(odd.answer.status === 200 && !odd.html.includes("channel=<script>") && !/<li [^>]*hidden/.test(odd.html), "a channel that isn't one is All");
  const none = await get(list(one("0.4.5"), one("0.4.4")), {}, "/releases?channel=experimental");
  check(none.html.includes('<p class="none">No other experimental version is listed.</p>'), "a channel with nothing in it says so");
  const csp = answer.headers.get("content-security-policy") || "";
  const nonce = (/script-src 'nonce-([^']+)'/.exec(csp) || [])[1];
  check(csp.startsWith("default-src 'none'") && csp.includes("frame-ancestors 'none'") && csp.includes("form-action 'none'") && csp.includes("base-uri 'none'") && !csp.includes("connect-src"), "nothing on it may run, load or send anything it wasn't given");
  check(!!nonce && (html.match(/<script/g) || []).length === 1 && html.includes(`<script nonce="${nonce}">`), "its one script (the Copy buttons) is the one allowed");
  check(!/fetch\(|XMLHttpRequest|sendBeacon|WebSocket|EventSource|<form|<iframe|<link rel="(?!icon|apple-touch-icon)/.test(html), "and it tells nobody it was read");
  check(answer.headers.get("x-content-type-options") === "nosniff" && answer.headers.get("x-frame-options") === "DENY" && answer.headers.get("referrer-policy") === "strict-origin-when-cross-origin", "never inside another page, and where it leads is told only this origin, never the address");
  const slashed = await get(list(one("0.4.5")), {}, "/releases/");
  check(slashed.answer.status === 200 && slashed.html.includes("<h2>0.4.5</h2>"), "with a slash after it too");
  check(html.includes('<a href="/releases" aria-current="page">Releases</a>') && html.includes('<a href="https://github.com/Xylloz/noobify">GitHub</a>') && html.includes('<a class="btn btn-sm" href="/download">Download</a>'), "noobify.xyz's bar: Home, Releases, GitHub and Download");
  check(!/@import|url\(|<link rel="stylesheet"|fonts\.g/.test(html), "no font or stylesheet from anywhere");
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
  const allowed = "a,article,b,body,button,code,details,div,footer,h1,h2,h3,head,header,html,img,li,link,main,meta,nav,ol,p,script,section,small,span,style,summary,time,title,ul".split(",");
  check(tags(html).split(",").every((t) => allowed.includes(t)) && tags(clean.html).split(",").every((t) => allowed.includes(t)) && (html.match(/<script/g) || []).length === 1 && (html.match(/<img/g) || []).length === 1, "with no tag the list brought: no script or picture of its own");
  check(links(html).filter((l) => l.startsWith(BASE)).join() === [setup("0.5.0"), `${BASE}/v0.5.0/Noobify-0.5.0.zip`, ...["0.4.9", "0.4.6", "0.4.5", "0.4.4", "0.4.3"].map((v) => setup(v))].join(), "and a link only to each version's own files");
  check(html.includes("&#60;script&#62;alert(1)&#60;/script&#62;") && html.includes("&#60;/p&#62;&#60;/article&#62;&#60;a href=&#34;https://evil.example&#34;&#62;free songs&#60;/a&#62;"), "notes read as they were written, escaped");
  check(!html.includes("‮") && !html.includes("\u0000"), "without what hides or turns text around");
  check(!html.includes("a version that isn't one") && !html.includes("nor this") && !html.includes("0.4.7"), "an entry whose version isn't one is left out whole");
  check(!links(html).some((l) => l.includes("evil")), "and nothing leads to what the list named");
  const of = (v) => html.slice(html.indexOf(`<h2>${v}</h2>`), html.indexOf("</article>", html.indexOf(`<h2>${v}</h2>`)));
  check(!of("0.5.0").includes("<time") && !of("0.5.0").includes('class="sha"') && of("0.5.0").includes("No SHA-256 was published for this version.") && !of("0.5.0").includes("virustotal") && !of("0.5.0").includes("badge early"), "a date, a checksum or a mark that isn't one isn't shown (the checksum's absence said)");
  check(!of("0.4.6").includes('class="sha"') && !of("0.4.5").includes("<time"), "nor one with something after it");
  check(!of("0.4.4").includes("notes") && !of("0.4.3").includes("notes") && of("0.4.4").includes(setup("0.4.4")), "notes that aren't text are none; the rest of the entry stands");
}

// The grouped changes, the portable zip and the sizes, as release-manifests.py writes them;
// an older entry with none of them still reads.
{
  const changes = [
    { group: "New", items: [{ name: "Parties", about: "They outlive their host." }, { name: "Bare" }] },
    { group: "Improved", items: [{ name: "Search", about: "Quicker." }] },
    { group: "Fixed", items: [{ name: "Lyrics", about: "In time, under **Sync** and `Ctrl+L`; **<i>no</i>** and `<b>`." }] },
  ];
  const zip = (v) => `${BASE}/v${v}/Noobify-${v}.zip`;
  const { html } = await get(list(one("0.5.0", { changes, zip: zip("0.5.0"), setup_size: 15938355, zip_size: 21495808 }), one("0.5.0-beta.20", { changes, zip: zip("0.5.0-beta.20"), setup_size: 1000 }), one("0.4.5.1")));
  const lead = html.slice(html.indexOf('class="rel lead"'), html.indexOf("</article>"));
  check(lead.includes('<section class="group g-new"><h3>New</h3><ul><li><b>Parties</b>: They outlive their host.</li><li><b>Bare</b></li></ul></section>') && lead.indexOf("g-new") < lead.indexOf("g-improved") && lead.indexOf("g-improved") < lead.indexOf("g-fixed"), "the newest stable one: its changes grouped, New, Improved and Fixed, in order");
  check(lead.includes(`<a class="btn" href="${setup("0.5.0")}"><span class="os">Windows</span>Installer (.exe) <small>15.2 MB</small></a>`) && lead.includes(`<a class="btn btn-ghost" href="${zip("0.5.0")}"><span class="os">Windows</span>Portable (.zip) <small>20.5 MB</small></a>`), "its installer and portable zip, each with its size");
  check(lead.includes("<li><b>Lyrics</b>: In time, under <b>Sync</b> and <code>Ctrl+L</code>; <b>&#60;i&#62;no&#60;/i&#62;</b> and <code>&#60;b&#62;</code>.</li>"), "the changelog's **bold** and `code` marks kept as such, what is inside them still escaped");
  const beta = html.slice(html.indexOf("<h2>0.5.0-beta.20</h2>"));
  check(beta.includes('<details class="more"><summary>What changed (4)</summary>') && beta.includes(`<a href="${zip("0.5.0-beta.20")}">Portable (.zip)</a>`) && beta.includes(`<a href="${setup("0.5.0-beta.20")}">Installer <small>1 KB</small></a>`), "in the timeline: changes folded away with how many, quiet links, a zip the list names");
  const old = html.slice(html.indexOf("<h2>0.4.5.1</h2>"));
  const oldOne = old.slice(0, old.indexOf("</article>"));
  check(oldOne.includes('<p class="notes">What 0.4.5.1 brings.</p>') && !oldOne.includes('details class="more"') && !oldOne.includes(".zip"), "an older entry with no changes: its one line, and no zip it doesn't name");
  const junk = await get(list(one("0.5.0", { changes: [{ group: "<b>Evil</b>", items: [{ name: "x", about: "y" }] }, { group: "New", items: [{ name: "<script>alert(1)</script>", about: "<img src=x onerror=alert(2)>" }, { name: 5 }, null, "x"] }, { group: "New", items: [{ name: "twice" }] }, "odd", null], setup_size: "15938355", zip_size: -1, zip: "https://evil.example/Noobify-0.5.0.zip" })));
  check(!junk.html.includes("Evil") && !junk.html.includes("twice") && junk.html.includes("<li><b>&#60;script&#62;alert(1)&#60;/script&#62;</b>: &#60;img src=x onerror=alert(2)&#62;</li>") && (junk.html.match(/<script/g) || []).length === 1, "changes: only known groups, once each, every word escaped");
  check(!junk.html.includes("<small>15") && !junk.html.includes("evil.example") && !/\.zip"/.test(junk.html), "a size that isn't a number of bytes isn't shown, nor a zip from anywhere else");
  check(zipFrom({ version: "0.5.0" }, setup("0.5.0"), BASE, true) === zip("0.5.0") && zipFrom({ version: "0.5.0" }, setup("0.5.0"), BASE, false) === null && zipFrom({ version: "0.5.0", zip: zip("0.5.0") }, null, BASE, true) === null && zipFrom({ version: "0.5.0", zip: `${zip("0.5.0")}?x` }, setup("0.5.0"), BASE, true) === null && zipFrom({ version: "0.5.0", zip: zip("0.4.9") }, setup("0.5.0"), BASE, true) === null, "zipFrom: only that version's zip, only beside a setup program that checked out");
  const early = await get(list(one("0.6.0-beta.1"), one("0.5.0-beta.20")));
  check(!early.html.includes('class="rel lead"') && early.html.includes("<h2>0.6.0-beta.1</h2>") && !early.html.includes(".zip"), "with no stable version listed, no card up top: every version in the timeline");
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
    check(answer.status === 200 && html.includes("No version is listed yet.") && !html.includes("<article") && answer.headers.get("cache-control") === "public, max-age=60, s-maxage=3600", `releases: ${what} is a page with no versions`);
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
