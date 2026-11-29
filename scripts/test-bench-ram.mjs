// Tests of scripts/bench-ram.mjs:  node --test scripts/test-bench-ram.mjs
// No cargo and no noobify: the stats, compare and its gates, the table, the command
// line, the refusals of an exe; and, on Windows, live runs of the real sampler and
// cleanup against a small Node program that acts as an e2e noobify does (says `ready` in
// %APPDATA%\noobify\e2e-out.txt, closes on `quit` in e2e-in.txt), holding a known buffer
// and a child of its own, hidden.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import * as B from "./bench-ram.mjs";

const near = (a, b, eps = 1e-9) => assert.ok(Math.abs(a - b) <= eps, `${a} ≉ ${b}`);
const HERE = path.dirname(fileURLToPath(import.meta.url));

// ---------------------------------------------------------------- stats

test("median, percentiles, min/max of odd, even, unsorted and empty lists", () => {
  assert.equal(B.median([3, 1, 2]), 2);
  assert.equal(B.median([4, 1, 3, 2]), 2.5);
  assert.equal(B.median([]), null);
  assert.equal(B.median([7]), 7);
  // 1..20: rank (20-1)*0.95 = 18.05, between 19 and 20.
  near(B.percentile([...Array(20)].map((_, i) => 20 - i), 95), 19.05);
  assert.equal(B.percentile([5, 1], 0), 1);
  assert.equal(B.percentile([5, 1], 100), 5);
  assert.equal(B.median([1, NaN, 3, null]), 2, "non-numbers are left out");
  const d = B.describe([0, 1000, 2000, 3000], [10, 20, 30, 40]);
  assert.deepEqual([d.min, d.median, d.max, d.mean], [10, 25, 40, 25]);
  near(d.p95, 38.5);
});

test("drift is the least-squares slope per minute", () => {
  // 2 MiB a second is 120 MiB a minute.
  const ts = [0, 1000, 2000, 3000, 4000];
  near(B.slopePerMinute(ts, ts.map((t) => 100 + (2 * t) / 1000)), 120);
  near(B.slopePerMinute(ts, [50, 50, 50, 50, 50]), 0);
  near(B.slopePerMinute(ts, [100, 90, 80, 70, 60]), -600);
  // Noise around a line still finds it.
  near(B.slopePerMinute([0, 60000, 120000, 180000], [10, 12, 11, 13]), 0.8);
  assert.equal(B.slopePerMinute([0], [5]), 0);
  assert.equal(B.slopePerMinute([1000, 1000], [5, 9]), 0, "no spread in time");
});

test("samples are summed over the tree and grouped by phase; gone trees are left out", () => {
  const MiB = 1024 * 1024;
  const line = (t, procs) => ({ t, root: true, procs });
  const two = (t, a, b) => line(t, [{ pid: 1, ppid: 0, name: "noobify", ws: a * MiB, priv: a * MiB, paged: a * MiB }, { pid: 2, ppid: 1, name: "kid", ws: b * MiB, priv: b * MiB, paged: b * MiB }]);
  const samples = [B.toSample(two(0, 10, 1), "startup", 0), B.toSample(two(500, 20, 1), "startup", 0), B.toSample(two(1000, 30, 2), "soak", 0), B.toSample(two(61000, 40, 2), "soak", 0), B.toSample(line(62000, []), "shutdown", 0)];
  assert.equal(samples[0].privateMiB, 11);
  assert.equal(samples[0].tree.length, 2);
  // A single process comes from PowerShell as an object, not a list.
  assert.equal(B.toSample({ t: 5, procs: { pid: 9, ws: MiB, priv: 2 * MiB, paged: 0 } }, "x", 0).privateMiB, 2);
  const { phases, overall } = B.phaseStats(samples);
  assert.deepEqual(Object.keys(phases), ["startup", "soak"]);
  assert.equal(phases.soak.samples, 2);
  assert.equal(phases.soak.maxProcs, 2);
  near(phases.soak.metrics.privateMiB.driftMiBPerMin, 10);
  assert.equal(phases.startup.metrics.workingSetMiB.max, 21);
  assert.equal(overall.samples, 4);
  near(phases.soak.durationS, 60);
});

test("noobify's own memory lines are read from trace.log", () => {
  const log = ["   5.01s  repaints by main.rs:1x3", "   5.02s  mem fps 2 in RAM 143 private 201 heaps 98 heap 0 | textures: font 1.0, 3 pictures 0.5 (9 made; largest a 1x1) | loaders: files 0.0, decoded 0.0 | 12 kept threads", "  10.00s  mem fps 0 in RAM 150 private 205 heaps 99 heap 12 | ..."].join("\r\n");
  assert.deepEqual(B.parseTraceMem(log), [
    { s: 5.02, fps: 2, inRamMiB: 143, privateMiB: 201, heapsMiB: 98, heapMiB: 0 },
    { s: 10, fps: 0, inRamMiB: 150, privateMiB: 205, heapsMiB: 99, heapMiB: 12 },
  ]);
});

// ---------------------------------------------------------------- compare

function report({ privMed = 100, privMax = 120, wsMed = 150, wsMax = 170, drift = 0, wsDrift = 0, samples = 120, phase = "idle-soak", label = "x" } = {}) {
  const m = (median, max, d) => ({ min: median - 5, median, p95: max - 1, max, mean: median, driftMiBPerMin: d });
  return {
    schema: B.SCHEMA,
    version: B.SCHEMA_VERSION,
    createdAt: "2026-11-28T00:00:00.000Z",
    label,
    target: { gitSha: "0123456789abcdef", sha256: "f".repeat(64) },
    run: { mainPhase: phase, scenario: "idle", soakS: 60 },
    phases: { [phase]: { samples, durationS: 60, maxProcs: 1, metrics: { privateMiB: m(privMed, privMax, drift), workingSetMiB: m(wsMed, wsMax, wsDrift), pagedMiB: m(privMed, privMax, drift) } } },
  };
}
const row = (cmp, key) => cmp.rows.find((r) => r.key === key);

test("compare: exact deltas; with no gates everything is info and it passes", () => {
  const cmp = B.compareReports(report(), report({ privMed: 110, privMax: 150, wsMed: 140, wsMax: 170, drift: 0.5 }));
  assert.equal(cmp.phase, "idle-soak");
  assert.equal(row(cmp, "privateMedian").deltaMiB, 10);
  near(row(cmp, "privateMedian").deltaPct, 10);
  assert.equal(row(cmp, "privatePeak").deltaMiB, 30);
  near(row(cmp, "privatePeak").deltaPct, 25);
  assert.equal(row(cmp, "workingSetMedian").deltaMiB, -10);
  near(row(cmp, "workingSetMedian").deltaPct, -100 / 15);
  assert.equal(row(cmp, "workingSetPeak").deltaMiB, 0);
  assert.equal(row(cmp, "privateDrift").deltaMiB, 0.5);
  assert.equal(row(cmp, "privateDrift").deltaPct, null, "no % of a zero baseline");
  assert.ok(cmp.rows.every((r) => r.status === "info"));
  assert.equal(cmp.verdict, "PASS");
});

test("compare gates: pass, warn, and fail on MiB, on %, and on drift", () => {
  const base = report();
  const gates = { maxPrivateDeltaMb: 20, maxPrivateDeltaPct: 15, maxDriftMbPerMin: 2 };
  // Within all gates, far from them.
  let cmp = B.compareReports(base, report({ privMed: 105, privMax: 125, drift: 0.2 }), { gates });
  assert.equal(cmp.verdict, "PASS");
  assert.deepEqual([row(cmp, "privateMedian").status, row(cmp, "privatePeak").status, row(cmp, "privateDrift").status], ["pass", "pass", "pass"]);
  assert.equal(row(cmp, "workingSetMedian").status, "info", "working set has no gate");
  // At 75% of a gate or more: a warning, and still a pass.
  cmp = B.compareReports(base, report({ privMed: 116, privMax: 120, drift: 1.6 }), { gates: { ...gates, maxPrivateDeltaPct: 20 } });
  assert.equal(row(cmp, "privateMedian").status, "warn", "16 MiB ≥ 75% of 20");
  assert.equal(row(cmp, "privateDrift").status, "warn");
  assert.equal(cmp.verdict, "PASS");
  assert.equal(cmp.warns, 2);
  // Over the MiB gate only (21 MiB on 1000 is 2.1%).
  cmp = B.compareReports(report({ privMed: 1000, privMax: 1100 }), report({ privMed: 1021, privMax: 1100 }), { gates });
  assert.equal(row(cmp, "privateMedian").status, "fail");
  assert.match(row(cmp, "privateMedian").why.join(), /deltaMiB 21\.0 > 20/);
  assert.equal(cmp.verdict, "REGRESSION");
  // Over the % gate only (10 MiB on 50 is 20%).
  cmp = B.compareReports(report({ privMed: 50, privMax: 60 }), report({ privMed: 60, privMax: 60 }), { gates });
  assert.equal(row(cmp, "privateMedian").status, "fail");
  assert.match(row(cmp, "privateMedian").why.join(), /deltaPct 20\.0 > 15/);
  // The peak is held too.
  cmp = B.compareReports(base, report({ privMax: 150 }), { gates: { maxPrivateDeltaMb: 20 } });
  assert.equal(row(cmp, "privatePeak").status, "fail");
  assert.equal(row(cmp, "privateMedian").status, "pass");
  // Drift is the current run's own, whatever the baseline's.
  cmp = B.compareReports(report({ drift: 3 }), report({ drift: 2.5 }), { gates: { maxDriftMbPerMin: 2 } });
  assert.equal(row(cmp, "privateDrift").status, "fail");
  assert.equal(cmp.fails, 1);
  // Less memory never fails.
  cmp = B.compareReports(base, report({ privMed: 50, privMax: 60, drift: -1 }), { gates });
  assert.equal(cmp.verdict, "PASS");
  // --warn-at moves the warning.
  cmp = B.compareReports(base, report({ privMed: 116 }), { gates: { maxPrivateDeltaMb: 20, warnAt: 0.9 } });
  assert.equal(row(cmp, "privateMedian").status, "pass");
});

test("compare refuses reports that aren't, other versions, and a phase not in both", () => {
  assert.throws(() => B.compareReports({}, report()), B.UsageError);
  assert.throws(() => B.compareReports({ ...report(), version: 99 }, report()), /version 99/);
  assert.throws(() => B.compareReports(report(), report({ phase: "soak" })), /phase "soak" is not in both/);
  assert.equal(B.compareReports(report({ phase: "soak" }), report({ phase: "soak" }), { phase: "soak" }).phase, "soak");
  assert.match(B.compareReports(report({ samples: 3 }), report()).notes[0], /few samples/);
});

test("the Markdown table", () => {
  const cmp = B.compareReports(report({ label: "beta.16" }), report({ label: "beta.17", privMed: 125, privMax: 120, drift: 0.25 }), { gates: { maxPrivateDeltaMb: 20, maxDriftMbPerMin: 2 } });
  const md = B.toMarkdown(cmp);
  const lines = md.split("\n");
  assert.equal(lines[0], "### noobify RAM: beta.16 @ 012345678 → beta.17 @ 012345678 (phase `idle-soak`)");
  assert.equal(lines[2], "| Metric | Baseline | Current | Δ MiB | Δ % | Gate | Result |");
  assert.equal(lines[3], "|---|---:|---:|---:|---:|---|---|");
  assert.equal(lines[4], "| Private median (MiB) | 100.0 | 125.0 | +25.0 | +25.0% | ≤ +20 MiB | fail (deltaMiB 25.0 > 20) |");
  assert.equal(lines[5], "| Private peak (MiB) | 120.0 | 120.0 | 0.0 | 0.0% | ≤ +20 MiB | pass |");
  assert.equal(lines[8], "| Private drift (MiB/min) | 0.00 | 0.25 | +0.25 | — | ≤ 2 MiB/min | pass |");
  assert.equal(lines[9], "| Working set drift (MiB/min) | 0.00 | 0.00 | 0.00 | — | — | info |");
  assert.equal(lines.at(-1), "**REGRESSION**: 1 failed, 0 warned.");
  // Every table row has the same 7 cells.
  for (const l of lines.slice(2, 10)) assert.equal(l.split("|").length, 9, l);
});

// ---------------------------------------------------------------- the command line

function capture() {
  const out = [];
  const err = [];
  return { io: { log: (s) => out.push(String(s)), error: (s) => err.push(String(s)) }, out, err };
}
const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), "bench-ram-test-"));

test("command line: usage errors exit 2", async () => {
  for (const argv of [[], ["nope"], ["measure"], ["measure", "--exe", "x.exe"], ["measure", "--exe", "x.exe", "--out", "o.json", "--soak-s", "abc"], ["measure", "--exe", "x.exe", "--out", "o.json", "--soak-s", "0"], ["measure", "--exe", "x.exe", "--out", "o.json", "--interval-ms", "50"], ["measure", "--exe", "x.exe", "--out", "o.json", "--scenario", "lyrics"], ["measure", "--exe", "x.exe", "--out", "o.json", "--bogus"], ["compare", "--baseline", "a.json"], ["compare", "--baseline", "a.json", "--current", "b.json", "--warn-at", "2"], ["compare", "--baseline", "a.json", "--current", "b.json", "--max-private-delta-mb", "ten"], ["compare", "--baseline", "/no/such/a.json", "--current", "/no/such/b.json"]]) {
    const c = capture();
    assert.equal(await B.cli(argv, c.io), 2, argv.join(" "));
    assert.match(c.err.join("\n"), /usage:/);
  }
  const c = capture();
  assert.equal(await B.cli(["--help"], c.io), 0);
});

test("command line: parsed options and scenarios", () => {
  const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--soak-s", "30", "--scenario", "page:album"]);
  assert.deepEqual([o.soakS, o.settleS, o.intervalMs, o.plan.phase, o.plan.args], [30, 5, 500, "page-album", ["--page", "album"]]);
  assert.equal(o.timeoutS, 60 + 5 + 30 + 15 + 60);
  assert.deepEqual(B.scenario("idle"), { args: [], phase: "idle-soak" });
  assert.deepEqual(B.scenario("soak-pages").args, ["--soak", "pages"]);
  assert.throws(() => B.scenario("page:nowhere"), B.UsageError);
  const c = B.parseCompare(["--baseline", "a", "--current", "b", "--max-private-delta-pct", "10", "--json"]);
  assert.deepEqual(c.gates, { maxPrivateDeltaMb: undefined, maxPrivateDeltaPct: 10, maxDriftMbPerMin: undefined, warnAt: 0.75 });
  assert.equal(c.json, true);
});

test("command line: compare exits 0 on a pass, 1 on a regression, and --json", async () => {
  const dir = tmp();
  try {
    const a = path.join(dir, "a.json");
    const b = path.join(dir, "b.json");
    fs.writeFileSync(a, JSON.stringify(report()));
    fs.writeFileSync(b, JSON.stringify(report({ privMed: 130 })));
    let c = capture();
    assert.equal(await B.cli(["compare", "--baseline", a, "--current", b], c.io), 0);
    assert.match(c.out[0], /^### noobify RAM/);
    c = capture();
    assert.equal(await B.cli(["compare", "--baseline", a, "--current", b, "--max-private-delta-mb", "20"], c.io), 1);
    assert.match(c.out[0], /\*\*REGRESSION\*\*/);
    c = capture();
    assert.equal(await B.cli(["compare", "--baseline", a, "--current", b, "--max-private-delta-pct", "40", "--json"], c.io), 0);
    const j = JSON.parse(c.out[0]);
    assert.equal(j.verdict, "PASS");
    assert.equal(j.rows.find((r) => r.key === "privateMedian").deltaMiB, 30);
    // The script itself, as a program: the exit code is the verdict.
    const code = await new Promise((ok) => spawn(process.execPath, [path.join(HERE, "bench-ram.mjs"), "compare", "--baseline", a, "--current", b, "--max-private-delta-mb", "5"], { stdio: "ignore", windowsHide: true }).on("exit", ok));
    assert.equal(code, 1);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("Windows command lines quote what needs it", () => {
  assert.equal(B.winCommandLine(["--offscreen", "--trace"]), "--offscreen --trace");
  assert.equal(B.winCommandLine(["C:\\a b\\c.mjs", "x"]), '"C:\\a b\\c.mjs" x');
  assert.equal(B.winCommandLine(['say "hi"']), '"say \\"hi\\""');
  assert.equal(B.winCommandLine(["C:\\dir with space\\"]), '"C:\\dir with space\\\\"');
  assert.equal(B.winCommandLine([""]), '""');
});

test("an exe is refused when missing, inside %TEMP%, or not an e2e build", () => {
  const dir = tmp();
  try {
    assert.match(B.refuseTarget(path.join(dir, "none.exe"), "C:\\elsewhere"), /no exe/);
    const plain = path.join(dir, "plain.exe");
    fs.writeFileSync(plain, Buffer.from("MZ a public build: --offscreen --open"));
    const e2e = path.join(dir, "e2e.exe");
    fs.writeFileSync(e2e, Buffer.concat([Buffer.from("MZ"), Buffer.alloc(1000), Buffer.from("...config dir e2e-in.txt...")]));
    // Their folder taken as the temp folder: refused for where they are.
    const dirWin = B.canRunWindows ? B.toWin(dir) : dir;
    assert.match(B.refuseTarget(e2e, dirWin), /inside %TEMP%/);
    assert.match(B.refuseTarget(e2e, path.win32.dirname(dirWin).toUpperCase()), /inside %TEMP%/, "case doesn't matter");
    // Elsewhere: only an e2e build passes.
    assert.match(B.refuseTarget(plain, "Z:\\not-here"), /not an e2e build/);
    assert.equal(B.refuseTarget(e2e, "Z:\\not-here"), null);
    const txt = path.join(dir, "x.txt");
    fs.writeFileSync(txt, "e2e-in.txt");
    assert.match(B.refuseTarget(txt, "Z:\\not-here"), /not an \.exe/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
  assert.ok(B.isUnder("C:\\Users\\u\\AppData\\Local\\Temp\\x\\n.exe", "c:\\users\\u\\appdata\\local\\temp\\"));
  assert.ok(!B.isUnder("C:\\Users\\u\\AppData\\Local\\Temp2\\n.exe", "C:\\Users\\u\\AppData\\Local\\Temp"));
});

// ---------------------------------------------------------------- live, on Windows

const live = process.platform === "win32" ? {} : { skip: "live runs start Windows processes: run on Windows node (WSL is unverified)" };

// Acts as an e2e noobify does, and holds 64 MiB from the start. `leak`: 4 MiB more every
// 200 ms (to 320 MiB); `stubborn`: never closes on `quit`. It has a child of its own,
// detached (libuv would kill a child that is not when its parent ends), so it outlives
// it: the harness must find and kill it.
const CHILD = `
import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
const mode = process.argv[2];
const dir = path.join(process.env.APPDATA, "noobify");
const began = Date.now();
const say = (w) => fs.appendFileSync(path.join(dir, "e2e-out.txt"), ((Date.now() - began) / 1000).toFixed(2).padStart(7) + " " + w + "\\n");
const kid = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { windowsHide: true, stdio: "ignore", detached: true });
fs.writeFileSync(process.env.BENCH_TEST_OUT, JSON.stringify({ pid: process.pid, kid: kid.pid, appdata: process.env.APPDATA, local: process.env.LOCALAPPDATA, noobifyVars: Object.keys(process.env).filter((k) => k.startsWith("NOOBIFY_")) }));
const keep = [];
const alloc = (mib) => keep.push(Buffer.alloc(mib * 1024 * 1024, 1));
alloc(64);
say("ready");
if (mode === "leak") setInterval(() => keep.length < 80 && alloc(4), 200);
setInterval(() => {
  let t = "";
  try { t = fs.readFileSync(path.join(dir, "e2e-in.txt"), "utf8"); } catch {}
  if (/^quit$/m.test(t) && mode !== "stubborn") process.exit(0);
}, 100);
`;

function liveRun(mode, extra = {}) {
  const work = tmp();
  const script = path.join(work, "child.mjs");
  fs.writeFileSync(script, CHILD);
  const runDir = path.join(work, "run");
  fs.mkdirSync(path.join(runDir, "noobify"), { recursive: true });
  fs.writeFileSync(path.join(runDir, "noobify", "e2e-in.txt"), "");
  const said = path.join(work, "said.json");
  const opts = {
    exeWin: process.execPath,
    args: [script, mode],
    env: { APPDATA: runDir, LOCALAPPDATA: runDir, BENCH_TEST_OUT: said },
    tempLocal: runDir,
    readyFile: path.join(runDir, "noobify", "e2e-out.txt"),
    readyPattern: /^\s*[\d.]+ ready\s*$/m,
    quitFile: path.join(runDir, "noobify", "e2e-in.txt"),
    readyTimeoutMs: 20_000,
    settleMs: 500,
    phases: [{ name: "soak", ms: 3000 }],
    intervalMs: 250,
    quitTimeoutMs: 3000,
    timeoutMs: 60_000,
    ...extra,
  };
  return { work, runDir, said, opts };
}

test("live: a run is sampled over its tree, closes on quit, and its orphan and profile are cleaned up", { ...live, timeout: 90_000 }, async () => {
  const { work, runDir, said, opts } = liveRun("polite");
  const before = process.env.NOOBIFY_BENCH_PROBE;
  process.env.NOOBIFY_BENCH_PROBE = "1";
  try {
    const r = await B.runMeasurement(opts);
    const s = JSON.parse(fs.readFileSync(said, "utf8"));
    assert.equal(r.pid, s.pid);
    assert.equal(s.appdata, runDir);
    assert.equal(s.local, runDir);
    assert.deepEqual(s.noobifyVars, [], "no NOOBIFY_* reaches the run");
    assert.ok(r.readyMs > 0);
    assert.ok(r.firstSampleMs > 0);
    assert.equal(r.exitedCleanly, true);
    const { phases } = B.phaseStats(r.samples);
    assert.ok(phases.startup && phases.soak, Object.keys(phases).join());
    assert.ok(phases.soak.samples >= 6, `soak samples ${phases.soak.samples}`);
    const names = [...new Set(r.samples.flatMap((x) => x.tree.map((p) => p.name)))];
    assert.ok(phases.soak.maxProcs >= 2, `the child and its own child (and its console host): ${names}`);
    const priv = phases.soak.metrics.privateMiB;
    assert.ok(priv.median >= 64, `private median ${priv.median} MiB holds the 64 MiB buffer`);
    assert.ok(priv.median < 400, `private median ${priv.median} MiB`);
    assert.ok(phases.soak.metrics.workingSetMiB.median >= 64);
    assert.ok(Math.abs(priv.driftMiBPerMin) < 60, `no leak, drift ${priv.driftMiBPerMin}`);
    assert.ok(r.samples.some((x) => x.tree.some((p) => p.pid === s.kid)), "the child's child is in the tree");
    assert.ok(r.forced.includes(s.kid), "the orphan was killed");
    assert.ok(!r.forced.includes(s.pid), "the run itself closed by itself");
    assert.deepEqual(r.leftAlive, []);
    assert.deepEqual(B.aliveSync([s.pid, s.kid]), []);
    assert.equal(r.tempDeleted, true);
    assert.equal(fs.existsSync(runDir), false);
  } finally {
    if (before === undefined) delete process.env.NOOBIFY_BENCH_PROBE;
    else process.env.NOOBIFY_BENCH_PROBE = before;
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("live: growing memory shows as drift", { ...live, timeout: 90_000 }, async () => {
  const { work, said, opts } = liveRun("leak");
  try {
    const r = await B.runMeasurement(opts);
    const { phases } = B.phaseStats(r.samples);
    // 4 MiB every 200 ms is 1200 MiB/min, while it lasts.
    assert.ok(phases.soak.metrics.privateMiB.driftMiBPerMin > 300, `drift ${phases.soak.metrics.privateMiB.driftMiBPerMin}`);
    const s = JSON.parse(fs.readFileSync(said, "utf8"));
    assert.deepEqual(B.aliveSync([s.pid, s.kid]), []);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("live: one that won't close is killed, tree and all", { ...live, timeout: 90_000 }, async () => {
  const { work, runDir, said, opts } = liveRun("stubborn", { quitTimeoutMs: 1500 });
  try {
    const r = await B.runMeasurement(opts);
    const s = JSON.parse(fs.readFileSync(said, "utf8"));
    assert.equal(r.exitedCleanly, false);
    assert.ok(r.forced.includes(s.pid));
    assert.deepEqual(B.aliveSync([s.pid, s.kid]), []);
    assert.equal(fs.existsSync(runDir), false);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("live: a run that is not ready in time throws, and is cleaned up all the same", { ...live, timeout: 90_000 }, async () => {
  const { work, runDir, said, opts } = liveRun("stubborn", { readyPattern: /never said/, readyTimeoutMs: 2500 });
  try {
    await assert.rejects(B.runMeasurement(opts), /not ready after 2.5 s/);
    const s = JSON.parse(fs.readFileSync(said, "utf8"));
    assert.deepEqual(B.aliveSync([s.pid, s.kid]), []);
    assert.equal(fs.existsSync(runDir), false);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("live: when the harness itself exits mid-run, the tree is killed and the profile deleted", { ...live, timeout: 90_000 }, async () => {
  const { work, runDir, said, opts } = liveRun("stubborn", { phases: [{ name: "soak", ms: 60_000 }] });
  try {
    // A program of its own runs the measurement and quits in the middle of the soak
    // (the path SIGINT and SIGTERM take too: the same cleanup, then exit).
    const driver = path.join(work, "driver.mjs");
    fs.writeFileSync(driver, `import * as B from ${JSON.stringify(pathToFileURL(path.join(HERE, "bench-ram.mjs")).href)};
const opts = JSON.parse(process.argv[2]);
opts.readyPattern = /^\\s*[\\d.]+ ready\\s*$/m;
opts.log = (w) => { if (w.startsWith("soak")) setTimeout(() => process.exit(3), 1000); };
await B.runMeasurement(opts);`);
    const { readyPattern, ...plain } = opts;
    const code = await new Promise((ok) => spawn(process.execPath, [driver, JSON.stringify(plain)], { stdio: "ignore", windowsHide: true }).on("exit", ok));
    assert.equal(code, 3);
    const s = JSON.parse(fs.readFileSync(said, "utf8"));
    assert.deepEqual(B.aliveSync([s.pid, s.kid]), []);
    assert.equal(fs.existsSync(runDir), false);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------- PowerShell, as it reads what is given it

test("psQuote is Base64, and a list of pids takes whole numbers only", () => {
  const q = B.psQuote("it's ’ $(x)");
  assert.match(q, /^\(\[Text\.Encoding\]::UTF8\.GetString\(\[Convert\]::FromBase64String\('[A-Za-z0-9+/=]*'\)\)\)$/);
  assert.equal(Buffer.from(q.match(/'([^']*)'/)[1], "base64").toString("utf8"), "it's ’ $(x)");
  assert.equal(B.psPids([1, 22, 333]), "1,22,333");
  for (const bad of [NaN, 0, -1, 1.5, "12", "1);Write-Output x;(", null, undefined, Infinity]) assert.throws(() => B.psPids([4, bad]), TypeError, String(bad));
  assert.throws(() => B.aliveSync([Number("x")]), TypeError);
  assert.throws(() => B.killSync([{ pid: 1, path: "C:\\x.exe" }]), /time the run was started/);
  // A pid that isn't one is never put in a script at all.
  assert.deepEqual(B.killSync([{ pid: "1); Write-Output x; (", path: "C:\\x.exe" }, { pid: NaN, path: "C:\\x.exe" }], Date.now()), { killed: [], left: [] });
});

test("an environment variable's name must be one, before anything is started", () => {
  for (const k of ["A;B", "A B", "1A", "A=B", "A$(x)", "", "A’;Write-Output INJECTED;’", "Env:A", "A-B"]) {
    assert.throws(() => B.launch({ exeWin: "C:\\never\\started.exe", env: { [k]: "x" } }), B.UsageError, JSON.stringify(k));
  }
  for (const k of ["APPDATA", "LOCALAPPDATA", "_X", "BENCH_TEST_OUT", "a1"]) assert.match(k, B.ENV_NAME);
});

test("text with quotes of every kind (Unicode ones too) comes back from PowerShell as it was, run as nothing", { ...live, timeout: 60_000 }, () => {
  const nasty = [
    "\u2019; Write-Output INJECTED; \u2019",
    "\u2018; Write-Output INJECTED; \u2018",
    "\u201a; Write-Output INJECTED; \u201b",
    "'; Write-Output INJECTED; '",
    '"; Write-Output INJECTED; "',
    "$(Write-Output INJECTED)",
    "`n`$x; Write-Output INJECTED",
    "line\nWrite-Output INJECTED\r\nend",
    "C:\\Program Files\\nöobify ✓\\noobify.exe",
    "",
  ];
  // Each one written back between markers; anything that ran would print INJECTED on its own.
  const script = `[Console]::OutputEncoding = [Text.Encoding]::UTF8\n` + nasty.map((s, i) => `[Console]::Out.Write('<' + ${i} + '>' + ${B.psQuote(s)} + '</>')`).join("\n");
  const out = B.psSync(script);
  const back = [...out.matchAll(/<(\d+)>([\s\S]*?)<\/>/g)].map((m) => m[2]);
  assert.deepEqual(back, nasty);
  assert.equal(out.replace(/<(\d+)>([\s\S]*?)<\/>/g, "").trim(), "", `nothing else printed: ${JSON.stringify(out)}`);
  // As an argument and as a hashtable's value, as launch and killSync use it.
  const used = B.psSync(`[Console]::OutputEncoding = [Text.Encoding]::UTF8
$h = @{ path = ${B.psQuote(nasty[0])} }
Set-Item -LiteralPath ('Env:' + ${B.psQuote("BENCH_Q")}) -Value ${B.psQuote(nasty[1])}
[Console]::Out.Write((Write-Output -InputObject ${B.psQuote(nasty[2])}) + '|' + $h.path + '|' + $env:BENCH_Q)`);
  assert.equal(used, `${nasty[2]}|${nasty[0]}|${nasty[1]}`);
});

test("live: an environment value with Unicode quotes reaches the run as it is", { ...live, timeout: 60_000 }, async () => {
  const work = tmp();
  try {
    const said = path.join(work, "said.txt");
    const value = "\u2019; Write-Output INJECTED; \u2019 '\"$(x)";
    const pid = B.launch({ exeWin: process.execPath, args: ["-e", `require("fs").writeFileSync(process.env.BENCH_TEST_OUT, process.env.BENCH_Q)`], env: { BENCH_TEST_OUT: said, BENCH_Q: value } });
    for (let i = 0; i < 100 && !fs.existsSync(said); i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(fs.readFileSync(said, "utf8"), value);
    assert.deepEqual(B.killSync([{ pid, path: process.execPath }], Date.now() - 60_000).left, []);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("live: killSync leaves alone a process that started before the run did", { ...live, timeout: 60_000 }, async () => {
  const startedAt = Date.now();
  const pid = B.launch({ exeWin: process.execPath, args: ["-e", "setInterval(() => {}, 1000)"] });
  try {
    // Its pid and exe, but a run said to have started a minute after it: not ours.
    assert.deepEqual(B.killSync([{ pid, path: process.execPath }], Date.now() + 60_000), { killed: [], left: [] });
    assert.deepEqual(B.aliveSync([pid]), [pid]);
    // Started when it was: killed.
    assert.deepEqual(B.killSync([{ pid, path: process.execPath }], startedAt), { killed: [pid], left: [] });
    assert.deepEqual(B.aliveSync([pid]), []);
  } finally {
    B.killSync([{ pid, path: process.execPath }], startedAt);
  }
});

// ---------------------------------------------------------------- media: lines to the run

test("e2e-out lines, the metrics line and the ms a line ends with are read as src/e2e.rs says them", () => {
  assert.deepEqual(B.outLines("   0.52 ready\n  12.30 metrics rss_mb=200.5 threads=41 handles=1234 frame_ms=16.67\nnot a line\r\n"), [
    { at: 0.52, text: "ready" },
    { at: 12.3, text: "metrics rss_mb=200.5 threads=41 handles=1234 frame_ms=16.67" },
  ]);
  // (The same line src/e2e.rs's own test makes: `metrics_is_one_line_of_four_numbers`.)
  assert.deepEqual(B.parseMetricsLine("metrics rss_mb=200.5 threads=41 handles=1234 frame_ms=16.67"), { rssMb: 200.5, threads: 41, handles: 1234, frameMs: 16.67 });
  assert.deepEqual(B.parseMetricsLine("metrics rss_mb=0.0 threads=0 handles=0 frame_ms=0.00"), { rssMb: 0, threads: 0, handles: 0, frameMs: 0 });
  for (const no of ["metrics rss_mb=1 threads=2 handles=3", "metrics rss_mb=x threads=2 handles=3 frame_ms=1", "> metrics", "metrics rss_mb=1 threads=-2 handles=3 frame_ms=1"]) assert.equal(B.parseMetricsLine(no), null, no);
  assert.equal(B.unixMsOf("plays own:a 1732752000123"), 1732752000123);
  assert.equal(B.unixMsOf("fetched http://127.0.0.1:1/a.wav 1234 5"), null, "a byte count is not a time");
});

/// A run as src/e2e.rs answers one, in memory: each line said back at once. Playing
/// takes 5 threads and 50 handles, and `stop` gives back all but `leak` of them.
function fakeRun({ leak = 0, refuse = null, silentMetrics = false, live = false } = {}) {
  const lines = [];
  let t = 0;
  let playing = false;
  let [threads, handles] = [30, 400];
  const say = (w) => lines.push(`${(t += 0.01).toFixed(2).padStart(7)} ${w}`);
  say("ready");
  const ctx = {
    phases: [],
    sent: [],
    extra: "",
    say,
    send(line) {
      ctx.sent.push(line);
      say(`> ${line}`);
      const [what, ...r] = line.split(" ");
      const rest = r.join(" ");
      if (refuse && (refuse === what || refuse === line)) return say("! no can do");
      const now = Date.now();
      const start = () => {
        if (!playing) [threads, handles] = [threads + 5, handles + 50];
        playing = true;
      };
      if (what === "metrics" && !silentMetrics) say(`metrics rss_mb=${playing ? 300 : 200}.0 threads=${threads} handles=${handles} frame_ms=${playing ? "8.50" : "2.25"}`);
      if (what === "playfiles") start(), say(`plays own:a ${now}`);
      if (what === "viz") say(`viz ${rest}`);
      if (what === "seek") say(`seeked ${rest}`);
      if (what === "next") say(`plays own:b ${now}`);
      if (what === "playurl" && live) start(), say(`picked youtube:${rest.match(/v=([\w-]{11})/)[1]} ${now}`), say(`plays youtube:x ${now + 900}`);
      if (what === "playurl" && !live) start(), say(`fetching ${r[0]} ${now}`), say(`fetched ${r[0]} 1234 5`), say(`picked own:s ${now + 6}`), say(`plays own:s ${now + 40}`);
      if (what === "playvideo") say(`video started ${now}`), say(`video shows 1920x1080 ${now + 300}`);
      if (what === "pause" || what === "resume") ctx.paused = what === "pause";
      if (what === "status") say(`status {"paused":${!!ctx.paused},"video":{"frames":42,"failed":false,"size":[1920,1080]}}`);
      if (line === "video off") say("video off 42");
      if (what === "stop") {
        if (playing) [threads, handles] = [threads - 5 + leak, handles - 50 + leak * 10];
        playing = false;
        say("stopped");
      }
    },
    out: () => lines.join("\n") + "\n",
    setPhase: (n) => ctx.phases.push(n),
    hold: () => new Promise((ok) => setTimeout(ok, 1)),
    alive: () => true,
  };
  return ctx;
}

const M = { songA: "C:\\m\\a.wav", songB: "C:\\m\\b.mp3", video: "C:\\m\\v.mp4", streamUrl: "http://127.0.0.1:5555/bench-stream.wav" };
const D = { baselineS: 1, activeS: 5, recoverS: 1 };

test("each media scenario's steps run through: lines said, answers waited for, metrics kept, phases in order", async () => {
  for (const name of B.MEDIA) {
    const ctx = fakeRun();
    const into = await B.runSteps(B.mediaSteps(name, M, D), ctx);
    assert.deepEqual([...new Set(ctx.phases)], ["baseline", name, "stop", "recovery"], name);
    assert.equal(into.metrics[0].label, "baseline");
    assert.equal(into.metrics.at(-1).label, "recovered");
    assert.equal(into.metrics.at(-1).phase, "recovery");
    assert.deepEqual(into.notes, [], name);
    assert.equal(ctx.sent.at(-1), "metrics");
    assert.ok(ctx.sent.includes("stop"), name);
    assert.ok(!ctx.sent.some((l) => /youtube|https:/.test(l)), `${name} asks nothing of YouTube`);
    const names = into.events.map((e) => e.name);
    if (name !== "music-video") assert.ok(names.includes(name === "stream-audio" ? "plays-stream" : "plays-local"), `${name}: ${names}`);
    if (name === "music-video" || name === "mixed-soak") assert.ok(names.includes("video-shows") && names.includes("video-off"), `${name}: ${names}`);
    if (name === "local-media" || name === "mixed-soak") assert.ok(ctx.sent.includes(`playfiles ${M.songA}|${M.songB}`) && ctx.sent.includes("viz aurora") && ctx.sent.includes("next") && ctx.sent.includes("pause") && ctx.sent.includes("resume") && names.includes("paused") && names.includes("resumed"));
    if (name === "stream-audio" || name === "mixed-soak") assert.ok(ctx.sent.includes(`playurl ${M.streamUrl} Bench Stream`));
    const lat = B.latencies(into.events);
    if (name === "stream-audio") assert.deepEqual(lat.map((l) => [l.name, l.ms]), [["stream fetch → plays (ms)", 40]]);
    if (name === "music-video") assert.deepEqual(lat.map((l) => [l.name, l.ms]), [["video started → first picture (ms)", 300]]);
  }
});

test("a step's refusal fails at once with what was said; a miss times out; optional misses and silent metrics are noted", async () => {
  await assert.rejects(B.runSteps(B.mediaSteps("music-video", M, D), fakeRun({ refuse: "playvideo" })), /video-started: it said "! no can do"/);
  const began = Date.now();
  await assert.rejects(B.runSteps([{ send: "nothing-answers", expect: /^never$/, timeoutMs: 300, name: "x" }], fakeRun()), /x: nothing like \/\^never\$\/ within 0 s/);
  assert.ok(Date.now() - began < 5000);
  const into = await B.runSteps([{ send: "nothing-answers", expect: /^never$/, timeoutMs: 100, optional: true, name: "maybe" }, { metrics: "m", timeoutMs: 100 }], fakeRun({ silentMetrics: true }));
  assert.deepEqual(into.notes, ["maybe: nothing like /^never$/ within 0 s", 'no metrics line for "m"']);
  assert.deepEqual(into.metrics, []);
  // A line said before the step was sent is never taken for its answer.
  const ctx = fakeRun();
  ctx.send("stop");
  await assert.rejects(B.runSteps([{ send: "nothing", expect: /^stopped$/, timeoutMs: 100, name: "late" }], ctx), /late: nothing like/);
  // A run that has closed fails the next step, naming it.
  const gone = { ...fakeRun(), alive: () => false };
  await assert.rejects(B.runSteps([{ send: "stop" }], gone), /closed by itself before "stop"/);
});

test("recovery: after stop against before playing, threads and handles leaked show, gates pass and fail", async () => {
  const run = async (leak) => {
    const into = await B.runSteps(B.mediaSteps("local-media", M, D), fakeRun({ leak }));
    const phases = { baseline: { metrics: { privateMiB: { median: 180 } } }, recovery: { metrics: { privateMiB: { median: 180 + leak * 4 } } } };
    return B.recoveryOf(phases, into.metrics);
  };
  const clean = await run(0);
  assert.deepEqual(clean.delta, { privateMiB: 0, rssMb: 0, threads: 0, handles: 0 });
  assert.deepEqual([clean.peak.threads, clean.peak.handles, clean.peak.frameMs, clean.peak.rssMb], [35, 450, 8.5, 300]);
  assert.deepEqual(B.recoveryVerdict(clean, {}), { status: "info", why: [] });
  assert.equal(B.recoveryVerdict(clean, { maxRecoveryMb: 5, maxThreadLeak: 0, maxHandleLeak: 0 }).status, "pass");
  const leaky = await run(3);
  assert.deepEqual(leaky.delta, { privateMiB: 12, rssMb: 0, threads: 3, handles: 30 });
  const v = B.recoveryVerdict(leaky, { maxRecoveryMb: 10, maxThreadLeak: 2, maxHandleLeak: 50 });
  assert.equal(v.status, "fail");
  assert.deepEqual(v.why, ["private Δ MiB 12.0 > 10", "threads Δ 3.0 > 2"]);
  // Nothing measured is said so, and fails no gate it can't hold.
  assert.deepEqual(B.recoveryVerdict(B.recoveryOf({}, []), { maxThreadLeak: 1 }), { status: "pass", why: ["threads Δ: not measured"] });
  assert.deepEqual(B.recoveryVerdict(null, { maxThreadLeak: 1 }), { status: "pass", why: ["threads Δ: not measured"] });
});

test("a report of a media run keeps its metrics, events, latencies, video and recovery", async () => {
  const into = await B.runSteps(B.mediaSteps("mixed-soak", M, D), fakeRun({ leak: 1 }));
  const samples = [];
  for (const [phase, v] of [["startup", 150], ["baseline", 180], ["mixed-soak", 260], ["stop", 240], ["recovery", 190]]) for (let i = 0; i < 4; i++) samples.push({ t: samples.length * 500, phase, procs: 2, privateMiB: v + i, workingSetMiB: v + 50, pagedMiB: v, tree: [] });
  const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--scenario", "mixed-soak", "--max-thread-leak", "0"]);
  const r = B.buildReport({ o, target: {}, args: ["--offscreen", "--trace"], result: { samples, readyMs: 3000, firstSampleMs: 900, exitedCleanly: true, forced: [], leftAlive: [], tempDeleted: true, errorLines: [], ...into } });
  assert.equal(r.run.mainPhase, "mixed-soak");
  assert.equal(r.run.net, false);
  near(r.recovery.delta.privateMiB, 10);
  assert.equal(r.recovery.delta.threads, 1);
  assert.equal(r.recoveryVerdict.status, "fail");
  assert.deepEqual(r.video, [{ frames: 42, failed: false, size: [1920, 1080] }]);
  assert.deepEqual(r.latencies.map((l) => l.ms), [40, 300]);
  assert.ok(r.run.metrics.length >= 5 && r.run.events.length >= 10);
});

// ---------------------------------------------------------------- media: what the run plays

test("a WAV made here is one: RIFF, PCM, 44.1 kHz stereo, as long as asked, not silent", () => {
  const b = B.wavBytes(2, 440);
  assert.equal(b.toString("ascii", 0, 4), "RIFF");
  assert.equal(b.toString("ascii", 8, 12), "WAVE");
  assert.deepEqual([b.readUInt16LE(20), b.readUInt16LE(22), b.readUInt32LE(24), b.readUInt16LE(34)], [1, 2, 44100, 16]);
  assert.equal(b.readUInt32LE(40), 2 * 44100 * 4);
  assert.equal(b.length, 44 + 2 * 44100 * 4);
  assert.equal(b.readUInt32LE(4), b.length - 8);
  let loud = 0;
  for (let i = 44; i < b.length; i += 400) loud = Math.max(loud, Math.abs(b.readInt16LE(i)));
  assert.ok(loud > 5000, `peak ${loud}`);
});

test("the made-up music video is 1080p H.264 with no sound, as ffmpeg is asked for it; without ffmpeg, no video", () => {
  const a = B.videoArgs("C:\\m\\v.mp4", { secs: 30 });
  assert.ok(a.includes("testsrc2=size=1920x1080:rate=30") && a.includes("libx264") && a.includes("-an") && a.includes("yuv420p") && a.includes("-nostdin"));
  assert.deepEqual(a.slice(a.indexOf("-t"), a.indexOf("-t") + 2), ["-t", "30"]);
  assert.equal(a.at(-1), "C:\\m\\v.mp4");
  assert.equal(B.findFfmpeg("x", () => ({ status: 1 })), null);
  assert.equal(B.findFfmpeg(null, (c) => ({ status: c === "ffmpeg" ? 0 : 1 })), "ffmpeg");
  assert.equal(
    B.findFfmpeg(null, () => {
      throw new Error("ENOENT");
    }),
    null,
  );
  const dir = tmp();
  try {
    assert.throws(() => B.makeMedia(dir, { video: true, ffmpeg: null, songS: 1 }), B.UsageError);
    const m = B.makeMedia(dir, { video: false, ffmpeg: null, songS: 1 });
    assert.deepEqual(Object.keys(m.files).sort(), ["songA", "songB", "stream"]);
    assert.ok(m.files.songB.endsWith(".wav"), "a WAV stands in for the MP3 without ffmpeg");
    for (const f of Object.values(m.files)) assert.equal(fs.readFileSync(f).toString("ascii", 0, 4), "RIFF");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

/// One request to the server: status, headers, body.
const ask = (port, { method = "GET", path: p = "/a.wav", headers = {} } = {}) =>
  new Promise((ok, no) => {
    const req = http.request({ host: "127.0.0.1", port, method, path: p, headers, agent: false }, (res) => {
      const parts = [];
      res.on("data", (d) => parts.push(d)).on("end", () => ok({ status: res.statusCode, headers: res.headers, body: Buffer.concat(parts) }));
    });
    req.on("error", no).end();
  });

test("the loopback media server: GET, HEAD, ranges, refusals; on 127.0.0.1 only; closed with a connection still open", async () => {
  const dir = tmp();
  const file = path.join(dir, "a.wav");
  const bytes = Buffer.from([...Array(10_000)].map((_, i) => i % 256));
  fs.writeFileSync(file, bytes);
  const s = await B.startMediaServer({ "/a.wav": file });
  try {
    assert.match(s.url("/a.wav"), /^http:\/\/127\.0\.0\.1:\d+\/a\.wav$/);
    let r = await ask(s.port);
    assert.equal(r.status, 200);
    assert.deepEqual(r.body, bytes);
    assert.equal(r.headers["content-type"], "audio/wav");
    assert.equal(r.headers["accept-ranges"], "bytes");
    r = await ask(s.port, { headers: { Range: "bytes=100-199" } });
    assert.equal(r.status, 206);
    assert.equal(r.headers["content-range"], "bytes 100-199/10000");
    assert.deepEqual(r.body, bytes.subarray(100, 200));
    r = await ask(s.port, { headers: { Range: "bytes=9990-" } });
    assert.deepEqual([r.status, r.body.length, r.headers["content-range"]], [206, 10, "bytes 9990-9999/10000"]);
    r = await ask(s.port, { headers: { Range: "bytes=-5" } });
    assert.deepEqual([r.status, [...r.body]], [206, [...bytes.subarray(9995)]]);
    r = await ask(s.port, { headers: { Range: "bytes=99999-" } });
    assert.deepEqual([r.status, r.headers["content-range"]], [416, "bytes */10000"]);
    r = await ask(s.port, { headers: { Range: "pages=1-2" } });
    assert.equal(r.status, 416);
    r = await ask(s.port, { method: "HEAD" });
    assert.deepEqual([r.status, r.headers["content-length"], r.body.length], [200, "10000", 0]);
    assert.equal((await ask(s.port, { path: "/../a.wav.bak" })).status, 404);
    assert.equal((await ask(s.port, { method: "POST" })).status, 405);
    assert.deepEqual(s.requests.slice(0, 2).map((q) => [q.method, q.url, q.range]), [["GET", "/a.wav", null], ["GET", "/a.wav", "bytes=100-199"]]);
    // Not on any other address of this PC.
    const lan = Object.values(os.networkInterfaces()).flat().find((i) => i && i.family === "IPv4" && !i.internal);
    if (lan) {
      const reached = await new Promise((ok) => {
        const c = net.connect({ host: lan.address, port: s.port, timeout: 1500 }, () => (c.destroy(), ok(true)));
        c.on("error", () => ok(false)).on("timeout", () => (c.destroy(), ok(false)));
      });
      assert.equal(reached, false, `reached on ${lan.address}`);
    }
    // A connection left open doesn't hold the close up.
    const idle = net.connect({ host: "127.0.0.1", port: s.port });
    await new Promise((ok) => idle.on("connect", ok));
    idle.on("error", () => {});
    const began = Date.now();
    await s.close();
    assert.ok(Date.now() - began < 2000);
    await assert.rejects(ask(s.port), /ECONNREFUSED|ECONNRESET/);
  } finally {
    await s.close(); // (twice is fine)
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------- matrix

/// A media run's report as measure writes it, built from samples: `recoverBy` MiB of
/// private memory not given back, `leak` threads and handles, `active` MiB while playing.
function mediaReport(name, { recoverBy = 0, leak = 0, active = 260 } = {}) {
  const main = name === "idle" ? "idle-soak" : name;
  const samples = [];
  for (const [phase, v] of [["startup", 150], ["baseline", 180], [main, active], ["stop", 220], ["recovery", 180 + recoverBy]]) for (let i = 0; i < 12; i++) samples.push({ t: samples.length * 500, phase, procs: 1, privateMiB: v, workingSetMiB: v + 40, pagedMiB: v, tree: [] });
  const metrics = [
    { label: "baseline", phase: "baseline", rssMb: 200, threads: 30, handles: 400, frameMs: 2 },
    { label: "x", phase: main, rssMb: 300, threads: 36, handles: 460, frameMs: 9.5 },
    { label: "recovered", phase: "recovery", rssMb: 205, threads: 30 + leak, handles: 400 + leak, frameMs: 2 },
  ];
  const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--scenario", name]);
  return B.buildReport({ o, target: { gitSha: "abc" }, args: ["--offscreen", "--trace", ...o.plan.args], result: { samples, readyMs: 2500, firstSampleMs: 800, exitedCleanly: true, forced: [], leftAlive: [], tempDeleted: true, errorLines: [], metrics, events: [], notes: [] } });
}

test("matrix: each Tier A scenario in turn, one table, summary files, exit 0 when all pass", async () => {
  const dir = tmp();
  try {
    const o = B.parseMatrix(["--exe", "n.exe", "--out-dir", path.join(dir, "out"), "--active-s", "6"]);
    assert.deepEqual(o.scenarios, B.TIER_A);
    const seen = [];
    let made = null;
    const c = capture();
    const code = await B.runMatrix(o, c.io, {
      mediaDir: path.join(dir, "media"),
      ffmpegFn: () => "ffmpeg",
      makeMediaFn: (d, opts) => ((made = opts), { files: {}, win: { songA: "A", songB: "B", video: "V", stream: "S" } }),
      measureFn: async (mo) => {
        seen.push(mo);
        return mediaReport(mo.scenario);
      },
    });
    assert.equal(code, 0, c.out.join("\n"));
    assert.deepEqual(seen.map((m) => m.scenario), B.TIER_A, "in order, one at a time");
    assert.deepEqual(made, { video: true, ffmpeg: "ffmpeg", videoS: 30 });
    for (const mo of seen) {
      assert.ok(!mo.plan.args.includes("--net"), `${mo.scenario} is sealed`);
      assert.equal(mo.out, path.join(dir, "out", `${mo.scenario}.json`));
      assert.equal(mo.media != null, mo.scenario !== "idle");
      assert.ok(mo.timeoutS > 6);
    }
    const md = fs.readFileSync(path.join(dir, "out", "summary.md"), "utf8");
    assert.equal(md.trim(), c.out[0].trim());
    assert.ok(md.includes("| Scenario | Startup (s) | Private median (MiB) | Private peak (MiB) | After stop Δ private (MiB) | Threads before → peak → after | Handles before → peak → after | frame_ms peak | vs baseline | Result |"), md);
    assert.ok(md.includes("| music-video | 2.5 | 260.0 | 260.0 | 0.0 | 30 → 36 → 30 | 400 → 460 → 400 | 9.50 | — | PASS |"), md);
    assert.match(md, /\*\*PASS\*\*: 5 of 5 passed/);
    const j = JSON.parse(fs.readFileSync(path.join(dir, "out", "summary.json"), "utf8"));
    assert.equal(j.rows.length, 5);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("matrix: a leak over its gate, a regression against the baseline, or a failed run fails it (exit 1); usage errors exit 2", async () => {
  const dir = tmp();
  try {
    const base = path.join(dir, "base");
    fs.mkdirSync(base);
    for (const n of ["local-media", "stream-audio"]) fs.writeFileSync(path.join(base, `${n}.json`), JSON.stringify(mediaReport(n)));
    const o = B.parseMatrix(["--exe", "n.exe", "--out-dir", path.join(dir, "out"), "--scenarios", "local-media,stream-audio,music-video,idle", "--baseline-dir", base, "--max-private-delta-mb", "20", "--max-thread-leak", "0", "--max-recovery-mb", "8"]);
    const c = capture();
    const code = await B.runMatrix(o, c.io, {
      mediaDir: path.join(dir, "media"),
      ffmpegFn: () => "ffmpeg",
      makeMediaFn: () => ({ files: {}, win: {} }),
      measureFn: async (mo) => {
        if (mo.scenario === "music-video") throw new Error('video-shows: it said "video failed"\nlast said in e2e-out.txt:\n  1.00 video failed');
        if (mo.scenario === "local-media") return mediaReport(mo.scenario, { active: 300 }); // +40 MiB against its baseline
        if (mo.scenario === "stream-audio") return mediaReport(mo.scenario, { recoverBy: 12, leak: 2 });
        return mediaReport(mo.scenario);
      },
    });
    assert.equal(code, 1);
    const md = c.out[0];
    assert.match(md, /\| local-media \|.*\| REGRESSION \(\+40\.0 MiB\) \| FAIL \(/);
    assert.match(md, /\| stream-audio \|.*\| \+12\.0 \|.*\| PASS \(0\.0 MiB\) \| FAIL \(private Δ MiB 12\.0 > 8; threads Δ 2\.0 > 0\) \|/);
    assert.match(md, /\| music-video \| — .*FAIL \(video-shows: it said "video failed"\) \|/);
    assert.match(md, /\| idle \|.*\| — \| PASS \|/, "no baseline of its own: nothing to compare");
    assert.match(md, /\*\*FAIL\*\*: 1 of 4 passed/);
    for (const argv of [
      ["matrix"],
      ["matrix", "--exe", "n.exe"],
      ["matrix", "--exe", "n.exe", "--out-dir", dir, "--scenarios", "idle,live-stream"],
      ["matrix", "--exe", "n.exe", "--out-dir", dir, "--scenarios", "soak"],
      ["matrix", "--exe", "n.exe", "--out-dir", dir, "--scenarios", "idle,idle"],
      ["matrix", "--exe", "n.exe", "--out-dir", dir, "--live-stream", "https://youtu.be/dQw4w9WgXcQ"],
      ["matrix", "--exe", "n.exe", "--out-dir", dir, "--live-mv"],
      ["matrix", "--exe", "n.exe", "--out-dir", dir, "--scenario", "idle"],
    ]) {
      const cc = capture();
      assert.equal(await B.cli(argv, cc.io), 2, argv.join(" "));
      assert.match(cc.err.join("\n"), /usage:/);
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------- Tier B

test("Tier B: off by default, at most 2 links, https to YouTube only; --net only with --live-stream", () => {
  for (const name of ["idle", ...B.MEDIA, "soak", "soak-pages", "soak-songs", "page:album"]) {
    const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--scenario", name]);
    assert.ok(!o.plan.args.includes("--net") && !o.plan.live, `${name} is sealed`);
    assert.ok(!B.stepsFor(o, M).some((s) => /youtube|https:/.test(s.send ?? "")), `${name} asks nothing of YouTube`);
  }
  assert.ok(!B.parseMeasure(["--exe", "n.exe", "--out", "r.json"]).plan.args.includes("--net"), "the default is sealed");
  const one = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--live-stream", "https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=xyz"]);
  assert.deepEqual(one.plan.args, ["--net", "--net-budget", "10"]);
  assert.deepEqual(one.liveLinks, [{ url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ", id: "dQw4w9WgXcQ" }], "noobify is given the plain link, nothing else of what was passed");
  const two = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--live-stream", "https://youtu.be/dQw4w9WgXcQ", "--live-stream", "https://www.youtube.com/watch?v=9bZkp7q19f0", "--live-mv", "--live-budget", "6"]);
  assert.deepEqual([two.liveLinks.length, two.liveMv, two.plan.args], [2, true, ["--net", "--net-budget", "6"]]);
  const bad = [
    ["--live-stream", "https://youtu.be/dQw4w9WgXcQ", "--live-stream", "https://youtu.be/9bZkp7q19f0", "--live-stream", "https://youtu.be/kJQP7kiw5Fk"],
    ["--live-stream", "http://www.youtube.com/watch?v=dQw4w9WgXcQ"],
    ["--live-stream", "youtube:dQw4w9WgXcQ"],
    ["--live-stream", "http://127.0.0.1:8080/a.wav"],
    ["--live-stream", "https://example.com/watch?v=dQw4w9WgXcQ"],
    ["--live-stream", "https://www.youtube.com.evil.com/watch?v=dQw4w9WgXcQ"],
    ["--live-stream", "https://user:pw@www.youtube.com/watch?v=dQw4w9WgXcQ"],
    ["--live-stream", "https://www.youtube.com:8443/watch?v=dQw4w9WgXcQ"],
    ["--live-stream", "https://www.youtube.com/watch?v=short"],
    ["--live-stream", "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "--scenario", "idle"],
    ["--live-stream", "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "--live-budget", "31"],
    ["--live-mv"],
    ["--live-budget", "5"],
    ["--scenario", "live-stream"],
  ];
  for (const extra of bad) assert.throws(() => B.parseMeasure(["--exe", "n.exe", "--out", "r.json", ...extra]), B.UsageError, extra.join(" "));
  assert.equal(B.LIVE_MAX_URLS, 2);
  assert.throws(() => B.checkLiveUrls([]), B.UsageError);
});

test("Tier B's steps: each link played and measured, then stopped; a refusal or YouTube's bot check ends it at once", async () => {
  const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--live-stream", "https://youtu.be/dQw4w9WgXcQ", "--live-stream", "https://youtu.be/9bZkp7q19f0", "--live-mv", "--active-s", "6", "--baseline-s", "1", "--recover-s", "1"]);
  const steps = B.stepsFor(o);
  assert.deepEqual(steps.filter((s) => s.send && s.send !== "metrics").map((s) => s.send), [
    "playurl https://www.youtube.com/watch?v=dQw4w9WgXcQ Live 1",
    "playvideo youtube:dQw4w9WgXcQ",
    "video off",
    "playurl https://www.youtube.com/watch?v=9bZkp7q19f0 Live 2",
    "playvideo youtube:9bZkp7q19f0",
    "video off",
    "stop",
  ]);
  const into = await B.runSteps(steps, fakeRun({ live: true }));
  assert.deepEqual(B.latencies(into.events).map((l) => [l.name, l.ms]), [["live 1 picked → plays (ms)", 900], ["live 2 picked → plays (ms)", 900], ["live 1 video → first picture (ms)", 300], ["live 2 video → first picture (ms)", 300]]);
  // YouTube's bot check on the first link: the second is never asked for.
  const held = fakeRun({ live: true });
  held.send = (line) => {
    held.sent.push(line);
    if (line.startsWith("playurl")) held.say("youtube: Sign in to confirm you’re not a bot");
    else if (line === "metrics") held.say("metrics rss_mb=1.0 threads=1 handles=1 frame_ms=1.00");
  };
  await assert.rejects(B.runSteps(steps, held), /picked-1: it said "youtube: Sign in to confirm you’re not a bot"/);
  assert.equal(held.sent.filter((l) => l.startsWith("playurl") || l.startsWith("playvideo")).length, 1, "nothing more asked after the bot check");
  await assert.rejects(B.runSteps(steps, fakeRun({ live: true, refuse: "playurl" })), /picked-1: it said "! no can do"/);
});

// ---------------------------------------------------------------- live, on Windows: the driver over real files

// Acts as an e2e noobify answers the media lines (in e2e-in.txt, a line at a time, read
// from where it left off), fetching a stream from the loopback server as noobify does.
const MEDIA_CHILD = `
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
const dir = path.join(process.env.APPDATA, "noobify");
const began = Date.now();
const say = (w) => fs.appendFileSync(path.join(dir, "e2e-out.txt"), ((Date.now() - began) / 1000).toFixed(2).padStart(7) + " " + w + "\\n");
const keep = [];
let read = 0;
let playing = null;
say("ready");
setInterval(() => {
  let t = "";
  try { t = fs.readFileSync(path.join(dir, "e2e-in.txt"), "utf8"); } catch {}
  const end = t.lastIndexOf("\\n");
  if (end < read) return;
  const lines = t.slice(read, end).split("\\n").map((l) => l.trim()).filter(Boolean);
  read = end + 1;
  for (const line of lines) {
    say("> " + line);
    const [what, ...r] = line.split(" ");
    if (what === "quit") process.exit(0);
    if (what === "metrics") say("metrics rss_mb=" + (process.memoryUsage().rss / 1048576).toFixed(1) + " threads=" + (playing ? 12 : 8) + " handles=" + (playing ? 300 : 250) + " frame_ms=1.50");
    if (what === "playurl") {
      say("fetching " + r[0] + " " + Date.now());
      http.get(r[0], (res) => {
        const parts = [];
        res.on("data", (d) => parts.push(d)).on("end", () => {
          const body = Buffer.concat(parts);
          keep.push(body);
          playing = r[0];
          say("fetched " + r[0] + " " + body.length + " 7");
          say("plays own:stream " + Date.now());
        });
      }).on("error", (e) => say("! fetch " + e.message));
    }
    if (what === "seek") say("seeked " + r[0]);
    if (what === "stop") { playing = null; keep.length = 0; say("stopped"); }
  }
}, 50);
`;

test("live: stream-audio's steps over real files, its song fetched from the loopback server by another process", { ...live, timeout: 90_000 }, async () => {
  const work = tmp();
  const song = path.join(work, "bench-stream.wav");
  fs.writeFileSync(song, B.wavBytes(3, 330));
  const server = await B.startMediaServer({ "/bench-stream.wav": song });
  try {
    const script = path.join(work, "child.mjs");
    fs.writeFileSync(script, MEDIA_CHILD);
    const runDir = path.join(work, "run");
    fs.mkdirSync(path.join(runDir, "noobify"), { recursive: true });
    fs.writeFileSync(path.join(runDir, "noobify", "e2e-in.txt"), "");
    const steps = B.mediaSteps("stream-audio", { streamUrl: server.url("/bench-stream.wav") }, { baselineS: 1, activeS: 5, recoverS: 1 });
    const r = await B.runMeasurement({
      exeWin: process.execPath,
      args: [script],
      env: { APPDATA: runDir, LOCALAPPDATA: runDir },
      tempLocal: runDir,
      readyFile: path.join(runDir, "noobify", "e2e-out.txt"),
      readyPattern: /^\s*[\d.]+ ready\s*$/m,
      quitFile: path.join(runDir, "noobify", "e2e-in.txt"),
      readyTimeoutMs: 20_000,
      settleMs: 300,
      steps,
      intervalMs: 250,
      quitTimeoutMs: 5000,
      timeoutMs: 60_000,
    });
    assert.equal(r.exitedCleanly, true);
    assert.deepEqual(r.notes, []);
    const fetched = r.events.find((e) => e.name === "fetched");
    assert.match(fetched.line, new RegExp(`^fetched \\S+ ${fs.statSync(song).size} 7$`));
    assert.deepEqual(server.requests.map((q) => [q.method, q.url]), [["GET", "/bench-stream.wav"]]);
    assert.deepEqual(r.metrics.map((m) => m.label), ["baseline", "stream", "before-stop", "recovered"]);
    const { phases } = B.phaseStats(r.samples);
    for (const p of ["baseline", "stream-audio", "recovery"]) assert.ok(phases[p]?.samples >= 1, `${p}: ${Object.keys(phases)}`);
    const rec = B.recoveryOf(phases, r.metrics);
    assert.deepEqual([rec.delta.threads, rec.delta.handles, rec.peak.threads], [0, 0, 12]);
    assert.ok(B.latencies(r.events)[0].ms >= 0);
    assert.equal(r.tempDeleted, true);
  } finally {
    await server.close();
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("a step with pollMs asks again until the answer changes (a press the player takes a moment later), and times out if it never does", async () => {
  const ctx = fakeRun();
  let asked = 0;
  const send = ctx.send;
  // (As noobify: `pause` is taken by the player only by the third `status`.)
  ctx.send = (line) => (line === "status" ? (asked++, ctx.say(`status {"paused":${asked >= 3}}`)) : send(line));
  const into = await B.runSteps([{ send: "status", expect: /^status \{.*"paused":true/, pollMs: 20, timeoutMs: 2000, name: "paused" }], ctx);
  assert.equal(asked, 3);
  assert.equal(into.events[0].name, "paused");
  const never = fakeRun();
  never.send = (line) => never.say(`status {"paused":false}`);
  await assert.rejects(B.runSteps([{ send: "status", expect: /"paused":true/, pollMs: 20, timeoutMs: 200, name: "never" }], never), /never: nothing like/);
});

// ---------------------------------------------------------------- launch: no window, no NOOBIFY_*

test("launchEnv: NOOBIFY_* of any case left out, the run's own names set over the rest, a bad name refused", () => {
  const base = { Path: "C:\\x", NOOBIFY_RELAY: "https://relay", noobify_trace: "1", Noobify_Mixed: "2", AppData: "C:\\real", KEEP: "k", GONE: undefined };
  const got = B.launchEnv({ APPDATA: "C:\\run", LOCALAPPDATA: "C:\\run", N: 7 }, base);
  assert.deepEqual(got, { Path: "C:\\x", KEEP: "k", APPDATA: "C:\\run", LOCALAPPDATA: "C:\\run", N: "7" });
  assert.equal(base.NOOBIFY_RELAY, "https://relay", "the shell's own environment is left as it was");
  for (const k of ["A;B", "1A", "A=B", "", "Env:A"]) assert.throws(() => B.launchEnv({ [k]: "x" }, base), B.UsageError, JSON.stringify(k));
});

test("live: launch starts the exe itself (no PowerShell between), with no console or window, its NOOBIFY_* gone and its names set; killed cleanly", { ...live, timeout: 60_000 }, async () => {
  const work = tmp();
  const said = path.join(work, "said.json");
  const set = { BENCH_TEST_OUT: said, APPDATA: path.join(work, "run") };
  const was = { a: process.env.NOOBIFY_BENCH_PROBE, b: process.env.Noobify_Lower_Probe };
  process.env.NOOBIFY_BENCH_PROBE = "1";
  process.env.Noobify_Lower_Probe = "1";
  const startedAt = Date.now();
  let pid;
  try {
    pid = B.launch({
      exeWin: process.execPath,
      args: ["-e", `require("fs").writeFileSync(process.env.BENCH_TEST_OUT, JSON.stringify({ pid: process.pid, appdata: process.env.APPDATA, noobify: Object.keys(process.env).filter((k) => /^noobify_/i.test(k)), tty: !!process.stdout.isTTY })); setInterval(() => {}, 1000)`],
      env: set,
    });
    assert.ok(Number.isInteger(pid) && pid > 0, String(pid));
    for (let i = 0; i < 100 && !fs.existsSync(said); i++) await new Promise((r) => setTimeout(r, 100));
    const s = JSON.parse(fs.readFileSync(said, "utf8"));
    assert.equal(s.pid, pid);
    assert.equal(s.appdata, set.APPDATA);
    assert.deepEqual(s.noobify, [], "no NOOBIFY_* reaches the run");
    assert.equal(s.tty, false);
    // Its parent is this process, it has no window, and no console host was made for it.
    const seen = JSON.parse(B.psSync(`[Console]::OutputEncoding=[Text.Encoding]::UTF8
$me = Get-CimInstance Win32_Process -Filter ("ProcessId=" + ${B.psPids([pid])})
$hosts = @(Get-CimInstance Win32_Process -Filter ("ParentProcessId=" + ${B.psPids([pid])}) | Where-Object { $_.Name -eq 'conhost.exe' })
[Console]::Out.Write((ConvertTo-Json -Compress @{ parent = [int]$me.ParentProcessId; window = [int64](Get-Process -Id ${B.psPids([pid])}).MainWindowHandle; hosts = $hosts.Count }))`));
    assert.deepEqual(seen, { parent: process.pid, window: 0, hosts: 0 });
    assert.deepEqual(B.killSync([{ pid, path: process.execPath }], startedAt), { killed: [pid], left: [] });
    assert.deepEqual(B.aliveSync([pid]), []);
  } finally {
    if (pid) B.killSync([{ pid, path: process.execPath }], startedAt);
    if (was.a === undefined) delete process.env.NOOBIFY_BENCH_PROBE; else process.env.NOOBIFY_BENCH_PROBE = was.a;
    if (was.b === undefined) delete process.env.Noobify_Lower_Probe; else process.env.Noobify_Lower_Probe = was.b;
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("launch: an exe that isn't there throws, and nothing is left listening for it", { ...live }, () => {
  assert.throws(() => B.launch({ exeWin: "C:\\never\\started-bench-ram.exe" }), /no pid from starting/);
});

test("every child process bench-ram.mjs starts is started hidden", () => {
  const src = fs.readFileSync(path.join(HERE, "bench-ram.mjs"), "utf8");
  const calls = [...src.matchAll(/\b(spawn|spawnSync|execFileSync|run)\(([^;]*?)\)(?:\.|;|\n)/g)].filter((m) => /^(spawn|spawnSync|execFileSync)$/.test(m[1]) || /\["-hide_banner"/.test(m[2]));
  assert.ok(calls.length >= 8, `found ${calls.length}`);
  for (const m of calls) assert.match(m[0], /windowsHide: true/, m[0]);
  assert.doesNotMatch(src, /Start-Process(?![^\n]*-WindowStyle Hidden)[^\n]*-PassThru/, "Start-Process only ever hidden");
});
