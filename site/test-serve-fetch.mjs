// site/tools/serve.mjs must not change what fetch does for the rest of its process (a staging
// relay started beside it once lost Deezer and iTunes to its stub). No network: a sentinel
// fetch stands for "the real one" and a loopback server for the site.
//   node site/test-serve-fetch.mjs

import { readFileSync } from "node:fs";
import { serve } from "./tools/serve.mjs";

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) { passed++; console.log("ok  ", what); } else { failed++; console.error("FAIL", what); }
};

const seen = [];
globalThis.fetch = async (url) => { seen.push(String(url)); return new Response("real", { status: 200 }); };

const server = await serve(0);
try {
  const outside = ["https://api.deezer.com/search/track?q=x", "https://itunes.apple.com/search?term=x", "https://example.org/"];
  const answers = [];
  for (const u of outside) {
    const r = await fetch(u);
    answers.push(r.status + ":" + (await r.text()));
  }
  check(answers.every((a) => a === "200:real") && seen.length === outside.length, "serve(): a fetch from elsewhere in the process reaches the real fetch, not the 404 stub");

  // what the server hosts is still offline: the relay behind it asking for the outside gets the stub
  const port = server.address().port;
  seen.length = 0;
  const res = await (await realRequest(port, "/releases")).text();
  check(seen.every((u) => !/^https?:\/\/(?!downloads\.noobify\.xyz|localhost|127\.)/.test(u)), "serve(): the pages it serves never reach an outside address");
  void res;
} finally {
  await new Promise((r) => server.close(r));
}

async function realRequest(port, path) {
  const { request } = await import("node:http");
  return new Promise((resolve, reject) => {
    const req = request({ host: "127.0.0.1", port, path }, (r) => {
      const chunks = [];
      r.on("data", (c) => chunks.push(c));
      r.on("end", () => resolve({ text: async () => Buffer.concat(chunks).toString() }));
    });
    req.on("error", reject);
    req.end();
  });
}

// closing gives fetch back, so serve() called again does not stack stubs
{
  const sentinel = globalThis.fetch;
  const a = await serve(0);
  const stubbed = globalThis.fetch !== sentinel;
  await new Promise((r) => a.close(r));
  check(stubbed && globalThis.fetch === sentinel, "serve(): closing the server restores the fetch it found");
  const b = await serve(0);
  const c = await serve(0);
  await new Promise((r) => c.close(r));
  await new Promise((r) => b.close(r));
  check(globalThis.fetch === sentinel, "serve(): several servers opened and closed leave the original fetch");
}

const src = readFileSync(new URL("./tools/serve.mjs", import.meta.url), "utf8").replace(/\r\n/g, "\n");
check(/if \(!serving\.getStore\(\)\) return real\(url, init\);/.test(src) && /serving\.run\(true,/.test(src), "serve.mjs: the stub answers only inside the server's own requests");

console.log(`\nserve-fetch: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
