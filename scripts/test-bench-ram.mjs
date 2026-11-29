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
    { s: 5.02, fps: 2, inRamMiB: 143, privateMiB: 201, heapsMiB: 98, heapMiB: 0, fontMiB: 1, pictures: 3, picturesMiB: 0.5, texturesMiB: 1.5, texturesMade: 9, largest: "a 1x1", loaderFilesMiB: 0, loaderDecodedMiB: 0, keptThreads: 12 },
    { s: 10, fps: 0, inRamMiB: 150, privateMiB: 205, heapsMiB: 99, heapMiB: 12 },
  ]);
});

/// A `mem` line exactly as src/mem.rs's `line` formats it (its format string, lines
/// 151-164, with main.rs's `trace` prefix `{:7.2}s  `).
const memLine = (s, { fps = 30, inRam, priv, heaps, heap = 0, font = 2.1, count = 1, pictures, made = 14, largest = "", files = 0, decoded = 0, kept = 9 }) =>
  `${s.toFixed(2).padStart(7)}s  mem fps ${fps.toFixed(0)} in RAM ${inRam.toFixed(0)} private ${priv.toFixed(0)} heaps ${heaps.toFixed(0)} heap ${heap.toFixed(0)} | textures: font ${font.toFixed(1)}, ${count} pictures ${pictures.toFixed(1)} (${made} made; largest ${largest}) | loaders: files ${files.toFixed(1)}, decoded ${decoded.toFixed(1)} | ${kept} kept threads`;

test("a mem line as src/mem.rs writes it: in RAM, private (commit), heaps and textures are each read as what they are", () => {
  const text = [
    "   0.31s  window shown",
    "  35.02s  repaints by e2e.rs:275x148 app.rs:912x2",
    memLine(35.02, { fps: 30, inRam: 187.4, priv: 912.6, heaps: 141.2, font: 2.1, count: 2, pictures: 8.3, made: 14, largest: "e2e-music-video 1920x1080=7.9 cover 256x256=0.3", files: 0.4, decoded: 1.3, kept: 9 }),
    "  35.02s  art waits: none",
    // No pictures at all: `largest` is empty, and the line still reads.
    memLine(40.02, { fps: 0, inRam: 151, priv: 905, heaps: 120, font: 2.1, count: 0, pictures: 0, made: 14, largest: "" }),
  ].join("\n");
  const [playing, idle] = B.parseTraceMem(text);
  assert.deepEqual(playing, { s: 35.02, fps: 30, inRamMiB: 187, privateMiB: 913, heapsMiB: 141, heapMiB: 0, fontMiB: 2.1, pictures: 2, picturesMiB: 8.3, texturesMiB: 2.1 + 8.3, texturesMade: 14, largest: "e2e-music-video 1920x1080=7.9 cover 256x256=0.3", loaderFilesMiB: 0.4, loaderDecodedMiB: 1.3, keptThreads: 9 });
  assert.ok(playing.inRamMiB < playing.privateMiB, "in RAM is the private working set, private all that is committed");
  assert.deepEqual([idle.s, idle.inRamMiB, idle.pictures, idle.picturesMiB, idle.largest, idle.keptThreads], [40.02, 151, 0, 0, "", 9]);
  assert.equal(B.parseTraceMem(text).length, 2, "only mem lines");
});

test("a sample has RAM (WorkingSetPrivate) beside the commit, summed over the tree; privateMiB is as it was", () => {
  const MiB = 1024 * 1024;
  const proc = (pid, { ws, priv, pws, handles, threads }) => ({ pid, ppid: 1, name: "noobify", ws: ws * MiB, priv: priv * MiB, paged: priv * MiB, pws: pws == null ? pws : pws * MiB, handles, threads });
  const s = B.toSample({ t: 1500, root: true, ms: 142, procs: [proc(10, { ws: 300, priv: 900, pws: 180, handles: 700, threads: 40 }), proc(11, { ws: 20, priv: 15, pws: 6, handles: 90, threads: 3 })] }, "soak", 1000);
  assert.deepEqual([s.privateWsMiB, s.privateMiB, s.workingSetMiB, s.pagedMiB, s.handles, s.threads, s.sampleMs, s.sinceLaunchMs], [186, 915, 320, 915, 790, 43, 142, 500]);
  assert.deepEqual(s.tree.map((p) => [p.pid, p.privateWsMiB, p.privateMiB]), [[10, 180, 900], [11, 6, 15]]);
  // A process Windows has no figure for yet (PowerShell says null) counts for nothing; with none at all it is null, not 0.
  assert.equal(B.toSample({ t: 1, procs: [proc(10, { ws: 300, priv: 900, pws: 180 }), proc(11, { ws: 20, priv: 15, pws: null })] }, "x", 0).privateWsMiB, 180);
  const old = B.toSample({ t: 1, procs: { pid: 9, ws: MiB, priv: 2 * MiB, paged: 0 } }, "x", 0);
  assert.deepEqual([old.privateWsMiB, old.handles, old.threads, old.sampleMs, old.privateMiB], [null, null, null, null, 2], "a line of the sampler as it was");
  // Stats: RAM is one of the metrics; samples without it are left out of it, not counted as 0.
  assert.deepEqual(B.METRICS, ["privateMiB", "workingSetMiB", "pagedMiB", "privateWsMiB"]);
  const mk = (t, pws) => B.toSample({ t, procs: [proc(10, { ws: 300, priv: 900, pws })] }, "soak", 0);
  const { phases } = B.phaseStats([mk(0, undefined), mk(60000, 100), mk(120000, 110), mk(180000, 120)]);
  assert.equal(phases.soak.samples, 4);
  assert.deepEqual([phases.soak.metrics.privateWsMiB.min, phases.soak.metrics.privateWsMiB.median, phases.soak.metrics.privateWsMiB.max], [100, 110, 120]);
  near(phases.soak.metrics.privateWsMiB.driftMiBPerMin, 10);
  assert.equal(phases.soak.metrics.privateMiB.median, 900);
  assert.equal(B.phaseStats([mk(0, undefined)]).phases.soak.metrics.privateWsMiB.median, null);
});

test("the sampler reads WorkingSetPrivate by pid inside its own hidden PowerShell: nothing started, nothing compiled", () => {
  const ps = B.samplerScript(4242, 500, 60000);
  assert.match(ps, /Get-CimInstance Win32_PerfRawData_PerfProc_Process[^\n]*"IDProcess=\$_"[^\n]*-Property IDProcess,WorkingSetPrivate/);
  assert.match(ps, /pws = \$pws\[\$p\.Id\]; handles = \$p\.HandleCount; threads = \$p\.Threads\.Count/);
  assert.match(ps, /priv = \$p\.PrivateMemorySize64/, "the commit is read as it was");
  assert.match(ps, /ms = \(\(& \$now\) - \$t\)/);
  assert.doesNotMatch(ps, /Start-Process|Add-Type|Start-Job|Invoke-Expression|\bcmd\b|\bcsc\b|\b\w+\.exe\b/i, "no process, window or compiler");
  assert.deepEqual(B.psArgs(ps).slice(0, 5), ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand"]);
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
  // (These two reports are of before RAM was read: its rows say so, and the rest is as it was.)
  assert.equal(lines[4], "| RAM (Task Mgr / PrivateWS) median (MiB) | — | — | — | — | — | info |");
  assert.equal(lines[5], "| RAM (Task Mgr / PrivateWS) peak (MiB) | — | — | — | — | — | info |");
  assert.equal(lines[6], "| Commit (Private) median (MiB) | 100.0 | 125.0 | +25.0 | +25.0% | ≤ +20 MiB | fail (deltaMiB 25.0 > 20) |");
  assert.equal(lines[7], "| Commit (Private) peak (MiB) | 120.0 | 120.0 | 0.0 | 0.0% | ≤ +20 MiB | pass |");
  assert.equal(lines[10], "| RAM (Task Mgr / PrivateWS) drift (MiB/min) | — | — | — | — | — | info |");
  assert.equal(lines[11], "| Commit (Private) drift (MiB/min) | 0.00 | 0.25 | +0.25 | — | ≤ 2 MiB/min | pass |");
  assert.equal(lines[12], "| Working set, shared too, drift (MiB/min) | 0.00 | 0.00 | 0.00 | — | — | info |");
  assert.equal(lines.at(-1), "**REGRESSION**: 1 failed, 0 warned.");
  // Every table row has the same 7 cells.
  for (const l of lines.slice(2, 13)) assert.equal(l.split("|").length, 9, l);
});

test("compare: RAM and commit are rows of their own; an old baseline without RAM still compares, by the keys it had", () => {
  const withRam = (r, med, max, drift = 0) => {
    r.phases["idle-soak"].metrics.privateWsMiB = { min: med - 5, median: med, p95: max - 1, max, mean: med, driftMiBPerMin: drift };
    return r;
  };
  const gates = { maxPrivateDeltaMb: 20 };
  // The commit is up 400 MiB (a driver's reserve) while the RAM is up 4: only the commit's gate fails.
  let cmp = B.compareReports(withRam(report(), 150, 160), withRam(report({ privMed: 500, privMax: 520 }), 154, 190, 0.5), { gates });
  assert.deepEqual([row(cmp, "ramMedian").baseline, row(cmp, "ramMedian").current, row(cmp, "ramMedian").deltaMiB, row(cmp, "ramMedian").status], [150, 154, 4, "info"]);
  assert.equal(row(cmp, "ramPeak").deltaMiB, 30);
  assert.equal(row(cmp, "ramDrift").current, 0.5);
  assert.deepEqual([row(cmp, "privateMedian").deltaMiB, row(cmp, "privateMedian").status], [400, "fail"]);
  const md = B.toMarkdown(cmp);
  assert.ok(md.includes("| RAM (Task Mgr / PrivateWS) median (MiB) | 150.0 | 154.0 | +4.0 | +2.7% | — | info |"), md);
  assert.ok(md.includes("| Commit (Private) median (MiB) | 100.0 | 500.0 | +400.0 | +400.0% | ≤ +20 MiB | fail (deltaMiB 400.0 > 20) |"), md);
  // A baseline of before (no privateWsMiB in it) against a run of now: the old keys' rows and gates as ever.
  cmp = B.compareReports(report(), withRam(report({ privMed: 105, privMax: 125 }), 154, 190), { gates });
  assert.equal(cmp.verdict, "PASS");
  assert.deepEqual([row(cmp, "privateMedian").deltaMiB, row(cmp, "privateMedian").status, row(cmp, "privatePeak").status], [5, "pass", "pass"]);
  assert.deepEqual([row(cmp, "ramMedian").baseline, row(cmp, "ramMedian").current, row(cmp, "ramMedian").deltaMiB], [null, 154, null]);
  assert.deepEqual(cmp.rows.map((r) => r.key).filter((k) => !k.startsWith("ram")), ["privateMedian", "privatePeak", "workingSetMedian", "workingSetPeak", "privateDrift", "workingSetDrift"], "every key there was");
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
    // RAM as Windows counts it (WorkingSetPrivate): the 64 MiB buffer is written to, so
    // it is in RAM; and the private working set is never more than the whole working set.
    const ram = phases.soak.metrics.privateWsMiB;
    assert.ok(ram.median >= 64, `RAM (private working set) median ${ram.median} MiB holds the 64 MiB buffer`);
    assert.ok(ram.median <= phases.soak.metrics.workingSetMiB.max, `RAM ${ram.median} within the working set ${phases.soak.metrics.workingSetMiB.max}`);
    const soak = r.samples.filter((x) => x.phase === "soak" && x.procs > 0);
    assert.ok(soak.filter((x) => x.privateWsMiB != null).length >= soak.length - 1, "RAM is read at every sample (but maybe the first of a new process)");
    assert.ok(soak.every((x) => x.handles > 0 && x.threads > 0), "handles and threads too");
    // What a sample costs: well under one a second (they are asked for every 250 ms here).
    const took = B.median(soak.map((x) => x.sampleMs));
    console.error(`[test] a sample took ${took} ms (median of ${soak.length}; most ${Math.max(...soak.map((x) => x.sampleMs))} ms)`);
    assert.ok(took > 0 && took < 1000, `a sample took ${took} ms`);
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
  // (privateWsMiB: RAM, null here as these phases are of before it was read.)
  assert.deepEqual(clean.delta, { privateMiB: 0, rssMb: 0, threads: 0, handles: 0, privateWsMiB: null });
  assert.deepEqual([clean.peak.threads, clean.peak.handles, clean.peak.frameMs, clean.peak.rssMb], [35, 450, 8.5, 300]);
  assert.deepEqual(B.recoveryVerdict(clean, {}), { status: "info", why: [] });
  assert.equal(B.recoveryVerdict(clean, { maxRecoveryMb: 5, maxThreadLeak: 0, maxHandleLeak: 0 }).status, "pass");
  const leaky = await run(3);
  assert.deepEqual(leaky.delta, { privateMiB: 12, rssMb: 0, threads: 3, handles: 30, privateWsMiB: null });
  // With RAM read: its own difference, beside the commit's, neither standing in for the other.
  const both = B.recoveryOf({ baseline: { metrics: { privateMiB: { median: 900 }, privateWsMiB: { median: 150 } } }, recovery: { metrics: { privateMiB: { median: 1300 }, privateWsMiB: { median: 153 } } } }, []);
  assert.deepEqual([both.delta.privateMiB, both.delta.privateWsMiB, both.privateWsBaselineMiB, both.privateWsRecoveredMiB, both.privateBaselineMiB], [400, 3, 150, 153, 900]);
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
function mediaReport(name, { recoverBy = 0, leak = 0, active = 260, ram = true } = {}) {
  const main = name === "idle" ? "idle-soak" : name;
  const samples = [];
  for (const [phase, v] of [["startup", 150], ["baseline", 180], [main, active], ["stop", 220], ["recovery", 180 + recoverBy]]) for (let i = 0; i < 12; i++) samples.push({ t: samples.length * 500, phase, procs: 1, privateMiB: v, workingSetMiB: v + 40, pagedMiB: v, ...(ram ? { privateWsMiB: v / 2 } : {}), tree: [] });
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
    // RAM and the commit, each under its own name, RAM first.
    assert.ok(md.includes("| Scenario | Startup (s) | RAM (Task Mgr / PrivateWS) median (MiB) | RAM (Task Mgr / PrivateWS) peak (MiB) | After stop Δ RAM (Task Mgr / PrivateWS) (MiB) | Commit (Private) median (MiB) | Commit (Private) peak (MiB) | After stop Δ Commit (Private) (MiB) | Threads before → peak → after | Handles before → peak → after | frame_ms peak | vs baseline (commit) | Result |"), md);
    assert.ok(md.includes("| music-video | 2.5 | 130.0 | 130.0 | 0.0 | 260.0 | 260.0 | 0.0 | 30 → 36 → 30 | 400 → 460 → 400 | 9.50 | — | PASS |"), md);
    const table = md.split("\n").filter((l) => l.startsWith("|"));
    assert.equal(table.length, 7);
    for (const l of table) assert.equal(l.split("|").length, 15, l);
    assert.match(md, /\*\*PASS\*\*: 5 of 5 passed/);
    assert.match(md, /RAM \(Task Mgr \/ PrivateWS\): the private working set.*Commit \(Private\): all it has committed/);
    const j = JSON.parse(fs.readFileSync(path.join(dir, "out", "summary.json"), "utf8"));
    assert.equal(j.rows.length, 5);
    const mv = j.rows.find((r) => r.scenario === "music-video");
    // The keys a summary.json had are all there with what they held; RAM's are new beside them.
    assert.deepEqual([mv.privateMedianMiB, mv.privatePeakMiB, mv.recoveryPrivateMiB, mv.startupS, mv.recovery, mv.result], [260, 260, 0, 2.5, "info", "PASS"]);
    assert.deepEqual([mv.ramMedianMiB, mv.ramPeakMiB, mv.recoveryRamMiB, mv.cycles], [130, 130, 0, null]);
    // A report of before RAM was read makes a row all the same, RAM shown as not there.
    const oldRow = B.matrixRow("music-video", mediaReport("music-video", { ram: false }));
    assert.deepEqual([oldRow.privateMedianMiB, oldRow.ramMedianMiB, oldRow.recoveryRamMiB, oldRow.result], [260, null, null, "PASS"]);
    assert.ok(B.matrixMarkdown([oldRow]).includes("| music-video | 2.5 | — | — | — | 260.0 | 260.0 | 0.0 |"));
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
  assert.deepEqual(one.plan.args, ["--net", "--net-budget", "10", "--no-home-fetch"]);
  assert.deepEqual(one.liveLinks, [{ url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ", id: "dQw4w9WgXcQ" }], "noobify is given the plain link, nothing else of what was passed");
  const two = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--live-stream", "https://youtu.be/dQw4w9WgXcQ", "--live-stream", "https://www.youtube.com/watch?v=9bZkp7q19f0", "--live-mv", "--live-budget", "6"]);
  assert.deepEqual([two.liveLinks.length, two.liveMv, two.plan.args], [2, true, ["--net", "--net-budget", "6", "--no-home-fetch"]]);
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

// ---------------------------------------------------------------- live runs: Home, requests, why one failed

test("--no-home-fetch goes to a --live-stream run only: never to a sealed one, of measure or of matrix", () => {
  const liveRunOf = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--live-stream", "https://youtu.be/dQw4w9WgXcQ", "--live-budget", "10"]);
  assert.deepEqual(liveRunOf.plan.args, ["--net", "--net-budget", "10", "--no-home-fetch"]);
  assert.equal(liveRunOf.plan.args.filter((a) => a === "--no-home-fetch").length, 1);
  // (noobify takes the switch only beside --offscreen, which every run is started with: src/args.rs.)
  const sealed = ["idle", ...B.MEDIA, "mv-cycles", "soak", "soak-pages", "soak-songs", ...B.PAGES.map((p) => `page:${p}`)];
  for (const name of sealed) {
    const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--scenario", name]);
    assert.deepEqual(o.plan.args.filter((a) => a === "--no-home-fetch" || a === "--net"), [], `${name} is sealed, and its Home is as it was`);
  }
  assert.ok(!B.parseMeasure(["--exe", "n.exe", "--out", "r.json"]).plan.args.includes("--no-home-fetch"), "the default run");
  for (const name of B.MATRIX_SCENARIOS) assert.ok(!B.scenario(name).args.includes("--no-home-fetch"), `matrix's ${name}`);
});

/// trace.log lines as src/main.rs's `trace` writes them (`{:7.2}s  {}`).
const traceLines = (...said) => said.map((w, i) => `${(1 + i * 0.25).toFixed(2).padStart(7)}s  ${w}`).join("\r\n") + "\r\n";

test("requests are counted from trace.log's own lines: wanted, asked, sealed, the budget spent, refusals, noobify's own count", () => {
  // A live run whose budget of 3 was spent: 5 came to YouTube's gate, 3 were let through.
  const live = traceLines(
    "window shown",
    "limits: wanted YouTube e2e.play",
    "limits: asking YouTube",
    "limits: wanted YouTube e2e.play (check)",
    "limits: asking YouTube",
    "limits: wanted Deezer other.cover",
    "limits: asking Deezer",
    "limits: wanted YouTube e2e.play",
    "limits: asking YouTube",
    "limits: wanted YouTube home.cover",
    "limits: this run's budget of 3 requests of YouTube is spent (--net-budget): refused from here",
    "limits: wanted YouTube home.cover",
    "limits: YouTube refused noobify (Bot); asked again in 30 min (hold 1)",
    "limits: wanted Last.fm other.similar",
    "youtube asks: 1 last hour (search 1), 1 last 10 min",
    "mem fps 2 in RAM 143 private 201 heaps 98 heap 0 | textures: font 1.0, 3 pictures 0.5 (9 made; largest a 1x1) | loaders: files 0.0, decoded 0.0 | 12 kept threads",
    "youtube asks: 3 last hour (player 2, search 1), 3 last 10 min",
  );
  const r = B.parseTraceRequests(live);
  assert.deepEqual(r.youtube, { wanted: 5, asked: 3, sealed: 0, budget: 3, refusals: 1, byLabel: { "e2e.play": 2, "e2e.play (check)": 1, "home.cover": 2 } });
  assert.equal(r.youtube, r.services.YouTube);
  assert.deepEqual(r.services.Deezer, { wanted: 1, asked: 1, sealed: 0, budget: null, refusals: 0, byLabel: { "other.cover": 1 } });
  assert.deepEqual([r.services["Last.fm"].wanted, r.services["Last.fm"].asked], [1, 0]);
  assert.deepEqual(r.youtubeAsks, { lastHour: 3, last10Min: 3, kinds: { player: 2, search: 1 } }, "the last such line");
  assert.equal(B.requestsSaid(r), "YouTube: 3 asked (5 wanted, its budget of 3 spent, refused 1 times); Deezer: 1 asked (1 wanted); noobify's own count of YouTube: 3 in the hour");
  // A sealed run: what it would have asked is counted, and nothing was.
  const sealed = B.parseTraceRequests(traceLines("limits: wanted YouTube home.rows", "limits: sealed, not asking YouTube", "limits: wanted YouTube home.cover", "limits: sealed, not asking YouTube", "youtube asks: 0 last hour (), 0 last 10 min"));
  assert.deepEqual([sealed.youtube.wanted, sealed.youtube.asked, sealed.youtube.sealed, sealed.youtube.budget], [2, 0, 2, null]);
  assert.deepEqual(sealed.youtubeAsks, { lastHour: 0, last10Min: 0, kinds: {} });
  assert.equal(B.requestsSaid(sealed), "YouTube: 0 asked (2 wanted, 2 not asked, sealed); noobify's own count of YouTube: 0 in the hour");
  // Nothing about YouTube at all: zeros, not a missing key. Lines that only look alike count for nothing.
  const none = B.parseTraceRequests(traceLines("window shown", "limits: the listener asked to check YouTube now", "limits: YouTube answers again", "kin: limits: asking YouTube twice", "limits: asking YouTube now"));
  assert.deepEqual(none, { services: {}, youtube: { wanted: 0, asked: 0, sealed: 0, budget: null, refusals: 0, byLabel: {} }, youtubeAsks: null });
  assert.deepEqual(B.parseTraceRequests("").youtube.asked, 0);
  // In the report: under `requests`, as given; null when there was no trace.log.
  const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--live-stream", "https://youtu.be/dQw4w9WgXcQ"]);
  const result = { samples: [], readyMs: 1, firstSampleMs: 1, exitedCleanly: true, forced: [], leftAlive: [], tempDeleted: true, errorLines: [], metrics: [], events: [], notes: [] };
  const rep = B.buildReport({ o, target: {}, args: ["--offscreen", "--trace", ...o.plan.args], result, requests: r });
  assert.deepEqual([rep.requests.youtube.asked, rep.requests.youtube.wanted, rep.requests.youtube.budget, rep.run.net, rep.run.args.includes("--no-home-fetch")], [3, 5, 3, true, true]);
  assert.equal(B.buildReport({ o, target: {}, args: ["--offscreen", "--trace"], result }).requests, null);
});

test("why a run failed: trace.log's last lines about limits, YouTube and errors, repeats folded, never more than 20, long ones cut", () => {
  const text = traceLines(
    "window shown",
    "limits: wanted YouTube e2e.play",
    "limits: asking YouTube",
    "page loader started",
    ...Array(300).fill("limits: wanted YouTube home.cover"),
    "limits: this run's budget of 10 requests of YouTube is spent (--net-budget): refused from here",
    "mem fps 2 in RAM 143 private 201 heaps 98 heap 0",
    "play: youtube:dQw4w9WgXcQ could not be fetched: " + "x".repeat(400),
    "stream error: connection reset",
    "decode failed",
    "youtube asks: 10 last hour (player 10), 10 last 10 min",
  );
  const tail = B.traceTail(text);
  assert.deepEqual(tail.map((l) => l.replace(/^[\d.]+s\s+/, "").slice(0, 60)), [
    "limits: wanted YouTube e2e.play",
    "limits: asking YouTube",
    "limits: wanted YouTube home.cover (×300, first here)",
    "limits: this run's budget of 10 requests of YouTube is spent",
    "play: youtube:dQw4w9WgXcQ could not be fetched: xxxxxxxxxxxx",
    "stream error: connection reset",
    "decode failed",
    "youtube asks: 10 last hour (player 10), 10 last 10 min",
  ]);
  assert.ok(tail[2].startsWith("2.00s"), "when it was first said");
  assert.ok(tail[4].endsWith("…") && tail[4].length === 241, `cut at 240: ${tail[4].length}`);
  assert.ok(!tail.some((l) => /window shown|page loader|mem fps/.test(l)), "nothing else");
  // Never more than asked for, and the last ones: 50 different lines give the last 20.
  const many = B.traceTail(traceLines(...Array.from({ length: 50 }, (_, i) => `limits: wanted YouTube label-${i}`)));
  assert.equal(many.length, 20);
  assert.match(many[0], /label-30$/);
  assert.match(many[19], /label-49$/);
  assert.equal(B.traceTail(text, { max: 3 }).length, 3);
  assert.deepEqual([B.traceTail(""), B.traceTail(traceLines("window shown"))], [[], []]);
});

test("live: a step that times out says what trace.log held, before the profile it is in is deleted", { ...live, timeout: 90_000 }, async () => {
  const said = [];
  const { work, runDir, opts } = liveRun("polite", { steps: [{ send: "playurl x", expect: /^plays /, timeoutMs: 700, name: "plays-live-1" }], log: (...w) => said.push(w.join(" ")) });
  const traceFile = path.join(runDir, "noobify", "trace.log");
  fs.writeFileSync(traceFile, traceLines("window shown", ...Array(40).fill("limits: wanted YouTube home.cover"), "limits: asking YouTube", "limits: this run's budget of 1 requests of YouTube is spent (--net-budget): refused from here", "limits: wanted YouTube e2e.play"));
  try {
    const err = await B.runMeasurement({ ...opts, traceFile }).then(() => null, (e) => e);
    assert.match(err?.message ?? "", /^plays-live-1: nothing like/);
    assert.equal(fs.existsSync(runDir), false, "the profile is gone all the same");
    assert.deepEqual(err.traceTail.map((l) => l.replace(/^[\d.]+s\s+/, "")), ["limits: wanted YouTube home.cover (×40, first here)", "limits: asking YouTube", "limits: this run's budget of 1 requests of YouTube is spent (--net-budget): refused from here", "limits: wanted YouTube e2e.play"]);
    assert.deepEqual([err.requests.youtube.wanted, err.requests.youtube.asked, err.requests.youtube.budget], [41, 1, 1]);
    const at = said.findIndex((l) => /^trace\.log, the last 4 lines about limits, YouTube and errors:$/.test(l));
    assert.ok(at > 0, said.join("\n"));
    assert.match(said[at - 2], /^it failed: plays-live-1: nothing like/);
    assert.equal(said[at - 1], "requests by trace.log: YouTube: 1 asked (41 wanted, its budget of 1 spent)");
    assert.match(said[at + 3], /^  [\d.]+s  limits: this run's budget of 1 requests of YouTube is spent/);
    assert.ok(said.length < 40, `the log is not flooded: ${said.length} lines`);
    // Without a trace.log the failure is the same, and says there was none.
    const again = liveRun("polite", { steps: [{ send: "playurl x", expect: /^plays /, timeoutMs: 500, name: "plays-live-1" }], log: (...w) => said.push(w.join(" ")) });
    try {
      await assert.rejects(B.runMeasurement({ ...again.opts, traceFile: path.join(again.runDir, "noobify", "trace.log") }), /^Error: plays-live-1: nothing like/);
      assert.equal(said.at(-1), "no trace.log to read");
    } finally {
      fs.rmSync(again.work, { recursive: true, force: true });
    }
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------- mv-cycles

test("plateau or leak: the first cycle's cost is told from what each later cycle adds", () => {
  // A one-time plateau: the first video costs 40 MiB, the four after it nothing to speak of.
  let p = B.plateauOrLeak(150, [190, 191, 190.5, 192, 191], 5);
  assert.deepEqual(p.deltas, [40, 1, -0.5, 1.5, -1]);
  assert.deepEqual([p.firstDelta, p.slope, p.perCycle, p.verdict], [40, 1, 0.25, "plateau"]);
  // A per-cycle leak: the same first cost, then 12 MiB more at every cycle.
  p = B.plateauOrLeak(150, [190, 202, 214, 226, 238], 5);
  assert.deepEqual(p.deltas, [40, 12, 12, 12, 12]);
  assert.deepEqual([p.firstDelta, p.slope, p.perCycle, p.verdict], [40, 48, 12, "leak"]);
  // The two have the same first cycle: only cycle 5 − cycle 1 tells them apart.
  assert.equal(B.plateauOrLeak(150, [190, 190, 190, 190, 190], 5).firstDelta, B.plateauOrLeak(150, [190, 202, 214, 226, 238], 5).firstDelta);
  // A small leak under the tolerance at each cycle is still one over five cycles (2 × 4 = 8 > 5).
  assert.equal(B.plateauOrLeak(150, [190, 192, 194, 196, 198], 5).verdict, "leak");
  // All given back: flat. At the tolerance exactly: still within it.
  assert.deepEqual([B.plateauOrLeak(150, [151, 150, 152, 150, 151], 5).verdict, B.plateauOrLeak(150, [150, 150, 150, 150, 155], 5).verdict], ["flat", "flat"]);
  // Up over the tolerance, but not at every cycle (one step, or noise): not called a leak.
  p = B.plateauOrLeak(150, [190, 190, 210, 209, 210], 5);
  assert.deepEqual([p.slope, p.verdict], [20, "grew"]);
  assert.equal(B.plateauOrLeak(150, [190, 180, 170, 160, 150], 5).verdict, "shrinking");
  // Counts (handles): whole numbers, their own tolerance.
  assert.deepEqual([B.plateauOrLeak(400, [420, 421, 420, 422, 420], 8).verdict, B.plateauOrLeak(400, [420, 440, 460, 480, 500], 8).verdict], ["plateau", "leak"]);
  // Not measured: one cycle only, or a cycle without the figure.
  assert.equal(B.plateauOrLeak(150, [190], 5).verdict, "n/a");
  p = B.plateauOrLeak(150, [190, null, 190, 190, 190], 5);
  assert.deepEqual([p.verdict, p.slope, p.deltas], ["n/a", null, [40, null, null, 0, 0]]);
  assert.equal(B.plateauOrLeak(null, [190, 190, 190], 5).verdict, "flat", "no baseline: the first cycle's cost is unknown, the slope is not");
});

/// An mv-cycles run against the fake: its steps run, then a report built from samples
/// as the sampler would give them. `leakMiB` more RAM and commit, and `leakHandles`
/// more handles, are kept at every cycle; the first video costs 40 MiB of RAM and 400
/// of commit once (a driver's reserve), whatever the cycle.
async function cycleRun({ leakMiB = 0, leakHandles = 0, cycles = 5, pictures = 150, args = [] } = {}) {
  const ctx = fakeRun();
  let plays = 0;
  let traceText = "";
  let t = 0;
  let extraHandles = 0;
  const send = ctx.send;
  ctx.send = (line) => {
    if (line.startsWith("playvideo ")) plays++;
    if (line === "video off") {
      ctx.sent.push(line);
      ctx.say(`> ${line}`);
      extraHandles = plays * leakHandles;
      return ctx.say(`video off ${pictures}`);
    }
    if (line === "metrics") {
      ctx.sent.push(line);
      return ctx.say(`metrics rss_mb=200.0 threads=30 handles=${400 + (plays ? 20 : 0) + extraHandles} frame_ms=2.25`);
    }
    send(line);
  };
  const ram = () => 150 + (plays ? 40 : 0) + plays * leakMiB;
  const commit = () => 500 + (plays ? 400 : 0) + plays * leakMiB;
  // (noobify writes a mem line every 5 s: here, one more each time the log is read.)
  ctx.trace = () => (traceText += memLine((t += 5), { inRam: ram(), priv: commit(), heaps: 100 + plays * leakMiB, font: 2, count: plays ? 1 : 0, pictures: plays ? 0.5 : 0, made: 10 + plays }) + "\n");
  const samples = [];
  ctx.setPhase = (n) => {
    ctx.phases.push(n);
    const playing = n.startsWith("play-");
    for (let i = 0; i < 4; i++) samples.push({ t: samples.length * 500, phase: n, procs: 1, privateMiB: commit() + (playing ? 60 : 0), workingSetMiB: ram() + 80, pagedMiB: commit(), privateWsMiB: ram() + (playing ? 90 : 0), handles: 400, threads: 30, sampleMs: 140, tree: [] });
  };
  const o = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--scenario", "mv-cycles", "--cycles", String(cycles), ...args]);
  const into = await B.runSteps(B.stepsFor(o, M), ctx);
  const r = B.buildReport({ o, target: { gitSha: "abcdef0123456789" }, args: ["--offscreen", "--trace", ...o.plan.args], result: { samples, readyMs: 2000, firstSampleMs: 700, exitedCleanly: true, forced: [], leftAlive: [], tempDeleted: true, errorLines: [], ...into } });
  return { ctx, o, into, r };
}

test("mv-cycles: one sealed noobify, a baseline, then 5 times play → video off → settle → snapshot", async () => {
  const { ctx, o, into, r } = await cycleRun();
  assert.deepEqual(o.plan, { args: [], phase: "settled-5", media: true, video: true, stream: false, cycles: 5 });
  assert.deepEqual([o.cycles, o.cyclePlayS, o.cycleSettleS, o.cycleToleranceMb], [5, 5, 5, 5]);
  assert.ok(!o.plan.args.includes("--net") && !ctx.sent.some((l) => /youtube|https?:/.test(l)), "sealed: nothing asked of YouTube, no link at all");
  // One process: nothing in the steps starts or stops noobify, and the same video file each time.
  assert.equal(ctx.sent.filter((l) => l === `playvideo 1920x1080@30 ${M.video}`).length, 5);
  assert.equal(ctx.sent.filter((l) => l === "video off").length, 5);
  assert.ok(!ctx.sent.some((l) => /^(quit|playfiles|playurl|stop)\b/.test(l)), "no song under it: the baseline is noobify idle");
  const want = ["baseline"];
  for (let n = 1; n <= 5; n++) want.push(`play-${n}`, `settle-${n}`, `settled-${n}`);
  assert.deepEqual(ctx.phases, [...want, "recovery"]);
  // In each cycle: started, a picture shown, played, let go, settled, then measured; in that order.
  const steps = B.stepsFor(o, M);
  const at = (f) => steps.findIndex(f);
  const [shows, played, off, settle, measured, mem] = [at((s) => s.name === "video-shows-3"), at((s) => s.metrics === "play-3"), at((s) => s.name === "video-off-3"), at((s) => s.phase === "settle-3"), at((s) => s.metrics === "settled-3"), at((s) => s.traceMem === "settled-3")];
  assert.ok(shows < played && played < off && off < settle && settle < measured && measured < mem, [shows, played, off, settle, measured, mem].join());
  assert.equal(steps[shows].optional, undefined, "a video that shows no picture fails the run");
  assert.deepEqual([steps[shows + 1], steps[settle + 1]], [{ hold: 5000 }, { hold: 5000 }], "5 s played, 5 s settled");
  assert.deepEqual(B.mvCycleSteps(M, D, { cycles: 2, playS: 3, settleS: 7 }).filter((s) => s.hold != null).map((s) => s.hold), [1000, 3000, 7000, 2000, 3000, 7000, 2000, 1000]);
  // What was kept: metrics and a mem line for the baseline and each cycle.
  assert.deepEqual(into.metrics.map((m) => m.label).filter((l) => !l.startsWith("play-")), ["baseline", "settled-1", "settled-2", "settled-3", "settled-4", "settled-5", "recovered"]);
  assert.deepEqual(into.traceMem.map((m) => [m.label, m.phase]), [["baseline", "baseline"], ...[1, 2, 3, 4, 5].map((n) => [`settled-${n}`, `settled-${n}`])]);
  assert.deepEqual(into.notes, []);
  assert.deepEqual([r.run.scenario, r.run.mainPhase, r.run.cycles, r.run.net, r.run.args], ["mv-cycles", "settled-5", 5, false, ["--offscreen", "--trace"]]);
  assert.deepEqual(r.run.samplerMs, { median: 140, p95: 140, max: 140 });
  assert.equal(r.video.length, 5, "each cycle's video as status said it");
  // --cycles and the waits can be set; fewer than 2 cycles can't tell anything.
  const three = B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--scenario", "mv-cycles", "--cycles", "3", "--cycle-play-s", "8", "--cycle-settle-s", "6", "--cycle-tolerance-mb", "2"]);
  assert.deepEqual([three.plan.phase, three.plan.cycles, three.cyclePlayS, three.cycleSettleS, three.cycleToleranceMb], ["settled-3", 3, 8, 6, 2]);
  assert.ok(three.timeoutS >= 5 + 3 * (8 + 6 + 10) + 10, `time for it all: ${three.timeoutS}`);
  assert.throws(() => B.parseMeasure(["--exe", "n.exe", "--out", "r.json", "--scenario", "mv-cycles", "--cycles", "1"]), /--cycles wants a number \(whole\) ≥ 2/);
  // No trace.log (or no new line in time) is noted, and the run goes on.
  const quiet = fakeRun();
  const q = await B.runSteps([{ phase: "baseline" }, { traceMem: "baseline", timeoutMs: 30 }], quiet);
  assert.deepEqual([q.traceMem, q.notes], [[], ['no mem line in trace.log for "baseline"']]);
});

test("mv-cycles: snapshots, per-cycle deltas and cycle 5 − cycle 1 tell a one-time plateau from a per-cycle leak", async () => {
  const plateau = (await cycleRun()).r.cycles;
  assert.deepEqual([plateau.cycles, plateau.toleranceMiB, plateau.judgedBy, plateau.verdict, plateau.notPlayed], [5, 5, "privateWsMiB", "plateau", []]);
  assert.deepEqual(plateau.baseline, { label: "baseline", cycle: 0, privateWsMiB: 150, privateMiB: 500, workingSetMiB: 230, handles: 400, threads: 30, rssMb: 200, trace: { s: 10, inRamMiB: 150, privateMiB: 500, heapsMiB: 100, texturesMiB: 2, fontMiB: 2, pictures: 0, picturesMiB: 0, texturesMade: 10 }, picturesShown: null });
  assert.deepEqual(plateau.snapshots.map((s) => [s.label, s.cycle, s.privateWsMiB, s.privateMiB, s.handles, s.trace.inRamMiB, s.trace.heapsMiB, s.trace.texturesMiB, s.picturesShown]), [1, 2, 3, 4, 5].map((n) => [`settled-${n}`, n, 190, 900, 420, 190, 100, 2.5, 150]));
  // RAM: +40 once. Commit: +400 once (a reserve, not RAM). Neither grows after: a plateau, each by its own figure.
  const fig = (c, k) => [c.figures[k].firstDelta, c.figures[k].slope, c.figures[k].perCycle, c.figures[k].verdict];
  assert.deepEqual(fig(plateau, "privateWsMiB"), [40, 0, 0, "plateau"]);
  assert.deepEqual(fig(plateau, "privateMiB"), [400, 0, 0, "plateau"]);
  assert.deepEqual(plateau.figures.privateWsMiB.deltas, [40, 0, 0, 0, 0]);
  assert.deepEqual(fig(plateau, "handles"), [20, 0, 0, "plateau"]);
  assert.deepEqual(fig(plateau, "threads"), [0, 0, 0, "flat"]);
  assert.deepEqual(fig(plateau, "traceInRamMiB"), [40, 0, 0, "plateau"]);
  assert.deepEqual(fig(plateau, "traceHeapsMiB"), [0, 0, 0, "flat"]);
  assert.deepEqual(fig(plateau, "traceTexturesMiB"), [0.5, 0, 0, "flat"]);
  assert.deepEqual(Object.keys(plateau.figures), B.CYCLE_FIGURES.map((f) => f.key));

  // 12 MiB and 10 handles kept at every cycle: the same first cycle, another verdict.
  const leak = (await cycleRun({ leakMiB: 12, leakHandles: 10 })).r.cycles;
  assert.equal(leak.verdict, "leak");
  assert.deepEqual(leak.snapshots.map((s) => s.privateWsMiB), [202, 214, 226, 238, 250]);
  assert.deepEqual(fig(leak, "privateWsMiB"), [52, 48, 12, "leak"]);
  assert.deepEqual(leak.figures.privateWsMiB.deltas, [52, 12, 12, 12, 12]);
  assert.deepEqual(fig(leak, "privateMiB"), [412, 48, 12, "leak"]);
  assert.deepEqual(fig(leak, "handles"), [30, 40, 10, "leak"]);
  assert.deepEqual(fig(leak, "traceHeapsMiB"), [12, 48, 12, "leak"]);
  // A leak under the tolerance over the whole run is within it; a tighter tolerance finds it.
  assert.equal((await cycleRun({ leakMiB: 1 })).r.cycles.verdict, "plateau");
  assert.equal((await cycleRun({ leakMiB: 1, args: ["--cycle-tolerance-mb", "2"] })).r.cycles.verdict, "leak");
  // A video that showed no pictures measured nothing: said, not passed off as a plateau.
  const none = (await cycleRun({ pictures: 0 })).r.cycles;
  assert.deepEqual([none.verdict, none.notPlayed, none.snapshots[0].picturesShown], ["invalid", [1, 2, 3, 4, 5], 0]);
  // RAM not read (an old Windows): judged by the commit, and it says so.
  const noRam = B.cyclesOf({ phases: Object.fromEntries(["baseline", "settled-1", "settled-2"].map((p, i) => [p, { metrics: { privateMiB: { median: 500 + (i ? 400 : 0) } } }])), events: [1, 2].map((n) => ({ name: `video-off-${n}`, line: "video off 90" })), cycles: 2 });
  assert.deepEqual([noRam.judgedBy, noRam.verdict, noRam.figures.privateWsMiB.verdict, noRam.figures.handles.verdict], ["privateMiB", "plateau", "n/a", "n/a"]);
  // Other scenarios have no cycles.
  assert.equal(mediaReport("music-video").cycles, null);
});

test("mv-cycles: its table names RAM and commit apart, and says plateau or leak in words", async () => {
  const { r } = await cycleRun();
  const md = B.cyclesMarkdown(r.cycles, { label: "beta.18", sha: r.target.gitSha });
  const lines = md.split("\n");
  assert.equal(lines[0], "### noobify music video cycles: beta.18 @ abcdef012 (5 × play → video off → settle, one noobify, sealed)");
  assert.equal(lines[2], "| Snapshot | RAM (Task Mgr / PrivateWS) MiB | Δ | Commit (Private) MiB | Δ | Handles | Δ | Threads | noobify's own: in RAM | heaps | textures | Pictures shown |");
  assert.equal(lines[4], "| baseline (idle) | 150.0 | — | 500.0 | — | 400 | — | 30 | 150 | 100 | 2.0 | — |");
  assert.equal(lines[5], "| after cycle 1 | 190.0 | +40.0 | 900.0 | +400.0 | 420 | +20 | 30 | 190 | 100 | 2.5 | 150 |");
  assert.equal(lines[9], "| after cycle 5 | 190.0 | 0.0 | 900.0 | 0.0 | 420 | 0 | 30 | 190 | 100 | 2.5 | 150 |");
  for (const l of lines.slice(2, 10)) assert.equal(l.split("|").length, 14, l);
  assert.equal(lines[11], "| Figure | First cycle − baseline (one-time) | Cycle 5 − cycle 1 (slope) | Per cycle | Tolerance | Verdict |");
  assert.equal(lines[13], "| RAM (Task Mgr / PrivateWS) MiB | +40.0 | 0.0 | 0.00 | ±5 | plateau |");
  assert.equal(lines[14], "| Commit (Private) MiB | +400.0 | 0.0 | 0.00 | ±5 | plateau |");
  assert.equal(lines[15], "| Handles | +20 | 0 | 0.00 | ±8 | plateau |");
  assert.equal(lines.at(-1), "**PLATEAU** by RAM (Task Mgr / PrivateWS): a one-time plateau: the first video costs it once, later cycles add nothing beyond the tolerance.");
  const leak = B.cyclesMarkdown((await cycleRun({ leakMiB: 12 })).r.cycles);
  assert.ok(leak.includes("| RAM (Task Mgr / PrivateWS) MiB | +52.0 | +48.0 | +12.00 | ±5 | leak |"), leak);
  assert.match(leak, /\*\*LEAK\*\* by RAM \(Task Mgr \/ PrivateWS\): a per-cycle leak: every cycle after the first kept more\.$/);
  assert.match(B.cyclesMarkdown((await cycleRun({ pictures: 1 })).r.cycles), /\*\*INVALID\*\*.*no pictures were shown in cycle 1, 2, 3, 4, 5\.$/);
});

test("mv-cycles runs by itself or when matrix is told to; matrix's own five are as they were; --bin and no mode", async () => {
  assert.deepEqual(B.TIER_A, ["idle", "local-media", "stream-audio", "music-video", "mixed-soak"]);
  assert.deepEqual(B.parseMatrix(["--exe", "n.exe", "--out-dir", "o"]).scenarios, B.TIER_A, "not in the default matrix");
  assert.deepEqual(B.parseMatrix(["--bin", "n.exe", "--out-dir", "o", "--scenarios", "idle,mv-cycles", "--cycles", "3"]).scenarios, ["idle", "mv-cycles"]);
  assert.throws(() => B.parseMatrix(["--exe", "n.exe", "--out-dir", "o", "--scenarios", "live-stream"]), /Tier A only/);
  // --bin is --exe; both at once is refused.
  assert.equal(B.parseMeasure(["--bin", "b.exe", "--out", "r.json", "--scenario", "mv-cycles"]).exe, "b.exe");
  assert.throws(() => B.parseMeasure(["--bin", "b.exe", "--exe", "c.exe", "--out", "r.json"]), /same switch/);
  // With no mode it is measure (here it stops at the exe that isn't there: exit 2, nothing started).
  const c = capture();
  assert.equal(await B.cli(["--scenario", "mv-cycles", "--bin", path.join(os.tmpdir(), "no-such-noobify.exe"), "--out", path.join(os.tmpdir(), "never.json")], c.io), 2);
  if (B.canRunWindows) assert.match(c.err.join("\n"), /no exe at .*no-such-noobify\.exe/);
  const h = capture();
  assert.equal(await B.cli(["--help"], h.io), 0);
  assert.match(h.out.join("\n"), /--scenario mv-cycles --bin/);
  assert.match(h.out.join("\n"), /matrix runs it only when --scenarios names it/);
  assert.match(h.out.join("\n"), /RAM \(Task Mgr \/ PrivateWS\): the private working set[\s\S]*Commit \(Private\): all it has committed/);
  // In a matrix: one noobify for it, the video made, its own table beside summary.md.
  const dir = tmp();
  try {
    const o = B.parseMatrix(["--exe", "n.exe", "--out-dir", path.join(dir, "out"), "--scenarios", "idle,mv-cycles"]);
    const seen = [];
    let made = null;
    const io = capture();
    const code = await B.runMatrix(o, io.io, {
      mediaDir: path.join(dir, "media"),
      ffmpegFn: () => "ffmpeg",
      makeMediaFn: (d, opts) => ((made = opts), { files: {}, win: { songA: "A", songB: "B", video: "V", stream: "S" } }),
      measureFn: async (mo) => (seen.push(mo), mo.scenario === "idle" ? mediaReport("idle") : (await cycleRun({ leakMiB: 12 })).r),
    });
    assert.equal(code, 0, "a leak is said, it is not a gate");
    assert.deepEqual(seen.map((m) => [m.scenario, m.plan.phase, m.media != null]), [["idle", "idle-soak", false], ["mv-cycles", "settled-5", true]]);
    assert.equal(made.video, true);
    assert.ok(seen[1].timeoutS >= 5 + 5 * 20 + 10, `time for five cycles: ${seen[1].timeoutS}`);
    const md = fs.readFileSync(path.join(dir, "out", "summary.md"), "utf8");
    // (After the last cycle against the idle baseline: the one-time 40 and 400, and 5 × 12 leaked.)
    assert.ok(md.includes("| mv-cycles | 2.0 | 250.0 | 250.0 | +100.0 | 960.0 | 960.0 | +460.0 |"), md);
    assert.match(md, /mv-cycles: \*\*LEAK\*\* by RAM \(Task Mgr \/ PrivateWS\) \(first cycle to last: RAM \(Task Mgr \/ PrivateWS\) \+48\.0 MiB, Commit \(Private\) \+48\.0 MiB\); its table is in mv-cycles\.md\./);
    assert.match(fs.readFileSync(path.join(dir, "out", "mv-cycles.md"), "utf8"), /\| after cycle 5 \| 250\.0 \| \+12\.0 \|/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("PowerShell is only ever started hidden, through psArgs; nothing is started from inside it but the WSL launch, hidden", () => {
  const src = fs.readFileSync(path.join(HERE, "bench-ram.mjs"), "utf8");
  // Every line that starts powershell.exe: psArgs (-NoProfile -WindowStyle Hidden, the script encoded) and windowsHide.
  const starts = src.split("\n").filter((l) => /"powershell(\.exe)?"/i.test(l));
  assert.equal(starts.length, 2, starts.join("\n"));
  for (const l of starts) assert.match(l, /^(?=.*\b(?:spawn|execFileSync)\("powershell\.exe", psArgs\()(?=.*windowsHide: true)/, l);
  assert.deepEqual(B.psArgs("1").slice(0, 4), ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden"]);
  assert.doesNotMatch(src, /pwsh|cmd\.exe|\bshell: true|\bexecSync\(|[^.\w]exec\(/, "no other shell");
  // Start-Process: one, the WSL launch, with -WindowStyle Hidden on its own line; none in the sampler.
  const sp = src.split("\n").filter((l) => /Start-Process/.test(l) && !/^\s*\/\//.test(l));
  assert.equal(sp.length, 1, sp.join("\n"));
  assert.match(sp[0], /Start-Process -FilePath .* -WindowStyle Hidden -PassThru/);
  assert.doesNotMatch(src, /Add-Type|Start-Job|-WindowStyle (?!Hidden)/, "nothing compiled, no job, no other window style");
  assert.doesNotMatch(B.samplerScript(1, 500, 1000), /Start-Process/);
});

test("every child process bench-ram.mjs starts is started hidden", () => {
  const src = fs.readFileSync(path.join(HERE, "bench-ram.mjs"), "utf8");
  const calls = [...src.matchAll(/\b(spawn|spawnSync|execFileSync|run)\(([^;]*?)\)(?:\.|;|\n)/g)].filter((m) => /^(spawn|spawnSync|execFileSync)$/.test(m[1]) || /\["-hide_banner"/.test(m[2]));
  assert.ok(calls.length >= 8, `found ${calls.length}`);
  for (const m of calls) assert.match(m[0], /windowsHide: true/, m[0]);
  assert.doesNotMatch(src, /Start-Process(?![^\n]*-WindowStyle Hidden)[^\n]*-PassThru/, "Start-Process only ever hidden");
});
