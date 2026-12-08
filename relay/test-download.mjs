// "/download" and "/get", with no network at all: the manifests noobify's downloads
// would answer with are stood in for here, and every address asked for is written down.
//   node relay/test-download.mjs
import relay, { downloadBase, setupFrom, isPreviewBot, MANIFEST_KEPT } from "./src/index.js";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const BASE = "https://downloads.noobify.xyz";
const manifest = (version, base = BASE) => ({ version, url: `${base}/v${version}/Noobify-${version}-setup.exe`, sha256: "ab".repeat(32), notes: "", page: "https://noobify.xyz/" });
const json = (body, status = 200) => new Response(typeof body === "string" ? body : JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

// What is "online": address -> a manifest, a status, text that isn't JSON, or (missing) a 404.
let online = {};
let asked = [];
let kept = [];
globalThis.fetch = async (url, how = {}) => {
  asked.push(String(url));
  kept.push(how.cf);
  const there = online[String(url)];
  if (there === "down") throw new Error("no network");
  if (there === undefined) return new Response("not found", { status: 404 });
  return typeof there === "number" ? new Response("no", { status: there }) : json(there);
};
const get = async (path, env = {}, is = {}) => {
  asked = [];
  kept = [];
  online = is;
  return relay.fetch(new Request(`https://noobify.xyz${path}`), env);
};
const to = (answer) => answer.headers.get("location");

// The stable link: latest.json alone, and the setup program it names.
{
  const answer = await get("/download", {}, { [`${BASE}/latest.json`]: manifest("0.5.1"), [`${BASE}/latest-experimental.json`]: manifest("0.6.0-beta.1") });
  check(answer.status === 302 && to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe`, "download: the newest stable setup program");
  check(asked.length === 1 && asked[0] === `${BASE}/latest.json`, "asking only noobify's downloads for latest.json (never GitHub)");
  check(answer.headers.get("cache-control") === "public, max-age=60", "the answer may be kept a minute");
  const by = MANIFEST_KEPT.cacheTtlByStatus;
  check(kept.length === 1 && kept[0] === MANIFEST_KEPT && kept[0].cacheTtl === undefined && by["200-299"] === 60 && by["404"] === 10 && by["500-599"] === 0, "the manifest is kept a minute, a 404 ten seconds, and a failure of the downloads' own not at all");
}

// With betas wanted: whichever of the two is newer.
{
  const env = { DOWNLOAD: "experimental" };
  let answer = await get("/download", env, { [`${BASE}/latest.json`]: manifest("0.5.1"), [`${BASE}/latest-experimental.json`]: manifest("0.6.0-beta.2") });
  check(to(answer) === `${BASE}/v0.6.0-beta.2/Noobify-0.6.0-beta.2-setup.exe`, "download: betas wanted, a beta newer than the stable one");
  check(asked.slice().sort().join() === [`${BASE}/latest-experimental.json`, `${BASE}/latest.json`].join(), "asking for both manifests, and nothing else");
  answer = await get("/download", env, { [`${BASE}/latest.json`]: manifest("0.6.0"), [`${BASE}/latest-experimental.json`]: manifest("0.6.0-beta.2") });
  check(to(answer) === `${BASE}/v0.6.0/Noobify-0.6.0-setup.exe`, "the stable one once it is out (0.6.0 is newer than its betas)");
  answer = await get("/download", env, { [`${BASE}/latest.json`]: manifest("0.6.0"), [`${BASE}/latest-experimental.json`]: manifest("0.6.0.1") });
  check(to(answer) === `${BASE}/v0.6.0.1/Noobify-0.6.0.1-setup.exe`, "a hotfix is newer than its version");
  answer = await get("/download", env, { [`${BASE}/latest-experimental.json`]: manifest("0.5.0-beta.16") });
  check(answer.status === 302 && to(answer) === `${BASE}/v0.5.0-beta.16/Noobify-0.5.0-beta.16-setup.exe`, "no stable version yet: the beta");
  answer = await get("/download", env, { [`${BASE}/latest.json`]: manifest("0.5.1"), [`${BASE}/latest-experimental.json`]: "down" });
  check(to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe`, "one of the two out of reach: the other");
  answer = await get("/download", env, { [`${BASE}/latest.json`]: manifest("0.5.1"), [`${BASE}/latest-experimental.json`]: { ...manifest("0.6.0-beta.2"), url: "https://evil.example/x.exe" } });
  check(to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe`, "one of the two naming somewhere else: the other");
}

// Nothing to be had: said so, and nobody is sent anywhere.
{
  for (const [what, is] of [
    ["nothing published", {}],
    ["downloads out of reach", { [`${BASE}/latest.json`]: "down" }],
    ["downloads answering 500", { [`${BASE}/latest.json`]: 500 }],
    ["a manifest that isn't JSON", { [`${BASE}/latest.json`]: "<html>" }],
  ]) {
    const answer = await get("/download", {}, is);
    check(answer.status === 503 && !to(answer) && answer.headers.get("cache-control") === "no-store" && answer.headers.get("retry-after") === "60" && (await answer.text()).includes("https://noobify.xyz/"), `download: ${what} is a 503, not kept, pointing at the site`);
  }
}

// A manifest that names anything but that version's setup program under the base: a
// 502, never a redirect.
{
  const good = manifest("0.5.1");
  const bad = [
    ["another site", { ...good, url: "https://evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["a site that only starts the same", { ...good, url: "https://downloads.noobify.xyz.evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["a name before an @", { ...good, url: "https://downloads.noobify.xyz@evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["plain http", { ...good, url: good.url.replace("https://", "http://") }],
    ["no scheme", { ...good, url: "//evil.example/v0.5.1/Noobify-0.5.1-setup.exe" }],
    ["a script", { ...good, url: "javascript:alert(1)" }],
    ["another version's folder", { ...good, url: `${BASE}/v0.5.0/Noobify-0.5.1-setup.exe` }],
    ["a path that climbs out", { ...good, url: `${BASE}/v0.5.1/../../x/Noobify-0.5.1-setup.exe` }],
    ["another file", { ...good, url: `${BASE}/v0.5.1/Noobify-0.5.1.zip` }],
    ["something after the name", { ...good, url: `${good.url}?to=https://evil.example` }],
    ["a backslash", { ...good, url: `${BASE}\\@evil.example/v0.5.1/Noobify-0.5.1-setup.exe` }],
    ["a version that isn't one", manifest("0.5.1/../../x")],
    ["a version that is a site", { version: "@evil.example", url: `${BASE}/v@evil.example/Noobify-@evil.example-setup.exe` }],
    ["no address", { version: "0.5.1" }],
    ["an address that isn't text", { version: "0.5.1", url: ["x"] }],
    ["no version", { url: good.url }],
    ["a list", [good]],
    ["nothing", null],
  ];
  for (const [what, m] of bad) {
    const answer = await get("/download", {}, { [`${BASE}/latest.json`]: m });
    // (`null` is no manifest at all: a 503, as above.)
    check((answer.status === 502 || (m === null && answer.status === 503)) && !to(answer) && answer.headers.get("cache-control") === "no-store", `download: a manifest with ${what} sends nobody anywhere`);
    check(setupFrom(m, BASE) === null, `(${what}: no setup program)`);
  }
  check(setupFrom(good, BASE) === good.url, "a manifest as release.sh makes it: its setup program");
  check(setupFrom(manifest("0.5.0-beta.16"), BASE) !== null && setupFrom(manifest("0.5.1.2"), BASE) !== null, "an experimental version's, and a hotfix's");
}

// `DOWNLOAD_BASE`: another place releases are kept, when it is an https address.
{
  const other = "https://files.example.com/noobify";
  check(downloadBase({}) === BASE && downloadBase(undefined) === BASE && downloadBase({ DOWNLOAD_BASE: "" }) === BASE, "the base is noobify's downloads unless set");
  check(downloadBase({ DOWNLOAD_BASE: other }) === other && downloadBase({ DOWNLOAD_BASE: `${other}/` }) === other, "DOWNLOAD_BASE sets it, a slash after it or not");
  for (const no of ["http://files.example.com", "files.example.com", "https://user:pw@files.example.com", "https://files.example.com/?x=1", "https://files.example.com/#x", "javascript:alert(1)", 5, "https://FILES.example.com/a/../b"]) {
    check(downloadBase({ DOWNLOAD_BASE: no }) === BASE, `a DOWNLOAD_BASE of ${no} is not taken`);
  }
  let answer = await get("/download", { DOWNLOAD_BASE: other }, { [`${other}/latest.json`]: manifest("0.5.1", other) });
  check(to(answer) === `${other}/v0.5.1/Noobify-0.5.1-setup.exe` && asked.join() === `${other}/latest.json`, "download: from the base that was set");
  answer = await get("/download", { DOWNLOAD_BASE: other }, { [`${other}/latest.json`]: manifest("0.5.1") });
  check(answer.status === 502 && !to(answer), "and never from another, noobify's own downloads included");
}

// Counting: only a GET, never a HEAD, another Worker's ask, or a link-preview bot or
// crawler; every one of those still gets the redirect. Anything but GET or HEAD is a 405.
{
  const BROWSER = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
  const out = { [`${BASE}/latest.json`]: manifest("0.5.1") };
  const counter = () => {
    const counted = [];
    const env = {
      STATS: {
        idFromName: (name) => name,
        get: () => ({ fetch: async (url, how) => counted.push([String(url), JSON.parse(how.body)]) }),
      },
    };
    const waits = [];
    const ctx = { waitUntil: (p) => waits.push(p) };
    return { env, ctx, counted, settle: () => Promise.all(waits) };
  };
  const ask = async (method, headers = {}) => {
    const c = counter();
    online = out;
    asked = [];
    const answer = await relay.fetch(new Request("https://noobify.xyz/download", { method, headers }), c.env, c.ctx);
    await c.settle();
    return { answer, counted: c.counted };
  };

  let { answer, counted } = await ask("GET", { "user-agent": BROWSER });
  check(answer.status === 302 && to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe` && answer.headers.get("cache-control") === "public, max-age=60", "download: a browser's GET is sent to the setup program");
  check(counted.length === 1 && counted[0][0] === "https://stats/download" && counted[0][1].version === "0.5.1", "and counted once, as that version (+1)");

  ({ answer, counted } = await ask("HEAD", { "user-agent": BROWSER }));
  check(answer.status === 302 && to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe` && answer.headers.get("cache-control") === "public, max-age=60" && answer.body === null, "download: a HEAD gets the same redirect, with no body");
  check(counted.length === 0, "and is not counted (0)");

  for (const method of ["POST", "PUT", "DELETE", "PATCH"]) {
    ({ answer, counted } = await ask(method, { "user-agent": BROWSER }));
    check(answer.status === 405 && answer.headers.get("allow") === "GET, HEAD" && answer.headers.get("cache-control") === "no-store" && !to(answer), `download: a ${method} is a 405, GET and HEAD allowed`);
    check(counted.length === 0 && asked.length === 0, `(${method}: not counted, and no manifest asked for)`);
  }

  const bots = [
    "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)",
    "Twitterbot/1.0",
    "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)",
    "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)",
    "TelegramBot (like TwitterBot)",
    "WhatsApp/2.23.20.0 A",
    "Mozilla/5.0 (compatible; redditbot/1.0; +http://www.reddit.com/feedback)",
    "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
  ];
  for (const bot of bots) {
    ({ answer, counted } = await ask("GET", { "user-agent": bot }));
    check(answer.status === 302 && to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe`, `download: ${bot.slice(0, 40)} still gets the redirect`);
    check(counted.length === 0, "but is not counted (0)");
  }
  ({ answer, counted } = await ask("GET", { "user-agent": BROWSER, "cf-worker": "example.com" }));
  check(answer.status === 302 && counted.length === 0, "download: another Worker's GET gets the redirect, not counted (0)");
  ({ answer, counted } = await ask("GET", { "user-agent": BROWSER, "X-Noobify-No-Stats": "1" }));
  check(answer.status === 302 && to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe` && counted.length === 0, "download: X-Noobify-No-Stats: 1 gets the redirect, not counted (0)");
  ({ answer, counted } = await ask("GET", { "user-agent": BROWSER, "x-noobify-no-stats": " 1 " }));
  check(answer.status === 302 && counted.length === 0, "download: X-Noobify-No-Stats: \" 1 \" (trimmed) is not counted (0)");
  ({ answer, counted } = await ask("GET", { "user-agent": BROWSER, "X-Noobify-No-Stats": "0" }));
  check(answer.status === 302 && counted.length === 1, "download: X-Noobify-No-Stats: 0 is still counted (1)");

  for (const bot of ["discordbot/2.0", "SLACKBOT", "Facebot", "LinkedInBot/1.0", "Embedly", "Applebot/0.1", "bingbot/2.0", "DuckDuckBot/1.1", "meta-externalagent/1.1", "Pinterestbot/1.0", "SkypeUriPreview Preview/0.5", "Iframely/1.3.1"]) {
    check(isPreviewBot(bot), `${bot} is a preview bot or crawler`);
  }
  for (const not of [BROWSER, "noobify/0.5.1", "curl/8.5.0", "", null, undefined, 5]) {
    check(!isPreviewBot(not), `${JSON.stringify(not) ?? "undefined"} is not`);
  }
}

// DOWNLOAD "stable" (as wrangler.toml sets it): latest-experimental.json is never asked
// for, even with a beta newer than the stable release out.
{
  const answer = await get("/download", { DOWNLOAD: "stable" }, { [`${BASE}/latest.json`]: manifest("0.5.1"), [`${BASE}/latest-experimental.json`]: manifest("0.6.0-beta.3") });
  check(answer.status === 302 && to(answer) === `${BASE}/v0.5.1/Noobify-0.5.1-setup.exe` && asked.join() === `${BASE}/latest.json`, "download: DOWNLOAD stable hands out the stable release and never asks for the beta's manifest");
}

// "/get": the site, as before; nothing is asked of anyone.
{
  const answer = await get("/get");
  check(answer.status === 302 && to(answer) === "https://noobify.xyz/" && asked.length === 0, "get: the landing page");
}

console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
