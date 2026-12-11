// Optional Ed25519 pseudonym proof tests (WebCrypto Ed25519 + HKDF-SHA256, no network):
// - Server challenge is single-use, bound to (relay, room, member_id, nonce, expiry).
// - Verified with WebCrypto Ed25519; updates roster with verified pseudonym.
// - Per-room HKDF derivation produces unlinkable Ed25519 public keys across rooms A & B.
// - Replay, expired challenge, wrong room, wrong relay, tampered sig, and forbidden
//   seed/root_seed fields are all rejected.
//   node relay/test-pseudonym.mjs

import { createPrivateKey, createPublicKey, hkdfSync, sign as nodeSign } from "node:crypto";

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
    this.kept = JSON.stringify(v);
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

const worker = (await import("./src/index.js")).default;
const { PublicRoom } = await import("./src/public_room.js");
const {
  PSEUDONYM_CONTRACT,
  CHALLENGE_TTL_MS,
  RoomPseudonym,
  base64UrlEncode,
  canonicalChallengeMessage,
} = await import("./src/pseudonym.js");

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

// Client-side per-room Ed25519 key derivation strictly following PSEUDONYM_CONTRACT.
// (PKCS#8 DER prefix for a raw 32-byte Ed25519 private seed is fixed 16 bytes.)
const ED25519_PKCS8_PREFIX = Buffer.from("302e020100300506032b657004220420", "hex");
function deriveRoomIdentity(rootSeedBytes, relayOrigin, door) {
  const info = `${PSEUDONYM_CONTRACT.roomInfoPrefix}${relayOrigin}:${door}`;
  const edSeed = Buffer.from(hkdfSync("sha256", rootSeedBytes, Buffer.from(PSEUDONYM_CONTRACT.hkdfSalt, "ascii"), Buffer.from(info, "ascii"), 32));
  const privKey = createPrivateKey({
    key: Buffer.concat([ED25519_PKCS8_PREFIX, edSeed]),
    format: "der",
    type: "pkcs8",
  });
  const pubKey = createPublicKey(privKey);
  const spki = pubKey.export({ format: "der", type: "spki" });
  const rawPub = new Uint8Array(spki.subarray(spki.length - 32));
  return {
    privKey,
    pubkeyB64: base64UrlEncode(rawPub),
    sign: (message) => base64UrlEncode(new Uint8Array(nodeSign(null, Buffer.from(message, "utf8"), privKey))),
  };
}

function makeEnv(relayOrigin = "https://noobify.xyz") {
  const instances = new Map();
  const env = { PUBLIC_ROOMS_ENABLED: "1", RELAY_ORIGIN: relayOrigin };
  const makeDO = () => {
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
    return { room: new PublicRoom(state, env), sockets };
  };
  env.PUBLIC_ROOMS = {
    idFromName: (name) => name,
    get: (id) => {
      if (!instances.has(id)) instances.set(id, makeDO());
      return instances.get(id).room;
    },
    _inst: (id) => instances.get(id),
  };
  return env;
}

async function joinRoom(env, door, name = "Listener") {
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz" },
    body: JSON.stringify({ role: "listener", name }),
  }), env);
  const { ticket } = await jr.json();
  const inst = env.PUBLIC_ROOMS._inst(door);
  const before = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz" },
  }), env);
  const ws = inst.sockets[before].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket } }));
  return { ws, inst, id: ws.got[0].self.id };
}

// 1. Contract sanity & per-room unlinkability across Room A and Room B.
{
  check(PSEUDONYM_CONTRACT.hkdfSalt !== "noobify-sync-v2", "HKDF salt is domain-separated from Sync v:2");
  check(PSEUDONYM_CONTRACT.defaultScope === "per-room", "default key derivation scope is per-room");

  const rootSeed = Buffer.from("00112233445566778899aabbccddeeff", "hex");
  const idA = deriveRoomIdentity(rootSeed, "https://noobify.xyz", "room_alpha_001");
  const idB = deriveRoomIdentity(rootSeed, "https://noobify.xyz", "room_beta_0002");
  const idA2 = deriveRoomIdentity(rootSeed, "https://noobify.xyz", "room_alpha_001");
  check(idA.pubkeyB64 !== idB.pubkeyB64, "per-room derivation produces distinct, unlinkable public keys for room A vs room B");
  check(idA.pubkeyB64 === idA2.pubkeyB64, "per-room derivation is deterministic for the same room");
}

// 2. End-to-end WebCrypto Ed25519 challenge-response in PublicRoom + replay rejection.
{
  const env = makeEnv("https://noobify.xyz");
  const door = "room_pseudo_001";
  const peer = await joinRoom(env, door, "Peer");
  const user = await joinRoom(env, door, "Signer");
  const rootSeed = Buffer.from("fedcba9876543210fedcba9876543210", "hex");
  const identity = deriveRoomIdentity(rootSeed, "https://noobify.xyz", door);

  // Request challenge.
  await user.inst.room.webSocketMessage(user.ws, JSON.stringify({ pseudonym_challenge: {} }));
  const chMsg = user.ws.got.at(-1)?.pseudonym_challenge;
  check(chMsg && chMsg.room === door && chMsg.relay === "https://noobify.xyz" && chMsg.member_id === user.id, "server issues room-, relay-, and member-bound challenge");

  // Sign canonical challenge message and submit proof.
  const sig = identity.sign(chMsg.message);
  await user.inst.room.webSocketMessage(user.ws, JSON.stringify({
    pseudonym_proof: { nonce: chMsg.nonce, pubkey: identity.pubkeyB64, sig },
  }));
  const verified = user.ws.got.find((m) => m.pseudonym_verified);
  check(verified && verified.pseudonym_verified.pubkey === identity.pubkeyB64 && verified.pseudonym_verified.fingerprint.length === 16, "WebCrypto Ed25519 verifies valid pseudonym proof");

  // Roster delta updates peer with verified pseudonym.
  const peerUpdate = peer.ws.got.find((m) => m.roster?.delta?.update?.[0]?.pseudonym?.pubkey === identity.pubkeyB64);
  check(!!peerUpdate, "verified pseudonym propagates via roster delta");

  // Single-use: replaying the same proof fails!
  await user.inst.room.webSocketMessage(user.ws, JSON.stringify({
    pseudonym_proof: { nonce: chMsg.nonce, pubkey: identity.pubkeyB64, sig },
  }));
  check(user.ws.got.at(-1)?.error === "no_active_challenge", "challenge is strictly single-use (replay rejected)");
}

// 3. Adversarial checks: wrong room, wrong relay, tampered sig, expiry, forbidden root_seed.
{
  const rootSeed = Buffer.from("11223344556677889900aabbccddeeff", "hex");
  const p = new RoomPseudonym({ relayOrigin: "https://noobify.xyz" });
  const id = deriveRoomIdentity(rootSeed, "https://noobify.xyz", "room_guard_001");

  // Forbidden secret field rejected immediately.
  const ch0 = p.issueChallenge("room_guard_001", "m1", fakeNow);
  const withSeed = await p.verifyProof("room_guard_001", "m1", { nonce: ch0.nonce, pubkey: id.pubkeyB64, sig: id.sign(ch0.message), root_seed: "leaked" }, fakeNow);
  check(!withSeed.ok && withSeed.error === "secret_material_forbidden", "server rejects any proof payload containing root_seed or secret fields");

  // Wrong room binding rejected.
  const ch1 = p.issueChallenge("room_guard_001", "m1", fakeNow);
  const wrongRoom = await p.verifyProof("room_other_002", "m1", { nonce: ch1.nonce, pubkey: id.pubkeyB64, sig: id.sign(ch1.message) }, fakeNow);
  check(!wrongRoom.ok && wrongRoom.error === "challenge_mismatch", "challenge bound to room A fails in room B");

  // Wrong relay origin signed -> signature fails verification.
  const ch2 = p.issueChallenge("room_guard_001", "m1", fakeNow);
  const evilMsg = canonicalChallengeMessage({ relay: "https://evil.example", room: "room_guard_001", memberId: "m1", nonce: ch2.nonce, exp: ch2.expires_at });
  const wrongRelay = await p.verifyProof("room_guard_001", "m1", { nonce: ch2.nonce, pubkey: id.pubkeyB64, sig: id.sign(evilMsg) }, fakeNow);
  check(!wrongRelay.ok && wrongRelay.error === "bad_signature", "signature bound to different relay origin fails verification");

  // Expired challenge rejected.
  const ch3 = p.issueChallenge("room_guard_001", "m1", fakeNow);
  const expired = await p.verifyProof("room_guard_001", "m1", { nonce: ch3.nonce, pubkey: id.pubkeyB64, sig: id.sign(ch3.message) }, fakeNow + CHALLENGE_TTL_MS + 1);
  check(!expired.ok && expired.error === "challenge_expired", "expired challenge is rejected");

  // Tampered signature rejected.
  const ch4 = p.issueChallenge("room_guard_001", "m1", fakeNow);
  const badSig = base64UrlEncode(new Uint8Array(64).fill(7));
  const tampered = await p.verifyProof("room_guard_001", "m1", { nonce: ch4.nonce, pubkey: id.pubkeyB64, sig: badSig }, fakeNow);
  check(!tampered.ok && tampered.error === "bad_signature", "tampered Ed25519 signature is rejected");
}

console.log(`\npseudonym: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
