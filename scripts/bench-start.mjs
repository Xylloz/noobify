// How long noobify takes to be usable, and how heavy a large library is: started several
// times with a made-up library, two builds in turn when both are given, the middle run
// told. Sealed and unseen: `--offscreen` runs (nothing on screen, silent, no network, see
// `offscreen()` in src/main.rs), each with a profile of its own in a fresh temp folder,
// deleted after. The user's own noobify, its folder and its port are never touched.
//
//   cargo build --release --features e2e --target-dir target/e2e
//   node scripts/bench-start.mjs --exe target/e2e/release/noobify.exe [--before <older e2e exe>]
//        [--songs 5000] [--runs 5] [--rest-s 4]
//
// About 8 seconds a run. Told of each: `ready` (started until noobify answers), `frame`
// (what drawing the open 5,000-song playlist takes, the middle of several frames) and
// `ram` (the working set, `--rest-s` after it was ready).
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const arg = (name, fallback) => {
  const i = process.argv.indexOf(name);
  return i > 0 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
};
const songs = Number(arg("--songs", 5000)), runs = Number(arg("--runs", 5)), rest = Number(arg("--rest-s", 4));
const builds = [["before", arg("--before")], ["now", arg("--exe")]].filter(([, exe]) => exe).map(([name, exe]) => [name, path.resolve(exe)]);
if (!builds.some(([name]) => name === "now") || !(songs > 0 && runs > 0 && rest >= 0)) {
  console.error("bench-start: --exe <an e2e build of noobify> [--before <another>] [--songs n] [--runs n] [--rest-s n]");
  process.exit(2);
}
for (const [, exe] of builds) {
  // (Any other build would open a real window: only an e2e one hears `--offscreen`.)
  if (!fs.existsSync(exe) || !fs.readFileSync(exe).includes("e2e-in.txt")) {
    console.error(`bench-start: ${exe} isn't there, or is no e2e build`);
    process.exit(2);
  }
  if (exe.toLowerCase().startsWith(os.tmpdir().toLowerCase() + path.sep)) {
    console.error("bench-start: noobify is never run from inside the temp folder");
    process.exit(2);
  }
}

// (noobify counts its own memory on Windows only; Linux is asked for it, macOS isn't.)
const linuxMb = (pid) => Number(fs.readFileSync(`/proc/${pid}/status`, "utf8").match(/VmRSS:\s+(\d+)/)?.[1]) / 1024;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const middle = (all) => [...all].sort((a, b) => a - b)[Math.floor(all.length / 2)];
const quiet = { discord: false, discord_rev: 1, volume: 0, update_auto: false, autoplay: false, media_keys: false, global_keys: false, tour_seen: true, youtube_only: true, profile_name: "Bench" };
const library = JSON.stringify({ "own:1": Array.from({ length: songs }, (_, i) => ({ uri: `deezer:${9_000_000 + i}`, name: `Song ${(i * 7919) % songs}`, artists: `Artist ${i % 700}`, album: `Album ${i % 2300}`, duration_ms: 120_000 + ((i * 37) % 180_000), added_at: 1_700_000_000 + i })) });

async function run(exe) {
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-bench-start-"));
  const dir = path.join(base, "noobify"), said = path.join(dir, "e2e-out.txt"), tell = path.join(dir, "e2e-in.txt");
  fs.mkdirSync(dir);
  fs.writeFileSync(path.join(dir, "config.json"), JSON.stringify(quiet));
  fs.writeFileSync(path.join(dir, "library.json"), JSON.stringify({ lists: [["own:1", "Made up"]] }));
  fs.writeFileSync(path.join(dir, "playlist-extras.json"), library);
  fs.writeFileSync(tell, "");
  const lines = () => (fs.existsSync(said) ? fs.readFileSync(said, "utf8").split("\n") : []);
  const until = async (what, ms) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(5)) {
      const found = what(lines());
      if (found) return found;
    }
    throw new Error(`no answer within ${ms / 1000} s; it said: ${lines().slice(-3).join(" | ")}`);
  };
  const began = performance.now();
  const child = spawn(exe, ["--offscreen", "--page", "playlist"], { env: { ...process.env, APPDATA: base, LOCALAPPDATA: base, XDG_CONFIG_HOME: base, XDG_DATA_HOME: base, HOME: base, NOOBIFY_RELAY: "http://127.0.0.1:9" }, cwd: base, windowsHide: true, stdio: "ignore" });
  try {
    await until((l) => l.some((x) => /\bready\s*$/.test(x)), 30_000);
    const ready = performance.now() - began;
    await sleep(rest * 1000);
    const asks = 5;
    for (let i = 0; i < asks; i++) {
      fs.appendFileSync(tell, "metrics\n");
      await sleep(200);
    }
    const metrics = await until((l) => { const m = l.map((x) => x.match(/rss_mb=([\d.]+).*frame_ms=([\d.]+)/)).filter(Boolean); return m.length >= asks && m; }, 10_000);
    const ram = process.platform === "linux" ? linuxMb(child.pid) : middle(metrics.map((m) => Number(m[1])));
    fs.appendFileSync(tell, "quit\n");
    await Promise.race([new Promise((r) => child.once("exit", r)), sleep(5000)]);
    return { ready, frame: middle(metrics.map((m) => Number(m[2]))), ram };
  } finally {
    if (child.exitCode === null) {
      // (Only the one started here, and what it started.)
      if (process.platform === "win32") spawnSync("taskkill", ["/pid", String(child.pid), "/t", "/f"], { windowsHide: true, stdio: "ignore" });
      else child.kill("SIGKILL");
      await sleep(300);
    }
    fs.rmSync(base, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
}

const told = Object.fromEntries(builds.map(([name]) => [name, []]));
for (let i = 0; i < runs; i++) {
  for (const [name, exe] of builds) told[name].push(await run(exe));
}
for (const [name, all] of Object.entries(told)) {
  const of = (what) => `${middle(all.map((r) => r[what])).toFixed(1)} (${Math.min(...all.map((r) => r[what])).toFixed(1)} to ${Math.max(...all.map((r) => r[what])).toFixed(1)})`;
  console.log(`${name}: ${process.platform}, ${songs} songs, ${runs} runs: ready ${of("ready")} ms, frame ${of("frame")} ms, ram ${process.platform === "darwin" ? "not told" : `${of("ram")} MB`}`);
}
