// Flag-off byte-for-byte parity test against base commit f290139 + wrangler.toml check.
// Normalizes CRLF when reading source files. No network.
//   node relay/test-v060-parity.mjs

import { readFileSync } from "node:fs";
import worker from "./src/index.js";

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    console.error("FAIL", what);
  }
};

const readNorm = (rel) => readFileSync(new URL(rel, import.meta.url), "utf8").replace(/\r\n/g, "\n");

// 1. Flag-off byte-for-byte parity on existing and new routes.
const envOff = {};
const cases = [
  { name: "GET /", req: new Request("https://relay.example/"), status: 200, body: "noobify listen-along relay\n" },
  { name: "GET /unknown", req: new Request("https://relay.example/unknown"), status: 404, body: "noobify listen-along relay\n" },
  { name: "GET /room/short", req: new Request("https://relay.example/room/short"), status: 400, body: "bad room\n" },
  { name: "GET /room/validroomid123456 (no upgrade)", req: new Request("https://relay.example/room/validroomid123456"), status: 426, body: "websocket only\n" },
  { name: "GET /api/lists (405)", req: new Request("https://relay.example/api/lists"), status: 405, body: "POST only\n" },
  { name: "POST /download (405)", req: new Request("https://relay.example/download", { method: "POST" }), status: 405, body: "GET or HEAD only\n" },
  { name: "GET /api/rooms (flag off -> 404)", req: new Request("https://relay.example/api/rooms"), status: 404, body: "noobify listen-along relay\n" },
  { name: "POST /api/rooms/quick-join (flag off -> 404)", req: new Request("https://relay.example/api/rooms/quick-join", { method: "POST" }), status: 404, body: "noobify listen-along relay\n" },
  { name: "POST /api/rooms/validroomid123456/join (flag off -> 404)", req: new Request("https://relay.example/api/rooms/validroomid123456/join", { method: "POST" }), status: 404, body: "noobify listen-along relay\n" },
  { name: "GET /api/rooms/validroomid123456/ws (flag off -> 404)", req: new Request("https://relay.example/api/rooms/validroomid123456/ws", { headers: { Upgrade: "websocket" } }), status: 404, body: "noobify listen-along relay\n" },
  { name: "POST /api/match/chill/enqueue (flag off -> 404)", req: new Request("https://relay.example/api/match/chill/enqueue", { method: "POST" }), status: 404, body: "noobify listen-along relay\n" },
  { name: "GET /api/radio (flag off -> 404)", req: new Request("https://relay.example/api/radio"), status: 404, body: "noobify listen-along relay\n" },
  { name: "GET /api/radio/chill (flag off -> 404)", req: new Request("https://relay.example/api/radio/chill"), status: 404, body: "noobify listen-along relay\n" },
];

for (const c of cases) {
  const res = await worker.fetch(c.req, envOff);
  const text = await res.text();
  check(res.status === c.status && text === c.body, `flag-off byte-for-byte parity: ${c.name}`);
}

// 2. wrangler.toml keeps all new bindings, migrations, and flags commented out.
{
  const toml = readNorm("./wrangler.toml");
  const activeLines = toml.split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
  check(!activeLines.some((l) => l.includes("PUBLIC_ROOMS") || l.includes("DIRECTORY") || l.includes("MATCHMAKER") || l.includes("PUBLIC_CHAT")), "wrangler.toml has no active v0.6.0 bindings or flags");
  check(toml.includes("# name = \"PUBLIC_ROOMS\"") && toml.includes("# name = \"DIRECTORY\"") && toml.includes("# name = \"MATCHMAKER\""), "wrangler.toml documents commented-out v0.6.0 DO bindings");
  check(toml.includes("# new_sqlite_classes = [\"PublicRoom\", \"Directory\", \"Matchmaker\"]"), "wrangler.toml documents commented-out v3 SQLite migration");
}

console.log(`\nv060-parity: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
