// Optional Ed25519 pseudonym proof for PublicRoom:
// - Single-use server challenge persisted in DO storage (survives hibernation),
//   bound to (relay origin, room door, member id, nonce, expiry).
// - Verified with WebCrypto Ed25519 using canonical base64url keys & signatures.
// - The server NEVER asks for or accepts the Sync v:2 root seed or any private key.
//
// ============================================================================
// KEY DERIVATION CONTRACT (Client-Side Only — Sync v:2 code is NOT touched)
// ============================================================================
// 1. Default privacy mode (per-room unlinkable keys):
//    To prevent strangers in different rooms from correlating a listener who has
//    not explicitly opted into a persistent public identity, clients MUST derive
//    a distinct Ed25519 keypair per (relay_origin, room_door) by default:
//
//      ed25519_seed = HKDF-SHA256(
//        ikm  = local_root_seed,             // Sync v:2 16-byte root seed (or local 32-byte seed)
//        salt = "noobify-pseudonym-v1",      // ASCII, domain-separated from "noobify-sync-v2"
//        info = "noobify-pseudonym-v1-room:" + relay_origin + ":" + room_door,
//        len  = 32
//      )
//
//    Because `room_door` is part of HKDF `info`, Room A and Room B produce
//    cryptographically unlinkable Ed25519 public keys.
//
// 2. Explicit opt-in persistent pseudonym mode (only when the user chooses it):
//      ed25519_seed = HKDF-SHA256(
//        ikm  = local_root_seed,
//        salt = "noobify-pseudonym-v1",
//        info = "noobify-pseudonym-v1-public:" + relay_origin + ":" + alias_slot,
//        len  = 32
//      )
//
// 3. Challenge signing payload (UTF-8, newline-delimited):
//      "noobify-pseudonym-v1\n" + relay_origin + "\n" + room_door + "\n"
//      + member_id + "\n" + nonce + "\n" + String(expires_at)
//
// 4. What crosses the wire:
//    ONLY the 32-byte raw Ed25519 public key (canonical 43-char base64url) and
//    64-byte signature (canonical 86-char base64url). Neither `local_root_seed`,
//    `ed25519_seed`, nor any Sync v:2 material is ever requested or accepted.
// ============================================================================

import { randomToken, sha256Hex, isPlainObject } from "./auth_utils.js";

export const PSEUDONYM_CONTRACT = Object.freeze({
  version: "noobify-pseudonym-v1",
  algorithm: "Ed25519",
  hkdfHash: "SHA-256",
  hkdfSalt: "noobify-pseudonym-v1",
  roomInfoPrefix: "noobify-pseudonym-v1-room:",
  publicInfoPrefix: "noobify-pseudonym-v1-public:",
  defaultScope: "per-room",
  challengeTtlMs: 30_000,
});

export const CHALLENGE_TTL_MS = PSEUDONYM_CONTRACT.challengeTtlMs;
export const DEFAULT_RELAY_ORIGIN = "https://noobify.xyz";

const STORAGE_PREFIX = "ps:";
const FORBIDDEN_SECRET_FIELDS = ["seed", "root_seed", "sync_key", "private_key", "secret_key", "sk"];
const ENCODER = new TextEncoder();

export function base64UrlEncode(bytes) {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

// Strict canonical base64url decode: rejects padding, non-base64url chars, wrong length,
// and non-canonical trailing bits (round-trip encode MUST equal input).
export function base64UrlDecodeCanonical(str, expectedByteLen) {
  if (typeof str !== "string" || !/^[A-Za-z0-9_-]+$/.test(str)) return null;
  const pad = str.length % 4 === 0 ? "" : "=".repeat(4 - (str.length % 4));
  let bytes;
  try {
    const bin = atob(str.replace(/-/g, "+").replace(/_/g, "/") + pad);
    bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  } catch {
    return null;
  }
  if (expectedByteLen !== undefined && bytes.length !== expectedByteLen) return null;
  if (base64UrlEncode(bytes) !== str) return null;
  return bytes;
}

export function canonicalChallengeMessage({ relay, room, memberId, nonce, exp }) {
  return `${PSEUDONYM_CONTRACT.version}\n${relay}\n${room}\n${memberId}\n${nonce}\n${exp}`;
}

export async function verifyEd25519Proof({ pubkeyB64, sigB64, message }) {
  const pubBytes = base64UrlDecodeCanonical(pubkeyB64, 32);
  const sigBytes = base64UrlDecodeCanonical(sigB64, 64);
  if (!pubBytes) return { ok: false, error: "invalid_pubkey" };
  if (!sigBytes) return { ok: false, error: "invalid_signature" };

  let key;
  try {
    key = await crypto.subtle.importKey("raw", pubBytes, { name: "Ed25519" }, false, ["verify"]);
  } catch {
    return { ok: false, error: "invalid_pubkey" };
  }
  const valid = await crypto.subtle.verify("Ed25519", key, sigBytes, ENCODER.encode(message));
  if (!valid) return { ok: false, error: "bad_signature" };

  const fp = (await sha256Hex(pubkeyB64)).slice(0, 16);
  return { ok: true, fingerprint: fp };
}

export class RoomPseudonym {
  constructor(options = {}) {
    this.relayOrigin = options.relayOrigin || DEFAULT_RELAY_ORIGIN;
    // Fallback in-memory map only when invoked standalone without DO storage.
    this.challenges = new Map();
  }

  async issueChallenge(roomDoor, memberId, now, storage = null) {
    const nonce = randomToken(32);
    const exp = now + CHALLENGE_TTL_MS;
    const ch = {
      relay: this.relayOrigin,
      room: roomDoor,
      memberId,
      nonce,
      exp,
    };
    if (storage) {
      await storage.put(STORAGE_PREFIX + memberId, ch);
    } else {
      this.challenges.set(memberId, ch);
    }
    return {
      version: PSEUDONYM_CONTRACT.version,
      relay: ch.relay,
      room: ch.room,
      member_id: ch.memberId,
      nonce: ch.nonce,
      expires_at: ch.exp,
      message: canonicalChallengeMessage(ch),
    };
  }

  async verifyProof(roomDoor, memberId, proof, now, storage = null) {
    if (!isPlainObject(proof)) return { ok: false, error: "invalid_proof" };
    for (const f of FORBIDDEN_SECRET_FIELDS) {
      if (f in proof) return { ok: false, error: "secret_material_forbidden" };
    }
    let ch = null;
    if (storage) {
      const key = STORAGE_PREFIX + memberId;
      ch = await storage.get(key);
      if (ch) {
        const deleted = await storage.delete(key);
        if (!deleted) return { ok: false, error: "no_active_challenge" };
      }
    } else {
      ch = this.challenges.get(memberId) || null;
      if (ch) this.challenges.delete(memberId);
    }

    if (!ch) return { ok: false, error: "no_active_challenge" };
    if (now > ch.exp) return { ok: false, error: "challenge_expired" };
    if (ch.room !== roomDoor || ch.relay !== this.relayOrigin) return { ok: false, error: "challenge_mismatch" };
    if (proof.nonce !== ch.nonce) return { ok: false, error: "nonce_mismatch" };

    const message = canonicalChallengeMessage(ch);
    const verified = await verifyEd25519Proof({
      pubkeyB64: proof.pubkey,
      sigB64: proof.sig,
      message,
    });
    if (!verified.ok) return verified;

    return {
      ok: true,
      pseudonym: {
        pubkey: proof.pubkey,
        fingerprint: verified.fingerprint,
      },
    };
  }

  async handleMessage(room, ws, seen, msg, now) {
    if (msg.pseudonym_challenge !== undefined) {
      const ch = await this.issueChallenge(room.door, seen.id, now, room.state?.storage);
      ws.send(JSON.stringify({ pseudonym_challenge: ch }));
      return true;
    }

    if (isPlainObject(msg.pseudonym_proof)) {
      const res = await this.verifyProof(room.door, seen.id, msg.pseudonym_proof, now, room.state?.storage);
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      ws.serializeAttachment({ ...seen, pseudonym: res.pseudonym });
      room.rosterSeq += 1;
      await room.persistRosterSeq();
      ws.send(JSON.stringify({ pseudonym_verified: res.pseudonym }));
      room.broadcastAuthed({
        roster: {
          seq: room.rosterSeq,
          prev: room.rosterSeq - 1,
          delta: {
            update: [{ id: seen.id, name: seen.name, role: seen.role, pseudonym: res.pseudonym }],
          },
        },
      });
      return true;
    }

    return false;
  }
}
