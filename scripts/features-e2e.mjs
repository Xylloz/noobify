// What 0.5.0-beta.12 brought, played out end to end on real noobifys (test runs, off the
// desktop, each in a settings folder of its own under a temp folder deleted after, silent,
// nothing on Discord, sealed: nothing goes to YouTube, Spotify or SoundCloud), driven by
// the test-only file of a build made for it (src/e2e.rs), as scripts/party-e2e.mjs is.
// It checks what each says it shows (`status`) and what it keeps in its settings folder:
// - Offline: going offline greys the streamed songs, a file of this PC's plays on and
//   skipping passes over the rest; back online, nothing is greyed; Work offline holds
//   across a restart.
// - The first screen: a fresh profile shows the one card; "Continue without Spotify" and
//   "Use it offline" (with its folder step) both reach the app, the last working offline;
//   with no internet, offline comes first.
// - Music folders: a folder added (`--add-folder`) or dropped (`--drop`) is kept: its songs
//   in "Local files" and in a playlist of its own, a new file in it comes in by itself,
//   and removing it does as src/folders.rs says; files dropped on a list go into it.
// - The Download button: a list of only this PC's files says "On this PC".
// - A party hosted alone: one that played a song past 30 s has a recap, shown and kept in
//   parties.json; one started and ended at once has none.
// - The tour's radio step: what it says with liked songs and with none; offline, its Try
//   is greyed.
// The music is made here with ffmpeg (tagged MP3 and FLAC tones); the party needs a relay
// of its own (wrangler dev), never the deployed one.
//
//   cargo.exe build --release --features e2e --target-dir target/e2e
//   node scripts/features-e2e.mjs [--exe target/e2e/release/noobify.exe] [--port 8799] [--relay http://<wsl ip>:8799] [--only offline,welcome,...]
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";

const began = Date.now();
const arg = (name, or) => {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : or;
};
const repo = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const exe = path.resolve(repo, arg("--exe", "target/e2e/release/noobify.exe"));
const port = Number(arg("--port", "8799"));
const only = arg("--only", "") ? arg("--only", "").split(",") : null;
let site = arg("--relay", "");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t = () => ((Date.now() - began) / 1000).toFixed(1).padStart(6);
const log = (...what) => console.log(t(), ...what);

if (!fs.existsSync(exe)) {
  console.error(`no ${exe}: build it with  cargo.exe build --release --features e2e --target-dir target/e2e`);
  process.exit(2);
}
try {
  execFileSync("ffmpeg", ["-version"], { stdio: "ignore", windowsHide: true });
} catch {
  console.error("no ffmpeg: it makes the test's MP3 and FLAC files");
  process.exit(2);
}

// ---- What is cleaned up however it ends ----
const running = [];
let wrangler = null;
let relayState = null;
let base = null;
const cleanUp = () => {
  for (const pid of running.splice(0)) {
    try {
      execFileSync("taskkill.exe", ["/PID", String(pid), "/F"], { stdio: "ignore", windowsHide: true });
    } catch {}
  }
  if (wrangler) {
    try {
      process.kill(-wrangler.pid, "SIGTERM");
    } catch {}
    wrangler = null;
  }
  if (relayState) {
    fs.rmSync(relayState, { recursive: true, force: true });
    relayState = null;
  }
  if (base && base.wsl.includes("noobify-features-")) {
    // (Windows lets go of the files a moment after the process ends.)
    for (let i = 0; i < 10; i++) {
      try {
        fs.rmSync(base.wsl, { recursive: true, force: true });
        break;
      } catch {
        execFileSync("sleep", ["0.5"], { windowsHide: true });
      }
    }
  }
};
process.on("exit", cleanUp);
process.on("SIGINT", () => process.exit(130));

// Each check, passed or not; a failed one ends its part, and the others still run.
const results = [];
const check = (ok, what) => {
  results.push({ ok: !!ok, what });
  if (!ok) {
    console.error(t(), "FAIL", what);
    throw new Error(what);
  }
  log("ok  ", what);
};

// ---- The relay ----
async function freePort() {
  for (let p = port; p < port + 20; p++) {
    const free = await new Promise((ok) => {
      const s = net.createServer().once("error", () => ok(false)).once("listening", () => s.close(() => ok(true)));
      s.listen(p, "0.0.0.0");
    });
    if (free) return p;
  }
  throw new Error(`no free port from ${port}`);
}

async function startRelay() {
  const p = await freePort();
  relayState = fs.mkdtempSync("/tmp/noobify-features-relay-");
  wrangler = spawn("npx", ["--no-install", "wrangler@4", "dev", "--port", String(p), "--ip", "0.0.0.0", "--var", "EMPTY_MS:6000", "--persist-to", relayState, "--show-interactive-dev-session=false"], { cwd: path.join(repo, "relay"), detached: true, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
  let said = "";
  wrangler.stdout.on("data", (d) => (said += d));
  wrangler.stderr.on("data", (d) => (said += d));
  for (let i = 0; i < 120 && !/Ready on/.test(said); i++) await sleep(250);
  if (!/Ready on/.test(said)) {
    console.error(said.slice(-2000));
    throw new Error("wrangler dev didn't start");
  }
  // (WSL's own address: Windows reaches it whether or not WSL forwards localhost.)
  const eth = process.env.WSL_DISTRO_NAME && os.networkInterfaces().eth0?.find((a) => a.family === "IPv4" && !a.internal);
  return `http://${eth ? eth.address : "localhost"}:${p}`;
}

// ---- The music ----
function windowsTemp() {
  const win = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", "[IO.Path]::GetTempPath()"], { windowsHide: true }).toString().trim();
  return { win, wsl: execFileSync("wslpath", ["-u", win], { windowsHide: true }).toString().trim() };
}

// A tagged tone, `secs` long, as MP3 or FLAC (by the file's ending), at `hz`.
function tone(dir, file, { title, artist, album = "Tones", secs = 40, hz = 440 }) {
  fs.mkdirSync(`${base.wsl}/${dir}`, { recursive: true });
  const out = `${base.wsl}/${dir}/${file}`;
  const codec = file.endsWith(".flac") ? ["-c:a", "flac"] : ["-c:a", "libmp3lame", "-b:a", "32k", "-id3v2_version", "3"];
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", `sine=frequency=${hz}:duration=${secs}`, "-ar", "22050", "-ac", "1", ...codec, "-metadata", `title=${title}`, "-metadata", `artist=${artist}`, "-metadata", `album=${album}`, out], { windowsHide: true });
  return `${base.win}\\${dir.replace(/\//g, "\\")}\\${file}`;
}
const winDir = (dir) => `${base.win}\\${dir.replace(/\//g, "\\")}`;

// ---- The noobifys ----
let lastLaunch = 0;
class Noobify {
  // `fresh`: a profile as on a first start (the first screen); `args`: more for its
  // command line; `extra`: settings of its own.
  constructor(name, { fresh = false, args = [], extra = {} } = {}) {
    this.name = name;
    this.args = args;
    this.win = `${base.win}\\${name}`;
    this.wsl = `${base.wsl}/${name}`;
    fs.mkdirSync(`${this.wsl}/noobify`, { recursive: true });
    // Silent, nothing on Discord, no keys taken from the desktop, no tour, no updates,
    // no radio once the queue is done.
    const quiet = { discord: false, discord_rev: 1, volume: 0.0, update_auto: false, autoplay: false, media_keys: false, global_keys: false };
    const config = fresh ? { ...quiet, ...extra } : { ...quiet, tour_seen: true, youtube_only: true, profile_name: name, ...extra };
    fs.writeFileSync(this.config, JSON.stringify(config));
    this.in = `${this.wsl}/noobify/e2e-in.txt`;
    this.out = `${this.wsl}/noobify/e2e-out.txt`;
    this.read = 0;
  }

  get config() {
    return `${this.wsl}/noobify/config.json`;
  }

  settings() {
    return JSON.parse(fs.readFileSync(this.config, "utf8"));
  }

  async start(args = this.args) {
    await sleep(Math.max(0, lastLaunch + 3000 - Date.now()));
    lastLaunch = Date.now();
    fs.writeFileSync(this.in, "");
    // (The last of `lines()` is what follows the last line: none yet.)
    this.read = Math.max(0, this.lines().length - 1);
    const q = (s) => `'${s.replace(/'/g, "''")}'`;
    const relay = site ? `$env:NOOBIFY_RELAY=${q(site)}; ` : "";
    const ps = `$env:APPDATA=${q(this.win)}; $env:LOCALAPPDATA=${q(this.win)}; ${relay}(Start-Process -FilePath ${q(execFileSync("wslpath", ["-w", exe], { windowsHide: true }).toString().trim())} -ArgumentList ${q(["--offscreen", "--trace", ...args].join(" "))} -WindowStyle Hidden -PassThru).Id`;
    this.pid = Number(execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", ps], { windowsHide: true }).toString().trim());
    running.push(this.pid);
    await this.saw(/ready$/, 30_000);
  }

  // Closed as its close button closes it, and gone.
  async quit() {
    this.say("quit");
    for (let i = 0; i < 60 && !this.gone(); i++) await sleep(250);
    if (!this.gone()) throw new Error(`${this.name} didn't close`);
    running.splice(running.indexOf(this.pid), 1);
  }

  say(line) {
    fs.appendFileSync(this.in, line + "\n");
  }

  lines() {
    try {
      return fs.readFileSync(this.out, "utf8").split("\n");
    } catch {
      return [];
    }
  }

  trace() {
    try {
      return fs.readFileSync(`${this.wsl}/noobify/trace.log`, "utf8");
    } catch {
      return "";
    }
  }

  async saw(what, ms = 20_000) {
    const until = Date.now() + ms;
    while (Date.now() < until) {
      const all = this.lines();
      for (let i = this.read; i < all.length; i++) {
        const m = all[i].match(what);
        if (m) {
          this.read = i + 1;
          return m;
        }
        if (/^\s*[\d.]+ ! /.test(all[i])) throw new Error(`${this.name}: ${all[i].trim()}`);
      }
      await sleep(150);
    }
    throw new Error(`${this.name} never said ${what}`);
  }

  async status(ms = 20_000) {
    const from = this.lines().length;
    this.say("status");
    const until = Date.now() + ms;
    while (Date.now() < until) {
      const m = this.lines().slice(from).map((l) => l.match(/status (\{.*\})$/)).find(Boolean);
      if (m) return JSON.parse(m[1]);
      await sleep(150);
    }
    throw new Error(`${this.name} never said its status`);
  }

  // Its status once `f` holds of it (the last one seen, if it never does).
  async until(f, what, ms = 20_000) {
    const end = Date.now() + ms;
    let s;
    while (Date.now() < end) {
      s = await this.status();
      if (f(s)) return s;
      await sleep(400);
    }
    this.lastStatus = s;
    throw new Error(`${this.name}: never ${what}; last status ${JSON.stringify(s)}`);
  }

  gone() {
    try {
      return !execFileSync("tasklist.exe", ["/FI", `PID eq ${this.pid}`, "/NH"], { windowsHide: true }).toString().includes(String(this.pid));
    } catch {
      return false;
    }
  }

  dump() {
    let crash = "";
    try {
      crash = fs.readFileSync(`${this.wsl}/noobify/crash.log`, "utf8").trim();
    } catch {}
    console.error(`---- ${this.name} said (${this.gone() ? "no longer running" : "still running"}):\n` + this.lines().slice(-30).join("\n") + (crash ? `\n---- ${this.name}'s crash.log:\n${crash}` : ""));
  }
}

// The parts, each run whatever became of the one before.
const parts = [];
const part = (name, f) => parts.push({ name, f });
const listOf = (s, name) => s.lists?.[name];
const same = (a, b) => JSON.stringify([...(a || [])].sort()) === JSON.stringify([...(b || [])].sort());
// Where a file of the profile is kept, wherever under it that is.
function findUnder(dir, file) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = `${dir}/${e.name}`;
    if (e.isDirectory()) {
      const found = findUnder(p, file);
      if (found) return found;
    } else if (e.name === file) return p;
  }
  return null;
}

let music;

// ---- The first screen ----
part("welcome", async () => {
  // A fresh profile: the one card, its three ways; "Continue without Spotify" goes in.
  const wren = new Noobify("Wren", { fresh: true });
  await wren.start();
  let s = await wren.until((s) => s.shown.screen === "welcome" && s.shown.welcome === "three-ways", "shows the first screen");
  check(true, "a fresh profile shows the first screen's card, with its three ways in");
  wren.say("click welcome without");
  s = await wren.until((s) => s.shown.screen === "app", "goes into the app");
  check(!s.work_offline && s.net === "Up" && wren.settings().youtube_only === true && !wren.settings().work_offline, "Continue without Spotify reaches the app, online, without Spotify from then on");
  await wren.quit();

  // "Use it offline": the folder step (the test's folders offered: one
  // called Downloads unticked), Start listening, and in, on "Local files" as it fills.
  const olive = new Noobify("Olive", { fresh: true, args: ["--suggest-folders", `${music.a.dir};${music.downloads}`] });
  await olive.start();
  await olive.until((s) => s.shown.screen === "welcome", "shows the first screen");
  olive.say("click welcome offline");
  s = await olive.until((s) => s.shown.screen === "welcome-folders", "shows the folder step");
  // (Work offline is set once the folder step is done, not at the pick: see welcome.rs.)
  check(!olive.settings().work_offline, "Use it offline asks where the music is, and Work offline waits for that step");
  olive.say("click folders start");
  s = await olive.until((s) => s.shown.screen === "app" && same(listOf(s, "Local files"), music.a.songs), "goes in with the folder's songs", 30_000);
  check(same(s.music_folders, [music.a.dir]), `Start listening keeps the ticked folder only, not Downloads (${s.music_folders})`);
  check(s.work_offline && olive.settings().work_offline === true, "it reaches the app working offline, kept in its settings");
  check(/Local files/.test(s.shown.download || ""), `it opens on "Local files" (${s.shown.download})`);
  await olive.quit();
  await olive.start();
  s = await olive.until((s) => s.shown.screen === "app", "goes into the app");
  check(s.work_offline && s.net === "WorkingOffline", "Work offline holds across a restart");
  await olive.quit();

  // With no internet as it opens, offline comes first, and "Continue without Spotify" waits.
  const nell = new Noobify("Nell", { fresh: true, args: ["--pretend-offline"] });
  await nell.start();
  s = await nell.until((s) => s.shown.welcome === "offline-first", "puts offline first");
  nell.say("click welcome without");
  await sleep(1500);
  s = await nell.status();
  check(s.shown.screen === "welcome", "with no internet, offline comes first and the other ways wait");
  nell.say("click welcome offline");
  await nell.until((s) => s.shown.screen === "welcome-folders", "shows the folder step");
  nell.say("click folders later");
  s = await nell.until((s) => s.shown.screen === "app", "goes into the app");
  check(s.work_offline && s.music_folders.length === 0, "Later goes in working offline, with no folder kept");
  await nell.quit();
});

// ---- Music folders ----
part("folders", async () => {
  // One folder added (`--add-folder`), another dropped on the window (`--drop`).
  const fay = new Noobify("Fay", { args: ["--add-folder", music.a.dir, "--drop", music.c.dir] });
  await fay.start();
  let s = await fay.until((s) => same(listOf(s, "Local files"), [...music.a.songs, ...music.c.songs]) && same(listOf(s, "AlbumA"), music.a.songs) && same(listOf(s, "DropC"), music.c.songs), "has the folders' songs", 30_000);
  check(same(s.music_folders, [music.a.dir, music.c.dir]), "a folder added and one dropped are both kept as music folders");
  check(true, "their songs are in Local files, and each folder has a playlist of its own");
  // The Download button on a list of this PC's files only.
  fay.say("click open Local files");
  s = await fay.until((s) => /^Local files: /.test(s.shown.download || ""), "opens Local files");
  check(s.shown.download === "Local files: On this PC", `a list of only this PC's files says On this PC (${s.shown.download})`);
  fay.say("click open AlbumA");
  s = await fay.until((s) => /^AlbumA: /.test(s.shown.download || ""), "opens AlbumA");
  check(s.shown.download === "AlbumA: On this PC", `so does a folder's own playlist (${s.shown.download})`);
  // A new file in the folder comes in by itself.
  const newFile = tone("AlbumA", "a3.mp3", { title: "Alpha Three", artist: "Tone A", hz: 550 });
  s = await fay.until((s) => listOf(s, "AlbumA")?.includes("Alpha Three") && listOf(s, "Local files")?.includes("Alpha Three"), "brings in the new file", 30_000);
  check(true, "a file put in a music folder comes into its playlist and Local files by itself");
  await fay.quit();

  // A file dropped on a list of the listener's own (a folder's playlist) goes into it.
  await fay.start(["--drop", music.loose, "--into", "AlbumA"]);
  s = await fay.until((s) => listOf(s, "AlbumA")?.includes("Extra One"), "takes the dropped file", 30_000);
  check(true, "a file dropped on a playlist goes into it");
  // Removed: as src/folders.rs says, a folder's songs leave its playlist and Local
  // files; its playlist goes, unless songs of the listener's own were put in it (then
  // it stays, with only those); the files themselves are never touched.
  fay.say(`unfolder ${music.c.dir}`);
  fay.say(`unfolder ${music.a.dir}`);
  s = await fay.until((s) => s.music_folders.length === 0 && !s.folders_busy && !listOf(s, "DropC") && same(listOf(s, "AlbumA"), ["Extra One"]), "lets the folders go", 30_000);
  const local = listOf(s, "Local files") || [];
  check(![...music.a.songs, "Alpha Three", ...music.c.songs].some((n) => local.includes(n)), `their songs leave Local files (${local})`);
  check(true, "a folder's own playlist goes with it; one with a song put in by hand stays, with only that song");
  check(fs.existsSync(`${base.wsl}/AlbumA/a1.mp3`) && fs.existsSync(`${base.wsl}/AlbumA/a3.mp3`) && fs.existsSync(`${base.wsl}/DropC/c1.mp3`), "the folders' files are left where they were");
  void newFile;
  await fay.quit();
});

// ---- Offline ----
part("offline", async () => {
  const otto = new Noobify("Otto");
  await otto.start();
  // A list of a file, a streamed song (one of the test's, never fetched: none is on
  // this PC), and another file.
  otto.say(`playfiles ${music.a.files[0]}|youtube:zzzzzzzzzz1 Streamed One|${music.a.files[1]}`);
  let s = await otto.until((s) => s.uri && s.sounds, "plays the first file");
  check(s.greyed.length === 0 && s.net === "Up", "online, nothing is greyed");
  otto.say("offline 20");
  s = await otto.until((s) => s.net === "Down", "goes offline");
  check(same(s.greyed, ["youtube:zzzzzzzzzz1"]), `offline, the streamed song is greyed, the files aren't (${s.greyed})`);
  await sleep(1500);
  s = await otto.status();
  check(s.sounds && !s.failed && s.playing === music.a.songs[0], `offline, a file of this PC's plays on (${s.playing}, failed ${s.failed})`);
  otto.say("next");
  s = await otto.until((s) => s.playing === music.a.songs[1] && s.sounds, "skips to the second file", 15_000);
  check(true, "skipping offline passes over the streamed song to the next file");
  s = await otto.until((s) => s.net === "Up", "comes back online", 40_000);
  check(s.greyed.length === 0, "back online, nothing is greyed");
  await otto.until(() => /net: back, and held/.test(otto.trace()), "says what waited goes", 30_000);
  check(true, "back and held, what waited for the internet is let go");
  // Work offline, kept across a restart, and off again.
  otto.say("workoffline on");
  s = await otto.until((s) => s.net === "WorkingOffline", "works offline");
  check(same(s.greyed, ["youtube:zzzzzzzzzz1"]), "working offline greys the streamed song too");
  await otto.quit();
  check(otto.settings().work_offline === true, "Work offline is kept in its settings");
  await otto.start();
  s = await otto.until((s) => s.net === "WorkingOffline", "still works offline");
  check(s.work_offline, "Work offline holds across a restart");
  otto.say("workoffline off");
  s = await otto.until((s) => s.net === "Up", "comes back online");
  check(!s.work_offline, "Work offline off: back online");
  await otto.quit();
});

// ---- A party hosted alone ----
part("recap", async () => {
  if (!site) {
    site = await startRelay();
    log("relay up at", site);
  }
  const pia = new Noobify("Pia");
  await pia.start();
  // Started and ended at once, nothing heard: no recap.
  pia.say(`party ${music.a.files[0]}`);
  await pia.saw(/along: sharing in the room/, 30_000);
  pia.say("end");
  let s = await pia.until((s) => !s.started && !s.hosting, "ends the party");
  await sleep(2000);
  s = await pia.status();
  const kept = () => {
    const f = findUnder(pia.wsl, "parties.json");
    return f ? JSON.parse(fs.readFileSync(f, "utf8")) : [];
  };
  check(s.recap.recaps === 0 && !s.recap_showing && kept().length === 0, `a party started and ended at once, nothing heard, leaves no recap (${s.recap.recaps}, ${kept().length} kept)`);
  // Played past 30 s, alone: a recap, shown and kept.
  pia.say(`party ${music.a.files[0]}|${music.a.files[1]}`);
  await pia.saw(/along: sharing in the room/, 30_000);
  s = await pia.until((s) => s.sounds && s.at_ms > 33_000, "plays a song past 30 s", 60_000);
  pia.say("end");
  s = await pia.until((s) => s.recap.recaps === 1, "has a recap", 15_000);
  check(s.recap_showing && s.recap.last.people.length === 1 && s.recap.last.plays >= 1, `a party hosted alone, a song heard, has a recap, shown (${JSON.stringify(s.recap.last)})`);
  await pia.until(() => kept().length === 1, "keeps it in parties.json", 15_000);
  check(true, "the recap is kept in parties.json");
  await pia.quit();
});

// ---- The tour's radio step ----
part("tour", async () => {
  // Nothing liked: it says to like a few songs first.
  const tia = new Noobify("Tia", { args: ["--tour", "5"] });
  await tia.start();
  let s = await tia.until((s) => /^radio /.test(s.shown.tour || ""), "shows the radio step");
  check(s.shown.tour === "radio None", `with nothing liked, the radio step says to like songs first (${s.shown.tour})`);
  await tia.quit();
  // A file dropped on Liked Songs: Try it is offered; greyed offline, and a click does nothing.
  const lux = new Noobify("Lux", { args: ["--tour", "5", "--drop", music.a.files[0], "--into", "liked"] });
  await lux.start();
  s = await lux.until((s) => s.liked.length === 1 && s.shown.tour === "radio Some", "offers Liked Songs' radio", 20_000);
  check(true, "with a song liked, the radio step offers to try Liked Songs' radio");
  lux.say("workoffline on");
  s = await lux.until((s) => s.shown.tour === "radio Some try-greyed", "greys Try");
  lux.say("click tour try");
  await sleep(1500);
  s = await lux.status();
  check(s.shown.tour === "radio Some try-greyed", "working offline, its Try is greyed, and does nothing");
  lux.say("offline 30");
  lux.say("workoffline off");
  s = await lux.until((s) => s.net === "Down", "is offline");
  await sleep(800);
  s = await lux.status();
  check(s.shown.tour === "radio Some try-greyed", "offline too, its Try is greyed");
  await lux.quit();
});

// ---- Run ----
const timed = {};
try {
  const temp = windowsTemp();
  const dir = `noobify-features-${Math.random().toString(36).slice(2, 10)}`;
  base = { win: `${temp.win.replace(/\\$/, "")}\\${dir}`, wsl: `${temp.wsl.replace(/\/$/, "")}/${dir}` };
  fs.mkdirSync(base.wsl, { recursive: true });
  // Two folders of music (one added, one dropped), a loose file to drop, and a folder
  // called Downloads that the first screen offers unticked.
  const a = [tone("AlbumA", "a1.mp3", { title: "Alpha One", artist: "Tone A", hz: 440 }), tone("AlbumA", "a2.flac", { title: "Alpha Two", artist: "Tone A", hz: 494 })];
  const c = [tone("DropC", "c1.mp3", { title: "Gamma One", artist: "Tone C", hz: 330, secs: 20 }), tone("DropC", "c2.flac", { title: "Gamma Two", artist: "Tone C", hz: 349, secs: 20 })];
  const loose = tone("Loose", "x1.flac", { title: "Extra One", artist: "Tone X", hz: 660, secs: 20 });
  tone("Downloads", "d1.mp3", { title: "Delta One", artist: "Tone D", hz: 220, secs: 10 });
  music = {
    a: { dir: winDir("AlbumA"), files: a, songs: ["Alpha One", "Alpha Two"] },
    c: { dir: winDir("DropC"), files: c, songs: ["Gamma One", "Gamma Two"] },
    loose,
    downloads: winDir("Downloads"),
  };
  log("music made in", base.win);
} catch (e) {
  console.error("FAIL setting up:", e.message);
  process.exit(1);
}
const failedParts = [];
for (const { name, f } of parts) {
  if (only && !only.includes(name)) continue;
  const at = Date.now();
  const before = running.length;
  log(`---- ${name}`);
  try {
    await f();
  } catch (e) {
    if (!results.length || results[results.length - 1].ok) results.push({ ok: false, what: `${name}: ${e.message}` });
    console.error(t(), "FAIL", name, e.message);
    failedParts.push(name);
    // What each noobify still running said last, then it's ended.
    for (const pid of running.splice(before)) {
      try {
        execFileSync("taskkill.exe", ["/PID", String(pid), "/F"], { stdio: "ignore", windowsHide: true });
      } catch {}
    }
    for (const d of fs.readdirSync(base.wsl)) {
      const out = `${base.wsl}/${d}/noobify/e2e-out.txt`;
      if (fs.existsSync(out) && fs.statSync(out).mtimeMs >= at) console.error(`---- ${d} said:\n` + fs.readFileSync(out, "utf8").split("\n").slice(-25).join("\n"));
    }
  }
  timed[name] = ((Date.now() - at) / 1000).toFixed(1);
}
const total = ((Date.now() - began) / 1000).toFixed(0);
const passed = results.filter((r) => r.ok).length;
console.log(`checks: ${passed} passed, ${results.length - passed} failed`);
console.log(failedParts.length ? `features e2e failed (${failedParts.join(", ")}) after ${total} s` : `features e2e passed in ${total} s (${Object.entries(timed).map(([k, v]) => `${k} ${v}s`).join(", ")})`);
process.exit(failedParts.length ? 1 : 0);
