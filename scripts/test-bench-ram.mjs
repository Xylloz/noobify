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
    hidden: true,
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
    const pid = B.launch({ exeWin: process.execPath, args: ["-e", `require("fs").writeFileSync(process.env.BENCH_TEST_OUT, process.env.BENCH_Q)`], env: { BENCH_TEST_OUT: said, BENCH_Q: value }, hidden: true });
    for (let i = 0; i < 100 && !fs.existsSync(said); i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(fs.readFileSync(said, "utf8"), value);
    assert.deepEqual(B.killSync([{ pid, path: process.execPath }], Date.now() - 60_000).left, []);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});

test("live: killSync leaves alone a process that started before the run did", { ...live, timeout: 60_000 }, async () => {
  const startedAt = Date.now();
  const pid = B.launch({ exeWin: process.execPath, args: ["-e", "setInterval(() => {}, 1000)"], hidden: true });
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
