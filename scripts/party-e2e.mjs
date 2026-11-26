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
//
//   cargo.exe build --release --features e2e --target-dir target/e2e
//   node scripts/party-e2e.mjs [--exe target/e2e/release/noobify.exe] [--port 8799] [--relay http://localhost:8799]
//
// (From WSL, on Windows. Without --relay it runs wrangler dev itself, on --port.)
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import path from "node:path";

const began = Date.now();
const arg = (name, or) => {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : or;
};
const repo = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");
const exe = path.resolve(repo, arg("--exe", "target/e2e/release/noobify.exe"));
const port = Number(arg("--port", "8799"));
const EMPTY_MS = 6000;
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
      execFileSync("taskkill.exe", ["/PID", String(pid), "/F"], { stdio: "ignore" });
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
        execFileSync("sleep", ["0.5"]);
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
  wrangler = spawn("npx", ["--no-install", "wrangler@4", "dev", "--port", String(p), "--ip", "0.0.0.0", "--var", `EMPTY_MS:${EMPTY_MS}`, "--persist-to", state, "--show-interactive-dev-session=false"], { cwd: path.join(repo, "relay"), detached: true, stdio: ["ignore", "pipe", "pipe"] });
  let said = "";
  wrangler.stdout.on("data", (d) => (said += d));
  wrangler.stderr.on("data", (d) => (said += d));
  for (let i = 0; i < 120 && !/Ready on/.test(said); i++) await sleep(250);
  if (!/Ready on/.test(said)) {
    console.error(said.slice(-2000));
    throw new Error("wrangler dev didn't start");
  }
  return `http://localhost:${p}`;
}

// The relay's answer to a connection to the room at `door` (101: let in), let go of at
// once (a knock let in is a knock gone, to the host).
const answer = (door, q, headers = {}) =>
  new Promise((ok) => {
    const u = new URL(`${site}/room/${door}?${q}`);
    const r = http.request({ host: u.hostname, port: u.port, path: u.pathname + u.search, headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": "ZTJlIHRlc3Qga2V5IDEyMw==", ...headers } });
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

// How much CPU (percent of one core, since `since` was read) and memory (MB) each of
// `who` takes now.
function usage(who, since) {
  const ids = who.map((n) => n.pid).join(",");
  const out = execFileSync("powershell.exe", ["-NoProfile", "-Command", `Get-Process -Id ${ids} | ForEach-Object { \"$($_.Id) $($_.TotalProcessorTime.TotalSeconds) $($_.WorkingSet64)\" }`]).toString();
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
  const win = execFileSync("powershell.exe", ["-NoProfile", "-Command", "[IO.Path]::GetTempPath()"]).toString().trim();
  return { win, wsl: execFileSync("wslpath", ["-u", win]).toString().trim() };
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
  // `args`: more for its command line; `extra`: settings of its own.
  constructor(name, { fresh = false, args = [], extra = {} } = {}) {
    this.name = name;
    this.fresh = fresh;
    this.args = args;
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
    const ps = `$env:APPDATA=${q(this.win)}; $env:LOCALAPPDATA=${q(this.win)}; $env:NOOBIFY_RELAY=${q(site)}; (Start-Process -FilePath ${q(execFileSync("wslpath", ["-w", exe]).toString().trim())} -ArgumentList ${q(["--offscreen", ...this.args].join(" "))} -PassThru).Id`;
    this.pid = Number(execFileSync("powershell.exe", ["-NoProfile", "-Command", ps]).toString().trim());
    running.push(this.pid);
    await this.saw(/ready$/, 30_000);
    if (!this.fresh) this.say(`name ${this.name}`);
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

  async status() {
    this.say("status");
    return JSON.parse((await this.saw(/status (\{.*\})$/))[1]);
  }

  // Whether the process has ended.
  gone() {
    try {
      return !execFileSync("tasklist.exe", ["/FI", `PID eq ${this.pid}`, "/NH"]).toString().includes(String(this.pid));
    } catch {
      return false;
    }
  }

  kill() {
    try {
      execFileSync("taskkill.exe", ["/PID", String(this.pid), "/F"], { stdio: "ignore" });
    } catch {}
    running.splice(running.indexOf(this.pid), 1);
  }

  dump() {
    console.error(`---- ${this.name} said:\n` + this.lines().slice(-40).join("\n"));
  }
}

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
    check(host.gone() && (await knockAt(second)) === 410, "a host alone closing noobify closes its room as it goes");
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
    const invited = new URL(link).searchParams.get("d");
    check(/\/play\?d=/.test(link) && invited === (await ivy.status()).door, "a host with nothing playing has an invite link to its party's page, at its room's door");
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
  const yuki = new Noobify("Yuki", { args: ["--pretend-limit", "youtube=30"], extra: { discord: true } });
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
    const invited = new URL((await yuki.saw(/invite (\S+)$/))[1]).searchParams.get("d");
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
  });
  ari.say("quit");
  newbie.say("quit");
  nova.say("quit");
  ivy.say("quit");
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
