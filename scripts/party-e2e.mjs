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

// ---- The noobifys ----
function windowsTemp() {
  const win = execFileSync("powershell.exe", ["-NoProfile", "-Command", "[IO.Path]::GetTempPath()"]).toString().trim();
  return { win, wsl: execFileSync("wslpath", ["-u", win]).toString().trim() };
}

// A silent song: 8 kHz, 8 bits, `secs` long (each its own length, so its own song).
function silence(file, secs) {
  const n = 8000 * secs;
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + n, 4);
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
  fs.writeFileSync(file, Buffer.concat([head, Buffer.alloc(n, 128)]));
}

let lastLaunch = 0;
class Noobify {
  constructor(name) {
    this.name = name;
    this.win = `${base.win}\\${name}`;
    this.wsl = `${base.wsl}/${name}`;
    fs.mkdirSync(`${this.wsl}/noobify`, { recursive: true });
    // Silent, nothing on Discord, no tour, no updates, no radio once the queue is done.
    const config = { discord: false, discord_rev: 1, tour_seen: true, volume: 0.0, youtube_only: true, profile_name: name, update_auto: false, autoplay: false };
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
    const ps = `$env:APPDATA=${q(this.win)}; $env:LOCALAPPDATA=${q(this.win)}; $env:NOOBIFY_RELAY=${q(site)}; (Start-Process -FilePath ${q(execFileSync("wslpath", ["-w", exe]).toString().trim())} -ArgumentList '--offscreen' -PassThru).Id`;
    this.pid = Number(execFileSync("powershell.exe", ["-NoProfile", "-Command", ps]).toString().trim());
    running.push(this.pid);
    await this.saw(/ready$/, 30_000);
    this.say(`name ${this.name}`);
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
  for (const n of ["Six", "Seven"]) silence(`${base.wsl}/songs/${n}.wav`, 200);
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
    await who.saw(/along: One is a file of the host's/);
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

  await step("skip", async () => {
    host.say("next");
    await ari.saw(/along: Two is a file of the host's/);
    await bea.saw(/along: Two is a file of the host's/);
    check(true, "the host skips, and both follow");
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
    host.say("control off");
    await sleep(3000);
  });

  await step("ask", async () => {
    // (Only the host steers this party: a song to play now is asked to join its queue.)
    ari.say("ask youtube:e2eNoSong01 Asked Song");
    await ari.saw(/along: asking the host: "queue"/);
    let queued = false;
    for (let i = 0; i < 20 && !queued; i++) {
      queued = (await host.status()).queue.includes("youtube:e2eNoSong01");
      if (!queued) await sleep(250);
    }
    check(queued, "a friend asks for a song, and it joins the host's queue");
    // (Taken out again: nobody is to fetch it.)
    host.say("unqueue youtube:e2eNoSong01");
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
  });

  await step("hand", async () => {
    host.say("leave");
    await host.saw(/along: left the party to its next host/);
    await bea.saw(/along: the host left: this noobify hosts the party now/);
    await bea.saw(/along: sharing in the room/);
    const s = await bea.status();
    check(s.door === door && s.started, "the host leaves, and the party carries on in the same room with its friend as host");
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
  ari.say("quit");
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
