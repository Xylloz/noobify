// "/releases": every version of noobify that is out, newest first, as a page: what each
// brought, when, its setup program and that file's SHA-256. Read from the list noobify
// itself reads its past versions from (releases.json beside the manifests, written by
// release.sh; see `hosted_versions` in src/update.rs), kept a minute.
//
// Nothing in that list is trusted to be what it should: every word of it is shown as
// text (escaped), a version is listed only if it reads as one, a checksum only if it is
// 64 hex digits, a date only if it is one, and a download link only if it is exactly
// where that version's setup program is kept under noobify's downloads (`setupFrom`),
// so the page never sends anyone anywhere else. The page asks the visitor's browser for
// nothing but noobify.xyz's own icon, and tells nobody it was read.
import { clean } from "./clean.js";
import { GET, escape, respond } from "./page.js";

// The site's own icon (not the picture on GitHub the other pages show).
const ICON = "https://noobify.xyz/icon-192.png";
// How many versions the page lists at most, and how much of one's notes.
export const MOST_RELEASES = 100;
const MOST_LINES = 40;

// The list at `url`: its releases, "none" when there is no list (a 404), "unreadable"
// when what is there isn't one, or null when it couldn't be asked for.
async function listAt(url, kept) {
  try {
    const answer = await fetch(url, { headers: { "user-agent": "noobify-relay", accept: "application/json" }, cf: kept });
    if (answer.status === 404) return "none";
    if (!answer.ok) return null;
    const list = await answer.json().catch(() => null);
    return list && typeof list === "object" && Array.isArray(list.releases) ? list.releases : "unreadable";
  } catch {
    return null;
  }
}

// Notes as lines a person can read (see clean.js), their line breaks kept.
const notesOf = (notes) =>
  typeof notes === "string"
    ? notes
        .split(/\r?\n/)
        .slice(0, MOST_LINES)
        .map((line) => clean(line, 500))
        .join("\n")
        .trim()
    : "";

// When a release came out, as its `published_at` says (2026-11-28T12:00:00Z): the day
// for the page's `datetime` and as written out, in UTC. Null for anything else.
const DAY = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
function dayOf(published) {
  if (typeof published !== "string" || !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,9})?Z$/.test(published)) return null;
  const at = new Date(published);
  return Number.isNaN(at.getTime()) ? null : { iso: at.toISOString().slice(0, 10), said: DAY.format(at) };
}

// What the page shows of the list: each entry that names a version, once (the first of
// a version stands), newest first, with only what could be checked of the rest.
export function shown(releases, base, { setupFrom, newer, order }) {
  const seen = new Set();
  const found = [];
  for (const r of Array.isArray(releases) ? releases : []) {
    if (!r || typeof r !== "object" || !order(r.version) || seen.has(r.version)) continue;
    seen.add(r.version);
    found.push({
      version: r.version,
      early: r.prerelease === true,
      // (Null for an address that isn't that version's setup program under `base`.)
      url: setupFrom(r, base),
      sha256: typeof r.sha256 === "string" && /^[0-9a-f]{64}$/i.test(r.sha256) ? r.sha256.toLowerCase() : null,
      day: dayOf(r.published_at),
      notes: notesOf(r.notes),
    });
  }
  // (A stable sort: versions that are neither newer than the other stay as listed.)
  return found.sort((a, b) => (newer(b.version, a.version) ? 1 : newer(a.version, b.version) ? -1 : 0)).slice(0, MOST_RELEASES);
}

const STYLE = `:root{--bg:#000;--surface:rgba(255,255,255,.05);--border:rgba(255,255,255,.11);--text:#f0f0f0;--dim:#a3a3aa;--accent:#ff8a40;--accent-2:#ffca7a;--on-accent:#140b05;--mono:ui-monospace,"Cascadia Code",Consolas,monospace;color-scheme:dark}
*{box-sizing:border-box}
html,body{margin:0}
body{background:var(--bg);color:var(--text);font:16px/1.55 system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif;-webkit-font-smoothing:antialiased}
a{color:var(--accent-2)}
.wrap{max-width:760px;margin:0 auto;padding:20px 16px 40px}
.top{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap}
.brand{display:inline-flex;align-items:center;gap:9px;min-height:44px;font:700 16px var(--mono);color:var(--text);text-decoration:none}
.brand img{width:26px;height:26px;border-radius:7px}
.brand span{color:var(--accent)}
h1{font:700 30px/1.2 var(--mono);margin:26px 0 6px}
.lede{color:var(--dim);margin:0 0 26px}
.rel{background:var(--surface);border:1px solid var(--border);border-radius:14px;padding:18px 20px;margin:0 0 14px}
.head{display:flex;align-items:baseline;gap:10px;flex-wrap:wrap}
h2{font:700 20px/1.3 var(--mono);margin:0;overflow-wrap:anywhere}
.badge{font:600 12px var(--mono);letter-spacing:.04em;text-transform:uppercase;color:var(--accent-2);border:1px solid rgba(255,202,122,.4);border-radius:999px;padding:2px 9px}
time{color:var(--dim);font-size:14px;margin-left:auto}
.notes{margin:10px 0 0;white-space:pre-wrap;overflow-wrap:anywhere}
.sum{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin:14px 0 0;color:var(--dim);font-size:13px}
.sum code{font:13px var(--mono);color:var(--text);overflow-wrap:anywhere;user-select:all;-webkit-user-select:all}
.copy{display:none;font:600 12px var(--mono);color:var(--text);background:none;border:1px solid var(--border);border-radius:999px;padding:4px 10px;cursor:pointer}
.js .copy{display:inline-block}
.btn{display:inline-flex;align-items:center;min-height:44px;padding:0 20px;border-radius:999px;font:600 15px var(--mono);text-decoration:none;background:linear-gradient(135deg,var(--accent),var(--accent-2));color:var(--on-accent)}
.rel .btn{margin-top:14px}
.btn.quiet{background:none;border:1px solid var(--border);color:var(--text)}
.gone{color:var(--dim);font-size:14px;margin:14px 0 0}
.sorry{background:var(--surface);border:1px solid var(--border);border-radius:14px;padding:18px 20px}
.sorry p{margin:0 0 14px;color:var(--dim)}
footer{display:flex;gap:6px 18px;flex-wrap:wrap;margin-top:28px;font-size:14px}
footer a{display:inline-flex;align-items:center;min-height:44px;color:var(--dim)}
:focus-visible{outline:2px solid var(--accent-2);outline-offset:2px}`;

const release = (r) => `<article class="rel">
<div class="head"><h2>${escape(r.version)}</h2>${r.early ? '<span class="badge">Experimental</span>' : ""}${r.day ? `<time datetime="${escape(r.day.iso)}">${escape(r.day.said)}</time>` : ""}</div>
${r.notes ? `<p class="notes">${escape(r.notes)}</p>` : ""}
${r.url ? `<a class="btn" href="${escape(r.url)}">Download ${escape(r.version)} for Windows</a>` : '<p class="gone">This version\'s setup program isn\'t listed where it should be, so there is no link to it.</p>'}
${r.sha256 ? `<p class="sum">SHA-256 <code>${escape(r.sha256)}</code><button type="button" class="copy" data-copy="${escape(r.sha256)}">Copy</button></p>` : ""}
</article>`;

// The page around `body`, answered with `status` and kept as `cache` says.
function page(body, status, cache) {
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Releases · noobify</title>
<meta name="description" content="Every version of noobify, the free music player for Windows: what each one brought, its setup program and its SHA-256.">
<meta name="theme-color" content="#000000">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${STYLE}
</style></head><body>
<div class="wrap">
<header class="top"><a class="brand" href="${GET}"><img src="${ICON}" alt="">noob<span>ify</span></a><a class="btn quiet" href="/download">Download the newest</a></header>
<main>
<h1>Releases</h1>
${body}
</main>
<footer><a href="${GET}">noobify.xyz</a><a href="/download">Download</a><a href="${GET}privacy">Privacy</a></footer>
</div>
<script nonce="${nonce}">
if (navigator.clipboard) {
  document.documentElement.classList.add("js");
  for (const b of document.querySelectorAll("[data-copy]")) b.addEventListener("click", () => navigator.clipboard.writeText(b.dataset.copy).then(() => { b.textContent = "Copied"; setTimeout(() => (b.textContent = "Copy"), 1500); }, () => {}));
}
</script>
</body></html>`;
  const answer = respond(html, nonce, cache);
  const headers = new Headers(answer.headers);
  if (status !== 200) headers.set("retry-after", "60");
  return new Response(html, { status, headers });
}

const sorry = (status, text) => page(`<div class="sorry"><p>${escape(text)}</p><a class="btn" href="/download">Download the newest version</a></div>`, status, "no-store");

// The page. With no list to be had the answer is a 503, with one that doesn't read a
// 502 (neither kept by anyone, so the page is back as soon as the list is); the list
// read, the page is kept a minute, as the list is. `how`: where noobify's downloads are
// (`base`), how long their answers are kept (`kept`), and the relay's own `setupFrom`,
// `newer` and `order`.
export async function releasesPage(request, how) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("GET or HEAD only\n", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  const list = await listAt(`${how.base}/releases.json`, how.kept);
  if (list === null || list === "none") {
    return sorry(503, "The list of noobify's versions can't be reached right now. Try again in a minute.");
  }
  if (list === "unreadable") {
    return sorry(502, "The list of noobify's versions doesn't read right now. Try again in a minute.");
  }
  const releases = shown(list, how.base, how);
  const body = releases.length
    ? `<p class="lede">Every version of noobify, newest first. noobify keeps itself up to date; these are here to read what changed, or to check a setup program against its SHA-256.</p>\n${releases.map(release).join("\n")}`
    : `<p class="lede">No version is listed yet.</p>`;
  return page(body, 200, "public, max-age=60");
}
