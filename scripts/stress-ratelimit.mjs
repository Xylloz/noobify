// The rate-limit stress test: YouTube limiting noobify, pretended and then for real
// (a refusal's hold), while everything that asks YouTube in the background runs at
// once (searches, Home's shelves, the Dig, hovers, songs fetched ahead, a radio's mix,
// stand-ins wanted for a page) and the listener clicks song after song.
//
//   A  Nothing reaches YouTube while it holds noobify off (the listener's own songs
//      included), and songs already here play at once.
//   B  A song not here plays from SoundCloud on the first click, within 3 s; with no
//      free copy of the record there, no other take of it plays by itself: it says so and
//      offers the closest, which plays once asked for and is never kept as the song; with
//      only Go+ previews, it says there is no playable copy.
//   C  SoundCloud's upload played is the record itself: never a Go+ preview, a cover,
//      a remix, a slowed or karaoke take, or a fan's copy over the artist's own.
//   D  Once YouTube answers again, everything is as before: nothing greyed or held
//      against a video, no SoundCloud upload kept as a song's match, the limit's error
//      gone, and the next song comes from YouTube.
//
// Sealed: an off-screen run with no network. SoundCloud's search answers and the songs
// both services send are this script's own files (see src/ratelimit_e2e.rs). A profile
// of its own in a fresh temp folder, deleted after. Nothing is shown on screen.
//
//   cargo build --release --features e2e --target-dir target-ratelimit-fix -j 4
//   node scripts/stress-ratelimit.mjs [--exe target-ratelimit-fix/release/noobify.exe] [--keep]
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i > 0 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
};
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const exe = path.resolve(repo, arg("--exe", "target-ratelimit-fix/release/noobify.exe"));
const keep = process.argv.includes("--keep");
const FIRST_CLICK_MS = 3000;
const BANKED_MS = 500;
// (The machine by the name its system gives it: see src/os.rs.)
const ONLY_TAKES = /^YouTube is limiting this (PC|Mac|computer); SoundCloud only has edits\/remixes for this track$/;
const NO_SOUND_COPY = "No playable copy found on SoundCloud while YouTube is limited";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

if (!fs.existsSync(exe)) {
  console.error(`no ${exe}: build it with  cargo build --release --features e2e --target-dir target-ratelimit-fix -j 4`);
  process.exit(2);
}
if (exe.toLowerCase().startsWith(os.tmpdir().toLowerCase())) {
  console.error("noobify is never run from inside %TEMP%");
  process.exit(2);
}

// A tone as a WAV file (mono, 16-bit, 22,050 Hz).
function tone(file, hz, secs) {
  const rate = 22050, n = rate * secs, data = Buffer.alloc(n * 2);
  for (let i = 0; i < n; i++) data.writeInt16LE(Math.round(Math.sin((2 * Math.PI * hz * i) / rate) * 8000), i * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + data.length, 4); h.write("WAVE", 8); h.write("fmt ", 12);
  h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22); h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28); h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(data.length, 40);
  fs.writeFileSync(file, Buffer.concat([h, data]));
}

// --- The test's SoundCloud -------------------------------------------------------
// A track as SoundCloud's API answers a search with it.
const keyOf = (s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, "");
function track(id, user, title, secs, o = {}) {
  const preview = !!o.preview;
  return {
    id, title,
    duration: preview ? 30_000 : Math.round(secs * 1000),
    ...(preview ? { full_duration: Math.round(secs * 1000) } : {}),
    policy: preview ? "SNIP" : "ALLOW",
    monetization_model: preview ? "SUB_HIGH_TIER" : "AD_SUPPORTED",
    media: { transcodings: [{ snipped: preview, format: { protocol: "hls" } }] },
    playback_count: o.plays ?? 4000,
    user: { username: user, permalink: o.permalink ?? keyOf(user), verified: !!o.verified, followers_count: o.followers ?? 120 },
    publisher_metadata: o.pub ?? {},
    tag_list: o.tags ?? "",
    genre: o.genre ?? "",
  };
}

// Well-known songs. `kind`: what SoundCloud has of each (see `pool`).
const SONGS = [
  ["Rick Astley", "Never Gonna Give You Up", 213],
  ["a-ha", "Take On Me", 225],
  ["Queen", "Bohemian Rhapsody", 354],
  ["Toto", "Africa", 295],
  ["The Weeknd", "Blinding Lights", 200],
  ["Dua Lipa", "Levitating", 203],
  ["Daft Punk", "One More Time", 320],
  ["Michael Jackson", "Billie Jean", 294],
  ["Nirvana", "Come As You Are", 219],
  ["Coldplay", "Yellow", 266],
  ["Adele", "Rolling In The Deep", 228],
  ["Beyoncé", "Halo", 261, { uploader: "Beyonce" }],
  ["Sigur Rós", "Hoppípolla", 268, { uploader: "Sigur Ros" }],
  ["Radiohead", "Creep", 238, { songFirst: true }],
  ["Eminem", "Without Me", 290, { kind: "explicit+clean" }],
  ["Outkast", "Hey Ya", 235, { kind: "clean-only-free" }],
  ["Fleetwood Mac", "Dreams", 257],
  ["Journey", "Don't Stop Believin'", 250],
  ["Survivor", "Eye Of The Tiger", 246],
  ["Bon Jovi", "Livin' On A Prayer", 249],
  ["Pharrell Williams", "Happy", 233],
  ["Oasis", "Wonderwall", 258, { kind: "covers-only" }],
  ["Ed Sheeran", "Shape Of You", 233, { kind: "goplus-only" }],
].map(([artist, title, secs, o = {}], i) => ({ i, artist, title, secs, kind: o.kind ?? "studio", uploader: o.uploader ?? artist, songFirst: !!o.songFirst, uri: `spotify:track:rl${String(i).padStart(4, "0")}rl` }));

// SoundCloud's 25 answers for a song: ten Go+ previews of the record first (as a hit's
// are), covers, remixes, slowed, sped-up, karaoke and piano takes (some by an uploader
// whose name alone says so), a fan's copy, a live take, another of the artist's songs,
// and the record itself fifteenth. What should be picked is `expect`.
function pool(s) {
  const base = 10_000 + s.i * 100;
  const own = { verified: true, permalink: `${keyOf(s.artist)}official`, followers: 250_000, plays: 3_000_000 };
  const record = (id, o = {}) => track(id, s.uploader, s.songFirst ? `${s.title} - ${s.artist}` : s.title, s.secs + 1, { ...own, pub: { artist: s.artist, isrc: `USRL${id}`, explicit: o.explicit, p_line: "Label Records" }, ...o });
  const previews = (from, n) => Array.from({ length: n }, (_, k) => track(from + k, s.uploader, s.title, s.secs, { ...own, preview: true, pub: { artist: s.artist, isrc: `USRL${from + k}` } }));
  const takes = [
    track(base + 11, "Some Singer", `${s.artist} - ${s.title} (Acoustic Cover)`, s.secs),
    track(base + 12, "DJ Nobody", `${s.title} (DJ Nobody Remix)`, s.secs + 40, { tags: "remix edm" }),
    track(base + 13, "Slowed Reverb Vault", `${s.artist} - ${s.title}`, s.secs + 30),
    track(base + 14, "Karaoke Hits", `${s.artist} - ${s.title}`, s.secs),
  ];
  const more = [
    track(base + 16, "Piano Covers Daily", `${s.artist} - ${s.title}`, s.secs),
    track(base + 17, s.uploader, `${s.title} (Live)`, s.secs + 25, { permalink: keyOf(s.artist), plays: 90_000 }),
    track(base + 18, "lovemusic22", `${s.artist} - ${s.title}`, s.secs, { plays: 2500 }),
    track(base + 19, "Nightcore Zone", `${s.title} (Nightcore)`, s.secs - 50),
    track(base + 20, s.uploader, `${s.title} (Sped Up)`, s.secs - 40, { permalink: keyOf(s.artist) }),
    track(base + 21, "Beats Lab", `${s.artist} - ${s.title} (Instrumental)`, s.secs),
    track(base + 22, s.uploader, "Some Other Song", 201, { permalink: keyOf(s.artist) }),
    track(base + 23, "Covers Club", `${s.title} (Cover)`, s.secs, { tags: "cover" }),
    track(base + 24, "tiktok edits", `${s.title} sped up`, 95),
    track(base + 25, "Lofi Hours", `${s.title} lofi`, s.secs),
  ];
  switch (s.kind) {
    case "explicit+clean": {
      // The explicit record and its clean copy, the clean one far more played: the
      // explicit one is the record.
      const clean = track(base + 26, s.uploader, `${s.title} (Clean)`, s.secs, { ...own, plays: 9_000_000, pub: { artist: s.artist, explicit: false } });
      return { collection: [...previews(base + 1, 10), clean, ...takes.slice(0, 3), record(base + 15, { explicit: true }), ...more.slice(0, 10)], expect: [base + 15], fixtures: [base + 15, base + 26] };
    }
    case "clean-only-free": {
      // The explicit record is Go+ only: the clean edit plays. (No fan's copy here: one
      // not said to be clean would come before the clean edit, explicit first.)
      const clean = track(base + 26, s.uploader, `${s.title} (Clean)`, s.secs, { ...own, pub: { artist: s.artist, explicit: false } });
      const dirty = track(base + 15, s.uploader, s.title, s.secs, { ...own, preview: true, pub: { artist: s.artist, explicit: true } });
      return { collection: [...previews(base + 1, 10), dirty, ...takes, clean, ...more.filter((t) => t.id !== base + 18)], expect: [base + 26], fixtures: [base + 26] };
    }
    case "covers-only":
      // No free copy of the record (nor a fan's, which would count as one): the closest
      // take, the first of the record's own length, is offered.
      return { collection: [...previews(base + 1, 10), ...takes, ...more.filter((t) => t.id !== base + 18), ...previews(base + 30, 2)], expect: [base + 11], fixtures: [base + 11] };
    case "goplus-only":
      return { collection: previews(base + 1, 25), expect: [], fixtures: [] };
    default:
      return { collection: [...previews(base + 1, 10), ...takes, record(base + 15), ...more], expect: [base + 15], fixtures: [base + 15] };
  }
}

const base = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-ratelimit-"));
const profile = path.join(base, "profile");
const services = path.join(base, "services");
const dir = path.join(profile, "noobify");
fs.mkdirSync(dir, { recursive: true });
fs.mkdirSync(services, { recursive: true });
fs.writeFileSync(path.join(dir, "config.json"), JSON.stringify({ discord: false, discord_rev: 1, volume: 0.0, update_auto: false, autoplay: false, media_keys: false, global_keys: false, tour_seen: true, youtube_only: true, profile_name: "ratelimit" }));
const pools = {}, expect = new Map();
const wav = path.join(base, "tone.wav");
tone(wav, 440, 20);
for (const s of SONGS) {
  const p = pool(s);
  if (p.collection.length < 25) throw new Error(`${s.title}: ${p.collection.length} answers`);
  pools[s.title.toLowerCase()] = { collection: p.collection };
  expect.set(s.uri, p.expect.map(String));
  for (const id of p.fixtures) fs.copyFileSync(wav, path.join(services, `sc-${id}.wav`));
}
fs.writeFileSync(path.join(services, "pools.json"), JSON.stringify(pools));
fs.copyFileSync(wav, path.join(services, "yt-default.wav"));
// Songs already in the bank, from before the limit.
const BANKED = [
  ["The Beatles", "Let It Be", 243],
  ["ABBA", "Dancing Queen", 231],
  ["Earth Wind & Fire", "September", 215],
  ["Bee Gees", "Stayin' Alive", 285],
  ["Whitney Houston", "I Wanna Dance With Somebody", 291],
].map(([artist, title, secs], i) => ({ artist, title, secs, uri: `spotify:track:rlbank${i}rlbank` }));
const AFTER = { artist: "Gloria Gaynor", title: "I Will Survive", secs: 198, uri: "spotify:track:rlafter0rlafter" };
const line = (s) => `${s.uri}|${s.artist}|${s.title}|${s.secs}`;
const inFile = path.join(dir, "e2e-in.txt"), outFile = path.join(dir, "e2e-out.txt");
fs.writeFileSync(inFile, "");

let child = null, read = 0;
const say = (l) => fs.appendFileSync(inFile, l + "\n");
const lines = () => { try { return fs.readFileSync(outFile, "utf8").split("\n"); } catch { return []; } };
async function saw(what, ms = 20_000, { from = null, fail = true } = {}) {
  const until = Date.now() + ms;
  let at = from ?? read;
  while (Date.now() < until) {
    const all = lines();
    for (let i = at; i < all.length; i++) {
      const m = all[i].match(what);
      if (m) { if (from === null) read = i + 1; return m; }
      if (fail && /^\s*[\d.]+ ! /.test(all[i])) throw new Error(all[i].trim());
    }
    at = Math.max(at, all.length - 1);
    await sleep(50);
  }
  throw new Error(`never said ${what}`);
}
async function status() {
  const from = lines().length;
  say("status");
  return JSON.parse((await saw(/status (\{.*\})$/, 20_000, { from, fail: false }))[1]);
}
async function report() {
  const from = lines().length;
  say("ratelimit-report");
  return JSON.parse((await saw(/ratelimit (\{.*\})$/, 20_000, { from, fail: false }))[1]);
}
const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
// A click on a song: how long until it plays, or says why it can't.
async function click(s, limit = 20_000, how = "rl-play") {
  const from = lines().length;
  say(`${how} ${line(s)}`);
  const t0 = Number((await saw(new RegExp(`picked ${esc(s.uri)} (\\d+)`), 20_000, { from }))[1]);
  const until = Date.now() + limit;
  while (Date.now() < until) {
    const plays = lines().slice(from).map((l) => l.match(new RegExp(`plays ${esc(s.uri)} (\\d+)`))).find(Boolean);
    if (plays) return { uri: s.uri, title: s.title, ms: Number(plays[1]) - t0, how: "plays" };
    const st = await status();
    if (st.failed && st.uri === s.uri) return { uri: s.uri, title: s.title, ms: Date.now() - t0, how: "failed", error: (await report()).error };
    await sleep(60);
  }
  return { uri: s.uri, title: s.title, ms: Date.now() - t0, how: "neither" };
}

const results = [];
const check = (ok, what, detail = "") => {
  results.push({ ok, what, detail });
  console.log(`${ok ? "PASS" : "FAIL"}  ${what}${detail ? `  (${detail})` : ""}`);
};

try {
  child = spawn(exe, ["--offscreen", "--trace"], { env: { ...process.env, APPDATA: profile, LOCALAPPDATA: profile, NOOBIFY_RELAY: "http://127.0.0.1:9" }, windowsHide: true, stdio: "ignore", cwd: base });
  await saw(/ready$/, 30_000);
  say(`rl-pool ${services}`);
  await saw(/rl-pool (\d+) pools/);
  for (const b of BANKED) {
    say(`rl-bank ${line(b)}|${wav}`);
  }
  await sleep(500);
  const studio = SONGS.filter((s) => s.kind !== "covers-only" && s.kind !== "goplus-only");

  // --- A: pretended, then a real hold -------------------------------------------
  say("yt-pretend 1");
  await sleep(300);
  const pretendFrom = await report();
  say(`rl-storm ${line(SONGS[0])}`);
  const pretendClick = await click(SONGS[0]);
  await sleep(1500);
  const pretendTo = await report();
  // (The real hold first, then the pretended one let go of: never a moment between.)
  say("yt-refuse too_many 600");
  await saw(/yt-refused true/);
  say("yt-pretend 0");
  await sleep(300);
  const holdFrom = await report();
  for (const s of studio.slice(1, 4)) say(`rl-storm ${line(s)}`);
  const clicks = [pretendClick];
  for (const s of studio.slice(1, 21)) {
    clicks.push(await click(s));
    if (clicks.length % 5 === 0) say(`rl-storm ${line(s)}`);
  }
  const banked = [];
  for (const b of BANKED) banked.push(await click(b));
  // --- B: the closest take, and no copy at all ----------------------------------
  const covers = SONGS.find((s) => s.kind === "covers-only");
  const goplus = SONGS.find((s) => s.kind === "goplus-only");
  const guessClick = await click(covers);
  await sleep(800);
  const unasked = (await report()).served.map(String).filter((id) => expect.get(covers.uri).includes(id));
  const takeClick = await click(covers, 20_000, "rl-take");
  const takeKept = (await report()).take_kept;
  // (Said to be on SoundCloud until it is clicked and turns out not to be.)
  say(`rl-found ${goplus.uri}`);
  const goplusClick = await click(goplus);
  await sleep(1500);
  const holdTo = await report();
  const heldStatus = await status();

  // --- D: YouTube back ----------------------------------------------------------
  say("yt-probe-result back");
  say("yt-refuse too_many 3");
  await saw(/yt-refused true/);
  const backFrom = Date.now();
  let back = await report();
  while (back.yt_limited && Date.now() - backFrom < 90_000) {
    await sleep(1000);
    back = await report();
  }
  const backMs = Date.now() - backFrom;
  await sleep(1500);
  const backStatus = await status();
  back = await report();
  const afterClick = await click(AFTER);
  const after = await report();

  console.log("\n--- telemetry ---");
  console.log(JSON.stringify({ pretendClick, clicks: clicks.map((c) => `${c.title}: ${c.how} ${c.ms} ms`), banked: banked.map((c) => `${c.title}: ${c.how} ${c.ms} ms`), guessClick, takeClick, goplusClick, afterClick, backMs, holdTo, back, after: { yt_fetches: after.yt_fetches, heard_from: after.heard_from } }, null, 1));
  console.log("--- asserts ---");
  // A
  check(pretendTo.yt_attempts === pretendFrom.yt_attempts, "A: nothing asked of YouTube while it pretends to limit noobify (storm and a click)", `${pretendTo.yt_attempts - pretendFrom.yt_attempts} asked`);
  check(holdTo.yt_attempts === holdFrom.yt_attempts && holdTo.yt_fetches === holdFrom.yt_fetches, "A: nothing asked of YouTube under a real hold (4 storms, 27 clicks)", `${holdTo.yt_attempts - holdFrom.yt_attempts} asked, ${holdTo.yt_fetches - holdFrom.yt_fetches} fetched, ${holdTo.storms} storms`);
  check(holdTo.yt_limited === true, "A: still held at the end of the storms");
  for (const b of banked) check(b.how === "plays" && b.ms <= BANKED_MS, `A: ${b.title} (here already) plays within ${BANKED_MS} ms`, `${b.how} in ${b.ms} ms`);
  // B
  const slow = clicks.filter((c) => c.how !== "plays" || c.ms > FIRST_CLICK_MS);
  const ms = clicks.map((c) => c.ms).sort((a, b) => a - b);
  check(slow.length === 0, `B: ${clicks.length} songs not here play from SoundCloud on the first click within ${FIRST_CLICK_MS} ms`, slow.length ? slow.map((c) => `${c.title} ${c.how} ${c.ms} ms`).join("; ") : `p50 ${ms[Math.floor(ms.length / 2)]} ms, max ${ms[ms.length - 1]} ms`);
  check(guessClick.how === "failed" && ONLY_TAKES.test(guessClick.error) && unasked.length === 0, "B: a song with no free record isn't played by another take, and says why", `${guessClick.how}: ${guessClick.error}`);
  check(takeClick.how === "plays" && takeKept === false, "B: ...its closest take plays once asked for, and isn't kept as the song", `${takeClick.how} in ${takeClick.ms} ms, kept: ${takeKept}`);
  check(goplusClick.how === "failed" && heldStatus.failed && (goplusClick.error === NO_SOUND_COPY), "B: a song with only Go+ previews says there's no playable copy", `${goplusClick.how}: ${goplusClick.error}`);
  check(holdTo.current === goplus.uri && holdTo.heard_from === null, "B: ...and is no longer said to be from SoundCloud", `${holdTo.heard_from}`);
  // C
  const served = holdTo.served.map(String);
  const allowed = new Set([...expect.values()].flat());
  const wrong = served.filter((id) => !allowed.has(id));
  check(wrong.length === 0, "C: no preview, cover, remix, slowed, karaoke or fan copy ever fetched from SoundCloud", wrong.length ? `fetched ${wrong.join(", ")}` : `${served.length} fetched`);
  const missed = [...studio.slice(0, 21), covers].filter((s) => !expect.get(s.uri).some((id) => served.includes(id)));
  check(missed.length === 0, "C: each song played SoundCloud's exact record (the explicit before the clean, the clean when the explicit is Go+ only)", missed.map((s) => s.title).join(", "));
  // D
  check(!back.yt_limited, "D: YouTube answers again once the probe finds it back", `${backMs} ms`);
  check(backStatus.greyed.length === 0, "D: nothing greyed", `${backStatus.greyed.length}`);
  check(back.gated_count === 0, "D: no video held against a sign-in", `${back.gated_count}`);
  check(back.match3_sc_poisoned === 0, "D: no SoundCloud upload kept as a song's match", `${back.match3_sc_poisoned}`);
  check(!backStatus.failed && back.error === null, "D: the limit's error is gone", `failed ${backStatus.failed}, error ${back.error}`);
  check(afterClick.how === "plays" && after.yt_fetches > back.yt_fetches, "D: the next song comes from YouTube", `${afterClick.how} in ${afterClick.ms} ms, ${after.yt_fetches - back.yt_fetches} fetched from YouTube`);
} catch (e) {
  check(false, "the run itself", String(e?.stack || e));
} finally {
  if (child && child.exitCode === null) {
    say("quit");
    for (let i = 0; i < 40 && child.exitCode === null; i++) await sleep(250);
    if (child.exitCode === null) child.kill();
  }
  if (keep) console.log(`kept ${base}`);
  else for (let i = 0; i < 10; i++) { try { fs.rmSync(base, { recursive: true, force: true }); break; } catch { await sleep(500); } }
}
const failed = results.filter((r) => !r.ok);
console.log(`\n${failed.length ? "FAIL" : "PASS"}: ${results.length - failed.length}/${results.length}`);
process.exit(failed.length ? 1 : 0);
