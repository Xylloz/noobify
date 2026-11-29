// How much memory noobify takes, measured on a test run, and two measurements compared,
// so a release can be checked against the one before it. Pure Node 22+, no packages,
// no cargo: it measures an exe that is already built.
//
// The run is a test run as scripts/features-e2e.mjs makes one: `--offscreen --trace`
// (off the desktop, silent, nothing on Discord, no updates, never the port 47886 feed,
// sealed: nothing goes to YouTube, Spotify or SoundCloud; see `offscreen()` in
// src/main.rs, src/remote.rs, `SEALED` in src/net.rs), with APPDATA and LOCALAPPDATA in
// a fresh temp folder deleted after, the same quiet config.json, and the e2e build's
// file handshake (it says `ready` in e2e-out.txt; `quit` in e2e-in.txt closes it as its
// close button does). So the exe must be an e2e build (`--features e2e`, which brings
// `dev`): a public build would ignore `--offscreen` and open a real window, so one
// without the e2e code in it is refused before it is started.
//
//   cargo.exe build --release --features e2e -j 4 --target-dir target/e2e
//   node scripts/bench-ram.mjs measure --exe target/e2e/release/noobify.exe --out ram-new.json
//        [--soak-s 60] [--settle-s 5] [--interval-ms 500] [--scenario idle|soak|soak-pages|soak-songs|page:<name>]
//        [--label v0.5.0-beta.17] [--sha <git sha>] [--ready-timeout-s 60] [--quit-timeout-s 15] [--timeout-s N]
//   node scripts/bench-ram.mjs compare --baseline ram-old.json --current ram-new.json
//        [--phase idle-soak] [--max-private-delta-mb 20] [--max-private-delta-pct 10]
//        [--max-drift-mb-per-min 2] [--warn-at 0.75] [--json]
//
// measure: phases `startup` (launch to `ready`, then --settle-s), then the scenario's own
// phase for --soak-s (`idle-soak` for idle, else the scenario's name), then `shutdown`
// (after `quit`, until it is gone). Every --interval-ms a hidden PowerShell sums
// WorkingSet64, PrivateMemorySize64 and PagedMemorySize64 over noobify's process tree.
// Each phase gets min, median, p95, max, mean and drift (least-squares slope, MiB/min).
// noobify's own `mem` lines from trace.log (src/mem.rs) are kept beside them.
// Scenarios (switches read in src/main.rs): idle (none), soak (`--soak`), soak-pages
// (`--soak pages`), soak-songs (`--soak songs`), page:album|artist|merged|channel|liked|
// dig|playlist (`--page <name>`).
//
// compare: deltas (Δ MiB, Δ %) of private and working set, median and peak, and drift,
// for one phase (the run's main phase by default), as a Markdown table (or --json).
// Gates: --max-private-delta-mb and --max-private-delta-pct hold private median and
// private peak; --max-drift-mb-per-min holds the current run's private drift. A row at
// --warn-at of its gate or more warns. Exit 0 pass (warnings too), 1 regression, 2 usage.
//
// Whatever ends it (done, a timeout, an error, Ctrl+C, SIGTERM): the process tree it
// started is killed (only processes whose exe is the one it started, or that it saw in
// that tree with the same exe) and the temp profile is deleted.
// Not done here: more than one noobify run at a time. A test run of someone else's
// (a noobify.exe with --offscreen on its command line) makes measure refuse to start,
// unless --allow-concurrent. The user's own noobify is never looked at beyond that.
import { spawn, execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

export const SCHEMA = "noobify-bench-ram";
export const SCHEMA_VERSION = 1;
const MIB = 1024 * 1024;
const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");
/// A string only an e2e build holds (src/e2e.rs is compiled only with `--features e2e`).
export const E2E_MARKER = "e2e-in.txt";

export class UsageError extends Error {}

// ---------------------------------------------------------------- stats

const sorted = (xs) => xs.filter((x) => Number.isFinite(x)).sort((a, b) => a - b);

/// The `p`th percentile (0..100), linearly interpolated between closest ranks (as
/// numpy's default); null for no values.
export function percentile(xs, p) {
  const s = sorted(xs);
  if (!s.length) return null;
  const at = (Math.min(100, Math.max(0, p)) / 100) * (s.length - 1);
  const lo = Math.floor(at);
  const hi = Math.ceil(at);
  return s[lo] + (s[hi] - s[lo]) * (at - lo);
}

export const median = (xs) => percentile(xs, 50);

export function mean(xs) {
  const s = sorted(xs);
  return s.length ? s.reduce((a, b) => a + b, 0) / s.length : null;
}

/// Least-squares slope of `ys` over `tsMs` (ms), per minute; 0 with fewer than two
/// points or no spread in time.
export function slopePerMinute(tsMs, ys) {
  const pts = tsMs.map((t, i) => [t / 60000, ys[i]]).filter(([t, y]) => Number.isFinite(t) && Number.isFinite(y));
  if (pts.length < 2) return 0;
  const mt = pts.reduce((a, [t]) => a + t, 0) / pts.length;
  const my = pts.reduce((a, [, y]) => a + y, 0) / pts.length;
  let num = 0;
  let den = 0;
  for (const [t, y] of pts) {
    num += (t - mt) * (y - my);
    den += (t - mt) ** 2;
  }
  return den === 0 ? 0 : num / den;
}

export function describe(tsMs, ys) {
  const s = sorted(ys);
  return {
    min: s.length ? s[0] : null,
    median: median(s),
    p95: percentile(s, 95),
    max: s.length ? s[s.length - 1] : null,
    mean: mean(s),
    driftMiBPerMin: slopePerMinute(tsMs, ys),
  };
}

export const METRICS = ["privateMiB", "workingSetMiB", "pagedMiB"];

/// Per phase (in order of first appearance) and over all: how many samples, how long,
/// the largest tree seen, and `describe` of each metric. Samples with nothing alive
/// (the tree already gone) are left out.
export function phaseStats(samples) {
  const live = samples.filter((s) => s.procs > 0);
  const group = (list) => {
    const ts = list.map((s) => s.t);
    // (A loop, not Math.max(...ts): a long soak has more samples than a call takes arguments.)
    let lo = Infinity;
    let hi = -Infinity;
    for (const t of ts) {
      if (t < lo) lo = t;
      if (t > hi) hi = t;
    }
    const out = { samples: list.length, durationS: list.length ? (hi - lo) / 1000 : 0, maxProcs: list.reduce((a, s) => Math.max(a, s.procs), 0), metrics: {} };
    for (const m of METRICS) out.metrics[m] = describe(ts, list.map((s) => s[m]));
    return out;
  };
  const phases = {};
  for (const name of [...new Set(live.map((s) => s.phase))]) phases[name] = group(live.filter((s) => s.phase === name));
  return { phases, overall: group(live) };
}

/// One sampler line (the processes of the tree, bytes) as a sample (MiB, summed).
export function toSample(line, phase, launchedAt) {
  const procs = [line.procs ?? []].flat().filter(Boolean);
  const sum = (k) => procs.reduce((a, p) => a + (Number(p[k]) || 0), 0) / MIB;
  return {
    t: line.t,
    sinceLaunchMs: line.t - launchedAt,
    phase,
    procs: procs.length,
    privateMiB: sum("priv"),
    workingSetMiB: sum("ws"),
    pagedMiB: sum("paged"),
    tree: procs.map((p) => ({ pid: p.pid, ppid: p.ppid, name: p.name, privateMiB: (Number(p.priv) || 0) / MIB, workingSetMiB: (Number(p.ws) || 0) / MIB, pagedMiB: (Number(p.paged) || 0) / MIB })),
  };
}

/// noobify's own lines of memory in trace.log (src/mem.rs), every five seconds.
export function parseTraceMem(text) {
  const out = [];
  const re = /^\s*([\d.]+)s\s+mem fps (\S+) in RAM (\S+) private (\S+) heaps (\S+) heap (\S+)/;
  for (const line of String(text).split(/\r?\n/)) {
    const m = line.match(re);
    if (m) out.push({ s: Number(m[1]), fps: Number(m[2]), inRamMiB: Number(m[3]), privateMiB: Number(m[4]), heapsMiB: Number(m[5]), heapMiB: Number(m[6]) });
  }
  return out;
}

// ---------------------------------------------------------------- compare

export const ROWS = [
  { key: "privateMedian", label: "Private median (MiB)", metric: "privateMiB", stat: "median", gate: "private" },
  { key: "privatePeak", label: "Private peak (MiB)", metric: "privateMiB", stat: "max", gate: "private" },
  { key: "workingSetMedian", label: "Working set median (MiB)", metric: "workingSetMiB", stat: "median" },
  { key: "workingSetPeak", label: "Working set peak (MiB)", metric: "workingSetMiB", stat: "max" },
  { key: "privateDrift", label: "Private drift (MiB/min)", metric: "privateMiB", stat: "driftMiBPerMin", gate: "drift" },
  { key: "workingSetDrift", label: "Working set drift (MiB/min)", metric: "workingSetMiB", stat: "driftMiBPerMin" },
];

export function checkReport(r, which) {
  if (!r || r.schema !== SCHEMA) throw new UsageError(`${which}: not a ${SCHEMA} report`);
  if (r.version !== SCHEMA_VERSION) throw new UsageError(`${which}: report version ${r.version}, this script reads ${SCHEMA_VERSION}`);
}

/// Deltas and gates for one phase. `gates`: maxPrivateDeltaMb, maxPrivateDeltaPct,
/// maxDriftMbPerMin (each optional), warnAt (fraction of a gate that warns).
export function compareReports(baseline, current, { phase, gates = {} } = {}) {
  checkReport(baseline, "baseline");
  checkReport(current, "current");
  const name = phase ?? current.run?.mainPhase ?? baseline.run?.mainPhase;
  const b = baseline.phases?.[name];
  const c = current.phases?.[name];
  if (!b || !c) throw new UsageError(`phase "${name}" is not in both reports (baseline: ${Object.keys(baseline.phases ?? {}).join(", ")}; current: ${Object.keys(current.phases ?? {}).join(", ")})`);
  const warnAt = gates.warnAt ?? 0.75;
  const rows = ROWS.map((row) => {
    const bv = b.metrics[row.metric][row.stat];
    const cv = c.metrics[row.metric][row.stat];
    const deltaMiB = bv == null || cv == null ? null : cv - bv;
    const deltaPct = deltaMiB == null || !bv ? null : (deltaMiB / Math.abs(bv)) * 100;
    // Each gate this row has: what it holds, against what limit.
    const held = [];
    if (row.gate === "private") {
      if (gates.maxPrivateDeltaMb != null) held.push({ what: "deltaMiB", value: deltaMiB, limit: gates.maxPrivateDeltaMb, text: `≤ +${gates.maxPrivateDeltaMb} MiB` });
      if (gates.maxPrivateDeltaPct != null) held.push({ what: "deltaPct", value: deltaPct, limit: gates.maxPrivateDeltaPct, text: `≤ +${gates.maxPrivateDeltaPct}%` });
    }
    if (row.gate === "drift" && gates.maxDriftMbPerMin != null) held.push({ what: "current", value: cv, limit: gates.maxDriftMbPerMin, text: `≤ ${gates.maxDriftMbPerMin} MiB/min` });
    let status = held.length ? "pass" : "info";
    const why = [];
    for (const g of held) {
      if (g.value == null) continue;
      if (g.value > g.limit) {
        status = "fail";
        why.push(`${g.what} ${fmt(g.value)} > ${g.limit}`);
      } else if (g.limit > 0 && g.value >= g.limit * warnAt && status !== "fail") {
        status = "warn";
        why.push(`${g.what} ${fmt(g.value)} ≥ ${warnAt * 100}% of ${g.limit}`);
      }
    }
    return { key: row.key, label: row.label, baseline: bv, current: cv, deltaMiB, deltaPct, gate: held.map((g) => g.text).join(", "), status, why };
  });
  const fails = rows.filter((r) => r.status === "fail").length;
  const warns = rows.filter((r) => r.status === "warn").length;
  return {
    phase: name,
    baseline: about(baseline),
    current: about(current),
    gates: { ...gates, warnAt },
    rows,
    fails,
    warns,
    verdict: fails ? "REGRESSION" : "PASS",
    notes: [b.samples < 10 || c.samples < 10 ? `few samples in "${name}" (baseline ${b.samples}, current ${c.samples}): drift is rough` : null].filter(Boolean),
  };
}

const about = (r) => ({ label: r.label ?? null, gitSha: r.target?.gitSha ?? null, exeSha256: r.target?.sha256?.slice(0, 12) ?? null, createdAt: r.createdAt, scenario: r.run?.scenario ?? null, soakS: r.run?.soakS ?? null });

export function fmt(x, digits = 1) {
  return x == null || !Number.isFinite(x) ? "—" : x.toFixed(digits);
}
const signed = (x, digits = 1, unit = "") => (x == null || !Number.isFinite(x) ? "—" : `${x > 0 ? "+" : ""}${x.toFixed(digits)}${unit}`);
const name = (a) => [a.label, a.gitSha?.slice(0, 9)].filter(Boolean).join(" @ ") || a.exeSha256 || "?";

export function toMarkdown(cmp) {
  const lines = [
    `### noobify RAM: ${name(cmp.baseline)} → ${name(cmp.current)} (phase \`${cmp.phase}\`)`,
    "",
    "| Metric | Baseline | Current | Δ MiB | Δ % | Gate | Result |",
    "|---|---:|---:|---:|---:|---|---|",
  ];
  const digits = (r) => (r.key.endsWith("Drift") ? 2 : 1);
  for (const r of cmp.rows) {
    lines.push(`| ${r.label} | ${fmt(r.baseline, digits(r))} | ${fmt(r.current, digits(r))} | ${signed(r.deltaMiB, digits(r))} | ${signed(r.deltaPct, 1, "%")} | ${r.gate || "—"} | ${r.status}${r.why.length ? ` (${r.why.join("; ")})` : ""} |`);
  }
  lines.push("", `**${cmp.verdict}**: ${cmp.fails} failed, ${cmp.warns} warned.`);
  for (const n of cmp.notes) lines.push(`Note: ${n}.`);
  return lines.join("\n");
}

// ---------------------------------------------------------------- Windows

const IS_WSL = process.platform === "linux" && (!!process.env.WSL_DISTRO_NAME || fs.existsSync("/proc/sys/fs/binfmt_misc/WSLInterop"));
export const canRunWindows = process.platform === "win32" || IS_WSL;

export function toWin(p) {
  if (process.platform === "win32") return path.resolve(p);
  return execFileSync("wslpath", ["-w", path.resolve(p)]).toString().trim();
}
export function toLocal(w) {
  if (process.platform === "win32") return w;
  return execFileSync("wslpath", ["-u", w]).toString().trim();
}

/// PowerShell, hidden, no profile, the script passed encoded (no quoting to get wrong).
export function psArgs(script) {
  return ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")];
}
/// (A script that ends on a failed lookup, such as Get-Process of a pid that is gone,
/// would exit 1: it ends `exit 0`, so only an error it stops on is one.)
export function psSync(script, timeout = 60_000) {
  return execFileSync("powershell.exe", psArgs(`${script}\nexit 0`),{ windowsHide: true, timeout, stdio: ["ignore", "pipe", "pipe"] }).toString();
}
/// `s` as a PowerShell expression that gives it back as it is. Not a quoted string:
/// PowerShell 5.1 also ends a '…' string at Unicode quotes (‘ ’ ‚ ‛), so the text goes
/// in as Base64, which holds nothing PowerShell reads as code.
export function psQuote(s) {
  const b64 = Buffer.from(String(s), "utf8").toString("base64");
  return `([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('${b64}')))`;
}

/// The name of an environment variable a run is given: letters, digits and `_`.
export const ENV_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;

/// Pids as a PowerShell list: whole numbers above 0 only, never anything else.
export function psPids(pids) {
  const bad = pids.filter((p) => !Number.isInteger(p) || p <= 0);
  if (bad.length) throw new TypeError(`not pids: ${bad.map((p) => JSON.stringify(p)).join(", ")}`);
  return pids.join(",");
}

/// One Windows command line out of `args` (CommandLineToArgvW's rules).
export function winCommandLine(args) {
  return args
    .map((a) => {
      if (a !== "" && !/[\s"]/.test(a)) return a;
      return `"${a.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\+)$/, "$1$1")}"`;
    })
    .join(" ");
}

export function windowsTemp() {
  if (process.platform === "win32") return os.tmpdir();
  return psSync("[IO.Path]::GetTempPath()").trim().replace(/\\$/, "");
}

export function isUnder(child, dir) {
  const norm = (p) => path.win32.resolve(p).toLowerCase().replace(/\\+$/, "") + "\\";
  return norm(child).startsWith(norm(dir));
}

export const hasE2eMarker = (buf) => buf.indexOf(Buffer.from(E2E_MARKER, "utf8")) >= 0;

/// Why `exe` may not be run (null when it may): it must exist, not sit inside %TEMP%,
/// and be an e2e build.
export function refuseTarget(exeLocal, tempWin) {
  if (!fs.existsSync(exeLocal) || !fs.statSync(exeLocal).isFile()) return `no exe at ${exeLocal}`;
  if (!/\.exe$/i.test(exeLocal)) return `${exeLocal} is not an .exe`;
  if (isUnder(toWin(exeLocal), tempWin)) return `${exeLocal} is inside %TEMP%: noobify is never run from there`;
  if (!hasE2eMarker(fs.readFileSync(exeLocal))) return `${exeLocal} is not an e2e build (no "${E2E_MARKER}" in it): a public build ignores --offscreen and would open a window. Build it with  cargo.exe build --release --features e2e -j 4 --target-dir target/e2e`;
  return null;
}

/// Other test runs of noobify (a noobify.exe started with --offscreen), by pid.
export function otherTestRuns() {
  const out = psSync(`[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance Win32_Process -Filter "Name='noobify.exe'" | Where-Object { $_.CommandLine -match '--offscreen' } | ForEach-Object { $_.ProcessId }`);
  return out.split(/\s+/).filter(Boolean).map(Number);
}

/// The hidden sampler: every `intervalMs`, the tree under `root` (children made after
/// it, so a reused pid is never taken for one), with each one's memory, as a JSON line.
/// It stops itself 3 ticks after the root is gone, or at `maxMs`.
export function samplerScript(root, intervalMs, maxMs) {
  return `
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$root = [int]${Number(root)}; $iv = [int]${Number(intervalMs)}
$now = { [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }
$deadline = (& $now) + ${Number(maxMs)}
$next = & $now; $gone = 0
while ((& $now) -lt $deadline) {
  $t = & $now
  $all = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,ExecutablePath,CreationDate)
  $by = @{}; $kids = @{}
  foreach ($p in $all) {
    $id = [int]$p.ProcessId; $by[$id] = $p
    $pp = [int]$p.ParentProcessId
    if (-not $kids.ContainsKey($pp)) { $kids[$pp] = New-Object System.Collections.ArrayList }
    [void]$kids[$pp].Add($p)
  }
  $ids = New-Object System.Collections.ArrayList
  if ($by.ContainsKey($root)) {
    $q = New-Object System.Collections.Queue; $q.Enqueue($root)
    while ($q.Count -gt 0) {
      $id = $q.Dequeue(); [void]$ids.Add($id)
      if ($kids.ContainsKey($id)) { foreach ($c in $kids[$id]) {
        $cid = [int]$c.ProcessId
        if ($cid -ne $id -and -not $ids.Contains($cid) -and $c.CreationDate -ge $by[$id].CreationDate) { $q.Enqueue($cid) }
      } }
    }
  }
  $procs = @()
  if ($ids.Count -gt 0) {
    foreach ($p in @(Get-Process -Id ([int[]]$ids.ToArray()))) {
      $procs += [pscustomobject]@{ pid = $p.Id; ppid = [int]$by[$p.Id].ParentProcessId; name = $p.ProcessName; path = $by[$p.Id].ExecutablePath; ws = $p.WorkingSet64; priv = $p.PrivateMemorySize64; paged = $p.PagedMemorySize64 }
    }
  }
  $alive = $by.ContainsKey($root)
  [Console]::Out.WriteLine((ConvertTo-Json -Compress -Depth 4 ([pscustomobject]@{ t = $t; root = $alive; procs = @($procs) })))
  [Console]::Out.Flush()
  if (-not $alive) { $gone++; if ($gone -ge 3) { break } }
  $next += $iv; $wait = $next - (& $now)
  if ($wait -gt 0) { Start-Sleep -Milliseconds $wait } else { $next = & $now }
}`;
}

/// Starts `exe` as features-e2e.mjs starts noobify (Start-Process from a hidden
/// PowerShell, APPDATA and LOCALAPPDATA set, no NOOBIFY_* from this shell); `hidden`
/// also hides its own window (for a console program; noobify is started without it, as
/// features-e2e does). Its pid.
export function launch({ exeWin, args = [], env = {}, hidden = false }) {
  for (const k of Object.keys(env)) if (!ENV_NAME.test(k)) throw new UsageError(`not an environment variable's name: ${JSON.stringify(k)}`);
  const sets = Object.entries(env)
    .map(([k, v]) => `Set-Item -LiteralPath ('Env:' + ${psQuote(k)}) -Value ${psQuote(v)}`)
    .join("\n");
  const argList = args.length ? ` -ArgumentList ${psQuote(winCommandLine(args))}` : "";
  const script = `$ErrorActionPreference = 'Stop'
Get-ChildItem Env: | Where-Object { $_.Name -like 'NOOBIFY_*' } | ForEach-Object { Remove-Item -LiteralPath ("Env:" + $_.Name) }
${sets}
$p = Start-Process -FilePath ${psQuote(exeWin)}${argList}${hidden ? " -WindowStyle Hidden" : ""} -PassThru
[Console]::Out.WriteLine($p.Id)`;
  const pid = Number(psSync(script).trim().split(/\s+/).pop());
  if (!Number.isInteger(pid) || pid <= 0) throw new Error(`no pid from starting ${exeWin}`);
  return pid;
}

/// Kills, by force, each of `targets` ({pid, path}) still alive whose exe is still
/// `path` and that started at `notBeforeMs` (ms since 1970) or later, give or take 2 s
/// for clocks (so a pid Windows gave to something else is left alone), with its tree.
/// `killed`: those it killed; `left`: those of them still alive after.
export function killSync(targets, notBeforeMs) {
  if (!Number.isFinite(notBeforeMs)) throw new TypeError("killSync needs the time the run was started");
  const list = targets.filter((t) => Number.isInteger(t.pid) && t.pid > 0 && t.path);
  if (!list.length) return { killed: [], left: [] };
  const items = list.map((t) => `@{ pid = ${psPids([t.pid])}; path = ${psQuote(t.path)} }`).join(", ");
  const script = `$ErrorActionPreference = 'SilentlyContinue'
$ts = @(${items})
$nb = [DateTimeOffset]::FromUnixTimeMilliseconds(${Math.floor(notBeforeMs) - 2000}).UtcDateTime
$hit = @()
foreach ($t in $ts) {
  $p = Get-Process -Id $t.pid
  $began = $null; if ($p) { $began = $p.StartTime }
  if ($p -and $p.Path -and ($p.Path -ieq $t.path) -and $began -and ($began.ToUniversalTime() -ge $nb)) { $hit += $t; [Console]::Out.WriteLine("K " + $t.pid); & taskkill.exe /PID $t.pid /T /F 2>&1 | Out-Null }
}
if ($hit.Count -gt 0) { Start-Sleep -Milliseconds 300 }
foreach ($t in $hit) { $p = Get-Process -Id $t.pid; if ($p -and $p.Path -ieq $t.path) { [Console]::Out.WriteLine("L " + $t.pid) } }`;
  try {
    const lines = psSync(script, 30_000).split(/\r?\n/);
    const of = (k) => lines.filter((l) => l.startsWith(k + " ")).map((l) => Number(l.slice(2)));
    return { killed: of("K"), left: of("L") };
  } catch {
    return { killed: [], left: list.map((t) => t.pid) };
  }
}

/// Which of `pids` are alive (for tests and checks).
export function aliveSync(pids) {
  if (!pids.length) return [];
  const out = psSync(`$ErrorActionPreference='SilentlyContinue'; foreach ($id in @(${psPids(pids)})) { if (Get-Process -Id $id) { [Console]::Out.WriteLine($id) } }`);
  return out.split(/\s+/).filter(Boolean).map(Number);
}

export function rmRetrySync(dir) {
  for (let i = 0; i < 20; i++) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
      if (!fs.existsSync(dir)) return true;
    } catch {}
    // (Windows lets go of the files a moment after the process ends.)
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 250);
  }
  return !fs.existsSync(dir);
}

// ---------------------------------------------------------------- one run

/// What is cleaned up however the process ends: each run in progress.
const active = new Set();
let hooked = false;
function hookSignals() {
  if (hooked) return;
  hooked = true;
  const all = () => {
    for (const run of [...active]) run.cleanupSync();
  };
  process.on("exit", all);
  process.on("SIGINT", () => {
    all();
    process.exit(130);
  });
  process.on("SIGTERM", () => {
    all();
    process.exit(143);
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/// One measured run. `o`: exeWin; args; env; hidden; tempLocal (deleted after, whatever
/// happens); readyFile + readyPattern (local path; the run is ready when the file holds
/// it); quitFile + quitLine (appended to ask it to close); readyTimeoutMs; settleMs;
/// phases [{name, ms}]; intervalMs; quitTimeoutMs; timeoutMs (the whole run);
/// beforeCleanup() (called with the run still on disk); log.
export async function runMeasurement(o) {
  hookSignals();
  const log = o.log ?? (() => {});
  const intervalMs = o.intervalMs ?? 500;
  const samples = [];
  const seen = new Map(); // pid -> exe path, every process seen in the tree
  let phase = "startup";
  let rootAlive = true;
  let sampler = null;
  let pid = null;
  let cleaned = false;
  let launchedAt = null;
  const result = { pid: null, readyMs: null, firstSampleMs: null, exitedCleanly: false, forced: [], leftAlive: [], tempDeleted: false, errorLines: [], samples };

  const cleanupSync = () => {
    if (cleaned) return;
    cleaned = true;
    active.delete(run);
    if (sampler && sampler.exitCode == null) {
      try {
        sampler.kill();
      } catch {}
    }
    if (pid) {
      const targets = [{ pid, path: o.exeWin }, ...[...seen].filter(([p]) => p !== pid).map(([p, exe]) => ({ pid: p, path: exe }))];
      const { killed, left } = killSync(targets, launchedAt);
      result.forced = killed;
      result.leftAlive = left;
    }
    if (o.tempLocal) result.tempDeleted = rmRetrySync(o.tempLocal);
  };
  const run = { cleanupSync };
  active.add(run);

  const started = Date.now();
  const deadline = started + (o.timeoutMs ?? 10 * 60_000);
  const timedOut = () => {
    if (Date.now() > deadline) throw new Error(`timed out after ${((Date.now() - started) / 1000).toFixed(0)} s`);
  };
  const hold = async (ms, until = () => false) => {
    const end = Date.now() + ms;
    while (Date.now() < end && !until()) {
      timedOut();
      await sleep(Math.min(100, end - Date.now()));
    }
  };
  try {
    launchedAt = Date.now();
    pid = launch({ exeWin: o.exeWin, args: o.args, env: o.env, hidden: o.hidden });
    result.pid = pid;
    seen.set(pid, o.exeWin);
    log(`started pid ${pid}`);
    const maxMs = (o.timeoutMs ?? 10 * 60_000) + 30_000;
    sampler = spawn("powershell.exe", psArgs(samplerScript(pid, intervalMs, maxMs)), { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
    let samplerErr = "";
    sampler.stderr.on("data", (d) => (samplerErr += d));
    readline.createInterface({ input: sampler.stdout }).on("line", (text) => {
      let line;
      try {
        line = JSON.parse(text);
      } catch {
        return;
      }
      rootAlive = !!line.root;
      for (const p of [line.procs ?? []].flat().filter(Boolean)) if (p.path && Number.isInteger(p.pid) && p.pid > 0) seen.set(p.pid, p.path);
      samples.push(toSample(line, phase, launchedAt));
    });

    const readText = (f) => {
      try {
        return fs.readFileSync(f, "utf8");
      } catch {
        return "";
      }
    };
    const ready = () => o.readyPattern.test(readText(o.readyFile));
    await hold(o.readyTimeoutMs ?? 60_000, () => ready() || !rootAlive);
    if (!ready()) throw new Error(rootAlive ? `not ready after ${(o.readyTimeoutMs ?? 60_000) / 1000} s` : "it closed before it was ready");
    result.readyMs = Date.now() - launchedAt;
    log(`ready after ${(result.readyMs / 1000).toFixed(1)} s`);
    await hold(o.settleMs ?? 5000, () => !rootAlive);
    // (The sampler's PowerShell takes a second or so to start: startup lasts until it
    // has at least two samples, and the report says when the first one came.)
    await hold(o.readyTimeoutMs ?? 60_000, () => !rootAlive || samples.filter((s) => s.procs > 0).length >= 2);
    result.firstSampleMs = samples.length ? samples[0].sinceLaunchMs : null;
    for (const p of o.phases) {
      if (!rootAlive) throw new Error(`it closed by itself before "${p.name}"`);
      phase = p.name;
      log(`${p.name}: ${(p.ms / 1000).toFixed(0)} s`);
      await hold(p.ms, () => !rootAlive);
    }
    if (!rootAlive) throw new Error("it closed by itself during the run");
    if (samples.filter((s) => s.procs > 0).length === 0) throw new Error(`no samples taken${samplerErr ? `: ${samplerErr.slice(0, 500)}` : ""}`);
    phase = "shutdown";
    fs.appendFileSync(o.quitFile, `${o.quitLine ?? "quit"}\n`);
    await hold(o.quitTimeoutMs ?? 15_000, () => !rootAlive);
    result.exitedCleanly = !rootAlive;
    log(result.exitedCleanly ? "closed" : "did not close in time: killing it");
    result.errorLines = readText(o.readyFile)
      .split(/\r?\n/)
      .filter((l) => /^\s*[\d.]+ ! /.test(l));
    if (o.beforeCleanup) await o.beforeCleanup();
  } finally {
    cleanupSync();
  }
  return result;
}

// ---------------------------------------------------------------- measure

export const PAGES = ["album", "artist", "merged", "channel", "liked", "dig", "playlist"];

/// A scenario as noobify's switches and the name of its phase.
export function scenario(name) {
  if (name === "idle") return { args: [], phase: "idle-soak" };
  if (name === "soak") return { args: ["--soak"], phase: "soak" };
  if (name === "soak-pages") return { args: ["--soak", "pages"], phase: "soak-pages" };
  if (name === "soak-songs") return { args: ["--soak", "songs"], phase: "soak-songs" };
  const m = /^page:(.+)$/.exec(name ?? "");
  if (m && PAGES.includes(m[1])) return { args: ["--page", m[1]], phase: `page-${m[1]}` };
  throw new UsageError(`unknown --scenario ${name}: idle, soak, soak-pages, soak-songs, page:${PAGES.join("|")}`);
}

/// The settings a test run starts with (as features-e2e.mjs's): silent, nothing on
/// Discord, no keys taken from the desktop, no tour, no updates, no radio once the
/// queue is done.
export const QUIET_CONFIG = { discord: false, discord_rev: 1, volume: 0.0, update_auto: false, autoplay: false, media_keys: false, global_keys: false, tour_seen: true, youtube_only: true, profile_name: "Bench" };

const num = (v, flag, { min = 0, integer = false } = {}) => {
  if (v == null) return undefined;
  const n = Number(v);
  if (!Number.isFinite(n) || n < min || (integer && !Number.isInteger(n))) throw new UsageError(`${flag} wants a number${integer ? " (whole)" : ""} ≥ ${min}, not ${JSON.stringify(v)}`);
  return n;
};

function parse(argv, options) {
  try {
    return parseArgs({ args: argv, options, strict: true, allowPositionals: false }).values;
  } catch (e) {
    throw new UsageError(e.message);
  }
}

export function parseMeasure(argv) {
  const v = parse(argv, {
    exe: { type: "string" },
    out: { type: "string" },
    "soak-s": { type: "string" },
    "settle-s": { type: "string" },
    "interval-ms": { type: "string" },
    "ready-timeout-s": { type: "string" },
    "quit-timeout-s": { type: "string" },
    "timeout-s": { type: "string" },
    scenario: { type: "string" },
    label: { type: "string" },
    sha: { type: "string" },
    "allow-concurrent": { type: "boolean" },
  });
  if (!v.exe) throw new UsageError("measure needs --exe <noobify.exe>");
  if (!v.out) throw new UsageError("measure needs --out <report.json>");
  const o = {
    exe: v.exe,
    out: v.out,
    soakS: num(v["soak-s"], "--soak-s", { min: 1 }) ?? 60,
    settleS: num(v["settle-s"], "--settle-s") ?? 5,
    intervalMs: num(v["interval-ms"], "--interval-ms", { min: 100, integer: true }) ?? 500,
    readyTimeoutS: num(v["ready-timeout-s"], "--ready-timeout-s", { min: 1 }) ?? 60,
    quitTimeoutS: num(v["quit-timeout-s"], "--quit-timeout-s", { min: 1 }) ?? 15,
    scenario: v.scenario ?? "idle",
    label: v.label ?? null,
    sha: v.sha ?? null,
    allowConcurrent: !!v["allow-concurrent"],
  };
  o.timeoutS = num(v["timeout-s"], "--timeout-s", { min: 1 }) ?? o.readyTimeoutS + o.settleS + o.soakS + o.quitTimeoutS + 60;
  o.plan = scenario(o.scenario);
  return o;
}

export function parseCompare(argv) {
  const v = parse(argv, {
    baseline: { type: "string" },
    current: { type: "string" },
    phase: { type: "string" },
    "max-private-delta-mb": { type: "string" },
    "max-private-delta-pct": { type: "string" },
    "max-drift-mb-per-min": { type: "string" },
    "warn-at": { type: "string" },
    json: { type: "boolean" },
  });
  if (!v.baseline || !v.current) throw new UsageError("compare needs --baseline <a.json> and --current <b.json>");
  const warnAt = num(v["warn-at"], "--warn-at") ?? 0.75;
  if (warnAt > 1) throw new UsageError("--warn-at is a fraction of the gate, 0 to 1");
  return {
    baseline: v.baseline,
    current: v.current,
    phase: v.phase,
    json: !!v.json,
    gates: {
      maxPrivateDeltaMb: num(v["max-private-delta-mb"], "--max-private-delta-mb", { min: -Infinity }),
      maxPrivateDeltaPct: num(v["max-private-delta-pct"], "--max-private-delta-pct", { min: -Infinity }),
      maxDriftMbPerMin: num(v["max-drift-mb-per-min"], "--max-drift-mb-per-min", { min: -Infinity }),
      warnAt,
    },
  };
}

function git(args) {
  try {
    return execFileSync("git", ["-C", REPO, ...args], { stdio: ["ignore", "pipe", "ignore"], windowsHide: true }).toString().trim();
  } catch {
    return null;
  }
}

function sha256File(f) {
  return crypto.createHash("sha256").update(fs.readFileSync(f)).digest("hex");
}

export async function measure(o, io = console) {
  if (!canRunWindows) throw new UsageError("measure runs on Windows (or WSL): it starts a Windows exe");
  const exeLocal = path.resolve(o.exe);
  const tempWin = windowsTemp();
  const refused = refuseTarget(exeLocal, tempWin);
  if (refused) throw new UsageError(refused);
  if (!o.allowConcurrent) {
    const others = otherTestRuns();
    if (others.length) throw new UsageError(`another noobify test run is going (pid ${others.join(", ")}): one noobify run at a time. --allow-concurrent to measure anyway`);
  }
  const exeWin = toWin(exeLocal);
  const stamp = `noobify-bench-ram-${Date.now().toString(36)}-${crypto.randomBytes(3).toString("hex")}`;
  const tempRunWin = `${tempWin}\\${stamp}`;
  const tempLocal = toLocal(tempRunWin);
  const profile = path.join(tempLocal, "noobify");
  fs.mkdirSync(profile, { recursive: true });
  fs.writeFileSync(path.join(profile, "config.json"), JSON.stringify(QUIET_CONFIG));
  fs.writeFileSync(path.join(profile, "e2e-in.txt"), "");
  const args = ["--offscreen", "--trace", ...o.plan.args];
  let selfReported = [];
  const stat = fs.statSync(exeLocal);
  const target = { exe: exeWin, exeBytes: stat.size, exeModified: stat.mtime.toISOString(), sha256: sha256File(exeLocal), gitSha: o.sha ?? git(["rev-parse", "HEAD"]), gitShaFrom: o.sha ? "--sha" : "this checkout's HEAD", gitBranch: git(["rev-parse", "--abbrev-ref", "HEAD"]), gitDirty: o.sha ? null : (git(["status", "--porcelain", "--untracked-files=no"]) ?? "") !== "" };
  const log = (...w) => io.error(`[bench-ram] ${w.join(" ")}`);
  const result = await runMeasurement({
    exeWin,
    args,
    env: { APPDATA: tempRunWin, LOCALAPPDATA: tempRunWin },
    hidden: false,
    tempLocal,
    readyFile: path.join(profile, "e2e-out.txt"),
    readyPattern: /^\s*[\d.]+ ready\s*$/m,
    quitFile: path.join(profile, "e2e-in.txt"),
    quitLine: "quit",
    readyTimeoutMs: o.readyTimeoutS * 1000,
    settleMs: o.settleS * 1000,
    phases: [{ name: o.plan.phase, ms: o.soakS * 1000 }],
    intervalMs: o.intervalMs,
    quitTimeoutMs: o.quitTimeoutS * 1000,
    timeoutMs: o.timeoutS * 1000,
    beforeCleanup: () => {
      try {
        selfReported = parseTraceMem(fs.readFileSync(path.join(profile, "trace.log"), "utf8"));
      } catch {}
    },
    log,
  });
  const report = buildReport({ o, target, args, result, selfReported });
  fs.mkdirSync(path.dirname(path.resolve(o.out)), { recursive: true });
  fs.writeFileSync(o.out, JSON.stringify(report, null, 1));
  const m = report.phases[o.plan.phase]?.metrics;
  log(`wrote ${o.out}: ${o.plan.phase} private median ${fmt(m?.privateMiB.median)} MiB, peak ${fmt(m?.privateMiB.max)}, drift ${fmt(m?.privateMiB.driftMiBPerMin, 2)} MiB/min`);
  if (!result.tempDeleted) log(`WARNING: couldn't delete ${tempLocal}`);
  if (result.leftAlive.length) log(`WARNING: still alive after killing: ${result.leftAlive.join(", ")}`);
  return report;
}

export function buildReport({ o, target, args, result, selfReported = [] }) {
  const { phases, overall } = phaseStats(result.samples);
  return {
    schema: SCHEMA,
    version: SCHEMA_VERSION,
    createdAt: new Date().toISOString(),
    label: o.label ?? null,
    host: { platform: process.platform, wsl: IS_WSL, release: os.release(), arch: os.arch(), cpus: os.cpus().length, cpuModel: os.cpus()[0]?.model ?? null, totalMemMiB: Math.round(os.totalmem() / MIB), node: process.version },
    target,
    run: {
      args,
      scenario: o.scenario,
      mainPhase: o.plan.phase,
      soakS: o.soakS,
      settleS: o.settleS,
      intervalMs: o.intervalMs,
      readyMs: result.readyMs,
      firstSampleMs: result.firstSampleMs,
      exitedCleanly: result.exitedCleanly,
      forcedPids: result.forced,
      leftAlive: result.leftAlive,
      tempDeleted: result.tempDeleted,
      errorLines: result.errorLines,
    },
    phases,
    overall,
    selfReported,
    samples: result.samples,
  };
}

// ---------------------------------------------------------------- the command line

const USAGE = `usage:
  node scripts/bench-ram.mjs measure --exe <e2e noobify.exe> --out <report.json> [--soak-s 60] [--settle-s 5]
       [--interval-ms 500] [--scenario idle|soak|soak-pages|soak-songs|page:<name>] [--label L] [--sha S]
       [--ready-timeout-s 60] [--quit-timeout-s 15] [--timeout-s N] [--allow-concurrent]
  node scripts/bench-ram.mjs compare --baseline <a.json> --current <b.json> [--phase P]
       [--max-private-delta-mb N] [--max-private-delta-pct N] [--max-drift-mb-per-min N] [--warn-at 0.75] [--json]`;

/// The exit code: 0 done / pass, 1 a regression or a failed run, 2 a usage error.
export async function cli(argv, io = console) {
  const [mode, ...rest] = argv;
  try {
    if (mode === "measure") {
      await measure(parseMeasure(rest), io);
      return 0;
    }
    if (mode === "compare") {
      const o = parseCompare(rest);
      const load = (f, which) => {
        try {
          return JSON.parse(fs.readFileSync(f, "utf8"));
        } catch (e) {
          throw new UsageError(`${which} ${f}: ${e.message}`);
        }
      };
      const cmp = compareReports(load(o.baseline, "baseline"), load(o.current, "current"), { phase: o.phase, gates: o.gates });
      io.log(o.json ? JSON.stringify(cmp, null, 2) : toMarkdown(cmp));
      return cmp.fails ? 1 : 0;
    }
    if (mode === "-h" || mode === "--help" || mode === "help") {
      io.log(USAGE);
      return 0;
    }
    throw new UsageError(mode ? `unknown mode ${mode}` : "no mode");
  } catch (e) {
    if (e instanceof UsageError) {
      io.error(`bench-ram: ${e.message}\n${USAGE}`);
      return 2;
    }
    io.error(`bench-ram: ${e.message}`);
    return 1;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  process.exitCode = await cli(process.argv.slice(2));
}
