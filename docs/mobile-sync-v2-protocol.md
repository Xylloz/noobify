# noobify mobile sync, protocol v:2

How noobify's desktop app puts the listener's library where their phone can read it,
end to end encrypted. This document is the whole contract. A SwiftUI app (CryptoKit),
an Expo app or a Kotlin app that follows it byte for byte reads what the desktop
writes. The reference implementations are `src/sync.rs` (desktop) and
`relay/src/sync.js` (relay). The test vectors are in
[`mobile-sync-v2-vectors.json`](mobile-sync-v2-vectors.json), and two suites check
them: `cargo test sync::` (Rust, ring) and `node relay/test-sync-vectors.mjs` (Node
crypto).

The keywords MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Overview

```
pairing key K (16 random bytes, shared desktop -> phone by QR or typed code)
        |
        +-- HKDF-SHA256 --> id           (16 bytes -> 32 lower-case hex chars)
        +-- HKDF-SHA256 --> write_token  (32 bytes -> 64 lower-case hex chars)
        +-- HKDF-SHA256 --> aes_key      (32 bytes, raw)

payload JSON --AES-256-GCM(aes_key, random nonce, AAD = id "|v:2")--> wire bytes
wire bytes --PUT /api/sync/<id> with X-Sync-Write-Token--> relay (keeps it opaque)
```

The relay sees only the id, the wire bytes, the SHA-256 of the write token and a
revision number. It cannot decrypt anything, and it keeps no account, user id or IP
address.

## 2. Pairing key

- K is exactly 16 bytes (128 bits) from a cryptographically secure RNG
  (`getrandom` on the desktop; use `SecRandomCopyBytes`, `crypto.getRandomValues` or
  `SecureRandom` on the phone).
- The desktop keeps K sealed with its other sign-ins (DPAPI on Windows, the Keychain
  on macOS, the Secret Service on Linux). It is never written to `config.json`, logs or
  telemetry. Phones MUST keep K in the platform keystore (Keychain, Android Keystore or
  EncryptedSharedPreferences, `expo-secure-store`).
- Rotating means a new random K. The library under the old K is deleted from the relay
  with the old write token. Every device must then be paired again.

## 3. Key derivation (HKDF-SHA256, RFC 5869)

| Parameter | Value |
|---|---|
| Hash | SHA-256 |
| IKM | K, 16 bytes |
| Salt | the 15 ASCII bytes `noobify-sync-v2` (hex `6e6f6f626966792d73796e632d7632`) |
| PRK | `HMAC-SHA256(salt, K)`, computed once |

Each output is a separate HKDF-Expand from the same PRK with its own `info`:

| Output | `info` (ASCII, no terminator) | Length | Encoding used afterwards |
|---|---|---|---|
| `id` | `noobify-sync-v2-id` | 16 bytes | lower-case hex, 32 chars |
| `write_token` | `noobify-sync-v2-write` | 32 bytes | lower-case hex, 64 chars |
| `aes_key` | `noobify-sync-v2-enc` | 32 bytes | raw bytes (AES-256 key) |

Why the salt is fixed: K is already uniformly random, so a secret salt adds nothing.
A fixed, public, non-empty salt keeps every implementation identical and separates
v:2 from any other use of the same bytes. Do not use an empty or zero salt.

CryptoKit:
`HKDF<SHA256>.deriveKey(inputKeyMaterial: SymmetricKey(data: k), salt: Data("noobify-sync-v2".utf8), info: Data("noobify-sync-v2-id".utf8), outputByteCount: 16)`.
Node: `crypto.hkdfSync("sha256", k, "noobify-sync-v2", "noobify-sync-v2-id", 16)`.
Kotlin: use HKDF-Expand from Tink (`com.google.crypto.tink.subtle.Hkdf.computeHkdf("HMACSHA256", k, salt, info, 16)`)
or two HMAC-SHA256 calls by hand.

## 4. Encryption and wire layout

- Cipher: AES-256-GCM with a 96-bit (12-byte) nonce and a 128-bit (16-byte) tag.
- Nonce: 12 fresh random bytes for every write. A nonce MUST NOT be reused with the
  same `aes_key`.
- AAD: the UTF-8 (ASCII) bytes of `id + "|v:2"`, e.g.
  `52631064427e2f8be3847766fe5be3de|v:2`. That is 36 bytes. Because the AAD holds the id,
  a blob copied from one id to another fails to open.
- Plaintext: the payload JSON (section 5), UTF-8, with no BOM. It is not compressed.

The wire format is the exact HTTP body. It has no header, magic or length fields:

```
offset 0        12                          len-16        len
       +--------+---------------------------+-------------+
       | nonce  | ciphertext (= len(plain)) | GCM tag     |
       | 12 B   |                           | 16 B        |
       +--------+---------------------------+-------------+
```

CryptoKit's `AES.GCM.SealedBox.combined` is already `nonce || ciphertext || tag`.
Pass the AAD as `authenticating:`. With Node or WebCrypto, append the tag yourself:
WebCrypto's `encrypt` output already ends with the tag. In Kotlin, `Cipher("AES/GCM/NoPadding")`
with `GCMParameterSpec(128, nonce)` and `updateAAD(aad)` gives `ciphertext || tag`.
Put the nonce in front.

A reader MUST reject any wire shorter than 28 bytes, and any blob whose tag fails.

## 5. Payload (v:2 JSON)

```jsonc
{
  "v": 2,                       // integer, always 2 for this protocol
  "rev": 7,                     // integer >= 1: the relay revision this was written as
  "updated_at": 1767225600,     // integer, unix seconds, when the writer made it
  "device": { "kind": "desktop", "os": "windows" | "macos" | "linux", "app": "0.5.4" },
  "lists": [                    // playlists made in noobify, newest first
    { "id": "own:1767225600000", "title": "Friday", "tracks": [Track, ...] }
  ],
  "liked": [Track & { "at"?: unixSeconds }],   // liked songs, newest first
  "follows": [ { "kind": "artist" | "album", "id": "spotify:artist:…", "name": "…" } ],
  "crates": {
    "dig": { "mode": 0, "sounds": 0, "places": 0, "eras": 0, "depth": 0 },  // the Dig page's filter (u8/u16 bit sets)
    "saved": ["spotify:track:…"]          // liked songs that were found while digging, by uri
  },
  "lyrics_offsets": [ { "u": "youtube:…", "audio": "<youtube id or ->", "ms": -400 } ],
  "endpoint": {                 // optional, last: where the phone finds this computer
    "lanCapable": true, "lanVersion": 1, "port": 47823,
    "lanIps": ["192.168.1.20"], "tailscaleIp": "100.64.0.7"
  }
}
```

### Track

A track uses the shape of the relay's shared lists (`relay/src/lists.js` `tidy`), with
extra fields allowed:

| Field | Type | Present | Meaning |
|---|---|---|---|
| `t` | string, at most 200 chars | always | title |
| `u` | string | only when PLAYABLE | where it plays from |
| `a` | string, at most 200 chars | when known | artists, comma-joined |
| `d` | integer ms, 0 < d < 86 400 000 | when known | length |
| `at` | integer unix seconds | `liked` only, when known | when it was liked |

PLAYABLE (the relay's own rule, `relay/src/page.js`):

```
^(youtube:[A-Za-z0-9_-]{6,20}|soundcloud:[0-9A-Za-z:_-]{1,40}|spotify:track:[A-Za-z0-9]{22}|deezer:[0-9]{1,20})$
```

A track with no PLAYABLE `u` is known only by its title and artists. A reader matches
it by name, as noobify does with imported songs.

### Endpoint

`endpoint` is optional and was added without a new `v`: readers from before it ignore
it, and a library without it reads exactly as before. It tells the phone where to ask
for songs ([`lan-transfer-v1.md`](lan-transfer-v1.md)), so nobody types an address. It
travels only inside the encrypted payload; the relay never sees it.

| Field | Type | Present | Meaning |
|---|---|---|---|
| `lanCapable` | boolean | always | `true`: this desktop version can copy songs to a phone, whether or not that is switched on |
| `lanVersion` | integer | always | the song copy protocol's version: `1` |
| `port` | integer, 1 to 65535 | only while song copying is on and listening | the port in use |
| `lanIps` | array of strings, at most 4 | always (`[]` when there are none, or song copying is off) | the computer's own private IPv4 addresses (10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16), the default route's first |
| `tailscaleIp` | string | only when the system has an interface in 100.64.0.0/10 and song copying is on | that IPv4 address |

- The names are written exactly so, in this order, as the payload's last field. An
  absent value is left out, never `null`.
- Addresses are four decimal numbers with no leading zeros. No host names, no IPv6, no
  public address, and no address of a virtual or container interface.
- A writer that supports song copying SHOULD always send `endpoint`. A change of any
  value is a change of the library: it is sent like an edit, after the same 8 seconds.
- A reader MUST NOT let `endpoint` stop a sync. A missing one means an older desktop. One
  that is not an object, or has no boolean `lanCapable`, counts as missing. An address
  outside the ranges above is left out and the others are kept.
- The addresses are hints. The phone MUST check the signed ping's proof
  (`lan-transfer-v1.md`, section 4) before it believes anything found there.
- The phone tries, in order: Bonjour, each of `lanIps`, then `tailscaleIp`. It says
  nothing about Tailscale when `tailscaleIp` is absent.

[`mobile-sync-v2-endpoint.vectors.json`](mobile-sync-v2-endpoint.vectors.json) holds
libraries sealed with and without it, and values a reader must survive.

Privacy rules. Writers MUST follow them, and readers SHOULD enforce them:

- No `local:`, `file:` or `spotify:local:` uri, and no path, ever. Songs from the
  listener's own files are left out completely: not even their titles go in.
- No cover or art URL (some carry signed tokens), no sign-in token, no account id of
  the listener, and no device name or device id.
- `follows[].id` is a catalogue id (`spotify:artist:…`, `spotify:album:…`, a YouTube
  channel or SoundCloud profile URL). Never a local path.

Forward compatibility: readers MUST ignore fields they do not know, and writers MUST
NOT remove the fields listed above. A breaking change is a new `v` with new HKDF
`info` strings and a new AAD suffix.

Rollback protection: a reader SHOULD remember the highest `rev` it has opened and
reject a blob whose payload `rev` is lower, even when its ETag is newer. The relay
cannot forge a payload, but it could replay an older one.

Expiry resets the revision. A library that nobody writes for 30 days is deleted. The
next write is a first write again, so it gets revision 1. If a reader enforces rollback
protection, it MUST treat a 404 as "nothing kept". After a 404 it forgets the highest
`rev` it remembered, so the library that comes back at revision 1 is accepted. Rotating
the key also starts again from revision 1, under a new id.

### Size and sharding

The wire body MUST be 1 MiB (1 048 576 bytes) or less. A typical track is about 100 to
130 bytes, so about 5000 liked songs plus playlists fit. Libraries larger than that
will be sharded in a later revision of this protocol. The design is reserved here and
not implemented in v:2:

- Shard n (n = 1, 2, …) lives at `/api/sync/<id>/<n>`, sealed the same way, with
  AAD `id + "/" + n + "|v:2"`.
- The root payload carries `"shards": N` and the root's `lists` and `liked` hold the
  first part; each shard holds `{ "v": 2, "rev": <root rev>, "shard": n, "lists": […], "liked": […] }`.
- Readers of v:2 that see `shards` and cannot fetch shards MUST show what the root
  holds, and say that the library is partial.

## 6. HTTP API

Base URL: `https://noobify-relay.<account>.workers.dev`, the same relay that noobify's
shared lists use (`NOOBIFY_RELAY` overrides it on the desktop). All paths are
`/api/sync/<id>`, where `<id>` matches `^[0-9a-f]{32}$`. Responses carry
`cache-control: no-store`. Error bodies are JSON `{ "error": "…" }`, and some also
carry `"rev"`.

### Headers

| Header | Direction | Value |
|---|---|---|
| `X-Sync-Write-Token` | request (PUT, DELETE) | the 64-hex `write_token` |
| `If-Match` | request (PUT) | `"<rev>"`, the revision being written over (`W/"<rev>"` is accepted) |
| `If-None-Match` | request (GET) | `"<rev>"` already held |
| `ETag` | response | `"<rev>"` (strong, quoted decimal) |
| `content-type` | PUT request / GET response | `application/octet-stream` |

### `PUT /api/sync/<id>` writes the library

Body: the wire bytes.

| Status | When |
|---|---|
| 201 | first write. The relay stores `SHA-256(write_token as UTF-8 hex text)`; body `{"rev":1}`, `ETag: "1"` |
| 200 | written over the kept revision; body `{"rev":n+1}`, `ETag: "n+1"` |
| 400 | bad id; missing or malformed write token; body under 28 bytes |
| 403 | the write token's hash is not the one stored, or the request comes from another site's page (an `Origin` that isn't noobify's) |
| 409 | `If-Match` names a revision that is not the kept one (stale), or names a revision when none is kept. The response's `ETag`/`rev` gives the current one |
| 413 | body (or its `content-length`) over 1 048 576 bytes |
| 415 | the `content-type` is not `application/octet-stream` |
| 428 | a library is kept, but the request has no `If-Match` |
| 429 | rate limited (`retry-after: 60`), or too much kept from this address today (`retry-after: 3600`) |

The first write MAY send `If-Match: "0"` or no `If-Match` at all. Every PUT resets
the library's expiry to 30 days (a sliding TTL). A library that nobody writes for 30
days is deleted.

Write-token check order: the token is checked (403) before the revision (409/428), so
someone without the token learns nothing from a PUT.

### `GET /api/sync/<id>` (and `HEAD`) reads the library

| Status | When |
|---|---|
| 200 | body is the wire bytes; `ETag: "<rev>"` |
| 304 | `If-None-Match` names the kept revision (or `*`); no body |
| 400 | bad id |
| 404 | nothing is kept |
| 429 | rate limited |

Reads need no token. Only someone who holds K can know the id, and only they can
decrypt the bytes.

### `DELETE /api/sync/<id>`

| Status | When |
|---|---|
| 204 | deleted |
| 400 | bad id, or missing or malformed token |
| 403 | wrong token |
| 404 | nothing is kept |
| 429 | rate limited |

### Concurrency

The revision is a monotonic integer that the relay assigns. A writer:

1. PUTs over the last revision it saw. On 200 or 201 it stores the new `ETag` revision.
2. On 409 or 428 it GETs (or reads the 409's `ETag`), opens and merges what is kept,
   and writes again over that revision.
3. Payload `rev` MUST equal the revision the write will get (that is, `If-Match` + 1),
   so readers can check it against the ETag.

In v:2 the desktop is the only writer. It does not merge: on a conflict it re-reads
the revision and writes its library again. Phones are read-only until a later
revision defines merging. Note that the relay keeps libraries in Cloudflare KV, which
is eventually consistent between Cloudflare locations, so `If-Match` is reliable for a
single writer but not a global lock between writers far apart.

### Rate limit

Requests from one address are limited to 30 per 60 s (Cloudflare's rate-limit binding
`SYNCS`, the same mechanism as shared lists' `SHARES`). An IPv6 address counts by its
/64, and its /48 and everyone together have larger limits of their own. What one address
may have kept in a UTC day, libraries and shared lists together, is limited too: 1,000
writes or 128 MB. The relay does not keep or log the address. The desktop sends a library 8 s after the last change in a run of edits,
and retries after 120 s on failure. Phones SHOULD poll no more than once a minute in
the foreground, using `If-None-Match`.

## 7. Pairing code and QR

The pairing code is K as 32 upper-case hex digits in 8 groups of 4, separated by `-`:

```
0001-0203-0405-0607-0809-0A0B-0C0D-0E0F
```

The QR text is `NOOBIFY:SYNC2:` followed by K as 32 upper-case hex digits, with no
separators:

```
NOOBIFY:SYNC2:000102030405060708090A0B0C0D0E0F
```

- Every character is in the QR alphanumeric set. The desktop encodes it in
  alphanumeric mode at error-correction level M, which gives a version 3 symbol
  (29 x 29 modules). The desktop always draws it dark on white with a 4-module quiet
  zone.
- When parsing either form, a phone MUST: trim, drop an optional case-insensitive
  `NOOBIFY:SYNC2:` prefix, delete spaces and `-`, and require exactly 32 hex digits
  (any case). Anything else is not a pairing code. A typo yields a different id, which
  reads as 404 ("no library at this code").
- The code is the whole secret. Anyone who has it can read the library, so show it only
  on request, and offer rotation.

## 8. Test vectors

These are fixed, published test values, never a real key. The canonical copy is
[`mobile-sync-v2-vectors.json`](mobile-sync-v2-vectors.json), and implementations
SHOULD run against that file.

| Name | Value |
|---|---|
| K | `000102030405060708090a0b0c0d0e0f` |
| salt | `noobify-sync-v2` |
| id | `52631064427e2f8be3847766fe5be3de` |
| write_token | `3e411cddc27f70f2743f44a213401cd819772ea3c2b48aecbc9f3d543f870475` |
| SHA-256(write_token), as the relay stores it | `751b28734ac3e1cd6cdf3056097a5c9779d95bd853a5afd8c1e3438f16b591b4` |
| aes_key | `456a7ce463bb9a0b54906b8615d778369da2b51d8c62c3d9c841f8d8905275f6` |
| nonce (fixed for the vector only) | `a0a1a2a3a4a5a6a7a8a9aaab` |
| AAD | `52631064427e2f8be3847766fe5be3de\|v:2` |
| tag | `ed58fbd955f8f78ce15372604d6549de` |
| pairing code | `0001-0203-0405-0607-0809-0A0B-0C0D-0E0F` |
| QR text | `NOOBIFY:SYNC2:000102030405060708090A0B0C0D0E0F` |

Plaintext (exact bytes, 636 bytes, UTF-8, no trailing newline):

```json
{"v":2,"rev":1,"updated_at":1767225600,"device":{"kind":"desktop","os":"windows","app":"0.5.4"},"lists":[{"id":"own:1767225600000","title":"Friday","tracks":[{"t":"Never Gonna Give You Up","u":"youtube:dQw4w9WgXcQ","a":"Rick Astley","d":213000}]}],"liked":[{"t":"Let's Groove","u":"spotify:track:4uLU6hMCjMI75M1A2tKUQC","a":"Earth, Wind & Fire","d":339000,"at":1767225600}],"follows":[{"kind":"artist","id":"spotify:artist:4QQgXkCYTt3BlENzhyNETg","name":"Earth, Wind & Fire"}],"crates":{"dig":{"mode":0,"sounds":0,"places":0,"eras":0,"depth":0},"saved":[]},"lyrics_offsets":[{"u":"youtube:dQw4w9WgXcQ","audio":"dQw4w9WgXcQ","ms":-400}]}
```

The ciphertext (same length as the plaintext) and the full wire
(`nonce || ciphertext || tag`) are the `ciphertext` and `wire` fields of the JSON file.
The wire begins `a0a1a2a3a4a5a6a7a8a9aaab54f178089c8a8b49…` and ends
`…ac2c1ff6ed58fbd955f8f78ce15372604d6549de`.

A conforming implementation:

1. derives `id`, `write_token` and `aes_key` from K and matches the table;
2. seals the plaintext under the fixed nonce and AAD and gets `wire` exactly;
3. opens `wire` back to the plaintext, and fails to open it with any other id in the AAD;
4. formats and parses the pairing code and QR text as above.

### Reader parity cases

[`mobile-sync-v2-parity.json`](mobile-sync-v2-parity.json) holds what a reader is
checked against beyond the vectors, the same cases the phone app's own tests use:

- pairing texts that MUST parse (with the key and id each gives) and ones that MUST NOT;
- the vector's wire with its last byte XOR `0x80`, which MUST NOT open;
- ETag headers and the revision each names. A reader takes an optional `W/`, then
  exactly one pair of double quotes around decimal digits; anything else names no
  revision (an unquoted `12`, `"-1"`, `""`);
- the wire's bounds: at most 1 048 576 bytes, and at least 28 (nonce and tag). A
  reader refuses a longer wire unopened;
- `node_sealed`: a library sealed by a second implementation under a random nonce and
  another test key, which every implementation MUST open to its `plaintext`.

src/sync.rs (cargo test) and relay/test-sync-parity.mjs (Node) check every case, and
src/sync.rs also seals a library under a fresh key for Node to open
(relay/sync-peer.mjs) and opens one Node seals, on every test run.
