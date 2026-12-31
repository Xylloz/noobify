// The gate a release passes before anything of it is uploaded: every manifest a copy of
// noobify could be handed is signed with a key in assets/update-key.pub, and they agree
// with each other. (Copies refuse any other, src/update.rs: an unsigned manifest is an
// update nobody gets.) Reads only; asks the network nothing but with --base.
//
//   node scripts/check-release-manifests.mjs <folder>
//        a folder laid out as it is served: latest.json, latest-experimental.json,
//        releases.json and v<version>/manifest.json for every version in it that is
//        offered (from FLOOR in src/update.rs on)
//   node scripts/check-release-manifests.mjs --base https://downloads.noobify.xyz [<folder>]
//        what is served there now, with the files of <folder> in place of its own: what
//        would be served once they are uploaded (release.sh, before it uploads)
//
// One line for each manifest, and exit 1 if any is refused. An old version found unsigned:
// check its setup program is the one that was released, then sign its manifest
// (scripts/sign-manifest.mjs sign) and upload it, or take the version off releases.json.
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { publicKeys, verifyManifest } from "./sign-manifest.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const LATEST = "latest.json";
const EARLY = "latest-experimental.json";

/** A version's place among the others, as `order` in src/update.rs; null if it isn't one. */
export function order(version) {
  const m = /^(\d+)\.(\d+)\.(\d+)(?:\.(\d+))?(?:-beta\.(\d+))?$/.exec(typeof version === "string" ? version : "");
  return m && [1, 2, 3, 4].map((i) => Number(m[i] ?? 0)).concat(m[5] === undefined ? Infinity : Number(m[5]));
}

export function before(a, b) {
  const [x, y] = [order(a), order(b)];
  for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return x[i] < y[i];
  return false;
}

/** Whether `url` is where the setup program of `version` is put, as `pinned` in
 * src/update.rs: copies fetch it from nowhere else, signed or not. */
export function pinned(url, version) {
  const github = `https://github.com/Xylloz/noobify-releases/releases/download/v${version}/Noobify-${version}`;
  return [`https://downloads.noobify.xyz/v${version}/Noobify-${version}-setup.exe`, `${github}-setup.exe`, `${github}-update.exe`].includes(url);
}

/** The oldest version offered, from src/update.rs. */
export function floorIn(source) {
  const floor = /pub const FLOOR: &str = "([^"]+)";/.exec(source)?.[1];
  if (!order(floor)) throw new Error("src/update.rs has no FLOOR to read");
  return floor;
}

/** What is wrong with the manifests `read` gives the text of by path (null: not there).
 * `[path, why]` for each, why being "" for one that is right. */
export async function checkAll(read, keys, floor) {
  const said = [];
  const say = (path, why) => said.push([path, why]);
  const parsed = async (path) => {
    const text = await read(path);
    if (text === null) return [null, "is missing"];
    try {
      const value = JSON.parse(text);
      return value && typeof value === "object" ? [value, ""] : [null, "doesn't read"];
    } catch {
      return [null, "doesn't read"];
    }
  };
  const [list, unread] = await parsed("releases.json");
  if (!Array.isArray(list?.releases)) {
    say("releases.json", unread || "has no list of releases");
    return said;
  }
  const wrong = (m) => {
    if (!m.signature) return "is not signed";
    if (!verifyManifest(m, keys)) return "is not signed by a key in assets/update-key.pub, or was changed since";
    if (!order(m.version)) return "names no version";
    if (!pinned(m.url, m.version)) return "names a setup program that is not where noobify's are";
    return /^[0-9a-f]{64}$/i.test(m.sha256 ?? "") ? "" : "has no SHA-256";
  };
  // (Any case of a checksum is the same one, as it is to copies.)
  const same = (m, other) => m.url === other.url && m.sha256.toLowerCase() === String(other.sha256).toLowerCase();
  const offered = [];
  for (const r of list.releases) {
    if (!order(r?.version)) {
      say("releases.json", `lists ${JSON.stringify(r?.version)}, which is no version`);
    } else if (!before(r.version, floor)) {
      offered.push(r);
    }
  }
  const manifests = new Map();
  for (const r of offered) {
    const path = `v${r.version}/manifest.json`;
    const [m, no] = await parsed(path);
    let why = m ? wrong(m) : no;
    if (!why && m.version !== r.version) why = `is ${m.version}'s`;
    if (!why && !same(m, r)) why = "names another setup program than releases.json does";
    if (!why) manifests.set(r.version, m);
    say(path, why);
  }
  for (const [path, early] of [[LATEST, false], [EARLY, true]]) {
    const newest = offered.map((r) => r.version).filter((v) => v.includes("-beta.") === early).reduce((a, b) => (a && before(b, a) ? a : b), null);
    if (!newest) continue; // (None out yet on that channel.)
    const [m, no] = await parsed(path);
    let why = m ? wrong(m) : no;
    if (!why && m.version !== newest) why = `is ${m.version}'s, and the newest is ${newest}`;
    if (!why && manifests.has(newest) && !same(m, manifests.get(newest))) why = `names another setup program than v${newest}/manifest.json does`;
    say(path, why);
  }
  return said;
}

function reader(base, folder) {
  return async (path) => {
    const file = folder && join(folder, ...path.split("/"));
    if (file && existsSync(file)) return readFileSync(file, "utf8");
    if (!base) return null;
    const res = await fetch(`${base}/${path}?at=${Date.now()}`, { headers: { "Cache-Control": "no-cache", "X-Noobify-No-Stats": "1" }, signal: AbortSignal.timeout(30000) });
    if (res.status === 404) return null;
    if (!res.ok) throw new Error(`${base}/${path} answered ${res.status}`);
    return res.text();
  };
}

async function main(args) {
  const at = args.indexOf("--base");
  const base = at < 0 ? "" : (args.splice(at, 2)[1] ?? "").replace(/\/$/, "");
  const [folder, more] = args;
  if (more || (at < 0 ? !folder : !/^(https:\/\/|http:\/\/127\.0\.0\.1:)/.test(base))) {
    console.error("check-release-manifests: one of: <folder>, --base https://... [<folder>]");
    return 2;
  }
  const keys = publicKeys(readFileSync(process.env.NOOBIFY_UPDATE_KEYS_FILE || join(root, "assets", "update-key.pub"), "utf8"));
  const said = await checkAll(reader(base, folder), keys, floorIn(readFileSync(join(root, "src", "update.rs"), "utf8")));
  for (const [path, why] of said) console[why ? "error" : "log"](why ? `FAIL ${path} ${why}` : `ok   ${path}`);
  const failed = said.filter(([, why]) => why).length;
  if (failed) console.error(`check-release-manifests: ${failed} of ${said.length} would be refused by copies of noobify`);
  return failed ? 1 : 0;
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  main(process.argv.slice(2)).then(
    (code) => (process.exitCode = code),
    (e) => {
      console.error(`check-release-manifests: ${e.message}`);
      process.exitCode = 1;
    },
  );
}
