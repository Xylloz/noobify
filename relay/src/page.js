// "/play": the page a song on a noobify listener's Discord status opens. One thing to
// do comes first: ask to listen along while they share, or play the song in noobify.
// Anyone without noobify is shown what it is and gets it in one click; on a phone or
// a tablet (noobify is for desktops: Windows, macOS, Linux), the song on the web is
// offered instead.
//
// "/song": the same page for a song someone shared from noobify's song menu. noobify
// plays it if it is on this PC; otherwise the song is on every service it may be on,
// itself where the link says where it is from, or else a search there by its name.
//
// "/play?d=<door>" alone: a listening party between songs (a friend's Discord status
// says they are in one, with nothing playing just now). Asking to join is all there is.
// At a door whose party is on, the page shows the song it plays now, not the one in the
// link (which may be long over), as the party's own page does.
//
// "/p/<door>?k=<pass>": a party's own page, its invite link. It shows what the party
// plays now, read from its room as the page is made (and so do links to it unfurled in
// a chat), and opens noobify there at once (`noobify://along?d=<door>&k=<pass>`, once:
// a reload doesn't open it again), with a button to open it by hand, and noobify itself
// for anyone without it. The pass, the host's noobify's own, lets the knock straight in
// while the party lets its link in straight; without it, the host is asked.
//
// Nothing about the listener or the friend is kept: the page is made from the link,
// and the party as it is now.

import { clean } from "./clean.js";
import { COVER_DOMAINS, coverOf } from "./cards.js";
import { rootVars } from "./brand.js";
import { SHELL_CSS, bar, boot, foot } from "./shell.js";

export const LOGO = "https://noobify.xyz/icon-512.png";
// The site's share card (site/tools/og-card.mjs), for a page with no cover of its own to
// show. Versioned by its path: a new card is a new name, never written over this one.
export const OG_CARD = "https://noobify.xyz/img/v6/og-home.jpg";
export const OG_CARD_ALT = "The noobify logo and “All your music. One native player.” beside noobify playing a music video in Theater mode, Midnight theme, with the Stage visualizer glowing under it";

// The picture a link to this page unfurls with: its cover, small, as cover art is; or,
// with none (`art` is the logo), the site's card, large.
export const shareImage = (art) =>
  art === LOGO
    ? `<meta property="og:image" content="${OG_CARD}">
<meta property="og:image:type" content="image/jpeg">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="${OG_CARD_ALT}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:image" content="${OG_CARD}">
<meta name="twitter:image:alt" content="${OG_CARD_ALT}">`
    : `<meta property="og:image" content="${escape(art)}">
<meta name="twitter:card" content="summary">`;
const IMG_SRC = ["https://noobify.xyz", ...COVER_DOMAINS.flatMap((d) => [`https://${d}`, `https://*.${d}`])].join(" ");
// What noobify is and how to install it (the download page's README).
export const GET = "https://noobify.xyz/";

const ROOM_ID = /^[A-Za-z0-9_-]{16,40}$/;
const PASS = /^[A-Za-z0-9_-]{16,64}$/;
export const PLAYABLE = /^(youtube:[A-Za-z0-9_-]{6,20}|soundcloud:[0-9A-Za-z:_-]{1,40}|spotify:track:[A-Za-z0-9]{22}|deezer:[0-9]{1,20})$/;

// Whether this browser is on a desktop noobify runs on (Windows, macOS or Linux), as
// script for a page to run: the one check every page that opens "noobify://" makes.
// Phones and tablets are not, whatever they say: Android says Linux too, and an iPad
// asking for the desktop site says it is a Mac (one with a touch screen, which no Mac
// has). Nor is Chrome OS, where noobify doesn't run.
export const DESKTOP = `(function (n) {
  var ua = String(n.userAgent || "");
  if (/Android|iPhone|iPad|iPod|Mobile|Tablet|CrOS/i.test(ua)) return false;
  if (/Macintosh/i.test(ua) && n.maxTouchPoints > 1) return false;
  return /Windows|Macintosh|Linux|X11/i.test(ua);
})(navigator)`;

export const escape = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

// The song on the web, for a friend without noobify, and what that place is called.
function onTheWeb(uri, title, artist) {
  const search = encodeURIComponent(`${artist} ${title}`.trim());
  if (uri.startsWith("youtube:")) return [`https://www.youtube.com/watch?v=${uri.slice(8)}`, "YouTube"];
  if (uri.startsWith("spotify:track:")) return [`https://open.spotify.com/track/${uri.slice(14)}`, "Spotify"];
  if (uri.startsWith("deezer:")) return [`https://www.deezer.com/track/${uri.slice(7)}`, "Deezer"];
  if (uri.startsWith("soundcloud:")) return [`https://soundcloud.com/search/sounds?q=${search}`, "SoundCloud"];
  return [`https://www.youtube.com/results?search_query=${search}`, "YouTube"];
}

// The song on each service a shared song may be on, as [name, link, whether the link
// is the song itself (or a search there by its name)].
export function services(uri, title, artist) {
  const q = encodeURIComponent(`${artist} ${title}`.trim());
  const [web] = onTheWeb(uri, title, artist);
  return [
    uri.startsWith("spotify:track:") ? ["Spotify", web, true] : ["Spotify", `https://open.spotify.com/search/${q}`, false],
    uri.startsWith("youtube:") ? ["YouTube", web, true] : ["YouTube", `https://www.youtube.com/results?search_query=${q}`, false],
    ["SoundCloud", `https://soundcloud.com/search/sounds?q=${q}`, false],
    uri.startsWith("deezer:") ? ["Deezer", web, true] : ["Deezer", `https://www.deezer.com/search/${q}`, false],
    ["Apple Music", `https://music.apple.com/search?term=${q}`, false],
  ];
}

// The song's cover, from where the song is from: asked once a day at most (Cloudflare
// keeps the answer), and never waited on long. The logo when there is none.
export async function cover(uri) {
  if (uri.startsWith("youtube:")) {
    return `https://i.ytimg.com/vi/${uri.slice(8)}/hqdefault.jpg`;
  }
  const ask = async (url, pick) => {
    try {
      const answer = await fetch(url, { cf: { cacheTtl: 86400, cacheEverything: true }, signal: AbortSignal.timeout(2500) });
      if (!answer.ok) return null;
      const art = pick(await answer.json());
      return coverOf(art) || null;
    } catch {
      return null;
    }
  };
  if (uri.startsWith("spotify:track:")) {
    const page = encodeURIComponent(`https://open.spotify.com/track/${uri.slice(14)}`);
    return (await ask(`https://open.spotify.com/oembed?url=${page}`, (v) => v.thumbnail_url)) || LOGO;
  }
  if (uri.startsWith("deezer:")) {
    return (await ask(`https://api.deezer.com/track/${uri.slice(7)}`, (v) => v.album && (v.album.cover_xl || v.album.cover_big))) || LOGO;
  }
  return LOGO;
}

// `live`: the party at the link's door as its room says it is now (see `look` in
// index.js), or null.
export const playPage = (url, live = null) => songPage(url, false, live);
export const sharedPage = (url) => songPage(url, true, null);

// ---- The stage: every song, party and playlist page, one layout ----------------------
// The site's bar, then one card in two: on the left the cover as big as it goes (or,
// with nothing playing or nothing known, an idle mark that reads as idle: flat bars,
// still), with what the relay really knows of it (live, paused, how many are in); on
// the right what this is, the one thing to do, listening in a browser marked Coming,
// and one line for anyone new. On a phone, the two stacked.

// The idle mark: a meter at rest (every bar at its floor, nothing moving), and why.
const idle = (said) => `<div class="rest" aria-hidden="true">${"<i></i>".repeat(24)}</div><p class="rest-say">${said}</p>`;

// The cover, or the idle mark. `yt`: a YouTube picture, whose bars top and bottom are
// cropped away.
export const artOf = (art, yt, rest) =>
  rest
    ? `<div class="art art-rest">${idle(rest)}</div>`
    : `<div class="art"><img src="${escape(art)}"${yt ? ' class="yt"' : ""} alt="" referrerpolicy="no-referrer"></div>`;

// What a pill says the relay knows: on now, paused, how many are in. Never more.
const pill = (kind, text) => `<span class="pill pill-${kind}">${kind === "live" ? '<i aria-hidden="true"></i>' : ""}${text}</span>`;

// Listening in a browser: not out yet, and said so, with nothing to press.
export const WEB = `<p class="web"><span class="web-k">Coming</span><span><b>Listen in your browser.</b> Not out yet: for now, noobify on a computer plays it.</span></p>`;

// For anyone new: one line, three places to go.
export const helper = (download) =>
  `<p class="new">New here? <a href="${escape(download)}">Download noobify free</a><span aria-hidden="true">·</span><a href="https://github.com/Xylloz/noobify">Open source</a><span aria-hidden="true">·</span><a href="${GET}#verify">Check it's safe</a></p>`;

// The page around a stage. `head`: the page's own <meta>s; `css`: its own looks;
// `script`: its code, run once the page is read (after the theme's, see shell.js).
export function stagePage({ title, head, css = "", art, below, side, kept, script, nonce }) {
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${title}</title>
${head}
<meta name="theme-color" content="#000000">
<meta name="color-scheme" content="dark">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="icon" href="${LOGO}" sizes="512x512"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${SHELL_CSS}
${STAGE_CSS}
${css}
</style>
<script nonce="${nonce}">
${boot}
document.addEventListener("DOMContentLoaded", function () {
${script}
});
</script></head><body>
${bar()}
<main class="room">
<article class="stage">
<div class="stage-art">
${art}
${below}
</div>
<div class="stage-side">
${side}
</div>
</article>
<p class="kept">${kept}</p>
</main>
${foot()}
</body></html>`;
}

// Whether this is a desktop, and noobify's own link opened on a click (with the
// download offered when nothing seems to have opened). Each page's script starts so.
export const WATCH = `// Not a desktop: noobify, a desktop app, can't be opened here.
const desktop = ${DESKTOP};
if (!desktop) document.body.classList.add("notwin");
// Opening noobify takes the browser away for a moment (it asks first). Still here
// well after a click: it probably isn't installed, so the download is offered.
const watch = () => {
  let away = false;
  const gone = () => (away = true);
  window.addEventListener("blur", gone, { once: true });
  document.addEventListener("visibilitychange", gone, { once: true });
  setTimeout(() => { const m = document.getElementById("missing"); if (!away && m) m.classList.add("shown"); }, 1800);
};
for (const link of document.querySelectorAll("[data-app]")) link.addEventListener("click", watch);`;

export const missing = (download) => `<div class="missing" id="missing">Nothing opened? noobify may not be on this computer yet. <a href="${escape(download)}">Download it free</a>, open it once, then come back to this page.</div>`;

// `shared`: "/song", a song shared from noobify. Its uri may be missing (a song known
// only by its name, as the catalogue's) or one this page doesn't know: the song is
// then shown by its name, with searches for it, and noobify isn't opened.
async function songPage(url, shared, live) {
  // While the friend shares: their room's door, to ask to listen along (the button is
  // the listener's say: noobify knocks at once, naming the song while it waits; an
  // older one reads only the door).
  const door = shared ? "" : url.searchParams.get("d") || "";
  // The song the party at that door plays now, when it is on.
  const now = !shared && ROOM_ID.test(door) && live && live.here && live.song && live.song.name ? live.song : null;
  const given = now ? now.uri : url.searchParams.get("u") || "";
  const uri = PLAYABLE.test(given) ? given : "";
  // The room's door and no song: the party alone.
  const party = !shared && !given && !now && ROOM_ID.test(door);
  const title = party ? "A listening party" : now ? clean(now.name, 200) : clean(url.searchParams.get("t") || "", 200);
  const artist = party ? "" : now ? clean(now.artists || "", 200) : clean(url.searchParams.get("a") || "", 200);
  if ((!uri && !shared && !party && !now) || !title) {
    return Response.redirect(GET, 302);
  }
  const song = party ? "" : `&t=${encodeURIComponent(title)}&a=${encodeURIComponent(artist)}`;
  const open = uri ? `noobify://play?u=${encodeURIComponent(uri)}${song}` : "";
  const along = ROOM_ID.test(door) ? `noobify://along?d=${door}${song}` : "";
  // (The party's song's own cover, as its room has it, but for a YouTube upload's.)
  const art = now && now.art && !uri.startsWith("youtube:") ? coverOf(now.art) || LOGO : uri ? await cover(uri) : LOGO;
  const [web, service] = onTheWeb(uri, title, artist);
  const where = shared
    ? `<p class="label">Listen on</p>
<div class="where">${services(uri, title, artist)
        .map(([name, link, itself]) => `<a class="svc${itself ? " itself" : ""}" href="${escape(link)}" rel="noopener" title="${itself ? `This song on ${name}` : `Search ${name} for it`}">${name}${itself ? "" : '<span class="find">search</span>'}</a>`)
        .join("")}</div>`
    : "";
  // (Never the setup itself: the landing page first, where it says what noobify is
  // and how to install it, and its Download is.)
  const download = new URL("/", url).href; // the landing page's first screen, not its download heading
  const blurb = party
    ? "Join a listening party on noobify, the free music player for Windows, macOS and Linux."
    : along
    ? "Listen along on noobify, the free music player for Windows, macOS and Linux."
    : shared
      ? "Listen on Spotify, YouTube, SoundCloud, Deezer or Apple Music, or play it on noobify."
      : "Play it on noobify, the free music player for Windows, macOS and Linux.";
  // What the relay itself says of the friend's party: on now (its room's own word), or
  // nothing. A link alone says nothing of what plays now.
  const pills = now ? (live.playing ? pill("live", "Live") : pill("paused", "Paused")) : "";
  const kicker = party ? "On noobify" : along ? "Listening now" : shared ? "Shared from noobify" : "A song on noobify";
  // The page's one script runs by this, and nothing else does (see the headers below).
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  const html = stagePage({
    nonce,
    title: `${escape(title)}${artist ? " · " + escape(artist) : ""} · noobify`,
    head: `<meta name="description" content="${blurb}">
<meta property="og:site_name" content="noobify">
<meta property="og:title" content="${escape(title)}${artist ? " · " + escape(artist) : ""}">
<meta property="og:description" content="${party ? "In a listening party on noobify. Ask to join." : along ? "Listening now on noobify. Ask to listen along." : blurb}">
${shareImage(art)}`,
    art: artOf(art, uri.startsWith("youtube:"), party ? "Between songs" : ""),
    below: pills ? `<div class="pills">${pills}</div>` : "",
    side: `<p class="kicker">${kicker}</p>
<h1>${escape(title)}</h1>${artist ? `<p class="by">${escape(artist)}</p>` : ""}
${shared ? "" : `<p class="other">noobify is a music player for desktop computers (Windows, macOS and Linux). ${party ? "Open this link on one to join the party." : `On this device, the song is on ${service}.`}</p>`}
${open || along ? `<div class="act winonly">
${party
    ? `<a class="btn main" data-app href="${escape(along)}">Ask to join the party</a>
<p class="hint">Your friend gets a request in noobify. Once they say yes, you hear what the party plays next, and can queue songs too.</p>`
    : along
    ? `<a class="btn main" data-app href="${escape(along)}">Ask to listen along</a>
<p class="hint">Your friend gets a request in noobify. Once they say yes, you hear what they hear, and either of you can pause, skip or queue the next song.</p>
${open ? `<a class="btn btn-ghost alt" data-app href="${escape(open)}">Just play this song</a>` : ""}`
    : `<a class="btn main" data-app href="${escape(open)}">Play in noobify</a>`}
${missing(download)}
</div>` : ""}
${where}
${shared || party ? "" : `<p class="small"><a href="${escape(web)}" rel="noopener">Listen on ${service}</a></p>`}
${WEB}
${helper(download)}`,
    kept: "noobify keeps nothing about you or your friend: this page is made from the link alone.",
    script: `${WATCH}
${along || !open ? "" : `if (desktop) { watch(); location.href = ${JSON.stringify(open)}; }`}`,
  });
  // (A party's door: the page says what it plays now, which is never kept.)
  return respond(html, nonce, ROOM_ID.test(door) ? "no-store" : "public, max-age=3600");
}

// "/p/<door>": a party's own page (see the top), its invite link. `live`: the party as
// its room says it is now (see `look` in index.js), or null when it couldn't be asked.
export async function partyPage(url, door, live) {
  if (!ROOM_ID.test(door)) {
    return Response.redirect(GET, 302);
  }
  const k = url.searchParams.get("k") || "";
  const pass = PASS.test(k) ? k : "";
  // noobify's own link to this party, made only of the door and the pass, each checked.
  const along = `noobify://along?d=${door}${pass ? `&k=${pass}` : ""}`;
  const ended = !!(live && live.ended);
  const none = !!(live && !live.party && !live.ended);
  const away = !!(live && live.party && !live.here);
  // On, or not known not to be: noobify is opened at once.
  const on = !live || (live.party && live.here);
  const song = on && live && live.song && live.song.name ? live.song : null;
  const uri = song && PLAYABLE.test(song.uri || "") ? song.uri : "";
  const host = live && typeof live.host === "string" ? clean(live.host, 32) : "";
  // The party's own name, when its host gave it one (cleaned again: see `TITLE`).
  const named = on && live && typeof live.title === "string" ? clean(live.title, 48) : "";
  const size = live && live.here && Number.isInteger(live.size) && live.size > 0 ? Math.min(live.size, 10) : 0;
  const hosted = host ? `${host}'s listening party` : "A listening party";
  const whose = named ? `“${named}”, ${host ? `${host}'s listening party` : "a listening party"}` : hosted;
  // The party, said once: its name (with whose it is under it), else whose it is.
  const heading = ended ? "This listening party has ended" : none ? "No listening party here right now" : named ? `“${named}”` : hosted;
  const under = ended || none ? "" : named ? hosted : "";
  const title = song ? clean(song.name, 200) : ended ? "This listening party has ended" : none ? "No listening party here right now" : away ? "Its host is away for a moment" : live ? "Picking the next song" : "A listening party";
  const artist = song ? clean(song.artists || "", 200) : "";
  const art = song && song.art && !uri.startsWith("youtube:") ? coverOf(song.art) || LOGO : uri ? await cover(uri) : LOGO;
  // What the relay knows, and only that: the song and whether it plays; how many are in.
  const pills = [song ? (live.playing ? pill("live", "Live") : pill("paused", "Paused")) : "", size ? pill("count", `${size} of 10 in it`) : ""].join("");
  // With no song to show: why, at rest.
  const rest = song ? "" : ended ? "Party over" : none ? "Nobody's here" : away ? "Its host is away for a moment" : live ? "Picking the next song" : "What's on shows in noobify";
  // (Never the setup itself: the landing page first, where it says what noobify is
  // and how to install it, and its Download is.)
  const download = new URL("/", url).href; // the landing page's first screen, not its download heading
  const unfurl = ended
    ? "This listening party on noobify has ended."
    : `${whose} on noobify${size ? ` (${size}/10)` : ""}. Open the link to join${song ? " and hear it now" : ""}.`;
  const hint = ended || none
    ? ""
    : pass
      ? "noobify opens and joins the party. If the host asks people first, they get your request."
      : "noobify opens and asks the host to let you in.";
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  const html = stagePage({
    nonce,
    title: `${escape(song ? title : whose)}${artist ? " · " + escape(artist) : ""} · noobify`,
    head: `<meta name="description" content="${escape(unfurl)}">
<meta property="og:site_name" content="noobify">
<meta property="og:title" content="${escape(title)}${artist ? " · " + escape(artist) : ""}">
<meta property="og:description" content="${escape(unfurl)}">
${shareImage(art)}`,
    art: artOf(art, uri.startsWith("youtube:"), rest),
    below: `${pills ? `<div class="pills">${pills}</div>` : ""}${song ? `<p class="now"><span class="now-k">${live.playing ? "Playing now" : "Paused on"}</span><b>${escape(title)}</b>${artist ? `<span class="by">${escape(artist)}</span>` : ""}</p>` : ""}`,
    side: `<p class="kicker">${ended ? "Party over" : none ? "Listening party" : "You're invited"}</p>
<h1>${escape(heading)}</h1>${under ? `<p class="by">${escape(under)}</p>` : ""}
${ended ? `<p class="said">Ask your friend for a new invite to their next one.</p>` : none ? `<p class="said">It may not have started yet, or its host's noobify is closed. Ask your friend for a new invite.</p>` : `<p class="other">noobify is a music player for desktop computers (Windows, macOS and Linux). Open this link on one to join the party.</p>
<div class="act winonly">
<a class="btn main" id="go" data-app href="${escape(along)}">Open in noobify</a>
<p class="hint">${hint}</p>
${missing(download)}
</div>`}
${ended || none ? "" : WEB}
${helper(download)}`,
    kept: "noobify keeps nothing about you: this page shows the party as it is now, and nothing of your visit is kept.",
    script: `${WATCH}
// noobify opened at once, to join: only its own link to this party, and only once (the
// address says so from then on, so a reload or coming Back doesn't open it again).
const go = document.getElementById("go");
const href = go ? go.getAttribute("href") : "";
if (${on ? "true" : "false"} && desktop && location.hash !== "#opened" && /^noobify:\\/\\/along\\?d=[A-Za-z0-9_-]{16,40}(&k=[A-Za-z0-9_-]{16,64})?$/.test(href)) {
  history.replaceState(null, "", "#opened");
  watch();
  location.href = href;
}`,
  });
  // (What the party plays now: never kept.)
  return respond(html, nonce, "no-store");
}

// The stage's looks (see `stagePage`), over the site's (shell.js).
export const STAGE_CSS = `.room{width:min(100% - 32px,1040px);margin:0 auto;padding:48px 0 40px}
.stage{display:grid;grid-template-columns:minmax(0,1fr);gap:28px;padding:20px;border:1px solid var(--border-strong);border-radius:var(--r-card);background:var(--tile-a);box-shadow:inset 0 2px 0 var(--accent)}
.stage-art{min-width:0}
.art{position:relative;aspect-ratio:1;border-radius:var(--r-tile);overflow:hidden;background:var(--bg-alt);box-shadow:0 0 0 1px var(--border)}
.art img{width:100%;height:100%;object-fit:cover;display:block}
.art img.yt{transform:scale(1.34)}
.art-rest{display:grid;place-content:center;justify-items:center;gap:16px;padding:24px}
@media (max-width:719px){.art-rest{aspect-ratio:16/9}}
.rest{display:flex;align-items:flex-end;gap:4px;height:64px}
.rest i{width:6px;height:4px;border-radius:1px;background:var(--border-strong)}
.rest-say{margin:0;font:500 14px var(--mono);color:var(--dim);text-align:center}
.pills{display:flex;flex-wrap:wrap;gap:6px;margin-top:12px}
.pill{display:inline-flex;align-items:center;gap:7px;min-height:28px;padding:0 11px;border-radius:14px;font:600 12px var(--mono);letter-spacing:.04em;text-transform:uppercase;color:var(--text);background:var(--hover);border:1px solid var(--border-strong)}
.pill-live{color:var(--on-accent);background:var(--accent);border-color:var(--accent)}
.pill-live i{width:7px;height:7px;border-radius:50%;background:currentColor;animation:pulse 1.6s ease-in-out infinite}
@keyframes pulse{50%{opacity:.25}}
@media (prefers-reduced-motion:reduce){.pill-live i{animation:none}}
.pill-count{text-transform:none;letter-spacing:0}
.now{display:grid;gap:1px;margin:12px 0 0;overflow-wrap:anywhere}
.now-k{font:500 12px var(--mono);color:var(--dim)}
.now b{font:600 17px/1.35 var(--font-display)}
.now .by{font-size:15px;line-height:1.5;margin-top:2px}
.stage-side{display:flex;flex-direction:column;gap:14px;min-width:0}
.kicker{margin:0;font:600 12px/1.4 var(--mono);letter-spacing:.08em;text-transform:uppercase;color:var(--accent-ink)}
h1{margin:-6px 0 0;font:650 clamp(26px,4vw,38px)/1.12 var(--font-display);letter-spacing:-.015em;overflow-wrap:anywhere}
.by{margin:-8px 0 0;color:var(--dim);overflow-wrap:anywhere}
.said,.other{margin:0;color:var(--dim)}
.other{display:none}
.notwin .other{display:block}
.notwin .winonly{display:none}
.act{display:grid;gap:10px}
.act .btn{width:100%}
.hint{margin:0;color:var(--dim);font-size:14px}
.missing{display:none;padding:12px 14px;border-radius:var(--r-tile);background:var(--hover);border:1px solid var(--border-strong);font-size:14px}
.missing a{font-weight:600}
.missing.shown{display:block}
.label{margin:0;color:var(--dim);font:600 12px/1.4 var(--mono);letter-spacing:.08em;text-transform:uppercase}
.where{display:grid;grid-template-columns:repeat(auto-fill,minmax(112px,1fr));gap:8px;margin-top:-6px}
.svc{display:flex;flex-direction:column;align-items:center;justify-content:center;gap:1px;min-height:52px;padding:8px 10px;white-space:nowrap;border-radius:var(--r-tile);background:var(--hover);border:1px solid var(--border-strong);color:var(--text);text-decoration:none;font-weight:600;font-size:14px}
.svc:hover{border-color:var(--accent)}
.svc.itself{border-color:var(--accent);box-shadow:inset 0 0 0 1px var(--accent)}
.find{color:var(--dim);font-weight:500;font-size:13px;line-height:1.3}
.small{margin:0;font-size:14px}
.small a{display:inline-flex;align-items:center;min-height:44px;color:var(--dim)}
.web{display:flex;gap:12px;align-items:baseline;margin:0;padding:12px 14px;border:1px dashed var(--border-strong);border-radius:var(--r-tile);font-size:14px;color:var(--dim)}
.web b{color:var(--text);font-weight:600}
.web-k{flex:none;font:600 11px var(--mono);letter-spacing:.06em;text-transform:uppercase;color:var(--catch);border:1px solid currentColor;border-radius:999px;padding:1px 8px}
.new{display:flex;flex-wrap:wrap;align-items:center;gap:0 8px;margin:auto 0 0;padding-top:14px;border-top:1px solid var(--border);font-size:14px;color:var(--dim)}
.new a{display:inline-flex;align-items:center;min-height:40px;color:var(--accent-2-ink)}
@media (max-width:719px){.new{gap:0 16px}.new>span[aria-hidden]{display:none}}
.kept{margin:16px auto 0;max-width:46em;text-align:center;color:var(--dim);font-size:13px}
@media (min-width:760px){.stage{grid-template-columns:minmax(0,5fr) minmax(0,6fr);gap:40px;padding:28px}.stage-side{padding:8px 0 0}}
@media (max-width:440px){.room{padding-top:20px}.stage{padding:14px}.where{grid-template-columns:1fr 1fr}.svc:last-child:nth-child(odd){grid-column:1/-1}.new a{min-height:44px}}`;

// The Discord connection's look (discord.js): noobify.xyz's own (Midnight, from
// brand.js, written into the page so it needs nothing from the site), with the theme's
// two accents glowing behind. The page is a card, as a tile is in the app.
export const style = (art) => `${rootVars()}
*{box-sizing:border-box}
html,body{margin:0;min-height:100%}
body{background:var(--bg);color:var(--text);font:16px/1.5 var(--font);-webkit-font-smoothing:antialiased;overflow-x:hidden}
.glow{position:fixed;inset:-20%;${art ? `background:url("${escape(art)}") center/cover;filter:blur(80px) saturate(1.3);opacity:.34;transform:scale(1.1)` : "background:radial-gradient(40% 35% at 30% 25%,var(--glow),transparent),radial-gradient(40% 35% at 72% 70%,var(--glow-2),transparent)"};z-index:0}
.shade{position:fixed;inset:0;background:radial-gradient(120% 80% at 50% 0%,transparent,var(--bg) 72%);z-index:0}
.wrap{position:relative;z-index:1;min-height:100vh;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:32px 16px 24px;gap:14px}
.card,.new{width:100%;max-width:440px;background:color-mix(in srgb,var(--bg) 90%,transparent);backdrop-filter:blur(24px);-webkit-backdrop-filter:blur(24px);border:1px solid var(--border-strong);border-radius:var(--r-card);box-shadow:0 30px 80px -20px rgba(0,0,0,.8)}
.card{padding:26px 24px 22px}
.brand{display:flex;align-items:center;gap:9px;min-height:44px;margin:-10px 0;font-weight:600;font-size:15px;color:var(--text);text-decoration:none}
.brand img{width:24px;height:24px;border-radius:7px}
.song{display:flex;gap:16px;align-items:center;margin:20px 0 18px}
.art{position:relative;flex:none;width:112px;height:112px;border-radius:var(--r-tile);overflow:hidden;background:var(--hover);box-shadow:0 0 0 1px var(--border-strong),0 10px 22px -12px rgba(0,0,0,.6)}
.art img{width:100%;height:100%;object-fit:cover;display:block}
.art img.yt{transform:scale(1.34)}
.eyebrow{display:flex;align-items:center;gap:8px;font:600 12px/1.4 var(--mono);letter-spacing:.08em;text-transform:uppercase;color:var(--accent-ink)}
.bars{display:inline-flex;gap:2px;align-items:flex-end;height:11px}
.bars i{width:3px;background:var(--accent);border-radius:1px;animation:b 1s ease-in-out infinite}
.bars i:nth-child(2){animation-delay:-.35s}.bars i:nth-child(3){animation-delay:-.7s}
@keyframes b{0%,100%{height:3px}50%{height:11px}}
@media (prefers-reduced-motion:reduce){.bars i{animation:none;height:7px}}
h1{font:650 21px/1.25 var(--font-display);letter-spacing:-.01em;margin:6px 0 2px;overflow-wrap:anywhere}
.by{color:var(--dim);margin:0;overflow-wrap:anywhere}
.btn{display:flex;align-items:center;justify-content:center;gap:9px;width:100%;min-height:48px;padding:12px 16px;border-radius:var(--r-chip);text-decoration:none;font-weight:650;font-size:16px;border:1px solid transparent;cursor:pointer;transition:background-color .12s,border-color .12s}
.main{background:var(--accent);color:var(--on-accent)}
.main:hover{background:color-mix(in srgb,var(--accent) 86%,#fff)}
.alt{background:var(--hover);color:var(--text);border-color:var(--border-strong);margin-top:10px}
.alt:hover{border-color:var(--accent)}
.hint{color:var(--dim);font-size:14px;text-align:center;margin:10px 4px 0}
.missing{display:none;margin-top:14px;padding:12px 14px;border-radius:var(--r-tile);background:var(--hover);border:1px solid var(--border-strong);font-size:14px;color:var(--text)}
.missing a{color:var(--accent-2-ink);font-weight:600}
.missing.shown{display:block}
.label{color:var(--dim);font:600 12px/1.4 var(--mono);letter-spacing:.08em;text-transform:uppercase;margin:16px 0 8px}
.where{display:grid;grid-template-columns:repeat(auto-fill,minmax(112px,1fr));gap:8px}
.svc{display:flex;flex-direction:column;align-items:center;justify-content:center;gap:1px;min-height:52px;padding:8px 10px;white-space:nowrap;border-radius:var(--r-tile);background:var(--hover);border:1px solid var(--border-strong);color:var(--text);text-decoration:none;font-weight:600;font-size:14px;transition:border-color .12s}
.svc:hover{border-color:var(--accent)}
.svc.itself{border-color:var(--accent);box-shadow:inset 0 0 0 1px var(--accent)}
.find{color:var(--dim);font-weight:500;font-size:13px;line-height:1.3}
.new{padding:20px 24px}
.new h2{font:650 16px/1.3 var(--font-display);margin:0 0 4px}
.new p{color:var(--dim);margin:0 0 14px;font-size:15px}
.new ul{list-style:none;padding:0;margin:0 0 16px;display:grid;gap:7px;font-size:15px}
.new li{display:flex;gap:9px;align-items:baseline}
.new li::before{content:"";flex:none;width:6px;height:6px;border-radius:1px;background:var(--accent);transform:translateY(-2px)}
.small{display:flex;justify-content:space-between;gap:0 12px;flex-wrap:wrap;margin-top:2px;font-size:14px}
.small a{display:inline-flex;align-items:center;min-height:44px;color:var(--dim)}
.small a:hover{color:var(--text)}
.other{display:none;color:var(--dim);font-size:14px;margin:0 0 12px}
.notwin .other{display:block}
.notwin .winonly{display:none}
:focus-visible{outline:2px solid var(--accent-2);outline-offset:2px;border-radius:var(--r-ctl)}
footer{display:block;color:var(--dim);font-size:13px;text-align:center;max-width:440px;padding:6px 12px;border-radius:var(--r-chip);background:color-mix(in srgb,var(--bg) 88%,transparent)}
@media (max-width:440px){.song{flex-direction:column;align-items:flex-start;gap:14px}.where{grid-template-columns:1fr 1fr}.svc:last-child:nth-child(odd){grid-column:1/-1}}`;

// A page as the browser is given it, `cache` saying how long it may be kept.
// The page shows pictures from anywhere on https (the song's cover), its own styles and
// its one script (by its `nonce`), and nothing more: nothing put into it can run, load
// or send anything, it is never shown inside another page, and where it leads is never
// told where it came from (its address names the friend's room).
export function respond(html, nonce, cache, styleHash = null) {
  const styleSrc = styleHash ? `'${styleHash}'` : "'unsafe-inline'";
  const csp = `default-src 'none'; img-src ${IMG_SRC}; style-src ${styleSrc}; script-src 'nonce-${nonce}'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`;
  return new Response(html, {
    headers: {
      "content-type": "text/html; charset=utf-8",
      "cache-control": cache,
      "content-security-policy": csp,
      "x-content-type-options": "nosniff",
      "x-frame-options": "DENY",
      "referrer-policy": "no-referrer",
    },
  });
}
