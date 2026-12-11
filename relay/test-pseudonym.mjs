// Optional Ed25519 pseudonym proof tests (WebCrypto Ed25519 + HKDF-SHA256, no network):
//   node relay/test-pseudonym.mjs

import { createPrivateKey, createPublicKey, hkdfSync, sign as nodeSign } from "node:crypto";
import { makeFullEnv } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import {
  PSEUDONYM_CONTRACT,
  CHALLENGE_TTL_MS,
  RoomPseudonym,
  base64UrlEncode,
  canonicalChallengeMessage,
} from "./src/pseudonym.js";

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

async function createAndJoin(env, name = "Host") {
  const cr = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ title: "Pseudo Room", name }),
  }), env);
  const { door, ticket } = await cr.json();
  const inst = env.PUBLIC_ROOMS._inst(door);
  const before = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": "198.51.100.1" },
  }), env);
  const ws = inst.sockets[before].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket } }));
  return { door, ws, inst, id: ws.got[0].self.id };
}

async function joinListener(env, door, name = "Signer", ip = "198.51.100.2") {
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
    body: JSON.stringify({ name }),
  }), env);
  const { ticket } = await jr.json();
  const inst = env.PUBLIC_ROOMS._inst(door);
  const before = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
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

// 2. End-to-end WebCrypto Ed25519 challenge-response SURVIVING HIBERNATION + replay rejection.
{
  const { env } = await makeFullEnv({ RELAY_ORIGIN: "https://noobify.xyz" });
  const peer = await createAndJoin(env, "Peer");
  const user = await joinListener(env, peer.door, "Signer");
  const rootSeed = Buffer.from("fedcba9876543210fedcba9876543210", "hex");
  const identity = deriveRoomIdentity(rootSeed, "https://noobify.xyz", peer.door);

  await user.inst.room.webSocketMessage(user.ws, JSON.stringify({ pseudonym_challenge: {} }));
  const chMsg = user.ws.got.at(-1)?.pseudonym_challenge;
  check(chMsg && chMsg.room === peer.door && chMsg.relay === "https://noobify.xyz" && chMsg.member_id === user.id, "server issues room-, relay-, and member-bound challenge");

  // Evict PublicRoom between challenge issue and proof submission -> challenge survives in DO storage!
  const revived = env.PUBLIC_ROOMS._evict(peer.door);

  const sig = identity.sign(chMsg.message);
  await revived.webSocketMessage(user.ws, JSON.stringify({
    pseudonym_proof: { nonce: chMsg.nonce, pubkey: identity.pubkeyB64, sig },
  }));
  const verified = user.ws.got.find((m) => m.pseudonym_verified);
  check(verified && verified.pseudonym_verified.pubkey === identity.pubkeyB64 && verified.pseudonym_verified.fingerprint.length === 16, "WebCrypto Ed25519 verifies valid pseudonym proof after hibernation");

  const peerUpdate = peer.ws.got.find((m) => m.roster?.delta?.update?.[0]?.pseudonym?.pubkey === identity.pubkeyB64);
  check(!!peerUpdate, "verified pseudonym propagates via roster delta");

  // Replay rejected.
  await revived.webSocketMessage(user.ws, JSON.stringify({
    pseudonym_proof: { nonce: chMsg.nonce, pubkey: identity.pubkeyB64, sig },
  }));
  check(user.ws.got.at(-1)?.error === "no_active_challenge", "challenge is strictly single-use (replay rejected)");
}

// 3. Adversarial checks: wrong room, wrong relay, tampered sig, expiry, forbidden root_seed, non-canonical base64url.
{
  const rootSeed = Buffer.from("11223344556677889900aabbccddeeff", "hex");
  const p = new RoomPseudonym({ relayOrigin: "https://noobify.xyz" });
  const id = deriveRoomIdentity(rootSeed, "https://noobify.xyz", "room_guard_001");

  const ch0 = await p.issueChallenge("room_guard_001", "m1", fakeNow);
  const withSeed = await p.verifyProof("room_guard_001", "m1", { nonce: ch0.nonce, pubkey: id.pubkeyB64, sig: id.sign(ch0.message), root_seed: "leaked" }, fakeNow);
  check(!withSeed.ok && withSeed.error === "secret_material_forbidden", "server rejects any proof payload containing root_seed or secret fields");

  const ch1 = await p.issueChallenge("room_guard_001", "m1", fakeNow);
  const wrongRoom = await p.verifyProof("room_other_002", "m1", { nonce: ch1.nonce, pubkey: id.pubkeyB64, sig: id.sign(ch1.message) }, fakeNow);
  check(!wrongRoom.ok && wrongRoom.error === "challenge_mismatch", "challenge bound to room A fails in room B");

  const ch2 = await p.issueChallenge("room_guard_001", "m1", fakeNow);
  const evilMsg = canonicalChallengeMessage({ relay: "https://evil.example", room: "room_guard_001", memberId: "m1", nonce: ch2.nonce, exp: ch2.expires_at });
  const wrongRelay = await p.verifyProof("room_guard_001", "m1", { nonce: ch2.nonce, pubkey: id.pubkeyB64, sig: id.sign(evilMsg) }, fakeNow);
  check(!wrongRelay.ok && wrongRelay.error === "bad_signature", "signature bound to different relay origin fails verification");

  const ch3 = await p.issueChallenge("room_guard_001", "m1", fakeNow);
  const expired = await p.verifyProof("room_guard_001", "m1", { nonce: ch3.nonce, pubkey: id.pubkeyB64, sig: id.sign(ch3.message) }, fakeNow + CHALLENGE_TTL_MS + 1);
  check(!expired.ok && expired.error === "challenge_expired", "expired challenge is rejected");

  const ch4 = await p.issueChallenge("room_guard_001", "m1", fakeNow);
  const badSig = base64UrlEncode(new Uint8Array(64).fill(7));
  const tampered = await p.verifyProof("room_guard_001", "m1", { nonce: ch4.nonce, pubkey: id.pubkeyB64, sig: badSig }, fakeNow);
  check(!tampered.ok && tampered.error === "bad_signature", "tampered Ed25519 signature is rejected");

  // Non-canonical base64url pubkey (flipping unused trailing bit in last char of 43-char base64url).
  const ch5 = await p.issueChallenge("room_guard_001", "m1", fakeNow);
  const lastChar = id.pubkeyB64[42];
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
  const nonCanonLast = alphabet[alphabet.indexOf(lastChar) ^ 1];
  const nonCanonPub = id.pubkeyB64.slice(0, 42) + nonCanonLast;
  const nonCanonRes = await p.verifyProof("room_guard_001", "m1", { nonce: ch5.nonce, pubkey: nonCanonPub, sig: id.sign(ch5.message) }, fakeNow);
  check(!nonCanonRes.ok && nonCanonRes.error === "invalid_pubkey", "non-canonical base64url pubkey rejected");
}

console.log(`\npseudonym: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
