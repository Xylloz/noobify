// Multi-seed adversarial fuzzer covering permissions, HTTP routes, WebSocket frames,
// and mid-run DO hibernation/eviction (20 fixed seeds + 1 random logged seed).
//   node relay/test-fuzz.mjs

import { randomBytes } from "node:crypto";
import { makeFullEnv, FakeSocket } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { MAX_NOW_BYTES } from "./src/public_room.js";

const FIXED_SEEDS = Array.from({ length: 20 }, (_, i) => (0x5EED0600 + i) >>> 0);
const RANDOM_SEED = process.env.FUZZ_SEED
  ? (Number(process.env.FUZZ_SEED) >>> 0)
  : (randomBytes(4).readUInt32BE(0) >>> 0);
// Seeds that once failed, kept as fixed cases. 3066579636: at step 18 a guest's `now`
// frame is the first frame after an eviction, so the room reads its stored song back in
// (see the guest's invariant below).
const KEPT_SEEDS = [3066579636];
const ALL_SEEDS = [...FIXED_SEEDS, ...KEPT_SEEDS, RANDOM_SEED];

console.log(`fuzz seeds: 20 fixed (0x5eed0600..0x5eed0613) + ${KEPT_SEEDS.length} kept (${KEPT_SEEDS.join(", ")}) + 1 random (${RANDOM_SEED} / 0x${RANDOM_SEED.toString(16)})`);

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6D2B79F5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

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

let fakeNow = 1_700_000_000_000;
Date.now = () => fakeNow;

const STRINGS = [
  "", "hello", "love this hit", "Peacock",
  "\u202eRTL\u200b\u200c\u200d\ufeff",
  '<script>alert("xss")</script>',
  "javascript:alert(1)",
  "a".repeat(300), "a".repeat(9000),
  "\u0000\u0007\u001f",
  "https://soundcloud.com/good-artist/good-track",
  "https://evil.example/pixel.png",
  "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
  "dQw4w9WgXcQ", "bad!id", "b1tch", "\u0430ssh\u043el\u0435",
];

let totalWsFrames = 0;
let totalHttpReqs = 0;
let totalEvictions = 0;
let exceptions = 0;
let permViolations = 0;
let unauthBypasses = 0;
let nowOverflows = 0;
let xssLeaks = 0;
let ipHashLeaks = 0;

for (const seed of ALL_SEEDS) {
  const rng = mulberry32(seed);
  const pick = (arr) => arr[Math.floor(rng() * arr.length)];
  const randInt = (min, max) => min + Math.floor(rng() * (max - min + 1));

  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const cr = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ title: "Fuzz Room", name: "Host" }),
  }), env);
  const created = await cr.json();
  const door = created.door;
  const inst = env.PUBLIC_ROOMS._inst(door);

  // Connect & auth host and guest via real WS.
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.1" },
  }), env);
  const hostWs = inst.sockets[0].ws;
  await inst.room.webSocketMessage(hostWs, JSON.stringify({ auth: { ticket: created.ticket } }));
  const hostId = hostWs.got[0].self.id;

  const gj = await (await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.2" },
    body: JSON.stringify({ name: "Guest" }),
  }), env)).json();
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.2" },
  }), env);
  const guestWs = inst.sockets[1].ws;
  await inst.room.webSocketMessage(guestWs, JSON.stringify({ auth: { ticket: gj.ticket } }));

  const STEPS_PER_SEED = 60;
  for (let i = 0; i < STEPS_PER_SEED; i++) {
    fakeNow += randInt(0, 120);
    const mode = pick(["ws_guest", "ws_host", "ws_unauth", "http", "evict"]);
    try {
      if (mode === "evict") {
        env.PUBLIC_ROOMS._evict(door);
        totalEvictions++;
      } else if (mode === "http") {
        totalHttpReqs++;
        const ep = pick([
          { url: `https://relay.example/api/rooms/${door}/join`, method: "POST", body: pick(["null", "{bad", JSON.stringify({ role: "host", tier: "radio", cap: 500, name: pick([pick(STRINGS), { toString: 1 }, null]) })]) },
          { url: "https://relay.example/api/rooms/quick-join", method: "POST", body: pick(["null", JSON.stringify({ tag: pick(STRINGS), exclude: [door] })]) },
          { url: `https://relay.example/api/rooms?tag=${encodeURIComponent(pick(STRINGS))}&x=${i}`, method: "GET" },
          { url: `https://relay.example/api/match/${pick(["chill", "badvibe"])}/enqueue`, method: "POST", body: pick(["null", JSON.stringify({ name: pick([pick(STRINGS), { toString: 1 }]) })]) },
          { url: "https://relay.example/api/admin/chat-kill", method: "POST", body: JSON.stringify({ disabled: true }) },
        ]);
        const req = new Request(ep.url, {
          method: ep.method,
          headers: {
            "content-type": "application/json",
            Origin: pick(["https://noobify.xyz", "https://evil.example"]),
            "CF-Connecting-IP": `198.51.110.${randInt(1, 30)}`,
          },
          ...(ep.method === "POST" ? { body: ep.body } : {}),
        });
        const res = await worker.fetch(req, env);
        // Permission invariant: public /join NEVER returns role="host"!
        if (ep.url.endsWith("/join") && res.status === 200) {
          const d = await res.json();
          if (d.role === "host") permViolations++;
        }
        // Admin kill without Bearer secret NEVER returns 200!
        if (ep.url.endsWith("/chat-kill") && res.status === 200) {
          permViolations++;
        }
      } else if (mode === "ws_unauth") {
        totalWsFrames++;
        const u = new FakeSocket();
        u.serializeAttachment({ authed: false, at: fakeNow, ipKey: "fuzz" });
        inst.sockets.push({ ws: u, tags: ["conn"] });
        const frame = pick(["{bad", JSON.stringify({ auth: { ticket: pick(STRINGS) } }), JSON.stringify({ now: { playing: true } })]);
        await inst.room.webSocketMessage(u, frame);
        if ((u.deserializeAttachment() || {}).authed === true) unauthBypasses++;
        u.close();
      } else {
        totalWsFrames++;
        const ws = mode === "ws_host" ? hostWs : guestWs;
        if (ws.readyState !== 1) ws.readyState = 1;
        const kind = pick(["now", "mod", "chat", "react", "queue_add", "vote_skip", "report", "roster_sync", "pseudonym_proof", "raw_bad", "oversized"]);
        let frame;
        if (kind === "raw_bad") frame = pick(["{not json", "null", "42", "[]"]);
        else if (kind === "oversized") frame = JSON.stringify({ chat: { text: "x".repeat(9000) } });
        else if (kind === "now") {
          frame = JSON.stringify({
            now: {
              track: { name: pick(STRINGS), art: pick(STRINGS), yt_id: pick(STRINGS), sc_url: pick(STRINGS), duration_ms: randInt(-10, 900_000) },
              start: pick([fakeNow, -1, "bad"]),
              playing: pick([true, false]),
              party: { title: pick(STRINGS), members: [{ id: "strip" }] },
            },
          });
        } else if (kind === "mod") {
          frame = JSON.stringify({ mod: { action: pick(["mode", "mute", "ban", "cohost", "bogus"]), mode: pick(["host-dj", "open", "bad"]), targetId: pick([hostId, "nobody", 123]) } });
        } else if (kind === "chat") {
          frame = JSON.stringify({ chat: { text: pick([null, 123, ...STRINGS]) } });
        } else if (kind === "react") {
          frame = JSON.stringify({ react: { e: { [pick(["heart", "fire", "BAD!"])]: randInt(-1, 6) } } });
        } else if (kind === "queue_add") {
          frame = JSON.stringify({ queue_add: { track: { name: pick(STRINGS), duration_ms: pick([undefined, 0, 120_000, 900_000]) } } });
        } else if (kind === "vote_skip") {
          frame = JSON.stringify({ vote_skip: true });
        } else if (kind === "report") {
          frame = JSON.stringify({ report: { reason: pick(STRINGS) } });
        } else if (kind === "roster_sync") {
          frame = JSON.stringify({ roster_sync: { last_seq: 0 } });
        } else {
          frame = JSON.stringify({ pseudonym_proof: { nonce: "x", pubkey: "y", sig: "z", root_seed: "nope" } });
        }

        // What plays before the frame. A room just evicted has not read its storage yet
        // (its `now` is null until its first frame), so there the stored song is what plays.
        const playing = async () => JSON.stringify((inst.room._loaded ? inst.room.now : await inst.room.state.storage.get("now")) ?? null);
        const prevNow = await playing();
        const prevStored = JSON.stringify((await inst.room.state.storage.get("now")) ?? null);
        const hostHeard = hostWs.got.length;
        await inst.room.webSocketMessage(ws, frame);

        // Permission invariants for guest: its `now` frame changes nothing of what plays, in
        // the room or in its storage, the host is told of no new song, and the guest is
        // told no (compared by contents: after an eviction the room holds a new object
        // with the same song).
        if (mode === "ws_guest" && kind === "now") {
          const refused = guestWs.got.at(-1);
          if (
            (await playing()) !== prevNow ||
            JSON.stringify((await inst.room.state.storage.get("now")) ?? null) !== prevStored ||
            hostWs.got.slice(hostHeard).some((m) => m && m.now !== undefined) ||
            !(refused && typeof refused.error === "string")
          ) {
            permViolations++;
            console.error(`guest now changed the room: seed=${seed} step=${i} frame=${frame.slice(0, 300)} before=${prevNow} after=${await playing()}`);
          }
        }
        if (hostWs.readyState === 3 && hostWs.code === 4003) {
          permViolations++; // host must never be banned!
        }
        if (inst.room.now && Buffer.byteLength(JSON.stringify({ now: inst.room.now }), "utf8") > MAX_NOW_BYTES) {
          nowOverflows++;
        }
      }
    } catch (err) {
      exceptions++;
      console.error(`fuzz exception seed=${seed} step=${i} mode=${mode}:`, err);
    }
  }

  for (const m of hostWs.got.concat(guestWs.got)) {
    if (m.chat && typeof m.chat.text === "string" && m.chat.text.includes("<script>")) xssLeaks++;
    if (m.roster && JSON.stringify(m.roster).includes("ipHash")) ipHashLeaks++;
  }
}

check(exceptions === 0, `${ALL_SEEDS.length} seeds (${totalWsFrames} WS frames, ${totalHttpReqs} HTTP reqs, ${totalEvictions} evictions): 0 exceptions`);
check(permViolations === 0, "0 permission violations (guest now/host-role/admin-kill/ban-host)");
check(unauthBypasses === 0, "0 unauthenticated socket bypasses");
check(nowOverflows === 0, "0 now payloads exceeded 7.6 KB cap");
check(xssLeaks === 0, "0 <script> XSS leaks into chat");
check(ipHashLeaks === 0, "0 ipHash leaks into roster");

// The guest's invariant with a frame the relay would take from a host (the fuzzed frames
// are almost never valid songs, so they are refused before the question of who may send
// them is reached): a guest's valid `now`, sent while the room is loaded and again as the
// first frame after an eviction, changes nothing.
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const post = async (p, ip, body) => (await worker.fetch(new Request(`https://relay.example${p}`, {
    method: "POST", headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip }, body: JSON.stringify(body),
  }), env)).json();
  const created = await post("/api/rooms/create", "198.51.100.1", { title: "Fuzz Room", name: "Host" });
  const door = created.door;
  const inst = env.PUBLIC_ROOMS._inst(door);
  const seat = async (ip, ticket) => {
    await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, { headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip } }), env);
    const ws = inst.sockets.at(-1).ws;
    await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket } }));
    return ws;
  };
  const hostWs = await seat("198.51.100.1", created.ticket);
  const guestWs = await seat("198.51.100.2", (await post(`/api/rooms/${door}/join`, "198.51.100.2", { name: "Guest" })).ticket);
  const song = (name) => JSON.stringify({ now: { track: { name, yt_id: "dQw4w9WgXcQ", duration_ms: 180_000 }, start: fakeNow, playing: true } });
  await inst.room.webSocketMessage(hostWs, song("Host Song"));
  const hostSet = inst.room.now?.track?.name === "Host Song" && guestWs.got.some((m) => m.now?.track?.name === "Host Song");
  const stored = async () => JSON.stringify((await inst.room.state.storage.get("now")) ?? null);
  const before = JSON.stringify(inst.room.now);
  const storedBefore = await stored();
  const cases = [];
  for (const evictFirst of [false, true]) {
    if (evictFirst) env.PUBLIC_ROOMS._evict(door);
    const unloaded = evictFirst && inst.room.now === null; // the fresh room has not read its storage yet
    const heard = hostWs.got.length;
    fakeNow += 50;
    await inst.room.webSocketMessage(guestWs, song("Guest Song"));
    cases.push(
      (!evictFirst || unloaded) &&
      JSON.stringify(inst.room.now) === before &&
      (await stored()) === storedBefore &&
      guestWs.got.at(-1)?.error === "forbidden" &&
      !hostWs.got.slice(heard).some((m) => m.now !== undefined),
    );
  }
  check(hostSet && cases[0] && cases[1], `a guest's valid now frame changes nothing, also as the first frame after an eviction (host's own frame taken: ${hostSet}; loaded: ${cases[0]}; after eviction: ${cases[1]})`);
}

console.log(`\nfuzz: ${passed} passed, ${failed} failed (seeds=${ALL_SEEDS.length}, randomSeed=${RANDOM_SEED})`);
if (failed > 0) process.exit(1);
