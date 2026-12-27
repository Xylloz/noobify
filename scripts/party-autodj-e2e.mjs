// A listening party's blends played out end to end: a host whose crossfade is Auto (DJ)
// and its guests, real noobifys (test runs, off the desktop, each in a settings folder of
// its own under a temp folder deleted after, silent, nothing on Discord, sealed: nothing
// goes to YouTube, Spotify or SoundCloud), against a relay of their own that this script
// starts on this machine's loopback (wrangler dev) and nothing else: never the deployed
// one. Driven by the test-only file of a build made for it (src/e2e.rs), as
// scripts/party-e2e.mjs and scripts/features-e2e.mjs are; what each noobify did is read
// from what it says there (`e2e-out.txt`) and from its trace (`--trace`, `trace.log`).
//
// The cases (`--only`), each a party of its own:
// - blend: the host's Auto (DJ) blend is made by each guest at the same moment, the way
//   the host named, and they are in step in the next song; and again into the one after.
// - cue: what a guest makes of the host's word of a blend as it changes: named again
//   when the host jumps, and made where it was moved to; and a skip before a blend
//   named plays the next song as any, the blend named never made after it.
// - resume: the host pauses a few seconds before the blend and plays on: no blend is
//   made at the moment first named, every guest plays on with the host, still in the
//   party, and the blend, named again, is made by everyone.
// - leave: the host leaves the party to its next host mid-blend: the song blended into
//   plays on for everyone, not started again, and the party goes on to its next song.
// - end: the host ends the party mid-blend: every guest is out of it, playing nothing of
//   the party's twice, with nothing left to blend.
// - cut: the host's noobify is ended at once mid-blend (as a PC going off): as `leave`.
// - gone: the host's noobify is ended at once before a blend it named: no guest makes
//   that blend, and the party goes on under its next host.
// - slow: a guest whose next song isn't ready when the blend is due never blends late:
//   it plays that song once the room does, once, from where the room is.
// - late: a guest let in a moment before the blend, the host's word of it there before
//   the guest plays anything: it ends in the next song once, in step, whichever way.
//
// Linux only (a party's noobifys are desktop ones; the Windows run is party-e2e.mjs's):
// with no display, under an Xvfb of its own; each noobify with speakers that are no
// device at all (as scripts/features-e2e.mjs gives them).
//
//   cargo build --features e2e --target-dir target/e2e
//   node scripts/party-autodj-e2e.mjs [--exe target/e2e/debug/noobify] [--only blend,cue,...] [--runs 5] [--port 8831] [--keep]
//
// `--runs N` plays each case N times and says how many passed (for finding flakes);
// `--keep` leaves a failed run's folders where they are, and says where.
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
const LINUX = process.platform === "linux" && !process.env.WSL_DISTRO_NAME && !fs.existsSync("/proc/sys/fs/binfmt_misc/WSLInterop");
const exe = path.resolve(repo, arg("--exe", "target/e2e/debug/noobify"));
const port = Number(arg("--port", "8831"));
const runs = Math.max(1, Number(arg("--runs", "1")));
const only = arg("--only", "") ? arg("--only", "").split(",") : null;
const keep = process.argv.includes("--keep");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t = () => ((Date.now() - began) / 1000).toFixed(1).padStart(6);
const log = (...what) => console.log(t(), ...what);

if (!LINUX) {
  console.error("Linux only: on Windows (from WSL) a party is played out by scripts/party-e2e.mjs");
  process.exit(2);
}
if (!fs.existsSync(exe)) {
  console.error(`no ${exe}: build it with  cargo build --features e2e --target-dir target/e2e`);
  process.exit(2);
}

// How far apart two noobifys may be in a song they blended into together and still be
// in step (ms): what the room's clock is known to here, and what a status is said within.
const STEP_MS = 350;
// And in a song each started as any song the room plays, placed where the room is (ms):
// well inside what noobify itself lets a guest be off by before it is placed again
// (2.5 s, see `along::carry_out`).
const PLACED_MS = 1000;
// And where the host just jumped to (ms): as far as noobify lets a guest be off before
// it places it again.
const REPLACED_MS = 2500;
// How far a song may have moved from where it was, played on unbroken (ms).
const UNBROKEN_MS = 700;

// ---- What is cleaned up however it ends ----
// (Only what this script started, each by its own process id: see `started`.)
const running = [];
const helpers = [];
let wrangler = null;
let display = null;
let relayState = null;
let base = null;
let keeping = false;
// Every process started here, by id, as it starts (kept beside the run's folders).
const started = (what, pid) => {
  if (base) fs.appendFileSync(`${base}/pids.txt`, `${pid} ${what}\n`);
};
const kill = (pid) => {
  try {
    process.kill(pid, "SIGKILL");
  } catch {}
};
const cleanUp = () => {
  for (const pid of running.splice(0)) kill(pid);
  for (const h of helpers.splice(0)) {
    try {
      h.kill("SIGKILL");
    } catch {}
  }
  if (wrangler) {
    // (Its own group: wrangler, and the workerd it runs.)
    try {
      process.kill(-wrangler.pid, "SIGTERM");
    } catch {}
    wrangler = null;
  }
  if (display) {
    try {
      display.kill("SIGTERM");
    } catch {}
    display = null;
  }
  if (relayState) {
    fs.rmSync(relayState, { recursive: true, force: true });
    relayState = null;
  }
  if (base && base.includes("noobify-autodj-") && !keeping) fs.rmSync(base, { recursive: true, force: true });
};
process.on("exit", cleanUp);
process.on("SIGINT", () => process.exit(130));
process.on("SIGTERM", () => process.exit(143));

// ---- A display of its own (with none given) ----
async function startDisplay() {
  if (process.env.DISPLAY) return process.env.DISPLAY;
  // (Xvfb picks a free number, and says it on the descriptor given.)
  display = spawn("Xvfb", ["-displayfd", "3", "-screen", "0", "1280x800x24", "-nolisten", "tcp"], { stdio: ["ignore", "ignore", "ignore", "pipe"], windowsHide: true });
  started("Xvfb", display.pid);
  let said = "";
  display.stdio[3].on("data", (d) => (said += d));
  display.once("error", () => (said = "none\n"));
  for (let i = 0; i < 100 && !said.includes("\n"); i++) await sleep(100);
  if (!/^\d+\n/.test(said)) throw new Error("no display: Xvfb didn't start (or run it under one:  xvfb-run -a node scripts/party-autodj-e2e.mjs)");
  return `:${said.trim()}`;
}

// ---- The relay: this machine's own, on its loopback, and no other ----
let site = "";
async function freePort() {
  for (let p = port; p < port + 20; p++) {
    const free = await new Promise((ok) => {
      const s = net.createServer().once("error", () => ok(false)).once("listening", () => s.close(() => ok(true)));
      s.listen(p, "127.0.0.1");
    });
    if (free) return p;
  }
  throw new Error(`no free port from ${port}`);
}

// How wrangler 4 is run here: as the other tests run it, or (where npx won't answer for
// one it has already fetched) from where npx keeps it. Never fetched from here.
function wranglerCommand() {
  const cwd = path.join(repo, "relay");
  try {
    execFileSync("npx", ["--no-install", "wrangler@4", "--version"], { cwd, stdio: "ignore", timeout: 60_000, windowsHide: true });
    return ["npx", ["--no-install", "wrangler@4"]];
  } catch {}
  const kept = path.join(os.homedir(), ".npm", "_npx");
  for (const dir of fs.existsSync(kept) ? fs.readdirSync(kept) : []) {
    const bin = path.join(kept, dir, "node_modules", ".bin", "wrangler");
    try {
      if (/^4\./.test(JSON.parse(fs.readFileSync(path.join(kept, dir, "node_modules", "wrangler", "package.json"), "utf8")).version) && fs.existsSync(bin)) return [bin, []];
    } catch {}
  }
  throw new Error("no wrangler 4 here: fetch it once with  (cd relay && npx wrangler@4 --version)");
}

async function startRelay() {
  const [cmd, first] = wranglerCommand();
  const p = await freePort();
  relayState = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-autodj-relay-"));
  // (Nothing of it leaves this machine: local, on the loopback, saying nothing of itself.)
  wrangler = spawn(cmd, [...first, "dev", "--port", String(p), "--ip", "127.0.0.1", "--var", "EMPTY_MS:6000", "--persist-to", relayState, "--show-interactive-dev-session=false"], { cwd: path.join(repo, "relay"), detached: true, env: { ...process.env, WRANGLER_SEND_METRICS: "false" }, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
  started("wrangler", wrangler.pid);
  let said = "";
  // (What it says is kept beside a failed run's folders, with `--keep`.)
  const says = (d) => {
    said += d;
    if (keep && base) fs.appendFileSync(`${base}/relay.log`, d);
  };
  wrangler.stdout.on("data", says);
  wrangler.stderr.on("data", says);
  for (let i = 0; i < 240 && !/Ready on/.test(said); i++) await sleep(250);
  if (!/Ready on/.test(said)) {
    console.error(said.slice(-2000));
    throw new Error("wrangler dev didn't start");
  }
  return `http://127.0.0.1:${p}`;
}

// The relay's answer to a knock at `door` with no pass (101: there is such a room, and
// the knock waits), let go of at once.
const knockAt = (door) =>
  new Promise((ok) => {
    const u = new URL(`${site}/room/${door}?as=knock`);
    const r = net.connect(Number(u.port), u.hostname, () => {
      r.write(`GET ${u.pathname + u.search} HTTP/1.1\r\nHost: ${u.host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: ZTJlIHRlc3Qga2V5IDEyMw==\r\nX-Noobify-Name: e2e\r\n\r\n`);
    });
    let head = "";
    r.on("data", (d) => {
      head += d;
      const m = head.match(/^HTTP\/1\.1 (\d+)/);
      if (m) {
        r.destroy();
        ok(Number(m[1]));
      }
    });
    r.on("error", () => ok(0));
    r.setTimeout(5000, () => {
      r.destroy();
      ok(0);
    });
  });

// ---- The music ----
// A song of the test's: a kick on every beat at `bpm` under a quiet tone at `hz`, `secs`
// long (22 kHz, 16 bits, one channel), for Auto (DJ) to have something to read.
function song(file, { secs, bpm, hz }) {
  const rate = 22050;
  const n = rate * secs;
  const data = Buffer.alloc(n * 2);
  const beat = (60 / bpm) * rate;
  for (let i = 0; i < n; i++) {
    const into = (i % beat) / rate;
    const kick = into < 0.12 ? Math.sin(2 * Math.PI * 60 * into) * Math.exp(-into * 30) * 0.7 : 0;
    const tone = Math.sin((2 * Math.PI * hz * i) / rate) * 0.12;
    data.writeInt16LE(Math.round(Math.max(-1, Math.min(1, kick + tone)) * 32767), i * 2);
  }
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + data.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(rate, 24);
  head.writeUInt32LE(rate * 2, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36);
  head.writeUInt32LE(data.length, 40);
  fs.writeFileSync(file, Buffer.concat([head, data]));
}

// ---- Speakers that are no device (as scripts/features-e2e.mjs has them) ----
// A PC with no sound device opens none, and every song fails. Each noobify is given
// ALSA's own `file` for its default speakers: what it plays goes to a pipe, as a WAV,
// and this helper empties the pipe at the pace the WAV's header says speakers would.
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
  started("speakers", helper.pid);
  return `${dir}/asound.conf`;
}

// ---- The noobifys ----
let lastLaunch = 0;
class Noobify {
  // `extra`: settings of its own.
  constructor(dir, name, extra = {}) {
    this.name = name;
    this.dir = `${dir}/${name}`;
    fs.mkdirSync(`${this.dir}/noobify`, { recursive: true });
    this.alsa = speakers(this.dir);
    // Silent, nothing on Discord, no keys taken from the desktop, no tour, no updates,
    // no radio once the queue is done.
    const config = { discord: false, discord_rev: 1, volume: 0.0, update_auto: false, autoplay: false, media_keys: false, global_keys: false, tour_seen: true, youtube_only: true, profile_name: name, ...extra };
    fs.writeFileSync(`${this.dir}/noobify/config.json`, JSON.stringify(config));
    this.in = `${this.dir}/noobify/e2e-in.txt`;
    this.out = `${this.dir}/noobify/e2e-out.txt`;
    fs.writeFileSync(this.in, "");
    this.read = 0;
    this.traced = 0;
    this.exited = true;
  }

  async start() {
    await sleep(Math.max(0, lastLaunch + 3000 - Date.now()));
    lastLaunch = Date.now();
    // Its settings, its caches and its home are the test's folder; its speakers the
    // pipe; its relay this script's own, and no other.
    const own = { APPDATA: this.dir, LOCALAPPDATA: this.dir, HOME: this.dir, XDG_CONFIG_HOME: this.dir, XDG_DATA_HOME: this.dir, XDG_CACHE_HOME: this.dir, ALSA_CONFIG_PATH: this.alsa, NOOBIFY_RELAY: site, DISPLAY: shown };
    const env = { ...process.env, ...own };
    delete env.WAYLAND_DISPLAY;
    const child = spawn(exe, ["--offscreen", "--trace"], { env, stdio: "ignore", windowsHide: true });
    this.exited = false;
    child.once("exit", () => (this.exited = true));
    child.once("error", () => (this.exited = true));
    this.pid = child.pid;
    running.push(this.pid);
    started(`noobify ${this.name}`, this.pid);
    await this.saw(/ready$/, 60_000);
    this.say(`name ${this.name}`);
  }

  // Ended at once, as when the PC goes off: nothing is said on the way out.
  async cut() {
    kill(this.pid);
    for (let i = 0; i < 60 && !this.exited; i++) await sleep(100);
    if (!this.exited) throw new Error(`${this.name} didn't end`);
    const i = running.indexOf(this.pid);
    if (i >= 0) running.splice(i, 1);
  }

  say(line) {
    fs.appendFileSync(this.in, line + "\n");
  }

  lines() {
    try {
      return fs.readFileSync(this.out, "utf8").split(/\r?\n/);
    } catch {
      return [];
    }
  }

  trace() {
    try {
      return fs.readFileSync(`${this.dir}/noobify/trace.log`, "utf8").split(/\r?\n/);
    } catch {
      return [];
    }
  }

  // Waits for a line saying `what`, after the last one waited for.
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
      await sleep(50);
    }
    throw new Error(`${this.name} never said ${what}`);
  }

  // Waits for a line of its trace saying `what`, after the last one waited for.
  async tracedSaying(what, ms = 20_000) {
    const until = Date.now() + ms;
    while (Date.now() < until) {
      const all = this.trace();
      // (The last is what follows the last line: one being written.)
      for (let i = this.traced; i < all.length - 1; i++) {
        const m = all[i].match(what);
        if (m) {
          this.traced = i + 1;
          return m;
        }
      }
      await sleep(50);
    }
    throw new Error(`${this.name}'s trace never said ${what}`);
  }

  // How many lines it has said so far, to count what it says from here on (`since`).
  mark() {
    return { said: Math.max(0, this.lines().length - 1), traced: Math.max(0, this.trace().length - 1) };
  }

  // The lines saying `what` since `mark`, of what it said, or of its trace.
  since(mark, what) {
    return this.lines().slice(mark.said).filter((l) => what.test(l));
  }

  tracedSince(mark, what) {
    return this.trace().slice(mark.traced).filter((l) => what.test(l));
  }

  // When this noobify's first word was (ms since 1970): each line it says is timed
  // from then, and those of the song shown and heard say the time too.
  epoch() {
    const at = this.lines().map((l) => l.match(/^\s*([\d.]+) (?:shows|plays) \S+ (\d+)$/)).filter(Boolean).map((m) => Number(m[2]) - Number(m[1]) * 1000).sort((a, b) => a - b);
    if (!at.length) throw new Error(`${this.name} has said no time yet`);
    return at[Math.floor(at.length / 2)];
  }

  // When its trace began (ms since 1970): each of its lines is timed from then, and its
  // first sound was traced as its first song was said to play.
  traceEpoch() {
    const traced = this.trace().map((l) => l.match(/^\s*([\d.]+)s\s+audio: first sound decoded/)).find(Boolean);
    const played = this.lines().map((l) => l.match(/ plays \S+ (\d+)$/)).find(Boolean);
    if (!traced || !played) throw new Error(`${this.name} has played nothing yet`);
    return Number(played[1]) - Number(traced[1]) * 1000;
  }

  // Its status, and when it was said (ms since 1970); read without moving on past
  // anything else it says meanwhile.
  async status(ms = 20_000) {
    const from = Math.max(0, this.lines().length - 1);
    this.say("status");
    const until = Date.now() + ms;
    while (Date.now() < until) {
      const m = this.lines().slice(from).map((l) => l.match(/^\s*([\d.]+) status (\{.*\})$/)).find(Boolean);
      if (m) {
        const s = JSON.parse(m[2]);
        s.said_at = Number(m[1]) * 1000;
        return s;
      }
      await sleep(50);
    }
    throw new Error(`${this.name} never said its status`);
  }

  // Its status once `f` holds of it.
  async until(f, what, ms = 20_000) {
    const end = Date.now() + ms;
    let s;
    while (Date.now() < end) {
      s = await this.status();
      if (f(s)) return s;
      await sleep(300);
    }
    throw new Error(`${this.name}: never ${what}; last status ${JSON.stringify({ uri: s?.uri, sounds: s?.sounds, paused: s?.paused, at_ms: s?.at_ms, following: s?.following, hosting: s?.hosting, members: s?.members })}`);
  }

  // Where it is in the song it plays, as when that song's start would have been (ms
  // since 1970): the same for two noobifys in step, and for one playing on unbroken.
  async place() {
    const s = await this.status();
    return { uri: s.uri, sounds: s.sounds, paused: s.paused, at_ms: s.at_ms, zero: this.epoch() + s.said_at - s.at_ms, s };
  }

  dump() {
    let crash = "";
    try {
      crash = fs.readFileSync(`${this.dir}/noobify/crash.log`, "utf8").trim();
    } catch {}
    console.error(`---- ${this.name} said (${this.exited ? "no longer running" : "still running"}):\n` + this.lines().filter((l) => !/ (?:> )?status(?: \{|$)/.test(l)).slice(-40).join("\n") + `\n---- ${this.name}'s trace:\n` + this.trace().filter((l) => /audio:/.test(l)).slice(-25).join("\n") + (crash ? `\n---- ${this.name}'s crash.log:\n${crash}` : ""));
  }
}

// ---- A party ----
let checks = 0;
const check = (ok, what) => {
  if (!ok) throw new Error(what);
  checks++;
  log("ok  ", what);
};
const uri = (name) => `youtube:e2e${name}`;

// A party's songs, by name: how long each is, its tempo and its tone.
const SONGS = { Dusk: { secs: 40, bpm: 120, hz: 220 }, Ember: { secs: 40, bpm: 122, hz: 277 }, Flint: { secs: 30, bpm: 120, hz: 330 } };

// A party started by Hana, whose crossfade is Auto (DJ), with `guests` let in before
// anything plays; then its `list` played from the first song, started by all together.
// `lengths`: songs of another length than `SONGS` has them.
async function party(dir, { guests = ["Ari", "Bea"], list = ["Dusk", "Ember", "Flint"], lengths = {} } = {}) {
  fs.mkdirSync(`${dir}/songs`, { recursive: true });
  for (const name of Object.keys(SONGS)) song(`${dir}/songs/${name}.wav`, { ...SONGS[name], ...(lengths[name] ? { secs: lengths[name] } : {}) });
  const host = new Noobify(dir, "Hana", { crossfade_secs: 6, crossfade_mode: "auto" });
  const friends = guests.map((name) => new Noobify(dir, name));
  const all = [host, ...friends];
  for (const n of all) await n.start();
  for (const n of all) n.say(`songs ${dir}/songs`);
  host.say("invite");
  await host.saw(/invite \S+/);
  const door = (await host.until((s) => s.door && s.started, "starts a party")).door;
  // (The room is this script's relay's: nowhere else has it.)
  const there = await waitFor(async () => (await knockAt(door)) === 101, "the party's room is on this machine's relay");
  if (!there) throw new Error("the party's room isn't on this machine's relay");
  const p = { dir, host, friends, all, door, list };
  for (const f of friends) await letIn(p, f);
  host.say(`picklist ${list.map((n) => `${uri(n)} ${n}`).join("|")}`);
  for (const n of all) await n.saw(new RegExp(`plays ${uri(list[0])} \\d+`), 20_000);
  return p;
}

// A friend knocks, and is let in.
async function letIn(p, who) {
  who.say(`knock ${p.door}`);
  await who.saw(/along: knocked; waiting to be let in/);
  // (This script's own knock, to see the room, was one too.)
  await p.host.until((s) => s.asking.includes(who.name), `is asked by ${who.name}`);
  for (;;) {
    const asking = (await p.host.status()).asking;
    if (!asking.includes(who.name)) break;
    p.host.say("accept");
    await sleep(400);
  }
  await who.saw(/along: listening along/);
}

async function waitFor(f, what, ms = 20_000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = await f();
    if (v) return v;
    await sleep(250);
  }
  throw new Error(`never: ${what}`);
}

// Whether everyone in `who` is in the song `name`, sounding, and in step with the first.
// (`more`: something to say with it, of how it went.)
async function inStep(who, name, what, within = STEP_MS, more = () => "") {
  const places = [];
  for (const n of who) places.push(await n.place());
  const off = places.map((pl) => Math.round(pl.zero - places[0].zero));
  const ok = places.every((pl) => pl.uri === uri(name) && pl.sounds) && off.every((d) => Math.abs(d) <= within);
  check(ok, `${what} (${who.map((n, i) => `${n.name} ${places[i].uri === uri(name) ? "" : places[i].uri + " "}${places[i].sounds ? "" : "silent "}${off[i] >= 0 ? "+" : ""}${off[i]} ms`).join(", ")}${more()})`);
  return places;
}

// What a guest's trace says of the host's word of a blend into `to`: in how long, which
// way, over how long.
const cueOf = (to) => new RegExp(`audio: the room blends into ${uri(to)} in (-?\\d+) ms, (\\w+) over (\\d+) ms`);
const beganOf = (to) => new RegExp(`audio: blending into ${uri(to)} with the room, (\\w+) over ([\\d.]+) s`);
const HANDS_OVER = /audio: handing over to the next song, (\w+) over ([\d.]+) s/;
const CALLED_OFF = /audio: no blend with the room here: (.*)/;
// What a guest that blended with the room never says of the song blended into: played
// as any (started again), or put back.
const notBlended = (to) => new RegExp(`along: playing ${to} by|along: something else played here|along: the room isn't blending after all`);

// The host's blend into `to`, made by each of `guests` with it: the host hands over,
// each guest blends at that moment the way the host named, and all are in step in `to`,
// which nobody started twice. `marks`: where each one's lines were before it.
async function blended(p, guests, from, to, marks, ms = 60_000) {
  const { host } = p;
  const [, mode, secs] = await host.tracedSaying(HANDS_OVER, ms);
  const hostAt = Number((await host.saw(new RegExp(`plays ${uri(to)} (\\d+)`), 10_000))[1]);
  check(mode !== "Auto", `the host's Auto (DJ) hands ${from} over to ${to} a way every guest knows (${mode} over ${secs} s)`);
  const offs = [];
  for (const g of guests) {
    const at = Number((await g.saw(new RegExp(`plays ${uri(to)} (\\d+)`), 10_000))[1]);
    offs.push(at - hostAt);
    const began = g.tracedSince(marks.get(g), beganOf(to));
    const told = g.tracedSince(marks.get(g), cueOf(to)).map((l) => l.match(cueOf(to)));
    // (Named a fade at first, until Auto (DJ) has read both songs: the last word is the one made.)
    const off = g.tracedSince(marks.get(g), CALLED_OFF).map((l) => l.match(CALLED_OFF)[1]);
    check(began.length === 1 && told.length >= 1 && told.at(-1)[2] === mode && began[0].match(beganOf(to))[1] === mode, `${g.name} was told of it and blended into ${to} with the room, once, the host's way (${told.length} word${told.length === 1 ? "" : "s"} of it, the last ${told.at(-1)?.[2]}; ${began.length} made${off.length ? `; called off: ${off.at(-1)}` : ""}; its ${to} began ${at - hostAt} ms after the host's)`);
  }
  check(offs.every((d) => Math.abs(d) <= 600), `each guest's ${to} takes over within moments of the host's (${offs.map((d) => `${d >= 0 ? "+" : ""}${d} ms`).join(", ")})`);
  // In the blend, then past it: in step both times.
  // (A machine too busy for a noobify's sound puts it behind: said, where it happened.)
  const brokeUp = () => {
    const ms = [host, ...guests].flatMap((n) => n.tracedSince(marks.get(n), /audio: broke up for \d+ ms/).map((l) => Number(l.match(/broke up for (\d+) ms/)[1])));
    return ms.length ? `; sound broke up ${ms.length} time${ms.length === 1 ? "" : "s"} on this machine, ${Math.max(...ms)} ms at most` : "";
  };
  await sleep(2000);
  await inStep([host, ...guests], to, `in the blend, everyone is in step in ${to}`, STEP_MS, brokeUp);
  await sleep(Math.max(0, Number(secs) * 1000 - 2000) + 1500);
  await inStep([host, ...guests], to, `past the blend, everyone is still in step in ${to}`, STEP_MS, brokeUp);
  for (const g of guests) {
    const mark = marks.get(g);
    const starts = g.since(mark, new RegExp(`plays ${uri(to)} `)).length;
    const shown = g.since(mark, new RegExp(`shows ${uri(to)} `)).length;
    const wrong = g.since(mark, notBlended(to));
    const said = g.since(mark, new RegExp(`along: blended into ${to} with the room|along: the room is on ${to} -?\\d+ ms before the blend into it: blending as told`)).length;
    check(starts === 1 && shown === 1 && wrong.length === 0 && said === 1, `${g.name} played ${to} once, as the song blended into (${starts} start${starts === 1 ? "" : "s"}${wrong.length ? `; ${wrong[0].trim()}` : ""})`);
  }
  return { mode, secs: Number(secs), hostAt };
}

const marksOf = (who) => new Map(who.map((n) => [n, n.mark()]));

// When the host's blend out of the song playing is due, as a guest was told (ms on
// this machine's clock: so long after the line of its trace that says so).
async function dueBy(guest, to, ms = 30_000) {
  const m = await guest.tracedSaying(cueOf(to), ms);
  const told = Number(m.input.match(/^\s*([\d.]+)s/)[1]) * 1000;
  return { at: Math.round(guest.traceEpoch() + told + Number(m[1])), mode: m[2], fade: Number(m[3]) };
}

// The same, by the last word of it the guest has `lead` ms before it: named a fade at
// first, the blend is named again (and moved) once Auto (DJ) has read both songs, and
// as the host's clock is known better.
async function lastDue(guest, to, lead) {
  let due = await dueBy(guest, to);
  for (;;) {
    const left = due.at - lead - Date.now();
    if (left <= 0) break;
    try {
      due = await dueBy(guest, to, left);
    } catch {
      break;
    }
  }
  return due;
}

// ---- The cases ----
const cases = {};

// The host's Auto (DJ) blend, heard in step by its guests; and the next one too.
cases.blend = async (dir) => {
  const p = await party(dir);
  const { host, friends } = p;
  await sleep(2500);
  await inStep(p.all, "Dusk", "the party's first song plays in step", PLACED_MS);
  const marks = marksOf(p.all);
  const first = await blended(p, friends, "Dusk", "Ember", marks);
  for (const g of friends) check((await g.status()).following === p.door, `${g.name} is still in the party`);
  // (Come in by a blend itself, the next song blends into the one after, as told again:
  // from the moment it came in, so counted from where the first was.)
  const second = await blended(p, friends, "Ember", "Flint", marks, 70_000);
  const s = await host.status();
  check(s.hosting === friends.length && s.members.length === friends.length, `the host still has everyone (${first.mode}, then ${second.mode}; ${s.members.join()})`);
};

// The host jumps to `before` ms ahead of the blend a guest was told of (`due`, out of
// the song playing into `to`): the guest is told of it again, for where the host is now.
async function jumpsTo(p, guest, to, due, before) {
  const { host } = p;
  const here = await host.place();
  const len = here.s.length_ms;
  const dueAt = here.at_ms + (due.at - (host.epoch() + here.s.said_at));
  check(dueAt > before + 3000 && dueAt < len, `the blend is due in the song, before its end (${Math.round(dueAt)} of ${len} ms)`);
  host.say(`seek ${Math.round(dueAt - before)}`);
  await host.saw(/seeked \d+/);
  const jumped = Date.now();
  let again;
  for (;;) {
    again = await dueBy(guest, to, 10_000);
    if (again.at < due.at - 3000) break;
  }
  check(Math.abs(again.at - (jumped + before)) < 1500, `the host jumps on in the song: the guest is told of the blend again, for where the host is now (in ${again.at - jumped} ms)`);
  return again;
}

// What a guest makes of the host's word of a blend as it changes.
cases.cue = async (dir) => {
  const p = await party(dir);
  const { host, friends } = p;
  const [ari] = friends;
  const marks = marksOf(p.all);
  const first = await lastDue(ari, "Ember", 17_000);
  check(first.mode !== "Auto" && first.at - Date.now() > 14_000, `a guest is told of the blend well ahead, a way it knows (${first.mode} over ${first.fade} ms, in ${first.at - Date.now()} ms)`);
  // The host jumps to 12 s before the blend: named again, for then.
  const named = await jumpsTo(p, ari, "Ember", first, 12_000);
  await sleep(2500);
  await inStep(p.all, "Dusk", "and everyone is where the host jumped to", REPLACED_MS);
  // The host skips 6 s before it: the next song is played as any, by everyone at once,
  // and the blend named is never made.
  await sleep(Math.max(0, named.at - 6000 - Date.now()));
  host.say("next");
  for (const n of p.all) await n.saw(new RegExp(`plays ${uri("Ember")} (\\d+)`), 15_000);
  await sleep(2500);
  await inStep(p.all, "Ember", "the host skips before the blend named: everyone plays the next song in step", PLACED_MS);
  // (Past when the blend was named for.)
  await sleep(Math.max(0, named.at + 1500 - Date.now()));
  for (const g of friends) {
    const mark = marks.get(g);
    const made = g.tracedSince(mark, beganOf("Ember")).length;
    const played = g.since(mark, /along: playing Ember by/).length;
    const begun = g.since(mark, new RegExp(`plays ${uri("Ember")} `)).length;
    const wrong = g.since(mark, /along: something else played here|along: the room isn't blending after all/);
    check(made === 0 && played === 1 && begun === 1 && wrong.length === 0, `${g.name} played it as any song, once, and never made the blend named before the skip (${made} blends, ${begun} start${begun === 1 ? "" : "s"}${wrong.length ? `; ${wrong[0].trim()}` : ""})`);
  }
  await inStep(p.all, "Ember", "and everyone is in step still", PLACED_MS);
  // The blend out of this song, named and then moved by a jump of the host's, is made
  // where it was moved to, by everyone.
  const next = await lastDue(ari, "Flint", 15_000);
  // (Counted from here: what was named before the jump was for another moment.)
  const moved = marksOf(p.all);
  await jumpsTo(p, ari, "Flint", next, 10_000);
  await blended(p, friends, "Ember", "Flint", moved, 30_000);
  check((await host.status()).members.length === friends.length, "and everyone is in the party still");
};

// The host pauses a few seconds before the blend it named, and plays on: no blend is
// made while it is paused, everyone stays in the party as it plays on, and the blend,
// named again, is made by everyone as the host makes it.
cases.resume = async (dir) => {
  const p = await party(dir);
  const { host, friends } = p;
  const [ari] = friends;
  const marks = marksOf(p.all);
  const first = await lastDue(ari, "Ember", 17_000);
  const again = await jumpsTo(p, ari, "Ember", first, 12_000);
  // Paused 7 s before it: no blend at the moment named.
  await sleep(Math.max(0, again.at - 7000 - Date.now()));
  host.say("pause");
  for (const g of friends) await g.saw(/along: paused/, 10_000);
  await sleep(again.at + 2500 - Date.now());
  for (const g of friends) {
    const s = await g.status();
    const made = g.tracedSince(marks.get(g), beganOf("Ember")).length + g.since(marks.get(g), new RegExp(`(?:shows|plays) ${uri("Ember")} `)).length;
    check(s.uri === uri("Dusk") && s.paused && made === 0, `the host paused before the blend: ${g.name} makes none at the moment it was named for, and waits in the song`);
  }
  // The host plays on: everyone with it, the blend named again and made.
  host.say("resume");
  await sleep(1500);
  for (const g of friends) {
    const s = await g.status();
    const out = g.since(marks.get(g), /along: the listener paused: leaving/).length;
    check(s.following === p.door && !out && s.uri === uri("Dusk") && s.sounds, `the host plays on: ${g.name} plays on with it, in the party still${out ? " (put out of it: along: the listener paused: leaving)" : ""}`);
  }
  await blended(p, friends, "Dusk", "Ember", marks, 30_000);
};

// Which of `friends` says it hosts the party now (said since `marks`).
async function heirOf(friends, marks, ms) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const heir = friends.find((g) => g.since(marks.get(g), /along: the host left: this noobify hosts the party now/).length);
    if (heir) return heir;
    await sleep(100);
  }
  throw new Error(`nobody took the party over in ${ms / 1000} s`);
}

// The host goes mid-blend, one way or another (`how`): the party's next host has it,
// the song blended into playing on for everyone, and the party goes on to its next.
async function hostGoesMidBlend(dir, how) {
  // (Leaving, the party is handed on at once: a short song blended into, so the next
  // is soon. Cut off, the relay waits 20 s for the host to come back first.)
  const p = await party(dir, how === "leave" ? { lengths: { Ember: 24 } } : {});
  const { host, friends } = p;
  const marks = marksOf(p.all);
  const [, mode, secs] = await host.tracedSaying(HANDS_OVER, 60_000);
  await host.saw(new RegExp(`plays ${uri("Ember")} (\\d+)`), 10_000);
  for (const g of friends) await g.saw(new RegExp(`plays ${uri("Ember")} (\\d+)`), 10_000);
  // A third of the way through the blend.
  await sleep(Math.min(2000, (Number(secs) * 1000) / 3));
  const before = [];
  for (const g of friends) before.push(await g.place());
  check(before.every((b) => b.uri === uri("Ember") && b.sounds), `mid-blend (${mode} over ${secs} s), both guests are in the song blended into`);
  const unbroken = async (what) => {
    const now = await inStep(friends, "Ember", what);
    const moved = now.map((pl, i) => Math.round(pl.zero - before[i].zero));
    check(moved.every((d) => Math.abs(d) <= UNBROKEN_MS), `which plays on unbroken, never started again (moved ${moved.map((d) => `${d >= 0 ? "+" : ""}${d} ms`).join(", ")})`);
  };
  if (how === "leave") host.say("leave");
  else await host.cut();
  const gone = Date.now();
  if (how === "cut") {
    // With no host yet: past where the blend ended, nothing is left of it.
    await sleep(Number(secs) * 1000);
    await unbroken("the host cut off mid-blend: past where the blend ended, both guests are still in the song blended into, in step");
  }
  const heir = await heirOf(friends, marks, 45_000);
  const other = friends.find((g) => g !== heir);
  log(`     (${heir.name} had the party ${Date.now() - gone} ms after the host ${how === "leave" ? "left" : "was cut off"})`);
  const a = await heir.until((s) => s.hosting === 1 && s.members.join() === other.name, "hosts the party with the other guest in it", 20_000);
  const b = await other.until((s) => s.host === heir.name, "has the new host", 20_000);
  check(a.following === null && b.following === p.door, `the host gone mid-blend, a guest (${heir.name}) hosts the party, and the other is still in it`);
  await sleep(1500);
  await unbroken("under the new host both play on in the song blended into, in step");
  if (how === "leave") {
    // No blend is left over: past the blend's length, they are still as they were.
    await sleep(Number(secs) * 1000);
    await unbroken("past where the blend ended, both are still in it, in step");
  }
  for (const g of friends) {
    const mark = marks.get(g);
    const begun = g.since(mark, new RegExp(`plays ${uri("Ember")} `)).length;
    const again = g.since(mark, /along: playing Ember by|along: something else played here/);
    check(begun === 1 && again.length === 0, `${g.name} started it once (${begun}${again.length ? `; ${again[0].trim()}` : ""})`);
  }
  // The party goes on: its next song, under its new host (whose crossfade is off).
  for (const g of friends) await g.saw(new RegExp(`plays ${uri("Flint")} (\\d+)`), 45_000);
  await sleep(2500);
  await inStep(friends, "Flint", "the party goes on to its next song under its new host, in step", PLACED_MS);
  for (const g of friends) {
    const begun = g.since(marks.get(g), new RegExp(`plays ${uri("Flint")} `)).length;
    const made = g.tracedSince(marks.get(g), beganOf("Flint")).length;
    check(begun === 1 && made === 0, `${g.name} started it once, with no blend of the host that went`);
  }
}
cases.leave = (dir) => hostGoesMidBlend(dir, "leave");
cases.cut = (dir) => hostGoesMidBlend(dir, "cut");

// The host ends the party mid-blend: everyone is out of it, nothing left to blend.
cases.end = async (dir) => {
  const p = await party(dir);
  const { host, friends } = p;
  const marks = marksOf(p.all);
  const [, mode, secs] = await host.tracedSaying(HANDS_OVER, 60_000);
  await host.saw(new RegExp(`plays ${uri("Ember")} (\\d+)`), 10_000);
  for (const g of friends) await g.saw(new RegExp(`plays ${uri("Ember")} (\\d+)`), 10_000);
  await sleep(Math.min(2000, (Number(secs) * 1000) / 3));
  for (const g of friends) check((await g.status()).uri === uri("Ember"), `mid-blend (${mode} over ${secs} s), ${g.name} is in the song blended into`);
  host.say("end");
  for (const g of friends) await g.saw(/along: the party ended/, 15_000);
  for (const g of friends) await g.until((s) => s.following === null && !s.rejoining, "is out of the party", 10_000);
  // Past the blend's length: out of the party, nothing hosted, nothing begun since,
  // and whatever each has is as it was left (played on unbroken, or stopped: never
  // moving between songs).
  const ended = marksOf(friends);
  const was = [];
  for (const g of friends) was.push(await g.place());
  await sleep(Number(secs) * 1000 + 1500);
  for (const [i, g] of friends.entries()) {
    const now = await g.place();
    const since = [...g.since(ended.get(g), /(?:shows|plays) \S+ \d+$/), ...g.tracedSince(ended.get(g), /audio: (?:blending into|handing over|the room blends)/)];
    const begun = g.since(marks.get(g), new RegExp(`plays ${uri("Ember")} `)).length;
    const still = now.uri === was[i].uri && (now.sounds ? Math.abs(now.zero - was[i].zero) <= UNBROKEN_MS : true);
    check(now.s.following === null && !now.s.started && now.s.hosting === 0, `the host ended the party mid-blend: ${g.name} is out of it, hosting nothing`);
    check(since.length === 0 && begun === 1 && still, `and ${g.name} has no blend left over: the song blended into was started once, and nothing changed since the party ended (${now.uri ?? "nothing"}, ${now.sounds ? "playing on unbroken" : now.paused ? "paused" : "stopped"}${since.length ? `; ${since[0].trim()}` : ""})`);
  }
  check((await knockAt(p.door)) !== 101, "and the party's room is closed");
};

// The host's noobify is ended at once before a blend it named: nobody makes it.
cases.gone = async (dir) => {
  const p = await party(dir);
  const { host, friends } = p;
  const [ari] = friends;
  const marks = marksOf(p.all);
  const due = await lastDue(ari, "Ember", 9000);
  check(due.mode !== "Auto" && due.at - Date.now() > 8000, `the guests are told of the blend ahead (${due.mode} over ${due.fade} ms, in ${due.at - Date.now()} ms)`);
  // 4 s before the blend: named, not yet made.
  await sleep(Math.max(0, due.at - 4000 - Date.now()));
  for (const g of friends) check((await g.status()).uri === uri("Dusk") && g.tracedSince(marks.get(g), cueOf("Ember")).length >= 1 && g.tracedSince(marks.get(g), beganOf("Ember")).length === 0, `${g.name} is in the song still, told of the blend to come`);
  await host.cut();
  const gone = Date.now();
  log(`     (the host was cut off ${due.at - gone} ms before the blend)`);
  for (const g of friends) await g.saw(/along: the host is gone: its blend isn't made here/, 15_000);
  // Past when it was named for, and the song's end: nobody blended, nobody started the
  // next song alone.
  await sleep(Math.max(0, due.at + due.fade + 3000 - Date.now()));
  for (const g of friends) {
    const mark = marks.get(g);
    const made = g.tracedSince(mark, beganOf("Ember")).length + g.since(mark, new RegExp(`(?:shows|plays) ${uri("Ember")} `)).length;
    check(made === 0, `the host gone before its blend: ${g.name} doesn't make it, and waits for the party's next host`);
  }
  // The party goes on under its next host, whose crossfade is off: the next song
  // starts for both, once.
  const heir = await heirOf(friends, marks, 45_000);
  const other = friends.find((g) => g !== heir);
  log(`     (${heir.name} had the party ${Date.now() - gone} ms after the host was cut off)`);
  await other.until((s) => s.host === heir.name, "has the new host", 20_000);
  for (const g of friends) await g.saw(new RegExp(`plays ${uri("Ember")} (\\d+)`), 30_000);
  await sleep(2500);
  await inStep(friends, "Ember", "the party goes on to its next song under its new host, in step", PLACED_MS);
  for (const g of friends) {
    const begun = g.since(marks.get(g), new RegExp(`plays ${uri("Ember")} `)).length;
    const made = g.tracedSince(marks.get(g), beganOf("Ember")).length;
    check(begun === 1 && made === 0, `${g.name} started it once, with no blend of the host that went`);
  }
};

// A guest whose next song isn't ready when the blend is due.
cases.slow = async (dir) => {
  const p = await party(dir);
  const { host, friends } = p;
  const [ari, bea] = friends;
  const marks = marksOf(p.all);
  // (Longer than the next song is got ready ahead of the blend, and than it may be late.)
  bea.say("fetch 5000");
  const due = await dueBy(bea, "Ember");
  check(due.at - Date.now() > 8000, `the slow guest is told of the blend ahead (in ${due.at - Date.now()} ms)`);
  await blended(p, [ari], "Dusk", "Ember", marks);
  // Bea: no blend, begun late or otherwise; the song once the room plays it.
  await bea.saw(new RegExp(`plays ${uri("Ember")} (\\d+)`), 20_000);
  bea.say("fetch 0");
  const mark = marks.get(bea);
  const why = bea.tracedSince(mark, /audio: no blend with the room here: (.*)/).map((l) => l.match(/no blend with the room here: (.*)/)[1]);
  const made = bea.tracedSince(mark, beganOf("Ember")).length;
  check(made === 0 && why.length >= 1, `the guest whose next song wasn't ready makes no blend (${why.join("; ")})`);
  await sleep(2500);
  await inStep(p.all, "Ember", "and plays the song from where the room is, in step", PLACED_MS);
  const begun = bea.since(mark, new RegExp(`plays ${uri("Ember")} `)).length;
  const played = bea.since(mark, /along: playing Ember by/).length;
  const wrong = bea.since(mark, /along: something else played here|along: the room isn't blending after all/);
  check(begun === 1 && played === 1 && wrong.length === 0, `started once, as any song the room plays (${begun} start${begun === 1 ? "" : "s"}${wrong.length ? `; ${wrong[0].trim()}` : ""})`);
  await sleep(3000);
  await inStep(p.all, "Ember", "and stays in step", PLACED_MS);
  check((await host.status()).members.length === 2, "nobody left the party over it");
};

// A guest let in a moment before the blend: the host's word of it is there before the
// guest plays anything.
cases.late = async (dir) => {
  const p = await party(dir, { guests: ["Ari"] });
  const { host, friends } = p;
  const [ari] = friends;
  const cal = new Noobify(dir, "Cal");
  await cal.start();
  cal.say(`songs ${dir}/songs`);
  const marks = marksOf([...p.all, cal]);
  const due = await lastDue(ari, "Ember", 9000);
  // Knocking 4 s before the blend, let in at once.
  await sleep(Math.max(0, due.at - 4000 - Date.now()));
  const knocked = Date.now();
  await letIn(p, cal);
  log(`     (${cal.name} was let in ${due.at - Date.now()} ms before the blend, ${Date.now() - knocked} ms after knocking)`);
  await blended(p, [ari], "Dusk", "Ember", marks);
  // Cal: in the next song, whichever way it got there (blended with the room, if it
  // was ready in time; else played as any once the room did), once, and in step.
  await cal.until((s) => s.uri === uri("Ember") && s.sounds, "plays the song the room is in", 20_000);
  await sleep(2500);
  await inStep([host, ari, cal], "Ember", "the guest let in a moment before the blend is in the next song, in step", PLACED_MS);
  const mark = marks.get(cal);
  const begun = cal.since(mark, new RegExp(`plays ${uri("Ember")} `)).length;
  const made = cal.tracedSince(mark, beganOf("Ember")).length;
  const played = cal.since(mark, /along: playing Ember by/).length;
  const wrong = cal.since(mark, /along: something else played here|along: the room isn't blending after all/);
  const why = cal.tracedSince(mark, /audio: no blend with the room here: (.*)/).map((l) => l.match(/no blend with the room here: (.*)/)[1]);
  check(begun === 1 && made + played === 1 && wrong.length === 0, `started once: ${made ? "blended into with the room" : `played as any song (${why.join("; ") || "no blend named in time"})`}${wrong.length ? `; ${wrong[0].trim()}` : ""}`);
  await sleep(3000);
  await inStep([host, ari, cal], "Ember", "and stays in step", PLACED_MS);
  const s = await host.status();
  check(s.members.join() === "Ari,Cal", "both guests are in the party");
};

// ---- Run ----
let shown = "";
const tally = {};
let failed = 0;
try {
  base = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-autodj-"));
  shown = await startDisplay();
  site = await startRelay();
  // (This machine's loopback, or nothing: no noobify here is ever pointed elsewhere.)
  if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(site)) throw new Error(`not a relay of this machine's own: ${site}`);
  log("relay up at", site, "display", shown);
  const names = Object.keys(cases).filter((n) => !only || only.includes(n));
  for (const n of only || []) if (!cases[n]) throw new Error(`no case ${n}: ${Object.keys(cases).join(", ")}`);
  for (const name of names) {
    tally[name] = { passed: 0, runs: 0, secs: [], why: [] };
    for (let run = 1; run <= runs; run++) {
      const dir = `${base}/${name}-${run}`;
      fs.mkdirSync(dir, { recursive: true });
      const at = Date.now();
      const before = running.length;
      log(`---- ${name}${runs > 1 ? ` (run ${run} of ${runs})` : ""}`);
      let ok = true;
      try {
        await cases[name](dir);
      } catch (e) {
        ok = false;
        failed++;
        tally[name].why.push(`run ${run}: ${e.message}`);
        console.error(t(), "FAIL", `${name}: ${e.message}`);
        for (const d of fs.readdirSync(dir).filter((d) => fs.existsSync(`${dir}/${d}/noobify/e2e-out.txt`))) {
          const n = Object.assign(Object.create(Noobify.prototype), { name: d, dir: `${dir}/${d}`, out: `${dir}/${d}/noobify/e2e-out.txt`, exited: !running.slice(before).length });
          n.dump();
        }
        if (keep) keeping = true;
      }
      // Each run's noobifys, and their speakers, end with it.
      for (const pid of running.splice(before)) kill(pid);
      for (const h of helpers.splice(0)) h.kill("SIGKILL");
      await sleep(500);
      if (ok || !keep) fs.rmSync(dir, { recursive: true, force: true });
      tally[name].runs++;
      tally[name].passed += ok ? 1 : 0;
      tally[name].secs.push(Math.round((Date.now() - at) / 1000));
    }
  }
} catch (e) {
  failed++;
  console.error(t(), "FAIL", e.message);
}
if (keeping) console.error(`kept: ${base}`);
for (const [name, r] of Object.entries(tally)) {
  log(`${name}: ${r.passed}/${r.runs} passed (${r.secs.join(", ")} s)`);
  for (const why of r.why) log(`     ${why}`);
}
const total = Object.values(tally).reduce((n, r) => n + r.runs, 0);
const passed = Object.values(tally).reduce((n, r) => n + r.passed, 0);
console.log(failed ? `FAILED: ${passed} of ${total} party runs passed, ${checks} checks ok, in ${t().trim()} s` : `ok: ${total} party runs (${Object.keys(tally).join(", ")}), ${checks} checks, in ${t().trim()} s`);
process.exit(failed ? 1 : 0);
