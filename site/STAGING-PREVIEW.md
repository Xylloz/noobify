# Two Doors Local Staging Preview

Preview House Radio, Public Rooms, and Meet a stranger over a song in a real browser with real sound, completely local and with production locked.

## 1. Prerequisites

Install the relay's one runtime dependency (`ws`) once:

```sh
cd relay/node && npm ci --omit=dev --ignore-scripts
```

## 2. Start the staging relay and site preview

In terminal 1 (starts the Node relay on loopback only, with chat on and a second loopback address for two-tab Duet testing):

```sh
node relay/node/staging.mjs --port 8787 --chat --second-address
```

In terminal 2 (serves the static site with staging mode turned on for `/live/*` only):

```sh
node site/tools/serve.mjs 8790 --staging-relay http://127.0.0.1:8787
```

Open:

- Start page: `http://localhost:8790/live/`
- House Radio: `http://localhost:8790/live/radio`
- Public Rooms: `http://localhost:8790/live/rooms`
- Meet a stranger over a song: `http://localhost:8790/live/duet`

Without `--staging-relay`, `serve.mjs` serves the exact production headers and `/live/*` stays inert (`?relay=` is ignored and nothing connects to loopback).

## 3. Testing the stranger match alone with two tabs

The matchmaker never pairs two requests from the same IP address. With `--second-address` on `staging.mjs`, `127.0.0.2:8787` connects to the relay from `127.0.0.2`, so the relay sees a second stranger:

- **Tab 1:** `http://localhost:8790/live/duet` (talks to `http://127.0.0.1:8787`)
- **Tab 2:** `http://localhost:8790/live/duet?relay=http://127.0.0.2:8787` (talks to `http://127.0.0.2:8787`)

Press **Meet a Stranger** in both tabs. Both tabs pair into an unlisted two-person room. Add the same interest in both first to see a match on a shared interest.

## 4. Previewing from another computer over an SSH tunnel

When `staging.mjs` and `serve.mjs` run on a remote Linux machine and the browser runs on your laptop/desktop, forward all three loopback sockets:

```sh
ssh -N \
  -L 127.0.0.1:8790:127.0.0.1:8790 \
  -L 127.0.0.1:8787:127.0.0.1:8787 \
  -L 127.0.0.2:8787:127.0.0.2:8787 \
  <user>@<remote-host>
```

Then open in the browser on your computer:

- **Tab 1:** `http://localhost:8790/live/`
- **Tab 2 (for Duet):** `http://localhost:8790/live/duet?relay=http://127.0.0.2:8787`

### Note for macOS (or systems without a `127.0.0.2` loopback alias)

If binding local `127.0.0.2:8787` fails on your client computer, either add the alias once (`sudo ifconfig lo0 alias 127.0.0.2 up`) or forward the remote `127.0.0.2:8787` to a second port on local `127.0.0.1`:

```sh
ssh -N \
  -L 127.0.0.1:8790:127.0.0.1:8790 \
  -L 127.0.0.1:8787:127.0.0.1:8787 \
  -L 127.0.0.1:8788:127.0.0.2:8787 \
  <user>@<remote-host>
```

Then open Tab 2 at `http://localhost:8790/live/duet?relay=http://127.0.0.1:8788`. Traffic still enters the remote Linux host on `127.0.0.2:8787`, where `staging.mjs --second-address` relays it from `127.0.0.2`.

### Why the relay accepts the browser's `Origin` over the tunnel

`staging.mjs` allows `http://localhost:8790` and `http://127.0.0.1:8790` by default (`STAGING_DEFAULT_ORIGINS` in `relay/node/staging.mjs`). Because the browser opens `http://localhost:8790/live/...`, every HTTP request, CORS preflight, and WebSocket upgrade carries `Origin: http://localhost:8790` on both the `127.0.0.1:8787` and `127.0.0.2:8787` forwards, which the relay accepts without extra `--origin` flags. If you pick a different site port (for example `8795`), pass `--origin http://localhost:8795` to `staging.mjs`.
