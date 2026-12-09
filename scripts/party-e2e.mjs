// A listening party played out end to end: three real noobifys (test runs, off the
// desktop, each in a settings folder of its own, silent, nothing on Discord) against a
// relay of their own (wrangler dev), driven by the test-only file of a build made for
// it (src/e2e.rs). It checks what each one says it did, and what the relay says of the
// room: a party started, two friends knocking and let in, following the host's songs,
// a friend asking for a song, one put out who can't come back on their old token, the
// host leaving it to the other, and the room closed as its party ends: at once when
// its last one ends it, leaves or closes noobify, a moment after one that only dropped.
// The songs are silent files of its own, so nothing is fetched from YouTube: the host's
// own, which only it plays, and songs everyone plays (`songs`), each noobify taking as
// long as the test says to "fetch" one. With those it times a song changed in the
// party, by a friend and by the host: how soon the one who changed it sees it, how
// soon each one hears it, and how far apart.
// Then lists and files of anyone's own: a list played by a friend is what the party
// plays next, after what anyone queued; a file of the host's or a friend's is heard by
// each from their own copy of its song (a file of theirs that is that song, or its
// record, which the test's catalogue says), or by nobody who has none, who stays in the
// party, in time; a friend's file the host has no copy of isn't played; a friend who
// may not steer is asked before leaving to play something, and nothing leaves without
// their yes; one who comes back mid-song comes in where it is; and the host leaving
// while a file of theirs plays hands the party on without the song starting over.
// And a party's invite link (its page, "/p/<door>?k=<pass>"): a friend with it joins
// straight in, unless the host has the link ask first; "Make a new link" has an old one ask;
// someone blocked is turned down even with it; an older link (/play?d=) and a knock
// with no pass (an older noobify's) ask as before; and on Discord (a stand-in for it,
// scripts/fake-discord.mjs, never the real one), a host's status keeps its buttons, an
// older noobify's Join is still followed straight in, and an Ask to Join asks the host.
//
//   cargo.exe build --release --features e2e --target-dir target/e2e
//   node scripts/party-e2e.mjs [--exe target/e2e/release/noobify.exe] [--port 8799] [--relay http://localhost:8799]
//
// (From WSL, on Windows. Without --relay it runs wrangler dev itself, on --port.)
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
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
// Windows' own node, for the Discord stand-in (named pipes are Windows').
const winNode = arg("--node", "/mnt/c/Program Files/nodejs/node.exe");
const EMPTY_MS = Number(arg("--empty-ms", "6000")); // the relay's own: 75000 for the deployed one
let site = arg("--relay", "");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t = () => ((Date.now() - began) / 1000).toFixed(1).padStart(6);
const log = (...what) => console.log(t(), ...what);

if (!fs.existsSync(exe)) {
  console.error(`no ${exe}: build it with  cargo.exe build --release --features e2e --target-dir target/e2e`);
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
  if (base && base.wsl.includes("noobify-e2e-")) {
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
let failed = false;
const check = (ok, what) => {
  if (!ok) {
    console.error(t(), "FAIL", what);
    failed = true;
    throw new Error(what);
  }
  log("ok  ", what);
};

// ---- The relay ----
// The first port from `port` on that nothing listens on.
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
  relayState = fs.mkdtempSync("/tmp/noobify-e2e-relay-");
  const state = relayState;
  wrangler = spawn("npx", ["--no-install", "wrangler@4", "dev", "--port", String(p), "--ip", "0.0.0.0", "--var", `EMPTY_MS:${EMPTY_MS}`, "--persist-to", state, "--show-interactive-dev-session=false"], { cwd: path.join(repo, "relay"), detached: true, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
  let said = "";
  wrangler.stdout.on("data", (d) => (said += d));
  wrangler.stderr.on("data", (d) => (said += d));
  for (let i = 0; i < 120 && !/Ready on/.test(said); i++) await sleep(250);
  if (!/Ready on/.test(said)) {
    console.error(said.slice(-2000));
    throw new Error("wrangler dev didn't start");
  }
  return `http://${reachableHost()}:${p}`;
}

// Where the Windows noobifys reach this WSL relay. localhost only gets there while
// WSL forwards it, which it sometimes stops doing; WSL's own address always does
// (the relay listens on every address).
function reachableHost() {
  if (!process.env.WSL_DISTRO_NAME) return "localhost";
  const eth = os.networkInterfaces().eth0?.find((a) => a.family === "IPv4" && !a.internal);
  return eth ? eth.address : "localhost";
}

// The relay's answer to a connection to the room at `door` (101: let in), let go of at
// once (a knock let in is a knock gone, to the host).
const answer = (door, q, headers = {}) =>
  new Promise((ok) => {
    const u = new URL(`${site}/room/${door}?${q}`);
    const r = (u.protocol === "https:" ? https : http).request({ host: u.hostname, port: u.port || undefined, path: u.pathname + u.search, headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": "ZTJlIHRlc3Qga2V5IDEyMw==", ...headers } });
    r.on("upgrade", (_, sock) => {
      sock.end();
      ok(101);
    });
    r.on("response", (res) => {
      res.resume();
      ok(res.statusCode);
    });
    r.on("error", () => ok(0));
    r.end();
  });
const knockAt = (door) => answer(door, "as=knock", { "X-Noobify-Name": "e2e" });

// How much CPU (percent of one core, since `since` was read) and memory (MB, its own
// committed memory: the working set also counts mapped files, the exe and fonts, that
// Windows or a virus scanner reads in from outside) each of
// `who` takes now.
function usage(who, since) {
  const ids = who.map((n) => n.pid).join(",");
  const out = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", `Get-Process -Id ${ids} | ForEach-Object { \"$($_.Id) $($_.TotalProcessorTime.TotalSeconds) $($_.PrivateMemorySize64)\" }`], { windowsHide: true }).toString();
  const at = Date.now();
  return who.map((n, i) => {
    const [, secs, bytes] = out.split("\n").map((l) => l.trim().split(" ")).find(([id]) => Number(id) === n.pid) || [];
    const was = since?.[i];
    const cpu = was ? Math.round(((Number(secs) - was.secs) / ((at - was.at) / 1000)) * 100) : 0;
    return { name: n.name, secs: Number(secs), at, cpu, mb: Math.round(Number(bytes) / 1048576) };
  });
}

// ---- The noobifys ----
function windowsTemp() {
  const win = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", "[IO.Path]::GetTempPath()"], { windowsHide: true }).toString().trim();
  return { win, wsl: execFileSync("wslpath", ["-u", win], { windowsHide: true }).toString().trim() };
}

// A silent song: 8 kHz, 8 bits, `secs` long (each its own length, so its own song).
// With `tags`, a LIST INFO chunk saying its title and artist (as `{title, artist}`).
function silence(file, secs, tags) {
  const n = 8000 * secs;
  const head = Buffer.alloc(44);
  let info = Buffer.alloc(0);
  if (tags) {
    const sub = (id, text) => {
      const body = Buffer.from(text + "\0", "latin1");
      const pad = body.length % 2 ? Buffer.alloc(1) : Buffer.alloc(0);
      const h = Buffer.alloc(8);
      h.write(id, 0);
      h.writeUInt32LE(body.length, 4);
      return Buffer.concat([h, body, pad]);
    };
    const subs = Buffer.concat([Buffer.from("INFO"), sub("INAM", tags.title), sub("IART", tags.artist)]);
    const h = Buffer.alloc(8);
    h.write("LIST", 0);
    h.writeUInt32LE(subs.length, 4);
    info = Buffer.concat([h, subs]);
  }
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + n + info.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(8000, 24);
  head.writeUInt32LE(8000, 28);
  head.writeUInt16LE(1, 32);
  head.writeUInt16LE(8, 34);
  head.write("data", 36);
  head.writeUInt32LE(n, 40);
  fs.writeFileSync(file, Buffer.concat([head, Buffer.alloc(n, 128), info]));
}

let lastLaunch = 0;
class Noobify {
  // `fresh`: a noobify as someone just onboarded has it, with no name of its own;
  // `args`: more for its command line; `extra`: settings of its own; `env`: more for
  // its environment (a test's NOOBIFY_* only).
  constructor(name, { fresh = false, args = [], extra = {}, env = {} } = {}) {
    this.name = name;
    this.fresh = fresh;
    this.args = args;
    this.env = env;
    this.win = `${base.win}\\${name}`;
    this.wsl = `${base.wsl}/${name}`;
    fs.mkdirSync(`${this.wsl}/noobify`, { recursive: true });
    // Silent, nothing on Discord, no tour, no updates, no radio once the queue is done.
    const config = { discord: false, discord_rev: 1, tour_seen: true, volume: 0.0, youtube_only: true, profile_name: fresh ? undefined : name, update_auto: false, autoplay: false, ...extra };
    fs.writeFileSync(`${this.wsl}/noobify/config.json`, JSON.stringify(config));
    this.in = `${this.wsl}/noobify/e2e-in.txt`;
    this.out = `${this.wsl}/noobify/e2e-out.txt`;
    fs.writeFileSync(this.in, "");
    this.read = 0;
  }

  async start() {
    // (A few seconds between launches.)
    await sleep(Math.max(0, lastLaunch + 4000 - Date.now()));
    lastLaunch = Date.now();
    const q = (s) => `'${s.replace(/'/g, "''")}'`;
    const env = Object.entries(this.env).filter(([k]) => /^NOOBIFY_[A-Z_]+$/.test(k)).map(([k, v]) => `$env:${k}=${q(v)}; `).join("");
    const ps = `$env:APPDATA=${q(this.win)}; $env:LOCALAPPDATA=${q(this.win)}; $env:NOOBIFY_RELAY=${q(site)}; ${env}(Start-Process -FilePath ${q(execFileSync("wslpath", ["-w", exe], { windowsHide: true }).toString().trim())} -ArgumentList ${q(["--offscreen", ...this.args].join(" "))} -WindowStyle Hidden -PassThru).Id`;
    this.pid = Number(execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", ps], { windowsHide: true }).toString().trim());
    running.push(this.pid);
    await this.saw(/ready$/, 30_000);
    if (!this.fresh) this.say(`name ${this.name}`);
  }

  // Closed as for an update (`updatequit`), and started again on the same profile as
  // another version would be (`--e2e-version`), as the update does. Where its lines
  // from then on begin, to look through.
  async updated() {
    this.say("updatequit");
    for (let i = 0; i < 60 && !this.gone(); i++) await sleep(250);
    if (!this.gone()) throw new Error(`${this.name} didn't close for its update`);
    running.splice(running.indexOf(this.pid), 1);
    fs.writeFileSync(this.in, "");
    // (The last of `lines()` is what follows the last line: none yet.)
    this.read = Math.max(0, this.lines().length - 1);
    const from = this.read;
    this.args = [...this.args.filter((a, i, all) => a !== "--e2e-version" && all[i - 1] !== "--e2e-version"), "--e2e-version", "9.9.9-e2e"];
    await this.start();
    return from;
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
      await sleep(150);
    }
    throw new Error(`${this.name} never said ${what}`);
  }

  // Its status, read without moving on past anything else it says meanwhile (what a
  // step waits for next can come before the answer).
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

  // Whether the process has ended (one that never started is not running: asked of
  // tasklist by no id, it answered with an error, taken for "still running").
  gone() {
    if (!this.pid) return true;
    try {
      return !execFileSync("tasklist.exe", ["/FI", `PID eq ${this.pid}`, "/NH"], { windowsHide: true }).toString().includes(String(this.pid));
    } catch {
      return false;
    }
  }

  kill() {
    try {
      execFileSync("taskkill.exe", ["/PID", String(this.pid), "/F"], { stdio: "ignore", windowsHide: true });
    } catch {}
    running.splice(running.indexOf(this.pid), 1);
  }

  dump() {
    // Whether it was still running (a hang) or not (a crash), and what crash.log says.
    let crash = "";
    try {
      crash = fs.readFileSync(`${this.wsl}/noobify/crash.log`, "utf8").trim();
    } catch {}
    console.error(`---- ${this.name} said (${this.gone() ? "no longer running" : "still running"}):\n` + this.lines().slice(-40).join("\n") + (crash ? `\n---- ${this.name}'s crash.log:\n${crash}` : ""));
  }
}

// A stand-in for Discord (scripts/fake-discord.mjs) on a pipe of its own, for one
// noobify: what it was sent (`sent()`), and what it sends that noobify (`send`).
async function fakeDiscord(name) {
  const pipe = `\\\\.\\pipe\\noobify-e2e-${name}-${Math.random().toString(36).slice(2, 10)}`;
  const out = { win: `${base.win}\\discord-${name}-out.txt`, wsl: `${base.wsl}/discord-${name}-out.txt` };
  const input = { win: `${base.win}\\discord-${name}-in.txt`, wsl: `${base.wsl}/discord-${name}-in.txt` };
  fs.writeFileSync(input.wsl, "");
  const script = execFileSync("wslpath", ["-w", path.join(repo, "scripts/fake-discord.mjs")], { windowsHide: true }).toString().trim();
  spawn(winNode, [script, pipe, out.win, input.win], { stdio: "ignore", detached: true, windowsHide: true }).unref();
  const sent = () => {
    try {
      return fs.readFileSync(out.wsl, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
    } catch {
      return [];
    }
  };
  for (let i = 0; i < 100 && !sent().some((m) => m.listening); i++) await sleep(100);
  const up = sent().find((m) => m.listening);
  if (!up) throw new Error(`the Discord stand-in for ${name} didn't start`);
  running.push(up.pid);
  return { pipe, sent, send: (msg) => fs.appendFileSync(input.wsl, JSON.stringify(msg) + "\n"), quit: () => fs.appendFileSync(input.wsl, "quit\n") };
}

// Waits for `f` to give something.
async function waitFor(f, what, ms = 20_000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = await f();
    if (v) return v;
    await sleep(250);
  }
  throw new Error(`never: ${what}`);
}

// A party's invite link's door and pass ("/p/<door>?k=<pass>").
const doorOf = (link) => new URL(link).pathname.split("/")[2];
const passOf = (link) => new URL(link).searchParams.get("k");

// ---- The party ----
const timed = {};
const timing = {};
const step = async (what, f) => {
  const at = Date.now();
  await f();
  timed[what] = ((Date.now() - at) / 1000).toFixed(1);
};
let all = [];
try {
  if (!site) {
    site = await startRelay();
    log("relay up at", site);
  }
  const temp = windowsTemp();
  const dir = `noobify-e2e-${Math.random().toString(36).slice(2, 10)}`;
  base = { win: `${temp.win.replace(/\\$/, "")}\\${dir}`, wsl: `${temp.wsl.replace(/\/$/, "")}/${dir}` };
  fs.mkdirSync(`${base.wsl}/songs`, { recursive: true });
  const songs = ["One", "Two", "Three", "Four", "Five"].map((n, i) => {
    silence(`${base.wsl}/songs/E2E - ${n}.wav`, 120 + i);
    return `${base.win}\\songs\\E2E - ${n}.wav`;
  });
  // (Everyone's: `youtube:e2e<Name>`, as long as the e2e build says they are.)
  for (const n of ["Six", "Seven", "Eight", "L1", "L2", "Q1", "Q2", "Q3"]) silence(`${base.wsl}/songs/${n}.wav`, 200);
  // Records the test's catalogue knows, as everyone fetches them.
  silence(`${base.wsl}/songs/Shared.wav`, 150);
  silence(`${base.wsl}/songs/Second.wav`, 160);
  // Files of each one's own, tagged: the host's, Ari's and Bea's, in folders of theirs.
  const own = (who, file, secs, tags) => {
    fs.mkdirSync(`${base.wsl}/own-${who}`, { recursive: true });
    silence(`${base.wsl}/own-${who}/${file}.wav`, secs, tags);
    return `${base.win}\\own-${who}\\${file}.wav`;
  };
  const S1 = { title: "Shared Song", artist: "Matchers" };
  const S2 = { title: "Second Song", artist: "Matchers" };
  const S3 = { title: "Twin Song", artist: "Pair" };
  const S4 = { title: "Lonely Tune", artist: "Nobody Known" };
  const files = {
    hostS1: own("host", "s1", 150, S1),
    beaS1: own("bea", "copy of s1", 151, S1),
    ariS2: own("ari", "s2", 159, S2),
    ariS3: own("ari", "s3", 130, S3),
    hostS3: own("host", "twin", 131, S3),
    ariS4: own("ari", "s4", 140, S4),
  };
  const host = new Noobify("Hana");
  const ari = new Noobify("Ari");
  const bea = new Noobify("Bea");
  all = [host, ari, bea];
  await step("start", async () => {
    for (const n of all) await n.start();
  });
  log("three noobifys up");

  let door;
  await step("party", async () => {
    host.say(`party ${songs.join("|")}`);
    await host.saw(/along: sharing in the room/);
    door = (await host.status()).door;
    check(door, "the host starts a party, in a room of its own");
  });

  // Each friend knocks (by the link the page's "Ask to listen along" opens), and is let in.
  const letIn = async (who) => {
    who.say(`knock ${door}`);
    await who.saw(/along: knocked; waiting to be let in/);
    await host.saw(/along: a friend knocked/);
    host.say("accept");
    await who.saw(/along: listening along/);
    // (The host's own file, which nobody else has a copy of.)
    await who.saw(/along: One isn't anywhere here/);
    await host.saw(/along: a friend said who they are/);
  };
  let ariToken;
  await step("knocks", async () => {
    await letIn(ari);
    ariToken = (await ari.status()).token;
    await letIn(bea);
    const s = await host.status();
    check(s.hosting === 2 && s.members.join() === "Ari,Bea", "two friends knock, are let in and follow the host's song");
  });

  // Reactions: three hearts in a row reach everyone else in the party.
  await step("react", async () => {
    for (let i = 0; i < 3; i++) ari.say("react heart");
    // (In one message, or two should the half second they're counted in end between them.)
    const hearts = async (who) => {
      let n = 0;
      while (n < 3) n += Number((await who.saw(/react heard heart x(\d+)/))[1]);
      return n;
    };
    check((await hearts(host)) === 3 && (await hearts(bea)) === 3, "a friend's three hearts reach the host and the other friend");
    check(!ari.lines().some((l) => /react heard/.test(l)), "and not back to her");
    // Each keeps them with the song for their recap (src/party_log.rs): Ari's as hers,
    // the others' as a friend's (by her id in the party, not the host's).
    // (Written down at its next look, about a second on, after that round's sharing,
    // which takes as long as the room does to answer: so waited for, not timed.)
    const hearts_kept = (who, mine) => {
      const now = JSON.parse(fs.readFileSync(`${who.wsl}/noobify/party-now.json`, "utf8"));
      return (now.reactions || []).filter((r) => r.emoji === "heart" && (r.from === now.me) === mine && r.from !== "host").reduce((n, r) => n + r.n, 0);
    };
    const kept = () => hearts_kept(ari, true) === 3 && hearts_kept(host, false) === 3 && hearts_kept(bea, false) === 3;
    const by = Date.now() + 10000;
    while (!kept() && Date.now() < by) await sleep(250);
    check(kept(), "and each one's record of the party keeps them, for its recap");
  });

  // A like in the party: handed on through the room, kept with the song for the host's
  // and the other friend's recaps ("Saved by"), as hers in her own.
  await step("like", async () => {
    ari.say("like");
    await host.saw(/liked heard/);
    await bea.saw(/liked heard/);
    check(!ari.lines().some((l) => /liked heard/.test(l)), "a like reaches the host and the other friend, not back to her");
    const liked = (who, mine) => {
      const now = JSON.parse(fs.readFileSync(`${who.wsl}/noobify/party-now.json`, "utf8"));
      return (now.likes || []).some(([, from]) => (from === now.me) === mine && from !== "host");
    };
    const kept = () => liked(ari, true) && liked(host, false) && liked(bea, false);
    const by = Date.now() + 10000;
    while (!kept() && Date.now() < by) await sleep(250);
    check(kept(), "and each one's record of the party keeps it, for its recap");
  });

  // Someone's stats, asked of their own noobify through the room (to them alone), by a
  // friend, the host and of the host; then not shared, once she says so.
  await step("stats", async () => {
    const card = /stats (?:Hana|Ari|Bea) (card \S+|not-shared|unreached)$/;
    ari.say("stats Bea");
    host.say("stats Ari");
    bea.say("stats Hana");
    const [a, h, b] = [(await ari.saw(card))[1], (await host.saw(card))[1], (await bea.saw(card))[1]];
    check([a, h, b].every((c) => c.startsWith("card")), `a friend's stats card comes from their noobify: friend to friend, host to friend, friend to host (${a}; ${h}; ${b})`);
    bea.say("sharestats off");
    await sleep(500);
    // (Asked afresh: one ask in 10 s from each noobify.)
    ari.say("statsagain Bea");
    const not = (await ari.saw(card, 25_000))[1];
    check(not === "not-shared", `and once she stops sharing them, she is asked and says so (${not})`);
    bea.say("sharestats on");
  });

  await step("skip", async () => {
    host.say("next");
    await ari.saw(/along: Two isn't anywhere here/);
    await bea.saw(/along: Two isn't anywhere here/);
    const [a, b] = [await ari.status(), await bea.status()];
    check(a.following === door && b.following === door && a.failed && b.failed, "the host skips to a file of theirs nobody else has: both stay, silent, saying they can't play it");
  });

  // A song changed in the party, timed: who changed it sees it at once, and everyone
  // starts it together, within a few seconds, however long each takes to fetch it.
  const change = async (who, uri, name) => {
    who.say(`pick ${uri} ${name}`);
    const picked = Number((await who.saw(new RegExp(`picked ${uri} (\\d+)`)))[1]);
    const shows = Number((await who.saw(new RegExp(`shows ${uri} (\\d+)`), 15_000))[1]) - picked;
    const starts = [];
    for (const n of [host, ari, bea]) starts.push(Number((await n.saw(new RegExp(`plays ${uri} (\\d+)`), 15_000))[1]) - picked);
    const spread = Math.max(...starts) - Math.min(...starts);
    timing[name] = `${who.name} sees it in ${shows} ms; starts ${starts.join("/")} ms (host/Ari/Bea); spread ${spread} ms`;
    log(name + ":", timing[name]);
    check(shows < 250, `${who.name}, who changed the song, sees the new one at once (${shows} ms)`);
    check(Math.max(...starts) < 3000, `everyone hears it within 3 s (${Math.max(...starts)} ms)`);
    check(spread < 250, `all together (${spread} ms apart)`);
  };
  await step("sync", async () => {
    for (const n of all) n.say(`songs ${base.win}\\songs`);
    host.say("control on");
    // Fetching takes each its own time: the host the least, a friend over a second.
    host.say("fetch 300");
    ari.say("fetch 1200");
    bea.say("fetch 700");
    // (The party says it is everyone's with its next word, two seconds on at most.)
    await sleep(3000);
    await change(ari, "youtube:e2eSix", "Six");
    await sleep(1500);
    await change(host, "youtube:e2eSeven", "Seven");
  });

  // Waits for `who`'s status to fit `ok`, a few seconds at most.
  const until = async (who, ok, ms = 8000) => {
    const end = Date.now() + ms;
    let s;
    while (Date.now() < end) {
      s = await who.status();
      if (ok(s)) return s;
      await sleep(250);
    }
    return s;
  };
  const ids = {};

  await step("list", async () => {
    ids.ari = (await ari.status()).my_id;
    ids.bea = (await bea.status()).my_id;
    // Songs queued by hand, by the host and by a friend.
    // (One after the other: the host's own, read from its test file, could otherwise come
    // after Bea's, over the relay.)
    host.say("queue youtube:e2eQ1 Q1");
    await until(host, (s) => s.queue.includes("youtube:e2eQ1"));
    bea.say("queue youtube:e2eQ2 Q2");
    await until(host, (s) => s.queue.includes("youtube:e2eQ2"));
    // A friend plays a list from its first song.
    ari.say("picklist youtube:e2eEight Eight|youtube:e2eL1 L1|youtube:e2eL2 L2");
    for (const n of all) await n.saw(/plays youtube:e2eEight/, 15_000);
    const want = ["youtube:e2eQ1 host", `youtube:e2eQ2 ${ids.bea}`, `youtube:e2eL1 ${ids.ari}`, `youtube:e2eL2 ${ids.ari}`].join();
    const h = await until(host, (s) => s.up_next.join() === want);
    check(h.up_next.join() === want, `a friend plays a list: it plays now, and the party's up next is what was queued, then the rest of the list, as theirs (${h.up_next.join()})`);
    const a = await until(ari, (s) => s.up_next.join() === want);
    check(a.up_next.join() === want, "and so the friend sees it");
    // The host plays a list of its own: the friend's list's rest goes, what was queued stays.
    host.say("picklist youtube:e2eSix Six|youtube:e2eSeven Seven");
    for (const n of all) await n.saw(/plays youtube:e2eSix/, 15_000);
    const want2 = ["youtube:e2eQ1 host", `youtube:e2eQ2 ${ids.bea}`, "youtube:e2eSeven host"].join();
    const h2 = await until(host, (s) => s.up_next.join() === want2);
    check(h2.up_next.join() === want2, `the host plays a list of its own: it replaces the friend's, after what was queued (${h2.up_next.join()})`);
    host.say("unqueue youtube:e2eQ1");
    host.say("unqueue youtube:e2eQ2");
    host.say("unqueue youtube:e2eSeven");
  });

  await step("files", async () => {
    for (const n of all) n.say("release Matchers|Shared Song|150|youtube:e2eShared");
    for (const n of all) n.say("release Matchers|Second Song|160|youtube:e2eSecond");
    bea.say(`import ${files.beaS1}`);
    host.say(`import ${files.hostS3}`);
    await sleep(500);
    // The host's file that is a record: Ari plays the record, Bea her own copy.
    host.say(`pickfile ${files.hostS1}`);
    await host.saw(/plays local:/, 15_000);
    await ari.saw(/plays youtube:e2eShared/, 15_000);
    await bea.saw(/along: Shared Song plays here from a file of this PC's/);
    await bea.saw(/plays local:/, 15_000);
    check(true, "the host plays a file of theirs: a friend hears its record, another her own copy");
    // Ari's file that is a record: the host and Bea play the record, Ari her file.
    ari.say(`pickfile ${files.ariS2}`);
    await ari.saw(/plays local:/, 15_000);
    await host.saw(/plays youtube:e2eSecond/, 15_000);
    await bea.saw(/plays youtube:e2eSecond/, 15_000);
    check((await ari.status()).following === door, "a friend plays a file of theirs: it is the party's song, everyone hears its record, and she her file, still in the party");
    // Ari's file the host has a copy of, and Bea none: Bea stays, silent, in time.
    ari.say(`pickfile ${files.ariS3}`);
    await host.saw(/along: Twin Song plays here from a file of this PC's/);
    await host.saw(/plays local:/, 15_000);
    await ari.saw(/plays local:/, 15_000);
    await bea.saw(/along: Twin Song isn't anywhere here/, 15_000);
    const b = await until(bea, (s) => s.failed);
    const hs = await until(host, (s) => s.members.length === 2);
    check(b.following === door && b.failed && hs.members.join() === "Ari,Bea", "a file the host has a copy of: the host and its owner hear it; one with no copy stays in the party, saying she can't play it");
    // Ari's file nobody has: not played; she's told, and stays.
    ari.say(`pickfile ${files.ariS4}`);
    await host.saw(/along: a listener's Lonely Tune isn't played/, 15_000);
    await ari.saw(/along: the room didn't play the song asked for/, 15_000);
    const a = await ari.status();
    check(a.following === door, "a file nobody else has a copy of isn't played for the party, and its owner stays in it");
  });

  await step("ask", async () => {
    host.say("control off");
    await sleep(3000);
    // Only the host steers: a song picked is asked about, and nothing leaves without a yes.
    ari.say("pick youtube:e2eSix Six");
    await ari.saw(/along: asking whether to leave the party/);
    check((await ari.status()).leave_asked === "Six", "a friend who may not steer picks a song: asked whether to leave the party to play it");
    ari.say("stay");
    await ari.saw(/along: staying in the party/);
    const a = await ari.status();
    check(a.following === door && !a.leave_asked, "Stay: still in the party");
    // Add to queue is anyone's.
    ari.say("queue youtube:e2eQ3 Q3");
    await ari.saw(/along: asking the host: "queue"/);
    const h = await until(host, (s) => s.queue.includes("youtube:e2eQ3"));
    check(h.queue.includes("youtube:e2eQ3"), "a friend adds a song to the queue, and it joins the host's");
    host.say("unqueue youtube:e2eQ3");
    // Leave: out of the party, playing her own file.
    ari.say(`pickfile ${files.ariS4}`);
    await ari.saw(/along: asking whether to leave the party/);
    ari.say("leaveparty");
    await ari.saw(/along: left the room/);
    await ari.saw(/plays local:/, 15_000);
    check((await ari.status()).following === null, "Leave: out of the party, playing what she picked");
    // The host plays a file of theirs, and she comes back to it mid-song.
    host.say(`pickfile ${files.hostS1}`);
    await bea.saw(/plays local:/, 15_000);
    await sleep(4000);
    ari.say("rejoin");
    await ari.saw(/along: listening along/);
    await ari.saw(/plays youtube:e2eShared/, 15_000);
    await ari.saw(/along: to \d+\.\d s/, 15_000);
    check((await ari.status()).following === door, "back in the party mid-song: she hears its record, from where the party is");
  });

  await step("remove", async () => {
    host.say("remove Ari");
    await host.saw(/along: put someone out of the party/);
    await ari.saw(/along: the host took this noobify out of the party/);
    check((await ari.status()).following === null, "the host puts a friend out, who is told and stops following");
    ari.say("rejoin");
    await ari.saw(/along: not let into the room/);
    check((await answer(door, "as=listener", { "X-Noobify-Token": ariToken })) === 403, "and can't come back on their old token");
    const s = await host.status();
    check(s.members.join() === "Bea", "the party is the host and the other friend");
    // Each keeps their own record of the party (src/party_log.rs): Ari's ended as she
    // went, so a song played after isn't in her recap or its mix; Bea's has it.
    // (When, by the noobifys' clock, which is Windows': WSL's, this script's, can be
    // seconds off it.)
    await sleep(2000);
    host.say("pick youtube:e2eSix Six");
    const out = Number((await host.saw(/picked youtube:e2eSix (\d+)/))[1]);
    await bea.saw(/plays youtube:e2eSix/, 15_000);
    await sleep(1500);
    const read = (who, file) => JSON.parse(fs.readFileSync(`${who.wsl}/noobify/${file}`, "utf8"));
    const recap = read(ari, "parties.json")[0];
    const beaNow = read(bea, "party-now.json");
    check(recap && recap.stretch.plays.length > 0 && recap.stretch.plays.every((p) => p.at < out), "a friend out of the party early has a recap of only what played while she was in it");
    check(beaNow.plays.some((p) => p.key === "youtube:e2eSix" && p.at >= out - 500), "while the others' record of it goes on");
    // (The host's file again, for the hand over to start from.)
    host.say(`pickfile ${files.hostS1}`);
    await bea.saw(/plays local:/, 15_000);
    await sleep(2000);
  });

  await step("hand", async () => {
    // (The host's file plays; Bea hears her own copy of it.)
    const before = await bea.status();
    host.say("leave");
    await host.saw(/along: left the party to its next host/);
    await bea.saw(/along: the host left: this noobify hosts the party now/);
    await bea.saw(/along: sharing in the room/);
    const s = await bea.status();
    check(s.door === door && s.started, "the host leaves, and the party carries on in the same room with its friend as host");
    check(before.uri && before.uri.startsWith("local:") && s.uri === before.uri, "the host's file playing as it left plays on from her copy, not started over");
  });

  await step("end", async () => {
    bea.say("end");
    await bea.saw(/along: ended the party/);
    check((await knockAt(door)) === 410, "its last one ends it, and the room is closed at once");
  });

  await step("quit", async () => {
    host.say(`party ${songs.join("|")}`);
    await host.saw(/along: sharing in the room/);
    const second = (await host.status()).door;
    check(second && second !== door, "a party started again is a new room");
    host.say("quit");
    for (let i = 0; i < 40 && !host.gone(); i++) await sleep(250);
    // The room closes as the host goes, which the relay may hear a moment after the
    // process is gone (a busy computer): asked until it has, for a few seconds at most.
    // (Well short of how long a room is kept for a host that dropped, `EMPTY_MS`: one
    // that went without closing its room is still caught.)
    let closed = 0;
    const until = Date.now() + Math.min(3000, EMPTY_MS / 2);
    while (host.gone() && (closed = await knockAt(second)) !== 410 && Date.now() < until) await sleep(250);
    check(host.gone() && closed === 410, "a host alone closing noobify closes its room as it goes");
    running.splice(running.indexOf(host.pid), 1);
  });

  await step("drop", async () => {
    bea.say(`party ${songs.join("|")}`);
    await bea.saw(/along: sharing in the room/);
    const third = (await bea.status()).door;
    bea.kill();
    await sleep(1000);
    check((await knockAt(third)) === 404, "a host alone that drops (noobify killed) has its room kept for it a moment");
    await sleep(EMPTY_MS + 2000);
    check((await knockAt(third)) === 410, "then the room is closed");
  });
  // A host with nothing playing starts a party with "Invite someone", and someone just
  // onboarded follows the link's door in. Over the knock, how much CPU and memory each
  // takes (the asks card up, the ask answered): nothing spins, nothing keeps growing.
  const ivy = new Noobify("Ivy");
  const newbie = new Noobify("Newbie", { fresh: true });
  all.push(ivy, newbie);
  await step("invite", async () => {
    await ivy.start();
    await newbie.start();
    ivy.say("invite");
    const link = (await ivy.saw(/invite (\S+)$/))[1];
    const invited = doorOf(link);
    check(new URL(link).pathname === `/p/${invited}` && invited === (await ivy.status()).door, "a host with nothing playing has an invite link to its party's page, at its room's door");
    await ivy.saw(/along: sharing in the room/);
    const before = usage([ivy, newbie]);
    newbie.say(`knock ${invited}`);
    await newbie.saw(/along: knocked; waiting to be let in/);
    await ivy.saw(/along: a friend knocked/);
    // (The ask waits on the host a while, its card up.)
    await sleep(6000);
    const asked = usage([ivy, newbie], before);
    ivy.say("accept");
    await newbie.saw(/along: listening along/);
    await sleep(6000);
    const after = usage([ivy, newbie], asked);
    for (const [when, u] of [["waiting", asked], ["let in", after]]) log(`${when}: ${u.map((x) => `${x.name} ${x.cpu}% of a core, ${x.mb} MB`).join("; ")}`);
    check(newbie.lines().every((l) => !/knock said/.test(l)), "someone just onboarded follows the invite's door into the party");
    check([...asked, ...after].every((x) => x.cpu < 50) && after.every((x, i) => x.mb < asked[i].mb + 64), "nobody spins a core or keeps growing over a knock and its answer");
  });

  // A host YouTube holds back (its song waiting on the limit), its Discord status on (in
  // a test run, Discord itself is never reached): the door its status offers is held
  // while the song still loads (beta.5's wasn't, until the song played: a friend's
  // Listen along there was turned away), and its invite lets a friend in all the same.
  // (A stand-in for Discord, running: with Discord closed its status shows nowhere, and
  // nothing is offered, see `along::discord_shows`.)
  const yukiDiscord = await fakeDiscord("yuki");
  const yuki = new Noobify("Yuki", { args: ["--pretend-limit", "youtube=30"], env: { NOOBIFY_DISCORD_PIPE: yukiDiscord.pipe }, extra: { discord: true } });
  const nova = new Noobify("Nova", { fresh: true });
  all.push(yuki, nova);
  await step("held", async () => {
    await yuki.start();
    await nova.start();
    yuki.say(`songs ${base.win}\\songs`);
    yuki.say("fetch 20000");
    yuki.say("pick youtube:e2eSix Six");
    await sleep(5000);
    const offered = (await yuki.status()).door;
    check((await knockAt(offered)) === 101, "a host on Discord holds the room its status offers while its song still loads");
    // (That knock, gone at once, gone from the host's asks too.)
    await yuki.saw(/along: a friend knocked/);
    await sleep(1000);
    yuki.say("invite");
    const invited = doorOf((await yuki.saw(/invite (\S+)$/))[1]);
    nova.say(`knock ${invited}`);
    await yuki.saw(/along: a friend knocked/);
    yuki.say("accept");
    await nova.saw(/along: listening along/);
    check(true, "a host held back by YouTube invites, and the one invited gets in");
    // Its noobify gone (killed: no word to the relay), a knock is told so as it is.
    nova.say("leave");
    yuki.kill();
    await sleep(1000);
    nova.say(`knock ${invited}`);
    const said = (await nova.saw(/knock said (.*)$/))[1];
    check(/isn't reachable/.test(said) && !/sharing/.test(said), "a knock at a host gone without a word is told its noobify isn't reachable");
    yukiDiscord.quit();
  });
  // ---- The party's invite link ----
  // Ivy's party (Newbie in it) has its link; Lou has noobify, and the link.
  const lou = new Noobify("Lou");
  all.push(lou);
  const following = async (who) => (await who.status()).following;
  const leaves = async (who) => {
    who.say("leave");
    await waitFor(async () => (await following(who)) === null, `${who.name} leaves`);
    await sleep(1500);
  };
  const asks = async (host, name) => waitFor(async () => (await host.status()).asking.includes(name), `${host.name} is asked by ${name}`);
  let link;
  await step("link", async () => {
    await lou.start();
    // (A song on: the page shows it, and friends in say who they are.)
    for (const n of [ivy, newbie, lou]) n.say(`songs ${base.win}\\songs`);
    ivy.say("pick youtube:e2eSeven Seven");
    await newbie.saw(/plays youtube:e2eSeven/, 15_000);
    ivy.say("invite");
    link = (await ivy.saw(/invite (\S+)$/))[1];
    const door = (await ivy.status()).door;
    check(doorOf(link) === door && /^[A-Za-z0-9_-]{16,64}$/.test(passOf(link)) && link === `${site}/p/${door}?k=${passOf(link)}`, "a party's invite link is its page, with the party's pass");
    // What the page opens: noobify, at the party, with the pass.
    const page = await fetch(`${site}/p/${door}?k=${passOf(link)}`);
    const html = await page.text();
    const opens = html.match(/id="go" data-app href="([^"]+)"/)?.[1].replaceAll("&#38;", "&");
    check(page.status === 200 && opens === `noobify://along?d=${door}&k=${passOf(link)}`, "its page opens noobify at the party, with the pass");
    check(html.includes("<h1>Seven</h1>") && /(Ivy&#39;s|A) listening party · 2 of 10 in it/.test(html) && /og:title" content="Seven/.test(html), `and shows what it plays now, and how full it is (${html.includes("Ivy&#39;s") ? "and whose" : "its host's name not in what it shares"})`);
    lou.say(`open ${opens}`);
    await ivy.saw(/along: a friend with the invite link: let in/);
    await lou.saw(/along: listening along/);
    await waitFor(async () => (await ivy.status()).members.includes("Lou"), "Lou in Ivy's party");
    check((await following(lou)) === door && !(await ivy.status()).asking.length, "a friend opening the link joins straight in, the host asked nothing");
    await leaves(lou);
    // The host has the link ask first.
    ivy.say("linkjoins ask");
    // (Taken in by Ivy before Lou knocks: they read their asks each on their own.)
    await ivy.saw(/> linkjoins ask$/);
    lou.say(`open ${opens}`);
    await ivy.saw(/along: a friend knocked$/);
    await asks(ivy, "Lou");
    check((await following(lou)) === null, "with \"Ask me first\", the link asks the host");
    ivy.say("accept");
    await lou.saw(/along: listening along/);
    await leaves(lou);
    // A new link: the old one asks.
    ivy.say("linkjoins straight");
    ivy.say("resetlink");
    await ivy.saw(/along: made a new invite link/);
    lou.say(`open ${opens}`);
    await ivy.saw(/along: a friend knocked$/);
    await asks(ivy, "Lou");
    check((await following(lou)) === null, "after Make a new link, the old link asks");
    ivy.say("accept");
    await lou.saw(/along: listening along/);
    await leaves(lou);
    ivy.say("invite");
    const fresh = (await ivy.saw(/invite (\S+)$/))[1];
    check(doorOf(fresh) === door && passOf(fresh) !== passOf(link), "and the invite link is a new one");
    // The new link, pasted in the search box: straight in.
    lou.say(`paste ${fresh}`);
    await ivy.saw(/along: a friend with the invite link: let in/);
    await lou.saw(/along: listening along/);
    await waitFor(async () => (await ivy.status()).members.includes("Lou"), "Lou in Ivy's party");
    check((await following(lou)) === door, "the new link pasted in noobify's search joins straight in");
    // Blocked: turned down, link or not.
    ivy.say("block Lou");
    await lou.saw(/along: the host took this noobify out of the party/);
    await sleep(1500);
    lou.say(`paste ${fresh}`);
    await ivy.saw(/along: a knock by a name blocked in this party: turned down/);
    const said = (await lou.saw(/knock said (.*)$/))[1];
    check((await following(lou)) === null && !(await ivy.status()).members.includes("Lou"), `someone blocked is turned down, even with the link (told: ${said})`);
    // An older link, its song's page at the party's door (/play?d=): still the party, and
    // asks; as does a knock with no pass at all (an older noobify's).
    const old = await fetch(`${site}/play?d=${door}`);
    const oldHtml = await old.text();
    const oldOpens = oldHtml.match(/href="(noobify:\/\/along[^"]*)"/)?.[1].replaceAll("&#38;", "&") || "";
    check(old.status === 200 && oldOpens.startsWith(`noobify://along?d=${door}&t=Seven`) && !oldOpens.includes("k=") && oldHtml.includes("<h1>Seven</h1>") && old.headers.get("cache-control") === "no-store", "an older link to the party (/play?d=) still opens it, and shows what it plays now");
    check((await knockAt(door)) === 101, "a knock with no pass gets in to wait");
    await ivy.saw(/along: a friend knocked$/);
    check(!(await ivy.status()).members.includes("e2e"), "and is asked about, as before the link had a pass");
  });

  // ---- Discord's Join (a stand-in for Discord: never the real one) ----
  const deeDiscord = await fakeDiscord("dee");
  const daxDiscord = await fakeDiscord("dax");
  const dee = new Noobify("Dee", { env: { NOOBIFY_DISCORD_PIPE: deeDiscord.pipe }, extra: { discord: true } });
  // (Started by Discord for a friend's Join, as Discord does: `--discord`.)
  const dax = new Noobify("Dax", { args: ["--discord"], env: { NOOBIFY_DISCORD_PIPE: daxDiscord.pipe }, extra: { discord: true } });
  all.push(dee, dax);
  await step("discord", async () => {
    await dee.start();
    dee.say(`party ${songs.join("|")}`);
    await dee.saw(/along: sharing in the room/);
    const door = (await dee.status()).door;
    const status = () => deeDiscord.sent().filter((m) => m.cmd === "SET_ACTIVITY").at(-1)?.args?.activity;
    // A host's status keeps its buttons (Listen along / Join party, and where the song
    // lives), as anyone's does: Discord's own Join did nothing for a friend without
    // noobify, and Discord takes one or the other.
    const shown = await waitFor(() => status()?.buttons && status()?.party?.size && status(), "Dee's status with its buttons");
    check(!("secrets" in shown) && shown.buttons.length >= 1 && shown.buttons.every((b) => b.url.startsWith("https://")) && shown.party.size[1] === 10, "a host's Discord status has its buttons, and no Join of Discord's");
    // An older noobify's status still carries a Join (the door and the invite link's
    // pass): a friend following it still gets straight in.
    dee.say("invite");
    const deeLink = (await dee.saw(/invite (\S+)$/))[1];
    const secret = `${door}.${passOf(deeLink)}`;
    // A friend clicks Join: Discord starts their noobify, which joins straight in.
    await dax.start();
    daxDiscord.send({ evt: "ACTIVITY_JOIN", data: { secret } });
    await dee.saw(/along: a friend with the invite link: let in/);
    await dax.saw(/along: listening along/);
    check((await following(dax)) === door, "a friend's Join on Discord joins straight in");
    await waitFor(() => status()?.party?.size?.[0] === 2, "Dee's status says 2 in the party");
    // Someone's Ask to Join still asks the host, whose yes Discord is told.
    deeDiscord.send({ evt: "ACTIVITY_JOIN_REQUEST", data: { user: { id: "200000000000000002", username: "asker" } } });
    await asks(dee, "asker");
    dee.say("accept");
    await waitFor(() => deeDiscord.sent().some((m) => m.cmd === "SEND_ACTIVITY_JOIN_INVITE" && m.args?.user_id === "200000000000000002"), "Discord told of the yes");
    check(true, "an Ask to Join on Discord asks the host, and their yes goes back to Discord");
  });
  deeDiscord.quit();
  daxDiscord.quit();

  // ---- Back in the party after an update ----
  // Closed as for an update and started again as another version (see `updated`):
  // members are back in on their own token, a host with others in its party hands it on
  // and is back in it as a member, one person all through; a host alone ends its party.
  const rex = new Noobify("Rex");
  const mel = new Noobify("Mel");
  const sol = new Noobify("Sol");
  const tia = new Noobify("Tia");
  all.push(rex, mel, sol, tia);
  const knockIn = async (who, host, door) => {
    who.say(`knock ${door}`);
    await host.saw(/along: a friend knocked$/);
    host.say("accept");
    await who.saw(/along: listening along/);
  };
  const said = (who, from, what) => who.lines().slice(from).some((l) => what.test(l));
  const names = (list) => [...(list || [])].sort().join();
  let rexDoor;
  await step("rejoin", async () => {
    await rex.start();
    await mel.start();
    rex.say(`party ${songs.join("|")}`);
    await rex.saw(/along: sharing in the room/);
    rexDoor = (await rex.status()).door;
    await knockIn(mel, rex, rexDoor);
    await waitFor(async () => (await rex.status()).members.join() === "Mel", "Mel in Rex's party");
    const knocks = rex.lines().filter((l) => /along: a friend knocked/.test(l)).length;
    const from = await mel.updated();
    await mel.saw(/along: listening along/);
    check(said(mel, from, /along: updated from .*: going back into the party/) && (await mel.status()).following === rexDoor, "a member back from an update is back in the party");
    check(!fs.existsSync(`${mel.wsl}/noobify/rejoin.bin`), "and what it went back by is gone, used once");
    await waitFor(async () => (await rex.status()).members.join() === "Mel", "Mel back in Rex's list");
    await sleep(3000);
    check(rex.lines().filter((l) => /along: a friend knocked/.test(l)).length === knocks && (await rex.status()).members.join() === "Mel", "with no knock, and the host's list doesn't grow");
  });

  await step("rejoinhost", async () => {
    const from = await rex.updated();
    await mel.saw(/along: the host left: this noobify hosts the party now/);
    await rex.saw(/along: listening along/);
    check(said(rex, from, /along: updated from .*: going back into the party/) && (await rex.status()).following === rexDoor, "a host with a listener, back from an update, is in its party as a member");
    await waitFor(async () => (await mel.status()).members.join() === "Rex", "Rex in Mel's party");
    await sleep(3000);
    const [r, m] = [(await rex.status()).recap, (await mel.status()).recap];
    check(names(r.now?.people) === "Mel,You" && names(m.now?.people) === "Rex,You" && r.recaps === 0 && m.recaps === 0, `and both have the party as one stretch of two people (Rex: ${names(r.now?.people)}; Mel: ${names(m.now?.people)})`);
  });

  let solDoor;
  await step("lonehost", async () => {
    await sol.start();
    sol.say(`party ${songs.join("|")}`);
    await sol.saw(/along: sharing in the room/);
    solDoor = (await sol.status()).door;
    const from = await sol.updated();
    check((await knockAt(solDoor)) === 410 && !said(sol, from, /going back into the party/) && (await sol.status()).following === null, "a host alone closing for an update ends its party, and isn't back in it");
  });

  await step("joinalone", async () => {
    sol.say(`party ${songs.join("|")}`);
    await sol.saw(/along: sharing in the room/);
    const own = (await sol.status()).door;
    sol.say(`knock ${rexDoor}`);
    await sol.saw(/along: into another party: this one, with nobody else in it, ends/);
    await mel.saw(/along: a friend knocked$/);
    mel.say("accept");
    await sol.saw(/along: listening along/);
    check((await knockAt(own)) === 410 && (await sol.status()).following === rexDoor, "a host alone going into another party ends theirs, and knocks");
  });

  await step("joinhosting", async () => {
    await tia.start();
    tia.say(`party ${songs.join("|")}`);
    await tia.saw(/along: sharing in the room/);
    const own = (await tia.status()).door;
    rex.say("leave");
    await waitFor(async () => (await rex.status()).following === null, "Rex leaves Mel's party");
    await sleep(1500);
    await knockIn(rex, tia, own);
    await waitFor(async () => (await tia.status()).members.join() === "Rex", "Rex in Tia's party");
    tia.say(`knock ${rexDoor}`);
    await tia.saw(/along: into another party: asking the host first/);
    const asked = await tia.status();
    check(asked.join_asked === "Rex" && !asked.knocking, "a host with a listener going into another party is asked first, with who would host theirs");
    tia.say("joinanswer no");
    await tia.saw(/along: staying in this party/);
    await sleep(1500);
    const kept = await tia.status();
    check(kept.join_asked === null && !kept.knocking && kept.door === own && kept.members.join() === "Rex" && (await rex.status()).following === own, "Cancel keeps their party as it was");
    tia.say(`knock ${rexDoor}`);
    await tia.saw(/along: into another party: asking the host first/);
    tia.say("joinanswer yes");
    await rex.saw(/along: the host left: this noobify hosts the party now/);
    await mel.saw(/along: a friend knocked$/);
    mel.say("accept");
    await tia.saw(/along: listening along/);
    check((await tia.status()).following === rexDoor && (await rex.status()).started, "Hand over and join: their party carries on with its next host, and they knock at the other");
  });
  // ---- A host gone offline ----
  // Oli hosts, Pip listens; Oli's PC goes offline for 40 s (pretended: nothing real is
  // unplugged). Oli plays on what it has and doesn't try the room while offline; Pip
  // stays in the party, which goes on with Pip as host once the relay's grace is out.
  // Back, and held 10 s, Oli tries the room again (once, not on a timer meanwhile).
  const oli = new Noobify("Oli");
  const pip = new Noobify("Pip");
  all.push(oli, pip);
  await step("offline", async () => {
    await oli.start();
    await pip.start();
    for (const n of [oli, pip]) n.say(`songs ${base.win}\\songs`);
    oli.say("pick youtube:e2eSeven Seven");
    oli.say("invite");
    const own = doorOf((await oli.saw(/invite (\S+)$/))[1]);
    await oli.saw(/along: sharing in the room/);
    await knockIn(pip, oli, own);
    await pip.saw(/plays youtube:e2eSeven/, 15_000);
    const from = oli.lines().length;
    const went = Date.now();
    oli.say("offline 40");
    await oli.saw(/along: this PC is offline: the room waits until it is back/, 30_000);
    await oli.saw(/along: this PC is offline: the room is tried again once it is back/, 10_000);
    const during = await oli.status();
    check(during.uri === "youtube:e2eSeven" && !during.failed, `the host gone offline plays on what it has (${during.uri}, failed ${during.failed})`);
    check((await pip.status()).following === own, "its friend stays in the party meanwhile");
    const back = (await oli.saw(/along: (sharing in the room|the party has another host now)/, 75_000))[1];
    const took = (Date.now() - went) / 1000;
    const tries = oli.lines().slice(from).filter((l) => /along: (sharing in the room|the party has another host now|this PC is offline: the room is tried again)/.test(l)).length;
    log(`offline: back to the room after ${took.toFixed(1)} s (${back})`);
    check(took >= 50 && tries === 2, `the host tries the room again only once back and held, not while offline (${took.toFixed(1)} s, ${tries} notes)`);
    const p = await until(pip, (s) => s.started || s.following === own, 10_000);
    const o = await oli.status();
    check((p.started && o.following === null) || (p.following === own && o.door === own), `the party is whole again: ${p.started ? "Pip hosts it" : "Oli hosts it again, Pip in it"}`);
  });
  for (const n of [ari, newbie, nova, ivy, lou, dee, dax, rex, mel, sol, tia, oli, pip]) n.say("quit");
  await sleep(1500);
} catch (e) {
  if (!failed) console.error(t(), "FAIL", e.message);
  failed = true;
  for (const n of all) n.dump();
}
const total = ((Date.now() - began) / 1000).toFixed(0);
for (const [k, v] of Object.entries(timing)) console.log(`timing ${k}: ${v}`);
console.log(failed ? `party e2e failed after ${total} s` : `party e2e passed in ${total} s (${Object.entries(timed).map(([k, v]) => `${k} ${v}s`).join(", ")})`);
process.exit(failed ? 1 : 0);
