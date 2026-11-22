// noobify's listen-along relay.
//
// A listener who shares their song on Discord opens a room (a random id, in the Join
// secret Discord hands their friends) as its host, with a key only they know. Each
// friend who clicks Join connects to the same room and is sent what the host is
// playing, then every change: another song, a pause, a seek. The host is told how
// many are listening, which Discord shows as the party's size.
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

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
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
        server.send(JSON.stringify({ now, listeners: this.listeners() }));
      }
    } else {
      return new Response("as=host or as=listener\n", { status: 400 });
    }
    this.tellCount();
    return new Response(null, { status: 101, webSocket: client });
  }

  webSocketMessage(ws, message) {
    const seen = ws.deserializeAttachment() || {};
    if (seen.role !== "host") {
      return; // listeners only listen
    }
    if (typeof message !== "string" || message.length > MOST_BYTES) {
      ws.close(1009, "too big");
      return;
    }
    const at = Date.now();
    const sent = (seen.sent || []).filter((t) => at - t < 10_000);
    if (sent.length >= MOST_PER_10S) {
      return;
    }
    sent.push(at);
    let said;
    try {
      said = JSON.parse(message);
    } catch {
      return;
    }
    if (!said || typeof said.now !== "object") {
      return;
    }
    this.now = said.now;
    ws.serializeAttachment({ role: "host", sent, now: said.now });
    const out = JSON.stringify({ now: said.now, listeners: this.listeners() });
    for (const l of this.state.getWebSockets("listener")) {
      try {
        l.send(out);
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
