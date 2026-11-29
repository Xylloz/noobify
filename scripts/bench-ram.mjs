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
// WorkingSet64, PrivateMemorySize64 and PagedMemorySize64 over noobify's process tree,
// and each one's WorkingSetPrivate (Win32_PerfRawData_PerfProc_Process, by pid).
// Two figures that must not be mixed up:
//   RAM (Task Mgr / PrivateWS)  `privateWsMiB`: the private working set, what is in RAM
//                               and noobify's own (src/mem.rs's `in RAM`, the figure it
//                               says Task Manager's Memory column shows);
//   Commit (Private)            `privateMiB`: PrivateMemorySize64, all that is committed,
//                               in RAM or not (the graphics driver's reserves too).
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
// Media (Tier A, sealed like the rest: nothing leaves this PC). The scenarios
// local-media, stream-audio, music-video and mixed-soak play media made for the run
// (songs as WAV in pure Node, the second as MP3 when ffmpeg is there; a 1920x1080 H.264
// MP4 by ffmpeg, which music videos need), deleted after, through src/e2e.rs's lines:
// `playfiles`, `viz aurora`, `seek`, `next`, `playurl` (a song from an HTTP server on
// 127.0.0.1 this script starts and stops), `playvideo` (noobify's own video decoder,
// drawn each frame), `video off` and `stop`. Their phases: `baseline` (--baseline-s, after
// startup), the scenario's own (its main phase, --active-s), `stop`, then `recovery`
// (--recover-s). `metrics` (working set, threads, handles, frame_ms as noobify counts
// them) is asked before playing, during, and after the recovery: the report's
// `recovery` is after − before (private memory by the medians of the `baseline` and
// `recovery` phases), gated by --max-recovery-mb, --max-thread-leak, --max-handle-leak
// (exit 1 over one). Every run, idle too, asks `metrics` before and after its main phase.
//
//   node scripts/bench-ram.mjs matrix --exe <e2e noobify.exe> --out-dir ram-matrix [--scenarios idle,local-media,…]
//        [--baseline-dir ram-matrix-old] [compare's gates] [measure's options]
//
// matrix: the Tier A scenarios in turn, one noobify at a time, to <out-dir>/<scenario>.json,
// then summary.md (the table) and summary.json; with --baseline-dir, each against the
// report of the same name there, by compare's gates. Exit 0 all passed, 1 any failed, 2
// usage. Never live: it takes no --live-* switch and no scenario of Tier B.
//
// Tier B, a live spot check, only with --live-stream <https link to a YouTube upload>
// (once or twice: at most 2 links a run, refused before anything starts otherwise):
// the one run this script starts with `--net` (and `--net-budget`, --live-budget, 10 by
// default, at most 30, enforced by noobify's own gate), still in a temp profile, off-screen,
// nothing on Discord. Each link is played as a song from YouTube (`playurl`), with
// --live-mv its picture fetched as a music video's (`playvideo youtube:<id>`), measured,
// then stopped; picked → plays latency is reported. The first refusal, or YouTube asking
// to confirm this isn't a bot, ends the run: nothing more is asked.
//
// mv-cycles (sealed, the made-up 1080p MP4, nothing asked of YouTube; not one of
// matrix's default scenarios, it runs there only when named in --scenarios): in one
// noobify, an idle `baseline`, then --cycles (5) times: `playvideo`, --cycle-play-s (5)
// of pictures (phase `play-<n>`), `video off`, --cycle-settle-s (5) (`settle-<n>`), then
// a snapshot (`settled-<n>`: the samples' medians, `metrics`, and noobify's next `mem`
// line of trace.log). The report's `cycles` has each snapshot, each one's difference to
// the one before, and per figure: `firstDelta` (cycle 1 − baseline, what a first video
// costs once), `slope` (last cycle − cycle 1) and `perCycle`; a slope within
// --cycle-tolerance-mb (5) is a `plateau` (or `flat`), growth at every cycle a `leak`.
//
//   node scripts/bench-ram.mjs measure --exe <e2e noobify.exe> --out mv-cycles.json --scenario mv-cycles
//
// Whatever ends it (done, a timeout, an error, Ctrl+C, SIGTERM): the process tree it
// started is killed (only processes whose exe is the one it started, or that it saw in
// that tree with the same exe) and the temp profile is deleted.
// Not done here: more than one noobify run at a time. A test run of someone else's
// (a noobify.exe with --offscreen on its command line) makes measure refuse to start,
// unless --allow-concurrent. The user's own noobify is never looked at beyond that.
import { spawn, spawnSync, execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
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

export const METRICS = ["privateMiB", "workingSetMiB", "pagedMiB", "privateWsMiB"];
/// What the two figures are called wherever they are shown, so neither is taken for the other.
export const RAM_LABEL = "RAM (Task Mgr / PrivateWS)";
export const COMMIT_LABEL = "Commit (Private)";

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
    // (A sample without a figure, such as one of before `privateWsMiB` was read, is left
    // out of that figure, its time too.)
    for (const m of METRICS) {
      const has = list.filter((s) => Number.isFinite(s[m]));
      out.metrics[m] = describe(has.map((s) => s.t), has.map((s) => s[m]));
    }
    return out;
  };
  const phases = {};
  for (const name of [...new Set(live.map((s) => s.phase))]) phases[name] = group(live.filter((s) => s.phase === name));
  return { phases, overall: group(live) };
}

/// One sampler line (the processes of the tree, bytes) as a sample (MiB, summed).
/// `privateWsMiB` (`pws`, WorkingSetPrivate), `handles` and `threads` are null when no
/// process of the line has them (Windows hadn't the figure yet, or an older sampler).
export function toSample(line, phase, launchedAt) {
  const procs = [line.procs ?? []].flat().filter(Boolean);
  const sum = (k) => procs.reduce((a, p) => a + (Number(p[k]) || 0), 0) / MIB;
  const known = (v) => v != null && Number.isFinite(Number(v));
  const count = (k) => (procs.some((p) => known(p[k])) ? procs.reduce((a, p) => a + (known(p[k]) ? Number(p[k]) : 0), 0) : null);
  const pws = count("pws");
  return {
    t: line.t,
    sinceLaunchMs: line.t - launchedAt,
    phase,
    procs: procs.length,
    privateMiB: sum("priv"),
    workingSetMiB: sum("ws"),
    pagedMiB: sum("paged"),
    privateWsMiB: pws == null ? null : pws / MIB,
    handles: count("handles"),
    threads: count("threads"),
    sampleMs: known(line.ms) ? Number(line.ms) : null,
    tree: procs.map((p) => ({ pid: p.pid, ppid: p.ppid, name: p.name, privateMiB: (Number(p.priv) || 0) / MIB, workingSetMiB: (Number(p.ws) || 0) / MIB, pagedMiB: (Number(p.paged) || 0) / MIB, privateWsMiB: known(p.pws) ? Number(p.pws) / MIB : null })),
  };
}

/// noobify's own lines of memory in trace.log (src/mem.rs), every five seconds.
/// `inRamMiB` is its private working set and `privateMiB` all it has committed. Where the
/// line goes on as src/mem.rs writes it, its textures (the font's MiB, how many pictures
/// and their MiB, the two together, how many were ever made, the largest), what its
/// loaders hold and its kept threads are read too.
export function parseTraceMem(text) {
  const out = [];
  const re = /^\s*([\d.]+)s\s+mem fps (\S+) in RAM (\S+) private (\S+) heaps (\S+) heap (\S+)/;
  const tex = /\| textures: font ([\d.]+), (\d+) pictures ([\d.]+) \((\d+) made; largest (.*?)\)(?= \| loaders:|\s*$)/;
  const loaders = /\| loaders: files ([\d.]+), decoded ([\d.]+)/;
  const kept = /\| (\d+) kept threads/;
  for (const line of String(text).split(/\r?\n/)) {
    const m = line.match(re);
    if (!m) continue;
    const one = { s: Number(m[1]), fps: Number(m[2]), inRamMiB: Number(m[3]), privateMiB: Number(m[4]), heapsMiB: Number(m[5]), heapMiB: Number(m[6]) };
    const t = line.match(tex);
    if (t) Object.assign(one, { fontMiB: Number(t[1]), pictures: Number(t[2]), picturesMiB: Number(t[3]), texturesMiB: Number(t[1]) + Number(t[3]), texturesMade: Number(t[4]), largest: t[5].trim() });
    const l = line.match(loaders);
    if (l) Object.assign(one, { loaderFilesMiB: Number(l[1]), loaderDecodedMiB: Number(l[2]) });
    const k = line.match(kept);
    if (k) one.keptThreads = Number(k[1]);
    out.push(one);
  }
  return out;
}

/// What a run asked of each service, counted from trace.log's own lines (src/limits.rs,
/// said at the gate every request of a service goes through; pictures never come to it):
///   `limits: wanted <service> <label>`      came to the gate, let through or not
///                                           (`wanted`, and `byLabel`)
///   `limits: asking <service>`              let through: a request was made (`asked`)
///   `limits: sealed, not asking <service>`  turned away, the run being sealed (`sealed`)
///   `limits: this run's budget of <n> requests of <service> is spent (--net-budget): refused from here`
///                                           (`budget`; said once, the first time over it)
///   `limits: <service> refused noobify|the probe (…)…`   the service refused (`refusals`)
/// and the last `youtube asks: <n> last hour (<kind> <n>, …), <n> last 10 min` of
/// src/youtube.rs, as noobify counts its own (`youtubeAsks`). `services` is by name
/// ("YouTube", "SoundCloud", "Spotify", "Last.fm", "Deezer"); `youtube` is YouTube's,
/// zeros when it never came up.
export function parseTraceRequests(text) {
  const services = {};
  const of = (name) => (services[name] ??= { wanted: 0, asked: 0, sealed: 0, budget: null, refusals: 0, byLabel: {} });
  let youtubeAsks = null;
  for (const line of String(text).split(/\r?\n/)) {
    const said = /^\s*[\d.]+s\s+(.*)$/.exec(line)?.[1];
    if (!said) continue;
    let m;
    if ((m = /^limits: wanted (\S+) (.+)$/.exec(said))) {
      const s = of(m[1]);
      s.wanted++;
      s.byLabel[m[2]] = (s.byLabel[m[2]] ?? 0) + 1;
    } else if ((m = /^limits: asking (\S+)$/.exec(said))) of(m[1]).asked++;
    else if ((m = /^limits: sealed, not asking (\S+)$/.exec(said))) of(m[1]).sealed++;
    else if ((m = /^limits: this run's budget of (\d+) requests of (\S+) is spent \(--net-budget\): refused from here$/.exec(said))) of(m[2]).budget = Number(m[1]);
    else if ((m = /^limits: (\S+) refused (?:noobify|the probe) \(/.exec(said))) of(m[1]).refusals++;
    else if ((m = /^youtube asks: (\d+) last hour \((.*)\), (\d+) last 10 min$/.exec(said))) {
      const kinds = {};
      for (const k of m[2].split(", ").filter(Boolean)) {
        const at = k.lastIndexOf(" ");
        kinds[k.slice(0, at)] = Number(k.slice(at + 1));
      }
      youtubeAsks = { lastHour: Number(m[1]), last10Min: Number(m[3]), kinds };
    }
  }
  return { services, youtube: services.YouTube ?? { wanted: 0, asked: 0, sealed: 0, budget: null, refusals: 0, byLabel: {} }, youtubeAsks };
}

/// `parseTraceRequests`' count in a line, for the log: YouTube first, then any other
/// service that was asked.
export function requestsSaid(r) {
  const one = (name, s) => `${name}: ${s.asked} asked (${s.wanted} wanted${s.sealed ? `, ${s.sealed} not asked, sealed` : ""}${s.budget != null ? `, its budget of ${s.budget} spent` : ""}${s.refusals ? `, refused ${s.refusals} times` : ""})`;
  const others = Object.entries(r.services).filter(([n, s]) => n !== "YouTube" && s.asked > 0);
  return [one("YouTube", r.youtube), ...others.map(([n, s]) => one(n, s))].join("; ") + (r.youtubeAsks ? `; noobify's own count of YouTube: ${r.youtubeAsks.lastHour} in the hour` : "");
}

/// The lines of trace.log worth reading when a run failed: those about limits,
/// YouTube, errors, failures and refusals, the last `max` of them (20), each cut at
/// `width` characters. The same thing said many times in a row (Home's `limits: wanted
/// …` come by the hundred) is one line with how many times, so a few of them never
/// push the rest out, and the log is never flooded.
export const TRACE_TAIL = /limits:|youtube|\berr|\bfail|refus/i;
export function traceTail(text, { max = 20, width = 240 } = {}) {
  const kept = [];
  for (const line of String(text).split(/\r?\n/)) {
    if (!TRACE_TAIL.test(line)) continue;
    const said = line.replace(/^\s*[\d.]+s\s+/, "");
    const last = kept[kept.length - 1];
    if (last && last.said === said) last.times++;
    else kept.push({ line: line.trim(), said, times: 1 });
  }
  return kept.slice(-Math.max(0, max)).map((k) => {
    const more = k.times > 1 ? ` (×${k.times}, first here)` : "";
    return (k.line.length > width ? `${k.line.slice(0, width)}…` : k.line) + more;
  });
}

// ---------------------------------------------------------------- compare

export const ROWS = [
  // (RAM is not in reports of before it was read: its rows then show —. No gate holds them.)
  { key: "ramMedian", label: `${RAM_LABEL} median (MiB)`, metric: "privateWsMiB", stat: "median" },
  { key: "ramPeak", label: `${RAM_LABEL} peak (MiB)`, metric: "privateWsMiB", stat: "max" },
  { key: "privateMedian", label: `${COMMIT_LABEL} median (MiB)`, metric: "privateMiB", stat: "median", gate: "private" },
  { key: "privatePeak", label: `${COMMIT_LABEL} peak (MiB)`, metric: "privateMiB", stat: "max", gate: "private" },
  { key: "workingSetMedian", label: "Working set, shared too, median (MiB)", metric: "workingSetMiB", stat: "median" },
  { key: "workingSetPeak", label: "Working set, shared too, peak (MiB)", metric: "workingSetMiB", stat: "max" },
  { key: "ramDrift", label: `${RAM_LABEL} drift (MiB/min)`, metric: "privateWsMiB", stat: "driftMiBPerMin" },
  { key: "privateDrift", label: `${COMMIT_LABEL} drift (MiB/min)`, metric: "privateMiB", stat: "driftMiBPerMin", gate: "drift" },
  { key: "workingSetDrift", label: "Working set, shared too, drift (MiB/min)", metric: "workingSetMiB", stat: "driftMiBPerMin" },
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
    const bv = b.metrics[row.metric]?.[row.stat] ?? null;
    const cv = c.metrics[row.metric]?.[row.stat] ?? null;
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
  return execFileSync("wslpath", ["-w", path.resolve(p)], { windowsHide: true }).toString().trim();
}
export function toLocal(w) {
  if (process.platform === "win32") return w;
  return execFileSync("wslpath", ["-u", w], { windowsHide: true }).toString().trim();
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
/// `pws` is each one's WorkingSetPrivate, read from Win32_PerfRawData_PerfProc_Process
/// by pid (a raw figure in bytes; the tree's pids only, all processes when the tree is
/// over 32), in this same PowerShell: nothing is started for it, no window, no compiler.
/// `ms` is how long the tick took. (The first such query can take seconds, while
/// Windows loads its counters: the first sample is then late.)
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
    $pws = @{}
    $perf = if ($ids.Count -le 32) { @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter ((@($ids.ToArray()) | ForEach-Object { "IDProcess=$_" }) -join ' OR ') -Property IDProcess,WorkingSetPrivate) } else { @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess,WorkingSetPrivate) }
    foreach ($w in $perf) { if ($w -and $w.WorkingSetPrivate -ne $null) { $pws[[int]$w.IDProcess] = $w.WorkingSetPrivate } }
    foreach ($p in @(Get-Process -Id ([int[]]$ids.ToArray()))) {
      $procs += [pscustomobject]@{ pid = $p.Id; ppid = [int]$by[$p.Id].ParentProcessId; name = $p.ProcessName; path = $by[$p.Id].ExecutablePath; ws = $p.WorkingSet64; priv = $p.PrivateMemorySize64; paged = $p.PagedMemorySize64; pws = $pws[$p.Id]; handles = $p.HandleCount; threads = $p.Threads.Count }
    }
  }
  $alive = $by.ContainsKey($root)
  [Console]::Out.WriteLine((ConvertTo-Json -Compress -Depth 4 ([pscustomobject]@{ t = $t; root = $alive; ms = ((& $now) - $t); procs = @($procs) })))
  [Console]::Out.Flush()
  if (-not $alive) { $gone++; if ($gone -ge 3) { break } }
  $next += $iv; $wait = $next - (& $now)
  if ($wait -gt 0) { Start-Sleep -Milliseconds $wait } else { $next = & $now }
}`;
}

/// The environment a run gets: this one's, less every NOOBIFY_* (any case: Windows
/// names are), with `env` set over it (each name checked first; one already there in
/// another case is replaced, not doubled).
export function launchEnv(env = {}, base = process.env) {
  for (const k of Object.keys(env)) if (!ENV_NAME.test(k)) throw new UsageError(`not an environment variable's name: ${JSON.stringify(k)}`);
  const out = {};
  for (const [k, v] of Object.entries(base)) if (!/^noobify_/i.test(k) && v !== undefined) out[k] = v;
  for (const [k, v] of Object.entries(env)) {
    for (const had of Object.keys(out)) if (had.toLowerCase() === k.toLowerCase()) delete out[had];
    out[k] = String(v);
  }
  return out;
}

/// Starts `exe` with launchEnv(env) (APPDATA and LOCALAPPDATA set, no NOOBIFY_* from this
/// shell), never with a window: on Windows straight from Node, hidden (windowsHide) and
/// detached, no PowerShell in between; from WSL by Start-Process -WindowStyle Hidden
/// from a hidden PowerShell. Its pid.
export function launch({ exeWin, args = [], env = {} }) {
  const cleanEnv = launchEnv(env);
  if (!IS_WSL) {
    const child = spawn(exeWin, args, { env: cleanEnv, windowsHide: true, detached: true, stdio: "ignore" });
    // A start that fails (no such exe) is told as an event; without a listener it would
    // end this process.
    child.on("error", () => {});
    const pid = child.pid;
    if (!Number.isInteger(pid) || pid <= 0) throw new Error(`no pid from starting ${exeWin}`);
    child.unref();
    return pid;
  }
  const sets = Object.entries(env)
    .map(([k, v]) => `Set-Item -LiteralPath ('Env:' + ${psQuote(k)}) -Value ${psQuote(v)}`)
    .join("\n");
  const argList = args.length ? ` -ArgumentList ${psQuote(winCommandLine(args))}` : "";
  const script = `$ErrorActionPreference = 'Stop'
Get-ChildItem Env: | Where-Object { $_.Name -like 'NOOBIFY_*' } | ForEach-Object { Remove-Item -LiteralPath ("Env:" + $_.Name) }
${sets}
$p = Start-Process -FilePath ${psQuote(exeWin)}${argList} -WindowStyle Hidden -PassThru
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

/// One measured run. `o`: exeWin; args; env; tempLocal (deleted after, whatever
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
  const result = { pid: null, readyMs: null, firstSampleMs: null, exitedCleanly: false, forced: [], leftAlive: [], tempDeleted: false, errorLines: [], samples, metrics: [], events: [], traceMem: [], notes: [] };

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
    pid = launch({ exeWin: o.exeWin, args: o.args, env: o.env });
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
    if (o.steps) {
      // Lines said to the run in e2e-in.txt, and what it says back (see `runSteps`).
      await runSteps(
        o.steps,
        {
          send: (line) => fs.appendFileSync(o.quitFile, `${line}\n`),
          out: () => readText(o.readyFile),
          trace: () => (o.traceFile ? readText(o.traceFile) : ""),
          setPhase: (n) => (phase = n),
          hold: (ms) => hold(ms, () => !rootAlive),
          alive: () => rootAlive,
          log,
        },
        result,
      );
    } else for (const p of o.phases) {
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
  } catch (e) {
    // (What the run said last, before its profile goes: why it failed is likely there.)
    let said = "";
    try {
      said = outLines(fs.readFileSync(o.readyFile, "utf8")).slice(-12).map((l) => `  ${l.at.toFixed(2)} ${l.text}`).join("\n");
    } catch {}
    if (said && e instanceof Error) e.message += `\nlast said in e2e-out.txt:\n${said}`;
    // (And what trace.log holds of limits, YouTube and errors, read now: the profile it
    // is in is deleted next. A step that timed out waiting for a song is most often a
    // budget spent or a refusal, said there and nowhere else.)
    if (o.traceFile) {
      try {
        const text = fs.readFileSync(o.traceFile, "utf8");
        const tail = traceTail(text);
        const requests = parseTraceRequests(text);
        if (e instanceof Error) Object.assign(e, { traceTail: tail, requests });
        log(`it failed: ${String(e?.message ?? e).split("\n")[0]}`);
        log(`requests by trace.log: ${requestsSaid(requests)}`);
        log(tail.length ? `trace.log, the last ${tail.length} lines about limits, YouTube and errors:` : "trace.log has no line about limits, YouTube or errors");
        for (const l of tail) log(`  ${l}`);
      } catch {
        log("no trace.log to read");
      }
    }
    throw e;
  } finally {
    cleanupSync();
  }
  return result;
}

// ---------------------------------------------------------------- lines to the run

/// e2e-out.txt as lines: each `{ at, text }` (seconds since it began, what was said).
export function outLines(text) {
  const out = [];
  for (const line of String(text).split(/\r?\n/)) {
    const m = /^\s*([\d.]+) (.*)$/.exec(line);
    if (m) out.push({ at: Number(m[1]), text: m[2] });
  }
  return out;
}

/// The `metrics` line of src/e2e.rs (`metrics rss_mb=<n> threads=<n> handles=<n>
/// frame_ms=<n>`) as numbers; null for any other line.
export function parseMetricsLine(text) {
  const m = /^metrics rss_mb=(\d+(?:\.\d+)?) threads=(\d+) handles=(\d+) frame_ms=(\d+(?:\.\d+)?)$/.exec(String(text).trim());
  return m ? { rssMb: Number(m[1]), threads: Number(m[2]), handles: Number(m[3]), frameMs: Number(m[4]) } : null;
}

/// The ms since 1970 a line ends with (`plays <uri> <ms>`, `fetching <url> <ms>`…).
export function unixMsOf(text) {
  const m = /(\d{12,})$/.exec(String(text).trim());
  return m ? Number(m[1]) : null;
}

/// A line the run says when what it was asked fails.
export const REFUSED = /^! /;
/// What YouTube says when it holds this PC back: a live run stops at the first one.
export const BOT_CHECK = /sign in to confirm|not a bot/i;

/// Waits for a line said since line `from` that matches `want` (and is not first a line
/// that matches `failOn`). `{ line, waitedMs }`, `{ refused: line }` or `{ timedOut }`.
async function waitFor(ctx, from, want, timeoutMs, failOn = REFUSED) {
  const began = Date.now();
  for (;;) {
    for (const line of outLines(ctx.out()).slice(from)) {
      if (want.test(line.text)) return { line, waitedMs: Date.now() - began };
      if (failOn && failOn.test(line.text)) return { refused: line };
    }
    if (!ctx.alive()) return { closed: true };
    if (Date.now() - began >= timeoutMs) return { timedOut: true };
    await ctx.hold(Math.min(100, timeoutMs));
  }
}

/// Runs a scenario's steps against a run (`ctx`: send(line), out() (e2e-out.txt's text),
/// setPhase(name), hold(ms), alive(), log). Steps, in order:
///   { phase }                  samples from here on are of this phase
///   { hold: ms }               waits
///   { metrics: label }         asks `metrics`; its numbers kept under that label (a run
///                              that doesn't answer is noted, not failed)
///   { traceMem: label }        waits (timeoutMs, 8 s) for noobify's next `mem` line in
///                              trace.log (ctx.trace(), its text; one comes every 5 s)
///                              and keeps it under that label in `into.traceMem`; none
///                              in time is noted, not failed
///   { send, expect?, name? }   says a line; with `expect`, waits for a line said back
///   { expect, name? }          waits for a line said since the last line sent
/// `expect` steps take timeoutMs (15 s), failOn (a `! ` line), optional (a miss is noted).
/// What came is kept in `into.events` ({ name, line, at, unixMs, waitedMs }).
export async function runSteps(steps, ctx, into = {}) {
  into.metrics ??= [];
  into.events ??= [];
  into.notes ??= [];
  into.traceMem ??= [];
  let phase = null;
  let from = outLines(ctx.out()).length;
  const mark = () => outLines(ctx.out()).length;
  for (const st of steps) {
    if (!ctx.alive()) throw new Error(`it closed by itself before ${JSON.stringify(st.send ?? st.phase ?? st.metrics ?? st.traceMem ?? st.name ?? "a step")}`);
    if (st.phase) {
      phase = st.phase;
      ctx.setPhase(st.phase);
      ctx.log?.(`phase ${st.phase}`);
      continue;
    }
    if (st.hold != null) {
      await ctx.hold(st.hold);
      continue;
    }
    if (st.metrics) {
      const at = mark();
      ctx.send("metrics");
      const got = await waitFor(ctx, at, /^metrics /, st.timeoutMs ?? 10_000, null);
      const m = got.line && parseMetricsLine(got.line.text);
      if (m) into.metrics.push({ label: st.metrics, phase, t: Date.now(), ...m });
      else into.notes.push(`no metrics line for "${st.metrics}"`);
      continue;
    }
    if (st.traceMem) {
      const read = () => parseTraceMem(ctx.trace?.() ?? "");
      const had = read().length;
      const end = Date.now() + (st.timeoutMs ?? 8000);
      let lines = read();
      while (lines.length <= had && Date.now() < end && ctx.alive()) {
        await ctx.hold(Math.min(200, Math.max(1, end - Date.now())));
        lines = read();
      }
      if (lines.length > had) into.traceMem.push({ label: st.traceMem, phase, t: Date.now(), ...lines[lines.length - 1] });
      else into.notes.push(`no mem line in trace.log for "${st.traceMem}"`);
      continue;
    }
    if (st.send != null) {
      from = mark();
      ctx.send(st.send);
    }
    if (!st.expect) continue;
    const failOn = st.failOn === undefined ? REFUSED : st.failOn;
    let got;
    if (st.pollMs && st.send != null) {
      // Said again every pollMs until an answer matches (for what changes a moment later).
      const end = Date.now() + (st.timeoutMs ?? 15_000);
      for (;;) {
        got = await waitFor(ctx, from, st.expect, Math.max(1, Math.min(st.pollMs, end - Date.now())), failOn);
        if (got.line || got.refused || got.closed || Date.now() >= end) break;
        ctx.send(st.send);
      }
      if (!got.line && !got.refused && !got.closed) got = { timedOut: true };
    } else got = await waitFor(ctx, from, st.expect, st.timeoutMs ?? 15_000, failOn);
    const what = st.name ?? st.send ?? String(st.expect);
    if (got.line) {
      into.events.push({ name: what, line: got.line.text, at: got.line.at, unixMs: unixMsOf(got.line.text), waitedMs: got.waitedMs, phase });
      continue;
    }
    const why = got.refused ? `it said "${got.refused.text}"` : got.closed ? "it closed" : `nothing like ${st.expect} within ${((st.timeoutMs ?? 15_000) / 1000).toFixed(0)} s`;
    if (st.optional && !got.closed) {
      into.notes.push(`${what}: ${why}`);
      continue;
    }
    throw new Error(`${what}: ${why}`);
  }
  return into;
}

// ---------------------------------------------------------------- media for the run

/// A WAV of `secs` seconds (44.1 kHz, 16-bit, stereo): a tone of `hz` that swells and
/// fades four times a second, so the visualiser has something to show. Pure Node.
export function wavBytes(secs, hz = 440, rate = 44100) {
  const frames = Math.max(1, Math.round(secs * rate));
  const data = frames * 4;
  const b = Buffer.alloc(44 + data);
  b.write("RIFF", 0, "ascii");
  b.writeUInt32LE(36 + data, 4);
  b.write("WAVE", 8, "ascii");
  b.write("fmt ", 12, "ascii");
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20); // PCM
  b.writeUInt16LE(2, 22); // stereo
  b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 4, 28);
  b.writeUInt16LE(4, 32);
  b.writeUInt16LE(16, 34);
  b.write("data", 36, "ascii");
  b.writeUInt32LE(data, 40);
  for (let i = 0; i < frames; i++) {
    const t = i / rate;
    const v = Math.round(Math.sin(2 * Math.PI * hz * t) * (0.25 + 0.2 * Math.sin(2 * Math.PI * 4 * t)) * 32767);
    b.writeInt16LE(v, 44 + i * 4);
    b.writeInt16LE(v, 46 + i * 4);
  }
  return b;
}

/// ffmpeg, if one runs: `given` (--ffmpeg), else the one on PATH. null when none does.
export function findFfmpeg(given, run = spawnSync) {
  for (const cand of given ? [given] : ["ffmpeg", "ffmpeg.exe"]) {
    try {
      const r = run(cand, ["-hide_banner", "-version"], { windowsHide: true, stdio: ["ignore", "pipe", "ignore"], timeout: 15_000 });
      if (r.status === 0) return cand;
    } catch {}
  }
  return null;
}

/// ffmpeg's arguments for a made-up video of `secs` seconds, `w`×`h` at `fps`, H.264 as
/// a music video's usually is, with no sound (a video's picture comes on its own).
export function videoArgs(out, { secs = 40, w = 1920, h = 1080, fps = 30 } = {}) {
  return ["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-f", "lavfi", "-i", `testsrc2=size=${w}x${h}:rate=${fps}`, "-t", String(secs), "-an", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-g", String(fps * 2), "-b:v", "4000k", "-movflags", "+faststart", out];
}

/// The songs and the video a scenario plays, made in `dirLocal` (deleted by whoever made
/// it): two songs (the second an MP3 when ffmpeg is there, else a WAV), a song to stream,
/// and, with `video`, a 1920x1080 H.264 MP4 (ffmpeg needed). Paths as noobify takes them.
export function makeMedia(dirLocal, { video = false, ffmpeg = null, songS = 90, videoS = 40 } = {}) {
  fs.mkdirSync(dirLocal, { recursive: true });
  const win = (p) => (canRunWindows ? toWin(p) : p);
  const out = { dir: dirLocal, ffmpeg, files: {} };
  const put = (name, bytes) => {
    const p = path.join(dirLocal, name);
    fs.writeFileSync(p, bytes);
    return p;
  };
  out.files.songA = put("bench-song-a.wav", wavBytes(songS, 440));
  out.files.stream = put("bench-stream.wav", wavBytes(songS, 330));
  const wavB = put("bench-song-b.wav", wavBytes(songS, 550));
  out.files.songB = wavB;
  const ff = (args) => spawnSync(ffmpeg, args, { windowsHide: true, stdio: ["ignore", "ignore", "pipe"], timeout: 180_000 });
  if (ffmpeg) {
    const mp3 = path.join(dirLocal, "bench-song-b.mp3");
    if (ff(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i", win(wavB), "-c:a", "libmp3lame", "-b:a", "192k", win(mp3)]).status === 0 && fs.existsSync(mp3)) out.files.songB = mp3;
  }
  if (video) {
    if (!ffmpeg) throw new UsageError("music videos are made with ffmpeg: none runs here (--ffmpeg <path>)");
    const mp4 = path.join(dirLocal, "bench-video-1080p.mp4");
    const r = ff(videoArgs(win(mp4), { secs: videoS }));
    if (r.status !== 0 || !fs.existsSync(mp4)) throw new Error(`ffmpeg couldn't make the video: ${String(r.stderr ?? r.error ?? "").slice(0, 400)}`);
    out.files.video = mp4;
  }
  out.win = Object.fromEntries(Object.entries(out.files).map(([k, p]) => [k, win(p)]));
  return out;
}

/// An HTTP server on this PC's own loopback (127.0.0.1, a port of its choosing) serving
/// `files` ({ "/path": local file }): GET and HEAD, whole or by `Range: bytes=`. Every
/// request is kept in `requests`. `close()` ends it and every connection it has.
export async function startMediaServer(files) {
  const routes = new Map(Object.entries(files));
  const requests = [];
  const sockets = new Set();
  const server = http.createServer((req, res) => {
    const file = routes.get(new URL(req.url, "http://127.0.0.1").pathname);
    requests.push({ method: req.method, url: req.url, range: req.headers.range ?? null });
    if (req.method !== "GET" && req.method !== "HEAD") {
      res.writeHead(405, { Allow: "GET, HEAD" }).end();
      return;
    }
    if (!file) {
      res.writeHead(404).end();
      return;
    }
    const size = fs.statSync(file).size;
    const type = file.endsWith(".mp3") ? "audio/mpeg" : file.endsWith(".mp4") ? "video/mp4" : "audio/wav";
    let [start, end, status] = [0, size - 1, 200];
    const range = req.headers.range;
    if (range) {
      const m = /^bytes=(\d*)-(\d*)$/.exec(range.trim());
      const a = m && m[1] !== "" ? Number(m[1]) : null;
      const z = m && m[2] !== "" ? Number(m[2]) : null;
      if (!m || (a == null && z == null) || (a != null && a >= size) || (a != null && z != null && z < a)) {
        res.writeHead(416, { "Content-Range": `bytes */${size}` }).end();
        return;
      }
      [start, end, status] = a == null ? [Math.max(0, size - z), size - 1, 206] : [a, Math.min(z ?? size - 1, size - 1), 206];
    }
    const headers = { "Content-Type": type, "Content-Length": end - start + 1, "Accept-Ranges": "bytes" };
    if (status === 206) headers["Content-Range"] = `bytes ${start}-${end}/${size}`;
    res.writeHead(status, headers);
    if (req.method === "HEAD") {
      res.end();
      return;
    }
    fs.createReadStream(file, { start, end }).pipe(res);
  });
  server.on("connection", (s) => {
    sockets.add(s);
    s.on("close", () => sockets.delete(s));
  });
  await new Promise((ok, no) => server.once("error", no).listen(0, "127.0.0.1", ok));
  const { port } = server.address();
  let closed = null;
  return {
    port,
    requests,
    url: (p) => `http://127.0.0.1:${port}${p}`,
    close: () =>
      (closed ??= new Promise((ok) => {
        server.close(() => ok());
        for (const s of sockets) s.destroy();
      })),
  };
}

// ---------------------------------------------------------------- scenarios with media

/// Tier A: the scenarios `matrix` runs, all sealed (nothing leaves this PC).
export const TIER_A = ["idle", "local-media", "stream-audio", "music-video", "mixed-soak"];
export const MEDIA = ["local-media", "stream-audio", "music-video", "mixed-soak"];
/// What `matrix` may be asked for by --scenarios: Tier A (its default), and mv-cycles.
export const MATRIX_SCENARIOS = [...TIER_A, "mv-cycles"];
/// A song's sound starting (src/e2e.rs's `watch`).
const PLAYS = /^plays (?!- )\S+ \d+$/;
/// At most this many links a live run plays (Tier B), whatever it is asked.
export const LIVE_MAX_URLS = 2;

/// Waits before and after: what a scenario's run is measured against (`baseline`, its
/// metrics), and what it comes back to once stopped (`recovery`, then `recovered`).
const head = (d, name) => [{ phase: "baseline" }, { hold: d.baselineS * 1000 }, { metrics: "baseline" }, { phase: name }];
const tail = (d) => [{ metrics: "before-stop" }, { phase: "stop" }, { send: "stop", expect: /^stopped$/, name: "stopped" }, { phase: "recovery" }, { hold: d.recoverS * 1000 }, { metrics: "recovered" }];

const local = (m, d, share) => [
  { send: `playfiles ${m.songA}|${m.songB}`, expect: PLAYS, timeoutMs: 30_000, name: "plays-local" },
  { send: "viz aurora", expect: /^viz aurora$/, name: "viz-aurora" },
  { hold: d.activeS * 1000 * share * 0.4 },
  { metrics: "local" },
  { send: "seek 20000", expect: /^seeked \d+$/, name: "seek-local" },
  // (The play button pressed and pressed again: said only in `status`, once the player
  // has taken the press, so `status` is asked again until it says so.)
  { send: "pause" },
  { send: "status", expect: /^status \{.*"paused":true/, pollMs: 300, timeoutMs: 5000, name: "paused" },
  { send: "resume" },
  { send: "status", expect: /^status \{.*"paused":false/, pollMs: 300, timeoutMs: 5000, name: "resumed" },
  { hold: d.activeS * 1000 * share * 0.3 },
  { send: "next", expect: PLAYS, timeoutMs: 30_000, name: "plays-next" },
  { hold: d.activeS * 1000 * share * 0.3 },
];
const stream = (m, d, share) => [
  { send: `playurl ${m.streamUrl} Bench Stream`, expect: /^fetching \S+ \d+$/, name: "fetching" },
  { expect: /^fetched \S+ \d+ \d+$/, timeoutMs: 30_000, name: "fetched" },
  { expect: PLAYS, timeoutMs: 30_000, name: "plays-stream" },
  { hold: d.activeS * 1000 * share * 0.4 },
  { metrics: "stream" },
  { send: "seek 15000", expect: /^seeked \d+$/, name: "seek-stream" },
  { hold: d.activeS * 1000 * share * 0.3 },
  { send: "seek 5000", expect: /^seeked \d+$/, name: "seek-stream-back" },
  { hold: d.activeS * 1000 * share * 0.3 },
];
const video = (m, d, share, withSong = true) => [
  ...(withSong ? [{ send: `playfiles ${m.songA}`, expect: PLAYS, timeoutMs: 30_000, name: "plays-under-video" }] : []),
  { send: `playvideo 1920x1080@30 ${m.video}`, expect: /^video started \d+$/, name: "video-started" },
  { expect: /^video shows \d+x\d+ \d+$/, timeoutMs: 45_000, failOn: /^(! |video failed$)/, name: "video-shows" },
  { hold: d.activeS * 1000 * share * 0.5 },
  { metrics: "video" },
  { hold: d.activeS * 1000 * share * 0.5 },
  { send: "status", expect: /^status \{/, name: "video-status" },
  { send: "video off", expect: /^video off \d+$/, name: "video-off" },
];

/// The steps of a scenario with media (`m`: noobify's paths and the stream's link; `d`:
/// baselineS, activeS, recoverS), and the latencies worth reporting (from, to: events).
export function mediaSteps(name, m, d) {
  const plans = {
    "local-media": () => [...local(m, d, 1)],
    "stream-audio": () => [...stream(m, d, 1)],
    "music-video": () => [...video(m, d, 1)],
    "mixed-soak": () => [...local(m, d, 0.3), ...stream(m, d, 0.3), ...video(m, d, 0.4, false), { send: "viz aurora", expect: /^viz aurora$/, name: "viz-aurora-again" }, { hold: 2000 }],
  };
  if (!plans[name]) throw new UsageError(`no media scenario ${name}`);
  return [...head(d, name), ...plans[name](), ...tail(d)];
}

/// mv-cycles: one noobify, idle first (`baseline`), then `cycles` times a music video
/// started, shown `playS` seconds (`play-<n>`), let go, left `settleS` seconds
/// (`settle-<n>`), then measured (`settled-<n>`: 2 s of samples, `metrics`, and
/// noobify's next `mem` line, so that line is of at least 2 s after the settling).
/// It ends as the media scenarios do (`recovery`, `recovered`), so their gates hold
/// here too. No song plays under it: the baseline is noobify idle. `m.video`: the file.
export function mvCycleSteps(m, d, { cycles = 5, playS = 5, settleS = 5 } = {}) {
  const steps = [{ phase: "baseline" }, { hold: d.baselineS * 1000 }, { metrics: "baseline" }, { traceMem: "baseline" }];
  for (let n = 1; n <= cycles; n++) {
    steps.push(
      { phase: `play-${n}` },
      { send: `playvideo 1920x1080@30 ${m.video}`, expect: /^video started \d+$/, name: `video-started-${n}` },
      { expect: /^video shows \d+x\d+ \d+$/, timeoutMs: 45_000, failOn: /^(! |video failed$)/, name: `video-shows-${n}` },
      { hold: playS * 1000 },
      { metrics: `play-${n}` },
      { send: "status", expect: /^status \{/, name: `video-status-${n}` },
      { send: "video off", expect: /^video off \d+$/, name: `video-off-${n}` },
      { phase: `settle-${n}` },
      { hold: settleS * 1000 },
      { phase: `settled-${n}` },
      { hold: 2000 },
      { metrics: `settled-${n}` },
      { traceMem: `settled-${n}` },
    );
  }
  steps.push({ phase: "recovery" }, { hold: d.recoverS * 1000 }, { metrics: "recovered" });
  return steps;
}

/// The figures a cycle run is judged by. `unit`: what the tolerance is in (MiB, or a
/// count). `from`: the sampler's medians of a snapshot's phase, the `metrics` line, or
/// noobify's own `mem` line.
export const CYCLE_FIGURES = [
  { key: "privateWsMiB", label: `${RAM_LABEL} MiB`, unit: "MiB", from: "samples" },
  { key: "privateMiB", label: `${COMMIT_LABEL} MiB`, unit: "MiB", from: "samples" },
  { key: "handles", label: "Handles", unit: "count", from: "metrics" },
  { key: "threads", label: "Threads", unit: "count", from: "metrics" },
  { key: "traceInRamMiB", label: "noobify's own: in RAM MiB", unit: "MiB", from: "trace", field: "inRamMiB" },
  { key: "traceHeapsMiB", label: "noobify's own: heaps MiB", unit: "MiB", from: "trace", field: "heapsMiB" },
  { key: "traceTexturesMiB", label: "noobify's own: textures MiB", unit: "MiB", from: "trace", field: "texturesMiB" },
];
/// How many handles or threads more, first cycle to last, still count as none.
export const CYCLE_COUNT_TOLERANCE = 8;

/// A one-time cost told from a leak, for one figure: `baseline`, then its value after
/// each cycle (`values`). `firstDelta`: cycle 1 − baseline (what the first video costs,
/// once). `deltas`: each cycle − the one before (the first: − baseline). `slope`: last
/// cycle − cycle 1; `perCycle`: that over the cycles between. Verdicts: within
/// `tolerance` of no slope, `plateau` when the first cycle cost more than the tolerance
/// and `flat` when it didn't; over it, `leak` when every cycle after the first grew and
/// `grew` when only some did (noise, or a cache filling); under −tolerance, `shrinking`;
/// `n/a` with fewer than two cycles measured.
export function plateauOrLeak(baseline, values, tolerance) {
  const ok = (x) => x != null && Number.isFinite(x);
  const deltas = values.map((v, i) => {
    const before = i === 0 ? baseline : values[i - 1];
    return ok(v) && ok(before) ? v - before : null;
  });
  const first = values[0];
  const last = values[values.length - 1];
  const out = { baseline: ok(baseline) ? baseline : null, values, deltas, firstDelta: deltas[0] ?? null, slope: null, perCycle: null, tolerance, verdict: "n/a" };
  if (values.length < 2 || !values.every(ok)) return out;
  out.slope = last - first;
  out.perCycle = out.slope / (values.length - 1);
  if (Math.abs(out.slope) <= tolerance) out.verdict = out.firstDelta != null && out.firstDelta > tolerance ? "plateau" : "flat";
  else if (out.slope < 0) out.verdict = "shrinking";
  else out.verdict = deltas.slice(1).every((d) => d > 0) ? "leak" : "grew";
  return out;
}

/// A cycle run's snapshots (`baseline`, then `settled-<n>` of each cycle: the medians
/// of that phase's samples, its `metrics` line, noobify's `mem` line, the pictures the
/// cycle's video showed) and each figure's `plateauOrLeak`. `verdict` is RAM's (the
/// private working set), the commit's where RAM wasn't read; `invalid` when a cycle's
/// video showed fewer than 2 pictures (nothing was played, so nothing was measured).
export function cyclesOf({ phases = {}, metrics = [], traceMem = [], events = [], cycles = 5, toleranceMiB = 5 } = {}) {
  const snap = (label, n) => {
    const ph = phases[label]?.metrics ?? {};
    const line = metrics.find((x) => x.label === label) ?? null;
    const trace = traceMem.find((x) => x.label === label) ?? null;
    const off = n ? events.find((e) => e.name === `video-off-${n}`) : null;
    const shown = off ? Number(/^video off (\d+)$/.exec(off.line)?.[1] ?? NaN) : null;
    return {
      label,
      cycle: n,
      privateWsMiB: ph.privateWsMiB?.median ?? null,
      privateMiB: ph.privateMiB?.median ?? null,
      workingSetMiB: ph.workingSetMiB?.median ?? null,
      handles: line?.handles ?? null,
      threads: line?.threads ?? null,
      rssMb: line?.rssMb ?? null,
      trace: trace && { s: trace.s, inRamMiB: trace.inRamMiB, privateMiB: trace.privateMiB, heapsMiB: trace.heapsMiB, texturesMiB: trace.texturesMiB ?? null, fontMiB: trace.fontMiB ?? null, pictures: trace.pictures ?? null, picturesMiB: trace.picturesMiB ?? null, texturesMade: trace.texturesMade ?? null },
      picturesShown: n ? (Number.isFinite(shown) ? shown : null) : null,
    };
  };
  const baseline = snap("baseline", 0);
  const list = [];
  for (let n = 1; n <= cycles; n++) list.push(snap(`settled-${n}`, n));
  const of = (s, f) => (f.from === "trace" ? s.trace?.[f.field] ?? null : s[f.key]);
  const figures = {};
  for (const f of CYCLE_FIGURES) figures[f.key] = { label: f.label, unit: f.unit, ...plateauOrLeak(of(baseline, f), list.map((s) => of(s, f)), f.unit === "MiB" ? toleranceMiB : CYCLE_COUNT_TOLERANCE) };
  const notPlayed = list.filter((s) => !(s.picturesShown >= 2)).map((s) => s.cycle);
  const judged = figures.privateWsMiB.verdict !== "n/a" ? "privateWsMiB" : "privateMiB";
  return {
    cycles,
    toleranceMiB,
    countTolerance: CYCLE_COUNT_TOLERANCE,
    baseline,
    snapshots: list,
    figures,
    notPlayed,
    judgedBy: judged,
    verdict: notPlayed.length ? "invalid" : figures[judged].verdict,
  };
}

/// A cycle run as a table and what it says, RAM and commit each under its own name.
export function cyclesMarkdown(c, { label = null, sha = null } = {}) {
  const lines = [
    `### noobify music video cycles${label || sha ? `: ${[label, sha?.slice(0, 9)].filter(Boolean).join(" @ ")}` : ""} (${c.cycles} × play → video off → settle, one noobify, sealed)`,
    "",
    `| Snapshot | ${RAM_LABEL} MiB | Δ | ${COMMIT_LABEL} MiB | Δ | Handles | Δ | Threads | noobify's own: in RAM | heaps | textures | Pictures shown |`,
    "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
  ];
  const int = (x) => (x == null ? "—" : String(x));
  const row = (s, i) => {
    const d = (k) => (i < 0 ? "—" : signed(c.figures[k].deltas[i], k.endsWith("MiB") ? 1 : 0));
    return `| ${s.cycle ? `after cycle ${s.cycle}` : "baseline (idle)"} | ${fmt(s.privateWsMiB)} | ${d("privateWsMiB")} | ${fmt(s.privateMiB)} | ${d("privateMiB")} | ${int(s.handles)} | ${d("handles")} | ${int(s.threads)} | ${fmt(s.trace?.inRamMiB, 0)} | ${fmt(s.trace?.heapsMiB, 0)} | ${fmt(s.trace?.texturesMiB)} | ${int(s.picturesShown)} |`;
  };
  lines.push(row(c.baseline, -1));
  c.snapshots.forEach((s, i) => lines.push(row(s, i)));
  lines.push("", `| Figure | First cycle − baseline (one-time) | Cycle ${c.cycles} − cycle 1 (slope) | Per cycle | Tolerance | Verdict |`, "|---|---:|---:|---:|---:|---|");
  for (const f of Object.values(c.figures)) {
    const digits = f.unit === "MiB" ? 1 : 0;
    lines.push(`| ${f.label} | ${signed(f.firstDelta, digits)} | ${signed(f.slope, digits)} | ${signed(f.perCycle, 2)} | ±${f.tolerance} | ${f.verdict} |`);
  }
  const said = {
    plateau: "a one-time plateau: the first video costs it once, later cycles add nothing beyond the tolerance",
    flat: "flat: nothing beyond the tolerance is kept, by the first video or by later ones",
    leak: "a per-cycle leak: every cycle after the first kept more",
    grew: "grew from cycle 1 to the last, but not at every cycle: unclear, run more cycles",
    shrinking: "less after the last cycle than after the first",
    invalid: `not measured: no pictures were shown in cycle ${c.notPlayed.join(", ")}`,
    "n/a": "not measured",
  };
  lines.push("", `**${c.verdict.toUpperCase()}** by ${c.judgedBy === "privateWsMiB" ? RAM_LABEL : COMMIT_LABEL}: ${said[c.verdict]}.`);
  return lines.join("\n");
}

export const LATENCIES = [
  { name: "stream fetch → plays (ms)", from: "fetching", to: "plays-stream" },
  { name: "video started → first picture (ms)", from: "video-started", to: "video-shows" },
  { name: "live 1 picked → plays (ms)", from: "picked-1", to: "plays-live-1" },
  { name: "live 2 picked → plays (ms)", from: "picked-2", to: "plays-live-2" },
  { name: "live 1 video → first picture (ms)", from: "video-started-1", to: "video-shows-1" },
  { name: "live 2 video → first picture (ms)", from: "video-started-2", to: "video-shows-2" },
];

/// Each latency both of whose events came, in ms (by the run's own clock, ms since 1970).
export function latencies(events) {
  const at = (n) => events.find((e) => e.name === n)?.unixMs ?? null;
  return LATENCIES.map((l) => ({ ...l, ms: at(l.from) != null && at(l.to) != null ? at(l.to) - at(l.from) : null })).filter((l) => l.ms != null);
}

/// The id of a YouTube upload a `https://` link is to (youtube.com, music.youtube.com,
/// m.youtube.com, youtu.be, as src/e2e.rs's `link_of` takes them); null for any other.
export function youtubeIdOf(url) {
  let u;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  if (u.protocol !== "https:" || u.username || u.password || u.port) return null;
  const host = u.hostname.toLowerCase();
  const id = host === "youtu.be" ? u.pathname.slice(1) : ["www.youtube.com", "youtube.com", "m.youtube.com", "music.youtube.com"].includes(host) && u.pathname === "/watch" ? u.searchParams.get("v") : null;
  return id && /^[A-Za-z0-9_-]{11}$/.test(id) ? id : null;
}

/// Tier B's links, checked before anything starts: one or two (`LIVE_MAX_URLS`), each
/// `https://` to a YouTube upload. Each as { url, id } (the link noobify is given is
/// `https://www.youtube.com/watch?v=<id>`, nothing else of what was passed).
export function checkLiveUrls(urls) {
  const list = [urls ?? []].flat();
  if (!list.length) throw new UsageError("--live-stream wants a link");
  if (list.length > LIVE_MAX_URLS) throw new UsageError(`--live-stream: at most ${LIVE_MAX_URLS} links a run (YouTube's checks are few), not ${list.length}`);
  return list.map((url) => {
    if (!/^https:\/\//i.test(url)) throw new UsageError(`--live-stream takes https:// links only, not ${JSON.stringify(url)}`);
    const id = youtubeIdOf(url);
    if (!id) throw new UsageError(`--live-stream: not a link to a YouTube upload: ${JSON.stringify(url)}`);
    return { url: `https://www.youtube.com/watch?v=${id}`, id };
  });
}

/// Tier B's steps: each link played as a song from YouTube (and, with `mv`, its picture
/// fetched as a music video's), measured, then stopped. A refusal, or YouTube asking to
/// confirm this isn't a bot, ends it at once: nothing more is asked.
export function liveSteps(links, d, mv) {
  const stop = { failOn: new RegExp(`${REFUSED.source}|${BOT_CHECK.source}`, "i") };
  const share = d.activeS * 1000 / links.length;
  const steps = [...head(d, "live-stream")];
  links.forEach(({ url, id }, i) => {
    const n = i + 1;
    steps.push({ send: `playurl ${url} Live ${n}`, expect: /^picked youtube:\S+ \d+$/, name: `picked-${n}`, ...stop });
    steps.push({ expect: PLAYS, timeoutMs: 90_000, name: `plays-live-${n}`, ...stop });
    if (mv) {
      steps.push({ send: `playvideo youtube:${id}`, expect: /^video started \d+$/, name: `video-started-${n}`, ...stop });
      steps.push({ expect: /^video shows \d+x\d+ \d+$/, timeoutMs: 60_000, name: `video-shows-${n}`, optional: true, failOn: new RegExp(`${stop.failOn.source}|^video failed$`, "i") });
    }
    steps.push({ hold: share }, { metrics: `live-${n}` });
    if (mv) steps.push({ send: "video off", expect: /^video off \d+$/, name: `video-off-${n}` });
  });
  return [...steps, ...tail(d)];
}

// ---------------------------------------------------------------- recovery

/// What a run with metrics took back once stopped: the `metrics` before playing
/// (`baseline`), after stopping and settling (`recovered`), the highest of those between
/// (`peak`), and the differences after − before (`delta`: private memory by the medians
/// of the `baseline` and `recovery` phases' samples; the rest by the metrics lines).
export function recoveryOf(phases, metrics = []) {
  const snap = (l) => metrics.find((m) => m.label === l) ?? null;
  const base = snap("baseline");
  const after = snap("recovered");
  const between = metrics.filter((m) => m.label !== "baseline" && m.label !== "recovered");
  const max = (k) => (between.length ? between.reduce((a, m) => Math.max(a, m[k]), -Infinity) : null);
  const pb = phases?.baseline?.metrics.privateMiB.median ?? null;
  const pr = phases?.recovery?.metrics.privateMiB.median ?? null;
  // (RAM, the private working set, by the same two phases; null where it wasn't read.)
  const wb = phases?.baseline?.metrics.privateWsMiB?.median ?? null;
  const wr = phases?.recovery?.metrics.privateWsMiB?.median ?? null;
  const d = (k) => (base && after ? after[k] - base[k] : null);
  return {
    baseline: base,
    recovered: after,
    peak: { rssMb: max("rssMb"), threads: max("threads"), handles: max("handles"), frameMs: max("frameMs") },
    privateBaselineMiB: pb,
    privateRecoveredMiB: pr,
    privateWsBaselineMiB: wb,
    privateWsRecoveredMiB: wr,
    delta: { privateMiB: pb != null && pr != null ? pr - pb : null, rssMb: d("rssMb"), threads: d("threads"), handles: d("handles"), privateWsMiB: wb != null && wr != null ? wr - wb : null },
  };
}

/// The recovery's gates ({ maxRecoveryMb, maxThreadLeak, maxHandleLeak }, each
/// optional): `fail` when a delta is over its gate, `pass` when all held, `info` with no
/// gates (or no recovery measured: its gates are then noted, not failed).
export function recoveryVerdict(rec, gates = {}) {
  const held = [
    ["private Δ MiB", rec?.delta.privateMiB, gates.maxRecoveryMb],
    ["threads Δ", rec?.delta.threads, gates.maxThreadLeak],
    ["handles Δ", rec?.delta.handles, gates.maxHandleLeak],
  ].filter(([, , limit]) => limit != null);
  if (!held.length) return { status: "info", why: [] };
  const why = [];
  let status = "pass";
  for (const [what, value, limit] of held) {
    if (value == null) why.push(`${what}: not measured`);
    else if (value > limit) {
      status = "fail";
      why.push(`${what} ${fmt(value)} > ${limit}`);
    }
  }
  return { status, why };
}

// ---------------------------------------------------------------- measure

export const PAGES =["album", "artist", "merged", "channel", "liked", "dig", "playlist"];

/// A scenario as noobify's switches and the name of its phase. (mv-cycles' main phase
/// is its last snapshot, `settled-<cycles>`: what is left once all of them are done.)
export function scenario(name, { cycles = 5 } = {}) {
  if (name === "idle") return { args: [], phase: "idle-soak" };
  if (name === "mv-cycles") return { args: [], phase: `settled-${cycles}`, media: true, video: true, stream: false, cycles };
  // (Media scenarios are sealed too: their stream is this PC's own loopback.)
  if (MEDIA.includes(name)) return { args: [], phase: name, media: true, video: name === "music-video" || name === "mixed-soak", stream: name === "stream-audio" || name === "mixed-soak" };
  if (name === "live-stream") throw new UsageError("live-stream runs only with --live-stream <https link> (Tier B, never by default)");
  if (name === "soak") return { args: ["--soak"], phase: "soak" };
  if (name === "soak-pages") return { args: ["--soak", "pages"], phase: "soak-pages" };
  if (name === "soak-songs") return { args: ["--soak", "songs"], phase: "soak-songs" };
  const m = /^page:(.+)$/.exec(name ?? "");
  if (m && PAGES.includes(m[1])) return { args: ["--page", m[1]], phase: `page-${m[1]}` };
  throw new UsageError(`unknown --scenario ${name}: idle, ${MEDIA.join(", ")}, mv-cycles, soak, soak-pages, soak-songs, page:${PAGES.join("|")}`);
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

/// Options measure and matrix share: the run's timing, media, recovery gates.
const RUN_OPTIONS = {
  "soak-s": { type: "string" },
  "settle-s": { type: "string" },
  "interval-ms": { type: "string" },
  "ready-timeout-s": { type: "string" },
  "quit-timeout-s": { type: "string" },
  "timeout-s": { type: "string" },
  "baseline-s": { type: "string" },
  "active-s": { type: "string" },
  "recover-s": { type: "string" },
  cycles: { type: "string" },
  "cycle-play-s": { type: "string" },
  "cycle-settle-s": { type: "string" },
  "cycle-tolerance-mb": { type: "string" },
  ffmpeg: { type: "string" },
  "max-recovery-mb": { type: "string" },
  "max-thread-leak": { type: "string" },
  "max-handle-leak": { type: "string" },
  label: { type: "string" },
  sha: { type: "string" },
  "allow-concurrent": { type: "boolean" },
};

function runOptions(v) {
  const o = {
    soakS: num(v["soak-s"], "--soak-s", { min: 1 }) ?? 60,
    settleS: num(v["settle-s"], "--settle-s") ?? 5,
    intervalMs: num(v["interval-ms"], "--interval-ms", { min: 100, integer: true }) ?? 500,
    readyTimeoutS: num(v["ready-timeout-s"], "--ready-timeout-s", { min: 1 }) ?? 60,
    quitTimeoutS: num(v["quit-timeout-s"], "--quit-timeout-s", { min: 1 }) ?? 15,
    baselineS: num(v["baseline-s"], "--baseline-s", { min: 1 }) ?? 5,
    activeS: num(v["active-s"], "--active-s", { min: 5 }) ?? 20,
    recoverS: num(v["recover-s"], "--recover-s", { min: 1 }) ?? 10,
    cycles: num(v.cycles, "--cycles", { min: 2, integer: true }) ?? 5,
    cyclePlayS: num(v["cycle-play-s"], "--cycle-play-s", { min: 1 }) ?? 5,
    cycleSettleS: num(v["cycle-settle-s"], "--cycle-settle-s", { min: 1 }) ?? 5,
    cycleToleranceMb: num(v["cycle-tolerance-mb"], "--cycle-tolerance-mb") ?? 5,
    ffmpeg: v.ffmpeg ?? null,
    recoveryGates: {
      maxRecoveryMb: num(v["max-recovery-mb"], "--max-recovery-mb", { min: -Infinity }),
      maxThreadLeak: num(v["max-thread-leak"], "--max-thread-leak", { min: -Infinity }),
      maxHandleLeak: num(v["max-handle-leak"], "--max-handle-leak", { min: -Infinity }),
    },
    label: v.label ?? null,
    sha: v.sha ?? null,
    allowConcurrent: !!v["allow-concurrent"],
  };
  o.timeoutArg = num(v["timeout-s"], "--timeout-s", { min: 1 });
  return o;
}

/// The whole run's time limit: as given, else the run's own waits and some to spare.
function timeoutFor(o) {
  if (o.timeoutArg != null) return o.timeoutArg;
  // (A cycle: its play and settle, 2 s of snapshot, up to 8 s for a `mem` line, and the
  // lines said between.)
  const own = o.plan.cycles ? o.baselineS + o.plan.cycles * (o.cyclePlayS + o.cycleSettleS + 15) + o.recoverS + 180 : o.plan.media || o.plan.live ? o.baselineS + o.activeS + o.recoverS + 180 : o.soakS;
  return o.readyTimeoutS + o.settleS + own + o.quitTimeoutS + 60;
}

export function parseMeasure(argv) {
  const v = parse(argv, {
    exe: { type: "string" },
    bin: { type: "string" },
    out: { type: "string" },
    scenario: { type: "string" },
    "live-stream": { type: "string", multiple: true },
    "live-mv": { type: "boolean" },
    "live-budget": { type: "string" },
    ...RUN_OPTIONS,
  });
  // (--bin is another name for --exe.)
  if (v.exe && v.bin) throw new UsageError("--exe and --bin are the same switch: give one");
  v.exe ??= v.bin;
  if (!v.exe) throw new UsageError("measure needs --exe <noobify.exe>");
  if (!v.out) throw new UsageError("measure needs --out <report.json>");
  const o = { exe: v.exe, out: v.out, ...runOptions(v) };
  if (v["live-stream"]) {
    // Tier B: only ever when asked for, by its own switch.
    if (v.scenario && v.scenario !== "live-stream") throw new UsageError("--live-stream is a scenario of its own: leave out --scenario");
    o.liveLinks = checkLiveUrls(v["live-stream"]);
    o.liveMv = !!v["live-mv"];
    o.liveBudget = num(v["live-budget"], "--live-budget", { min: 1, integer: true }) ?? 10;
    if (o.liveBudget > 30) throw new UsageError("--live-budget: at most 30 (the most a test run may ask of YouTube in an hour)");
    o.scenario = "live-stream";
    // (--no-home-fetch, src/args.rs: Home is the page every start loads, and its rows and
    // covers would spend the budget before the link is played. Only ever with --net: a
    // sealed run's Home asks nothing as it is.)
    o.plan = { args: ["--net", "--net-budget", String(o.liveBudget), "--no-home-fetch"], phase: "live-stream", live: true };
  } else {
    if (v["live-mv"] || v["live-budget"]) throw new UsageError("--live-mv and --live-budget go with --live-stream <https link>");
    o.scenario = v.scenario ?? "idle";
    o.plan = scenario(o.scenario, { cycles: o.cycles });
  }
  o.timeoutS = timeoutFor(o);
  return o;
}

/// The scenario steps of `o` (`m`: the media's paths and the stream's link, if any).
/// Every run asks `metrics` before and after its main phase.
export function stepsFor(o, m = null) {
  const d = { baselineS: o.baselineS, activeS: o.activeS, recoverS: o.recoverS };
  if (o.plan.live) return liveSteps(o.liveLinks, d, o.liveMv);
  if (o.plan.cycles) return mvCycleSteps(m, d, { cycles: o.plan.cycles, playS: o.cyclePlayS ?? 5, settleS: o.cycleSettleS ?? 5 });
  if (o.plan.media) return mediaSteps(o.scenario, m, d);
  return [{ metrics: "baseline" }, { phase: o.plan.phase }, { hold: o.soakS * 1000 }, { metrics: "end" }];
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
  let requests = null;
  const stat = fs.statSync(exeLocal);
  const target = { exe: exeWin, exeBytes: stat.size, exeModified: stat.mtime.toISOString(), sha256: sha256File(exeLocal), gitSha: o.sha ?? git(["rev-parse", "HEAD"]), gitShaFrom: o.sha ? "--sha" : "this checkout's HEAD", gitBranch: git(["rev-parse", "--abbrev-ref", "HEAD"]), gitDirty: o.sha ? null : (git(["status", "--porcelain", "--untracked-files=no"]) ?? "") !== "" };
  const log = (...w) => io.error(`[bench-ram] ${w.join(" ")}`);
  // The media it plays (made here, in its own temp folder, unless matrix made them for
  // every run), and the loopback server its stream comes from: gone however it ends.
  let media = o.media ?? null;
  let server = null;
  let steps;
  try {
    if (o.plan.media && !media) media = makeMedia(path.join(tempLocal, "media"), { video: o.plan.video, ffmpeg: findFfmpeg(o.ffmpeg), videoS: Math.max(30, o.activeS * 2 + 10) });
    if (o.plan.stream) {
      server = await startMediaServer({ "/bench-stream.wav": media.files.stream });
      log(`stream served at ${server.url("/bench-stream.wav")}`);
    }
    steps = stepsFor(o, media && { ...media.win, streamUrl: server?.url("/bench-stream.wav") });
  } catch (e) {
    await server?.close();
    rmRetrySync(tempLocal);
    throw e;
  }
  let result;
  try {
  result = await runMeasurement({
    exeWin,
    args,
    env: { APPDATA: tempRunWin, LOCALAPPDATA: tempRunWin },
    tempLocal,
    readyFile: path.join(profile, "e2e-out.txt"),
    readyPattern: /^\s*[\d.]+ ready\s*$/m,
    quitFile: path.join(profile, "e2e-in.txt"),
    traceFile: path.join(profile, "trace.log"),
    quitLine: "quit",
    readyTimeoutMs: o.readyTimeoutS * 1000,
    settleMs: o.settleS * 1000,
    steps,
    intervalMs: o.intervalMs,
    quitTimeoutMs: o.quitTimeoutS * 1000,
    timeoutMs: o.timeoutS * 1000,
    beforeCleanup: () => {
      try {
        const text = fs.readFileSync(path.join(profile, "trace.log"), "utf8");
        selfReported = parseTraceMem(text);
        requests = parseTraceRequests(text);
      } catch {}
    },
    log,
  });
  } finally {
    await server?.close();
  }
  const report = buildReport({ o, target, args, result, selfReported, served: server?.requests ?? null, requests });
  fs.mkdirSync(path.dirname(path.resolve(o.out)), { recursive: true });
  fs.writeFileSync(o.out, JSON.stringify(report, null, 1));
  const m = report.phases[o.plan.phase]?.metrics;
  log(`wrote ${o.out}: ${o.plan.phase}`);
  log(`  ${RAM_LABEL}: median ${fmt(m?.privateWsMiB?.median)} MiB, peak ${fmt(m?.privateWsMiB?.max)}, drift ${fmt(m?.privateWsMiB?.driftMiBPerMin, 2)} MiB/min`);
  log(`  ${COMMIT_LABEL}: median ${fmt(m?.privateMiB.median)} MiB, peak ${fmt(m?.privateMiB.max)}, drift ${fmt(m?.privateMiB.driftMiBPerMin, 2)} MiB/min`);
  const own = report.selfReported.at(-1);
  if (own) log(`  noobify's own last mem line: in RAM ${fmt(own.inRamMiB, 0)} MiB, private ${fmt(own.privateMiB, 0)}, heaps ${fmt(own.heapsMiB, 0)}, textures ${fmt(own.texturesMiB)}`);
  if (report.run.samplerMs?.median != null) log(`  a sample took ${fmt(report.run.samplerMs.median, 0)} ms (median; p95 ${fmt(report.run.samplerMs.p95, 0)}, most ${fmt(report.run.samplerMs.max, 0)}) of every ${o.intervalMs}`);
  // (What it asked of the services: always for a live run, else only if anything was asked.)
  if (report.requests && (o.plan.live || Object.values(report.requests.services).some((s) => s.asked > 0))) log(`  requests by trace.log: ${requestsSaid(report.requests)}${o.plan.live ? ` (--net-budget ${o.liveBudget})` : ""}`);
  if (report.cycles) io.log(cyclesMarkdown(report.cycles, { label: report.label, sha: report.target?.gitSha }));
  const rec = report.recovery;
  if (rec?.baseline && rec?.recovered) log(`after stop: ${RAM_LABEL} ${signed(rec.delta.privateWsMiB)} MiB, ${COMMIT_LABEL} ${signed(rec.delta.privateMiB)} MiB, threads ${signed(rec.delta.threads, 0)}, handles ${signed(rec.delta.handles, 0)} against before playing (${report.recoveryVerdict.status}${report.recoveryVerdict.why.length ? `: ${report.recoveryVerdict.why.join("; ")}` : ""})`);
  for (const n of result.notes) log(`note: ${n}`);
  if (!result.tempDeleted) log(`WARNING: couldn't delete ${tempLocal}`);
  if (result.leftAlive.length) log(`WARNING: still alive after killing: ${result.leftAlive.join(", ")}`);
  return report;
}

export function buildReport({ o, target, args, result, selfReported = [], served = null, requests = null }) {
  const { phases, overall } = phaseStats(result.samples);
  const metrics = result.metrics ?? [];
  const events = result.events ?? [];
  const recovery = metrics.length ? recoveryOf(phases, metrics) : null;
  const traceMem = result.traceMem ?? [];
  const took = result.samples.map((s) => s.sampleMs).filter((x) => Number.isFinite(x));
  // (The test's music video, as `status` said it before it was let go.)
  const video = events.filter((e) => /^video-status/.test(e.name)).map((e) => {
    try {
      return JSON.parse(e.line.slice("status ".length)).video ?? null;
    } catch {
      return null;
    }
  });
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
      net: args.includes("--net"),
      liveLinks: o.liveLinks?.map((l) => l.url) ?? null,
      liveMv: o.liveMv ?? null,
      baselineS: o.baselineS ?? null,
      activeS: o.activeS ?? null,
      recoverS: o.recoverS ?? null,
      metrics,
      events,
      notes: result.notes ?? [],
      served,
      traceMem,
      // How long a sample took to take (the sampler's own count), against intervalMs.
      samplerMs: took.length ? { median: median(took), p95: percentile(took, 95), max: percentile(took, 100) } : null,
      cycles: o.plan.cycles ?? null,
      cyclePlayS: o.plan.cycles ? o.cyclePlayS ?? null : null,
      cycleSettleS: o.plan.cycles ? o.cycleSettleS ?? null : null,
    },
    cycles: o.plan.cycles ? cyclesOf({ phases, metrics, traceMem, events, cycles: o.plan.cycles, toleranceMiB: o.cycleToleranceMb ?? 5 }) : null,
    // What trace.log says the run asked of each service (`parseTraceRequests`); null
    // when there was no trace.log to read. `youtube.asked` is the requests made.
    requests,
    recovery,
    recoveryVerdict: recoveryVerdict(recovery, o.recoveryGates),
    latencies: latencies(events),
    video,
    phases,
    overall,
    selfReported,
    samples: result.samples,
  };
}

// ---------------------------------------------------------------- matrix

export function parseMatrix(argv) {
  const v = parse(argv, {
    exe: { type: "string" },
    bin: { type: "string" },
    "out-dir": { type: "string" },
    scenarios: { type: "string" },
    "baseline-dir": { type: "string" },
    "max-private-delta-mb": { type: "string" },
    "max-private-delta-pct": { type: "string" },
    "max-drift-mb-per-min": { type: "string" },
    "warn-at": { type: "string" },
    ...RUN_OPTIONS,
  });
  if (v.exe && v.bin) throw new UsageError("--exe and --bin are the same switch: give one");
  v.exe ??= v.bin;
  if (!v.exe) throw new UsageError("matrix needs --exe <noobify.exe>");
  if (!v["out-dir"]) throw new UsageError("matrix needs --out-dir <folder>");
  // (Tier A unless told otherwise; mv-cycles only when named, as it is as sealed.)
  const scenarios = (v.scenarios ?? TIER_A.join(",")).split(",").map((s) => s.trim()).filter(Boolean);
  if (!scenarios.length) throw new UsageError("--scenarios is empty");
  for (const s of scenarios) if (!MATRIX_SCENARIOS.includes(s)) throw new UsageError(`matrix runs Tier A only (${TIER_A.join(", ")}; and mv-cycles when named), not ${JSON.stringify(s)}`);
  if (new Set(scenarios).size !== scenarios.length) throw new UsageError("--scenarios names one twice");
  const warnAt = num(v["warn-at"], "--warn-at") ?? 0.75;
  if (warnAt > 1) throw new UsageError("--warn-at is a fraction of the gate, 0 to 1");
  return {
    exe: v.exe,
    outDir: v["out-dir"],
    scenarios,
    baselineDir: v["baseline-dir"] ?? null,
    gates: {
      maxPrivateDeltaMb: num(v["max-private-delta-mb"], "--max-private-delta-mb", { min: -Infinity }),
      maxPrivateDeltaPct: num(v["max-private-delta-pct"], "--max-private-delta-pct", { min: -Infinity }),
      maxDriftMbPerMin: num(v["max-drift-mb-per-min"], "--max-drift-mb-per-min", { min: -Infinity }),
      warnAt,
    },
    run: runOptions(v),
  };
}

/// One scenario's row of the matrix: from its report (or the error that ended it),
/// against its baseline report if there is one.
export function matrixRow(name, report, { baseline = null, gates = {}, recoveryGates = {}, error = null } = {}) {
  if (error) return { scenario: name, error, result: "FAIL", why: [error] };
  const main = report.phases?.[report.run?.mainPhase]?.metrics?.privateMiB ?? {};
  const ram = report.phases?.[report.run?.mainPhase]?.metrics?.privateWsMiB ?? {};
  const rec = report.recovery;
  const rv = recoveryVerdict(rec, recoveryGates);
  let vs = null;
  if (baseline) {
    try {
      const cmp = compareReports(baseline, report, { gates });
      vs = { verdict: cmp.verdict, fails: cmp.fails, warns: cmp.warns, privateMedianDeltaMiB: cmp.rows.find((r) => r.key === "privateMedian")?.deltaMiB ?? null, why: cmp.rows.flatMap((r) => r.why) };
    } catch (e) {
      vs = { verdict: "n/a", why: [e.message] };
    }
  }
  const why = [...(rv.status === "fail" ? rv.why : []), ...(vs?.verdict === "REGRESSION" ? vs.why : [])];
  return {
    scenario: name,
    startupS: report.run?.readyMs != null ? report.run.readyMs / 1000 : null,
    privateMedianMiB: main.median ?? null,
    privatePeakMiB: main.max ?? null,
    recoveryPrivateMiB: rec?.delta.privateMiB ?? null,
    // RAM (the private working set), beside the commit above; null in older reports.
    ramMedianMiB: ram.median ?? null,
    ramPeakMiB: ram.max ?? null,
    recoveryRamMiB: rec?.delta.privateWsMiB ?? null,
    cycles: report.cycles ? { verdict: report.cycles.verdict, judgedBy: report.cycles.judgedBy, ramSlopeMiB: report.cycles.figures.privateWsMiB.slope, commitSlopeMiB: report.cycles.figures.privateMiB.slope } : null,
    threads: rec ? [rec.baseline?.threads, rec.peak.threads, rec.recovered?.threads] : null,
    handles: rec ? [rec.baseline?.handles, rec.peak.handles, rec.recovered?.handles] : null,
    frameMsPeak: rec?.peak.frameMs ?? null,
    recovery: rv.status,
    vs,
    exitedCleanly: report.run?.exitedCleanly ?? null,
    result: rv.status === "fail" || vs?.verdict === "REGRESSION" ? "FAIL" : "PASS",
    why,
  };
}

export function matrixMarkdown(rows, { label = null, sha = null } = {}) {
  const trio = (t) => (t ? t.map((x) => (x == null ? "—" : String(x))).join(" → ") : "—");
  const lines = [
    `### noobify media RAM matrix${label || sha ? `: ${[label, sha?.slice(0, 9)].filter(Boolean).join(" @ ")}` : ""}`,
    "",
    `| Scenario | Startup (s) | ${RAM_LABEL} median (MiB) | ${RAM_LABEL} peak (MiB) | After stop Δ ${RAM_LABEL} (MiB) | ${COMMIT_LABEL} median (MiB) | ${COMMIT_LABEL} peak (MiB) | After stop Δ ${COMMIT_LABEL} (MiB) | Threads before → peak → after | Handles before → peak → after | frame_ms peak | vs baseline (commit) | Result |`,
    "|---|---:|---:|---:|---:|---:|---:|---:|---|---|---:|---|---|",
  ];
  for (const r of rows) {
    if (r.error) {
      lines.push(`| ${r.scenario} | — | — | — | — | — | — | — | — | — | — | — | FAIL (${r.error.replace(/\|/g, "\\|")}) |`);
      continue;
    }
    const vs = r.vs ? `${r.vs.verdict}${r.vs.privateMedianDeltaMiB != null ? ` (${signed(r.vs.privateMedianDeltaMiB)} MiB)` : ""}` : "—";
    lines.push(`| ${r.scenario} | ${fmt(r.startupS)} | ${fmt(r.ramMedianMiB)} | ${fmt(r.ramPeakMiB)} | ${signed(r.recoveryRamMiB)} | ${fmt(r.privateMedianMiB)} | ${fmt(r.privatePeakMiB)} | ${signed(r.recoveryPrivateMiB)} | ${trio(r.threads)} | ${trio(r.handles)} | ${fmt(r.frameMsPeak, 2)} | ${vs} | ${r.result}${r.why.length ? ` (${r.why.join("; ").replace(/\|/g, "\\|")})` : ""}${r.exitedCleanly === false ? " (killed: didn't close)" : ""} |`);
  }
  const fails = rows.filter((r) => r.result === "FAIL").length;
  lines.push("", `**${fails ? "FAIL" : "PASS"}**: ${rows.length - fails} of ${rows.length} passed. Tier A only: sealed, the stream from 127.0.0.1, nothing asked of YouTube.`);
  lines.push("", `${RAM_LABEL}: the private working set, what is in RAM and noobify's own. ${COMMIT_LABEL}: all it has committed, in RAM or not (the graphics driver's reserves too); the gates and "vs baseline" hold this one. Each is of the scenario's main phase; — where a report hasn't the figure.`);
  for (const r of rows) if (r.cycles) lines.push("", `${r.scenario}: **${r.cycles.verdict.toUpperCase()}** by ${r.cycles.judgedBy === "privateWsMiB" ? RAM_LABEL : COMMIT_LABEL} (first cycle to last: ${RAM_LABEL} ${signed(r.cycles.ramSlopeMiB)} MiB, ${COMMIT_LABEL} ${signed(r.cycles.commitSlopeMiB)} MiB); its table is in ${r.scenario}.md.`);
  return lines.join("\n");
}

/// Runs each scenario of `o.scenarios` in turn (one noobify at a time), each to
/// `<out-dir>/<scenario>.json`, then `summary.md` and `summary.json`. The media are made
/// once, in a temp folder deleted after. 0 when every row passed, 1 otherwise.
export async function runMatrix(o, io = console, { measureFn = measure, makeMediaFn = makeMedia, ffmpegFn = findFfmpeg, mediaDir = null } = {}) {
  const log = (...w) => io.error(`[bench-ram] ${w.join(" ")}`);
  fs.mkdirSync(o.outDir, { recursive: true });
  const plan = (s) => scenario(s, { cycles: o.run.cycles });
  const needs = o.scenarios.filter((s) => plan(s).media);
  const video = needs.some((s) => plan(s).video);
  let media = null;
  let dir = mediaDir;
  const rows = [];
  try {
    if (needs.length) {
      dir ??= toLocal(`${windowsTemp()}\\noobify-bench-media-${Date.now().toString(36)}-${crypto.randomBytes(3).toString("hex")}`);
      media = makeMediaFn(dir, { video, ffmpeg: ffmpegFn(o.run.ffmpeg), videoS: Math.max(30, o.run.activeS * 2 + 10) });
    }
    for (const name of o.scenarios) {
      const mo = { ...o.run, exe: o.exe, out: path.join(o.outDir, `${name}.json`), scenario: name, plan: plan(name), media: plan(name).media ? media : null };
      mo.timeoutS = timeoutFor(mo);
      log(`matrix: ${name}`);
      let baseline = null;
      if (o.baselineDir) {
        try {
          baseline = JSON.parse(fs.readFileSync(path.join(o.baselineDir, `${name}.json`), "utf8"));
        } catch {}
      }
      try {
        const report = await measureFn(mo, io);
        if (report.cycles) fs.writeFileSync(path.join(o.outDir, `${name}.md`), cyclesMarkdown(report.cycles, { label: report.label, sha: report.target?.gitSha }) + "\n");
        rows.push(matrixRow(name, report, { baseline, gates: o.gates, recoveryGates: o.run.recoveryGates }));
      } catch (e) {
        if (e instanceof UsageError) throw e;
        rows.push(matrixRow(name, null, { error: String(e.message ?? e).split("\n")[0] }));
        log(`matrix: ${name} failed: ${e.message}`);
      }
    }
  } finally {
    if (dir && !mediaDir) rmRetrySync(dir);
  }
  const md = matrixMarkdown(rows, { label: o.run.label, sha: o.run.sha ?? git(["rev-parse", "HEAD"]) });
  fs.writeFileSync(path.join(o.outDir, "summary.md"), md + "\n");
  fs.writeFileSync(path.join(o.outDir, "summary.json"), JSON.stringify({ schema: `${SCHEMA}-matrix`, version: SCHEMA_VERSION, createdAt: new Date().toISOString(), scenarios: o.scenarios, baselineDir: o.baselineDir, gates: o.gates, recoveryGates: o.run.recoveryGates, rows }, null, 1));
  io.log(md);
  return rows.some((r) => r.result === "FAIL") ? 1 : 0;
}

// ---------------------------------------------------------------- the command line

const USAGE = `usage:
  node scripts/bench-ram.mjs measure --exe <e2e noobify.exe> --out <report.json> [--soak-s 60] [--settle-s 5]
       [--interval-ms 500] [--scenario idle|local-media|stream-audio|music-video|mixed-soak|mv-cycles|soak|soak-pages|soak-songs|page:<name>]
       [--baseline-s 5] [--active-s 20] [--recover-s 10] [--ffmpeg <path>]
       [--cycles 5] [--cycle-play-s 5] [--cycle-settle-s 5] [--cycle-tolerance-mb 5]   (mv-cycles)
       [--max-recovery-mb N] [--max-thread-leak N] [--max-handle-leak N] [--label L] [--sha S]
       [--ready-timeout-s 60] [--quit-timeout-s 15] [--timeout-s N] [--allow-concurrent]
  node scripts/bench-ram.mjs measure --exe <e2e noobify.exe> --out <report.json> --live-stream <https YouTube link>
       [--live-stream <second link>] [--live-mv] [--live-budget 10] [the timing options above]
       (Tier B, off by default: at most ${LIVE_MAX_URLS} links; the only run started with --net, and with
       --no-home-fetch so Home spends none of the budget; the report's \`requests\` counts what was asked)
  node scripts/bench-ram.mjs matrix --exe <e2e noobify.exe> --out-dir <folder> [--scenarios ${TIER_A.join(",")}]
       [--baseline-dir <folder>] [--max-private-delta-mb N] [--max-private-delta-pct N] [--max-drift-mb-per-min N]
       [--warn-at 0.75] [the measure options above, but --scenario and --live-*]
  node scripts/bench-ram.mjs compare --baseline <a.json> --current <b.json> [--phase P]
       [--max-private-delta-mb N] [--max-private-delta-pct N] [--max-drift-mb-per-min N] [--warn-at 0.75] [--json]

  With no mode, measure is meant; --bin is another name for --exe:
  node scripts/bench-ram.mjs --scenario mv-cycles --bin <e2e noobify.exe> --out <report.json>

  Two figures, never one for the other. ${RAM_LABEL}: the private working set
  (privateWsMiB), what is in RAM and noobify's own. ${COMMIT_LABEL}: all it has committed
  (privateMiB), in RAM or not, the graphics driver's reserves too; the --max-private-* gates
  hold this one. Every run starts noobify with --trace and keeps its own mem lines.

  mv-cycles: one sealed noobify, idle, then --cycles times a made-up 1080p music video played
  --cycle-play-s, let go, settled --cycle-settle-s and measured; says whether what is kept is a
  one-time plateau or a per-cycle leak (last cycle − first, within --cycle-tolerance-mb or not).
  About 2 minutes by default. matrix runs it only when --scenarios names it: its default
  five scenarios, and how long they take, are as they were.`;

/// The exit code: 0 done / pass, 1 a regression or a failed run, 2 a usage error.
export async function cli(argv, io = console) {
  let [mode, ...rest] = argv;
  // (Switches with no mode before them: measure.)
  if (mode && mode.startsWith("--") && mode !== "--help") [mode, rest] = ["measure", argv];
  try {
    if (mode === "measure") {
      const report = await measure(parseMeasure(rest), io);
      return report.recoveryVerdict?.status === "fail" ? 1 : 0;
    }
    if (mode === "matrix") return await runMatrix(parseMatrix(rest), io);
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
