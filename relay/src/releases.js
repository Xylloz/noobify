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
import { GET, escape, respond } from "./page.js";

// The site's own icon.
const ICON = "https://noobify.xyz/favicon.svg";
const SOURCE = "https://github.com/Xylloz/noobify";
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

const STYLE = `:root{--bg:#000;--bg-alt:#08080a;--surface:rgba(255,255,255,.05);--surface-2:rgba(255,255,255,.08);--border:rgba(255,255,255,.11);--border-strong:rgba(255,255,255,.22);--edge:rgba(255,255,255,.09);--text:#f0f0f0;--dim:#a3a3aa;--accent:#ff8a40;--accent-2:#ffca7a;--on-accent:#140b05;--glow:rgba(255,138,64,.26);--glow-2:rgba(255,190,110,.12);--new:#7ee2a8;--fix:#8cc8ff;--chg:#d7b4ff;--mono:ui-monospace,"Cascadia Code","JetBrains Mono",Consolas,monospace;--sans:system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif;color-scheme:dark}
@media (prefers-color-scheme:light){:root{--bg:#f6f5f3;--bg-alt:#eeece9;--surface:rgba(255,255,255,.72);--surface-2:#fff;--border:rgba(20,20,24,.12);--border-strong:rgba(20,20,24,.24);--edge:rgba(255,255,255,.9);--text:#161616;--dim:#55555c;--accent:#b23f0c;--accent-2:#8a5200;--on-accent:#fff;--glow:rgba(230,100,30,.2);--glow-2:rgba(255,200,120,.22);--new:#17713f;--fix:#1d5e9e;--chg:#6b3fb0;color-scheme:light}}
*{box-sizing:border-box}
html,body{margin:0}
body{background:var(--bg);color:var(--text);font:16px/1.6 var(--sans);-webkit-font-smoothing:antialiased;overflow-x:hidden}
body::before{content:"";position:fixed;inset:-20vh -20vw auto;height:70vh;background:radial-gradient(ellipse at 50% 0,var(--glow),transparent 62%),radial-gradient(ellipse at 85% 10%,var(--glow-2),transparent 55%);pointer-events:none;z-index:-1}
a{color:var(--accent-2)}
.wrap{width:100%;max-width:880px;margin:0 auto;padding:0 16px}
.bar{position:sticky;top:0;z-index:5;background:color-mix(in srgb,var(--bg) 78%,transparent);-webkit-backdrop-filter:blur(14px);backdrop-filter:blur(14px);border-bottom:1px solid var(--border)}
.bar-in{display:flex;align-items:center;gap:8px 18px;min-height:60px;flex-wrap:wrap}
.brand{display:inline-flex;align-items:center;gap:9px;min-height:44px;font:600 18px var(--mono);letter-spacing:-.02em;color:var(--text);text-decoration:none}
.brand img{width:26px;height:26px}
.brand b{font-weight:inherit}
.brand b span{color:var(--accent)}
.nav{display:flex;gap:2px 14px;flex-wrap:wrap;margin-right:auto}
.nav a{display:inline-flex;align-items:center;min-height:44px;padding:0 4px;font:500 14px var(--mono);color:var(--dim);text-decoration:none}
.nav a:hover,.nav a[aria-current]{color:var(--text)}
.nav a[aria-current]{text-decoration:underline;text-decoration-color:var(--accent);text-underline-offset:6px;text-decoration-thickness:2px}
.btn{display:inline-flex;align-items:center;justify-content:center;gap:8px;min-height:44px;padding:0 20px;border-radius:999px;font:650 15px var(--mono);text-decoration:none;background:linear-gradient(135deg,var(--accent),var(--accent-2));color:var(--on-accent);box-shadow:0 10px 30px -12px var(--glow);border:0}
.btn:hover{filter:brightness(1.06)}
.btn-sm{min-height:40px;padding:0 16px;font-size:14px}
.btn-ghost{background:var(--surface);color:var(--text);box-shadow:inset 0 0 0 1px var(--border-strong),inset 0 1px 0 var(--edge)}
.btn-ghost:hover{box-shadow:inset 0 0 0 1px var(--accent)}
.btn small{font:500 12px var(--mono);opacity:.8}
.intro{padding:44px 0 26px}
.eyebrow{margin:0 0 8px;font:600 12px var(--mono);letter-spacing:.14em;text-transform:uppercase;color:var(--accent-2)}
h1{font:700 clamp(32px,7vw,48px)/1.08 var(--mono);letter-spacing:-.03em;margin:0 0 12px}
.lede{color:var(--dim);margin:0;max-width:62ch}
.rel{position:relative;background:var(--surface);border:1px solid var(--border);border-radius:14px;padding:18px 20px;box-shadow:inset 0 1px 0 var(--edge)}
.rel h2{font:700 20px/1.3 var(--mono);margin:0;overflow-wrap:anywhere}
.head{display:flex;align-items:center;gap:8px 10px;flex-wrap:wrap}
.badge{font:600 11px var(--mono);letter-spacing:.06em;text-transform:uppercase;color:var(--dim);border:1px solid var(--border-strong);border-radius:999px;padding:2px 9px;white-space:nowrap}
.badge.stable{color:var(--accent-2);border-color:color-mix(in srgb,var(--accent-2) 45%,transparent)}
.badge.early{color:var(--chg);border-color:color-mix(in srgb,var(--chg) 45%,transparent)}
time{color:var(--dim);font-size:14px;margin-left:auto}
.notes{margin:10px 0 0;white-space:pre-wrap;overflow-wrap:anywhere}
.lead{padding:26px 26px 22px;border-color:color-mix(in srgb,var(--accent) 45%,var(--border));background:linear-gradient(160deg,color-mix(in srgb,var(--accent) 9%,transparent),transparent 55%),var(--surface);box-shadow:0 30px 80px -40px var(--glow),inset 0 1px 0 var(--edge);margin:0 0 44px}
.lead h2{font-size:clamp(26px,6vw,34px)}
.lead .notes{font-size:17px;color:var(--text);max-width:68ch}
.lead .badge.stable{background:linear-gradient(135deg,var(--accent),var(--accent-2));color:var(--on-accent);border-color:transparent}
.gets{display:flex;flex-wrap:wrap;gap:10px;margin:20px 0 0}
.quiet{display:flex;flex-wrap:wrap;gap:4px 16px;margin:12px 0 0;font:500 14px var(--mono)}
.quiet a{display:inline-flex;align-items:center;min-height:36px;color:var(--accent-2);text-underline-offset:3px}
.quiet small{color:var(--dim);margin-left:6px}
.groups{display:grid;gap:18px;margin:22px 0 0}
.group h3{display:inline-block;margin:0 0 8px;font:650 12px var(--mono);letter-spacing:.08em;text-transform:uppercase;padding:2px 10px;border-radius:999px;border:1px solid currentColor}
.g-new h3{color:var(--new)}.g-improved h3{color:var(--accent-2)}.g-changed h3{color:var(--chg)}.g-fixed h3{color:var(--fix)}
.group ul{margin:0;padding:0 0 0 18px}
.group li{margin:0 0 7px;overflow-wrap:anywhere}
.group li::marker{color:var(--dim)}
.group b{font-weight:650}
.group li code{font:.9em var(--mono);background:var(--surface-2);border-radius:5px;padding:0 4px}
.more{margin:12px 0 0}
.more>summary,.sha>summary{cursor:pointer;min-height:36px;display:flex;align-items:center;gap:8px;font:500 14px var(--mono);color:var(--dim);border-radius:8px;list-style:none;width:fit-content;max-width:100%}
.more>summary::-webkit-details-marker,.sha>summary::-webkit-details-marker{display:none}
.more>summary::before,.sha>summary::before{content:"";width:0;height:0;border:5px solid transparent;border-left:6px solid currentColor;border-right:0;transition:transform .15s}
.more[open]>summary::before,.sha[open]>summary::before{transform:rotate(90deg)}
.more>summary:hover,.sha>summary:hover{color:var(--text)}
.more .groups{margin-top:10px}
.sha{margin:14px 0 0;font-size:13px}
.lead .sha{margin-top:18px;padding-top:14px;border-top:1px solid var(--border)}
.sha>summary{font-size:13px;flex-wrap:wrap}
.sha>summary code{font:13px var(--mono);color:var(--text);background:var(--surface-2);border:1px solid var(--border);border-radius:999px;padding:2px 10px}
.sha .full{display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin:8px 0 0;padding:10px 12px;background:var(--bg-alt);border:1px solid var(--border);border-radius:10px}
.sha .full code{font:12.5px/1.5 var(--mono);overflow-wrap:anywhere;word-break:break-all;user-select:all;-webkit-user-select:all;flex:1 1 220px}
.sha .full p{flex-basis:100%;margin:2px 0 0;color:var(--dim);font-size:12.5px}
.copy{display:none;font:600 12px var(--mono);color:var(--text);background:var(--surface-2);border:1px solid var(--border-strong);border-radius:999px;padding:5px 12px;min-height:32px;cursor:pointer}
.copy:hover{border-color:var(--accent)}
.js .copy{display:inline-flex;align-items:center}
.gone{color:var(--dim);font-size:14px;margin:14px 0 0}
.hist-head{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;margin:0 0 18px}
.hist-head h2{font:700 22px var(--mono);margin:0}
.filter{display:inline-flex;gap:4px;padding:4px;background:var(--surface);border:1px solid var(--border);border-radius:999px;max-width:100%;overflow-x:auto}
.filter a{display:inline-flex;align-items:center;gap:6px;min-height:36px;padding:0 14px;border-radius:999px;font:600 13px var(--mono);color:var(--dim);text-decoration:none;white-space:nowrap}
.filter a:hover{color:var(--text)}
.filter a[aria-current]{background:var(--surface-2);color:var(--text);box-shadow:inset 0 0 0 1px var(--border-strong)}
.filter small{font-size:11px;opacity:.75}
.timeline{list-style:none;margin:0;padding:0 0 0 22px;position:relative}
.timeline::before{content:"";position:absolute;left:5px;top:8px;bottom:8px;width:2px;background:linear-gradient(var(--border-strong),var(--border) 80%,transparent)}
.timeline>li{position:relative;margin:0 0 14px}
.timeline>li::before{content:"";position:absolute;left:-22px;top:24px;width:12px;height:12px;border-radius:50%;background:var(--bg);border:2px solid var(--accent-2)}
.timeline>li.early::before{border-color:var(--chg)}
.timeline>li[hidden]{display:none}
.none{color:var(--dim)}
.sorry{background:var(--surface);border:1px solid var(--border);border-radius:14px;padding:18px 20px;margin:0 0 40px}
.sorry p{margin:0 0 14px;color:var(--dim)}
footer{border-top:1px solid var(--border);background:var(--bg-alt);margin-top:56px;padding:22px 0 30px}
footer .wrap{display:flex;gap:4px 20px;flex-wrap:wrap;align-items:center}
footer p{margin:0 auto 0 0;color:var(--dim);font-size:14px}
footer a{display:inline-flex;align-items:center;min-height:44px;font:500 14px var(--mono);color:var(--dim)}
:focus-visible{outline:2px solid var(--accent-2);outline-offset:3px;border-radius:6px}
@media (max-width:560px){.lead{padding:20px 16px 18px}.rel{padding:16px}.gets .btn{flex:1 1 100%}.nav{order:3;flex-basis:100%;margin:0}.bar-in{padding:4px 0}time{margin-left:0;flex-basis:100%}}
@media (prefers-reduced-motion:no-preference){.btn{transition:filter .15s,box-shadow .15s}}`;

const short = (sum) => `${sum.slice(0, 8)}…${sum.slice(-8)}`;

// The checksum, short with a Copy button, the whole of it a click away.
const shaOf = (r) =>
  r.sha256
    ? `<details class="sha"><summary>SHA-256 <code>${escape(short(r.sha256))}</code></summary><div class="full"><code>${escape(r.sha256)}</code><button type="button" class="copy" data-copy="${escape(r.sha256)}">Copy SHA-256</button><p>The SHA-256 of ${escape(`Noobify-${r.version}-setup.exe`)}. In PowerShell: <code>Get-FileHash Noobify-${escape(r.version)}-setup.exe</code></p></div></details>`
    : "";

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

// The newest stable version: its downloads up front, everything it brought in full.
const lead = (r) => `<article class="rel lead" aria-label="Latest stable version">
${head(r)}
${r.notes ? `<p class="notes">${escape(r.notes)}</p>` : ""}
${r.url ? `<div class="gets"><a class="btn" href="${escape(r.url)}">Download installer${sizeNote(r.setupSize)}</a>${r.zip ? `<a class="btn btn-ghost" href="${escape(r.zip)}">Portable (.zip)${sizeNote(r.zipSize)}</a>` : ""}</div>` : noLink}
${r.changes.length ? groupsOf(r.changes) : ""}
${shaOf(r)}
</article>`;

// Any other version: in the timeline, its downloads quiet, its changes folded away.
const entry = (r, channel) => `<li class="${r.early ? "early" : "stable"}" data-channel="${r.early ? "experimental" : "stable"}"${channel !== "all" && channel !== (r.early ? "experimental" : "stable") ? " hidden" : ""}><article class="rel">
${head(r)}
${r.notes ? `<p class="notes">${escape(r.notes)}</p>` : ""}
${r.changes.length ? `<details class="more"><summary>What changed (${count(r.changes)})</summary>${groupsOf(r.changes)}</details>` : ""}
${r.url ? `<p class="quiet"><a href="${escape(r.url)}">Installer${sizeNote(r.setupSize)}</a>${r.zip ? `<a href="${escape(r.zip)}">Portable (.zip)${sizeNote(r.zipSize)}</a>` : ""}</p>` : noLink}
${shaOf(r)}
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
<meta name="description" content="Every version of noobify, the free music player for Windows: what each one brought, its installer, its portable zip and their SHA-256.">
<meta name="theme-color" content="#000000">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${STYLE}
</style></head><body>
<header class="bar"><div class="wrap bar-in"><a class="brand" href="${GET}"><img src="${ICON}" alt="" width="26" height="26"><b>noob<span>ify</span></b></a><nav class="nav" aria-label="Site"><a href="${GET}">Home</a><a href="/releases" aria-current="page">Releases</a><a href="${SOURCE}">GitHub</a></nav><a class="btn btn-sm" href="/download">Download</a></div></header>
<main class="wrap">
<div class="intro"><p class="eyebrow">Changelog</p><h1>Releases</h1><p class="lede">Every version of noobify, newest first. noobify keeps itself up to date; these are here to read what changed, or to check a download against its SHA-256.</p></div>
${body}
</main>
<footer><div class="wrap"><p>A free, open-source music player for Windows.</p><a href="${GET}">noobify.xyz</a><a href="/download">Download</a><a href="${SOURCE}">Source code</a><a href="${GET}privacy">Privacy</a></div></footer>
<script nonce="${nonce}">
if (navigator.clipboard) {
  document.documentElement.classList.add("js");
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
  return page(body, 200, "public, max-age=60");
}
