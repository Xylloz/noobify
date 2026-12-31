// What 0.5.0-beta.12 brought, played out end to end on real noobifys (test runs, off the
// desktop, each in a settings folder of its own under a temp folder deleted after, silent,
// nothing on Discord, sealed: nothing goes to YouTube, Spotify or SoundCloud), driven by
// the test-only file of a build made for it (src/e2e.rs), as scripts/party-e2e.mjs is.
// It checks what each says it shows (`status`) and what it keeps in its settings folder:
// - Offline: going offline greys the streamed songs, a file of this PC's plays on and
//   skipping passes over the rest; back online, nothing is greyed; Work offline holds
//   across a restart.
// - The first screen: a fresh profile opens on a look and a name, then on the ways in, and
//   Back again; "YouTube & SoundCloud", "Skip setup" and "Offline & local folders" (with its
//   folder step) each reach the app, the last working offline; with no internet, what is
//   on this computer comes first.
// - Music folders: a folder added (`--add-folder`) or dropped (`--drop`) is kept: its songs
//   in "Local files" and in a playlist of its own, a new file in it comes in by itself,
//   and removing it does as src/folders.rs says; files dropped on a list go into it.
// - The Download button: a list of only this PC's files says "On this PC" ("On
//   this computer" on Linux, see src/os.rs).
// - A party hosted alone: one that played a song past 30 s has a recap, shown and kept in
//   parties.json; one started and ended at once has none.
// - The tour's radio step: what it says with liked songs and with none; offline, its Try
//   is greyed.
// And what 0.5.1 to 0.5.4-beta.5 brought that plays out on one noobify alone (what a
// party brings is scripts/party-e2e.mjs's):
// - A playlist exported as a folder (0.5.4-beta.5): cancelled half way it is offered to
//   be continued, on the page and after noobify was ended mid-export; continued, what is
//   there is skipped and the rest made; the playlist's own folder picked again is
//   carried on in place, never nested.
// - The song bank moved (0.5.2): to another folder and back with every song; and while
//   the folder it was put in is away (a drive unplugged), nothing is made afresh
//   anywhere, noobify says why, and the songs left there come over once it is back.
// - The speakers (0.5.0): the default device changed under a song, at other rates, while
//   it plays and while it is paused, and speakers that stop taking sound and take it
//   again: the song carries on from where it was each time (the test-only faults of
//   src/output.rs; no device of the PC's is touched).
// - Words in time with the song beside a music video (0.5.0, 0.5.1): the line lit
//   follows the song as it plays and where it is sought to, a video's pictures keep
//   coming beside it, and a switch to the video's sound asked while none of the song's
//   own is watched is let go, the song playing on unbroken.
// - What a returning listener's start asks of YouTube (0.5.0): with a month of plays
//   behind it and most of the hour's checks taken before, a start stops asking (the
//   count is said, and held under a ceiling), takes none of the checks kept for the songs played, and keeps the
//   hour's count across the restart. (Sealed: what would have been asked is counted at
//   the gate; nothing is asked of YouTube, and no limit is raised or stepped round.)
// - One song blended into the next (crossfade, 0.5.0): with it on, the next song is got
//   ready before this one ends, and takes over. (A party's blend, made by everyone in
//   the room at once, is the party test's to check.)
// The music is made here with ffmpeg (tagged MP3 and FLAC tones); the party needs a relay
// of its own (wrangler dev), never the deployed one.
//
//   cargo.exe build --release --features e2e --target-dir target/e2e
//   node scripts/features-e2e.mjs [--exe target/e2e/release/noobify.exe] [--port 8799] [--relay http://<wsl ip>:8799] [--only offline,welcome,...]
//
// On Linux itself (not WSL) it drives a Linux build the same way, with no desktop: under
// Xvfb, each noobify with speakers of its own that are no device at all (ALSA's `file`
// writing to a pipe this script empties at the pace speakers would: see `speakers`).
// The party's recap needs a relay: without `--relay`, and with no wrangler 4 on the
// machine, that part is said to be skipped, not failed.
//
//   cargo build --features e2e --target-dir target/e2e
//   xvfb-run -a node scripts/features-e2e.mjs [--exe target/e2e/debug/noobify] [--only export,storage,...]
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
// Linux itself, not WSL (where the Windows build is driven, as ever).
const LINUX = process.platform === "linux" && !process.env.WSL_DISTRO_NAME && !fs.existsSync("/proc/sys/fs/binfmt_misc/WSLInterop");
const THIS = LINUX ? "this computer" : "this PC";
const exe = path.resolve(repo, arg("--exe", LINUX ? "target/e2e/debug/noobify" : "target/e2e/release/noobify.exe"));
const port = Number(arg("--port", "8799"));
const only = arg("--only", "") ? arg("--only", "").split(",") : null;
let site = arg("--relay", "");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t = () => ((Date.now() - began) / 1000).toFixed(1).padStart(6);
const log = (...what) => console.log(t(), ...what);

if (!fs.existsSync(exe)) {
  console.error(`no ${exe}: build it with  ${LINUX ? "cargo build --features e2e --target-dir target/e2e" : "cargo.exe build --release --features e2e --target-dir target/e2e"}`);
  process.exit(2);
}
if (LINUX && !process.env.DISPLAY) {
  console.error("no display: run it under Xvfb,  xvfb-run -a node scripts/features-e2e.mjs");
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
// (Linux: the script's own helpers, each noobify's speakers.)
const helpers = [];
// A noobify ended at once, by its process id.
const kill = (pid) => {
  try {
    if (LINUX) process.kill(pid, "SIGKILL");
    else execFileSync("taskkill.exe", ["/PID", String(pid), "/F"], { stdio: "ignore", windowsHide: true });
  } catch {}
};
let wrangler = null;
let relayState = null;
let base = null;
const cleanUp = () => {
  for (const pid of running.splice(0)) kill(pid);
  for (const h of helpers.splice(0)) {
    try {
      h.kill("SIGKILL");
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

// A part that can't be run where this is run: said, and not failed.
class Skip extends Error {}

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

// Whether wrangler 4 is there to run a relay with (never fetched from here).
function wranglerHere() {
  try {
    execFileSync("npx", ["--no-install", "wrangler@4", "--version"], { cwd: path.join(repo, "relay"), stdio: "ignore", timeout: 30_000, windowsHide: true });
    return true;
  } catch {
    return false;
  }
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
  if (LINUX) return { win: os.tmpdir(), wsl: os.tmpdir() };
  const win = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", "[IO.Path]::GetTempPath()"], { windowsHide: true }).toString().trim();
  return { win, wsl: execFileSync("wslpath", ["-u", win], { windowsHide: true }).toString().trim() };
}

// A tagged tone, `secs` long, as MP3, FLAC or WAV (by the file's ending), at `hz`.
function tone(dir, file, { title, artist, album = "Tones", secs = 40, hz = 440 }) {
  fs.mkdirSync(`${base.wsl}/${dir}`, { recursive: true });
  const out = `${base.wsl}/${dir}/${file}`;
  const codec = file.endsWith(".flac") ? ["-c:a", "flac"] : file.endsWith(".wav") ? ["-c:a", "pcm_s16le"] : ["-c:a", "libmp3lame", "-b:a", "32k", "-id3v2_version", "3"];
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", `sine=frequency=${hz}:duration=${secs}`, "-ar", "22050", "-ac", "1", ...codec, "-metadata", `title=${title}`, "-metadata", `artist=${artist}`, "-metadata", `album=${album}`, out], { windowsHide: true });
  return `${winDir(dir)}${SEP}${file}`;
}
// A folder of the test's (given with `/`), and one of its paths, as noobify is told them.
const SEP = LINUX ? "/" : "\\";
const winDir = (dir) => (LINUX ? `${base.win}/${dir}` : `${base.win}\\${dir.replace(/\//g, "\\")}`);
// The same folder as this script reaches it.
const wslDir = (dir) => `${base.wsl}/${dir}`;

// ---- Speakers that are no device (Linux) ----
// A PC with no sound device (a build machine) opens none, and every song fails. Each
// noobify here is given ALSA's own `file` for its default speakers: what it plays goes
// to a pipe, as a WAV, and this helper empties the pipe at the pace the WAV's header
// says speakers would (a bare `null` device takes a song as fast as it is written, a
// 30 s one in under a second). No device, no daemon, nothing installed.
const SPEAKERS = `
import fs from "node:fs";
const fd = fs.openSync(process.argv[1], "r");
const chunk = Buffer.alloc(8192);
let head = Buffer.alloc(0), per = 0, began = 0n, taken = 0n;
for (;;) {
  const n = fs.readSync(fd, chunk, 0, per ? Math.max(64, Math.min(chunk.length, Math.round(per / 100))) : 44 - head.length, null);
  if (n === 0) { head = Buffer.alloc(0); per = 0; await new Promise((r) => setTimeout(r, 10)); continue; }
  if (!per) {
    head = Buffer.concat([head, chunk.subarray(0, n)]);
    if (head.length < 44) continue;
    per = head.readUInt32LE(28) || 352800;
    began = process.hrtime.bigint(); taken = 0n;
    continue;
  }
  taken += BigInt(n);
  const wait = Number(began + (taken * 1000000000n) / BigInt(per) - process.hrtime.bigint()) / 1e6;
  if (wait > 1) await new Promise((r) => setTimeout(r, wait));
}`;
function speakers(dir) {
  const pipe = `${dir}/speakers.fifo`;
  execFileSync("mkfifo", [pipe], { windowsHide: true });
  fs.writeFileSync(`${dir}/asound.conf`, `pcm.!default { type file slave.pcm { type null } file "${pipe}" format "wav" }\nctl.!default { type null }\n`);
  const helper = spawn(process.execPath, ["--input-type=module", "-e", SPEAKERS, pipe], { stdio: "ignore", windowsHide: true });
  helpers.push(helper);
  return `${dir}/asound.conf`;
}

// ---- The noobifys ----
let lastLaunch = 0;
class Noobify {
  // `fresh`: a profile as on a first start (the first screen); `args`: more for its
  // command line; `extra`: settings of its own.
  constructor(name, { fresh = false, args = [], extra = {} } = {}) {
    this.name = name;
    this.args = args;
    this.win = winDir(name);
    this.wsl = `${base.wsl}/${name}`;
    fs.mkdirSync(`${this.wsl}/noobify`, { recursive: true });
    if (LINUX) this.alsa = speakers(this.wsl);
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
    if (LINUX) {
      // Its settings, its caches and its home are the test's folder; its speakers the pipe.
      const own = { APPDATA: this.wsl, LOCALAPPDATA: this.wsl, HOME: this.wsl, XDG_CONFIG_HOME: this.wsl, XDG_DATA_HOME: this.wsl, XDG_CACHE_HOME: this.wsl, ALSA_CONFIG_PATH: this.alsa };
      const child = spawn(exe, ["--offscreen", "--trace", ...args], { env: { ...process.env, ...own, ...(site ? { NOOBIFY_RELAY: site } : {}) }, stdio: "ignore", windowsHide: true });
      this.exited = false;
      child.once("exit", () => (this.exited = true));
      child.once("error", () => (this.exited = true));
      this.pid = child.pid;
      running.push(this.pid);
      await this.saw(/ready$/, 60_000);
      return;
    }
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

  // Ended at once, as when the PC goes off: nothing is saved on the way out.
  async cut() {
    kill(this.pid);
    for (let i = 0; i < 60 && !this.gone(); i++) await sleep(250);
    if (!this.gone()) throw new Error(`${this.name} didn't end`);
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
    if (LINUX) return this.exited;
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
  // A fresh profile: a look and a name first, then where the music comes from, and Back
  // between them; "YouTube & SoundCloud" goes in.
  const wren = new Noobify("Wren", { fresh: true });
  await wren.start();
  let s = await wren.until((s) => s.shown.screen === "welcome" && s.shown.welcome === "make-it-yours", "shows the first screen");
  check(!wren.settings().tour_seen && !wren.settings().youtube_only, "a fresh profile opens on a look and a name, before anything about signing in");
  wren.say("click welcome continue");
  await wren.until((s) => s.shown.welcome === "all-ways", "goes on to the ways in");
  wren.say("click welcome back");
  await wren.until((s) => s.shown.welcome === "make-it-yours", "goes back to the look");
  wren.say("click welcome continue");
  await wren.until((s) => s.shown.welcome === "all-ways", "goes on again");
  check(true, "Continue goes on to the ways in, and Back to the look");
  wren.say("click welcome without");
  s = await wren.until((s) => s.shown.screen === "app", "goes into the app");
  check(!s.work_offline && s.net === "Up" && wren.settings().youtube_only === true && !wren.settings().work_offline, "YouTube & SoundCloud reaches the app, online, without Spotify from then on");
  await wren.quit();

  // "Skip setup" goes straight in from the first beat.
  const sky = new Noobify("Sky", { fresh: true });
  await sky.start();
  await sky.until((s) => s.shown.welcome === "make-it-yours", "shows the first screen");
  sky.say("click welcome skip");
  s = await sky.until((s) => s.shown.screen === "app", "goes into the app");
  check(!s.work_offline && sky.settings().youtube_only === true, "Skip setup goes straight in, without Spotify");
  await sky.quit();

  // "Offline & local folders": the folder step (the test's folders offered: one
  // called Downloads unticked), Start Listening, and in, on "Local files" as it fills.
  const olive = new Noobify("Olive", { fresh: true, args: ["--suggest-folders", `${music.a.dir};${music.downloads}`] });
  await olive.start();
  await olive.until((s) => s.shown.screen === "welcome", "shows the first screen");
  olive.say("click welcome continue");
  olive.say("click welcome offline");
  s = await olive.until((s) => s.shown.screen === "welcome-folders", "shows the folder step");
  // (Work offline is set once the folder step is done, not at the pick: see welcome.rs.)
  check(!olive.settings().work_offline, "Offline & local folders asks where the music is, and Work offline waits for that step");
  olive.say("click folders start");
  s = await olive.until((s) => s.shown.screen === "app" && same(listOf(s, "Local files"), music.a.songs), "goes in with the folder's songs", 30_000);
  check(same(s.music_folders, [music.a.dir]), `Start Listening keeps the ticked folder only, not Downloads (${s.music_folders})`);
  check(s.work_offline && olive.settings().work_offline === true, "it reaches the app working offline, kept in its settings");
  check(/Local files/.test(s.shown.download || ""), `it opens on "Local files" (${s.shown.download})`);
  await olive.quit();
  await olive.start();
  s = await olive.until((s) => s.shown.screen === "app", "goes into the app");
  check(s.work_offline && s.net === "WorkingOffline", "Work offline holds across a restart");
  await olive.quit();

  // With no internet as it opens, offline comes first, and "YouTube & SoundCloud" waits.
  const nell = new Noobify("Nell", { fresh: true, args: ["--pretend-offline"] });
  await nell.start();
  await nell.until((s) => s.shown.welcome === "make-it-yours", "shows the first screen");
  nell.say("click welcome continue");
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
  check(s.shown.download === `Local files: On ${THIS}`, `a list of only this PC's files says On ${THIS} (${s.shown.download})`);
  fay.say("click open AlbumA");
  s = await fay.until((s) => /^AlbumA: /.test(s.shown.download || ""), "opens AlbumA");
  check(s.shown.download === `AlbumA: On ${THIS}`, `so does a folder's own playlist (${s.shown.download})`);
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
  if (!site && LINUX && !wranglerHere()) throw new Skip("it needs a relay of its own: no wrangler 4 on this machine (or pass --relay)");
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
  const tia = new Noobify("Tia", { args: ["--tour", "4"] });
  await tia.start();
  let s = await tia.until((s) => /^radio /.test(s.shown.tour || ""), "shows the radio step");
  check(s.shown.tour === "radio None", `with nothing liked, the radio step says to like songs first (${s.shown.tour})`);
  await tia.quit();
  // A file dropped on Liked Songs: Try it is offered; greyed offline, and a click does nothing.
  const lux = new Noobify("Lux", { args: ["--tour", "4", "--drop", music.a.files[0], "--into", "liked"] });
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

// ---- A playlist exported as a folder (0.5.1 on) ----
// The export shown by the window, as JSON (see e2e.rs, `shown.export`).
const exportOf = (s) => JSON.parse(s.shown.export || "{}");
const filesIn = (dir, end) => (fs.existsSync(dir) ? fs.readdirSync(dir).filter((f) => f.endsWith(end)) : []);
// A song of the test's that is streamed (never one of the party test's `youtube:e2e…`).
const streamed = (tag, i) => `youtube:${tag}${String(i).padStart(2, "0")}${"x".repeat(9 - tag.length)}`;

part("export", async () => {
  const SONGS = 24;
  const eve = new Noobify("Eve");
  await eve.start();
  // A playlist of streamed songs, each one's audio in the bank already (nothing is fetched).
  const wav = tone("Bank", "long.wav", { title: "Long", artist: "Tone L", secs: 120, hz: 392 });
  for (let i = 1; i <= SONGS; i++) {
    const song = `${streamed("xp", i)}|Tone L|Long ${String(i).padStart(2, "0")}|120`;
    eve.say(`rl-bank ${song}|${wav}`);
    eve.say(`listadd Roadtrip|${song}`);
  }
  await eve.until((s) => listOf(s, "Roadtrip")?.length === SONGS, "has the playlist", 60_000);
  eve.say("click open Roadtrip");
  await eve.until((s) => /^Roadtrip: /.test(s.shown.download || ""), "opens the playlist");
  fs.mkdirSync(wslDir("Exports"), { recursive: true });
  const root = winDir("Exports");
  const target = `${wslDir("Exports")}/Roadtrip`;
  const kept = () => findUnder(eve.wsl, "pending_export.json");
  // Its status, asked as fast as it answers, until `f` holds of the export.
  const exporting = async (f, what, ms = 60_000) => {
    const end = Date.now() + ms;
    let x;
    while (Date.now() < end) {
      x = exportOf(await eve.status());
      if (f(x)) return x;
    }
    throw new Error(`Eve: never ${what}; last export ${JSON.stringify(x)}`);
  };

  // Export folder, as MP3, into a folder picked; cancelled a few songs in.
  eve.say(`click export mp3 ${root}`);
  await exporting((x) => x.job && x.job.current >= 2, "exports its first songs");
  eve.say("click export-cancel");
  let x = await exporting((x) => !x.job && !x.picking && x.toast, "ends the export cancelled");
  const first = filesIn(target, ".mp3").length;
  check(/cancelled/.test(x.toast) && first > 0 && first < SONGS, `Cancel ends the export part way, and says so (${first} of ${SONGS}: ${x.toast})`);
  check(filesIn(target, ".part").length === 0, "a cancelled export leaves no half-written file");
  check(x.pending && x.pending.name === "Roadtrip" && x.pending.dir.endsWith("Roadtrip") && !!kept(), `what is left to do is kept, for the folder it went to (${x.pending?.dir})`);
  // Continue export says how many are there already, and takes up where it stopped.
  let s = await eve.until((s) => new RegExp(` ${first} of ${SONGS} already exported`).test(s.shown.continue || ""), `offers Continue export with ${first} of ${SONGS} done`, 20_000);
  check(s.shown.continue.includes("(MP3)") || /mp3/i.test(s.shown.continue), `Continue export says the folder and the format (${s.shown.continue})`);
  eve.say("click continue");
  await exporting((x) => x.job && x.job.current >= first + 3, "carries on with the rest");
  // The PC goes off in the middle of it.
  await eve.cut();
  await sleep(1500);
  const second = filesIn(target, ".mp3").length;
  check(second > first && second < SONGS && !!kept(), `cut off part way through continuing (${second} of ${SONGS}), what is left is still kept`);
  await eve.start();
  eve.say("click open Roadtrip");
  const already = new RegExp(` (\\d+) of ${SONGS} already exported`);
  s = await eve.until((s) => already.test(s.shown.continue || ""), "offers Continue export after a restart", 30_000);
  const said = Number(s.shown.continue.match(already)[1]);
  check(said >= second && said < SONGS, `after a restart Continue export is still offered, with what is there counted (${said} of ${SONGS})`);
  eve.say("click continue");
  x = await exporting((x) => !x.job && x.notice && !x.pending, "finishes the export", 120_000);
  check(filesIn(target, ".mp3").length === SONGS && filesIn(target, ".part").length === 0, `continued to the end, every song is there once (${filesIn(target, ".mp3").length} MP3s)`);
  check(fs.existsSync(`${target}/playlist.m3u8`) && fs.existsSync(`${target}/noobify-playlist.json`), "with its playlist.m3u8 and noobify-playlist.json");
  const listed = fs.readFileSync(`${target}/playlist.m3u8`, "utf8").split("\n").filter((l) => l.trim().endsWith(".mp3")).length;
  check(listed === SONGS, `the playlist file lists every song (${listed})`);
  check(!fs.existsSync(`${target}/Roadtrip`) && fs.readdirSync(wslDir("Exports")).length === 1, "Continue export went straight to the folder: none inside it, none beside it");
  check(!kept(), "done, nothing is left to continue");
  s = await eve.until((s) => (s.shown.continue || "") === "", "no longer offers Continue export");
  check(true, "and Continue export is no longer offered");
  // The playlist's own folder picked (not its parent): it is used as it is.
  eve.say(`click export mp3 ${root}${SEP}Roadtrip`);
  x = await exporting((x) => !x.job && !x.picking && x.notice && /skipped|already/i.test(x.toast || ""), "exports into the folder picked", 60_000);
  check(!fs.existsSync(`${target}/Roadtrip`) && filesIn(target, ".mp3").length === SONGS, `the playlist's own folder picked is exported into, not nested in (${x.toast})`);
  check(eve.settings().export_dir === root, `and the next dialog opens at its parent (${eve.settings().export_dir})`);
  await eve.quit();
});

// ---- The song bank moved, and its drive unplugged (0.5.2 on) ----
part("storage", async () => {
  const sam = new Noobify("Sam");
  await sam.start();
  const wav = tone("Bank", "short.wav", { title: "Short", artist: "Tone S", secs: 30, hz: 523 });
  const songs = [1, 2, 3].map((i) => `${streamed("st", i)}|Tone S|Short ${i}|30`);
  for (const song of songs) sam.say(`rl-bank ${song}|${wav}`);
  let s = await sam.until((s) => s.bank.songs === 3, "has its songs in the bank");
  const home = s.bank.dir;
  check(!s.bank.custom && s.bank.ready && /songbank$/.test(home), `the bank starts beside the settings (${home})`);
  const audioIn = (dir) => filesIn(dir, ".audio").length;
  const homeHere = `${sam.wsl}/noobify/songbank`;

  // Moved to another drive (a folder of the test's stands for one).
  fs.mkdirSync(wslDir("DriveD"), { recursive: true });
  sam.say(`bankmove ${winDir("DriveD")}`);
  let m = await sam.saw(/bank (moved|stayed) (.*)$/, 60_000);
  s = await sam.until((s) => !s.bank.moving, "ends the move");
  check(m[1] === "moved" && s.bank.custom && s.bank.dir === `${winDir("DriveD")}${SEP}songbank` && s.bank.songs === 3, `Move… puts the songs in a songbank folder of the place picked (${m[2]})`);
  check(audioIn(`${wslDir("DriveD")}/songbank`) === 3 && audioIn(homeHere) === 0 && s.bank.left_in === "", "every song came over, none left behind");
  check(sam.settings().bank_dir === s.bank.dir, "the place is kept in its settings");
  sam.say(`rl-play ${songs[0]}`);
  s = await sam.until((s) => s.sounds && s.uri === streamed("st", 1) && !s.failed, "plays a song from the new place", 30_000);
  check(true, "a song plays from where the bank now is");
  sam.say("stop");
  await sam.saw(/stopped/);
  // (The player lets go of the song's file a moment after: one in use stays behind.)
  await sleep(3000);

  // The drive unplugged: nothing is written, and the bank is never made afresh elsewhere.
  fs.renameSync(wslDir("DriveD"), wslDir("DriveD-away"));
  s = await sam.until((s) => !s.bank.ready, "sees the drive is gone");
  check(/isn't connected/.test(s.bank.trouble || "") && s.bank.dir.includes("DriveD"), `its drive unplugged, it says so, and the bank stays where it was put (${s.bank.trouble})`);
  await sam.quit();
  await sam.start();
  await sleep(4000);
  s = await sam.status();
  check(!s.bank.ready && s.bank.custom && !fs.existsSync(wslDir("DriveD")) && audioIn(homeHere) === 0, "across a restart: still not connected, its folder not made again, nothing put back beside the settings");

  // Another place picked meanwhile: songs go there, and the old ones follow once the
  // drive is back.
  fs.mkdirSync(wslDir("DriveE"), { recursive: true });
  sam.say(`bankmove ${winDir("DriveE")}`);
  m = await sam.saw(/bank (moved|stayed) (.*)$/, 60_000);
  s = await sam.until((s) => s.bank.ready, "has a bank again");
  check(m[1] === "moved" && /come over by themselves once/.test(m[2]) && s.bank.dir === `${winDir("DriveE")}${SEP}songbank` && s.bank.left_in.includes("DriveD"), `another place picked while it is unplugged is used from now on, the old songs to follow (${m[2]})`);
  await sam.quit();
  fs.renameSync(wslDir("DriveD-away"), wslDir("DriveD"));
  await sam.start();
  s = await sam.until((s) => s.bank.songs === 3 && s.bank.left_in === "", "brings over the songs left on the drive", 60_000);
  check(audioIn(`${wslDir("DriveE")}/songbank`) === 3 && audioIn(`${wslDir("DriveD")}/songbank`) === 0, "the drive back, the songs left on it come over by themselves");
  sam.say(`rl-play ${songs[1]}`);
  await sam.until((s) => s.sounds && s.uri === streamed("st", 2) && !s.failed, "plays one of them", 30_000);
  check(true, "and play");
  sam.say("stop");
  await sam.saw(/stopped/);
  // (The player lets go of the song's file a moment after: one in use stays behind.)
  await sleep(3000);

  // Reset to default.
  sam.say("bankmove default");
  m = await sam.saw(/bank (moved|stayed) (.*)$/, 60_000);
  s = await sam.until((s) => !s.bank.moving && !s.bank.custom && s.bank.songs === 3, "is back at the default, with its songs", 30_000);
  check(m[1] === "moved" && s.bank.dir === home && s.bank.songs === 3 && audioIn(homeHere) === 3 && sam.settings().bank_dir === "", `Reset to default brings them back beside the settings (${m[2]})`);
  await sam.quit();
});

// ---- The speakers changed, or stuck, under a song (0.5.0 on) ----
part("speakers", async () => {
  const dot = new Noobify("Dot");
  await dot.start();
  dot.say(`playfiles ${music.a.files[0]}|${music.a.files[1]}`);
  let s = await dot.until((s) => s.sounds && s.at_ms > 1500, "plays a file", 30_000);
  // The default device changed to one at another rate: the song plays on from where it was.
  for (const rate of [48000, 16000, 44100]) {
    const before = s.at_ms;
    dot.say(`device-switch ${rate}`);
    await dot.saw(new RegExp(`speakers opened output ${rate}`), 20_000);
    s = await dot.until((s) => s.sounds && s.at_ms > before + 1000, `plays on at ${rate}`, 20_000);
    check(s.device_rate === rate && !s.failed && s.playing === music.a.songs[0] && s.at_ms < before + 12_000, `speakers changed to ${rate} Hz: opened again there, the song plays on from where it was (${before} to ${s.at_ms} ms)`);
  }
  // Changed while paused: it stays paused, and resumes where it was.
  dot.say("pause");
  s = await dot.until((s) => s.paused, "pauses");
  const held = s.at_ms;
  dot.say("device-switch 48000");
  await sleep(2500);
  s = await dot.status();
  check(s.paused && Math.abs(s.at_ms - held) < 600, `speakers changed under a paused song: it stays paused where it was (${held}, ${s.at_ms})`);
  dot.say("resume");
  s = await dot.until((s) => !s.paused && s.sounds && s.at_ms > held + 800, "resumes", 20_000);
  check(!s.failed && s.at_ms < held + 12_000 && s.playing === music.a.songs[0], `and resumes from there on the new speakers (${s.at_ms})`);
  // The speakers take no sound for a while: the song isn't failed or skipped, and once
  // they take it again it plays on from where its sound stopped, not from where the
  // clock had run to meanwhile.
  const stuck = (await dot.status()).at_ms;
  dot.say("device-wedge on");
  s = await dot.until((s) => s.device_wedged, "has its speakers stuck");
  await sleep(6000);
  s = await dot.status();
  check(!s.failed && s.playing === music.a.songs[0], "speakers stuck for six seconds: the song isn't failed or skipped");
  // (Not a check: while they are stuck the place shown runs on though nothing is heard.)
  log(`note: speakers stuck at ${stuck} ms, the place shown six seconds on is ${s.at_ms} ms`);
  dot.say("device-wedge off");
  await dot.until(() => /audio: clock corrected by -\d+ ms/.test(dot.trace()), "puts its clock right once they take sound", 30_000);
  s = await dot.until((s) => !s.device_wedged && s.sounds && s.at_ms > stuck + 1000 && s.at_ms < stuck + 6000, "plays on from where the sound stopped", 30_000);
  check(!s.failed && s.playing === music.a.songs[0], `unstuck, the song plays on from where its sound stopped (${stuck} ms, now ${s.at_ms} ms)`);
  dot.say("device-switch own");
  await sleep(1500);
  const own = (await dot.status()).at_ms;
  s = await dot.until((s) => s.sounds && s.at_ms > own + 1000, "plays on its own speakers again", 20_000);
  check(!s.failed, "back on the PC's own speakers it plays on");
  await dot.quit();
});

// ---- Words in time beside a music video, and the sound switched (0.5.3 on) ----
part("video", async () => {
  fs.mkdirSync(wslDir("Clips"), { recursive: true });
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=90", "-c:v", "libx264", "-pix_fmt", "yuv420p", `${wslDir("Clips")}/clip.mp4`], { windowsHide: true });
  const vera = new Noobify("Vera");
  await vera.start();
  vera.say(`playfiles ${music.a.files[0]}`);
  let s = await vera.until((s) => s.sounds && s.at_ms > 1000, "plays a file", 30_000);
  vera.say("click now");
  // (Asked after whatever the song's own words came to, so these are the ones shown: a
  // slow answer took their place.)
  await vera.until(() => /lyrics: \d+ lines from/.test(vera.trace()), "looks for the song's own words", 60_000);
  await sleep(1000);
  vera.say("lyrics 0 first words|6000 second words|12000 third words|30000 last words");
  await vera.saw(/lyrics 4 lines/);
  const lit = (words, ms = 15_000) => vera.until((s) => s.shown.lyric === words, `lights "${words}" (${words})`, ms);
  vera.say("seek 7000");
  await lit("1 second words");
  check(true, "the line lit is the one the song is at");
  await lit("2 third words", 12_000);
  check(true, "and the next line lights as the song reaches it");
  // A music video beside them: the words keep their time, forwards and back.
  vera.say(`playvideo 320x180@25 ${winDir("Clips")}${SEP}clip.mp4`);
  await vera.saw(/video started/);
  await vera.saw(/video shows 320x180/, 30_000);
  s = await vera.until((s) => s.video && s.video.frames > 20 && !s.video.failed, "shows the video's pictures", 30_000);
  check(true, `a music video shows beside the words (${s.video.frames} pictures)`);
  vera.say("seek 31000");
  await lit("3 last words");
  vera.say("seek 1000");
  s = await lit("0 first words");
  const pictures = s.video.frames;
  s = await vera.until((s) => s.video && s.video.frames > pictures + 20 && !s.video.failed, "goes on showing pictures", 15_000);
  check(s.sounds && !s.failed, "with the video on, a seek forwards and one back each light the right line, and the pictures go on");
  // The song's sound switched to its video's, and back: asked while this video isn't
  // one whose own sound plays, each is let go of, and the song is never broken.
  const switches = s.revoices;
  for (const [n, to] of [[1, "video"], [2, "song"]]) {
    const before = (await vera.status()).at_ms;
    vera.say(`revoice ${to}`);
    await vera.saw(new RegExp(`revoice asked ${to}`));
    s = await vera.until((s) => s.revoices === switches + n, `settles the switch to the ${to}'s sound`);
    await sleep(1500);
    s = await vera.status();
    check(s.sounds && !s.failed && s.playing === music.a.songs[0] && s.at_ms > before && s.at_ms < before + 8000, `asked for the ${to}'s sound: the song plays on unbroken (${before} to ${s.at_ms} ms)`);
  }
  vera.say("video off");
  const off = await vera.saw(/video off (\d+)/);
  s = await vera.until((s) => s.sounds && !s.video, "plays on without the video");
  check(Number(off[1]) > 20 && !s.failed, `the video let go, the song plays on (${off[1]} pictures shown)`);
  await vera.quit();
});

// ---- What a returning listener's start asks of YouTube (0.5.4 on) ----
// Every run here is sealed: nothing reaches YouTube. What passed its gate (and so
// would have been asked) is counted, and the hour's checks are the real ones, read
// as they are: the test never raises, resets or goes round them.
part("budget", async () => {
  const AN_HOUR = 60;
  const KEPT_FOR_SONGS = 20;
  const A_SONG = 4;
  const START_CEILING = 270;
  const now = Math.floor(Date.now() / 1000);
  const heard = Array.from({ length: 40 }, (_, i) => ({ uri: streamed("bg", i + 1), name: `Heard ${i + 1}`, artists: `Artist ${(i % 8) + 1}`, credits: [[`Artist ${(i % 8) + 1}`, ""]], album: "Album", album_id: "", duration_ms: 200_000 }));
  // A profile that has been listened with: its history, its listens, and an hour in
  // which `taken` checks were asked already.
  const returning = (name, taken) => {
    const n = new Noobify(name);
    fs.writeFileSync(`${n.wsl}/noobify/history.json`, JSON.stringify(heard.map((t, i) => [now - 600 - i * 900, t])));
    fs.writeFileSync(`${n.wsl}/noobify/plays.jsonl`, heard.flatMap((t, i) => [0, 1, 2].map((k) => JSON.stringify({ at: now - 600 - i * 900 - k * 86_400, ms: 180_000, uri: t.uri, name: t.name, artist: t.artists, album: t.album, dur: t.duration_ms }))).join("\n") + "\n");
    fs.writeFileSync(`${n.wsl}/noobify/youtube-checks.json`, JSON.stringify({ times: Array.from({ length: taken }, (_, i) => now - 1800 + i * 10), hold: 0, songs: [] }));
    return n;
  };
  const checksKept = (n) => JSON.parse(fs.readFileSync(`${n.wsl}/noobify/youtube-checks.json`, "utf8"));
  // Its status once what it asks at the start has settled (the count the same for 6 s).
  const settled = async (n) => {
    let s = await n.until((s) => s.shown.screen === "app", "goes into the app");
    for (let same = 0, last = -1; same < 4; ) {
      await sleep(1500);
      s = await n.status();
      same = s.yt.attempts === last ? same + 1 : 0;
      last = s.yt.attempts;
    }
    return s;
  };

  // 38 of the hour's 60 taken: two are left for what is only listed, the last twenty
  // are the songs'.
  const rita = returning("Rita", 38);
  await rita.start();
  let s = await settled(rita);
  log(`budget: a returning start asked YouTube ${s.yt.attempts} times; ${s.yt.checks_used} of the hour's checks taken`);
  // (No rule of noobify's caps a start's requests as the hour's checks are capped: the
  // ceiling is twice what 0.5.4-beta.5 asked here, 135, so a start that grows is seen.)
  check(s.yt.attempts <= START_CEILING, `a returning listener's start stops asking, within ${START_CEILING} requests (${s.yt.attempts})`);
  check(s.yt.checks_used >= 38 && s.yt.checks_used <= AN_HOUR - KEPT_FOR_SONGS, `the start's own checks stop short of the last ${KEPT_FOR_SONGS}, kept for songs played (${s.yt.checks_used} taken)`);
  check(s.yt.listed_left === AN_HOUR - KEPT_FOR_SONGS - s.yt.checks_used && !s.yt.limited, `what is left for what is only listed is counted from there (${s.yt.listed_left})`);
  // A song played may take from the last twenty: never more than its four.
  const wav = tone("Bank", "budget.wav", { title: "Budget", artist: "Artist 1", secs: 30, hz: 587 });
  rita.say(`rl-bank ${heard[0].uri}|Artist 1|Heard 1|30|${wav}`);
  rita.say(`rl-play ${heard[0].uri}|Artist 1|Heard 1|30`);
  await rita.until((s) => s.sounds && s.uri === heard[0].uri, "plays a song", 30_000);
  await sleep(6000);
  const after = await rita.status();
  check(after.yt.checks_used - s.yt.checks_used <= A_SONG && after.yt.checks_used <= AN_HOUR, `a song played takes no more than its ${A_SONG} checks (${after.yt.checks_used - s.yt.checks_used})`);
  await rita.quit();
  // A restart gives no fresh hour.
  const kept = checksKept(rita);
  check(kept.times.length === after.yt.checks_used && kept.songs.length <= A_SONG, `the hour's checks are kept as it closes (${kept.times.length}, ${kept.songs.length} for the song)`);
  await rita.start();
  s = await settled(rita);
  check(s.yt.checks_used >= after.yt.checks_used && s.yt.checks_used <= Math.max(after.yt.checks_used, AN_HOUR - KEPT_FOR_SONGS), `a restart gives no fresh hour: ${s.yt.checks_used} still taken, none more for what is listed`);
  await rita.quit();

  // The hour all taken: the start takes no check at all.
  const zed = returning("Zed", AN_HOUR);
  await zed.start();
  s = await settled(zed);
  check(s.yt.checks_used === AN_HOUR && s.yt.listed_left === 0 && checksKept(zed).times.length === AN_HOUR, `with the hour's checks all taken, a start takes none (${s.yt.checks_used})`);
  check(s.yt.attempts <= START_CEILING, `and its start stays within ${START_CEILING} requests too (${s.yt.attempts})`);
  await zed.quit();
});

// ---- One song blended into the next (crossfade, 0.5.0 on) ----
part("blend", async () => {
  const kit = new Noobify("Kit", { extra: { crossfade_secs: 6 } });
  await kit.start();
  kit.say(`playfiles ${music.c.files[0]}|${music.c.files[1]}`);
  let s = await kit.until((s) => s.sounds && s.playing === music.c.songs[0], "plays the first file", 30_000);
  await kit.until(() => /audio: \S+ got ready to come in at \d+ ms/.test(kit.trace()), "gets the next song ready to blend in", 30_000);
  check(true, "with crossfade on, the next song is got ready to come in before this one ends");
  await kit.until(() => /audio: handing over to the next song/.test(kit.trace()), "hands over to the next song", 30_000);
  s = await kit.until((s) => s.playing === music.c.songs[1] && s.sounds && s.at_ms > 1500, "plays the second file", 30_000);
  check(!s.failed, `the first song blends into the second, which plays on (${s.at_ms} ms in)`);
  await kit.quit();
});

// ---- Run ----
const timed = {};
try {
  const temp = windowsTemp();
  const dir = `noobify-features-${Math.random().toString(36).slice(2, 10)}`;
  base = { win: `${temp.win.replace(/[\\/]$/, "")}${SEP}${dir}`, wsl: `${temp.wsl.replace(/\/$/, "")}/${dir}` };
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
const skipped = [];
for (const { name, f } of parts) {
  if (only && !only.includes(name)) continue;
  const at = Date.now();
  const before = running.length;
  log(`---- ${name}`);
  try {
    await f();
  } catch (e) {
    if (e instanceof Skip) {
      log("SKIP", name, e.message);
      skipped.push(name);
      continue;
    }
    if (!results.length || results[results.length - 1].ok) results.push({ ok: false, what: `${name}: ${e.message}` });
    console.error(t(), "FAIL", name, e.message);
    failedParts.push(name);
    // What each noobify still running said last, then it's ended.
    for (const pid of running.splice(before)) kill(pid);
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
// Each part and how it went, one a line.
for (const { name } of parts) {
  if (only && !only.includes(name)) continue;
  console.log(`part ${name.padEnd(9)} ${skipped.includes(name) ? "SKIPPED" : failedParts.includes(name) ? "FAILED" : "passed"}${timed[name] ? ` (${timed[name]} s)` : ""}`);
}
if (skipped.length) console.log(`not run here: ${skipped.join(", ")}`);
console.log(failedParts.length ? `features e2e failed (${failedParts.join(", ")}) after ${total} s` : `features e2e passed in ${total} s (${Object.entries(timed).map(([k, v]) => `${k} ${v}s`).join(", ")})`);
process.exit(failedParts.length ? 1 : 0);
