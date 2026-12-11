// Seeded fuzzer over every PublicRoom WebSocket message type (no network, deterministic).
// Prints its seed so any failure is 100% reproducible.
//   FUZZ_SEED=12345 node relay/test-fuzz.mjs

const SEED = Number(process.env.FUZZ_SEED) || 0x5EED0600;
console.log(`fuzz seed: ${SEED} (0x${SEED.toString(16)})`);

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

const rng = mulberry32(SEED);
const pick = (arr) => arr[Math.floor(rng() * arr.length)];
const randInt = (min, max) => min + Math.floor(rng() * (max - min + 1));

class FakeSocket {
  constructor() {
    this.got = [];
    this.readyState = 1;
    this.kept = null;
  }
  send(s) {
    if (this.readyState !== 1) throw new Error("closed");
    this.got.push(JSON.parse(s));
  }
  close(code = 1000) {
    this.readyState = 3;
    this.code = code;
  }
  serializeAttachment(v) {
    const s = JSON.stringify(v);
    if (s.length > 2048) throw new Error("attachment too big");
    this.kept = s;
  }
  deserializeAttachment() {
    return this.kept ? JSON.parse(this.kept) : null;
  }
}

globalThis.WebSocketPair = class {
  constructor() {
    return { 0: new FakeSocket(), 1: new FakeSocket() };
  }
};

const NativeResponse = globalThis.Response;
globalThis.Response = class TestResponse {
  constructor(body, init = {}) {
    if (init.status === 101) {
      this.status = 101;
      this.headers = new Headers(init.headers || {});
      this.webSocket = init.webSocket;
      return;
    }
    return new NativeResponse(body, init);
  }
  static json(data, init) {
    return NativeResponse.json(data, init);
  }
};

const { PublicRoom, MAX_NOW_BYTES } = await import("./src/public_room.js");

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

function makeRoom() {
  const sockets = [];
  const map = new Map();
  const state = {
    storage: {
      get: async (k) => map.get(k),
      put: async (k, v) => void map.set(k, v),
      delete: async (k) => void (Array.isArray(k) ? k : [k]).forEach((x) => map.delete(x)),
      deleteAll: async () => void map.clear(),
      list: async ({ prefix = "" } = {}) => new Map([...map].filter(([k]) => k.startsWith(prefix))),
      setAlarm: async () => {},
      deleteAlarm: async () => {},
    },
    acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
    getWebSockets: (tag) => sockets.filter((s) => (!tag || s.tags.includes(tag)) && s.ws.readyState !== 3).map((s) => s.ws),
  };
  const room = new PublicRoom(state, { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "1" });
  room.door = "fuzz_room_000001";
  return { room, sockets };
}

const FUZZ_STRINGS = [
  "",
  "normal text",
  "\u202eRTL\u200b\u200c\u200d\ufeff",
  '<script>alert("xss")</script>',
  "javascript:alert(1)",
  "a".repeat(300),
  "a".repeat(9000),
  "\u0000\u0007\u001f",
  "https://soundcloud.com/good-artist/good-track",
  "https://evil.example/bad/track",
  "dQw4w9WgXcQ",
  "bad!id",
  "b1tch",
  "\u0430ssh\u043el\u0435",
];

function randomFrame() {
  const kind = pick([
    "raw_garbage",
    "oversized",
    "non_object",
    "auth",
    "now",
    "react",
    "chat",
    "queue_add",
    "vote_skip",
    "report",
    "mod",
    "roster_sync",
    "pseudonym_challenge",
    "pseudonym_proof",
    "unknown",
  ]);
  switch (kind) {
    case "raw_garbage":
      return pick(["{not json", "", "[[[", "\u0000", "undefined"]);
    case "oversized":
      return JSON.stringify({ chat: { text: "x".repeat(9000) } });
    case "non_object":
      return JSON.stringify(pick([null, 42, "hello", [1, 2, 3], true]));
    case "auth":
      return JSON.stringify({ auth: { ticket: pick(FUZZ_STRINGS), name: pick(FUZZ_STRINGS) } });
    case "now":
      return JSON.stringify({
        now: {
          track: { name: pick(FUZZ_STRINGS), yt_id: pick(FUZZ_STRINGS), sc_url: pick(FUZZ_STRINGS), duration_ms: randInt(-100, 900_000) },
          start: pick([fakeNow, -1, "bad", NaN, 0]),
          playing: pick([true, false, "yes"]),
          party: { title: pick(FUZZ_STRINGS), members: [{ id: "should_strip" }] },
        },
      });
    case "react":
      return JSON.stringify({ react: { e: { [pick(["heart", "fire", "BAD!", ""])]: randInt(-2, 10) } } });
    case "chat":
      return JSON.stringify({ chat: { text: pick([null, 123, ...FUZZ_STRINGS]) } });
    case "queue_add":
      return JSON.stringify({ queue_add: { track: { name: pick(FUZZ_STRINGS), duration_ms: pick([undefined, -5, 0, 120_000, 900_000]) } } });
    case "vote_skip":
      return JSON.stringify({ vote_skip: pick([true, false, 1]) });
    case "report":
      return JSON.stringify({ report: { reason: pick(FUZZ_STRINGS) } });
    case "mod":
      return JSON.stringify({ mod: { action: pick(["mode", "mute", "unmute", "ban", "cohost", "bogus"]), mode: pick(["host-dj", "round-robin", "open", "evil"]), targetId: pick(["m_host", "m_guest", 123, null]) } });
    case "roster_sync":
      return JSON.stringify({ roster_sync: { last_seq: randInt(-5, 100) } });
    case "pseudonym_challenge":
      return JSON.stringify({ pseudonym_challenge: {} });
    case "pseudonym_proof":
      return JSON.stringify({
        pseudonym_proof: pick([
          { nonce: "x", pubkey: "y", sig: "z", root_seed: "nope" },
          { nonce: pick(FUZZ_STRINGS), pubkey: pick(FUZZ_STRINGS), sig: pick(FUZZ_STRINGS) },
        ]),
      });
    default:
      return JSON.stringify({ [pick(["foo", "__proto__", "constructor"])]: pick([1, null, {}]) });
  }
}

const ITERATIONS = 1500;
const { room, sockets } = makeRoom();

const hostWs = new FakeSocket();
hostWs.serializeAttachment({ authed: true, id: "m_host", name: "Host", role: "host", ipHash: "h_host" });
sockets.push({ ws: hostWs, tags: ["conn"] });

const guestWs = new FakeSocket();
guestWs.serializeAttachment({ authed: true, id: "m_guest", name: "Guest", role: "listener", ipHash: "h_guest" });
sockets.push({ ws: guestWs, tags: ["conn"] });

let exceptions = 0;
let unauthBypasses = 0;
let nowOverflows = 0;
let xssLeaks = 0;

for (let i = 0; i < ITERATIONS; i++) {
  fakeNow += randInt(0, 50);
  const frame = randomFrame();
  const target = pick(["host", "guest", "unauth"]);
  try {
    if (target === "unauth") {
      const u = new FakeSocket();
      u.serializeAttachment({ authed: false, at: fakeNow });
      sockets.push({ ws: u, tags: ["conn"] });
      await room.webSocketMessage(u, frame);
      if ((u.deserializeAttachment() || {}).authed === true) unauthBypasses++;
      u.close();
    } else {
      const ws = target === "host" ? hostWs : guestWs;
      if (ws.readyState !== 1) {
        ws.readyState = 1; // revive after oversized 1009 close to keep fuzzing
      }
      await room.webSocketMessage(ws, frame);
    }
    if (room.now && Buffer.byteLength(JSON.stringify({ now: room.now }), "utf8") > MAX_NOW_BYTES) {
      nowOverflows++;
    }
  } catch (err) {
    exceptions++;
    console.error(`fuzz exception at i=${i}:`, err);
  }
}

for (const msg of hostWs.got.concat(guestWs.got)) {
  if (msg.chat && typeof msg.chat.text === "string" && msg.chat.text.includes("<script>")) {
    xssLeaks++;
  }
}

check(exceptions === 0, `${ITERATIONS} fuzzed frames produced 0 uncaught exceptions (seed=${SEED})`);
check(unauthBypasses === 0, "0 unauthenticated sockets bypassed auth during fuzzing");
check(nowOverflows === 0, "0 now payloads exceeded 7.6 KB cap during fuzzing");
check(xssLeaks === 0, "0 <script> XSS payloads leaked into broadcast chat during fuzzing");

console.log(`\nfuzz: ${passed} passed, ${failed} failed (seed=${SEED}, iterations=${ITERATIONS})`);
if (failed > 0) process.exit(1);
