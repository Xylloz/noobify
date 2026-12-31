// scripts/check-release-manifests.mjs, on releases made up in a folder thrown away and
// signed with the tests' key: what it lets through, and that it stops each thing that
// would have copies of noobify refuse an update.
//   node scripts/test-check-release-manifests.mjs      (check.sh runs it)
import { createPrivateKey } from "node:crypto";
import { spawn } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { publicHex, signManifest } from "./sign-manifest.mjs";
import { before, floorIn, pinned } from "./check-release-manifests.mjs";

const here = dirname(fileURLToPath(import.meta.url));
let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) failed++;
};
// (The tests' key, and another: see scripts/test-sign-manifest.mjs.)
const keyOf = (n) => createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.alloc(32, n)]), format: "der", type: "pkcs8" });
const BASE = "https://downloads.noobify.xyz";
const manifest = (v, key = keyOf(7)) => signManifest({ version: v, url: `${BASE}/v${v}/Noobify-${v}-setup.exe`, sha256: v.split("").map((c) => c.charCodeAt(0).toString(16)).join("").padEnd(64, "0").slice(0, 64), notes: `What ${v} brings.`, page: "https://noobify.xyz/" }, key);
const VERSIONS = ["0.6.0-beta.10", "0.6.0-beta.9", "0.5.9", "0.5.8.1", "0.5.8", "0.5.0", "0.5.0-beta.20"];

const work = mkdtempSync(join(tmpdir(), "release-manifests-"));
const put = (dir, path, value) => {
  mkdirSync(dirname(join(dir, path)), { recursive: true });
  writeFileSync(join(dir, path), typeof value === "string" ? value : JSON.stringify(value, null, 2));
};
const fresh = (name) => {
  const dir = join(work, name);
  rmSync(dir, { recursive: true, force: true });
  put(dir, "releases.json", { releases: VERSIONS.map((v) => ({ version: v, url: manifest(v).url, sha256: manifest(v).sha256, prerelease: v.includes("beta") })) });
  for (const v of VERSIONS) put(dir, `v${v}/manifest.json`, manifest(v));
  // (From before the oldest one offered, and never signed: nobody is handed it.)
  put(dir, "v0.5.0-beta.20/manifest.json", { ...manifest("0.5.0-beta.20"), signature: undefined });
  put(dir, "latest.json", manifest("0.5.9"));
  put(dir, "latest-experimental.json", manifest("0.6.0-beta.10"));
  return dir;
};
const keys = join(work, "keys.pub");
// (Not waited for with spawnSync: the server it may ask is this very process's.)
const run = (...args) =>
  new Promise((done) => {
    const child = spawn(process.execPath, [join(here, "check-release-manifests.mjs"), ...args], { env: { ...process.env, NOOBIFY_UPDATE_KEYS_FILE: keys }, windowsHide: true });
    let out = "";
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (out += d));
    child.on("close", (code) => done({ code, out }));
  });

try {
  writeFileSync(keys, `${publicHex(keyOf(7))}\n`);
  check(before("0.6.0-beta.9", "0.6.0-beta.10") && before("0.6.0-beta.10", "0.6.0") && before("0.5.8", "0.5.8.1") && !before("0.5.9", "0.5.9"), "versions in order");
  check(floorIn(readFileSync(join(here, "..", "src", "update.rs"), "utf8")) === "0.5.0", "the oldest version offered is src/update.rs's");
  const good = await run(fresh("good"));
  check(good.code === 0 && good.out.trim().split("\n").length === 8 && !good.out.includes("beta.20"), "every manifest signed: passes, those offered and the two newest looked at");

  const unsigned = (m) => ({ ...m, signature: undefined });
  const cases = [
    ["latest.json", "unsigned", unsigned(manifest("0.5.9")), "is not signed"],
    ["latest-experimental.json", "unsigned", unsigned(manifest("0.6.0-beta.10")), "is not signed"],
    ["v0.5.0/manifest.json", "unsigned", unsigned(manifest("0.5.0")), "is not signed"],
    ["latest.json", "signed by another key", manifest("0.5.9", keyOf(8)), "is not signed by a key"],
    ["latest-experimental.json", "with its notes changed", { ...manifest("0.6.0-beta.10"), notes: "x" }, "was changed since"],
    ["v0.5.8/manifest.json", "with its checksum changed", { ...manifest("0.5.8"), sha256: "f".repeat(64) }, "was changed since"],
    ["v0.5.8/manifest.json", "that is another version's", manifest("0.5.8.1"), "is 0.5.8.1's"],
    ["latest.json", "that isn't the newest", manifest("0.5.8.1"), "the newest is 0.5.9"],
    ["latest-experimental.json", "that isn't the newest", manifest("0.6.0-beta.9"), "the newest is 0.6.0-beta.10"],
    ["v0.5.9/manifest.json", "cut short", "{ \"version\"", "doesn't read"],
    ["releases.json", "that isn't a list", "[]", "has no list"],
  ];
  for (const [path, what, value, why] of cases) {
    const dir = fresh("bad");
    put(dir, path, value);
    const { code, out } = await run(dir);
    check(code === 1 && out.includes(`FAIL ${path}`) && out.includes(why), `${path} ${what}: stopped`);
  }
  for (const path of ["latest.json", "latest-experimental.json", "v0.5.8.1/manifest.json", "releases.json"]) {
    const dir = fresh("bad");
    rmSync(join(dir, path));
    const { code, out } = await run(dir);
    check(code === 1 && out.includes(`FAIL ${path} is missing`), `${path} missing: stopped`);
  }

  // Signed, and the list, the release and the newest all agreeing on it: a setup program
  // from anywhere copies wouldn't fetch it from is stopped all the same.
  const from = (v, url, sha256 = manifest(v).sha256) => signManifest({ ...manifest(v), url, sha256 }, keyOf(7));
  const everywhere = (dir, m) => {
    const list = JSON.parse(readFileSync(join(dir, "releases.json"), "utf8"));
    Object.assign(list.releases.find((r) => r.version === m.version), { url: m.url, sha256: m.sha256 });
    put(dir, "releases.json", list);
    put(dir, `v${m.version}/manifest.json`, m);
    put(dir, "latest.json", m);
  };
  for (const url of [`${BASE}.evil.example/v0.5.9/Noobify-0.5.9-setup.exe`, `http://downloads.noobify.xyz/v0.5.9/Noobify-0.5.9-setup.exe`, `${BASE}/v0.5.8/Noobify-0.5.8-setup.exe`, `${BASE}/v0.5.9/Noobify-0.5.9-setup.exe?x`]) {
    const dir = fresh("bad");
    everywhere(dir, from("0.5.9", url));
    const { code, out } = await run(dir);
    check(code === 1 && out.includes("FAIL latest.json names a setup program that is not") && out.includes("FAIL v0.5.9/manifest.json names a setup program that is not"), `a setup program at ${url}: stopped`);
  }
  const rust = readFileSync(join(here, "..", "src", "update.rs"), "utf8");
  const places = /fn pinned\([\s\S]*?\n}/.exec(rust)[0].match(/https:[^"]+/g).map((u) => u.replaceAll("{version}", "0.5.9"));
  check(places.length === 3 && places.every((u) => pinned(u, "0.5.9") && !pinned(u, "0.5.8")), "the places a setup program may be are src/update.rs's");
  // The same checksum in capitals is the same one.
  const capitals = fresh("good");
  put(capitals, "latest.json", from("0.5.9", manifest("0.5.9").url, "ab".repeat(32).toUpperCase()));
  put(capitals, "v0.5.9/manifest.json", from("0.5.9", manifest("0.5.9").url, "ab".repeat(32)));
  const small = JSON.parse(readFileSync(join(capitals, "releases.json"), "utf8"));
  small.releases.find((r) => r.version === "0.5.9").sha256 = "ab".repeat(32);
  put(capitals, "releases.json", small);
  check((await run(capitals)).code === 0, "a checksum in capitals in one and not the other: passes");

  // Before an upload: what is served, with the new files over it.
  const served = fresh("served");
  put(served, "latest-experimental.json", unsigned(manifest("0.6.0-beta.10")));
  const server = createServer((req, res) => {
    try {
      res.end(readFileSync(join(served, new URL(req.url, "http://x").pathname)));
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((up) => server.listen(0, "127.0.0.1", up));
  const base = `http://127.0.0.1:${server.address().port}`;
  const now = await run("--base", base);
  check(now.code === 1 && now.out.includes("FAIL latest-experimental.json is not signed"), "served unsigned: stopped");
  const next = join(work, "next");
  cpSync(join(served, "releases.json"), join(next, "releases.json"));
  put(next, "latest-experimental.json", manifest("0.6.0-beta.10"));
  check((await run("--base", base, next)).code === 0, "with the signed one to be uploaded over it: passes");
  check((await run("--base", "http://example.com")).code === 2 && (await run()).code === 2, "nothing is asked of an address that isn't https");
  server.close();

  const release = readFileSync(join(here, "..", "release.sh"), "utf8");
  const gate = release.indexOf('node scripts/check-release-manifests.mjs --base "$base" dist/r2');
  check(gate > 0 && gate < release.indexOf("${WRANGLER:-wrangler} r2 object put"), "release.sh runs it before it uploads");
} finally {
  rmSync(work, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
