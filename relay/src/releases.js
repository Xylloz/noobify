// "/releases": every version of noobify that is out, newest first, as a page: the newest
// stable version up top with its downloads, then every version in a timeline, with what
// each brought, when, its setup program and that file's SHA-256. Read from the list
// noobify itself reads its past versions from (releases.json beside the manifests,
// written by release.sh; see `hosted_versions` in src/update.rs), kept a minute.
//
// Nothing in that list is trusted to be what it should: every word of it is shown as
// text (escaped), a version is listed only if it reads as one, a checksum only if it is
// 64 hex digits, a date only if it is one, a size only if it is a whole number of bytes,
// and a download link only if it is exactly where that version's file is kept under
// noobify's downloads (`setupFrom`, `zipFrom`), so the page never sends anyone anywhere
// else. The page asks the visitor's browser for nothing but noobify.xyz's own icon, and
// tells nobody it was read.
//
// `?channel=stable` or `?channel=experimental` shows only that kind in the timeline, so
// the filter works with no script; with one, the filter changes in place.
import { clean } from "./clean.js";
import { LOGO, escape, respond, shareImage } from "./page.js";
import { SHELL_CSS, bar, boot, foot } from "./shell.js";

// Every version's tag in noobify's source (release.sh tags each one v<version>), and the
// GitHub release beside the newest version, where its macOS and Linux files are.
const TAGS = "https://github.com/Xylloz/noobify/releases/tag/";
const FILES = "https://github.com/Xylloz/noobify-releases/releases/latest";
// VirusTotal's page for a file, by its SHA-256 (checked as 64 hex digits before it is
// put here): a lookup anyone can make, not a scan this page vouches for.
export const VT = "https://www.virustotal.com/gui/file/";
// How many versions the page lists at most, and how much of one's notes.
export const MOST_RELEASES = 100;
const MOST_LINES = 40;
// How much of the grouped changes (releases.json's `changes`) is shown at most.
export const GROUPS = ["New", "Improved", "Changed", "Fixed"];
const MOST_ITEMS = 40;
export const CHANNELS = ["all", "stable", "experimental"];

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

// The grouped changes (see scripts/release-manifests.py): only the known groups, each
// entry a name and its sentence as text, in the order given. Anything else is none.
function changesOf(changes) {
  if (!Array.isArray(changes)) return [];
  const out = [];
  for (const g of changes.slice(0, GROUPS.length * 2)) {
    if (!g || typeof g !== "object" || !GROUPS.includes(g.group) || !Array.isArray(g.items) || out.some((o) => o.group === g.group)) continue;
    const items = g.items
      .slice(0, MOST_ITEMS)
      .filter((i) => i && typeof i === "object" && typeof i.name === "string")
      .map((i) => ({ name: clean(i.name, 80), about: typeof i.about === "string" ? clean(i.about, 600) : "" }))
      .filter((i) => i.name);
    if (items.length) out.push({ group: g.group, items });
  }
  return out;
}

// A file's size in bytes, as releases.json says it: a whole number, or nothing.
const sizeOf = (n) => (Number.isSafeInteger(n) && n > 0 && n < 2 ** 40 ? n : null);
const said = (bytes) => (bytes >= 1048576 ? `${(bytes / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`);

// The portable copy of a version whose setup program checked out: `zip` if it is exactly
// where that version's zip is kept under `base`, or, when `derive`, that place anyway
// (release.sh puts it there beside the setup program). Null otherwise.
export function zipFrom(r, setup, base, derive) {
  if (!setup) return null;
  const wanted = `${base}/v${r.version}/Noobify-${r.version}.zip`;
  if (r.zip === undefined || r.zip === null) return derive ? wanted : null;
  return r.zip === wanted ? wanted : null;
}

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
    // (Null for an address that isn't that version's setup program under `base`.)
    const url = setupFrom(r, base);
    found.push({
      version: r.version,
      early: r.prerelease === true,
      url,
      // (Kept to decide the zip once it is known which version leads the page.)
      zipGiven: r.zip,
      sha256: typeof r.sha256 === "string" && /^[0-9a-f]{64}$/i.test(r.sha256) ? r.sha256.toLowerCase() : null,
      day: dayOf(r.published_at),
      notes: notesOf(r.notes),
      changes: changesOf(r.changes),
      setupSize: url ? sizeOf(r.setup_size) : null,
      zipSize: sizeOf(r.zip_size),
    });
  }
  // (A stable sort: versions that are neither newer than the other stay as listed.)
  const sorted = found.sort((a, b) => (newer(b.version, a.version) ? 1 : newer(a.version, b.version) ? -1 : 0)).slice(0, MOST_RELEASES);
  // The newest stable version leads the page; its zip is where release.sh puts it even
  // when an older list doesn't name it. Any other's only when the list names it.
  const lead = sorted.find((r) => !r.early);
  for (const r of sorted) {
    r.lead = r === lead;
    r.zip = zipFrom({ version: r.version, zip: r.zipGiven }, r.url, base, r.lead);
    if (!r.zip) r.zipSize = null;
    delete r.zipGiven;
  }
  return sorted;
}

// noobify.xyz's own look (Midnight, from brand.js), with this page's own names for a few
// of its tokens.
// noobify.xyz's own look (shell.js: the bar, the seven themes, the buttons), with this
// page's own names for a few of its tokens.
const STYLE = `${SHELL_CSS}
:root{--surface:var(--tile);--surface-2:var(--hover);--new:var(--yes);--fix:var(--no);--chg:var(--catch)}
.wrap{width:min(100% - 32px,1040px);margin:0 auto}
.intro{padding:44px 0 26px}
.eyebrow{margin:0 0 8px;font:600 12px var(--mono);letter-spacing:.14em;text-transform:uppercase;color:var(--accent-ink)}
h1{font:650 clamp(34px,6vw,52px)/1.05 var(--font-display);letter-spacing:-.02em;margin:0 0 12px}
.lede{color:var(--dim);margin:0;max-width:62ch}
.rel{position:relative;min-width:0;background:var(--surface);border:1px solid var(--border);border-radius:var(--r-card);padding:18px 20px}
.rel h2{font:700 20px/1.3 var(--mono);margin:0;overflow-wrap:anywhere}
.head{display:flex;align-items:center;gap:8px 10px;flex-wrap:wrap}
.badge{font:600 11px var(--mono);letter-spacing:.06em;text-transform:uppercase;color:var(--dim);border:1px solid var(--border-strong);border-radius:999px;padding:2px 9px;white-space:nowrap}
.badge.stable{color:var(--accent-2-ink);border-color:color-mix(in srgb,var(--accent-2) 45%,transparent)}
.badge.early{color:var(--chg);border-color:color-mix(in srgb,var(--chg) 45%,transparent)}
time{color:var(--dim);font-size:14px;margin-left:auto}
.notes{margin:10px 0 0;white-space:pre-wrap;overflow-wrap:anywhere}
.lead{padding:28px;border-color:var(--border-strong);box-shadow:inset 0 2px 0 var(--accent);margin:0 0 48px}
.lead h2{font-size:clamp(30px,6vw,40px)}
.lead .notes{font-size:18px;max-width:62ch}
.lead .badge.stable{background:var(--accent);color:var(--on-accent);border-color:transparent}
/* Every file of the newest stable version, side by side: Windows' two from noobify's
   downloads, macOS's and Linux's from the GitHub release. */
.gets{display:grid;grid-template-columns:minmax(0,1fr);gap:8px;margin:22px 0 0}
.gets a{display:grid;align-content:center;gap:2px;min-height:64px;padding:10px 16px;border-radius:var(--r-tile);text-decoration:none;font:600 15px/1.3 var(--font);color:var(--text);background:var(--hover);border:1px solid var(--border-strong);justify-content:start}
.gets a:hover{border-color:var(--accent)}
.gets a.btn:not(.btn-ghost){background:var(--accent);color:var(--on-accent);border-color:var(--accent)}
.gets a.btn:not(.btn-ghost):hover{background:color-mix(in srgb,var(--accent) 86%,#fff)}
.gets .os{font:500 12px var(--mono)}
.gets small{font:500 12px var(--mono)}
/* Where it came from: its tag on GitHub, its SHA-256, VirusTotal's page for it. */
.prov{display:flex;flex-wrap:wrap;align-items:center;gap:4px 18px;margin:16px 0 0;padding-top:12px;border-top:1px solid var(--border);font:500 13px var(--mono)}
.lead .prov{margin-top:20px}
.prov>a{display:inline-flex;align-items:center;min-height:36px;color:var(--accent-2-ink);text-underline-offset:3px}
.prov .none-sum{margin:0;color:var(--dim);min-height:36px;display:inline-flex;align-items:center}
.quiet{display:flex;flex-wrap:wrap;gap:4px 16px;margin:12px 0 0;font:500 14px var(--mono)}
.quiet a{display:inline-flex;align-items:center;min-height:36px;color:var(--accent-2-ink);text-underline-offset:3px}
.quiet small{color:var(--dim);margin-left:6px}
.groups{display:grid;gap:18px;margin:22px 0 0}
.group h3{display:inline-block;margin:0 0 8px;font:650 12px var(--mono);letter-spacing:.08em;text-transform:uppercase;padding:2px 10px;border-radius:999px;border:1px solid currentColor}
.g-new h3{color:var(--new)}.g-improved h3{color:var(--accent-2-ink)}.g-changed h3{color:var(--chg)}.g-fixed h3{color:var(--fix)}
.group ul{margin:0;padding:0 0 0 18px}
.group li{margin:0 0 7px;overflow-wrap:anywhere}
.group li::marker{color:var(--dim)}
.group b{font-weight:650}
.group li code{font:.9em var(--mono);background:var(--surface-2);border-radius:5px;padding:0 4px}
.more{margin:12px 0 0}
.more>summary,.sha>summary{cursor:pointer;min-height:36px;display:flex;align-items:center;gap:8px;font:500 13px var(--mono);color:var(--dim);border-radius:8px;list-style:none;width:fit-content;max-width:100%}
.more>summary::-webkit-details-marker,.sha>summary::-webkit-details-marker{display:none}
.more>summary::before,.sha>summary::before{content:"";width:0;height:0;border:5px solid transparent;border-left:6px solid currentColor;border-right:0;transition:transform .15s}
.more[open]>summary::before,.sha[open]>summary::before{transform:rotate(90deg)}
.more>summary:hover,.sha>summary:hover{color:var(--text)}
.more>summary{font-size:14px}
.more .groups{margin-top:10px}
.sha{font-size:13px}
.sha[open]{flex-basis:100%}
.sha>summary{flex-wrap:wrap}
.sha>summary code{font:13px var(--mono);color:var(--text);background:var(--surface-2);border:1px solid var(--border);border-radius:999px;padding:2px 10px}
.sha .full{display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin:8px 0 4px;padding:10px 12px;background:var(--bg-alt);border:1px solid var(--border);border-radius:10px;font-family:var(--font)}
.sha .full code{font:12.5px/1.5 var(--mono);overflow-wrap:anywhere;word-break:break-all;user-select:all;-webkit-user-select:all;flex:1 1 220px}
.sha .full p{flex-basis:100%;margin:2px 0 0;color:var(--dim);font-size:13px}
.copy{display:none;font:600 12px var(--mono);color:var(--text);background:var(--surface-2);border:1px solid var(--border-strong);border-radius:999px;padding:5px 12px;min-height:32px;cursor:pointer}
.copy:hover{border-color:var(--accent)}
.clip .copy{display:inline-flex;align-items:center}
.gone{color:var(--dim);font-size:14px;margin:14px 0 0}
.hist-head{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;margin:0 0 18px}
.hist-head h2{font:650 26px var(--font-display);margin:0}
.filter{display:inline-flex;gap:4px;padding:4px;background:var(--surface);border:1px solid var(--border);border-radius:999px;max-width:100%;overflow-x:auto}
.filter a{display:inline-flex;align-items:center;gap:6px;min-height:36px;padding:0 14px;border-radius:999px;font:600 13px var(--mono);color:var(--dim);text-decoration:none;white-space:nowrap}
.filter a:hover{color:var(--text)}
.filter a[aria-current]{background:var(--surface-2);color:var(--text);box-shadow:inset 0 0 0 1px var(--border-strong),inset 0 -2px 0 var(--accent)}
.filter small{font-size:11px;color:var(--dim)}
.timeline{list-style:none;margin:0;padding:0 0 0 22px;position:relative}
.timeline::before{content:"";position:absolute;left:5px;top:8px;bottom:8px;width:2px;background:linear-gradient(var(--border-strong),var(--border) 80%,transparent)}
.timeline>li{position:relative;margin:0 0 12px}
.timeline>li::before{content:"";position:absolute;left:-22px;top:24px;width:12px;height:12px;border-radius:50%;background:var(--bg);border:2px solid var(--accent-2)}
.timeline>li.early::before{border-color:var(--chg)}
.timeline>li[hidden]{display:none}
.none{color:var(--dim)}
.sorry{background:var(--surface);border:1px solid var(--border);border-radius:var(--r-card);padding:18px 20px;margin:0 0 40px}
.sorry p{margin:0 0 14px;color:var(--dim)}
main{padding-bottom:56px}
@media (min-width:720px){.gets{grid-template-columns:repeat(4,minmax(0,1fr))}}
@media (min-width:860px){.timeline .rel{display:grid;grid-template-columns:13rem minmax(0,1fr);column-gap:28px}.timeline .rel>*{grid-column:2}.timeline .rel>.head{grid-column:1;grid-row:1/span 9;align-self:start;flex-direction:column;align-items:flex-start}.timeline .rel>.head time{margin-left:0}.timeline .notes{margin-top:0}}
@media (max-width:560px){.lead{padding:20px 16px 18px}.rel{padding:16px}time{margin-left:0;flex-basis:100%}.copy{min-height:44px;padding:0 16px}}
/* A phone: every link and toggle 44 px tall, for a thumb. */
@media (max-width:767px){.prov>a,.prov .none-sum,.quiet a,.filter a,.more>summary,.sha>summary,.copy{min-height:44px}}
@media (prefers-reduced-motion:reduce){.more>summary::before,.sha>summary::before{transition:none}}`;

const short = (sum) => `${sum.slice(0, 8)}…${sum.slice(-8)}`;

// Where a version came from, in one row: its tag in noobify's source on GitHub (every
// version is tagged v<version> there, see release.sh), its SHA-256 (short, the whole of
// it and a Copy a click away), and VirusTotal's page for that checksum: a lookup anyone
// can make, not a scan this page vouches for. A version listed with no checksum says so.
const provOf = (r) => `<div class="prov"><a href="${TAGS}v${escape(r.version)}" rel="noopener">Tag v${escape(r.version)} on GitHub ↗</a>${
  r.sha256
    ? `<details class="sha"><summary>SHA-256 <code>${escape(short(r.sha256))}</code></summary><div class="full"><code>${escape(r.sha256)}</code><button type="button" class="copy" data-copy="${escape(r.sha256)}">Copy SHA-256</button><p>The SHA-256 of ${escape(`Noobify-${r.version}-setup.exe`)}. In PowerShell: <code>Get-FileHash Noobify-${escape(r.version)}-setup.exe</code></p><p>If nobody has sent VirusTotal this file yet, it says so, and you can upload it there yourself. A few engines can flag a new program just for being unsigned: read the whole report.</p></div></details><a href="${VT}${escape(r.sha256)}" rel="noopener">Look it up on VirusTotal ↗</a>`
    : `<p class="none-sum">No SHA-256 was published for this version.</p>`
}</div>`;

// The changelog's own marks in an entry's sentence, on text already escaped (so nothing
// in it can be a tag): **bold** and `code`, nothing else.
export const marked = (escaped) => escaped.replace(/\*\*([^*]+?)\*\*/g, "<b>$1</b>").replace(/`([^`]+?)`/g, "<code>$1</code>");

const groupsOf = (changes) =>
  `<div class="groups">${changes
    .map(
      (g) =>
        `<section class="group g-${escape(g.group.toLowerCase())}"><h3>${escape(g.group)}</h3><ul>${g.items
          .map((i) => `<li><b>${escape(i.name)}</b>${i.about ? `: ${marked(escape(i.about))}` : ""}</li>`)
          .join("")}</ul></section>`,
    )
    .join("")}</div>`;

const count = (changes) => changes.reduce((n, g) => n + g.items.length, 0);
const sizeNote = (n) => (n ? ` <small>${escape(said(n))}</small>` : "");

const head = (r) =>
  `<div class="head"><h2>${escape(r.version)}</h2>${r.lead ? '<span class="badge stable">Latest stable</span>' : r.early ? '<span class="badge early">Experimental</span>' : '<span class="badge">Stable</span>'}${r.day ? `<time datetime="${escape(r.day.iso)}">${escape(r.day.said)}</time>` : ""}</div>`;

const noLink = '<p class="gone">This version\'s setup program isn\'t listed where it should be, so there is no link to it.</p>';

// The newest stable version: every file of it up front, everything it brought in full.
// (macOS's and Linux's are on the GitHub release beside the newest version, not in the
// list this page reads: the link is to that release, said so.)
const lead = (r) => `<article class="rel lead" aria-label="Latest stable version">
${head(r)}
${r.notes ? `<p class="notes">${escape(r.notes)}</p>` : ""}
${r.url ? `<div class="gets"><a class="btn" href="${escape(r.url)}"><span class="os">Windows</span>Installer (.exe)${sizeNote(r.setupSize)}</a>${r.zip ? `<a class="btn btn-ghost" href="${escape(r.zip)}"><span class="os">Windows</span>Portable (.zip)${sizeNote(r.zipSize)}</a>` : ""}<a href="${FILES}"><span class="os">macOS · preview</span>Apple Silicon (.zip) <small>on GitHub ↗</small></a><a href="${FILES}"><span class="os">Linux</span>x86_64 (.tar.gz) <small>on GitHub ↗</small></a></div>` : noLink}
${provOf(r)}
${r.changes.length ? groupsOf(r.changes) : ""}
</article>`;

// Any other version: in the timeline, its downloads quiet, its changes folded away.
const entry = (r, channel) => `<li class="${r.early ? "early" : "stable"}" data-channel="${r.early ? "experimental" : "stable"}"${channel !== "all" && channel !== (r.early ? "experimental" : "stable") ? " hidden" : ""}><article class="rel">
${head(r)}
${r.notes ? `<p class="notes">${escape(r.notes)}</p>` : ""}
${r.changes.length ? `<details class="more"><summary>What changed (${count(r.changes)})</summary>${groupsOf(r.changes)}</details>` : ""}
${r.url ? `<p class="quiet"><a href="${escape(r.url)}">Installer${sizeNote(r.setupSize)}</a>${r.zip ? `<a href="${escape(r.zip)}">Portable (.zip)${sizeNote(r.zipSize)}</a>` : ""}</p>` : noLink}
${provOf(r)}
</article></li>`;

const LABEL = { all: "All", stable: "Stable", experimental: "Experimental" };

function history(rest, channel) {
  if (!rest.length) return "";
  const of = { all: rest.length, stable: rest.filter((r) => !r.early).length, experimental: rest.filter((r) => r.early).length };
  const tabs = CHANNELS.map(
    (c) => `<a href="/releases${c === "all" ? "" : `?channel=${c}`}" data-channel="${c}"${c === channel ? ' aria-current="true"' : ""}>${LABEL[c]} <small>${of[c]}</small></a>`,
  ).join("");
  return `<section aria-labelledby="history">
<div class="hist-head"><h2 id="history">Release history</h2><nav class="filter" aria-label="Show versions">${tabs}</nav></div>
<ol class="timeline">
${rest.map((r) => entry(r, channel)).join("\n")}
</ol>
<p class="none"${of[channel] ? " hidden" : ""}>No other ${channel === "experimental" ? "experimental" : "stable"} version is listed.</p>
</section>`;
}

// The page around `body`, answered with `status` and kept as `cache` says.
function page(body, status, cache) {
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Releases · noobify</title>
<meta name="description" content="Every version of noobify, the free, open-source music player for Windows (with macOS and Linux builds): what each one brought, its installer, its portable zip and their SHA-256.">
<meta property="og:type" content="website">
<meta property="og:site_name" content="noobify">
<meta property="og:url" content="https://noobify.xyz/releases">
<meta property="og:title" content="Releases · noobify">
<meta property="og:description" content="Every version of noobify, what each one brought, and each installer's SHA-256 to check it by.">
${shareImage(LOGO)}
<meta name="twitter:title" content="Releases · noobify">
<meta name="theme-color" content="#000000">
<meta name="color-scheme" content="dark">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${STYLE}
</style>
<script nonce="${nonce}">
${boot}
document.addEventListener("DOMContentLoaded", function () {
if (navigator.clipboard) {
  document.documentElement.classList.add("clip");
  for (const b of document.querySelectorAll("[data-copy]")) b.addEventListener("click", () => navigator.clipboard.writeText(b.dataset.copy).then(() => { b.textContent = "Copied"; setTimeout(() => (b.textContent = "Copy SHA-256"), 1500); }, () => {}));
}
const tabs = document.querySelectorAll(".filter a");
for (const t of tabs) t.addEventListener("click", (e) => {
  if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button) return;
  e.preventDefault();
  const c = t.dataset.channel;
  for (const o of tabs) o === t ? o.setAttribute("aria-current", "true") : o.removeAttribute("aria-current");
  let left = 0;
  for (const li of document.querySelectorAll(".timeline > li")) { li.hidden = c !== "all" && li.dataset.channel !== c; left += li.hidden ? 0 : 1; }
  const none = document.querySelector(".none");
  if (none) { none.hidden = left > 0; none.textContent = "No other " + (c === "experimental" ? "experimental" : "stable") + " version is listed."; }
  history.replaceState(null, "", t.getAttribute("href"));
});
});
</script></head><body>
${bar("releases")}
<main class="wrap">
<div class="intro"><p class="eyebrow">Changelog</p><h1>Releases</h1><p class="lede">Every version of noobify, newest first. noobify keeps itself up to date; these are here to read what changed, or to check a download against its SHA-256.</p></div>
${body}
</main>
${foot()}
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
  const asked = new URL(request.url).searchParams.get("channel");
  const channel = CHANNELS.includes(asked) ? asked : "all";
  const list = await listAt(`${how.base}/releases.json`, how.kept);
  if (list === null || list === "none") {
    return sorry(503, "The list of noobify's versions can't be reached right now. Try again in a minute.");
  }
  if (list === "unreadable") {
    return sorry(502, "The list of noobify's versions doesn't read right now. Try again in a minute.");
  }
  const releases = shown(list, how.base, how);
  const first = releases.find((r) => r.lead);
  const body = releases.length
    ? `${first ? lead(first) : ""}\n${history(
        releases.filter((r) => r !== first),
        channel,
      )}`
    : `<p class="lede">No version is listed yet.</p>`;
  return page(body, 200, "public, max-age=60, s-maxage=3600");
}
