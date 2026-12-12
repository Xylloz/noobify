// Shared stats cards and party recaps with no network at all: the relay's handler in
// this process, its KV store and rate limit stood in for. Checks a card kept and read
// back (as JSON, and as its page at "/c/" or "/r/"), how long it is kept, deleted by its
// token alone and never showing its hash, what a card may say (anything else dropped,
// what is left made into nothing that runs, a song's link only where noobify plays it
// from, covers only from where songs come from), a recap that names nobody but its
// sharer, the page's unfurl and its rules for the browser, its size and the rate limit,
// and a relay with nowhere to keep cards:
//   node test-cards.mjs
import worker from "./src/index.js";
import { MOST_BYTES, TTLS, MIDNIGHT, funnel, coverOf } from "./src/cards.js";

globalThis.fetch = async () => {
  throw new Error("a card's page asks nothing of anywhere");
};

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

class Kv {
  constructor() {
    this.kept = new Map();
    this.ttls = new Map();
  }
  async get(k) {
    return this.kept.has(k) ? this.kept.get(k) : null;
  }
  async put(k, v, opts) {
    this.kept.set(k, v);
    this.ttls.set(k, opts && opts.expirationTtl);
  }
  async delete(k) {
    this.kept.delete(k);
  }
}
let left = Infinity;
const limited = new Set();
const env = { PLAYLISTS: new Kv(), SHARES: { limit: async ({ key }) => ({ success: !limited.has(key) && left-- > 0 }) } };
const site = "https://relay.example";
const ask = (path, init = {}, on = env) => worker.fetch(new Request(`${site}${path}`, { ...init, headers: { "CF-Connecting-IP": "203.0.113.9", ...(init.headers || {}) } }), on);
const share = (body, on = env) => ask("/api/cards", { method: "POST", body: typeof body === "string" ? body : JSON.stringify(body), headers: { "content-type": "application/json" } }, on);
const pageOf = async (path) => {
  const r = await ask(path);
  return [r, r.status === 200 ? await r.text() : ""];
};

const card = {
  title: "This week",
  name: "Alex",
  since: "May 2023",
  figures: { hours: 12.4, plays: 318, streak: 12 },
  rhythm: { hours: [0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 18, 22, 20, 9, 3], who: "Evening Listener", peak: 20 },
  sources: [["Spotify", 70], ["Local files", 30]],
  sound: [["Funk & soul", 46], ["Jazz", 31]],
  styles: ["disco", "boogie"],
  artists: [{ t: "Earth, Wind & Fire", art: "https://i.scdn.co/image/ab67" }, { t: "Chic" }],
  songs: [
    { t: "Let's Groove", a: "Earth, Wind & Fire", u: "spotify:track:4uLU6hMCjMI75M1A2tKUQC", art: "https://i.scdn.co/image/abc" },
    { t: "Le Freak", a: "Chic", u: "local:/home/someone/Music/Chic/Le Freak.flac" },
  ],
  album: { t: "Raise!", a: "Earth, Wind & Fire" },
  repeat: { t: "Let's Groove", a: "Earth, Wind & Fire", u: "spotify:track:4uLU6hMCjMI75M1A2tKUQC", times: 9, day: "Dec 4" },
};

// Kept, and read back.
let id, token;
{
  const answer = await share({ kind: "stats", card });
  check(answer.status === 201, "a stats card is kept");
  const said = await answer.json();
  ({ id } = said);
  token = said.delete_token;
  check(/^[A-Za-z0-9_-]{12}$/.test(id) && said.url === `${site}/c/${id}`, "at a random id of 12, its link under /c/");
  const key = `card:${id}`;
  const now = Date.now() / 1000;
  check(env.PLAYLISTS.ttls.get(key) === 604800 && Math.abs(said.expires_at - (now + 604800)) < 5, "for a week, unless asked otherwise");
  check(/^[A-Za-z0-9_-]{43}$/.test(token), "with a token of 43 random characters to delete it");
  const stored = env.PLAYLISTS.kept.get(key);
  check(!stored.includes(token) && /"delete_hash":"[0-9a-f]{64}"/.test(stored), "the token kept only as its SHA-256");
  check(!/203\.0\.113\.9/.test(stored), "never where it came from");
  const read = await ask(`/api/cards/${id}`);
  const back = await read.json();
  check(read.status === 200 && back.kind === "stats" && back.card.title === "This week" && back.card.figures.plays === 318, "read back");
  check(back.delete_hash === undefined && back.delete_token === undefined && JSON.stringify(back).indexOf("hash") < 0, "never with its token or hash");
  check(read.headers.get("cache-control") === "no-store", "and never cached (a deleted card is gone at once)");
  check(back.card.songs[0].u === card.songs[0].u && back.card.songs[1].u === undefined && !JSON.stringify(back).includes("/home/"), "a song's link only where any noobify plays it: never a file's");
  check(back.card.sources.some(([p]) => p === "Local files"), "local files as a share of listening, by that name alone");
}

// Its page.
{
  const [r, html] = await pageOf(`/c/${id}`);
  check(r.status === 200 && r.headers.get("content-type").startsWith("text/html"), "its page at /c/<id>");
  const csp = r.headers.get("content-security-policy") || "";
  check(/default-src 'none'/.test(csp) && /script-src 'none'/.test(csp) && /frame-ancestors 'none'/.test(csp) && /base-uri 'none'/.test(csp) && /form-action 'none'/.test(csp), "nothing runs on it, nothing frames it");
  const hash = (csp.match(/style-src '(sha256-[^']+)'/) || [])[1];
  const styleBlock = (html.match(/<style>([\s\S]*?)<\/style>/) || [])[1] || "";
  const { styleHashOf, SHARE_PAGE_CACHE_CONTROL } = await import("./src/cards.js");
  check(!!hash && hash === (await styleHashOf(styleBlock)) && !html.includes("<style nonce=") && !/ style=/.test(html), "styled by its own sheet alone (SHA-256 hash, no per-request style nonce)");
  check(SHARE_PAGE_CACHE_CONTROL === "no-store", "C-03: SHARE_PAGE_CACHE_CONTROL stays no-store");
  check(!/<script/i.test(html), "no script at all");
  check(r.headers.get("x-content-type-options") === "nosniff" && r.headers.get("referrer-policy") === "no-referrer", "and no sniffing, no referrer");
  check(html.includes(`<meta property="og:title" content="Alex&#39;s week">`), "its unfurl titled with its sharer's chosen name");
  check(/<meta property="og:description" content="12 hours · 318 plays · Evening Listener · top artist Earth, Wind &#38; Fire\.">/.test(html), "and said in a line");
  check(html.includes(`<meta property="og:image" content="https://i.scdn.co/image/ab67">`), "with a cover for a picture");
  check(html.includes(`<meta name="theme-color" content="#000000">`) && html.includes(`--bg:${MIDNIGHT.bg}`) && html.includes(`--accent:${MIDNIGHT.accent}`), "in Midnight");
  check(html.includes("noobify://play?u&#61;spotify%3Atrack%3A4uLU6hMCjMI75M1A2tKUQC&#38;t&#61;Let&#39;s%20Groove&#38;a&#61;Earth%2C%20Wind%20%26%20Fire"), "a song plays in noobify by its own link");
  check((html.match(/noobify:\/\/play/g) || []).length === 2, "only for songs any noobify plays (the top one, and on repeat)");
  check(html.includes(`href="https://noobify.xyz/">Get noobify</a>`), "its way to noobify: Get noobify");
  check(/unlisted and stops working in 7 days/.test(html), "says it is unlisted and when it stops");
  check(!html.includes("/home/") && !html.includes("Le Freak.flac"), "never a file's name or folder");
  check(!html.includes(token) && !html.includes("delete_hash"), "never its token");
  check(html.includes("Evening Listener") && html.includes("Peak 8 PM") && html.includes(`<span class="nb">70% Spotify</span> · <span class="nb">30% Local files</span>`) && html.includes("Funk &#38; soul"), "its rhythm, where from, its sound");
  // (No cover: the app's placeholder, a person or a note on its own tint, not a bare square.)
  check(!html.includes(`<span class="noart"></span>`), "no cover is never an empty square");
  const chic = html.match(/<li><svg class="noart"[^>]*>(.*?)<\/svg><span>Chic<\/span>/);
  check(!!chic && /<circle/.test(chic[1]) && /class="person"/.test(chic[1]), "an artist without a picture: a person on a circle");
  const freak = html.match(/<li><svg class="noart"[^>]*>(.*?)<\/svg><span class="w"><span class="t">Le Freak/);
  check(!!freak && /class="note"/.test(freak[1]) && /<rect/.test(freak[1]), "a song without a cover: a note on a square");
  check(!/<svg class="noart"[^>]*>[^<]*(Chic|Freak)/.test(html), "the placeholder carries no words of its own");
  check(html.includes("9× on Dec 4"), "and what was on repeat");
  const [, none] = await pageOf(`/r/${id}`);
  check(none === "", "a stats card is no page under /r/");
  const gone = await ask("/c/ABCDEFGHIJKL");
  check(gone.status === 302 && gone.headers.get("location") === "https://noobify.xyz/", "a card not there sends to noobify");
  const odd = await ask("/c/..%2Fetc");
  check(odd.status === 302 || odd.status === 404, "nor does anything not an id");
}

// The funnel, ready to switch to strangers.
{
  check(funnel({}).words === "Get noobify", "Get noobify, until strangers can listen");
  check(funnel({ STRANGERS_URL: "https://noobify.xyz/strangers" }).words === "Listen with strangers", "Listen with strangers, once its page is set");
  check(funnel({ STRANGERS_URL: "javascript:alert(1)" }).href === "https://noobify.xyz/" && funnel({ STRANGERS_URL: "https://evil.example/" }).href === "https://noobify.xyz/", "but only to noobify's own site");
}

// A card says only what it may: everything else dropped, the rest made safe.
{
  const nasty = '"><script>alert(1)</script><img src=x onerror=alert(2)>';
  const answer = await share({
    kind: "stats",
    card: {
      title: "This week",
      name: nasty,
      since: "<b>",
      figures: { hours: -5, plays: 1e12, streak: "12" },
      rhythm: { hours: Array(24).fill(1), who: "<script>", peak: 3 },
      sources: [["C:\\Users\\Alex\\Music", 100], ["Spotify", 200]],
      sound: [["Hacker", 50]],
      artists: [{ t: nasty, art: "javascript:alert(1)" }, { t: "B", art: "https://evil.example/x.png" }, { t: "C", art: "http://i.scdn.co/x" }],
      songs: [
        { t: "x", u: "javascript:alert(1)" },
        { t: "y", u: "youtube:abc\"onmouseover=1" },
        { t: "z", u: "spotify:track:4uLU6hMCjMI75M1A2tKUQC", art: "https://user:pass@i.scdn.co/x" },
      ],
      repeat: { t: "a", times: 9, day: "<i>" },
      friends: ["Sam", "Jo"],
      path: "/home/alex",
    },
  });
  check(answer.status === 201, "a card with odd parts is kept for what it may say");
  const { id: bad } = await answer.json();
  const c = JSON.parse(env.PLAYLISTS.kept.get(`card:${bad}`)).card;
  check(c.friends === undefined && c.path === undefined && c.since === undefined && c.repeat === undefined, "what a card never says is never kept");
  check(c.figures === undefined, "figures out of reason dropped");
  check(c.rhythm === undefined && c.sources === undefined && c.sound === undefined, "words not the app's own dropped (and never a folder)");
  check(c.artists.every((a) => a.art === undefined), "covers only from where songs come from, over https, with no one's password");
  check(c.songs[0].u === undefined && c.songs[1].u === undefined && c.songs[2].u === "spotify:track:4uLU6hMCjMI75M1A2tKUQC" && c.songs[2].art === undefined, "a song's link only where noobify plays it from");
  const [r, html] = await pageOf(`/c/${bad}`);
  check(r.status === 200 && !/<script/i.test(html) && !/<img src=x/i.test(html) && !/javascript:/i.test(html), "and its page runs nothing it says");
  check(!html.includes('"><script') && !html.includes(' onerror='), "its name never leaves an attribute");
  check(html.includes("&#34;&#62;&#60;script&#62;") && !html.includes("evil.example"), "it says the name as written, and sends a browser nowhere it names");
  const long = await share({ kind: "stats", card: { title: "This week", name: "x".repeat(500), songs: [{ t: "y".repeat(5000) }] } });
  const longId = (await long.json()).id;
  const lc = JSON.parse(env.PLAYLISTS.kept.get(`card:${longId}`)).card;
  check(lc.name.length === 40 && lc.songs[0].t.length === 120, "names cut short");
  // With no cover anywhere in it, its link unfurls with the site's share card, large.
  const [, plain] = await pageOf(`/c/${longId}`);
  check(plain.includes('<meta property="og:image" content="https://noobify.xyz/img/v6/og-home.jpg">') && plain.includes('<meta name="twitter:card" content="summary_large_image">') && plain.includes('<meta property="og:image:width" content="1200">') && !plain.includes("icon-512.png"), "a card with no cover unfurls with the site's share card, not the logo");
  for (const [what, body] of [
    ["no kind", { card }],
    ["another kind", { kind: "list", card }],
    ["a made-up title", { kind: "stats", card: { ...card, title: "Hacked" } }],
    ["no card", { kind: "stats" }],
    ["a recap with nothing in it", { kind: "recap", card: { by: "Alex" } }],
    ["no JSON", "not json"],
  ]) {
    const r = await share(body);
    check(r.status === 400, `not kept: ${what}`);
  }
  check((await share({ kind: "stats", card: { ...card, title: "2026 in music" } })).status === 201, "a year's card is one");
}

// Covers: from the songs' own places (and any name under them) alone.
{
  check(["https://i.scdn.co/image/a", "https://mosaic.scdn.co/640/a", "https://i.ytimg.com/vi/a/hq.jpg", "https://yt3.ggpht.com/a", "https://lh3.googleusercontent.com/a", "https://i1.sndcdn.com/a.jpg", "https://e-cdns-images.dzcdn.net/a.jpg"].every((u) => coverOf(u) === u), "a cover from where songs come from");
  check(["https://i.scdn.co.evil.example/x", "https://evilscdn.co/x", "http://i.scdn.co/x", "https://a:b@i.scdn.co/x", "https://i.scdn.co:444/x", "javascript:alert(1)", "data:image/png;base64,AA", `https://i.scdn.co/${"a".repeat(400)}`, 7].every((u) => coverOf(u) === undefined), "and from nowhere else");
}

// How long it is kept: a day, a week, 30 days, and nothing else.
{
  const keptFor = async (ttl) => {
    const r = await share({ kind: "stats", ttl, card });
    const { id: k } = await r.json();
    return env.PLAYLISTS.ttls.get(`card:${k}`);
  };
  check((await keptFor(86400)) === TTLS[0] && (await keptFor(2592000)) === TTLS[2], "for a day or 30 days when asked");
  check((await keptFor(10)) === 86400, "a day at least");
  check((await keptFor(1e9)) === 2592000, "30 days at most");
  check((await keptFor("soon")) === 604800, "a week when it doesn't say");
  const r = await share({ kind: "stats", ttl: 86400, card });
  const { id: day } = await r.json();
  const [, html] = await pageOf(`/c/${day}`);
  check(/stops working in 24 hours/.test(html), "its page says when it stops");
  // Past its time, before Cloudflare forgets it: gone already.
  const k = `card:${day}`;
  const past = JSON.parse(env.PLAYLISTS.kept.get(k));
  past.expires_at = Math.floor(Date.now() / 1000) - 1;
  env.PLAYLISTS.kept.set(k, JSON.stringify(past));
  check((await ask(`/api/cards/${day}`)).status === 404 && (await ask(`/c/${day}`)).status === 302, "and past it, is gone");
}

// Deleted by its token alone.
{
  const wrong = await ask(`/api/cards/${id}`, { method: "DELETE", headers: { "X-Noobify-Delete": "A".repeat(43) } });
  check(wrong.status === 403, "not deleted with another token");
  const none = await ask(`/api/cards/${id}`, { method: "DELETE" });
  check(none.status === 403, "nor with none");
  const huge = await ask(`/api/cards/${id}`, { method: "DELETE", headers: { "X-Noobify-Delete": "A".repeat(5000) } });
  check(huge.status === 403, "nor with one far too long");
  check(env.PLAYLISTS.kept.has(`card:${id}`), "still there");
  const right = await ask(`/api/cards/${id}`, { method: "DELETE", headers: { "X-Noobify-Delete": token } });
  check(right.status === 204 && !env.PLAYLISTS.kept.has(`card:${id}`), "deleted with its own");
  check((await ask(`/api/cards/${id}`)).status === 404 && (await ask(`/c/${id}`)).status === 302, "and gone at once");
  check((await ask(`/api/cards/${id}`, { method: "DELETE", headers: { "X-Noobify-Delete": token } })).status === 404, "deleting it again: not there");
}

// A recap names nobody but its sharer, and them only when they chose to be.
{
  const recap = {
    by: "Alex",
    day: "Fri, Dec 4",
    minutes: 184,
    people: 5,
    plays: 41,
    reactions: 63,
    songs: [{ t: "September", a: "Earth, Wind & Fire", u: "youtube:Gs069dndIYk" }],
    styles: [["disco", 40], ["funk", 30]],
    artists: [["Earth, Wind & Fire", 6]],
    // What a careless app might send: none of it is kept.
    members: ["Sam", "Jo"],
    who: [{ name: "Sam", avatar: "https://cdn.discordapp.com/avatars/1/2.png" }],
    host: "Jo",
    party: "Jo's birthday",
    topReactor: "Sam",
  };
  const r = await share({ kind: "recap", card: recap });
  check(r.status === 201, "a recap is kept");
  const said = await r.json();
  check(said.url === `${site}/r/${said.id}`, "its link under /r/");
  const raw = env.PLAYLISTS.kept.get(`card:${said.id}`);
  check(!/Sam|Jo\b|birthday|discordapp|avatar/.test(raw), "nobody else's name, picture or party name is kept");
  const [p, html] = await pageOf(`/r/${said.id}`);
  check(p.status === 200 && html.includes(`<meta property="og:title" content="Alex&#39;s listening party">`), "its unfurl names its sharer, as they chose");
  check(!/Sam|Jo\b|birthday|discordapp/.test(html), "and nobody else, in its page, title or picture");
  check(/41 songs · 5 listeners · mostly disco/.test(html) && html.includes("<b>3.1</b><span>hours</span>"), "what the night was");
  check(html.includes("noobify://play?u&#61;youtube%3AGs069dndIYk"), "its songs play in noobify");
  const anon = await share({ kind: "recap", card: { ...recap, by: undefined } });
  const [, page] = await pageOf(`/r/${(await anon.json()).id}`);
  check(page.includes(`<meta property="og:title" content="A listening party">`) && !page.includes("Alex"), "unnamed, when they chose not to be");
  const [wrong, none] = await pageOf(`/c/${said.id}`);
  check(none === "" && wrong.status === 302, `a recap is no page under /c/: ${wrong.status}`);
}

// Its size and the rate limit.
{
  const big = await share({ kind: "stats", card: { ...card, pad: "x".repeat(MOST_BYTES) } });
  check(big.status === 413, `nothing over ${MOST_BYTES / 1024} KB`);
  const lying = await ask("/api/cards", { method: "POST", body: JSON.stringify({ kind: "stats", card, pad: "x".repeat(MOST_BYTES) }), headers: { "content-length": "10" } });
  check(lying.status === 413 || lying.status === 400, "whatever its length says");
  left = 1;
  check((await share({ kind: "stats", card })).status === 201, "shared once, within the limit");
  const over = await share({ kind: "stats", card });
  check(over.status === 429, "held to the rate limit");
  left = Infinity;
}

// Where nothing keeps cards.
{
  const r = await share({ kind: "stats", card }, {});
  check(r.status === 503, "no store: says so, keeps nothing");
  const own = { CARDS: new Kv(), PLAYLISTS: new Kv() };
  const k = await share({ kind: "stats", card }, own);
  check(k.status === 201 && own.CARDS.kept.size === 1 && own.PLAYLISTS.kept.size === 0, "a namespace of its own, when there is one");
}

// The rest of the relay is as it was.
{
  const r = await ask("/api/cards", { method: "GET" });
  check(r.status === 404 || r.status === 405, "nothing lists the cards kept");
  const home = await ask("/");
  check(home.status === 200, "the relay's home is as it was");
}

// Audit: the page's rules, said whole.
{
  const [r, html] = await pageOf(`/c/${(await (await share({ kind: "stats", card })).json()).id}`);
  const csp = r.headers.get("content-security-policy") || "";
  const img = (csp.match(/img-src ([^;]*)/) || [])[1] || "";
  check(!/unsafe-inline|unsafe-eval|data:|\*(?!\.)/.test(csp), "no unsafe-inline, no data:, no bare wildcard anywhere in its rules");
  check(img.split(" ").every((h) => /^https:\/\/(\*\.)?[a-z0-9.-]+$/.test(h)), `pictures only from named https hosts: ${img}`);
  check(r.headers.get("x-frame-options") === "DENY" && r.headers.get("x-robots-tag") === "noindex" && r.headers.get("cache-control") === "no-store", "never framed, never indexed, never cached");
  // (Its own logo is drawn in the page: a visitor's address goes nowhere for it.)
  check(!html.includes("raw.githubusercontent.com") && !csp.includes("githubusercontent"), "noobify's logo fetched from no one");
  check(/<a class="brand" href="https:\/\/noobify.xyz\/"><svg/.test(html), "its logo drawn in the page");
}

// Audit: covers only from the hosts songs' covers are on, not anyone's Google storage.
{
  check(coverOf("https://lh3.googleusercontent.com/abc") != null && coverOf("https://yt3.googleusercontent.com/abc") != null, "YouTube Music's and channels' pictures");
  check(coverOf("https://storage.googleusercontent.com/bucket/x.png") == null && coverOf("https://doc-0s-docs.googleusercontent.com/x") == null, "never anyone's Google storage or Docs");
}

// Audit: a lone surrogate in a title is dropped, not a page that fails.
{
  const odd = { ...card, songs: [{ t: "Half \uD800 a pair", a: "Odd \uDC00 one", u: "spotify:track:4uLU6hMCjMI75M1A2tKUQC" }], repeat: { t: "Half \uD83D", a: "x", u: "youtube:Gs069dndIYk", times: 3, day: "Dec 4" } };
  const r = await share({ kind: "stats", card: odd });
  check(r.status === 201, "kept");
  const said = await r.json();
  const [p, html] = await pageOf(`/c/${said.id}`);
  check(p.status === 200 && html.includes("Half  a pair") === false && html.includes("Half a pair"), `its page, the lone half gone (${p.status})`);
  const kept = JSON.parse(await (await ask(`/api/cards/${said.id}`)).text());
  check(!/[\uD800-\uDFFF]/u.test(JSON.stringify(kept)) && JSON.stringify(kept).isWellFormed(), "nothing ill-formed is kept");
}

// Audit: On repeat's Play link carries the artist, not the line under it.
{
  const [, html] = await pageOf(`/c/${(await (await share({ kind: "stats", card })).json()).id}`);
  const link = "noobify://play?u&#61;spotify%3Atrack%3A4uLU6hMCjMI75M1A2tKUQC&#38;t&#61;Let&#39;s%20Groove&#38;a&#61;Earth%2C%20Wind%20%26%20Fire\"";
  check(html.split(link).length - 1 === 2, "the top song's link and on repeat's alike, each ending at its artist");
}

// Audit: one minute is a minute.
{
  const r = await share({ kind: "recap", card: { minutes: 1, plays: 2, people: 2 } });
  const [, html] = await pageOf(`/r/${(await r.json()).id}`);
  check(html.includes("<b>1</b><span>minute</span>") && !html.includes("1</b><span>minutes"), "1 minute");
}

// Audit: a card's kind is its own page, the other's says no page (a redirect, not a failure).
{
  const s = await (await share({ kind: "stats", card })).json();
  const wrong = await ask(`/r/${s.id}`);
  check(wrong.status === 302, `a stats card under /r/ is no page: ${wrong.status}`);
}

// Audit: the rate limit is each address's own.
{
  limited.add("203.0.113.9");
  check((await share({ kind: "stats", card })).status === 429, "the limited address is held");
  const other = await worker.fetch(new Request(`${site}/api/cards`, { method: "POST", body: JSON.stringify({ kind: "stats", card }), headers: { "content-type": "application/json", "CF-Connecting-IP": "198.51.100.7" } }), env);
  check(other.status === 201, "another address is not");
  limited.clear();
}

// Audit: a card and a shared playlist, kept in the same store, never read or delete
// each other, with each one's own token either way.
{
  const s = await (await share({ kind: "stats", card })).json();
  const listAnswer = await ask("/api/lists", { method: "POST", body: JSON.stringify({ title: "Friday", tracks: [{ u: "youtube:dQw4w9WgXcQ", t: "A song", a: "Someone" }] }), headers: { "content-type": "application/json" } });
  check(listAnswer.status === 201, `a shared list is kept beside it: ${listAnswer.status}`);
  const l = await listAnswer.json();
  check(env.PLAYLISTS.kept.has(l.id) && env.PLAYLISTS.kept.has(`card:${s.id}`), "each under its own key");
  // Read across: a card's id is no list, a list's is no card.
  check((await ask(`/api/lists/${s.id}`)).status === 404 && (await ask(`/api/lists/${s.id.slice(0, 10)}`)).status === 404, "a card's id is no list");
  check((await ask(`/api/cards/${l.id}`)).status === 404 && (await ask(`/c/${l.id}`)).status === 302, "a list's id is no card");
  // Delete across, with the other's own token: nothing goes.
  const delList = await ask(`/api/lists/${s.id.slice(0, 10)}`, { method: "DELETE", headers: { "X-Noobify-Delete": s.delete_token } });
  const delCard = await ask(`/api/cards/${l.id}`, { method: "DELETE", headers: { "X-Noobify-Delete": l.delete_token } });
  check(delList.status >= 400 && delCard.status >= 400, `deleting across fails: ${delList.status}, ${delCard.status}`);
  check(env.PLAYLISTS.kept.has(l.id) && env.PLAYLISTS.kept.has(`card:${s.id}`), "and both are still kept");
  check((await ask(`/api/lists/${l.id}`)).status === 200 && (await ask(`/api/cards/${s.id}`)).status === 200, "and both still read");
  // The web artist row: as wide as the artists there are, its faces held to a size.
  const [, html] = await pageOf(`/c/${s.id}`);
  check(html.includes(".artists li{flex:1 1 0;") && /\.artists img\{[^}]*max-width:120px/.test(html), "one or two artists share the row, faces held to a size");
}

// Audit: a body with no length said is read only as far as the most a card may be.
{
  let sent = 0;
  const endless = new ReadableStream({ pull(c) { sent += 4096; c.enqueue(new TextEncoder().encode("x".repeat(4096))); } });
  const asked = worker.fetch(new Request(`${site}/api/cards`, { method: "POST", body: endless, duplex: "half", headers: { "content-type": "application/json", "CF-Connecting-IP": "192.0.2.44" } }), env);
  const r = await Promise.race([asked, new Promise((ok) => setTimeout(() => ok(null), 3000))]);
  check(r !== null && r.status === 413 && sent < MOST_BYTES * 4, `an endless body stops at ${MOST_BYTES / 1024} KB: ${r && r.status}, ${sent} bytes read`);
}

console.log(failed ? `\n${failed} failed` : "\nall ok");
process.exit(failed ? 1 : 0);
