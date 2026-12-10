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

export const LOGO = "https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/noobify.png";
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
      return typeof art === "string" && art.startsWith("https://") ? art : null;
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
  const art = now && now.art && !uri.startsWith("youtube:") ? now.art : uri ? await cover(uri) : LOGO;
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
  // The page's one script runs by this, and nothing else does (see the headers below).
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${escape(title)}${artist ? " · " + escape(artist) : ""} · noobify</title>
<meta name="description" content="${blurb}">
<meta property="og:site_name" content="noobify">
<meta property="og:title" content="${escape(title)}${artist ? " · " + escape(artist) : ""}">
<meta property="og:description" content="${party ? "In a listening party on noobify. Ask to join." : along ? "Listening now on noobify. Ask to listen along." : blurb}">
<meta property="og:image" content="${escape(art)}">
<meta name="theme-color" content="#0d0c12">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="icon" href="${LOGO}" sizes="512x512"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${style(art)}
</style></head><body>
<div class="glow"></div><div class="shade"></div>
<div class="wrap">
<main class="card">
<a class="brand" href="${GET}"><img src="${LOGO}" alt="">noobify</a>
<div class="song">
<div class="art"><img src="${escape(art)}"${uri.startsWith("youtube:") ? ' class="yt"' : ""} alt="" referrerpolicy="no-referrer"></div>
<div>
<div class="eyebrow">${party ? "On noobify" : along ? `<span class="bars" aria-hidden="true"><i></i><i></i><i></i></span>Listening now` : shared ? "Shared from noobify" : "A song on noobify"}</div>
<h1>${escape(title)}</h1>${artist ? `<p class="by">${escape(artist)}</p>` : ""}
</div>
</div>
${shared ? "" : `<p class="other">noobify is a music player for desktop computers (Windows, macOS and Linux). ${party ? "Open this link on one to join the party." : `On this device, the song is on ${service}.`}</p>`}
${open || along ? `<div class="winonly">
${party
    ? `<a class="btn main" data-app href="${escape(along)}">Ask to join the party</a>
<p class="hint">Your friend gets a request in noobify. Once they say yes, you hear what the party plays next, and can queue songs too.</p>`
    : along
    ? `<a class="btn main" data-app href="${escape(along)}">Ask to listen along</a>
<p class="hint">Your friend gets a request in noobify. Once they say yes, you hear what they hear, and either of you can pause, skip or queue the next song.</p>
${open ? `<a class="btn alt" data-app href="${escape(open)}">Just play this song</a>` : ""}`
    : `<a class="btn main" data-app href="${escape(open)}">Play in noobify</a>`}
<div class="missing" id="missing">Nothing opened? noobify may not be on this computer yet. <a href="${escape(download)}">Download it free</a>, open it once, then come back to this page.</div>
</div>` : ""}
${where}
<div class="small">${shared || party ? "" : `<a href="${escape(web)}" rel="noopener">Listen on ${service}</a>`}${along ? "" : `<a href="${escape(download)}"${shared ? "" : ' class="winonly"'}>Get noobify</a>`}</div>
</main>
${newcomer(download)}
<footer>noobify keeps nothing about you or your friend: this page is made from the link alone.</footer>
</div>
<script nonce="${nonce}">
// Not a desktop: the song on the web, not an app this device can't run.
const desktop = ${DESKTOP};
if (!desktop) document.body.classList.add("notwin");
// Opening noobify takes the browser away for a moment (it asks first). Still here
// well after a click: it probably isn't installed, so the download is offered.
const watch = () => {
  let away = false;
  const gone = () => (away = true);
  window.addEventListener("blur", gone, { once: true });
  document.addEventListener("visibilitychange", gone, { once: true });
  setTimeout(() => { if (!away) document.getElementById("missing").classList.add("shown"); }, 1800);
};
for (const link of document.querySelectorAll("[data-app]")) link.addEventListener("click", watch);
${along || !open ? "" : `if (desktop) { watch(); location.href = ${JSON.stringify(open)}; }`}
</script>
</body></html>`;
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
  const whose = named ? `\u201c${named}\u201d, ${host ? `${host}'s listening party` : "a listening party"}` : hosted;
  const title = song ? clean(song.name, 200) : ended ? "This listening party has ended" : none ? "No listening party here right now" : away ? "Its host is away for a moment" : live ? "Picking the next song" : "A listening party";
  const artist = song ? clean(song.artists || "", 200) : "";
  const art = song && song.art && !uri.startsWith("youtube:") && /^https:\/\//.test(song.art) ? song.art : uri ? await cover(uri) : LOGO;
  const eyebrow = song
    ? live.playing
      ? `<span class="bars" aria-hidden="true"><i></i><i></i><i></i></span>Playing now`
      : "Paused"
    : ended
      ? "Party over"
      : named
        ? escape(named) // (the eyebrow is markup: the name in it is text)
        : "Listening party";
  const about = `${whose}${size ? ` \u00b7 ${size} of 10 in it` : ""}`;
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
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${escape(song ? title : whose)}${artist ? " · " + escape(artist) : ""} · noobify</title>
<meta name="description" content="${escape(unfurl)}">
<meta property="og:site_name" content="noobify">
<meta property="og:title" content="${escape(title)}${artist ? " · " + escape(artist) : ""}">
<meta property="og:description" content="${escape(unfurl)}">
<meta property="og:image" content="${escape(art)}">
<meta name="theme-color" content="#0d0c12" media="(prefers-color-scheme: dark)">
<meta name="theme-color" content="#f4f2f9" media="(prefers-color-scheme: light)">
<meta name="color-scheme" content="dark light">
<link rel="icon" href="https://noobify.xyz/favicon.svg" type="image/svg+xml"><link rel="icon" href="${LOGO}" sizes="512x512"><link rel="apple-touch-icon" href="https://noobify.xyz/apple-touch-icon.png">
<style>
${style(art)}
.who{color:var(--dim);font-size:14px;margin:6px 0 0;overflow-wrap:anywhere}
.said{color:var(--dim);font-size:15px;margin:0 0 4px}
@media (prefers-color-scheme: light){
:root{--bg:#f4f2f9;--card:rgba(255,255,255,.8);--line:rgba(24,18,44,.1);--text:#16131f;--dim:#5b5870;--faint:#85829a;--a1:#7a4fe0;--a2:#1f8fd6}
.glow{opacity:.22}
.card,.new{box-shadow:0 24px 60px rgba(40,30,80,.14)}
.art{background:#e4e0ef;box-shadow:0 10px 24px rgba(40,30,80,.18)}
.main{color:#fff;background:linear-gradient(135deg,#7a4fe0,#1670aa)}
.alt{background:rgba(24,18,44,.06)}
.missing{background:rgba(122,79,224,.08);border-color:rgba(122,79,224,.25)}
}
</style></head><body>
<div class="glow"></div><div class="shade"></div>
<div class="wrap">
<main class="card">
<a class="brand" href="${GET}"><img src="${LOGO}" alt="">noobify</a>
<div class="song">
<div class="art"><img src="${escape(art)}"${uri.startsWith("youtube:") ? ' class="yt"' : ""} alt="" referrerpolicy="no-referrer"></div>
<div>
<div class="eyebrow">${eyebrow}</div>
<h1>${escape(title)}</h1>${artist ? `<p class="by">${escape(artist)}</p>` : ""}
${ended || none ? "" : `<p class="who">${escape(about)}</p>`}
</div>
</div>
${ended ? `<p class="said">Ask your friend for a new invite to their next one.</p>` : none ? `<p class="said">It may not have started yet, or its host's noobify is closed. Ask your friend for a new invite.</p>` : `<p class="other">noobify is a music player for desktop computers (Windows, macOS and Linux). Open this link on one to join the party.</p>
<div class="winonly">
<a class="btn main" id="go" data-app href="${escape(along)}">Open noobify</a>
<p class="hint">${hint}</p>
<div class="missing" id="missing">Nothing opened? noobify may not be on this computer yet. <a href="${escape(download)}">Download it free</a>, open it once, then come back to this page.</div>
</div>`}
</main>
${newcomer(download)}
<footer>noobify keeps nothing about you: this page shows the party as it is now, and nothing of your visit is kept.</footer>
</div>
<script nonce="${nonce}">
// Not a desktop: noobify, a desktop app, can't be opened here.
const desktop = ${DESKTOP};
if (!desktop) document.body.classList.add("notwin");
// Opening noobify takes the browser away for a moment (it asks first). Still here
// well after: it probably isn't installed, so the download is offered.
const watch = () => {
  let away = false;
  const gone = () => (away = true);
  window.addEventListener("blur", gone, { once: true });
  document.addEventListener("visibilitychange", gone, { once: true });
  setTimeout(() => { const m = document.getElementById("missing"); if (!away && m) m.classList.add("shown"); }, 1800);
};
for (const link of document.querySelectorAll("[data-app]")) link.addEventListener("click", watch);
// noobify opened at once, to join: only its own link to this party, and only once (the
// address says so from then on, so a reload or coming Back doesn't open it again).
const go = document.getElementById("go");
const href = go ? go.getAttribute("href") : "";
if (${on ? "true" : "false"} && desktop && location.hash !== "#opened" && /^noobify:\\/\\/along\\?d=[A-Za-z0-9_-]{16,40}(&k=[A-Za-z0-9_-]{16,64})?$/.test(href)) {
  history.replaceState(null, "", "#opened");
  watch();
  location.href = href;
}
</script>
</body></html>`;
  // (What the party plays now: never kept.)
  return respond(html, nonce, "no-store");
}

// The pages' looks: dark, with the song's cover glowing behind (`art`).
export const style = (art) => `:root{--bg:#0d0c12;--card:rgba(22,20,30,.78);--line:rgba(255,255,255,.08);--text:#f4f3f8;--dim:#a19fb2;--faint:#6f6d80;--a1:#b48cff;--a2:#6fc8ff}
*{box-sizing:border-box}
html,body{margin:0;min-height:100%}
body{background:var(--bg);color:var(--text);font:16px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;-webkit-font-smoothing:antialiased;overflow-x:hidden}
.glow{position:fixed;inset:-20%;background:url("${escape(art)}") center/cover;filter:blur(70px) saturate(1.4);opacity:.38;transform:scale(1.1);z-index:0}
.shade{position:fixed;inset:0;background:radial-gradient(120% 80% at 50% 0%,transparent,var(--bg) 70%);z-index:0}
.wrap{position:relative;z-index:1;min-height:100vh;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:32px 16px 24px;gap:14px}
.card{width:100%;max-width:440px;background:var(--card);backdrop-filter:blur(24px);-webkit-backdrop-filter:blur(24px);border:1px solid var(--line);border-radius:22px;padding:26px 24px 22px;box-shadow:0 30px 80px rgba(0,0,0,.45)}
.brand{display:flex;align-items:center;gap:9px;min-height:44px;margin:-10px 0;font-weight:700;font-size:15px;letter-spacing:.01em;color:var(--text);text-decoration:none}
.brand img{width:24px;height:24px;border-radius:7px}
.song{display:flex;gap:16px;align-items:center;margin:20px 0 18px}
.art{position:relative;flex:none;width:112px;height:112px;border-radius:14px;overflow:hidden;background:#1f1d2a;box-shadow:0 12px 30px rgba(0,0,0,.4)}
.art img{width:100%;height:100%;object-fit:cover;display:block}
.art img.yt{transform:scale(1.34)}
.eyebrow{display:flex;align-items:center;gap:7px;font-size:13px;font-weight:600;letter-spacing:.06em;text-transform:uppercase;color:var(--a1)}
.bars{display:inline-flex;gap:2px;align-items:flex-end;height:11px}
.bars i{width:3px;background:linear-gradient(var(--a1),var(--a2));border-radius:1px;animation:b 1s ease-in-out infinite}
.bars i:nth-child(2){animation-delay:-.35s}.bars i:nth-child(3){animation-delay:-.7s}
@keyframes b{0%,100%{height:3px}50%{height:11px}}
@media (prefers-reduced-motion:reduce){.bars i{animation:none;height:7px}}
h1{font-size:21px;line-height:1.25;margin:6px 0 2px;overflow-wrap:anywhere}
.by{color:var(--dim);margin:0;overflow-wrap:anywhere}
.btn{display:flex;align-items:center;justify-content:center;gap:9px;width:100%;padding:13px 16px;border-radius:999px;text-decoration:none;font-weight:650;font-size:16px;border:0;cursor:pointer;transition:transform .12s,filter .12s}
.btn:hover{filter:brightness(1.08)}.btn:active{transform:scale(.98)}
.main{background:linear-gradient(135deg,var(--a1),var(--a2));color:#14121c}
.alt{background:rgba(255,255,255,.07);color:var(--text);margin-top:10px}
.hint{color:var(--dim);font-size:14px;text-align:center;margin:10px 4px 0}
.missing{display:none;margin-top:14px;padding:12px 14px;border-radius:14px;background:rgba(180,140,255,.1);border:1px solid rgba(180,140,255,.25);font-size:14px;color:var(--text)}
.missing a{color:var(--a1);font-weight:600}
.missing.shown{display:block}
.label{color:var(--dim);font-size:13px;font-weight:600;letter-spacing:.06em;text-transform:uppercase;margin:16px 0 8px}
.where{display:grid;grid-template-columns:repeat(auto-fill,minmax(112px,1fr));gap:8px}
.svc{display:flex;flex-direction:column;align-items:center;justify-content:center;gap:1px;min-height:52px;padding:8px 10px;white-space:nowrap;border-radius:12px;background:rgba(255,255,255,.07);border:1px solid var(--line);color:var(--text);text-decoration:none;font-weight:600;font-size:14px;transition:filter .12s}
.svc:hover{filter:brightness(1.25)}
.svc.itself{border-color:rgba(180,140,255,.55);background:rgba(180,140,255,.14)}
.find{color:var(--dim);font-weight:500;font-size:13px;line-height:1.3}
.new{width:100%;max-width:440px;background:var(--card);backdrop-filter:blur(24px);-webkit-backdrop-filter:blur(24px);border:1px solid var(--line);border-radius:22px;padding:20px 24px}
.new h2{font-size:16px;margin:0 0 4px}
.new p{color:var(--dim);margin:0 0 14px;font-size:15px}
.new ul{list-style:none;padding:0;margin:0 0 16px;display:grid;gap:7px;font-size:15px}
.new li{display:flex;gap:9px;align-items:baseline}
.new li::before{content:"";flex:none;width:6px;height:6px;border-radius:50%;background:linear-gradient(var(--a1),var(--a2));transform:translateY(-2px)}
.small{display:flex;justify-content:space-between;gap:0 12px;flex-wrap:wrap;margin-top:2px;font-size:14px}
.small a{display:inline-flex;align-items:center;min-height:44px;color:var(--dim)}
.other{display:none;color:var(--dim);font-size:14px;margin:0 0 12px}
.notwin .other{display:block}
.notwin .winonly{display:none}
footer{display:block;color:var(--dim);font-size:13px;text-align:center;max-width:440px}
@media (max-width:440px){.song{flex-direction:column;align-items:flex-start;gap:14px}.where{grid-template-columns:1fr 1fr}.svc:last-child:nth-child(odd){grid-column:1/-1}}`;

// What noobify is, for someone who hasn't got it, and its download.
export const newcomer = (download) => `<section class="new winonly">
<h2>New to noobify?</h2>
<p>A free music player for Windows, macOS and Linux. No account, no ads, nothing about you stored.</p>
<ul>
<li>YouTube, SoundCloud and your Spotify library in one place</li>
<li>Listen along with friends on Discord, in sync</li>
<li>Lyrics, music videos, and songs saved for offline</li>
</ul>
<a class="btn main" href="${escape(download)}">Get noobify</a>
<div class="small"><a href="${GET}#faq">Is it safe to install? Questions answered</a></div>
</section>`;

// A page as the browser is given it, `cache` saying how long it may be kept.
// The page shows pictures from anywhere on https (the song's cover), its own styles and
// its one script (by its `nonce`), and nothing more: nothing put into it can run, load
// or send anything, it is never shown inside another page, and where it leads is never
// told where it came from (its address names the friend's room).
export function respond(html, nonce, cache) {
  const csp = `default-src 'none'; img-src https:; style-src 'unsafe-inline'; script-src 'nonce-${nonce}'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`;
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
