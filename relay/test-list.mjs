// Shared playlists with no network at all: the relay's handler in this process, its
// KV store and rate limit stood in for, covers answered here. Checks a list kept and
// read back (as JSON, and as its page), one missing or never there, what a list may be
// (its size, how many songs), a listener's own files never kept, what a list says made
// into nothing that runs on its page, and sharing held to the rate limit:
//   node test-list.mjs
import worker from "./src/index.js";
import { MOST_SONGS, KEPT_FOR } from "./src/lists.js";

globalThis.fetch = async () => new Response(JSON.stringify({ thumbnail_url: "https://i.scdn.co/image/abc" }), { status: 200 });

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
}
let left = Infinity;
const env = { PLAYLISTS: new Kv(), SHARES: { limit: async () => ({ success: left-- > 0 }) } };
const site = "https://relay.example";
const ask = (path, init = {}) => worker.fetch(new Request(`${site}${path}`, { ...init, headers: { "CF-Connecting-IP": "203.0.113.9", ...(init.headers || {}) } }), env);
const share = (body) => ask("/api/lists", { method: "POST", body: typeof body === "string" ? body : JSON.stringify(body), headers: { "content-type": "application/json" } });

const songs = [
  { u: "spotify:track:4uLU6hMCjMI75M1A2tKUQC", t: "Let's Groove", a: "Earth, Wind & Fire", d: 339000 },
  { u: "youtube:dQw4w9WgXcQ", t: "Never Gonna Give You Up", a: "Rick Astley" },
  { u: "discogs:9", t: "A record", a: "Someone" },
];

// Kept, and read back.
let id;
{
  const answer = await share({ title: "Friday", tracks: songs });
  check(answer.status === 201, "a list is kept");
  const said = await answer.json();
  id = said.id;
  check(/^[A-Za-z0-9_-]{10}$/.test(id) && said.url === `${site}/l/${id}`, "at a random id of 10, with its link");
  check(env.PLAYLISTS.ttls.get(id) === KEPT_FOR && KEPT_FOR === 31536000, "for a year");
  const read = await ask(`/api/lists/${id}`);
  const list = await read.json();
  check(read.status === 200 && list.title === "Friday" && list.tracks.length === 3, "and read back whole");
  check(list.tracks[0].u === songs[0].u && list.tracks[0].d === 339000, "each song with where it plays from");
  check(list.tracks[2].u === undefined && list.tracks[2].t === "A record", "a song from elsewhere by its name alone");
  const page = await ask(`/l/${id}`, { headers: { accept: "application/json" } });
  check(page.status === 200 && (await page.json()).title === "Friday", "the link asked for JSON gives the list");
  const again = await share({ title: "Friday", tracks: songs });
  check((await again.json()).id !== id, "the same list shared again is another id (noobify reuses its own link)");
}

// Its page.
{
  const answer = await ask(`/l/${id}`);
  const html = await answer.text();
  check(answer.status === 200 && html.includes("<h1>Friday</h1>"), "the link is the list's page");
  check(html.includes("Let&#39;s Groove") && html.includes("Earth, Wind &#38; Fire"), "with its songs");
  check(html.includes(`href="noobify://list?id=${id}"`) && html.includes(`location.href = "noobify://list?id=${id}"`), "opened in noobify, at once on Windows");
  check(html.includes('property="og:title" content="Friday"') && html.includes('property="og:image" content="https://i.scdn.co/image/abc"'), "unfurled with its title and first cover");
  check(html.includes('href="https://relay.example/"') && html.includes('id="missing"'), "and noobify for anyone without it");
  const csp = answer.headers.get("content-security-policy");
  const nonce = csp.match(/'nonce-([^']+)'/)?.[1];
  check(nonce && (html.match(/<script/g) || []).length === 1 && html.includes(`<script nonce="${nonce}">`), "its one script runs by the page's nonce");
}

// Missing.
{
  const none = await ask("/api/lists/AAAAAAAAAA");
  check(none.status === 404, "a list never kept is 404");
  const bad = await ask("/api/lists/../../x");
  check(bad.status === 404, "nor is anything not an id");
  const page = await ask("/l/AAAAAAAAAA");
  check(page.status === 302, "its page goes to what noobify is");
  const got = await ask("/api/lists", { method: "GET" });
  check(got.status === 405, "the lists themselves aren't listed");
}

// What a list may be.
{
  check((await share({ title: "Empty", tracks: [] })).status === 400, "no songs: refused");
  const many = Array.from({ length: MOST_SONGS + 1 }, (_, i) => ({ t: `Song ${i}` }));
  check((await share({ title: "Many", tracks: many })).status === 400, `${MOST_SONGS + 1} songs: refused`);
  check((await share({ title: "Most", tracks: many.slice(0, MOST_SONGS) })).status === 201, `${MOST_SONGS}: kept`);
  const big = JSON.stringify({ title: "Big", tracks: [{ t: "x".repeat(600 * 1024) }] });
  check((await share(big)).status === 413, "more than 512 KB: refused");
  check((await share("not json")).status === 400, "not a list: refused");
  check((await share({ tracks: songs })).status === 400, "no title: refused");
}

// A listener's own files.
{
  const answer = await share({ title: "Mine", tracks: [{ u: "local:C:/Users/me/Music/secret.mp3", t: "Secret demo" }, { u: "file:///C:/x.flac", t: "Other" }, songs[1]] });
  const { id } = await answer.json();
  const text = env.PLAYLISTS.kept.get(id);
  const list = JSON.parse(text);
  check(answer.status === 201 && list.tracks.length === 1 && list.tracks[0].u === songs[1].u, "a file of the listener's own is never kept");
  check(!text.includes("secret") && !text.includes("Secret") && !text.includes("C:/"), "nor its name, nor where it is");
  check((await share({ title: "Only mine", tracks: [{ u: "local:abc", t: "Mine" }] })).status === 400, "a list of nothing else: refused");
}

// What a list says, made harmless.
{
  const evil = '<script>alert(1)</script>"><img src=x onerror=alert(1)>';
  const answer = await share({ title: evil, by: evil, tracks: [{ u: "youtube:dQw4w9WgXcQ\"><x", t: evil, a: evil }, { u: "javascript:alert(1)", t: "x" }] });
  const { id } = await answer.json();
  const html = await (await ask(`/l/${id}`)).text();
  check(!html.includes("<script>alert") && !html.includes("<img src=x") && !html.includes("onerror=alert(1)>"), "nothing a list says runs on its page");
  check(html.includes("&#60;script&#62;alert(1)&#60;/script&#62;"), "it reads as what it said");
  const list = JSON.parse(env.PLAYLISTS.kept.get(id));
  check(list.tracks.every((t) => t.u === undefined), "and a uri that isn't a song's is never kept");
  const hidden = await share({ title: "A\u202eB\u200bC", tracks: [{ t: "D\u0007E" }] });
  const kept = JSON.parse(env.PLAYLISTS.kept.get((await hidden.json()).id));
  check(kept.title === "ABC" && kept.tracks[0].t === "DE", "nor invisible letters");
}

// Held to the rate limit.
{
  left = 0;
  check((await share({ title: "One more", tracks: songs })).status === 429, "sharing too often: asked to wait");
  left = Infinity;
}

console.log(failed ? `${failed} FAILED` : "all ok");
process.exit(failed ? 1 : 0);
