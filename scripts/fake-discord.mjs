// A stand-in for Discord's app, for a noobify test run to talk to instead of the real one
// (noobify's NOOBIFY_DISCORD_PIPE, a developer build's only): it listens on a named pipe
// of its own, answers noobify's handshake and commands as Discord does, writes each
// command it is sent to `out` (a line of JSON each), and sends noobify what `in` asks
// (a line of JSON each, read as it grows: `{"evt":"ACTIVITY_JOIN","data":{"secret":…}}`
// for a friend's Join, `{"evt":"ACTIVITY_JOIN_REQUEST",…}` for an Ask to Join; `quit`
// to stop), once noobify is connected. Run with Windows' own node (named pipes are
// Windows'), from WSL:
//   node.exe fake-discord.mjs \\.\pipe\noobify-e2e-x <out> <in>
// It never reaches Discord or the network, and stops by itself after half an hour.
import fs from "node:fs";
import net from "node:net";

const [pipe, out, input] = process.argv.slice(2);
if (!pipe || !pipe.startsWith("\\\\.\\pipe\\noobify-") || !out || !input) {
  console.error("usage: fake-discord.mjs \\\\.\\pipe\\noobify-<name> <out> <in>");
  process.exit(2);
}
const write = (what) => fs.appendFileSync(out, JSON.stringify(what) + "\n");
fs.writeFileSync(out, "");
if (!fs.existsSync(input)) fs.writeFileSync(input, "");

// One message: its kind, its length and its JSON.
const frame = (op, body) => {
  const json = Buffer.from(JSON.stringify(body));
  const head = Buffer.alloc(8);
  head.writeUInt32LE(op, 0);
  head.writeUInt32LE(json.length, 4);
  return Buffer.concat([head, json]);
};

let current = null;
const server = net.createServer((sock) => {
  let buf = Buffer.alloc(0);
  sock.on("data", (d) => {
    buf = Buffer.concat([buf, d]);
    while (buf.length >= 8) {
      const op = buf.readUInt32LE(0);
      const len = buf.readUInt32LE(4);
      if (buf.length < 8 + len) break;
      const body = JSON.parse(buf.subarray(8, 8 + len).toString() || "null");
      buf = buf.subarray(8 + len);
      if (op === 0) {
        current = sock;
        write({ handshake: body });
        sock.write(frame(1, { cmd: "DISPATCH", evt: "READY", data: { v: 1, user: { id: "100000000000000001", username: "fake" } } }));
      } else if (op === 3) {
        sock.write(frame(4, body));
      } else if (op === 1) {
        write(body);
        const data = body.cmd === "SUBSCRIBE" ? { evt: body.evt } : body.cmd === "SET_ACTIVITY" ? body.args?.activity ?? null : {};
        sock.write(frame(1, { cmd: body.cmd, nonce: body.nonce, evt: null, data }));
      }
    }
  });
  sock.on("close", () => {
    if (current === sock) current = null;
    write({ closed: true });
  });
  sock.on("error", () => {});
});
server.listen(pipe, () => write({ listening: pipe, pid: process.pid }));

// What to send noobify, as `in` grows (kept until noobify is connected to take it, as
// Discord keeps a Join for the app it starts).
let read = 0;
const waiting = [];
setInterval(() => {
  const all = fs.readFileSync(input, "utf8");
  const lines = all.slice(read).split("\n");
  // (A line still being written waits for its end.)
  const done = lines.slice(0, -1);
  read += done.reduce((n, l) => n + l.length + 1, 0);
  for (const line of done.map((l) => l.trim()).filter(Boolean)) {
    if (line === "quit") process.exit(0);
    waiting.push(JSON.parse(line));
  }
  while (current && waiting.length) {
    const msg = waiting.shift();
    current.write(frame(1, { cmd: "DISPATCH", evt: msg.evt, data: msg.data }));
    write({ sent: msg.evt });
  }
}, 200);
setTimeout(() => process.exit(0), 30 * 60_000);
