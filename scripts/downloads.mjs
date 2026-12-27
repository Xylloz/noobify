// How many times noobify has been downloaded, from GitHub's own public count of each
// release file: nothing of ours counts or keeps anything.
//
//   node scripts/downloads.mjs
//
// From 0.5.0-beta.12 on, updates download Noobify-X-update.exe (release.sh), so the
// setup program and the zip are only ever downloaded by people getting noobify: their
// counts are people downloading it. Before that, updates downloaded the setup program
// too, so those releases' counts mix updates in and are shown apart.
const repo = process.env.NOOBIFY_RELEASE_REPO || "Xylloz/noobify-releases";
const FIRST_CLEAN = [0, 5, 0, -1, 12]; // 0.5.0-beta.12

function order(version) {
  const m = /^(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?(?:-beta\.(\d+))?$/.exec(version);
  if (!m) return null;
  // A beta comes before its version; a hotfix (fourth number) after it.
  return [+m[1], +m[2], +m[3], m[5] === undefined ? +(m[4] || 0) : -1, m[5] === undefined ? 0 : +m[5]];
}
const before = (a, b) => {
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] < b[i];
  return false;
};

const releases = [];
for (let page = 1; ; page++) {
  const res = await fetch(`https://api.github.com/repos/${repo}/releases?per_page=100&page=${page}`, { headers: { Accept: "application/vnd.github+json", "User-Agent": "noobify-downloads-count" } });
  if (!res.ok) throw new Error(`GitHub said ${res.status}`);
  const got = await res.json();
  releases.push(...got);
  if (got.length < 100) break;
}

let clean = 0, mixed = 0;
const rows = [];
for (const r of releases) {
  const version = r.tag_name.replace(/^v/, "");
  const o = order(version);
  if (!o || r.draft) continue;
  const n = r.assets.filter((a) => /-setup\.exe$|\.zip$/.test(a.name)).reduce((sum, a) => sum + a.download_count, 0);
  const isClean = !before(o, FIRST_CLEAN);
  if (isClean) clean += n;
  else mixed += n;
  rows.push([version, n, isClean]);
}
for (const [version, n, isClean] of rows) console.log(`  ${version.padEnd(16)} ${String(n).padStart(5)}${isClean ? "" : "  (updates mixed in)"}`);
console.log(`\nDownloaded by people, from 0.5.0-beta.12 on: ${clean}`);
console.log(`Before that, people and updates together:   ${mixed}`);
