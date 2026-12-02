// The cold-start stress test: a large Spotify library imported on a first start
// (2,000 liked songs, 40 playlists of 50–300), with Spotify's allowance shared by the
// lookups and the music, 10% of lookups answered 429, Spotify slow to connect, the
// session going invalid mid-import, 500 slow covers, rows hovered and searches typed
// (quick changes of the words, as one types), while the listener clicks songs (A, B,
// C, A, then from search results) and presses pause and play ten times. What the
// listener does must never wait behind any of it.
//
// Sealed: an off-screen run with no network (Spotify is simulated inside noobify, see
// src/coldstart.rs; the covers come from this script's own loopback server). A profile
// of its own in a fresh temp folder, deleted after. Nothing is shown on screen.
//
//   cargo build --release --features e2e --target-dir target-coldstart-fix -j 4
//   node scripts/stress-coldstart.mjs [--exe target-coldstart-fix/release/noobify.exe] [--keep]
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i > 0 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
};
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const exe = path.resolve(repo, arg("--exe", "target-coldstart-fix/release/noobify.exe"));
const keep = process.argv.includes("--keep");
const LIMIT_MS = 60_000; // player::LIMIT
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

if (!fs.existsSync(exe)) {
  console.error(`no ${exe}: build it with  cargo build --release --features e2e --target-dir target-coldstart-fix -j 4`);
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

const base = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-coldstart-"));
const profile = path.join(base, "profile");
const songs = path.join(base, "songs");
const dir = path.join(profile, "noobify");
fs.mkdirSync(dir, { recursive: true });
fs.mkdirSync(songs, { recursive: true });
fs.writeFileSync(path.join(dir, "config.json"), JSON.stringify({ discord: false, discord_rev: 1, volume: 0.0, update_auto: false, autoplay: false, media_keys: false, global_keys: false, tour_seen: true, youtube_only: true, profile_name: "coldstart" }));
for (const [name, hz] of [["A", 440], ["B", 523], ["C", 659]]) tone(path.join(songs, `${name}.wav`), hz, 120);
const inFile = path.join(dir, "e2e-in.txt"), outFile = path.join(dir, "e2e-out.txt");
fs.writeFileSync(inFile, "");

// 500 covers, each 300 ms slow.
let coversServed = 0;
const covers = http.createServer((req, res) => {
  setTimeout(() => {
    coversServed++;
    res.writeHead(200, { "content-type": "image/jpeg" });
    res.end(Buffer.alloc(2048, 0xff));
  }, 300);
});
await new Promise((r) => covers.listen(0, "127.0.0.1", r));
const coverPort = covers.address().port;

let child = null, read = 0;
const say = (line) => fs.appendFileSync(inFile, line + "\n");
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
  const m = await saw(/status (\{.*\})$/, 20_000, { from, fail: false });
  return JSON.parse(m[1]);
}

const results = [];
const check = (ok, what, detail = "") => {
  results.push({ ok, what, detail });
  console.log(`${ok ? "PASS" : "FAIL"}  ${what}${detail ? `  (${detail})` : ""}`);
};

try {
  child = spawn(exe, ["--offscreen", "--trace"], { env: { ...process.env, APPDATA: profile, LOCALAPPDATA: profile, NOOBIFY_RELAY: "http://127.0.0.1:9" }, windowsHide: true, stdio: "ignore", cwd: base });
  await saw(/ready$/, 30_000);
  say(`songs ${songs}`);
  say("fetch 1200"); // each song takes 1.2 s to arrive, as a download would
  say(`stress ${coverPort}`);
  await saw(/stress started (\d+) songs/);
  const began = Date.now();

  // Searches typed while the import and the covers run: quick changes of the words.
  const typed = ["o", "ou", "out", "out of", "out of my", "out of my mind", "blin", "blinding lights", "take on", "take on me", "bohemian", "africa"];
  for (const words of typed) {
    say(`search ${words}`);
    await sleep(120);
  }
  for (let i = 0; i < 30; i++) {
    say(`hover ${(i * 97) % 2000}`);
    await sleep(40);
  }
  await sleep(2000);

  // The clicks: A, B, C, A, each until it plays (or says why not) inside the limit.
  const clicks = [];
  async function click(line, uri) {
    const from = lines().length;
    say(line);
    const picked = await saw(new RegExp(`picked ${uri} (\\d+)`), 20_000, { from });
    const t0 = Number(picked[1]);
    const deadline = Date.now() + LIMIT_MS;
    while (Date.now() < deadline) {
      const all = lines().slice(from);
      const plays = all.map((l) => l.match(new RegExp(`plays ${uri} (\\d+)`))).find(Boolean);
      if (plays) return { uri, ms: Number(plays[1]) - t0, how: "plays" };
      const s = await status();
      if (s.failed && s.uri === uri) return { uri, ms: Date.now() - t0, how: "failed, said why" };
      await sleep(100);
    }
    return { uri, ms: Date.now() - t0, how: "neither" };
  }
  for (const [name, title] of [["A", "Out of My Mind"], ["B", "Blinding Lights"], ["C", "Take On Me"], ["A", "Out of My Mind"]]) {
    // (More searches as each song loads.)
    say(`search ${title.slice(0, 3).toLowerCase()}`);
    clicks.push(await click(`pick youtube:e2e${name} ${title}`, `youtube:e2e${name}`));
  }
  // Pause and play, ten times.
  const presses = [];
  for (let i = 0; i < 10; i++) {
    for (const press of ["pause", "resume"]) {
      const t0 = Date.now();
      say(press);
      let s;
      do { s = await status(); } while (s.paused !== (press === "pause") && Date.now() - t0 < 5000);
      presses.push({ press, ms: Date.now() - t0, ok: s.paused === (press === "pause") });
    }
  }
  // From search results: the song clicked in what a search found.
  clicks.push(await click("searchplay blinding lights", "youtube:e2eB"));
  say("search out of my mind");
  clicks.push(await click("searchplay out of my mind", "youtube:e2eA"));

  // Past the session going invalid (20 s in), then Spotify's player refusing songs
  // while its allowance is spent and the account's kind isn't said yet: while a song
  // is still getting ready (a refusal of a song no longer waiting to start says
  // nothing), which then plays.
  await saw(/stress session invalidated/, Math.max(1000, 40_000 - (Date.now() - began)), { from: 0, fail: false });
  await sleep(Math.max(0, 35_000 - (Date.now() - began)));
  say("fetch 4000");
  const slow = lines().length;
  say("pick youtube:e2eC Take On Me");
  await saw(/picked youtube:e2eC/, 20_000, { from: slow });
  await sleep(300);
  say("stressrefuse 5");
  await sleep(1500);
  say("fetch 1200");
  await saw(/plays youtube:e2eC/, LIMIT_MS, { from: slow });
  const from = lines().length;
  say("stressreport");
  const report = JSON.parse((await saw(/stress (\{.*\})$/, 20_000, { from }))[1]);
  say("stressstop");
  const searched = lines().map((l) => l.match(/searched (\d+) (\d+) (.*)$/)).filter(Boolean).map((m) => ({ found: Number(m[1]), ms: Number(m[2]), words: m[3] }));

  console.log("\n--- telemetry ---");
  console.log(JSON.stringify({ clicks, presses: presses.map((p) => p.ms), searched, report, coversServed }, null, 1));
  console.log("--- asserts ---");
  const fg = report.foreground_dispatch_us;
  check(fg.n > 0 && fg.p99 < 100_000, "foreground commands dispatched in under 100 ms (p99)", `n ${fg.n}, p50 ${fg.p50} µs, p95 ${fg.p95} µs, p99 ${fg.p99} µs, max ${fg.max} µs`);
  for (const c of clicks) check(c.how !== "neither" && c.ms <= LIMIT_MS, `click on ${c.uri} plays or says why inside the limit`, `${c.how} in ${c.ms} ms`);
  check(presses.every((p) => p.ok), "every pause and play press took", `slowest ${Math.max(...presses.map((p) => p.ms))} ms`);
  check(report.passed_over === 0, "no Premium song passed over under the allowance and 429 storms", `${report.passed_over}`);
  check(report.refused === false, "the account never taken as refused", `${report.refused}`);
  check(report.retrying >= 1, "refused songs are tried on Spotify again", `${report.retrying} retrying`);
  check(report.pace === "Calm", "YouTube's pace stays calm", report.pace);
  check(report.streamed_ensures === 0, "no YouTube download begun for a song Spotify streams (hovers, searches warmed)", `${report.streamed_ensures}`);
  check(report.audio_asks === 0, "no YouTube audio asked for", `${report.audio_asks}`);
  check(report.background_peak_while_loading <= report.background_cap, "background downloads within their cap while a song loads", `peak ${report.background_peak_while_loading} of ${report.background_cap}`);
  check(report.probes > 0 && report.probes_turned_away === 0, "the music's own asks of Spotify never turned away (no resource_exhausted)", `${report.probes} probes`);
  check(report.bucket_reserve_pct >= report.bucket_reserve_floor_pct, `at least ${report.bucket_reserve_floor_pct}% of Spotify's allowance always left for the music`, `fewest left ${report.bucket_least_left} (${report.bucket_reserve_pct}%)`);
  check(report.sessions.n === 400, "every read through the session answered", `${report.sessions.n}/400, p50 ${report.sessions.p50} ms, p99 ${report.sessions.p99} ms`);
  const sms = searched.map((s) => s.ms).sort((a, b) => a - b);
  const p99 = sms[Math.round((sms.length - 1) * 0.99)] ?? Infinity;
  check(searched.length >= typed.length + 6 && p99 < 1000, "searches answered while the import runs (none starved)", `${searched.length} searches, p99 ${p99} ms`);
  check(searched.some((s) => /out of my mind/.test(s.words) && s.found > 0), "a search for 'out of my mind' finds it");
  check(report.looked_up > 0 && report.lookups_429 > 0, "the import ran, with 429s", `${report.looked_up} of ${report.songs} looked up in ${report.elapsed_ms} ms, ${report.lookups_429} 429s, ${report.lookups_turned_away} turned away`);
  check(report.covers + report.covers_failed >= 450, "the covers came while all this ran", `${report.covers} fetched, ${report.covers_failed} failed`);
  console.log(`lookups that passed their turn while a song loaded (in flight as it began): ${report.lookups_while_loading}`);
} catch (e) {
  check(false, "the run itself", String(e?.stack || e));
} finally {
  if (child && child.exitCode === null) {
    say("quit");
    for (let i = 0; i < 40 && child.exitCode === null; i++) await sleep(250);
    if (child.exitCode === null) child.kill();
  }
  covers.close();
  if (keep) console.log(`kept ${base}`);
  else for (let i = 0; i < 10; i++) { try { fs.rmSync(base, { recursive: true, force: true }); break; } catch { await sleep(500); } }
}
const failed = results.filter((r) => !r.ok);
console.log(`\n${failed.length ? "FAIL" : "PASS"}: ${results.length - failed.length}/${results.length}`);
process.exit(failed.length ? 1 : 0);
