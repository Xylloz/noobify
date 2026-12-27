// A thin front for the staging relay, for the page tests and pictures. It passes everything through, from the same
// loopback address the caller used (so the matcher still sees two strangers), and can be told to behave like
// the live service does in two cases the staging relay cannot show on its own:
//   POST /__front { region: true }  the gated routes answer 451 { error: "region_unavailable" } (a closed country)
//   POST /__front { longLyrics: true }  the lyrics hold one very long unbroken word and a line of Japanese
//   GET /api/lyrics                 a short fixed song (the real one asks an outside service)
//   POST /__front { rooms: true }   the room list also holds a full room, a quiet one and one with a long name
import http from "node:http";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL("./", import.meta.url));
const { WebSocketServer, WebSocket } = createRequire(here + "../../relay/node/package.json")("ws");

const HOSTS = ["127.0.0.1", "127.0.0.2"];
const GATED = /^\/api\/(match\/|rooms($|\/|\?)|radio\/[^/]+\/join|live\/handoff)/;

function getJson(upstream, local, path) {
  return new Promise((resolve) => {
    http
      .get({ host: local, port: upstream, localAddress: local, path }, (r) => {
        let b = "";
        r.on("data", (c) => (b += c));
        r.on("end", () => {
          try {
            resolve(JSON.parse(b));
          } catch {
            resolve({});
          }
        });
      })
      .on("error", () => resolve({}));
  });
}

export async function start({ upstream, port = 0 }) {
  const mode = { region: false, rooms: false, longLyrics: false };
  const json = (res, status, body) => {
    res.writeHead(status, { "content-type": "application/json", "access-control-allow-origin": "*", "access-control-allow-headers": "content-type, x-noobify-work, x-noobify-host-key", "access-control-allow-methods": "GET, POST, OPTIONS" });
    res.end(JSON.stringify(body));
  };
  const server = http.createServer(async (req, res) => {
    const u = new URL(req.url, "http://x");
    const local = req.socket.localAddress;
    if (u.pathname === "/__front" && req.method === "POST") {
      let b = "";
      for await (const c of req) b += c;
      Object.assign(mode, JSON.parse(b || "{}"));
      return json(res, 200, mode);
    }
    if (req.method !== "OPTIONS" && mode.region && GATED.test(req.url)) return json(res, 451, { error: "region_unavailable" });
    // the lyrics service lives on the internet; a local run answers with a short fixed song instead
    if (u.pathname === "/api/lyrics" && req.method === "GET") {
      const lines = mode.longLyrics
        ? ["Short first line", "A".repeat(72) + "noSpacesAnywhereInThisVeryLongTokenThatMustWrap", "夜空にひとつだけ輝く星を見つけたよ、どこまでも遠くへ歩いていこう", "Last line"]
        : ["First line of the test song", "Second line goes here", "Third line to sing", "Fourth line for the end"];
      const synced = lines.map((text, i) => ({ t: i * 4000, text }));
      return json(res, 200, { synced, plain: false, source: "test" });
    }
    if (mode.rooms && u.pathname === "/api/rooms" && req.method === "GET") {
      const real = await getJson(upstream, local, req.url);
      const art = "https://e-cdns-images.dzcdn.net/images/cover/x/250x250-000000-80-0-0.jpg";
      const extra = [
        { door: "pub_fakefull000001", title: "Always Packed Friday Night Dance Floor With A Very Long Name", tag: "club", tier: "room", listeners: 50, cap: 50, playing: true, momentum: 50, track_name: "Midnight City", track_artist: "M83", track_art: art, created_at: Date.now() - 6e5, started_at: Date.now() - 6e5, queue_count: 3, aux_mode: true, initials: "MJKAL" },
        { door: "pub_fakequiet00002", title: "Quiet Study", tag: "study", tier: "room", listeners: 2, cap: 50, playing: false, momentum: 2, created_at: Date.now() - 3e5 },
        { door: "pub_fakeindie00003", title: "Indie Hour", tag: "indie", tier: "room", listeners: 18, cap: 50, playing: true, momentum: 18, track_name: "Teardrop", track_artist: "Massive Attack", created_at: Date.now() - 2e5 },
      ];
      return json(res, 200, { ...real, rooms: [...extra, ...(real.rooms || [])] });
    }
    const chunks = [];
    for await (const c of req) chunks.push(c);
    const headers = { ...req.headers };
    delete headers.host;
    const up = http.request({ host: local, port: upstream, localAddress: local, path: req.url, method: req.method, headers }, (ur) => {
      res.writeHead(ur.statusCode, ur.headers);
      ur.pipe(res);
    });
    up.on("error", () => (res.headersSent ? res.destroy() : json(res, 502, { error: "upstream" }))); // a relay stopped half-way through an answer
    up.end(Buffer.concat(chunks));
  });

  const wss = new WebSocketServer({ noServer: true });
  server.on("upgrade", (req, socket, head) => {
    const local = req.socket.localAddress;
    if (mode.region && GATED.test(req.url)) {
      socket.end("HTTP/1.1 451 Unavailable For Legal Reasons\r\nConnection: close\r\n\r\n");
      return;
    }
    wss.handleUpgrade(req, socket, head, (client) => {
      const origin = req.headers.origin;
      const up = new WebSocket(`ws://${local}:${upstream}${req.url}`, { localAddress: local, headers: origin ? { origin } : {} });
      const queue = [];
      up.on("open", () => queue.splice(0).forEach((m) => up.send(m)));
      client.on("message", (raw) => {
        const data = String(raw); // text frames, as the relay expects
        up.readyState === 1 ? up.send(data) : queue.push(data);
      });
      up.on("message", (data) => client.readyState === 1 && client.send(String(data)));
      up.on("close", (code) => client.readyState === 1 && client.close(code >= 1000 && code < 5000 && code !== 1005 && code !== 1006 ? code : 1000));
      up.on("error", () => client.readyState === 1 && client.close(1011));
      client.on("close", () => {
        try {
          up.close();
        } catch {}
      });
    });
  });

  await new Promise((resolve) => server.listen(port, HOSTS[0], resolve));
  const actual = server.address().port;
  const second = http.createServer(server.listeners("request")[0]);
  second.on("upgrade", server.listeners("upgrade")[0]);
  const hasSecond = await new Promise((resolve) => {
    second.once("error", () => resolve(false));
    second.listen(actual, HOSTS[1], () => resolve(true));
  });
  return { port: actual, mode, hasSecond, close: () => { server.close(); if (hasSecond) second.close(); } };
}
