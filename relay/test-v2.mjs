// Plays newer noobifys (who they are in headers, a token each) beside older ones (all
// in the address, the room's own token) against a relay (wrangler dev, or the deployed
// one), and what someone who means harm can't do there:
//   node test-v2.mjs http://127.0.0.1:8814
// (One run at a time a minute apart: it checks the relay's limits on one address.)
const site = (process.argv[2] || "http://127.0.0.1:8787").replace(/\/$/, "");
const base = site.replace(/^http/, "ws");
const id = (p) => p + Math.random().toString(36).slice(2, 14) + "abcdefghij";
const door = id("door");
const KEY = id("key");
// Opens a connection: its answer, the socket or the HTTP status it was turned away with.
const open = (room, q, headers = {}) =>
  new Promise((ok) => {
    const ws = new WebSocket(`${base}/room/${room}?${q}`, { headers });
    ws.got = [];
    ws.onmessage = (e) => ws.got.push(JSON.parse(e.data));
    ws.onopen = () => ok(ws);
    ws.onerror = (e) => ok({ failed: String(e.message || e.error?.message || "failed") });
    ws.onclose = (e) => (ws.closed = e.code);
  });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const check = (ok, what) => { if (!ok) { console.error("FAIL", what); process.exit(1); } console.log("ok  ", what); };
const last = (ws, key) => ws.got.filter((m) => key in m).at(-1);
const inside = (ws) => !!ws.send;

// A newer host: its key in a header, no token of the room's.
const host = await open(door, "as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
check(inside(host), "a newer host opens its room by headers");
host.send(JSON.stringify({ now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } }));
await wait(300);
check(!inside(await open(door, "as=host&key=" + KEY.replace(/.$/, "x"))), "another key doesn't open it");
check(!inside(await open(door, "as=listener")), "nobody gets in with no token");
// A newer knock, its name in a header (with what would turn it around, or hide in it).
const knock = await open(door, "as=knock", { "X-Noobify-Name": encodeURIComponent("Zoë\u202e\u200b") });
await wait(300);
check(last(host, "knock")?.knock?.name === "Zoë", "bidi: a knock's name comes in a header, clean");
host.send(JSON.stringify({ let: last(host, "knock").knock.id }));
await wait(300);
const mine = last(knock, "token")?.token;
check(mine, "a knock let in is handed a token of its own");
const nl = await open(door, "as=listener", { "X-Noobify-Token": mine, "X-Noobify-By": "newone000001" });
await wait(300);
check(inside(nl) && nl.got[0]?.now?.track?.name === "One", "a newer listener comes in on it, by headers");
nl.send(JSON.stringify({ ask: { do: "hello", by: "newone000001", name: "Zoë", lead: true } }));
// An older knock and listener, in the address, in the same room.
const oldKnock = await open(door, "as=knock&name=Old");
await wait(300);
host.send(JSON.stringify({ let: last(host, "knock").knock.id }));
await wait(300);
const oldTok = last(oldKnock, "token")?.token;
const ol = await open(door, `as=listener&token=${oldTok}&by=oldone000001`);
await wait(300);
check(inside(ol) && ol.got[0]?.now, "an older noobify knocks and comes in as it always did");
ol.send(JSON.stringify({ ask: { do: "next", by: "newone000001" } }));
await wait(300);
check(last(host, "ask")?.ask?.by === "oldone000001", "impersonation: an ask is from who sent it, whoever it says");
// Revoked.
host.send(JSON.stringify({ remove: "newone000001" }));
await wait(400);
check(last(nl, "removed")?.removed && nl.closed === 4003 && last(host, "left")?.left === "newone000001", "revoked: one put out is told and let go");
check(!inside(await open(door, "as=listener", { "X-Noobify-Token": mine, "X-Noobify-By": "newone000001" })), "revoked: and can't come back on their token");
check(inside(ol), "and everyone else stays");
// Takeover: a listener saying the host's words takes nothing.
ol.send(JSON.stringify({ hand: true }));
ol.send(JSON.stringify({ heirs: ["oldone000001"] }));
await wait(300);
check(host.readyState === 1 && !ol.got.some((m) => m.lead), "takeover: a listener can't hand themselves the room");
// The host's own key, in the address (an older host): the same room.
const again = await open(door, "as=host&key=" + KEY);
await wait(300);
check(inside(again) && again.got[0]?.listeners === 1, "an older host's address form still opens its room");
// The end: nothing kept, the room closed for good.
again.send(JSON.stringify({ end: true }));
await wait(400);
check(last(ol, "ended")?.ended, "ending the party tells everyone");
const after = await open(door, "as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
check(!inside(after), "and an ended room stays ended");

// The page a status links to: nothing on it runs but its own script.
const page = await fetch(`${site}/play?u=youtube:dQw4w9WgXcQ&t=${encodeURIComponent("One\u202e")}&a=A&d=${door}`);
const csp = page.headers.get("content-security-policy") || "";
const html = await page.text();
const nonce = csp.match(/'nonce-([^']+)'/)?.[1];
check(/default-src 'none'/.test(csp) && /frame-ancestors 'none'/.test(csp) && nonce && html.includes(`<script nonce="${nonce}">`), "the page's script runs by its nonce, nothing else");
check(page.headers.get("x-content-type-options") === "nosniff" && page.headers.get("referrer-policy") === "no-referrer" && page.headers.get("x-frame-options") === "DENY", "and it is never sniffed, framed or told where it leads");
check(!html.includes("\u202e") && html.includes(`noobify://along?d=${door}&#38;t=One&#38;a=A`), "its title comes clean, and asking to listen along names the song");

// Flood: one address knocks only so often, and opens only so many rooms.
const flood = id("flood");
const fh = await open(flood, "as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
let turned = 0;
for (let i = 0; i < 16; i++) {
  const k = await open(flood, "as=knock", { "X-Noobify-Name": "K" + i });
  if (!inside(k)) turned++;
  else k.close();
  await wait(50);
}
check(inside(fh) && turned > 0, `flood: knocks past the limit are turned away (${turned} of 16)`);
let refused = 0;
for (let i = 0; i < 12; i++) {
  const r = await open(id("many"), "as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
  if (!inside(r)) refused++;
  else r.close();
}
check(refused > 0, `flood: rooms past the limit aren't opened (${refused} of 12)`);
process.exit(0);
