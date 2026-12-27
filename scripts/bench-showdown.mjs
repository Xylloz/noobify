#!/usr/bin/env node
// Windows Task Manager RAM showdown: noobify vs an isolated headless Chrome vs Spotify Desktop.
//
// Metric: Win32_PerfRawData_PerfProc_Process.WorkingSetPrivate, the counter behind Task
// Manager's "Memory" column (private working set). Not PrivateMemorySize64 (commit).
//
// Safety: read-only for noobify and Spotify (never launched, never killed). Chrome runs
// --headless=new in a throwaway profile; only the PIDs of the tree this script spawned are
// sampled and killed. Every child process uses windowsHide, so no window or console flashes.
//
// Usage:
//   node scripts/bench-showdown.mjs [--json] [--sample-noobify] [--sample-running-spotify]
//        [--chrome] [--settle=12] [--samples=3] [--chrome-path=<exe>]
//   With no mode flag, runs --sample-noobify --sample-running-spotify --chrome.
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, rmSync, existsSync, readFileSync } from 'node:fs';
import { tmpdir, cpus, totalmem, release } from 'node:os';
import { join } from 'node:path';

const args = process.argv.slice(2);
const flag = (n) => args.includes(`--${n}`);
const opt = (n, d) => {
  const a = args.find((x) => x.startsWith(`--${n}=`));
  return a ? a.slice(n.length + 3) : d;
};
const JSON_OUT = flag('json');
const anyMode = flag('sample-noobify') || flag('sample-running-spotify') || flag('chrome');
const want = (n) => flag(n) || !anyMode;
const SETTLE_S = Number(opt('settle', 12));
const SAMPLES = Number(opt('samples', 3));
const CHROME = opt('chrome-path', 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe');
const log = (...a) => { if (!JSON_OUT) console.log(...a); else console.error(...a); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MiB = (b) => Math.round((b / 1048576) * 10) / 10;

function ps(script) {
  return execFileSync(
    'powershell.exe',
    ['-NoProfile', '-NonInteractive', '-WindowStyle', 'Hidden', '-Command', script],
    { windowsHide: true, encoding: 'utf8', maxBuffer: 1 << 24 },
  ).trim();
}
function psJson(script) {
  const out = ps(script);
  if (!out) return [];
  const v = JSON.parse(out);
  return Array.isArray(v) ? v : [v];
}

// All processes: pid, ppid, name, WorkingSetPrivate bytes, start time.
function snapshot() {
  return psJson(`
$raw = @{}; Get-CimInstance Win32_PerfRawData_PerfProc_Process | % { $raw[[int]$_.IDProcess] = $_.WorkingSetPrivate }
Get-CimInstance Win32_Process | % { [pscustomobject]@{ pid=[int]$_.ProcessId; ppid=[int]$_.ParentProcessId; name=$_.Name; wsp=[double]$raw[[int]$_.ProcessId]; created=$(if($_.CreationDate){$_.CreationDate.ToUniversalTime().ToString('o')}) } } | ConvertTo-Json -Compress`);
}

function descendants(all, rootPid) {
  const set = new Set([rootPid]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const p of all) if (set.has(p.ppid) && !set.has(p.pid)) { set.add(p.pid); grew = true; }
  }
  return all.filter((p) => set.has(p.pid));
}

const median = (xs) => { const s = [...xs].sort((a, b) => a - b); return s[Math.floor(s.length / 2)]; };

function sampleByName(name) {
  const procs = snapshot().filter((p) => p.name.toLowerCase() === name.toLowerCase());
  return {
    timestamp: new Date().toISOString(),
    count: procs.length,
    totalMiB: MiB(procs.reduce((s, p) => s + p.wsp, 0)),
    processes: procs.map((p) => ({ pid: p.pid, name: p.name, miB: MiB(p.wsp), started: p.created })),
  };
}

function sampleNoobify() {
  const r = sampleByName('noobify.exe');
  const now = Date.now();
  for (const p of r.processes) p.uptimeHours = p.started ? Math.round(((now - Date.parse(p.started)) / 36e5) * 10) / 10 : null;
  if (!r.count) r.note = 'noobify.exe not running';
  return r;
}

function sampleSpotify() {
  const r = sampleByName('Spotify.exe');
  if (!r.count) r.note = 'Spotify Desktop not currently open (not auto-launched to avoid GUI popup); run `node scripts/bench-showdown.mjs --sample-running-spotify` whenever Spotify is open to append its live Task Manager figure.';
  return r;
}

async function cdp(port, expr) {
  try {
    const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
    const page = targets.find((t) => t.type === 'page');
    if (!page) return null;
    const ws = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
    const result = await new Promise((res) => {
      ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) res(d.result?.result?.value ?? null); };
      ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: expr, returnByValue: true } }));
      setTimeout(() => res(null), 5000);
    });
    ws.close();
    return { title: page.title, url: page.url, value: result };
  } catch { return null; }
}

async function chromeScenario(label, url) {
  const dir = mkdtempSync(join(tmpdir(), 'noobify-showdown-chrome-'));
  const child = spawn(CHROME, [
    '--headless=new', `--user-data-dir=${dir}`, '--no-first-run', '--no-default-browser-check',
    '--disable-background-networking', '--remote-debugging-port=0', url,
  ], { windowsHide: true, stdio: 'ignore' });
  const rootPid = child.pid;
  const out = { label, url, rootPid };
  try {
    log(`[chrome] ${label}: pid ${rootPid}, settling ${SETTLE_S}s`);
    await sleep(SETTLE_S * 1000);
    let port = null;
    try { port = Number(readFileSync(join(dir, 'DevToolsActivePort'), 'utf8').split(/\r?\n/)[0]); } catch {}
    const totals = [], counts = [];
    for (let i = 0; i < SAMPLES; i++) {
      const tree = descendants(snapshot(), rootPid);
      totals.push(tree.reduce((s, p) => s + p.wsp, 0));
      counts.push(tree.length);
      out.lastTree = tree.map((p) => ({ pid: p.pid, miB: MiB(p.wsp) }));
      if (i < SAMPLES - 1) await sleep(2000);
    }
    out.samplesMiB = totals.map(MiB);
    out.medianMiB = MiB(median(totals));
    out.processCount = median(counts);
    out.timestamp = new Date().toISOString();
    if (port) {
      out.page = await cdp(port, `JSON.stringify((()=>{const v=document.querySelector('video');return {readyState:document.readyState,video:v?{paused:v.paused,currentTime:v.currentTime,readyState:v.readyState,w:v.videoWidth,h:v.videoHeight,decoded:v.getVideoPlaybackQuality?v.getVideoPlaybackQuality().totalVideoFrames:null}:null}})())`);
    }
  } finally {
    killTree(rootPid);
    await sleep(1500);
    try { rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 }); out.tempProfileRemoved = !existsSync(dir); }
    catch (e) { out.tempProfileRemoved = false; out.cleanupError = String(e.message); }
  }
  return out;
}

// Kills only the tree rooted at a PID this script spawned.
function killTree(pid) {
  try { execFileSync('taskkill.exe', ['/PID', String(pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore' }); } catch {}
}

async function main() {
  const report = {
    generatedAt: new Date().toISOString(),
    metric: 'Win32_PerfRawData_PerfProc_Process.WorkingSetPrivate (Task Manager Memory column)',
    os: `Windows ${release()}`, cpu: cpus()[0].model.trim(), ramGiB: Math.round((totalmem() / 2 ** 30) * 10) / 10,
  };
  if (want('sample-noobify')) report.noobify = sampleNoobify();
  if (want('sample-running-spotify')) report.spotify = sampleSpotify();
  if (want('chrome')) {
    if (!existsSync(CHROME)) report.chrome = { error: `not found: ${CHROME}` };
    else {
      try {
        report.chromeVersion = ps(`(Get-Item '${CHROME}').VersionInfo.ProductVersion`);
      } catch {}
      report.chrome = [];
      for (const [label, url] of [
        ['blank', 'about:blank'],
        ['youtube-music-home', 'https://music.youtube.com/'],
        ['youtube-watch', 'https://www.youtube.com/watch?v=dQw4w9WgXcQ'],
      ]) report.chrome.push(await chromeScenario(label, url));
    }
  }
  if (JSON_OUT) console.log(JSON.stringify(report, null, 2));
  else {
    console.log(`\n${report.metric}\n${report.os} | ${report.cpu} | ${report.ramGiB} GiB`);
    if (report.noobify) console.log(`noobify: ${report.noobify.totalMiB} MiB across ${report.noobify.count} process(es)`, report.noobify.processes.map((p) => `pid ${p.pid} up ${p.uptimeHours}h`).join(', '));
    if (report.spotify) console.log(`Spotify: ${report.spotify.count ? report.spotify.totalMiB + ' MiB / ' + report.spotify.count + ' procs' : report.spotify.note}`);
    for (const c of Array.isArray(report.chrome) ? report.chrome : []) console.log(`chrome ${c.label}: median ${c.medianMiB} MiB (${c.samplesMiB.join(', ')}) over ${c.processCount} procs; profile removed: ${c.tempProfileRemoved}`);
  }
}
main().catch((e) => { console.error(e); process.exit(1); });
