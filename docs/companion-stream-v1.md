# noobify companion, protocol v1

How the phone app hears what noobify plays on the person's computer, live, and steers
it: a remote control, and an output switch between `This iPhone` and `Your Computer`.
This document is the whole contract. Both programs carry it and its test vectors,
[`companion-stream-v1.vectors.json`](companion-stream-v1.vectors.json), byte for byte,
and both test against the vectors. A change is made in both programs at once, never in
one.

The keywords MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119. All binary numbers
are unsigned and big-endian. "The computer" is noobify on the desktop.

## 1. Overview

```
pairing secret K (the 16 bytes of mobile sync v:2, already on both sides)
   |
   +-- lan-transfer-v1 keys --> the request is signed, the answer proven (section 2)
   |
   +-- HKDF-SHA256, with 16 fresh bytes of the phone and 16 of the computer
          +--> key c2s: AES-256-GCM, phone to computer
          +--> key s2c: AES-256-GCM, computer to phone

phone --GET /v1/companion, signed, Upgrade: websocket--> computer (the port of the song copy)
phone <--101, X-Noobify-Proof--------------------------- computer
phone <--hello: the computer's 16 bytes----------------- computer   (the only unsealed frame)
phone ==sealed frames: JSON============================> computer
phone <=sealed frames: JSON and Opus==================== computer
```

There is no new account, password, port or pairing step. The server is the one of
`lan-transfer-v1.md` (its preferred port is 47823) and is on when that one is.

## 2. Opening

The phone sends an HTTP/1.1 WebSocket request (RFC 6455, version 13):

- `GET /v1/companion`, with no query, `Upgrade: websocket`, `Connection: Upgrade`,
  `Sec-WebSocket-Version: 13` and `Sec-WebSocket-Key`. No extension and no subprotocol
  is agreed on, whatever is offered.
- `X-Noobify-Time`, `X-Noobify-Nonce` and `X-Noobify-Auth`, exactly as
  `lan-transfer-v1.md` section 3 says, for the method `GET`, the path `/v1/companion`
  and an empty range line.
- The nonce is **the phone's half of the keys** (`client_nonce`): 16 bytes from the
  system's secure random numbers, fresh for each request.

The computer checks the signature before anything else (`lan-transfer-v1.md` section 3).

| Answer | When | Proof |
|---|---|---|
| 101 | accepted; the connection is a WebSocket from here on | yes, over an empty body |
| 401 `{"error":"auth"}` | another key, a malformed or missing header, or a nonce used before | no |
| 401 `{"error":"clock","now":...}` | signed right, over 300 seconds off | yes |
| 404 `{"error":"not_found"}` | a computer that has no companion | yes |
| 405 `{"error":"method"}` | not `GET` | yes |
| 426 `{"error":"upgrade"}` | not a WebSocket request | yes |
| 503 `{"error":"busy"}` | 3 companion connections are open already, or the server is busy | yes, unless refused before the signature was looked at |

The phone MUST check `Sec-WebSocket-Accept`, and `X-Noobify-Proof` as
`lan-transfer-v1.md` section 4 says with the status `101` and the SHA-256 of an empty
body, before it goes on.

The computer then sends its hello, one binary message of 18 bytes, the only one that is
not sealed:

| Bytes | Value |
|---|---|
| 0 | `0x00`: hello |
| 1 | `0x01`: the version. On another one, the phone closes |
| 2..17 | `server_nonce`: 16 fresh random bytes |

A hello changed on the way gives the two sides different keys, and nothing opens.

The phone MUST then send its first sealed frame within 5 seconds: a `ping` (section 6).
Only once that has opened does the computer send anything sealed, and only then is it
the phone's connection: an older one is closed with 4409. (So a request somebody else
caught and forwarded first gets nothing and displaces nobody.)

## 3. Keys

| Parameter | Value |
|---|---|
| IKM | K: the 16 raw bytes of the pairing key |
| Hash | SHA-256 (HKDF, RFC 5869) |
| Salt | `client_nonce` followed by `server_nonce`: 32 bytes |

| Output | `info` (ASCII, no terminator) | Length |
|---|---|---|
| key c2s | `noobify-companion-v1/c2s` | 32 bytes |
| key s2c | `noobify-companion-v1/s2c` | 32 bytes |

Both are HKDF-Expand of the same PRK. They live as long as the connection, and MUST NOT
be logged, stored or used for another.

## 4. Sealed frames

Every WebSocket message after the hello, both ways, is binary and is one sealed frame:

| Bytes | Value |
|---|---|
| 0 | kind: `0x01` control (JSON, UTF-8), `0x02` sound |
| 1..8 | counter, u64: the frame's number, `0` for the first each way, one more for each |
| 9.. | AES-256-GCM ciphertext, as long as the plaintext |
| last 16 | GCM tag |

- Key: c2s or s2c, by the way it goes.
- GCM nonce (12 bytes): four zero bytes, then the 8 counter bytes.
- Additional authenticated data: bytes 0..8, as sent.
- One counter runs over control and sound frames together. A sender MUST NOT use a
  number twice, and closes before the counter would wrap.
- A receiver accepts exactly the next number. A frame that is a repeat, out of order or
  after a gap, does not open, is too short, or is of another kind MUST NOT be acted on
  and ends the connection (4401). Nothing after it is read.
- Sound goes only from the computer to the phone; a sound frame from the phone ends the
  connection (4400).
- WebSocket's own ping, pong and close frames are allowed and carry nothing.

A frame from the phone is at most 16 384 bytes. One from the computer is at most
1 MiB (covers are the largest).

## 5. What a song is called: ids

Only these seven fields of a song ever leave the computer:

```json
{"id":"…","title":"…","artist":"…","album":"…","dur_ms":215000,"art_hash":"…","liked":false}
```

An address (`youtube:…`, `soundcloud:…`, `spotify:…`, `deezer:…`, a file's path, any
link) MUST NOT be sent, in any field of any message. In its place:

```
id = hex( HMAC-SHA256(session_salt, address)[0..8] )       16 lower-case hex characters
```

| Of | HMAC input |
|---|---|
| a song | its address |
| a playlist (`context_id`) | `list ` and its own id |
| a cover (`art_hash`) | `art ` and the cover's address |
| the run (`welcome.run`) | nothing (an empty input) |

- `session_salt` is 32 random bytes the computer makes when its server starts and never
  sends. The phone cannot check an id; it only gives back ids it was given.
- Ids are good as long as `welcome.run` is the same. On another `run` the phone MUST
  forget every id, and every cover kept by its `art_hash`.
- `art_hash` is a name to ask for and keep a cover by, not a hash of its bytes.
- The computer remembers the latest 50 000 songs it named. An older id, or one never
  given, is answered `not_found`.
- Titles, names, and lines of lyrics are cleaned before they are sent, so that none of the
  vectors' `never_sent` is in any of them, in any case of letters, titles included. Each
  word (as spaces part them) that is a link, a service's id, a service's picture host or
  a path is left out whole. A service's name, `Local`, `File` or `Http` with a colon and
  nothing more is a word like any other but for its colon, which goes: `Spotify: the
  story` is sent as `Spotify the story`. (The vectors' `words`. Of a path with spaces in
  the middle of a text, a last part that names no place by itself may be left.) A title of which
  nothing is left is `Untitled`. Each is one line of at most 200 characters, and
  lyrics are at most 1000 lines. The phone
  MUST show them as plain text.

## 6. From the phone

One JSON object a frame, with a `type`. Fields that are not known are ignored. Numbers
are integers from 0 to 2^53-1, but for `volume`.

| Message | Meaning |
|---|---|
| `{"type":"ping","n":N,"seen":S}` | the phone is there. `S`: the counter of the latest frame it opened, `null` before the first. Answered by `pong` with the same `n` |
| `{"type":"play"}`, `pause`, `next`, `prev` | as the buttons on the computer |
| `{"type":"seek","pos_ms":P}` | to `P` in the song |
| `{"type":"set_output","output":"phone"}` or `"pc"` | the output switch |
| `{"type":"set_pc_volume","volume":V}` | the computer's own volume, 0 to 1 (cut to that). It never changes how loud the sound sent to the phone is |
| `{"type":"play_track","id":ID,"context_id":LIST}` | plays a song; with `context_id` (optional), in that playlist, which becomes the queue |
| `{"type":"play_queue_index","index":I,"id":ID}` | plays the queue's song at place `I`; `id` (optional) is the song the phone showed there, played if the queue has moved meanwhile |
| `{"type":"queue_next","id":ID}` | plays it after the current song |
| `{"type":"toggle_like","id":ID}` | likes the song, or no longer. Shown by a later `state` |
| `{"type":"set_repeat","repeat":R}` | `"off"`, `"all"` or `"one"` |
| `{"type":"set_shuffle","shuffle":B}` | |
| `{"type":"get_playlists","page":G}` | answered by `playlists` |
| `{"type":"get_playlist_tracks","context_id":LIST,"page":G}` | answered by `playlist_tracks` |
| `{"type":"get_queue","page":G}` | answered by `queue_page` |
| `{"type":"get_art","art_hash":A}` | answered by `art` or `art_missing` |

The phone MUST ping right after the hello and then once a second, also while nothing
plays, and MUST NOT ping from code that goes on when its reading or playing has stopped.
`seen` MUST be the counter of a frame it has really opened (section 9 is built on it).

Without an answer of its own, a request that is carried out shows in the next `state`.
One that is not is answered `error`.

## 7. From the computer

| Message | When |
|---|---|
| `welcome` | first of all, once |
| `state` | after `welcome`; within about 100 ms of a change; at a new epoch at once; and once a second |
| `lyrics` | once for each song that comes on, when its words are known (`lines` empty when it has none) |
| `art` | for each song that comes on, and when asked for |
| `playlists`, `playlist_tracks`, `queue_page` | when asked for |
| `art_missing` | the cover cannot be had now |
| `pong` | for each `ping` |
| `error` | `{"type":"error","code":C}`: `bad_message`, `not_found` or `not_ready` (nothing can be played yet) |

The vectors' `messages` hold one of each.

`{"type":"welcome","version":1,"name":"Living Room","run":"…"}`

`state`:

| Field | Meaning |
|---|---|
| `seq` | goes up by one with each `state` of the connection |
| `epoch` | the sound's epoch now (section 8) |
| `playing`, `loading` | |
| `output` | `"phone"` or `"pc"` |
| `pc_volume` | 0 to 1 |
| `pos_ms`, `dur_ms` | in the song |
| `pos_pts_ms` | the `pts_ms`, in `epoch`, of the sound that is at `pos_ms`; `null` when no sound is sent. The place of what the phone plays at `pts` is `pos_ms + (pts - pos_pts_ms)` |
| `repeat`, `shuffle` | as in `set_repeat`, `set_shuffle` |
| `track` | the seven fields, or `null` |
| `queue_index`, `queue_len` | the song's place in the queue, in the order it plays, or `null`; and how long the queue is |

`lyrics`: `{"id":…,"synced":B,"lines":[{"ms":12300,"text":"…"},…]}`; `ms` is `null` in
each line when `synced` is false.

Pages hold at most 100 rows. `page` counts from 0; `pages` is at least 1; a page past the
end has no `items`. `playlists` rows are `{"id","title","count"}`. `queue_page` says with
`first_index` which place in the queue its first row has.

`art`: `{"art_hash":…,"mime":"image/jpeg","data":"<standard base64, padded>"}`, at most
512 KiB (524 288 bytes) before base64, at most 640 pixels a side. The phone SHOULD keep
covers by `art_hash` while `run` is the same.

## 8. Sound

A sound frame's plaintext is 18 bytes of header, then one Opus packet (RFC 6716):

| Bytes | Field | Value |
|---|---|---|
| 0..3 | `stream_epoch` | u32 |
| 4..7 | `seq` | u32: one more for each sound frame of the connection, over all epochs, from 0; wraps |
| 8..15 | `pts_ms` | u64: where the packet begins, in ms from its epoch's first: 0, 20, 40, … |
| 16 | `codec` | u8: `1` = Opus, 48 000 Hz, 2 channels, 20 ms (960 samples a channel). A frame of another codec is skipped |
| 17 | `flags` | u8: bit 0 = the first frame of its epoch. Other bits are 0 and ignored |

- It is variable-rate, about 160 kbit/s. The volume of the computer is not in it; blends
  between songs, and the equaliser, are.
- Sound is sent only while `output` is `phone` and music plays.
- The encoder begins anew with each epoch: so MUST the decoder. The codec's own delay is
  312 samples at each epoch's start.

**Epochs.** A seek, a skip, a pause, a switch of output, and a gap (the connection too
slow, other speakers on the computer) each begin a new epoch, always a higher number,
wrapping at 2^32. A song that runs into the next does not. When the phone learns of a new
epoch, from `state` or from a sound frame, whichever is first, it MUST at once throw away
all sound of any other epoch that it has not played yet, and sound frames of an older one
that still arrive. The two together MUST leave no old sound playing 80 ms after the
computer said so.

A pause throws away what the phone had waiting, and playing on goes on from where the
computer was: up to that much of the song is not heard. The phone SHOULD therefore keep
its buffer short (100 to 250 ms).

## 9. Where it is heard, and when the phone is gone

- The output is the computer's to keep. It starts as `pc`.
- `play_track` and `play_queue_index` switch it to `phone` before the song starts, unless
  the phone has sent a `set_output` since the computer's server started: then it stays
  where that put it.
- With `phone`, the computer's speakers fade out without a click, inaudible within a
  tenth of a second and at complete silence within a fifth, and stay silent. With `pc`, they fade in and no sound is sent.
- **The phone gone.** The computer takes the phone to be hearing when a `ping` has a
  higher `seen` than the ping before it. When, with the output on `phone`, 5 seconds pass
  without that (the connection lost, the phone asleep, its program stuck though still
  connected), the computer pauses the music, 5.5 seconds after the last sign at the
  latest. **It MUST NOT give the music to its own speakers then or later by itself.** The
  output stays `phone`, silent, until the phone is back and says otherwise, or a person at
  the computer presses play there.
- Back after a loss, the phone opens a new connection. Playing on is the person's to ask
  for (`play`).

## 10. Closing

| Code | Meaning | The phone |
|---|---|---|
| 1001 | the computer is stopping, or the connection failed | tries again, more and more slowly |
| 4400 | a message that is not one, or too much asked for at once | does not try again by itself |
| 4401 | a frame that did not open, or was not the next | opens a new connection, once |
| 4408 | nothing from the phone for 15 seconds, or no first frame within 5 | tries again |
| 4409 | the phone has another connection | does nothing |

The connection may also end with no close frame.

## 11. What this protects, and what not

- Someone on the same network can neither read nor change nor repeat anything of the
  connection after the hello, nor open one. They can see that there is one, how much is
  sent and when, and can cut it.
- Whoever has K can control what plays on the computer and hear it. Making K anew in
  mobile sync ends that: the server starts again with the new one.
- The keys come from K and are not of a Diffie-Hellman exchange: someone who recorded a
  connection and gets hold of K later can open the recording.

## 12. Test vectors

[`companion-stream-v1.vectors.json`](companion-stream-v1.vectors.json), fixed public
test values with K = `000102030405060708090a0b0c0d0e0f`:

- `kdf.cases`: the two keys for three sets of K and nonces.
- `handshake`: whole requests, each with what the computer answers when its clock is
  `computer_clock`: accepted, another key (401), sent again (401), a clock too far off.
- `hello`: the frame.
- `frames`: sealed frames of one connection (the first `kdf` case), each way in order,
  control and sound, with key, counter, nonce, additional data, plaintext and frame.
- `refused`: a receiver that has opened `opened_before` MUST refuse `frame`; `why` is
  `number` (a repeat, or out of order), `forged` (another key, or changed) or `shape`.
- `opaque_ids`: ids under a fixed salt, with the exact HMAC input.
- `words`: text as it is kept, and as it is sent.
- `never_sent`: what no field of any message may contain, in any case of letters. It
  holds for every field but `art`'s `data` (a picture's base64 may spell anything), so a
  phone MAY refuse a message that has one of them in another field. It is
  to be looked for in the text of the fields, once read, not in the JSON as sent: there
  a quotation mark after a colon is written `:\"`.
- `audio_heads`: headers with their fields (`pts_ms` as text: it can be over 2^53).
- `messages`: one of each message, both ways, as JSON.
- `opus`: 25 packets (half a second) made by the computer's own encoder of a 440 Hz tone,
  left at 0.5 and right at 0.25 of full scale: raw (`packet`), and as sealed sound frames
  (`sealed`, one connection from counter 0 under `key`); with what the reference decoder
  makes of them (`reference_pcm`), its RMS each side after the first two frames, and the
  tone's formula.

A conforming phone derives the keys, opens every frame of `frames` and `opus`, refuses
every one of `refused`, reads every `audio_heads` and `messages.from_computer`, and
decodes `opus` to sound whose correlation with `reference_pcm` is at least 0.98 on each
side after the first two frames, at the best delay of up to 960 samples either way.
Opus encoders may differ by platform in single bytes; decoding is what is held to.
