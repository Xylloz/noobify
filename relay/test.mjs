// Plays a host and two listeners against a relay (wrangler dev, or the deployed one), in
// the address, as older noobifys do (test-v2.mjs plays newer ones):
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

const TOK = "tok" + Math.random().toString(36).slice(2, 14) + "abcdefgh";
// (A key of its own each run: a room that ended is never opened again, by its key either.)
const KEY = "hostkey" + Math.random().toString(36).slice(2, 14) + "abcd";
const host = await open(`as=host&key=${KEY}&token=${TOK}`);
await host.send(JSON.stringify({ now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } }));
await wait(300);
const a = await open(`as=listener&token=${TOK}`);
await wait(300);
check(a.got[0]?.now?.track?.name === "One", "a listener is told the song on joining");
check(host.got.at(-1)?.listeners === 1, "the host is told one is listening");
const b = await open(`as=listener&token=${TOK}`);
await wait(300);
check(host.got.at(-1)?.listeners === 2, "and then two");
host.send(JSON.stringify({ now: { track: { uri: "youtube:def", name: "Two" }, start: 2, playing: true } }));
await wait(300);
check(a.got.at(-1)?.now?.track?.name === "Two" && b.got.at(-1)?.now?.track?.name === "Two", "every listener follows the next song");
a.send(JSON.stringify({ now: { track: { name: "hijack" } } }));
await wait(300);
check(b.got.at(-1)?.now?.track?.name === "Two", "a listener can't change the song");
check(b.got.at(-1)?.asks === true, "listeners are told they may ask");
a.send(JSON.stringify({ ask: { do: "next" } }));
a.send(JSON.stringify({ ask: { do: "format the disk" } }));
await wait(300);
const asks = host.got.filter((m) => m.ask);
check(asks.length === 1 && asks[0].ask.do === "next", "a listener's ask reaches the host, and only one it may make");
check(!b.got.some((m) => m.ask), "other listeners don't see asks");
for (let i = 0; i < 40; i++) a.send(JSON.stringify({ ask: { do: "next" } }));
await wait(500);
check(host.got.filter((m) => m.ask).length <= 16, "a flood of asks is cut off");
const thief = await open("as=host&key=someoneelse0123456789").then(() => true, () => false);
check(!thief, "another key can't take over as host");
a.close();
await wait(500);
check(host.got.at(-1)?.listeners === 1, "a listener leaving is counted");
host.close();
await wait(500);
check(b.got.at(-1)?.host === false, "listeners are told the host left");
b.close();

// A room with a token: knocks, letting in, ending the party.
const door = "door" + Math.random().toString(36).slice(2, 14) + "abcdef";
const token = "tok" + Math.random().toString(36).slice(2, 14) + "abcdefgh";
const at = (q) => new Promise((ok, no) => {
  const ws = new WebSocket(`${base}/room/${door}?${q}`);
  ws.got = [];
  ws.onmessage = (e) => ws.got.push(JSON.parse(e.data));
  ws.onopen = () => ok(ws);
  ws.onerror = () => no(new Error(q));
});
const h2 = await at(`as=host&key=hostkey0123456789wxyz&token=${token}`);
h2.send(JSON.stringify({ now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } }));
await wait(300);
check(!(await at("as=listener").then(() => true, () => false)), "no one gets in without the token");
check(!(await at("as=listener&token=wrongwrongwrongwrong").then(() => true, () => false)), "or with a wrong one");
const k1 = await at("as=knock&name=" + encodeURIComponent("Friend One"));
await wait(300);
const knock = h2.got.find((m) => m.knock);
check(knock?.knock?.name === "Friend One", "the host hears a knock, by name");
check(!JSON.stringify(k1.got).includes(token), "a knock isn't handed the token by knocking");
h2.send(JSON.stringify({ let: knock.knock.id }));
await wait(300);
const own = k1.got.at(-1)?.token;
check(own && own !== token, "a knock let in is handed a token of its own");
const k2 = await at("as=knock&name=Stranger");
await wait(300);
h2.send(JSON.stringify({ no: h2.got.filter((m) => m.knock).at(-1).knock.id }));
await wait(300);
check(k2.got.at(-1)?.no === true && !JSON.stringify(k2.got).includes(token), "a knock turned down is told no");
const l2 = await at(`as=listener&token=${own}`);
await wait(300);
check(l2.got[0]?.now?.track?.name === "One", "which lets them in");
const l3 = await at(`as=listener&token=${token}`);
await wait(300);
check(l3.got[0]?.now?.track?.name === "One", "and so does the room's own (an older host's invites)");
h2.send(JSON.stringify({ end: true }));
await wait(400);
check(l2.got.at(-1)?.ended === true, "ending the party tells everyone");
check(!(await at(`as=listener&token=${token}`).then(() => true, () => false)), "and an ended party can't be joined again");
process.exit(0);
