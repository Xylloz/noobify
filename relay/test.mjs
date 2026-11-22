// Plays a host and two listeners against a relay (wrangler dev, or the deployed one):
//   node test.mjs http://127.0.0.1:8787
const base = (process.argv[2] || "http://127.0.0.1:8787").replace(/^http/, "ws");
const room = "test" + Math.random().toString(36).slice(2, 14) + "abcdef";
const open = (q) => new Promise((ok, no) => {
  const ws = new WebSocket(`${base}/room/${room}?${q}`);
  ws.got = [];
  ws.onmessage = (e) => ws.got.push(JSON.parse(e.data));
  ws.onopen = () => ok(ws);
  ws.onerror = (e) => no(new Error(`${q}: ${e.message || "failed"}`));
});
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const check = (ok, what) => { if (!ok) { console.error("FAIL", what); process.exit(1); } console.log("ok  ", what); };

const host = await open("as=host&key=hostkey0123456789abcd");
await host.send(JSON.stringify({ now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } }));
await wait(300);
const a = await open("as=listener");
await wait(300);
check(a.got[0]?.now?.track?.name === "One", "a listener is told the song on joining");
check(host.got.at(-1)?.listeners === 1, "the host is told one is listening");
const b = await open("as=listener");
await wait(300);
check(host.got.at(-1)?.listeners === 2, "and then two");
host.send(JSON.stringify({ now: { track: { uri: "youtube:def", name: "Two" }, start: 2, playing: true } }));
await wait(300);
check(a.got.at(-1)?.now?.track?.name === "Two" && b.got.at(-1)?.now?.track?.name === "Two", "every listener follows the next song");
a.send(JSON.stringify({ now: { track: { name: "hijack" } } }));
await wait(300);
check(b.got.at(-1)?.now?.track?.name === "Two", "a listener can't change the song");
const thief = await open("as=host&key=someoneelse0123456789").then(() => true, () => false);
check(!thief, "another key can't take over as host");
a.close();
await wait(500);
check(host.got.at(-1)?.listeners === 1, "a listener leaving is counted");
host.close();
await wait(500);
check(b.got.at(-1)?.host === false, "listeners are told the host left");
b.close();
process.exit(0);
