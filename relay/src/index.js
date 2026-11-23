// noobify's listen-along relay.
//
// A listener who shares their song on Discord opens a room (a random id, in the Join
// secret Discord hands their friends) as its host, with a key only they know. Each
// friend who clicks Join connects to the same room and is sent what the host is
// playing, then every change: another song, a pause, a seek. The host is told how
// many are listening, which Discord shows as the party's size. A friend may ask the
// host for something (play, pause, a jump, next, back, another song): the ask goes to
// the host alone, whose noobify does it and tells the room as for any change.
//
// Nothing is kept but the host's key: the song lives in the room's memory while the
// room is open. Messages are small and few, and a room holds at most ten.

const ROOM_ID = /^[A-Za-z0-9_-]{16,40}$/;
const KEY = /^[A-Za-z0-9_-]{16,64}$/;
// Discord's parties hold ten: the host and nine friends.
const MOST_LISTENERS = 9;
const MOST_BYTES = 8 * 1024;
// A host says something when the song changes, pauses or jumps: a few a second at most.
const MOST_PER_10S = 30;
// A listener asks for something now and then; a burst of skips at most.
const MOST_ASKS_PER_10S = 15;
const ASKS = new Set(["play", "pause", "seek", "next", "prev", "song", "queue"]);

const LOGO = "https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/noobify.png";
const GET = "https://github.com/Xylloz/noobify-releases/releases/latest";
const PLAYABLE = /^(youtube:[A-Za-z0-9_-]{6,20}|soundcloud:[0-9A-Za-z:_-]{1,40}|spotify:track:[A-Za-z0-9]{22}|deezer:[0-9]{1,20})$/;

const escape = (s) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

// The song on the web, for a friend without noobify.
function onTheWeb(uri, title, artist) {
  const search = encodeURIComponent(`${artist} ${title}`.trim());
  if (uri.startsWith("youtube:")) return `https://www.youtube.com/watch?v=${uri.slice(8)}`;
  if (uri.startsWith("spotify:track:")) return `https://open.spotify.com/track/${uri.slice(14)}`;
  if (uri.startsWith("deezer:")) return `https://www.deezer.com/track/${uri.slice(7)}`;
  if (uri.startsWith("soundcloud:")) return `https://soundcloud.com/search/sounds?q=${search}`;
  return `https://www.youtube.com/results?search_query=${search}`;
}

// "Play on noobify": what a song's title on a listener's Discord status opens. It
// asks the browser to open the song in noobify (Windows asks first), and offers
// noobify to anyone without it, and the song on the web.
function playPage(url) {
  const uri = url.searchParams.get("u") || "";
  const title = (url.searchParams.get("t") || "").slice(0, 200);
  const artist = (url.searchParams.get("a") || "").slice(0, 200);
  if (!PLAYABLE.test(uri) || !title) {
    return Response.redirect(GET, 302);
  }
  const open = `noobify://play?u=${encodeURIComponent(uri)}&t=${encodeURIComponent(title)}&a=${encodeURIComponent(artist)}`;
  const art = uri.startsWith("youtube:") ? `https://i.ytimg.com/vi/${uri.slice(8)}/hqdefault.jpg` : LOGO;
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${escape(title)} · Play on noobify</title>
<meta property="og:title" content="${escape(title)}${artist ? " · " + escape(artist) : ""}">
<meta property="og:description" content="Play it on noobify, the free music player for Windows.">
<meta property="og:image" content="${escape(art)}">
<link rel="icon" href="${LOGO}">
<style>
:root{--bg:#0b0b10;--card:#15151d;--text:#f2f2f5;--dim:#9a9aab;--accent:#6c63ff}
*{box-sizing:border-box}body{margin:0;min-height:100vh;display:grid;place-items:center;background:var(--bg);color:var(--text);font:16px/1.5 system-ui,-apple-system,"Segoe UI",sans-serif;padding:16px}
main{width:100%;max-width:420px;background:var(--card);border-radius:18px;padding:28px;text-align:center}
.brand{display:flex;align-items:center;justify-content:center;gap:10px;font-weight:700;letter-spacing:.02em;margin-bottom:22px}
.brand img{width:32px;height:32px;border-radius:8px}
.cover{width:180px;height:180px;object-fit:cover;border-radius:12px;margin:0 auto 16px;display:block;background:#222}
h1{font-size:22px;margin:0}p{margin:4px 0;color:var(--dim)}
a.btn{display:block;margin-top:14px;padding:12px;border-radius:999px;text-decoration:none;font-weight:600}
.play{background:var(--accent);color:#fff}.get{background:#262633;color:var(--text)}
.web{display:inline-block;margin-top:16px;color:var(--dim);font-size:14px}
small{display:block;margin-top:18px;color:var(--dim);font-size:13px}
</style></head><body><main>
<div class="brand"><img src="${LOGO}" alt="">noobify</div>
<img class="cover" src="${escape(art)}" alt="">
<h1>${escape(title)}</h1>${artist ? `<p>${escape(artist)}</p>` : ""}
<a class="btn play" href="${escape(open)}">Play on noobify</a>
<a class="btn get" href="${GET}">Get noobify for Windows. It's free</a>
<a class="web" href="${escape(onTheWeb(uri, title, artist))}">or listen on the web</a>
<small>noobify plays YouTube, SoundCloud and your Spotify library in one place, with lyrics, music videos and listening along with friends on Discord.</small>
</main>
<script>location.href=${JSON.stringify(open)};</script>
</body></html>`;
  return new Response(html, { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "public, max-age=3600" } });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/play") {
      return playPage(url);
    }
    const match = url.pathname.match(/^\/room\/([^/]+)$/);
    if (!match) {
      return new Response("noobify listen-along relay\n", { status: url.pathname === "/" ? 200 : 404 });
    }
    if (!ROOM_ID.test(match[1])) {
      return new Response("bad room\n", { status: 400 });
    }
    if (request.headers.get("Upgrade") !== "websocket") {
      return new Response("websocket only\n", { status: 426 });
    }
    return env.ROOMS.get(env.ROOMS.idFromName(match[1])).fetch(request);
  },
};

export class Room {
  constructor(state) {
    this.state = state;
    // Survives the room sleeping between messages (hibernation): the host's key is in
    // storage, the song in each socket's attachment.
    this.now = null;
  }

  async fetch(request) {
    const url = new URL(request.url);
    const role = url.searchParams.get("as");
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    if (role === "host") {
      const key = url.searchParams.get("key") || "";
      if (!KEY.test(key)) {
        return new Response("bad key\n", { status: 400 });
      }
      const kept = await this.state.storage.get("key");
      if (kept && kept !== key) {
        return new Response("not this room's host\n", { status: 403 });
      }
      if (!kept) {
        await this.state.storage.put("key", key);
      }
      // A host that comes back replaces its old connection.
      for (const old of this.state.getWebSockets("host")) {
        old.close(4000, "replaced");
      }
      this.state.acceptWebSocket(server, ["host"]);
      server.serializeAttachment({ role: "host", sent: [] });
    } else if (role === "listener") {
      if (this.state.getWebSockets("listener").length >= MOST_LISTENERS) {
        return new Response("room is full\n", { status: 429 });
      }
      this.state.acceptWebSocket(server, ["listener"]);
      server.serializeAttachment({ role: "listener" });
      const now = this.current();
      if (now) {
        server.send(JSON.stringify({ now, listeners: this.listeners(), asks: true }));
      }
    } else {
      return new Response("as=host or as=listener\n", { status: 400 });
    }
    this.tellCount();
    return new Response(null, { status: 101, webSocket: client });
  }

  webSocketMessage(ws, message) {
    const seen = ws.deserializeAttachment() || {};
    if (typeof message !== "string" || message.length > MOST_BYTES) {
      ws.close(1009, "too big");
      return;
    }
    const at = Date.now();
    const sent = (seen.sent || []).filter((t) => at - t < 10_000);
    if (sent.length >= (seen.role === "host" ? MOST_PER_10S : MOST_ASKS_PER_10S)) {
      return;
    }
    sent.push(at);
    let said;
    try {
      said = JSON.parse(message);
    } catch {
      return;
    }
    if (seen.role !== "host") {
      ws.serializeAttachment({ ...seen, sent });
      this.passAsk(said);
      return;
    }
    if (!said || typeof said.now !== "object") {
      return;
    }
    this.now = said.now;
    ws.serializeAttachment({ role: "host", sent, now: said.now });
    const out = JSON.stringify({ now: said.now, listeners: this.listeners(), asks: true });
    for (const l of this.state.getWebSockets("listener")) {
      try {
        l.send(out);
      } catch {}
    }
  }

  // A listener's ask, on to the host if it is one a listener may make.
  passAsk(said) {
    const ask = said && said.ask;
    if (!ask || typeof ask !== "object" || !ASKS.has(ask.do)) {
      return;
    }
    const out = JSON.stringify({ ask });
    for (const h of this.state.getWebSockets("host")) {
      try {
        h.send(out);
      } catch {}
    }
  }

  webSocketClose(ws) {
    try {
      ws.close();
    } catch {}
    const seen = ws.deserializeAttachment() || {};
    if (seen.role === "host") {
      const out = JSON.stringify({ host: false, listeners: this.listeners() });
      for (const l of this.state.getWebSockets("listener")) {
        try {
          l.send(out);
        } catch {}
      }
    } else {
      this.tellCount();
    }
  }

  webSocketError(ws) {
    this.webSocketClose(ws);
  }

  // What the host is playing: in memory, or else on the host's socket (after a sleep).
  current() {
    if (this.now) {
      return this.now;
    }
    for (const h of this.state.getWebSockets("host")) {
      const seen = h.deserializeAttachment() || {};
      if (seen.now) {
        return (this.now = seen.now);
      }
    }
    return null;
  }

  listeners() {
    return this.state.getWebSockets("listener").filter((s) => s.readyState === 1).length;
  }

  tellCount() {
    const out = JSON.stringify({ listeners: this.listeners() });
    for (const h of this.state.getWebSockets("host")) {
      try {
        h.send(out);
      } catch {}
    }
  }
}
