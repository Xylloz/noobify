#!/usr/bin/env node
// Deterministic seeded monkey / chaos fuzzer for Noobify E2E builds.
// Pure Node.js built-ins only; never touches live port 47886 or real %APPDATA%\noobify.
import assert from "node:assert/strict";
import { execFile, execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createChaosProxy, mulberry32, PROFILES as PROXY_PROFILES } from "./chaos-proxy.mjs";

export { mulberry32 };
export const DEAD_RELAY_URL = "http://127.0.0.1:9";

export const SHIPPED_OPS = [
  "pick",
  "picklist",
  "queue",
  "unqueue",
  "next",
  "offline",
  "fetch",
  "workoffline",
  "click",
  "status",
  "playfiles",
];

export const PACK1_OPS = [
  "pause",
  "resume",
  "seek",
  "prev",
  "shuffle",
  "repeat",
  "volume",
  "viz",
  "resize",
  "metrics",
  "device-switch",
  "device-wedge",
];

const PANIC_PATTERNS = [
  { code: "panic", re: /panicked at/i },
  { code: "panic", re: /thread '[^']+' panicked/i },
  { code: "panic", re: /RUST_BACKTRACE/ },
  { code: "fatal-runtime", re: /fatal runtime error/i },
  { code: "assertion-failed", re: /assertion(?: failed| `[^`]+` failed)/i },
  { code: "native-crash", re: /STATUS_ACCESS_VIOLATION|SIGSEGV|SIGABRT/i },
];

const DEFAULT_TRACKS = [
  { uri: "youtube:e2eToneA", title: "Tone A", file: "ToneA.wav", hz: 440 },
  { uri: "youtube:e2eToneB", title: "Tone B", file: "ToneB.wav", hz: 494 },
  { uri: "youtube:e2eToneC", title: "Tone C", file: "ToneC.wav", hz: 554 },
  { uri: "youtube:e2eToneD", title: "Tone D", file: "ToneD.wav", hz: 659 },
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const pick = (rng, list) => list[Math.floor(rng() * list.length)];

// ---- Active session cleanup registry (SIGINT / SIGTERM safety) ----
const activeCleanups = new Set();
let signalHandlersInstalled = false;
function installSignalHandlers() {
  if (signalHandlersInstalled) return;
  signalHandlersInstalled = true;
  const onSignal = (sig) => {
    for (const fn of [...activeCleanups]) {
      try { fn(); } catch {}
    }
    process.exit(sig === "SIGINT" ? 130 : 143);
  };
  process.on("SIGINT", () => onSignal("SIGINT"));
  process.on("SIGTERM", () => onSignal("SIGTERM"));
}

// ---- Numeric & platform guards ----
export function parseStrictNumber(name, raw, { integer = false, min = 0, max = Infinity } = {}) {
  if (raw === undefined || raw === null || raw === "") throw new Error(`Missing value for ${name}`);
  const n = typeof raw === "number" ? raw : Number(String(raw).trim());
  if (!Number.isFinite(n) || (integer && !Number.isInteger(n)) || n < min || n > max) {
    throw new Error(`Invalid ${name}="${raw}": expected ${integer ? "integer" : "number"} in [${min}, ${max}]`);
  }
  return n;
}

export function assertSupportedPlatform(platform = process.platform, { bin = "", allowNonWin32Mock = false } = {}) {
  if (platform === "win32") return;
  const isNodeMock = Boolean(allowNonWin32Mock && bin && path.resolve(bin) === path.resolve(process.execPath));
  if (isNodeMock) return;
  throw new Error(
    `Unsupported platform "${platform}": chaos-noobify must run under native Windows Node (win32) so APPDATA/LOCALAPPDATA isolation and Windows child process-tree teardown are enforced (never run noobify.exe from WSL/POSIX Node).`
  );
}

// ---- Path & staging helpers ----
function canonicalizePath(targetPath) {
  const resolved = path.resolve(targetPath);
  try {
    return fs.realpathSync(resolved);
  } catch {
    // Walk up to the nearest existing ancestor so symlinks/junctions on parent dirs are resolved too.
    const tail = [];
    let cur = resolved;
    while (true) {
      const parent = path.dirname(cur);
      if (parent === cur) return resolved;
      tail.unshift(path.basename(cur));
      cur = parent;
      try {
        return path.join(fs.realpathSync(cur), ...tail);
      } catch {}
    }
  }
}

export function isTempPath(targetPath) {
  const canonical = canonicalizePath(targetPath);
  const tmpRoot = canonicalizePath(os.tmpdir());
  const norm = (p) => (process.platform === "win32" ? p.toLowerCase() : p).replace(/[\\/]+$/, "");
  const rNorm = norm(canonical);
  const tNorm = norm(tmpRoot);
  if (rNorm === tNorm || rNorm.startsWith(tNorm + path.sep)) return true;
  const dirParts = path.dirname(canonical).split(/[\\/]+/).filter(Boolean);
  return dirParts.some((seg) => /^(temp|tmp)$/i.test(seg));
}

// ---- External live process RSS + handle sampler (Windows PowerShell) ----
export function sampleProcessMetrics(pid) {
  if (process.platform !== "win32" || !Number.isInteger(pid) || pid <= 0) return Promise.resolve(null);
  const psCmd = `(Get-Process -Id ${pid} -ErrorAction Stop) | Select-Object WorkingSet64,HandleCount | ConvertTo-Json -Compress`;
  return new Promise((resolve) => {
    execFile(
      "powershell.exe",
      ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", psCmd],
      { windowsHide: true, timeout: 4000 },
      (err, stdout) => {
        if (err || !stdout) return resolve(null);
        try {
          const parsed = JSON.parse(stdout.trim());
          const ws = Number(parsed?.WorkingSet64);
          const hc = Number(parsed?.HandleCount);
          if (!Number.isFinite(ws) && !Number.isFinite(hc)) return resolve(null);
          resolve({
            rssMb: Number.isFinite(ws) ? Number((ws / (1024 * 1024)).toFixed(2)) : null,
            handles: Number.isFinite(hc) ? hc : null,
            source: "external",
          });
        } catch {
          resolve(null);
        }
      }
    );
  });
}

// ---- Pure Node.js PCM16 mono WAV tone generator (zero ffmpeg) ----
export function createToneWav(filePath, { hz = 440, secs = 2, sampleRate = 22050, amplitude = 0.2 } = {}) {
  const numSamples = Math.max(1, Math.floor(sampleRate * secs));
  const dataBytes = numSamples * 2;
  const buf = Buffer.alloc(44 + dataBytes);
  buf.write("RIFF", 0, "ascii");
  buf.writeUInt32LE(36 + dataBytes, 4);
  buf.write("WAVE", 8, "ascii");
  buf.write("fmt ", 12, "ascii");
  buf.writeUInt32LE(16, 16); // PCM header size
  buf.writeUInt16LE(1, 20);  // PCM format
  buf.writeUInt16LE(1, 22);  // mono
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * 2, 28); // byte rate
  buf.writeUInt16LE(2, 32);  // block align
  buf.writeUInt16LE(16, 34); // bits per sample
  buf.write("data", 36, "ascii");
  buf.writeUInt32LE(dataBytes, 40);
  const scale = Math.round(32767 * Math.min(1, Math.max(0, amplitude)));
  for (let i = 0; i < numSamples; i++) {
    const sample = Math.round(Math.sin((2 * Math.PI * hz * i) / sampleRate) * scale);
    buf.writeInt16LE(sample, 44 + i * 2);
  }
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, buf);
  return filePath;
}

// ---- Deterministic Operation Scheduler ----
export function generateSchedule({ seed = 1337, ops = 150, pack1 = false, wavFiles = [], tracks = DEFAULT_TRACKS } = {}) {
  const rng = mulberry32(seed);
  const pool = pack1 ? [...SHIPPED_OPS, ...PACK1_OPS] : [...SHIPPED_OPS];
  const queued = [];
  const clickTargets = ["open Local files", "open liked", "tour try"];
  const fetchDelays = [0, 10, 40, 100];
  const offlineSecs = [0, 1, 2, 3];
  const seekPositions = [0, 250, 500, 1000, 1500];
  const volumes = ["0.00", "0.02", "0.05", "0.08", "0.10"];
  const repeats = ["off", "one", "all"];
  const vizModes = ["on", "off", "cycle"];
  const sizes = ["800 600", "1024 768", "1280 720", "640 480"];
  let workOffline = false;
  let shuffleOn = false;

  const schedule = [];
  for (let step = 0; step < ops; step++) {
    const kind = pick(rng, pool);
    let cmd = kind;
    switch (kind) {
      case "pick": {
        const t = pick(rng, tracks);
        cmd = `pick ${t.uri} ${t.title}`;
        break;
      }
      case "picklist": {
        const a = pick(rng, tracks);
        const b = pick(rng, tracks);
        cmd = `picklist ${a.uri} ${a.title}|${b.uri} ${b.title}`;
        break;
      }
      case "queue": {
        const t = pick(rng, tracks);
        queued.push(t.uri);
        cmd = `queue ${t.uri} ${t.title}`;
        break;
      }
      case "unqueue": {
        const uri = queued.length > 0 && rng() < 0.7 ? queued.shift() : pick(rng, tracks).uri;
        cmd = `unqueue ${uri}`;
        break;
      }
      case "next":
        cmd = "next";
        break;
      case "offline":
        cmd = `offline ${pick(rng, offlineSecs)}`;
        break;
      case "fetch":
        cmd = `fetch ${pick(rng, fetchDelays)}`;
        break;
      case "workoffline":
        workOffline = !workOffline;
        cmd = `workoffline ${workOffline ? "on" : "off"}`;
        break;
      case "click":
        cmd = `click ${pick(rng, clickTargets)}`;
        break;
      case "status":
        cmd = "status";
        break;
      case "playfiles": {
        if (wavFiles.length > 0) {
          const f1 = pick(rng, wavFiles);
          const f2 = pick(rng, wavFiles);
          cmd = rng() < 0.5 ? `playfiles ${f1}|${f2}` : `playfiles ${f1}|${pick(rng, tracks).uri} Streamed`;
        } else {
          const t = pick(rng, tracks);
          cmd = `playfiles ${t.uri} ${t.title}`;
        }
        break;
      }
      case "pause":
      case "resume":
      case "prev":
      case "metrics":
      case "device-switch":
      case "device-wedge":
        cmd = kind;
        break;
      case "seek":
        cmd = `seek ${pick(rng, seekPositions)}`;
        break;
      case "shuffle":
        shuffleOn = !shuffleOn;
        cmd = `shuffle ${shuffleOn ? "on" : "off"}`;
        break;
      case "repeat":
        cmd = `repeat ${pick(rng, repeats)}`;
        break;
      case "volume":
        cmd = `volume ${pick(rng, volumes)}`;
        break;
      case "viz":
        cmd = `viz ${pick(rng, vizModes)}`;
        break;
      case "resize":
        cmd = `resize ${pick(rng, sizes)}`;
        break;
    }
    schedule.push({ step, kind, cmd });
  }
  return schedule;
}

// ---- Metrics extraction & Invariant Checker ----
export function extractMetrics(obj) {
  if (!obj || typeof obj !== "object") return null;
  const src = obj.metrics && typeof obj.metrics === "object" ? obj.metrics : obj;
  let rssMb = null;
  if (typeof src.rss_mb === "number") rssMb = src.rss_mb;
  else if (typeof src.rssMb === "number") rssMb = src.rssMb;
  else if (typeof src.rss_kb === "number") rssMb = src.rss_kb / 1024;
  else if (typeof src.rssKb === "number") rssMb = src.rssKb / 1024;
  else if (typeof src.rss_bytes === "number") rssMb = src.rss_bytes / (1024 * 1024);
  else if (typeof src.rssBytes === "number") rssMb = src.rssBytes / (1024 * 1024);
  else if (typeof src.rss === "number") rssMb = src.rss > 100_000 ? src.rss / (1024 * 1024) : src.rss;

  let handles = null;
  if (typeof src.handles === "number") handles = src.handles;
  else if (typeof src.handle_count === "number") handles = src.handle_count;
  else if (typeof src.handleCount === "number") handles = src.handleCount;
  else if (typeof src.open_handles === "number") handles = src.open_handles;

  if (rssMb === null && handles === null) return null;
  return { rssMb, handles, source: "e2e" };
}

export function checkInvariants(state = {}, limits = {}) {
  const maxRssMb = limits.maxRssMb ?? 150;
  const maxHandles = limits.maxHandles ?? 200;
  const requireMetricsSamples = limits.requireMetricsSamples ?? true;
  const violations = [];

  if (state.spawnError) {
    violations.push({ code: "spawn-error", detail: `child process failed to spawn: ${state.spawnError.message || state.spawnError}` });
  }

  const sources = [
    ["stderr", state.stderr || ""],
    ["stdout", state.stdout || ""],
    ["trace.log", state.traceLog || ""],
    ["crash.log", state.crashLog || ""],
  ];
  for (const [source, text] of sources) {
    if (!text) continue;
    for (const { code, re } of PANIC_PATTERNS) {
      const m = text.match(re);
      if (m) {
        violations.push({ code, detail: `${source} matched /${re.source}/: ${m[0]}` });
        break;
      }
    }
  }
  if ((state.crashLog || "").trim().length > 0 && !violations.some((v) => v.detail.startsWith("crash.log"))) {
    violations.push({ code: "crash-log", detail: `non-empty crash.log (${state.crashLog.trim().slice(0, 120)})` });
  }
  const unsupportedOps = state.unsupportedOps || [];
  if (unsupportedOps.length > 0) {
    const names = unsupportedOps.map((u) => (typeof u === "string" ? u : u.op)).join(", ");
    violations.push({ code: "unsupported-op", detail: `target rejected ${unsupportedOps.length} command(s) with "! no such line": ${names}` });
  }
  const noPlayerErrors = state.noPlayerErrors || [];
  if (noPlayerErrors.length > 0) {
    const names = noPlayerErrors.map((u) => (typeof u === "string" ? u : u.op)).join(", ");
    violations.push({ code: "no-player", detail: `target rejected ${noPlayerErrors.length} command(s) with "! no player yet": ${names}` });
  }
  if (state.unexpectedExit) {
    violations.push({ code: "unexpected-exit", detail: `process exited prematurely (code=${state.exitCode}, signal=${state.exitSignal})` });
  }
  if (state.exitCode !== null && state.exitCode !== undefined && state.exitCode !== 0) {
    violations.push({ code: "non-zero-exit", detail: `process exited with code ${state.exitCode}` });
  }
  if (state.exitSignal && !state.killedByHarness) {
    violations.push({ code: "crash-signal", detail: `process terminated by signal ${state.exitSignal}` });
  }
  if ((state.statusTimeouts || 0) > 0) {
    violations.push({ code: "status-deadlock", detail: `status timed out ${state.statusTimeouts} time(s)` });
  }
  if ((state.invalidStatusResponses || 0) > 0) {
    violations.push({ code: "invalid-status-json", detail: `received ${state.invalidStatusResponses} invalid status JSON payload(s)` });
  }
  if (state.quitTimedOut) {
    violations.push({ code: "quit-timeout", detail: "process did not exit cleanly after quit within timeout" });
  }

  const samples = state.metricsSamples || [];
  const bySource = new Map();
  let externalSamples = 0;
  let e2eSamples = 0;
  for (const s of samples) {
    const srcKey = s.source || "e2e";
    if (srcKey === "external") externalSamples++;
    else e2eSamples++;
    if (!bySource.has(srcKey)) {
      bySource.set(srcKey, { initialRssMb: null, peakRssMb: null, initialHandles: null, peakHandles: null });
    }
    const bucket = bySource.get(srcKey);
    if (typeof s.rssMb === "number") {
      if (bucket.initialRssMb === null) bucket.initialRssMb = s.rssMb;
      if (bucket.peakRssMb === null || s.rssMb > bucket.peakRssMb) bucket.peakRssMb = s.rssMb;
    }
    if (typeof s.handles === "number") {
      if (bucket.initialHandles === null) bucket.initialHandles = s.handles;
      if (bucket.peakHandles === null || s.handles > bucket.peakHandles) bucket.peakHandles = s.handles;
    }
  }

  let initialRssMb = null, peakRssMb = null, rssGrowthMb = 0;
  let initialHandles = null, peakHandles = null, handleGrowth = 0;
  for (const bucket of bySource.values()) {
    if (bucket.initialRssMb !== null && bucket.peakRssMb !== null) {
      const g = Number((bucket.peakRssMb - bucket.initialRssMb).toFixed(2));
      if (initialRssMb === null || g > rssGrowthMb) {
        initialRssMb = bucket.initialRssMb;
        peakRssMb = bucket.peakRssMb;
        rssGrowthMb = g;
      }
    }
    if (bucket.initialHandles !== null && bucket.peakHandles !== null) {
      const g = bucket.peakHandles - bucket.initialHandles;
      if (initialHandles === null || g > handleGrowth) {
        initialHandles = bucket.initialHandles;
        peakHandles = bucket.peakHandles;
        handleGrowth = g;
      }
    }
  }

  if (requireMetricsSamples && samples.length === 0) {
    violations.push({ code: "no-metrics-samples", detail: "zero RSS/handle metrics samples were collected during the run" });
  }
  if (rssGrowthMb > maxRssMb) {
    violations.push({ code: "rss-growth", detail: `RSS grew by ${rssGrowthMb} MB (initial=${initialRssMb}, peak=${peakRssMb}, limit=${maxRssMb} MB)` });
  }
  if (handleGrowth > maxHandles) {
    violations.push({ code: "handle-growth", detail: `handles grew by ${handleGrowth} (initial=${initialHandles}, peak=${peakHandles}, limit=${maxHandles})` });
  }

  return {
    ok: violations.length === 0,
    violations,
    summary: { initialRssMb, peakRssMb, rssGrowthMb, initialHandles, peakHandles, handleGrowth, samplesCount: samples.length, externalSamples, e2eSamples },
  };
}

// ---- Process & filesystem teardown helpers ----
const RM_SYNC_OPTS = { recursive: true, force: true, maxRetries: 10, retryDelay: 100 };

function killProcessTree(pid) {
  if (!pid) return;
  if (process.platform === "win32") {
    try { execFileSync("taskkill.exe", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore", windowsHide: true }); } catch {}
  } else {
    try { process.kill(-pid, "SIGKILL"); } catch {}
    try { process.kill(pid, "SIGKILL"); } catch {}
  }
}

async function removeDirWithRetries(dirPath, attempts = 5) {
  if (!dirPath || !fs.existsSync(dirPath)) return;
  for (let i = 0; i < attempts; i++) {
    try {
      fs.rmSync(dirPath, RM_SYNC_OPTS);
      return;
    } catch {
      await sleep(100);
    }
  }
}

function removeDirSyncBestEffort(dirPath) {
  if (!dirPath) return;
  try { fs.rmSync(dirPath, RM_SYNC_OPTS); } catch {}
}

// ---- Main Chaos Runner ----
export async function runChaos(options = {}) {
  installSignalHandlers();
  const startedAt = Date.now();
  const bin = options.bin;
  if (!bin) throw new Error("--bin <path> is required");

  // B1: Enforce native Windows Node unless explicitly opted in for a Node mock process.
  assertSupportedPlatform(options.platform ?? process.platform, {
    bin,
    allowNonWin32Mock: Boolean(options.allowNonWin32Mock),
  });

  const resolvedBin = path.resolve(bin);
  if (!fs.existsSync(resolvedBin)) throw new Error(`Binary not found: ${resolvedBin}`);

  const seed = options.seed !== undefined && options.seed !== null && options.seed !== ""
    ? (parseStrictNumber("--seed", options.seed, { integer: true, min: 0, max: 0xffffffff }) >>> 0)
    : (((Math.random() * 0xffffffff) >>> 0) || 1);
  const ops = parseStrictNumber("--ops", options.ops ?? 150, { integer: true, min: 1 });
  const pack1 = Boolean(options.pack1);
  const maxRssMb = parseStrictNumber("--max-rss-mb", options.maxRssMb ?? 150, { min: 0 });
  const maxHandles = parseStrictNumber("--max-handles", options.maxHandles ?? 200, { integer: true, min: 0 });
  const statusTimeoutMs = parseStrictNumber("--status-timeout-ms", options.statusTimeoutMs ?? 5000, { integer: true, min: 1 });
  const quitTimeoutMs = parseStrictNumber("--quit-timeout-ms", options.quitTimeoutMs ?? 5000, { integer: true, min: 1 });
  const readyTimeoutMs = parseStrictNumber("--ready-timeout-ms", options.readyTimeoutMs ?? 20_000, { integer: true, min: 1 });
  const checkpointEvery = parseStrictNumber("--checkpoint-every", options.checkpointEvery ?? 1, { integer: true, min: 1 });
  const opDelayMs = parseStrictNumber("--op-delay-ms", options.opDelayMs ?? 0, { integer: true, min: 0 });
  const proxyProfile = options.proxyProfile ?? "random-seeded";
  const externalMetrics = options.externalMetrics !== false;
  const quiet = Boolean(options.quiet);
  const log = (...m) => { if (!quiet) console.log(...m); };

  // Check started_inside_zip() hazard for binary path (no bypass; canonicalized via realpathSync)
  let launchBin = resolvedBin;
  let stagedDir = null;
  if (options.stageDir) {
    const resolvedStageRoot = path.resolve(options.stageDir);
    if (isTempPath(resolvedStageRoot)) {
      throw new Error(`--stage-dir (${resolvedStageRoot}) must not be inside a temp directory (Noobify's started_inside_zip() rejects temp paths)`);
    }
    fs.mkdirSync(resolvedStageRoot, { recursive: true });
    stagedDir = fs.mkdtempSync(path.join(resolvedStageRoot, "noobify-chaos-stage-"));
    launchBin = path.join(stagedDir, path.basename(resolvedBin));
    fs.copyFileSync(resolvedBin, launchBin);
  } else if (isTempPath(resolvedBin)) {
    throw new Error(
      `Refusing to launch binary inside temp directory (${resolvedBin}): Noobify's started_inside_zip() rejects binaries in temp paths. Move the binary outside temp or pass --stage-dir <non-temp-dir>.`
    );
  }

  // Create isolated profile & WAV fixtures
  const isolatedRoot = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-chaos-"));
  const profileDir = path.join(isolatedRoot, "noobify");
  const songsDir = path.join(isolatedRoot, "songs");
  fs.mkdirSync(profileDir, { recursive: true });
  fs.mkdirSync(songsDir, { recursive: true });

  const configPath = path.join(profileDir, "config.json");
  fs.writeFileSync(configPath, JSON.stringify({
    discord: false,
    discord_rev: 1,
    volume: 0.0,
    update_auto: false,
    autoplay: false,
    media_keys: false,
    global_keys: false,
    tour_seen: true,
    youtube_only: true,
    profile_name: "chaos",
  }));
  const inPath = path.join(profileDir, "e2e-in.txt");
  const outPath = path.join(profileDir, "e2e-out.txt");
  const tracePath = path.join(profileDir, "trace.log");
  const crashPath = path.join(profileDir, "crash.log");
  fs.writeFileSync(inPath, "");

  const wavFiles = DEFAULT_TRACKS.map((t) => createToneWav(path.join(songsDir, t.file), { hz: t.hz, secs: 2 }));
  const schedule = generateSchedule({ seed, ops, pack1, wavFiles });

  let proxy = null;
  let child = null;
  let exitCode = null;
  let exitSignal = null;
  let spawnError = null;
  let exited = false;
  let killedByHarness = false;
  let stdout = "";
  let stderr = "";
  let opsExecuted = 0;
  let benignRejections = 0;
  let statusTimeouts = 0;
  let invalidStatusResponses = 0;
  let quitTimedOut = false;
  let unexpectedExit = false;
  let maxStatusLatencyMs = 0;
  let lastStatus = null;
  let lastEchoedCmd = "";
  const unsupportedOps = [];
  const noPlayerErrors = [];
  const metricsSamples = [];
  let metricsScanIdx = 0;

  const emergencyCleanup = () => {
    if (child && !exited) {
      killedByHarness = true;
      killProcessTree(child.pid);
    }
    removeDirSyncBestEffort(isolatedRoot);
    if (stagedDir) removeDirSyncBestEffort(stagedDir);
  };
  activeCleanups.add(emergencyCleanup);

  const readOutLines = () => {
    try { return fs.readFileSync(outPath, "utf8").split(/\r?\n/); }
    catch { return []; }
  };
  const readFileSafe = (p) => {
    try { return fs.readFileSync(p, "utf8"); }
    catch { return ""; }
  };
  const sendLine = (line) => fs.appendFileSync(inPath, `${line}\n`);

  const scanNewOutLines = () => {
    const lines = readOutLines();
    for (let i = metricsScanIdx; i < lines.length; i++) {
      const line = lines[i];
      if (!line) continue;
      const echo = line.match(/^\s*[\d.]+\s+>\s+(.*)$/);
      if (echo) {
        lastEchoedCmd = echo[1].trim();
        continue;
      }
      const errMatch = line.match(/^\s*[\d.]+\s+!\s+(.*)$/);
      if (errMatch) {
        const msg = errMatch[1].trim();
        if (/^no such line$/i.test(msg)) {
          unsupportedOps.push({ op: lastEchoedCmd || "<unknown>", line: line.trim() });
        } else if (/^no player yet$/i.test(msg)) {
          noPlayerErrors.push({ op: lastEchoedCmd || "<unknown>", line: line.trim() });
        } else {
          benignRejections++;
        }
        continue;
      }
      const m = line.match(/^\s*[\d.]+\s+metrics\s+(\{.*\})$/);
      if (m) {
        try {
          const parsed = extractMetrics(JSON.parse(m[1]));
          if (parsed) metricsSamples.push(parsed);
        } catch {}
      }
    }
    metricsScanIdx = lines.length > 0 && lines[lines.length - 1] === "" ? lines.length - 1 : lines.length;
  };

  const sampleExternal = async (pid) => {
    if (!externalMetrics || exited || !pid) return;
    const sample = await sampleProcessMetrics(pid);
    if (sample) metricsSamples.push(sample);
  };

  const waitForReady = async () => {
    const deadline = Date.now() + readyTimeoutMs;
    while (Date.now() < deadline) {
      if (exited) {
        unexpectedExit = !spawnError;
        return false;
      }
      if (readOutLines().some((l) => /^\s*[\d.]+\s+ready\s*$/.test(l))) return true;
      await sleep(50);
    }
    statusTimeouts++;
    return false;
  };

  const requestStatus = async () => {
    const beforeLines = readOutLines();
    const from = beforeLines.length > 0 && beforeLines[beforeLines.length - 1] === "" ? beforeLines.length - 1 : beforeLines.length;
    const t0 = Date.now();
    sendLine("status");
    const deadline = t0 + statusTimeoutMs;
    while (Date.now() < deadline) {
      if (exited) {
        unexpectedExit = !spawnError;
        return null;
      }
      const tail = readOutLines().slice(from);
      for (const line of tail) {
        const m = line.match(/^\s*[\d.]+\s+status\s+(\{.*\})$/);
        if (m) {
          maxStatusLatencyMs = Math.max(maxStatusLatencyMs, Date.now() - t0);
          try {
            const parsed = JSON.parse(m[1]);
            lastStatus = parsed;
            const met = extractMetrics(parsed);
            if (met) metricsSamples.push(met);
            return parsed;
          } catch {
            invalidStatusResponses++;
            return null;
          }
        }
      }
      await sleep(30);
    }
    statusTimeouts++;
    return null;
  };

  const currentInvState = () => ({
    stdout,
    stderr,
    traceLog: readFileSafe(tracePath),
    crashLog: readFileSafe(crashPath),
    exitCode,
    exitSignal,
    spawnError,
    unexpectedExit,
    killedByHarness,
    statusTimeouts,
    invalidStatusResponses,
    quitTimedOut,
    unsupportedOps,
    noPlayerErrors,
    metricsSamples,
  });

  try {
    if (proxyProfile !== "off" && proxyProfile !== "none") {
      if (!PROXY_PROFILES.includes(proxyProfile)) {
        throw new Error(`Unknown --proxy-profile "${proxyProfile}". Expected one of: ${PROXY_PROFILES.join(", ")}, off`);
      }
      proxy = await createChaosProxy({ profile: proxyProfile, seed, port: 0, dripMs: options.dripMs ?? 25, dripChunks: options.dripChunks ?? 3 });
    }

    log(`[chaos] seed=${seed} ops=${ops} pack1=${pack1} proxy=${proxy ? `${proxyProfile}@${proxy.url}` : `off (${DEAD_RELAY_URL})`}`);

    // B4 & Safety Minor #2: spread extraEnv BEFORE isolation vars, pin NOOBIFY_RELAY, strip NOOBIFY_E2E_AUDIBLE.
    const env = {
      ...process.env,
      ...(options.extraEnv || {}),
      APPDATA: isolatedRoot,
      LOCALAPPDATA: isolatedRoot,
      XDG_CONFIG_HOME: isolatedRoot,
      NOOBIFY_RELAY: proxy ? proxy.url : DEAD_RELAY_URL,
    };
    delete env.NOOBIFY_E2E_AUDIBLE;

    const childArgs = [...(options.binArgs || []), "--offscreen", "--trace"];
    child = spawn(launchBin, childArgs, {
      env,
      stdio: ["ignore", "pipe", "pipe"],
      windowsHide: true,
    });
    const childPid = child.pid;
    child.stdout.on("data", (d) => { stdout += d.toString("utf8"); });
    child.stderr.on("data", (d) => { stderr += d.toString("utf8"); });
    const exitPromise = new Promise((resolve) => {
      // Safety Minor #1: always catch async spawn errors so finally cleanup never gets skipped.
      child.once("error", (err) => {
        spawnError = err;
        exited = true;
        resolve({ code: null, signal: null, error: err });
      });
      child.once("exit", (code, signal) => {
        exited = true;
        exitCode = code;
        exitSignal = signal;
        resolve({ code, signal });
      });
    });

    const isReady = await waitForReady();
    if (isReady) {
      await sampleExternal(childPid);
      sendLine(`songs ${songsDir}`);
      let lastChecked = false;
      for (const item of schedule) {
        if (exited) {
          unexpectedExit = !spawnError;
          break;
        }
        lastChecked = false;
        if (item.kind === "status") {
          await requestStatus();
          await sampleExternal(childPid);
          lastChecked = true;
        } else {
          sendLine(item.cmd);
          if (opDelayMs > 0) await sleep(opDelayMs);
          if ((item.step + 1) % checkpointEvery === 0) {
            await requestStatus();
            await sampleExternal(childPid);
            lastChecked = true;
          }
        }
        opsExecuted++;
        scanNewOutLines();
        const mid = checkInvariants(currentInvState(), { maxRssMb, maxHandles, requireMetricsSamples: false });
        if (!mid.ok) break;
      }
      if (!exited && !lastChecked && statusTimeouts === 0) {
        await requestStatus();
        await sampleExternal(childPid);
      }
    }

    // Teardown via quit
    if (!exited) {
      sendLine("quit");
      const race = await Promise.race([
        exitPromise.then(() => "exited"),
        sleep(quitTimeoutMs).then(() => "timeout"),
      ]);
      if (race === "timeout" && !exited) {
        quitTimedOut = true;
        killedByHarness = true;
        killProcessTree(childPid);
        await Promise.race([exitPromise, sleep(2000)]);
      }
    }
    scanNewOutLines();

    const inv = checkInvariants(currentInvState(), { maxRssMb, maxHandles, requireMetricsSamples: true });

    const report = {
      ok: inv.ok,
      seed,
      opsRequested: ops,
      opsExecuted,
      pack1,
      proxyProfile: proxy ? proxyProfile : "off",
      proxyRequests: proxy ? proxy.getRequests().length : 0,
      benignRejections,
      unsupportedOps,
      noPlayerErrors,
      maxStatusLatencyMs,
      lastStatus,
      exitCode,
      exitSignal,
      childPid,
      isolatedRoot,
      metrics: inv.summary,
      violations: inv.violations,
      durationMs: Date.now() - startedAt,
    };

    if (!quiet) {
      const verdict = report.ok ? "PASS" : "FAIL";
      console.log(`[chaos] ${verdict} seed=${seed} ops=${opsExecuted}/${ops} proxyReqs=${report.proxyRequests} samples=${report.metrics.samplesCount} (ext=${report.metrics.externalSamples}) maxStatusMs=${maxStatusLatencyMs} durationMs=${report.durationMs}`);
      for (const v of report.violations) console.error(`[chaos] VIOLATION [${v.code}] ${v.detail}`);
    }
    return report;
  } finally {
    if (child && !exited) {
      killedByHarness = true;
      killProcessTree(child.pid);
    }
    if (proxy) {
      try { await proxy.close(); } catch {}
    }
    await removeDirWithRetries(isolatedRoot);
    if (stagedDir) await removeDirWithRetries(stagedDir);
    activeCleanups.delete(emergencyCleanup);
  }
}

// ---- Self-test (zero cargo.exe, pure Node mock e2e process + chaos-proxy) ----
const MOCK_E2E_SCRIPT = `
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const root = process.env.APPDATA || process.env.LOCALAPPDATA;
if (!root) process.exit(2);
const dir = path.join(root, "noobify");
fs.mkdirSync(dir, { recursive: true });
const inFile = path.join(dir, "e2e-in.txt");
const outFile = path.join(dir, "e2e-out.txt");
const mode = process.env.MOCK_MODE || "normal";
const relay = process.env.NOOBIFY_RELAY || "";
const t0 = Date.now();
const say = (msg) => {
  const sec = ((Date.now() - t0) / 1000).toFixed(2).padStart(7);
  fs.appendFileSync(outFile, sec + " " + msg + "\\n");
};

let readOffset = 0;
let step = 0;
let rssMb = 42.0;
let handles = 80;
let current = null;
let netState = "Up";
let workOffline = false;
let busy = false;

const pingRelay = (p) => {
  if (!relay) return;
  try {
    const req = http.get(relay + p, (res) => { res.resume(); res.on("error", () => {}); });
    req.on("error", () => {});
  } catch {}
};

say("ready");

const timer = setInterval(() => {
  if (busy) return;
  if (!fs.existsSync(inFile)) return;
  const buf = fs.readFileSync(inFile);
  if (buf.length <= readOffset) return;
  const text = buf.subarray(readOffset).toString("utf8");
  const nl = text.lastIndexOf("\\n");
  if (nl < 0) return;
  readOffset += Buffer.byteLength(text.slice(0, nl + 1), "utf8");
  const lines = text.slice(0, nl).split(/\\r?\\n/).map((s) => s.trim()).filter(Boolean);
  for (const line of lines) {
    say("> " + line);
    const [cmd, ...restParts] = line.split(" ");
    const rest = restParts.join(" ");
    if (cmd !== "status" && cmd !== "quit" && cmd !== "songs") step++;

    if (mode === "panic" && step >= 3) {
      process.stderr.write("thread 'audio-worker' panicked at 'simulated chaos crash'\\n");
      clearInterval(timer);
      process.exit(101);
    }
    if (mode === "hang" && step >= 2) {
      busy = true;
      return;
    }
    if (mode === "leak" && step > 0) {
      rssMb += 45.0;
      handles += 80;
    }

    if (cmd === "quit") {
      clearInterval(timer);
      process.exit(0);
    } else if (cmd === "status") {
      const payload = {
        playing: current,
        net: netState,
        work_offline: workOffline,
        env_check: {
          relay: process.env.NOOBIFY_RELAY ?? null,
          audible: process.env.NOOBIFY_E2E_AUDIBLE ?? null,
          appdata: process.env.APPDATA ?? null,
          localappdata: process.env.LOCALAPPDATA ?? null,
        },
      };
      if (mode !== "silent-metrics") {
        payload.metrics = { rss_mb: Number(rssMb.toFixed(2)), handles };
      }
      say("status " + JSON.stringify(payload));
    } else if (cmd === "metrics") {
      if (mode !== "silent-metrics") {
        say("metrics " + JSON.stringify({ rss_mb: Number(rssMb.toFixed(2)), handles }));
      }
    } else if (mode === "unsupported" && step >= 2) {
      say("! no such line");
    } else if (mode === "no-player" && step >= 2) {
      say("! no player yet");
    } else if (cmd === "workoffline") {
      workOffline = rest === "on";
      netState = workOffline ? "WorkingOffline" : "Up";
    } else if (cmd === "pick" || cmd === "picklist" || cmd === "playfiles") {
      current = rest || "Tone A";
      pingRelay("/api/lists");
    } else if (cmd === "unqueue") {
      say("! " + rest + " isn't in the queue");
    } else if (cmd === "fetch" || cmd === "offline") {
      pingRelay("/cover/art.png");
    }
  }
}, 20);
`;

async function runSelfTest() {
  let passed = 0;
  let failed = 0;
  const check = async (name, fn) => {
    try { await fn(); passed++; console.log(`PASS  ${name}`); }
    catch (err) { failed++; console.error(`FAIL  ${name}: ${err.message}`); }
  };

  // 1. PRNG & schedule determinism + pack1 gating + guards
  await check("mulberry32 is deterministic and bounded in [0, 1)", () => {
    const a = mulberry32(9001), b = mulberry32(9001), c = mulberry32(9002);
    const seqA = Array.from({ length: 10 }, () => a());
    const seqB = Array.from({ length: 10 }, () => b());
    const seqC = Array.from({ length: 10 }, () => c());
    assert.deepEqual(seqA, seqB);
    assert.notDeepEqual(seqA, seqC);
    assert.ok(seqA.every((v) => v >= 0 && v < 1));
  });

  await check("generateSchedule is deterministic per seed and diverges across seeds", () => {
    const s1 = generateSchedule({ seed: 777, ops: 80, pack1: false });
    const s2 = generateSchedule({ seed: 777, ops: 80, pack1: false });
    const s3 = generateSchedule({ seed: 778, ops: 80, pack1: false });
    assert.equal(s1.length, 80);
    assert.deepEqual(s1, s2);
    assert.notDeepEqual(s1, s3);
  });

  await check("default schedule sticks strictly to shipped e2e.rs ops", () => {
    const sched = generateSchedule({ seed: 12345, ops: 300, pack1: false });
    const shippedSet = new Set(SHIPPED_OPS);
    const pack1Set = new Set(PACK1_OPS);
    const seen = new Set(sched.map((x) => x.kind));
    for (const k of seen) {
      assert.ok(shippedSet.has(k), `unexpected non-shipped op: ${k}`);
      assert.ok(!pack1Set.has(k), `pack1 op leaked into default mode: ${k}`);
    }
    for (const k of SHIPPED_OPS) assert.ok(seen.has(k), `missing shipped op: ${k}`);
  });

  await check("--pack1 schedule includes Pack #1 ops alongside shipped ops", () => {
    const sched = generateSchedule({ seed: 12345, ops: 600, pack1: true });
    const seen = new Set(sched.map((x) => x.kind));
    for (const k of PACK1_OPS) assert.ok(seen.has(k), `missing pack1 op: ${k}`);
    for (const k of SHIPPED_OPS) assert.ok(seen.has(k), `missing shipped op: ${k}`);
  });

  await check("B1 platform guard rejects non-win32 runs and non-Node binaries", async () => {
    assert.throws(() => assertSupportedPlatform("linux", { bin: "noobify.exe" }), /Unsupported platform/);
    assert.throws(() => assertSupportedPlatform("linux", { bin: "noobify.exe", allowNonWin32Mock: true }), /Unsupported platform/);
    assert.doesNotThrow(() => assertSupportedPlatform("linux", { bin: process.execPath, allowNonWin32Mock: true }));
    await assert.rejects(
      () => runChaos({ bin: process.execPath, platform: "linux", ops: 1, quiet: true }),
      /Unsupported platform/
    );
  });

  await check("isTempPath guard flags temp paths and accepts non-temp paths", () => {
    assert.equal(isTempPath(path.join(os.tmpdir(), "noobify.exe")), true);
    assert.equal(isTempPath(path.resolve("C:/Temp/sub/noobify.exe")), true);
    assert.equal(isTempPath(path.resolve("target/e2e/release/noobify.exe")), false);
  });

  await check("parseStrictNumber rejects NaN, Infinity, negative, and non-integer values", () => {
    assert.throws(() => parseStrictNumber("--ops", "NaN", { integer: true, min: 1 }), /Invalid --ops/);
    assert.throws(() => parseStrictNumber("--ops", "-5", { integer: true, min: 1 }), /Invalid --ops/);
    assert.throws(() => parseStrictNumber("--ops", "1.5", { integer: true, min: 1 }), /Invalid --ops/);
    assert.throws(() => parseStrictNumber("--max-rss-mb", "-1", { min: 0 }), /Invalid --max-rss-mb/);
    assert.throws(() => parseStrictNumber("--seed", "abc", { integer: true, min: 0 }), /Invalid --seed/);
    assert.equal(parseStrictNumber("--ops", "150", { integer: true, min: 1 }), 150);
  });

  await check("createToneWav writes valid RIFF/WAVE PCM16 header and size", async () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-wav-test-"));
    try {
      const f = createToneWav(path.join(tmp, "tone.wav"), { hz: 440, secs: 1, sampleRate: 22050 });
      const buf = fs.readFileSync(f);
      assert.equal(buf.subarray(0, 4).toString("ascii"), "RIFF");
      assert.equal(buf.subarray(8, 12).toString("ascii"), "WAVE");
      assert.equal(buf.length, 44 + 22050 * 2);
    } finally {
      await removeDirWithRetries(tmp);
    }
  });

  // 2. Invariant checker unit checks
  await check("checkInvariants passes clean healthy state", () => {
    const res = checkInvariants({
      stderr: "", stdout: "", traceLog: "net: ok", crashLog: "",
      exitCode: 0, exitSignal: null, unexpectedExit: false, statusTimeouts: 0, invalidStatusResponses: 0, quitTimedOut: false,
      metricsSamples: [{ rssMb: 40, handles: 90 }, { rssMb: 55, handles: 110 }],
    }, { maxRssMb: 50, maxHandles: 50 });
    assert.equal(res.ok, true);
    assert.equal(res.violations.length, 0);
  });

  await check("checkInvariants catches panic, deadlock, RSS/handle breach, zero samples, unsupported-op, no-player", () => {
    const panicRes = checkInvariants({ stderr: "thread 'main' panicked at 'boom'", exitCode: 101, metricsSamples: [{ rssMb: 10, handles: 10 }] });
    assert.equal(panicRes.ok, false);
    assert.ok(panicRes.violations.some((v) => v.code === "panic"));
    assert.ok(panicRes.violations.some((v) => v.code === "non-zero-exit"));

    const hangRes = checkInvariants({ statusTimeouts: 1, quitTimedOut: true, exitCode: 0, metricsSamples: [{ rssMb: 10, handles: 10 }] });
    assert.equal(hangRes.ok, false);
    assert.ok(hangRes.violations.some((v) => v.code === "status-deadlock"));
    assert.ok(hangRes.violations.some((v) => v.code === "quit-timeout"));

    const leakRes = checkInvariants({
      exitCode: 0,
      metricsSamples: [{ rssMb: 50, handles: 100 }, { rssMb: 260, handles: 420 }],
    }, { maxRssMb: 100, maxHandles: 200 });
    assert.equal(leakRes.ok, false);
    assert.ok(leakRes.violations.some((v) => v.code === "rss-growth"));
    assert.ok(leakRes.violations.some((v) => v.code === "handle-growth"));

    const noSamplesRes = checkInvariants({ exitCode: 0, metricsSamples: [] });
    assert.equal(noSamplesRes.ok, false);
    assert.ok(noSamplesRes.violations.some((v) => v.code === "no-metrics-samples"));

    const unsupportedRes = checkInvariants({
      exitCode: 0,
      unsupportedOps: [{ op: "pause" }],
      noPlayerErrors: [{ op: "pick youtube:e2eToneA Tone A" }],
      metricsSamples: [{ rssMb: 10, handles: 10 }],
    });
    assert.equal(unsupportedRes.ok, false);
    assert.ok(unsupportedRes.violations.some((v) => v.code === "unsupported-op" && v.detail.includes("pause")));
    assert.ok(unsupportedRes.violations.some((v) => v.code === "no-player"));
  });

  // 3. End-to-end runs against mock Node e2e process + chaos-proxy
  const mockDir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-mock-e2e-"));
  const mockScript = path.join(mockDir, "mock-e2e.mjs");
  fs.writeFileSync(mockScript, MOCK_E2E_SCRIPT);
  try {
    await check("refuses binary inside temp dir without --stage-dir", async () => {
      await assert.rejects(() => runChaos({ bin: mockScript, ops: 5, quiet: true }), /started_inside_zip|temp/i);
    });

    await check("E2E normal chaos run passes with chaos-proxy and cleans up isolated temp dir", async () => {
      const r = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        allowNonWin32Mock: true,
        seed: 202604,
        ops: 20,
        pack1: true,
        proxyProfile: "random-seeded",
        dripMs: 5,
        dripChunks: 2,
        checkpointEvery: 5,
        statusTimeoutMs: 2500,
        quitTimeoutMs: 2500,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "normal" },
      });
      assert.equal(r.ok, true, `expected PASS, got violations: ${JSON.stringify(r.violations)}`);
      assert.equal(r.opsExecuted, 20);
      assert.equal(r.exitCode, 0);
      assert.ok(r.proxyRequests > 0, "expected loopback chaos-proxy traffic");
      assert.ok(r.metrics.samplesCount > 0, "expected metrics samples");
      assert.equal(fs.existsSync(r.isolatedRoot), false, "isolated temp dir must be cleaned up");
    });

    await check("B3a E2E live external RSS + Handle sampling succeeds even with zero e2e metrics lines", async () => {
      const r = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        seed: 7771,
        ops: 8,
        proxyProfile: "off",
        checkpointEvery: 4,
        statusTimeoutMs: 2500,
        quitTimeoutMs: 2500,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "silent-metrics" },
      });
      assert.equal(r.ok, true, `expected PASS with external metrics, got violations: ${JSON.stringify(r.violations)}`);
      assert.equal(r.metrics.e2eSamples, 0);
      assert.ok(r.metrics.externalSamples > 0, `expected externalSamples > 0, got ${JSON.stringify(r.metrics)}`);
      assert.ok(r.metrics.initialRssMb > 0, `expected initialRssMb > 0, got ${r.metrics.initialRssMb}`);
      assert.ok(r.metrics.initialHandles > 0, `expected initialHandles > 0, got ${r.metrics.initialHandles}`);
      assert.equal(fs.existsSync(r.isolatedRoot), false);
    });

    await check("B3b E2E run fails with no-metrics-samples when zero samples are collected", async () => {
      const r = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        allowNonWin32Mock: true,
        seed: 7772,
        ops: 4,
        proxyProfile: "off",
        externalMetrics: false,
        checkpointEvery: 2,
        statusTimeoutMs: 2500,
        quitTimeoutMs: 2500,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "silent-metrics" },
      });
      assert.equal(r.ok, false);
      assert.equal(r.metrics.samplesCount, 0);
      assert.ok(r.violations.some((v) => v.code === "no-metrics-samples"), `expected no-metrics-samples: ${JSON.stringify(r.violations)}`);
      assert.equal(fs.existsSync(r.isolatedRoot), false);
    });

    await check("B4 & Minor #2 pin NOOBIFY_RELAY=127.0.0.1:9 when off, strip NOOBIFY_E2E_AUDIBLE, and protect isolation env", async () => {
      const prevAudible = process.env.NOOBIFY_E2E_AUDIBLE;
      process.env.NOOBIFY_E2E_AUDIBLE = "1";
      try {
        const r = await runChaos({
          bin: process.execPath,
          binArgs: [mockScript],
          allowNonWin32Mock: true,
          seed: 31415,
          ops: 4,
          proxyProfile: "off",
          checkpointEvery: 2,
          statusTimeoutMs: 2500,
          quitTimeoutMs: 2500,
          readyTimeoutMs: 5000,
          quiet: true,
          extraEnv: {
            MOCK_MODE: "normal",
            APPDATA: "C:\\ShouldNotOverride",
            LOCALAPPDATA: "C:\\ShouldNotOverride",
            NOOBIFY_RELAY: "https://should-not-override.invalid",
            NOOBIFY_E2E_AUDIBLE: "1",
          },
        });
        assert.equal(r.ok, true, `expected PASS, got violations: ${JSON.stringify(r.violations)}`);
        assert.equal(r.lastStatus?.env_check?.relay, DEAD_RELAY_URL);
        assert.equal(r.lastStatus?.env_check?.audible, null);
        assert.equal(r.lastStatus?.env_check?.appdata, r.isolatedRoot);
        assert.equal(r.lastStatus?.env_check?.localappdata, r.isolatedRoot);
        assert.equal(fs.existsSync(r.isolatedRoot), false);
      } finally {
        if (prevAudible === undefined) delete process.env.NOOBIFY_E2E_AUDIBLE;
        else process.env.NOOBIFY_E2E_AUDIBLE = prevAudible;
      }
    });

    await check("B2 E2E '! no such line' and '! no player yet' fail run as hard violations", async () => {
      const r1 = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        allowNonWin32Mock: true,
        seed: 101,
        ops: 10,
        proxyProfile: "off",
        externalMetrics: false,
        checkpointEvery: 1,
        statusTimeoutMs: 2000,
        quitTimeoutMs: 2000,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "unsupported" },
      });
      assert.equal(r1.ok, false);
      assert.ok(r1.violations.some((v) => v.code === "unsupported-op"), `expected unsupported-op: ${JSON.stringify(r1.violations)}`);
      assert.ok(r1.unsupportedOps.length > 0 && r1.unsupportedOps[0].op.length > 0);
      assert.equal(fs.existsSync(r1.isolatedRoot), false);

      const r2 = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        allowNonWin32Mock: true,
        seed: 102,
        ops: 10,
        proxyProfile: "off",
        externalMetrics: false,
        checkpointEvery: 1,
        statusTimeoutMs: 2000,
        quitTimeoutMs: 2000,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "no-player" },
      });
      assert.equal(r2.ok, false);
      assert.ok(r2.violations.some((v) => v.code === "no-player"), `expected no-player: ${JSON.stringify(r2.violations)}`);
      assert.equal(fs.existsSync(r2.isolatedRoot), false);
    });

    await check("E2E simulated panic is caught as FAIL and temp dir is cleaned up", async () => {
      const r = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        allowNonWin32Mock: true,
        seed: 42,
        ops: 20,
        proxyProfile: "ok",
        externalMetrics: false,
        checkpointEvery: 1,
        statusTimeoutMs: 2000,
        quitTimeoutMs: 2000,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "panic" },
      });
      assert.equal(r.ok, false);
      assert.ok(r.violations.some((v) => v.code === "panic"), `expected panic violation: ${JSON.stringify(r.violations)}`);
      assert.ok(r.violations.some((v) => v.code === "non-zero-exit"), `expected non-zero-exit violation: ${JSON.stringify(r.violations)}`);
      assert.equal(fs.existsSync(r.isolatedRoot), false, "isolated temp dir must be cleaned up after panic");
    });

    await check("E2E simulated hang is caught, orphan killed, and temp dir cleaned up", async () => {
      const r = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        allowNonWin32Mock: true,
        seed: 99,
        ops: 15,
        proxyProfile: "off",
        externalMetrics: false,
        checkpointEvery: 1,
        statusTimeoutMs: 450,
        quitTimeoutMs: 450,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "hang" },
      });
      assert.equal(r.ok, false);
      assert.ok(r.violations.some((v) => v.code === "status-deadlock"), `expected status-deadlock: ${JSON.stringify(r.violations)}`);
      assert.ok(r.violations.some((v) => v.code === "quit-timeout"), `expected quit-timeout: ${JSON.stringify(r.violations)}`);
      let alive = false;
      try { process.kill(r.childPid, 0); alive = true; } catch {}
      assert.equal(alive, false, "hanging child process must be killed");
      assert.equal(fs.existsSync(r.isolatedRoot), false, "isolated temp dir must be cleaned up after hang");
    });

    await check("E2E simulated RSS & handle leak triggers threshold violations and cleans up", async () => {
      const r = await runChaos({
        bin: process.execPath,
        binArgs: [mockScript],
        allowNonWin32Mock: true,
        seed: 55,
        ops: 15,
        pack1: true,
        proxyProfile: "off",
        externalMetrics: false,
        maxRssMb: 80,
        maxHandles: 120,
        checkpointEvery: 1,
        statusTimeoutMs: 2000,
        quitTimeoutMs: 2000,
        readyTimeoutMs: 5000,
        quiet: true,
        extraEnv: { MOCK_MODE: "leak" },
      });
      assert.equal(r.ok, false);
      assert.ok(r.violations.some((v) => v.code === "rss-growth"), `expected rss-growth: ${JSON.stringify(r.violations)}`);
      assert.ok(r.violations.some((v) => v.code === "handle-growth"), `expected handle-growth: ${JSON.stringify(r.violations)}`);
      assert.equal(fs.existsSync(r.isolatedRoot), false, "isolated temp dir must be cleaned up after leak");
    });
  } finally {
    await removeDirWithRetries(mockDir);
  }

  console.log(`\nchaos-noobify self-test: ${passed} passed, ${failed} failed`);
  process.exit(failed ? 1 : 0);
}

// ---- CLI Entrypoint ----
if (process.argv[1] && path.resolve(fileURLToPath(import.meta.url)) === path.resolve(process.argv[1])) {
  const args = process.argv.slice(2);
  const flag = (k, d) => {
    const i = args.indexOf(k);
    if (i < 0) return d;
    if (i + 1 >= args.length) throw new Error(`Missing value for ${k}`);
    return args[i + 1];
  };
  if (args.includes("--self-test")) {
    await runSelfTest();
  } else {
    try {
      const rawSeed = flag("--seed", undefined);
      const report = await runChaos({
        bin: flag("--bin", ""),
        seed: rawSeed !== undefined ? parseStrictNumber("--seed", rawSeed, { integer: true, min: 0, max: 0xffffffff }) : undefined,
        ops: parseStrictNumber("--ops", flag("--ops", "150"), { integer: true, min: 1 }),
        pack1: args.includes("--pack1"),
        maxRssMb: parseStrictNumber("--max-rss-mb", flag("--max-rss-mb", "150"), { min: 0 }),
        maxHandles: parseStrictNumber("--max-handles", flag("--max-handles", "200"), { integer: true, min: 0 }),
        statusTimeoutMs: parseStrictNumber("--status-timeout-ms", flag("--status-timeout-ms", "5000"), { integer: true, min: 1 }),
        quitTimeoutMs: parseStrictNumber("--quit-timeout-ms", flag("--quit-timeout-ms", "5000"), { integer: true, min: 1 }),
        readyTimeoutMs: parseStrictNumber("--ready-timeout-ms", flag("--ready-timeout-ms", "20000"), { integer: true, min: 1 }),
        proxyProfile: flag("--proxy-profile", "random-seeded"),
        stageDir: flag("--stage-dir", ""),
        checkpointEvery: parseStrictNumber("--checkpoint-every", flag("--checkpoint-every", "1"), { integer: true, min: 1 }),
        opDelayMs: parseStrictNumber("--op-delay-ms", flag("--op-delay-ms", "0"), { integer: true, min: 0 }),
      });
      process.exit(report.ok ? 0 : 1);
    } catch (err) {
      console.error(`[chaos] ERROR: ${err.message}`);
      process.exit(2);
    }
  }
}
