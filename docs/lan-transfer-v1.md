# noobify song copy over the network, protocol v1

How the phone app copies the person's own music files from their computer: at home
over Wi-Fi, or from outside over Tailscale. This document is the whole contract. Both
programs carry it and its test vectors,
[`lan-transfer-v1.vectors.json`](lan-transfer-v1.vectors.json), byte for byte, and
both test against the vectors. A change is made in both programs at once, never in one.

The keywords MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Overview

```
pairing secret K (the 16 bytes of mobile sync v:2, already on both sides)
        |
        +-- HKDF-SHA256 --> request key   (32 bytes: the phone signs every request)
        +-- HKDF-SHA256 --> response key  (32 bytes: the computer signs its answers)
        +-- HKDF-SHA256 --> id            (32 bytes: the first 8, as hex, label the computer)

phone --GET /v1/... + X-Noobify-Time, X-Noobify-Nonce, X-Noobify-Auth--> computer
phone <--status, body, X-Noobify-Proof-------------------------------------- computer
```

The computer answers only requests signed with the request key. The phone believes
only answers signed with the response key, and checks every copied file against the
SHA-256 in the signed manifest. There is no new account, password or pairing step.

A plain bearer token is not used on purpose: anyone on the same Wi-Fi could read it
from one request and use it again, and a false computer that announces itself could
collect it.

What is not protected: on home Wi-Fi the bytes travel as plain HTTP. Someone on the
same network can see which files are copied and read their bytes and names, but can
neither ask the computer for anything nor change what the phone keeps (section 6).
Over Tailscale the connection is encrypted by Tailscale itself.

## 2. Keys

| Parameter | Value |
|---|---|
| IKM | K: the 16 raw bytes of the mobile sync v:2 pairing key (see `mobile-sync-v2-protocol.md`, section 2), not its hex text |
| Hash | SHA-256 (HKDF, RFC 5869) |
| Salt | the 14 ASCII bytes `noobify-lan-v1` |

| Output | `info` (ASCII, no terminator) | Length | Use |
|---|---|---|---|
| request key | `request` | 32 bytes | HMAC-SHA256 key of `X-Noobify-Auth` |
| response key | `response` | 32 bytes | HMAC-SHA256 key of `X-Noobify-Proof` |
| id | `id` | 32 bytes | its first 8 bytes as 16 lower-case hex characters: the public id |

Each output is a separate HKDF-Expand of the same PRK. K and the two keys MUST NOT
be logged, shown, or put in a URL, a Bonjour record or a file other than the system's
keystore. The public id MAY be shown and is announced (section 7). Rotating K in mobile
sync changes all three, so the phone must be linked again.

## 3. Signed requests

Every request carries three headers, ping included:

| Header | Value |
|---|---|
| `X-Noobify-Time` | Unix time in seconds, ASCII decimal: `0`, or a digit 1-9 then at most 11 digits. No sign, no leading zero, no space |
| `X-Noobify-Nonce` | 16 fresh random bytes, as exactly 32 lower-case hex characters |
| `X-Noobify-Auth` | HMAC-SHA256(request key, signed text), as exactly 64 lower-case hex characters |

The signed text is these six lines, joined by a single `\n` (0x0A), with no `\n` at
the end:

```
noobify-lan-v1
<METHOD>
<path>
<range>
<time>
<nonce>
```

- `<METHOD>`: the method as on the request line, e.g. `GET`.
- `<path>`: the request target exactly as on the request line, byte for byte: with
  its percent-encoding as sent and its query, if any. Nothing is decoded or
  normalised before signing or checking.
- `<range>`: the value of the `Range` header as sent, without the spaces or tabs
  HTTP allows around a header value; an empty line when there is no `Range` header.
- `<time>` and `<nonce>`: the two header values, exactly as sent.

Example (from the vectors, `requests[3]`):

```
noobify-lan-v1
GET
/v1/track/3f1c9a0d5e7b2468ace013579bdf0246
bytes=1000-1999
1767225605
303132333435363738393a3b3c3d3e3f
```

### How the computer checks a request

In this order, before anything else about the request is looked at:

1. All three headers are there, once each, in the formats above (lower case only),
   and the request has at most one `Range` header. Otherwise: 401 `auth`.
2. The HMAC of the signed text, made from the request as received, equals
   `X-Noobify-Auth`, compared in constant time. Otherwise: 401 `auth`.
3. The time is within 300 seconds of the computer's clock, either way (a difference of
   exactly 300 is accepted). Otherwise: 401 `clock` (below).
4. The nonce has not been accepted before. Otherwise: 401 `auth`. An accepted nonce
   is remembered until 300 seconds after its request's time have passed on the
   computer's clock (after that, step 3 refuses the request anyway), in a list of at
   most 8192. When that list is full
   of nonces still within their window, the request is answered 503 `busy` and its
   nonce is not remembered (never forgotten early, which would let a request be used
   twice).

Only then are the method and path looked at. The two 401 answers:

| Body (exact bytes) | When | `X-Noobify-Proof` |
|---|---|---|
| `{"error":"auth"}` | steps 1, 2 or 4 fail | never: nothing is said to a caller whose signature is wrong |
| `{"error":"clock","now":<the computer's Unix seconds>}` | the signature is right, the time is not | yes: the phone can trust it and tell the person to set their clock |

Every other answer before step 2 has passed (busy, a request too large or too slow)
also carries no proof.

## 4. Signed answers

Every answer to a request that passed step 2 carries `X-Noobify-Proof`, except the
bytes of a track (200 or 206 of `/v1/track/<id>`, which the manifest's SHA-256
covers instead). The proof is HMAC-SHA256(response key, proof text) as 64 lower-case
hex characters. The proof text is four lines, joined by `\n`, with no `\n` at the end:

```
noobify-lan-v1
<the request's nonce, as sent>
<the status, three decimal digits>
<SHA-256 of the body exactly as sent, 64 lower-case hex characters>
```

An empty body hashes to `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`.
The phone MUST check the proof, in constant time, before it uses a ping, manifest,
art or clock answer, and MUST refuse one without a proof or with a wrong one.

## 5. Addresses

Only `GET`. After the signature check: a path that is not one of the four below is
404 `{"error":"not_found"}`; one of them with any other method is 405
`{"error":"method"}` with `Allow: GET`. Paths are matched as sent, byte for byte: no
percent-decoding, no case folding, no trailing slash, no query. The computer reads no
request body.

Every answer has `Content-Length`, `Cache-Control: no-store` and `Connection: close`,
and no chunked body. JSON bodies are UTF-8 without a BOM, with
`Content-Type: application/json`. Readers MUST ignore fields they do not know. Every
number in a JSON body is an integer from 0 to 2^53-1, written without a fraction or
exponent.

### `GET /v1/ping`

```json
{"version":1,"deviceName":"Living Room","trackCount":2}
```

- `version`: 1.
- `deviceName`: the computer's name as its owner set it in the system, at most 64
  characters; `""` when it cannot be read. This is the only place the name is told.
- `trackCount`: how many tracks the manifest lists right now.

### `GET /v1/manifest`

```json
{"version":1,"tracks":[Track, ...],"preparing":3,"unknownOrigin":1,"overLimit":0}
```

- `tracks`: ordered by `id`, ascending, comparing the ASCII bytes.
- `preparing`: files of the library whose SHA-256 is still being worked out. They are
  left out of `tracks` until it is known; ask again later.
- `unknownOrigin`: files left out because it cannot be told that they are the
  person's own (section 8).
- `overLimit`: files left out because the list is full (at most 50 000 tracks; the
  lowest ids are kept).
- The whole body is at most 32 MiB (33 554 432 bytes).

Track (every field is always present):

| Field | Type | Meaning |
|---|---|---|
| `id` | string, exactly 32 lower-case hex characters | opaque, the same for the same file across starts; looked up in the computer's index, never a path or part of one |
| `title` | string, 1 to 200 characters | from the file's tags, or its file name without the extension when they have none |
| `artist` | string, at most 200 characters | `""` when unknown |
| `album` | string, at most 200 characters | `""` when unknown |
| `durationMs` | integer | length in milliseconds, `0` when unknown |
| `sizeBytes` | integer | the file's size |
| `sha256` | string, 64 lower-case hex characters | SHA-256 of the whole file |
| `mime` | string | from `ext`, by the table below |
| `ext` | string | the file's extension in lower case without the dot: one of the table below |
| `artHash` | string or `null` | SHA-256 (64 lower-case hex) of the cover served at `/v1/art/<artHash>`, `null` when there is none |
| `mtime` | integer | when the file last changed, Unix seconds |

| `ext` | `mime` |
|---|---|
| `mp3` | `audio/mpeg` |
| `wav` | `audio/wav` |
| `flac` | `audio/flac` |
| `m4a`, `alac` | `audio/mp4` |
| `aac` | `audio/aac` |
| `ogg`, `oga`, `opus` | `audio/ogg` |
| `wma` | `audio/x-ms-wma` |
| `aif`, `aiff` | `audio/aiff` |

A file with another extension is not in the library. A manifest never holds a path, a folder name, a user name or a computer name.

### `GET /v1/track/<id>`

`<id>` is exactly 32 lower-case hex characters, and a track of the manifest. Anything
else is 404. The computer finds the file by the id in its index, and refuses (404) a
file that is no longer inside the music folders, is reached through a link that leads
out of them, or is not a regular file.

- Without `Range`: 200 with the whole file.
- `ETag` is the SHA-256 in double quotes: `"<sha256>"`. `Accept-Ranges: bytes`.
  `Content-Type` is the track's `mime`.
- `Range` takes exactly one of `bytes=<a>-<b>`, `bytes=<a>-` or `bytes=-<n>`, where
  each number is 1 to 19 decimal digits and nothing else is in the value. A satisfiable
  one is 206 with `Content-Range: bytes <first>-<last>/<size>`; `<b>` past the end is
  cut to the last byte, and `bytes=-<n>` with `<n>` over the size is the whole file.
  Everything else (start at or past the size, `bytes=-0`, `<a>` greater than `<b>`, two
  ranges, another unit, a space, a sign) is 416 with `Content-Range: bytes */<size>`.
  The vectors' `ranges` list the cases.
- `If-Range: "<sha256>"`: when it names the current ETag the `Range` is honoured;
  otherwise the whole file is sent with 200, as RFC 9110 says.
- When the file on disk is not the one the manifest describes (its size or its time
  changed since its SHA-256 was worked out), the answer is 409 `{"error":"changed"}`,
  with a proof, and the file is looked at again in the background. Ask for the manifest
  again later.
- A file that changes while it is being sent cannot be told in time; the phone finds
  out by the SHA-256 (section 6).

### `GET /v1/art/<hash>`

`<hash>` is exactly 64 lower-case hex characters, the `artHash` of a manifest track.
200 with the cover's bytes, `Content-Type: image/jpeg`, `image/png`, `image/webp` or
`image/gif`, at most 8 MiB, with a proof. Unknown hash: 404.

## 6. What the phone checks

- Every answer except track bytes carries a valid proof for its own request's nonce
  (section 4).
- The bytes of a track, put together from however many parts, have the SHA-256 of
  the manifest. Otherwise they are thrown away, and the track is asked for again from
  the start after a new manifest.
- A cover's bytes have the SHA-256 of their `artHash`.
- The 503 `busy` answer means: try again after the `Retry-After` seconds.

## 7. Finding the computer

- Bonjour (DNS-SD over mDNS) service type `_noobify._tcp`, in the `local.` domain.
- Instance name: `Noobify ` followed by the first 4 hex characters of the public id,
  e.g. `Noobify 1959`. Nothing of the computer's own name is announced; the phone
  learns that from the signed ping.
- TXT record: exactly two keys, `v=1` and `id=<public id>`.
- Host: the SRV record names a host of the computer's own,
  `noobify-<the first 8 hex characters of the public id>.local.`, whose A records the
  computer answers itself. The computer's own `.local` name is never announced, and
  no AAAA record is: in v1 the computer listens on IPv4 only.
- The port is the one announced (the computer prefers 47823 and takes another when
  that one is in use).
- Where Bonjour does not reach (a router or firewall that drops multicast, or away from
  home), the phone uses the addresses the computer wrote into the encrypted library:
  `endpoint` in `mobile-sync-v2-protocol.md`, section 5. In order: Bonjour, each of
  `lanIps`, then `tailscaleIp`. An address and port typed by the person come last; a
  Tailscale name works there too, by its IPv4 address.
- The phone recognises its computer by the public id, which it derives from K itself,
  and MUST still check the proof of the ping: anyone can announce any id.
- Nothing is announced, and nothing listens on the network, until the person turns the
  function on in Settings.

## 8. Limits and rules of the computer

- Only the person's own audio files, in the music folders they chose: never anything
  the app fetched or cached from an online service. The computer keeps a lasting list,
  by content, of every file the app itself fetched or exported; a file on that list,
  or inside one of the app's own folders, is left out and counted as `unknownOrigin`,
  wherever it was moved or renamed to. When that list cannot be read, the manifest
  lists no tracks at all. The list cannot recognise a file the app saved that was
  moved out of its folders before the list existed, a file whose tags were changed at
  both its start and its end, or a file encoded again into another format.
- Only this computer, a home network and Tailscale are answered; an address in
  100.64.0.0/10 only when the computer's own end of the connection is in that range
  too. Anything else is closed unanswered.
- At most 8 connections at once, and at most 4 from one address (the phone needs at
  most 3 for tracks and 1 for another request); one more is answered 503 `busy` with
  `Retry-After: 2` and closed. At most 3 tracks are sent at once; another track
  request is answered 503 `busy` the same way.
- A request's line and headers together are at most 8 KiB and must arrive within 10
  seconds; otherwise the connection is closed with no answer. A reader that takes
  nothing for 30 seconds is cut off.
- Files are read and sent in pieces, never whole into memory.

## 9. Test vectors

[`lan-transfer-v1.vectors.json`](lan-transfer-v1.vectors.json), fixed public test
values with K = `000102030405060708090a0b0c0d0e0f`:

- `keys`: the three HKDF outputs and the public id.
- `requests`: requests with their signed text and `X-Noobify-Auth`.
- `verdicts`: what the computer answers each request at the time `now`: status and,
  for 401, which body. Every case but `good` and its two edges is a request to refuse.
- `replay`: the same signed request twice; the second is 401 `auth`.
- `proofs`: answers with the SHA-256 of their body, their proof text and proof;
  `wrongProof` is one a phone MUST refuse.
- `ranges`: `Range` values for a file of 1000 bytes, with status and `Content-Range`.
- `paths`: request targets, each correctly signed, that are answered 404 without any
  file being opened.
- `etag`, `bonjour`, `bodies`: the exact forms of section 5, 7 and 3.

A conforming implementation derives the keys, makes every `auth` and `proof` exactly,
and (the computer) answers every `verdicts`, `ranges` and `paths` case as listed.
