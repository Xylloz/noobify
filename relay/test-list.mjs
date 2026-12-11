// Shared playlists with no network at all: the relay's handler in this process, its
// KV store and rate limit stood in for, covers answered here. Checks a list kept and
// read back (as JSON, and as its page), one missing or never there, what a list may be
// (its size, how many songs), a listener's own files never kept, what a list says made
// into nothing that runs on its page, how long it is kept (only the four times there
// are), deleted by its token alone and never showing its hash, and sharing held to the
// rate limit:
//   node test-list.mjs
import worker from "./src/index.js";
import { MOST_SONGS, TTLS } from "./src/lists.js";
import { DEVICES, visit } from "./fake-browser.mjs";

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
  async delete(k) {
    this.kept.delete(k);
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
  const now = Date.now() / 1000;
  check(env.PLAYLISTS.ttls.get(id) === 86400 && Math.abs(said.expires_at - (now + 86400)) < 5, "for a day, unless asked otherwise");
  check(/^[A-Za-z0-9_-]{32}$/.test(said.delete_token), "with a token of 32 to delete it");
  const stored = env.PLAYLISTS.kept.get(id);
  check(!stored.includes(said.delete_token) && /"delete_hash":"[0-9a-f]{64}"/.test(stored), "kept only as its SHA-256");
  const read = await ask(`/api/lists/${id}`);
  const list = await read.json();
  check(read.status === 200 && list.title === "Friday" && list.tracks.length === 3, "and read back whole");
  check(list.delete_hash === undefined && list.delete_token === undefined && Number.isInteger(list.expires_at), "never with its token or hash, with when it stops");
  check(read.headers.get("cache-control") === "no-store", "and never kept by a cache (a deleted list is gone at once)");
  check(list.tracks[0].u === songs[0].u && list.tracks[0].d === 339000, "each song with where it plays from");
  check(list.tracks[2].u === undefined && list.tracks[2].t === "A record", "a song from elsewhere by its name alone");
  const page = await ask(`/l/${id}`, { headers: { accept: "application/json" } });
  const asJson = await page.json();
  check(page.status === 200 && asJson.title === "Friday" && asJson.delete_hash === undefined, "the link asked for JSON gives the list, without its hash");
  const again = await share({ title: "Friday", tracks: songs });
  check((await again.json()).id !== id, "the same list shared again is another id (noobify reuses its own link)");
}

// Its page.
{
  const answer = await ask(`/l/${id}`);
  const html = await answer.text();
  check(answer.status === 200 && html.includes("<h1>Friday</h1>"), "the link is the list's page");
  check(!/[0-9a-f]{64}/.test(html), "which never shows its hash");
  check(/stops working in (23|24) hours/.test(html), "and says when it stops working");
  check(html.includes("Let&#39;s Groove") && html.includes("Earth, Wind &#38; Fire"), "with its songs");
  check(html.includes(`href="noobify://list?id=${id}"`) && html.includes(`location.href = "noobify://list?id=${id}"`), "opened in noobify, at once on a desktop");
  // Every desktop noobify runs on gets its button and the list opened; no phone or tablet does.
  for (const device of DEVICES) {
    const got = visit(html, device);
    check(got.blocked === !device.desktop && got.opened === (device.desktop ? `noobify://list?id=${id}` : null) && got.hash === (device.desktop ? "#opened" : ""), `${device.name}: ${device.desktop ? "the button shows and the list opens in noobify" : "noobify is hidden and nothing opens"}`);
    check(visit(html, device, "#opened").opened === null, `${device.name}: a page opened before opens nothing again`);
  }
  check(!html.includes("/Windows/") && !html.includes("Windows PCs") && html.includes("desktop computers (Windows, macOS and Linux)"), "and it says noobify is for desktops, not for Windows alone");
  check(html.includes('location.hash !== "#opened"') && html.includes('history.replaceState(null, "", "#opened")'), "once: not again coming back to the page");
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
  for (const method of ["PUT", "PATCH", "POST"]) {
    const other = await ask(`/api/lists/${id}`, { method, body: "{}" });
    check(other.status === 405 && other.headers.get("allow") === "GET, HEAD, DELETE", `a list isn't changed by ${method}`);
  }
  check((await ask(`/api/lists/${id}`, { method: "HEAD" })).status === 200, "HEAD reads it");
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

// How long, as asked: only the four times there are.
{
  const kept = async (ttl) => {
    const said = await (await share({ title: "T", ttl, tracks: songs })).json();
    return [env.PLAYLISTS.ttls.get(said.id), said.expires_at - Math.floor(Date.now() / 1000)];
  };
  for (const ttl of TTLS) {
    const [stored, left] = await kept(ttl);
    check(stored === ttl && Math.abs(left - ttl) <= 2, `${ttl} s as asked`);
  }
  check(TTLS.join() === "3600,86400,604800,2592000", "an hour, a day, a week, 30 days");
  check((await kept(31536000))[0] === 2592000, "a year: 30 days at most");
  check((await kept(7200))[0] === 3600 && (await kept(60))[0] === 3600, "between times: the shorter, an hour at least");
  check((await kept("forever"))[0] === 86400 && (await kept(-5))[0] === 86400 && (await kept(undefined))[0] === 86400, "anything else: a day");
}

// Deleted by its token, and by nothing else.
{
  const said = await (await share({ title: "Gone soon", tracks: songs })).json();
  const del = (token) => ask(`/api/lists/${said.id}`, { method: "DELETE", headers: token === undefined ? {} : { "X-Noobify-Delete": token } });
  check((await del(undefined)).status === 403, "no token: not deleted");
  check((await del("x".repeat(32))).status === 403, "another token: not deleted");
  const other = await (await share({ title: "Other", tracks: songs })).json();
  check((await del(other.delete_token)).status === 403, "another list's token: not deleted");
  check((await ask(`/api/lists/${said.id}`)).status === 200, "still there");
  const gone = await del(said.delete_token);
  check(gone.status === 204, "its own token: deleted");
  check((await ask(`/api/lists/${said.id}`)).status === 404 && (await ask(`/l/${said.id}`)).status === 302, "and gone at once");
  check((await del(said.delete_token)).status === 404, "deleted again: already gone");
}

// Past its time, gone (Cloudflare forgets a key a little after its expirationTtl).
{
  const said = await (await share({ title: "Old", tracks: songs })).json();
  const list = JSON.parse(env.PLAYLISTS.kept.get(said.id));
  list.expires_at = Math.floor(Date.now() / 1000) - 1;
  env.PLAYLISTS.kept.set(said.id, JSON.stringify(list));
  check((await ask(`/api/lists/${said.id}`)).status === 404, "a list past its time is 404");
}

// A list's mix (src/transitions.rs) kept as its sharer played it: a way for the list,
// seams by place, or both; never anything else, and none at all when nothing is left.
{
  const mixOf = async (body) => {
    const answer = await share(body);
    if (answer.status !== 201) return answer.status;
    const said = await answer.json();
    return (await (await ask(`/api/lists/${said.id}`)).json()).mix;
  };
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const four = [...songs, { u: "deezer:487484152", t: "Fourth", a: "X" }];
  check(same(await mixOf({ title: "Way", tracks: songs, mix: { mode: "bass_swap", fade_secs: 6 } }), { mode: "bass_swap", fade_secs: 6 }), "a mix's way alone, kept");
  const seams = [
    { at: 0, mode: "rise", fade_secs: 8, out_trim_ms: 4000, in_offset_ms: 2000 },
    { at: 2, mode: "hard_cut", fade_secs: 0 },
  ];
  check(same(await mixOf({ title: "Seams", tracks: four, mix: { edges: seams } }), { edges: seams }), "seams alone, kept");
  check(same(await mixOf({ title: "Both", tracks: four, mix: { mode: "rise", fade_secs: 12, edges: seams } }), { mode: "rise", fade_secs: 12, edges: seams }), "a way and seams, kept");
  const read = await mixOf({ title: "Extra", tracks: four, mix: { mode: "fade", fade_secs: 3, junk: "<script>", edges: [{ at: 1, mode: "overlap", fade_secs: 5, out_trim_ms: 0, from_uri: "local:C:/x.mp3", what: 1 }] } });
  check(same(read, { mode: "fade", fade_secs: 3, edges: [{ at: 1, mode: "overlap", fade_secs: 5 }] }), "nothing kept of a mix but what is checked (no uris, no zero trims)");
  const page = await (await (async () => {
    const said = await (await share({ title: "Paged", tracks: songs, mix: { mode: "fade", fade_secs: 6 } })).json();
    return ask(`/l/${said.id}`);
  })()).text();
  check(page.includes("3 songs · Mix"), "its page says it plays as a mix");
  check((await mixOf({ title: "None", tracks: songs })) === undefined && (await mixOf({ title: "Null", tracks: songs, mix: null })) === undefined, "no mix sent: none kept");
  check(same(await mixOf({ title: "Auto", tracks: songs, mix: { mode: "auto", fade_secs: 6 } }), { mode: "auto", fade_secs: 6 }), "Auto (DJ) for the list, with a length to fade by, kept");
  check(same(await mixOf({ title: "Auto bare", tracks: songs, mix: { mode: "auto" } }), { mode: "auto" }), "Auto (DJ) for the list, no length: kept");
  check(same(await mixOf({ title: "Auto seams", tracks: four, mix: { mode: "auto", edges: seams } }), { mode: "auto", edges: seams }), "Auto (DJ) with seams made by hand, kept");
  check((await mixOf({ title: "Empty", tracks: songs, mix: {} })) === undefined && (await mixOf({ title: "No seams", tracks: songs, mix: { edges: [] } })) === undefined, "a mix of nothing: none kept");
  check((await mixOf({ title: "No-op", tracks: songs, mix: { edges: [{ at: 0, mode: "fade", fade_secs: 0 }] } })) === undefined, "a seam that does nothing: not kept");
  check((await mixOf({ title: "No way", tracks: songs, mix: { fade_secs: 6 } })) === undefined, "a length with no way: not kept");
  check(same(await mixOf({ title: "Twice", tracks: songs, mix: { edges: [{ at: 0, mode: "rise", fade_secs: 4 }, { at: 0, mode: "fade", fade_secs: 9 }] } }), { edges: [{ at: 0, mode: "rise", fade_secs: 4 }] }), "the same seam twice: kept once");
  for (const [bad, what] of [
    [[], "an array"],
    ["bass_swap", "a string"],
    [7, "a number"],
    [{ mode: "spin_back", fade_secs: 6 }, "a way not known"],
    [{ mode: "hard_cut", fade_secs: 0 }, "a clean cut for the whole list"],
    [{ mode: "fade" }, "a way with no length"],
    [{ mode: "fade", fade_secs: 0 }, "a way of no length"],
    [{ mode: "fade", fade_secs: 13 }, "a way too long"],
    [{ mode: "fade", fade_secs: 2.5 }, "a way of part of a second"],
    [{ mode: "fade", fade_secs: "6" }, "a length as a string"],
    [{ mode: "auto", fade_secs: 0 }, "Auto (DJ) of no length"],
    [{ mode: "auto", fade_secs: 13 }, "Auto (DJ) too long"],
    [{ mode: "auto", fade_secs: "6" }, "Auto (DJ)'s length as a string"],
    [{ mode: "AUTO" }, "Auto (DJ) misspelt"],
    [{ edges: [{ at: 0, mode: "auto", fade_secs: 3 }] }, "a seam of Auto (DJ)"],
    [{ edges: {} }, "seams not a list"],
    [{ edges: [null] }, "a seam that's nothing"],
    [{ edges: [[0]] }, "a seam that's an array"],
    [{ edges: [{ at: -1, mode: "fade", fade_secs: 3 }] }, "a seam before the first song"],
    [{ edges: [{ at: 2, mode: "fade", fade_secs: 3 }] }, "a seam after the last song"],
    [{ edges: [{ at: "0", mode: "fade", fade_secs: 3 }] }, "a seam's place as a string"],
    [{ edges: [{ at: 0, mode: "spin", fade_secs: 3 }] }, "a seam's way not known"],
    [{ edges: [{ at: 0, mode: "hard_cut", fade_secs: 3 }] }, "a clean cut that blends"],
    [{ edges: [{ at: 0, mode: "fade", fade_secs: 13 }] }, "a seam too long"],
    [{ edges: [{ at: 0, mode: "fade", fade_secs: 3, out_trim_ms: 30001 }] }, "a song left too early"],
    [{ edges: [{ at: 0, mode: "fade", fade_secs: 3, in_offset_ms: -1 }] }, "a song started before its start"],
    [{ edges: new Array(MOST_SONGS + 1).fill({ at: 0, mode: "fade", fade_secs: 3 }) }, "more seams than a list may have songs"],
  ]) {
    check((await mixOf({ title: "Bad", tracks: songs, mix: bad })) === 400, `a mix that's ${what}: refused`);
  }
  // A listener's own file left out: seams by place follow their songs, and a seam that
  // was either side of it (two songs no longer side by side) goes with it.
  const withOwn = [songs[0], { u: "local:C:/Users/me/x.mp3", t: "Mine", a: "Me" }, songs[1], songs[2]];
  const left = await mixOf({ title: "Own", tracks: withOwn, mix: { edges: [
    { at: 0, mode: "rise", fade_secs: 4 },
    { at: 1, mode: "overlap", fade_secs: 5 },
    { at: 2, mode: "hard_cut", fade_secs: 0 },
  ] } });
  check(same(left, { edges: [{ at: 1, mode: "hard_cut", fade_secs: 0 }] }), "a file of one's own left out: its seams go, the rest move up");
  check((await mixOf({ title: "Own only", tracks: withOwn, mix: { edges: [{ at: 0, mode: "rise", fade_secs: 4 }] } })) === undefined, "nothing left of a mix but seams by one's own file: none kept");
}

// P1-2: chunked/streamed oversized body without Content-Length stops reading past MOST_BYTES.
{
  let readBytes = 0;
  let cancelled = false;
  const chunk = new Uint8Array(16 * 1024).fill(65);
  const stream = new ReadableStream({
    pull(controller) {
      readBytes += chunk.byteLength;
      controller.enqueue(chunk);
    },
    cancel() {
      cancelled = true;
    },
  });
  const res = await ask("/api/lists", { method: "POST", body: stream, duplex: "half" });
  check(res.status === 413 && cancelled && readBytes <= 512 * 1024 + 32 * 1024, `P1-2: endless streamed list stops at 413 (read ${readBytes} bytes, cancelled=${cancelled})`);
}

// Held to the rate limit.
{
  left = 0;
  check((await share({ title: "One more", tracks: songs })).status === 429, "sharing too often: asked to wait");
  left = Infinity;
}

console.log(failed ? `${failed} FAILED` : "all ok");
process.exit(failed ? 1 : 0);
