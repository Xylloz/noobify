// Plays a room with no network at all: the relay's Room in this process, with the few
// parts of Cloudflare it uses stood in for. Checks who is in a party (hellos, leaving,
// pictures handed on), a party handed on when its host goes, a listener coming back to a
// full room, the rate a host may speak at, messages too big, that older hosts and
// listeners (0.4.5, 0.5.0-beta.1: all in the address, the room's own token) carry on as
// before beside newer ones (headers, a token each), and what someone who means harm
// can't do: come back once put out, speak as another, take a party from its host, keep
// a knock waiting, hide behind invisible letters, or have a room kept after it ends; and
// how long a room lasts (over when its host ends it or the last one in it leaves, the
// host among them, and never opened again; one that only dropped is waited for a moment):
//   node test-room.mjs
class Socket {
  constructor() {
    this.got = [];
    this.readyState = 1;
    this.kept = null;
  }
  send(s) {
    if (this.readyState !== 1) throw new Error("closed");
    this.got.push(JSON.parse(s));
  }
  close(code) {
    this.readyState = 3;
    this.code = code;
  }
  // Cloudflare keeps 2 KB at most on a socket.
  serializeAttachment(v) {
    const s = JSON.stringify(v);
    if (s.length > 2048) throw new Error("too big");
    this.kept = s;
  }
  deserializeAttachment() {
    return this.kept && JSON.parse(this.kept);
  }
}
globalThis.WebSocketPair = class {
  constructor() {
    return { 0: new Socket(), 1: new Socket() };
  }
};
globalThis.Response = class {
  constructor(body, init = {}) {
    this.status = init.status || 200;
    this.headers = new Map(Object.entries(init.headers || {}));
    this.webSocket = init.webSocket;
  }
};
const { Room } = await import("./src/index.js");
const { clean } = await import("./src/clean.js");

const sockets = [];
const kept = new Map();
let alarm = null;
const keys = (k) => (Array.isArray(k) ? k : [k]);
const state = {
  storage: {
    get: async (k) => kept.get(k),
    put: async (k, v) => void kept.set(k, v),
    delete: async (k) => void keys(k).forEach((k) => kept.delete(k)),
    deleteAll: async () => void kept.clear(),
    list: async ({ prefix }) => new Map([...kept].filter(([k]) => k.startsWith(prefix))),
    getAlarm: async () => alarm,
    setAlarm: async (t) => void (alarm = t),
    deleteAlarm: async () => void (alarm = null),
  },
  acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
  // (As Cloudflare does: those closing, not yet closed, too.)
  getWebSockets: (tag) => sockets.filter((s) => s.tags.includes(tag) && s.ws.readyState !== 3).map((s) => s.ws),
};
// Cloudflare's rate limits, by address: `limits[what]` per address in all.
let limits = {};
const counted = new Map();
const env = new Proxy({}, { get: (_, what) => (limits[what] ? { limit: async ({ key }) => { const n = (counted.get(what + key) || 0) + 1; counted.set(what + key, n); return { success: n <= limits[what] }; } } : undefined) });
let room = new Room(state, env);
const check = (ok, what) => { if (!ok) { console.error("FAIL", what); process.exit(1); } console.log("ok  ", what); };
// A connection: older noobifys say everything in the address (`q`); newer ones in
// headers (`h`).
let status = 0;
// Why a knock was turned away, as the relay says it (`X-Noobify-Why`).
let why = null;
const open = async (q, h = {}) => {
  const before = sockets.length;
  const r = await room.fetch(new Request(`https://relay/room/x?${q}`, { headers: { "CF-Connecting-IP": "203.0.113.9", ...h } }));
  status = r.status;
  why = r.headers?.get("X-Noobify-Why") ?? null;
  return r.status === 101 ? sockets[before].ws : null;
};
const say = (ws, msg) => room.webSocketMessage(ws, JSON.stringify(msg));
// Leaving on purpose (noobify closes its connection), or dropping (the network gone).
// (As Cloudflare has it: while the room hears of it, the connection is still among its
// own (`getWebSockets`), closing; closed, and gone from there, only after.)
const closing = async (ws, code, clean) => {
  ws.readyState = 2;
  const close = ws.close;
  ws.close = () => {};
  await room.webSocketClose(ws, code, "", clean);
  ws.close = close;
  ws.close();
};
const leave = (ws) => closing(ws, 1005, true);
const drop = (ws) => closing(ws, 1006, false);
const settle = () => new Promise((r) => setTimeout(r, 0));
const last = (ws, key) => ws.got.filter((m) => key in m).at(-1);
// Time going by, for the room's alarm.
const realNow = Date.now;
let skew = 0;
Date.now = () => realNow() + skew;
const later = async (ms) => {
  skew += ms;
  for (let i = 0; i < 20 && alarm !== null && alarm <= Date.now(); i++) await room.alarm();
};
const fresh = async () => {
  sockets.length = 0;
  kept.clear();
  alarm = null;
  skew = 0;
  limits = {};
  counted.clear();
  room = new Room(state, env);
};

const host = await open("as=host&key=hostkey0123456789abcd&token=tok0123456789abcdefgh");
check(host.got[0]?.listeners === 0 && Array.isArray(host.got[0]?.here), "a host coming in is told who is here");
const a = await open("as=listener&token=tok0123456789abcdefgh");
const b = await open("as=listener&token=tok0123456789abcdefgh");
await say(a, { ask: { do: "hello", by: "aaaaaa111111", name: "Ana", pic: "x".repeat(4000) } });
const hello = last(host, "ask");
check(hello?.ask?.do === "hello" && hello.ask.name === "Ana" && hello.ask.pic.length === 4000, "a listener's hello reaches the host, picture and all");
await say(a, { ask: { do: "queue", by: "bbbbbb222222", tracks: [] } });
check(last(host, "ask").ask.by === "aaaaaa111111", "an ask is said to be from who said hello, whoever it claims to be");
await say(a, { ask: { do: "hello", by: "cccccc333333", name: "Ana again" } });
check(last(host, "ask").ask.by === "aaaaaa111111", "and a second hello can't change who they are");
await say(b, { ask: { do: "next", by: "older-one-01" } });
check(last(host, "ask").ask.by === "older-one-01", "an older listener's asks go as they were");
await say(b, { ask: { do: "drop", uri: "youtube:abc", at: 0 } });
check(last(host, "ask").ask.do === "drop", "asks to take a song out or move it reach the host");

// Pictures: to one listener, or to all.
await say(host, { faces: [{ id: "f1", pic: "p" }], to: "aaaaaa111111" });
check(last(a, "faces")?.faces?.[0]?.id === "f1" && !last(b, "faces"), "pictures meant for one listener go to them alone");
await say(host, { faces: [{ id: "f2", pic: "q" }] });
check(last(a, "faces").faces[0].id === "f2" && last(b, "faces").faces[0].id === "f2", "and the rest to everyone");

// A member's word to another (their stats, asked and answered): to them alone, saying
// who it is from. (A's id in the party, as noobify works it out from the id they ask by.)
const aId = "48cde40d504e";
await say(host, { pass: { do: "stats?" }, to: aId });
check(last(a, "pass")?.from === "host" && last(a, "pass").pass.do === "stats?" && !last(b, "pass") && !last(host, "pass"), "pass: the host's word to one listener goes to them alone, from the host");
await say(a, { pass: { do: "stats", card: { hours: 2 } }, to: "host", from: "host" });
check(last(host, "pass")?.from === aId && last(host, "pass").pass.card.hours === 2, "pass: and their answer to the host, from them, whoever they claim to be");
await say(b, { pass: { do: "stats?" }, to: "host" });
await say(a, { pass: { do: "stats?" }, to: aId });
await say(a, { pass: { do: "stats", big: "x".repeat(7000) }, to: "host" });
await say(a, { pass: "stats?", to: "host" });
check(last(host, "pass").pass.card?.hours === 2 && host.got.filter((m) => "pass" in m).length === 1 && a.got.filter((m) => "pass" in m).length === 1, "pass: not from one who hasn't said who they are, nor to oneself, nor too big, nor anything but an object");

// A song with a long queue: too big to keep on the host's socket, kept all the same.
const next = Array.from({ length: 15 }, (_, i) => ({ uri: `youtube:${i}`, name: "N".repeat(150), artists: "A".repeat(100) }));
await say(host, { now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true, next } });
check(last(a, "now")?.now?.next?.length === 15, "a song with a long queue reaches the room");
// A "now" that is no song (null, a list, a word, a number) is not the room's song:
// the one it has is kept, and nobody is told anything.
const toldBefore = a.got.filter((m) => "now" in m).length;
for (const no of [null, [], [{ track: { uri: "youtube:zzz" } }], "song", 7, true]) await say(host, { now: no });
check(room.now?.track?.uri === "youtube:abc" && room.now.next.length === 15, "a now that is null or a list isn't kept as the room's song");
check(a.got.filter((m) => "now" in m).length === toldBefore, "nor told to the room");
room.now = null; // as after the room slept
const c = await open("as=listener&token=tok0123456789abcdefgh");
check(c.got[0]?.now?.next?.length === 15, "and a listener coming in after the room slept is told it");

// Leaving.
const again = await open("as=listener&token=tok0123456789abcdefgh");
await say(again, { ask: { do: "hello", by: "aaaaaa111111", name: "Ana" } });
await leave(a);
check(!host.got.at(-1).left, "a listener back on a new connection isn't said to have left with the old one");
await leave(again);
check(host.got.at(-1).left === "aaaaaa111111", "a listener leaving is said by who they are");
await leave(b);
check(host.got.at(-1).listeners !== undefined && !host.got.at(-1).left, "an older listener leaving is only counted");
const h2 = await open("as=host&key=hostkey0123456789abcd");
check(h2.got[0]?.here?.length === 0 && h2.got[0]?.listeners === 1, "a host back in its room is told who is still there");

// Handing over. A new room: its host ranks who is next in line, and hands on.
const TOKEN = "tok0123456789abcdefgh";
const KEY = "hostkey0123456789abcd";
await fresh();
let h = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const old = await open("as=listener&token=" + TOKEN); // a 0.4.5 listener: no lead
await say(old, { ask: { do: "hello", by: "oldone000001", name: "Old" } });
const l1 = await open("as=listener&token=" + TOKEN);
await say(l1, { ask: { do: "hello", by: "first0000001", name: "First", lead: true } });
const l2 = await open("as=listener&token=" + TOKEN);
await say(l2, { ask: { do: "hello", by: "second000002", name: "Second", lead: true } });
await say(h, { ask: { do: "hello", by: "second000002", name: "Hijack", lead: true } });
check(!l1.got.some((m) => m.lead) && !l2.got.some((m) => m.lead), "a host saying a listener's words makes nobody host");
await say(l1, { heirs: ["first0000001"] });
await say(l1, { hand: true });
check(!l1.got.some((m) => m.lead) && h.readyState === 1, "nor does a listener saying the host's");
await say(h, { heirs: ["second000002", "first0000001"] });
await say(h, { now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } });
// A host that drops is given a moment to come back.
await leave(h);
check(last(l1, "host")?.host === false && alarm > Date.now(), "a host gone is waited for");
h = await open(`as=host&key=${KEY}`);
check(h && alarm === null, "and back in time, keeps its room");
await say(h, { heirs: ["second000002", "first0000001"] });
await leave(h);
await later(21_000);
const told = last(l2, "lead");
check(told?.lead?.key?.length === 32 && !l1.got.some((m) => m.lead) && !old.got.some((m) => m.lead), "gone too long, the first in its line is made host, and only they are told");
// The new host comes in with its key; everyone else is still in, and the door and
// token still let people in.
await leave(l2);
const nh = await open("as=host&key=" + told.lead.key);
check(nh && nh.got[0]?.here?.includes("first0000001") && nh.got[0]?.here?.includes("oldone000001"), "the new host comes in, told who is here");
await say(nh, { now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } });
check(last(old, "now")?.now?.track?.uri === "youtube:abc" && last(l1, "now"), "older and newer listeners follow the new host alike");
const late = await open("as=listener&token=" + TOKEN);
check(late && late.got[0]?.now, "the room's invites still work");
// TAKEOVER: the room's own host, back (it had only dropped): its key takes the room
// back from whoever stands in, who is told so; their key no longer opens it.
h = await open(`as=host&key=${KEY}`);
check(h && last(nh, "back")?.back === true && nh.readyState === 3 && nh.code === 4005, "takeover: the host back takes its room back from the one standing in");
check(!(await open("as=host&key=" + told.lead.key)) && status === 403, "takeover: and the stand-in's key no longer opens it");
// A listener that says it can carry the party on, and a host that drops for a while:
// the host comes back all the same, however long it was (short of the room's end).
await say(h, { heirs: ["first0000001"] });
await leave(h);
await later(21_000);
check(last(l1, "lead")?.lead?.key, "a host gone too long again: the next in line is made host");
await later(5 * 60_000);
h = await open(`as=host&key=${KEY}`);
check(h, "takeover: but the host's own key still takes the room back, minutes later");
// The host leaves on purpose: handed on at once, to the one left who can, and its key
// no longer takes the room back.
await say(h, { heirs: ["first0000001"] });
const before = l1.got.filter((m) => m.lead).length;
await say(h, { hand: true });
const handed = last(l1, "lead");
check(l1.got.filter((m) => m.lead).length === before + 1 && h.readyState !== 1, "a host that leaves hands the party on at once");
const heir = await open("as=host&key=" + handed.lead.key);
check(heir && !(await open(`as=host&key=${KEY}`)) && status === 403, "and, having left on purpose, can't take it back");
await leave(heir);
await later(21_000);
check(!old.got.some((m) => m.lead), "an older listener is never made host");
check(!kept.get("ended") && kept.get("now") === undefined && room.now === null, "with nobody left to carry it on, the room waits, but forgets the song and who was in it");
check((await open("as=host&key=" + handed.lead.key)) !== null, "and the one it was handed to can still come back to it");
// Leaving with nobody to hand to ends it.
await fresh();
const h3 = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const o2 = await open("as=listener&token=" + TOKEN);
await say(o2, { ask: { do: "hello", by: "oldone000001", name: "Old" } });
await say(h3, { hand: true });
check(last(o2, "ended")?.ended === true && kept.get("ended"), "a host leaving with nobody to carry the party on ends it");
check(!h3.got.some((m) => m.handed), "a host leaving, not asking to come back, is handed nothing");
// A host leaving to be started again (an update) asks to stay in: it is handed a token
// of its own on the way out, which lets it back in as a listener, no knock; the one it
// handed the party to is its host.
await fresh();
const rh = await open("as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
const rk = await open("as=knock", { "X-Noobify-Name": "Ari" });
await say(rh, { let: last(rh, "knock").knock.id });
const rl = await open("as=listener", { "X-Noobify-Token": last(rk, "token").token, "X-Noobify-By": "ari000000001" });
await say(rl, { ask: { do: "hello", by: "ari000000001", name: "Ari", lead: true } });
await say(rh, { heirs: ["ari000000001"] });
await say(rh, { hand: true, rejoin: true });
const rejoinToken = last(rh, "handed")?.handed?.token;
check(/^[A-Za-z0-9_-]{32}$/.test(rejoinToken || "") && rh.readyState === 3 && rh.code === 4002 && last(rl, "lead")?.lead?.key, "rejoin: a host leaving for an update is handed a token of its own, and the party goes on to its heir");
await open("as=host", { "X-Noobify-Key": last(rl, "lead").lead.key, "X-Noobify-Members": "1" });
const knocksBefore = sockets.filter((s) => s.tags.includes("knock")).length;
const rejoined = await open("as=listener", { "X-Noobify-Token": rejoinToken, "X-Noobify-By": "hana00000002" });
check(rejoined && sockets.filter((s) => s.tags.includes("knock")).length === knocksBefore, "rejoin: and comes back on it as a listener, with no knock");
// With nobody to carry it on, the party ends, and the token with it.
await fresh();
const rh2 = await open("as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
const rk2 = await open("as=knock", { "X-Noobify-Name": "Old" });
await say(rh2, { let: last(rh2, "knock").knock.id });
const ro = await open("as=listener", { "X-Noobify-Token": last(rk2, "token").token });
await say(ro, { ask: { do: "hello", by: "oldone000002", name: "Old" } });
await say(rh2, { hand: true, rejoin: true });
const goneToken = last(rh2, "handed")?.handed?.token;
check(kept.get("ended") && !(await open("as=listener", { "X-Noobify-Token": goneToken || "" })) && status === 410, "rejoin: a party that ends as its host leaves lets nobody back on that token");
// An older host that drops is never replaced.
await fresh();
const h4 = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const l4 = await open("as=listener&token=" + TOKEN);
await say(l4, { ask: { do: "hello", by: "first0000001", name: "First", lead: true } });
await leave(h4);
await later(21_000);
check(!l4.got.some((m) => m.lead), "an older host gone is waited for as before, never replaced");
// A full room. A listener whose connection went (sleep, another Wi-Fi) without the relay
// seeing it close comes back: their old connection gives way to the new one.
await fresh();
const h5 = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const nine = [];
for (let i = 0; i < 9; i++) {
  const by = `member${i}00000`;
  const l = await open(`as=listener&token=${TOKEN}&by=${by}`);
  await say(l, { ask: { do: "hello", by, name: `M${i}`, lead: true } });
  nine.push(l);
}
check(!(await open("as=listener&token=" + TOKEN)), "a full room turns someone new away");
const back = await open(`as=listener&token=${TOKEN}&by=member300000`);
check(back && nine[3].readyState === 3 && nine[3].code === 4000, "but one coming back is let in, in place of the connection they left");
check(!h5.got.some((m) => m.left), "and isn't said to have left");
check(back.deserializeAttachment().since === nine[3].deserializeAttachment().since, "and keeps their place in line");
// One closing (not yet closed) isn't counted.
nine[5].readyState = 2;
const sixth = await open("as=listener&token=" + TOKEN);
check(sixth, "a connection on its way out leaves room for someone");
// An older noobify says who it is only in its hello: its old connection goes then.
const olderBack = await open("as=listener&token=" + TOKEN);
check(!olderBack, "(the room is full again)");
nine[6].readyState = 2;
const o6 = await open("as=listener&token=" + TOKEN);
const stale = nine[7];
await say(o6, { ask: { do: "hello", by: "member700000", name: "M7" } });
check(stale.readyState === 3 && !h5.got.some((m) => m.left), "a listener's hello on a new connection closes the one they left");

// Over the rate: what says how things are now is dropped, and the host told; its
// answers and its ending the party never are.
await fresh();
const h6 = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const l6 = await open("as=listener&token=" + TOKEN);
for (let i = 0; i < 35; i++) await say(h6, { now: { track: { uri: "youtube:abc", name: "One" }, start: i, playing: true } });
check(l6.got.filter((m) => m.now).length === 30 && last(h6, "slow")?.slow === true, "a host over the rate is told it was slowed");
const k6 = await open("as=knock&name=Dee");
const knock = last(h6, "knock").knock;
await say(h6, { let: knock.id });
const given = last(k6, "token")?.token;
check(given && given !== TOKEN && /^[A-Za-z0-9_-]{16,40}$/.test(given), "an answer to a knock goes through all the same, with a token of its own an older noobify takes as it is");
check(await open("as=listener&token=" + given), "(which lets an older noobify in, as the room's did)");
await say(h6, { end: true });
check(last(l6, "ended")?.ended === true && kept.get("ended"), "and so does ending the party");
check([...kept.keys()].join() === "ended" && kept.get("ended").until > Date.now() && alarm === kept.get("ended").until, "an ended room keeps nothing but that it ended, and that only for a while");
await later(8 * 24 * 3600_000);
check(kept.size === 0, "then not even that");
await fresh();
const h7 = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const l7 = await open("as=listener&token=" + TOKEN);
await say(l7, { ask: { do: "hello", by: "first0000001", name: "First", lead: true } });
for (let i = 0; i < 35; i++) await say(h7, { heirs: ["first0000001"] });
await say(h7, { hand: true });
check(last(l7, "lead")?.lead?.key, "and so does leaving it to the next host");

// REACTIONS: handed on to everyone else in the party, said to be from who sent them (by
// their id in the party, never the one they ask by), within a sender's limit, and apart
// from what else they may say; nothing of them kept. A relay that hands them on says so.
await fresh();
const hr = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const ra = await open("as=listener&token=" + TOKEN);
const rb = await open("as=listener&token=" + TOKEN);
const rc = await open("as=listener&token=" + TOKEN); // an older noobify: no hello
check(hr.got[0]?.reacts === true, "reactions: a relay that hands them on says so");
await say(ra, { ask: { do: "hello", by: "reactor00001", name: "Ra" } });
const keptBefore = [...kept.keys()].join();
await say(ra, { react: { e: { heart: 3, fire: 1 } } });
const raId = (await import("node:crypto")).createHash("sha256").update("noobify member reactor00001").digest("hex").slice(0, 12);
const heard = last(rb, "react")?.react;
check(heard?.from === raId && heard.e.heart === 3 && heard.e.fire === 1 && last(hr, "react")?.react?.from === raId, "reactions: a listener's reach everyone else, from their id in the party");
check(!ra.got.some((m) => m.react) && !JSON.stringify(rb.got).includes("reactor00001"), "reactions: not back to who sent them, and never with the id they ask by");
await say(hr, { react: { e: { notes: 1 } } });
check(last(ra, "react")?.react?.from === "host" && last(rc, "react")?.react?.e?.notes === 1, "reactions: the host's go to every listener, an older one's too");
await say(rc, { react: { e: { wow: 1 } } });
check(last(rb, "react")?.react?.from === undefined && last(rb, "react")?.react?.e?.wow === 1, "reactions: one who said no hello is said to be from nobody");
await say(ra, { react: { e: { "<b>": 2, heart: "2", skull: -1, cry: 1.5 } } });
check(last(rb, "react")?.react?.e?.wow === 1, "reactions: words and counts that aren't are dropped");
// The limit: eight in a second (three and one gone already), twenty in five.
await say(ra, { react: { e: { heart: 10 } } });
check(last(rb, "react").react.e.heart === 4, "reactions: past eight in a second, dropped");
await say(ra, { react: { e: { heart: 1 } } });
check(last(rb, "react").react.e.heart === 4 && !ra.got.some((m) => m.slow), "reactions: and nobody told");
skew += 1000;
for (let i = 0; i < 3; i++) {
  await say(ra, { react: { e: { fire: 8 } } });
  skew += 1000;
}
const fires = rb.got.filter((m) => m.react?.e?.fire).map((m) => m.react.e.fire);
check(fires.join() === "1,8,4", `reactions: twenty in five seconds (${fires.join()})`);
skew += 4000;
await say(ra, { react: { e: { fire: 8 } } });
check(last(rb, "react").react.e.fire === 8, "reactions: and more once they are past");
for (let i = 0; i < 20; i++) await say(ra, { react: { e: { heart: 1 } } });
await say(ra, { ask: { do: "next" } });
check(last(hr, "ask")?.ask?.do === "next" && !ra.got.some((m) => m.slow), "reactions: a stream of them doesn't use up what a listener may ask");
check([...kept.keys()].join() === keptBefore, "reactions: the room keeps nothing of them");
// The song each was sent on goes with it, as it came; one that isn't a song is dropped,
// the reaction still handed on; an older noobify's, with none, goes as before.
skew += 6000;
await say(ra, { react: { e: { heart: 2 }, song: "youtube:dQw4w9WgXcQ" } });
const sung = last(rb, "react")?.react;
check(sung?.song === "youtube:dQw4w9WgXcQ" && sung.e.heart === 2 && sung.from === raId && last(hr, "react")?.react?.song === "youtube:dQw4w9WgXcQ", "reactions: with the song they were sent on");
await say(hr, { react: { e: { fire: 1 }, song: "spotify:track:abc" } });
check(last(ra, "react")?.react?.song === "spotify:track:abc" && last(rc, "react")?.react?.from === "host", "reactions: the host's with theirs");
for (const odd of [7, "", "x".repeat(513), { a: 1 }, ["a"]]) {
  await say(ra, { react: { e: { wow: 1 }, song: odd } });
  const got = last(rb, "react")?.react;
  check(got?.e?.wow === 1 && !("song" in got), `reactions: a song that isn't one (${JSON.stringify(odd).slice(0, 12)}) is left off, the reaction handed on`);
  skew += 1000;
}
skew += 6000;
await say(ra, { react: { e: { cry: 1 } } });
check(last(rb, "react")?.react?.e?.cry === 1 && !("song" in last(rb, "react").react), "reactions: one with no song goes without, as before");
await say(ra, { react: { e: { heart: 1 }, song: "x".repeat(512) } });
check(last(rb, "react")?.react?.song?.length === 512, "reactions: a song as long as may be");
check(Object.keys(last(rb, "react").react).sort().join() === "e,from,song", "reactions: and nothing else of what was sent");

// LIKES: a song of the party saved to someone's library goes on to everyone else in it as
// a reaction does, from their id in the party, with the song; nothing of it kept. A relay
// that hands them on says so.
check(hr.got[0]?.likes === true, "likes: a relay that hands them on says so");
skew += 6000;
const keptBeforeLikes = [...kept.keys()].join();
await say(ra, { liked: { song: "youtube:dQw4w9WgXcQ" } });
const liked = last(rb, "liked")?.liked;
check(liked?.from === raId && liked.song === "youtube:dQw4w9WgXcQ" && last(hr, "liked")?.liked?.from === raId && last(rc, "liked")?.liked?.song === "youtube:dQw4w9WgXcQ", "likes: a listener's reach everyone else, from their id in the party, an older noobify too");
check(!ra.got.some((m) => m.liked) && !JSON.stringify(rb.got.filter((m) => m.liked)).includes("reactor00001"), "likes: not back to who liked it, and never with the id they ask by");
await say(hr, { liked: { song: "spotify:track:abc" } });
check(last(ra, "liked")?.liked?.from === "host" && last(rb, "liked")?.liked?.song === "spotify:track:abc", "likes: the host's, from the host");
check(Object.keys(last(rb, "liked").liked).sort().join() === "from,song", "likes: and nothing else of what was sent");
const likesBefore = rb.got.filter((m) => m.liked).length;
for (const odd of [7, "", "x".repeat(513), { a: 1 }, ["a"], undefined]) {
  await say(ra, { liked: { song: odd } });
}
await say(ra, { liked: "youtube:abc" });
check(rb.got.filter((m) => m.liked).length === likesBefore, "likes: one with no song, or a song that isn't one, goes nowhere");
// Counted with the sender's reactions: twenty in five seconds at most, then dropped,
// nobody told, and what they may ask untouched.
skew += 6000;
for (let i = 0; i < 25; i++) await say(ra, { liked: { song: "youtube:s" + i } });
check(rb.got.filter((m) => m.liked).length === likesBefore + 20 && !ra.got.some((m) => m.slow), "likes: twenty in five seconds at most, nobody told");
await say(ra, { ask: { do: "next" } });
check(last(hr, "ask")?.ask?.do === "next", "likes: and they don't use up what a listener may ask");
check([...kept.keys()].join() === keptBeforeLikes, "likes: the room keeps nothing of them");

// Too big: closed. A 0.4.5 listener's hello with its largest picture isn't.
await fresh();
const h8 = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const l8 = await open("as=listener&token=" + TOKEN);
await say(l8, { ask: { do: "hello", by: "oldone000001", name: "Old", pic: "x".repeat(8192) } });
check(l8.readyState === 1 && last(h8, "ask")?.ask?.pic?.length === 8192, "an older listener's largest picture gets through");
await say(l8, { ask: { do: "hello", by: "oldone000001", name: "Old", pic: "x".repeat(13000) } });
check(l8.readyState === 3 && l8.code === 1009, "a message too big closes the connection");

// ---- Newer noobifys: who they are in headers, a token each ----
await fresh();
const NEW = { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" };
const nhost = await open("as=host", NEW);
check(nhost && kept.get("owner") === KEY && kept.get("token") === undefined, "a newer host opens its room by headers, with no token of the room's");
check(!(await open("as=listener")) && status === 403, "a room with no token of its own lets in nobody without one of theirs");
const kn = await open("as=knock", { "X-Noobify-Name": encodeURIComponent("Zoë") });
check(last(nhost, "knock")?.knock?.name === "Zoë", "a knock says who it is in a header");
await say(nhost, { let: last(nhost, "knock").knock.id });
const mine = last(kn, "token").token;
const nl = await open("as=listener", { "X-Noobify-Token": mine, "X-Noobify-By": "newone000001" });
await say(nl, { ask: { do: "hello", by: "newone000001", name: "Zoë", lead: true } });
check(nl && last(nhost, "ask")?.ask?.by === "newone000001", "and comes in on the token it was handed");
// An older listener let into a newer host's room (its knock in the address).
const ok = await open("as=knock&name=Old");
await say(nhost, { let: last(nhost, "knock").knock.id });
const oldl = await open("as=listener&token=" + last(ok, "token").token);
check(oldl, "an older knock let into a newer host's room comes in as it always did");
// REVOKED: the host puts someone out: told, let go, and their token no longer lets
// anyone in.
await say(nhost, { remove: "newone000001" });
check(last(nl, "removed")?.removed === true && nl.readyState === 3 && last(nhost, "left")?.left === "newone000001", "revoked: one the host puts out is told, let go, and said to have left");
check(!(await open("as=listener", { "X-Noobify-Token": mine, "X-Noobify-By": "newone000001" })) && status === 403, "revoked: and can't come back on their token");
// What they sent as they were let go, reaching the relay after: handed on, it reached
// the host after it was told they left, and a hello put them back in its party.
nhost.got.length = 0;
await say(nl, { ask: { do: "hello", by: "newone000001", name: "Zoë", st: "playing" } });
await say(nl, { ask: { do: "next", by: "newone000001", seq: 9 } });
check(!last(nhost, "ask"), "revoked: nothing they sent as they were let go goes on to the host");
check(!(await open("as=listener", { "X-Noobify-Token": mine, "X-Noobify-By": "someone00002" })), "revoked: not even as someone else");
// Put out in an older host's room, where the room's own token can't be taken back
// from one alone: kept out by who they are, a blocked one too.
await fresh();
const oh = await open(`as=host&key=${KEY}&token=${TOKEN}`);
const ol = await open(`as=listener&token=${TOKEN}&by=oldone000009`);
await say(ol, { ask: { do: "hello", by: "oldone000009", name: "Old" } });
await say(oh, { remove: "oldone000009", block: true });
check(ol.readyState === 3 && !(await open(`as=listener&token=${TOKEN}&by=oldone000009`)), "revoked: one put out of an older host's room can't come back as who they were");
const sneaky = await open(`as=listener&token=${TOKEN}`);
await say(sneaky, { ask: { do: "hello", by: "oldone000009", name: "Old" } });
check(sneaky.readyState === 3 && sneaky.code === 4003, "revoked: nor say they are, once in");
// IMPERSONATION: a listener's asks are theirs whatever they say; a name can't hide
// what it says, or look like the host's.
await fresh();
const ih = await open("as=host", NEW);
const ik = await open("as=knock", { "X-Noobify-Name": encodeURIComponent("Ana\u202egnp.exe\u200b \ue000\u{F01A5}") });
check(last(ih, "knock").knock.name === "Anagnp.exe", "bidi: a knock's name loses what turns it around, hides in it, or draws a crown");
await say(ih, { let: last(ih, "knock").knock.id });
const il = await open("as=listener", { "X-Noobify-Token": last(ik, "token").token });
await say(il, { ask: { do: "hello", by: "imposter0001", name: "Host\u2066\u200f", lead: true } });
await say(il, { ask: { do: "next", by: "victim000001" } });
check(last(ih, "ask").ask.by === "imposter0001" && ih.got.find((m) => m.ask?.do === "hello").ask.name === "Host", "impersonation: asks are said to be from who said hello; names come clean");
check(clean("👨\u200d👩\u200d👧 a\u200db") === "👨\u200d👩\u200d👧 ab" && clean("tab\there\nnow") === "tab here now", "a joiner between emoji stays; any other goes, and lines are one");
// TAKEOVER, the newer way: a listener that says it leads gets nowhere while the host is in.
await say(il, { hand: true });
await say(il, { heirs: ["imposter0001"] });
await later(60_000);
check(!il.got.some((m) => m.lead) && ih.readyState === 1, "takeover: a listener can't hand themselves the room");
// FLOOD: knocks wait three minutes at most; one address may only open so many rooms
// and knock so often.
const fk = await open("as=knock", { "X-Noobify-Name": "Waiting" });
await later(200_000);
check(fk.readyState === 3 && last(fk, "gone") && last(ih, "gone")?.gone, "flood: a knock not answered is turned away in time, and the host told");
limits = { KNOCKS: 3 };
const knocks = [];
for (let i = 0; i < 5; i++) knocks.push(await open("as=knock", { "X-Noobify-Name": "K" + i }));
check(knocks.filter(Boolean).length === 3 && status === 429 && why === "too many knocks", "flood: one address may knock only so often, and is told so");
await fresh();
limits = { OPENS: 2 };
const rooms = [];
for (let i = 0; i < 3; i++) {
  room = new Room(state, env); // (each its own room)
  kept.clear();
  rooms.push(await open(`as=host&key=${KEY}`, NEW));
}
check(rooms.filter(Boolean).length === 2 && status === 429, "flood: one address may open only so many rooms");
// IDLE: a room with no host for long is over, and wiped.
await fresh();
const ih2 = await open("as=host", NEW);
const ik2 = await open("as=knock", { "X-Noobify-Name": "A" });
await say(ih2, { let: last(ih2, "knock").knock.id });
const il2 = await open("as=listener", { "X-Noobify-Token": last(ik2, "token").token });
await say(ih2, { now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true, party: { members: [{ name: "A" }] }, next: Array.from({ length: 15 }, () => ({ name: "N".repeat(150) })) } });
check(kept.get("now"), "(a long song kept in storage)");
await leave(ih2);
await later(21_000);
check(kept.get("now") === undefined, "the song, which names who is in the party, is forgotten once the host has been gone a while");
await later(10 * 60_000);
check(last(il2, "ended")?.ended && [...kept.keys()].join() === "ended", "a room with no host for long is over, and wiped");
check(!(await open("as=host&key=someoneelse0123456789", { "X-Noobify-Members": "1" })) && status === 410 && !(await open("as=knock&name=K")) && status === 410, "and stays over for anyone else");
check(!(await open("as=host", NEW)) && status === 410 && !(await open(`as=host&key=${KEY}`)) && status === 410, "nor its own host, newer or older: an ended room is never opened again");
// The oldest noobifys' rooms (no token at all) are no longer taken; an older relay's
// end, kept for good, is wiped too once seen.
await fresh();
await open(`as=host&key=${KEY}`);
check(!(await open("as=listener")) && status === 403, "a room with no token lets nobody in");
await fresh();
kept.set("ended", true);
kept.set("key", KEY);
check(!(await open("as=listener&token=" + TOKEN)) && status === 410 && !kept.has("key") && kept.get("ended").until, "an older relay's ended room is wiped when next seen");
// LIFETIME. A host alone in its room is in it: the room stays open as long as it does,
// music or none (waiting on an invite, say).
const knockStatus = async () => (await open("as=knock", { "X-Noobify-Name": "K" }), status);
// UNREACHABLE: a host that says it hears knocks, and doesn't say so of one (frozen, its
// power gone, its connection not yet seen to be), has the knock told it can't be
// reached; one that hears it has it wait for its answer. An older host isn't asked.
await fresh();
const uh = await open("as=host", { ...NEW, "X-Noobify-Acks": "1" });
const uk = await open("as=knock", { "X-Noobify-Name": "Frozen" });
check(last(uh, "knock").knock.ack === true, "unreachable: a host that hears knocks is asked to say so");
await later(16_000);
check(last(uk, "unreachable")?.unreachable && last(uk, "gone")?.gone && uk.readyState === 3, "unreachable: a knock its host didn't hear is told the host can't be reached (an older noobify, that its host left)");
const uk2 = await open("as=knock", { "X-Noobify-Name": "Heard" });
await say(uh, { heard: last(uh, "knock").knock.id });
await later(30_000);
check(uk2.readyState === 1 && !last(uk2, "gone"), "unreachable: a knock heard waits for its answer");
await fresh();
const uo = await open("as=host", NEW);
const ok2 = await open("as=knock", { "X-Noobify-Name": "Old" });
await later(30_000);
check(last(uo, "knock").knock.ack === undefined && ok2.readyState === 1, "unreachable: an older host isn't asked, and its knocks wait as before");
// A knock where no host has opened a room is told so, apart from one whose host is away.
await fresh();
check((await knockStatus()) === 404 && why === "no party", "a knock at a room no host opened is told there's no party there");
await fresh();
let lh = await open("as=host", NEW);
await later(30 * 60_000);
check(!kept.get("ended") && lh.readyState === 1 && (await knockStatus()) === 101, "lifetime: a host alone, nothing playing, keeps its room open for as long as it is in it");
// Leaving on purpose (Leave, End party, noobify closed): the room is over at once, and
// keeps nothing but that it ended.
await leave(lh);
check(Object.keys(kept.get("ended") || {}).join() === "until" && [...kept.keys()].join() === "ended" && (await knockStatus()) === 410, "lifetime: a host alone leaving on purpose closes the room at once, keeping nothing but that it ended");
check(!(await open("as=host", NEW)) && status === 410, "lifetime: and its own host can't open it again");
// An older host, whose room was the only one it had while it ran, is told the same.
check(!(await open(`as=host&key=${KEY}&token=${TOKEN}`)) && status === 410, "lifetime: nor can an older one, which is told it ended");
// A host alone that only dropped: waited for, a moment.
await fresh();
lh = await open("as=host", NEW);
const lk = await open("as=knock", { "X-Noobify-Name": "A" });
await say(lh, { let: last(lh, "knock").knock.id });
const lTok = last(lk, "token").token;
await drop(lh);
check(!kept.get("ended") && (await knockStatus()) === 404 && why === "host away", "lifetime: a host alone that dropped is waited for, and a knock meanwhile told its host is away");
await later(60_000);
check(!kept.get("ended") && alarm > Date.now() && alarm <= Date.now() + 30_000, "lifetime: a minute or so");
lh = await open("as=host", NEW);
check(lh && kept.get("m:" + lTok), "lifetime: back in time, it has its room as it was");
await later(80_000);
await leave(lh);
check(kept.get("ended"), "lifetime: back, it is in the room as before: its leaving later closes it at once");
await fresh();
lh = await open("as=host", NEW);
await drop(lh);
await later(80_000);
check(kept.get("ended") && (await knockStatus()) === 410 && !(await open("as=host", NEW)) && status === 410, "lifetime: not back in time, the room is over and wiped, for good");
// With a listener in it, a host that goes is waited for as before; the last one in it
// leaving on purpose closes it.
await fresh();
lh = await open("as=host", NEW);
let lk2 = await open("as=knock", { "X-Noobify-Name": "B" });
await say(lh, { let: last(lh, "knock").knock.id });
let ll = await open("as=listener", { "X-Noobify-Token": last(lk2, "token").token, "X-Noobify-By": "lister000001" });
await say(ll, { ask: { do: "hello", by: "lister000001", name: "B" } });
await leave(lh);
check(!kept.get("ended") && ll.readyState === 1, "lifetime: a host leaving a listener behind leaves the room to them");
await leave(ll);
check(kept.get("ended") && (await knockStatus()) === 410, "lifetime: and the last listener leaving closes it at once");
// The last one in it, a listener, only dropping: waited for too, and back in time it is
// all as it was.
await fresh();
lh = await open("as=host", NEW);
lk2 = await open("as=knock", { "X-Noobify-Name": "B" });
await say(lh, { let: last(lh, "knock").knock.id });
const lTok2 = last(lk2, "token").token;
ll = await open("as=listener", { "X-Noobify-Token": lTok2, "X-Noobify-By": "lister000002" });
await leave(lh);
await drop(ll);
check(!kept.get("ended"), "lifetime: the last listener dropping is waited for");
await later(40_000);
ll = await open("as=listener", { "X-Noobify-Token": lTok2, "X-Noobify-By": "lister000002" });
check(ll && !kept.get("ended"), "lifetime: back in time, on the token it had");
await later(60_000);
await leave(ll);
check(kept.get("ended"), "lifetime: and its leaving on purpose later closes it at once");
// A host that dropped, its last listener leaving: the host still has its moment.
await fresh();
lh = await open("as=host", NEW);
lk2 = await open("as=knock", { "X-Noobify-Name": "B" });
await say(lh, { let: last(lh, "knock").knock.id });
ll = await open("as=listener", { "X-Noobify-Token": last(lk2, "token").token });
await drop(lh);
await later(30_000);
await leave(ll);
check(!kept.get("ended") && alarm <= Date.now() + 45_000 + 1000, "lifetime: a host that dropped keeps its moment though the last listener leaves meanwhile");
await later(50_000);
check(kept.get("ended"), "lifetime: and once it is up the room is over");
// Handed to its only listener: the room waits for them to come in as host.
await fresh();
lh = await open("as=host", NEW);
lk2 = await open("as=knock", { "X-Noobify-Name": "C" });
await say(lh, { let: last(lh, "knock").knock.id });
ll = await open("as=listener", { "X-Noobify-Token": last(lk2, "token").token });
await say(ll, { ask: { do: "hello", by: "heir00000001", name: "C", lead: true } });
await say(lh, { heirs: ["heir00000001"] });
await say(lh, { hand: true });
const lKey = last(ll, "lead")?.lead?.key;
await leave(ll);
check(lKey && !kept.get("ended"), "lifetime: a room handed to its only listener waits for them to come back as its host");
const lNew = await open("as=host", { "X-Noobify-Key": lKey, "X-Noobify-Members": "1" });
check(lNew && !kept.get("ended"), "lifetime: who comes in as its host");
await later(20_000);
check(!kept.get("ended") && lNew.readyState === 1, "lifetime: and has it, alone, for as long as they stay");
await leave(lNew);
check(kept.get("ended"), "lifetime: then leaving it closes it");
// Not coming in after all: the room is over once their time is up.
await fresh();
lh = await open("as=host", NEW);
lk2 = await open("as=knock", { "X-Noobify-Name": "C" });
await say(lh, { let: last(lh, "knock").knock.id });
ll = await open("as=listener", { "X-Noobify-Token": last(lk2, "token").token });
await say(ll, { ask: { do: "hello", by: "heir00000001", name: "C", lead: true } });
await say(lh, { heirs: ["heir00000001"] });
await say(lh, { hand: true });
await leave(ll);
await later(16_000);
check(kept.get("ended") && (await knockStatus()) === 410, "lifetime: one handed the room who never comes in leaves it over");
// Ended by its host: over for everyone, its host too, alone or not.
await fresh();
lh = await open("as=host", NEW);
await say(lh, { end: true });
check(kept.get("ended") && !(await open("as=host", NEW)) && status === 410, "lifetime: a party ended by its host stays ended, for its host as well");
// Someone listening in an older noobify, there as it ends or coming back to it after,
// is told it ended (their noobify says so), not left trying.
await fresh();
lh = await open("as=host", NEW);
lk2 = await open("as=knock", { "X-Noobify-Name": "D" });
await say(lh, { let: last(lh, "knock").knock.id });
const oldTok = last(lk2, "token").token;
ll = await open(`as=listener&token=${oldTok}`);
await say(lh, { end: true });
check(last(ll, "ended")?.ended && ll.code === 4001, "lifetime: an older listener in the room as it ends is told so");
check(!(await open(`as=listener&token=${oldTok}`)) && status === 410, "lifetime: and coming back is told it ended (410)");
// A connection's error is a drop; and the wait can be set shorter (for tests).
await fresh();
room = new Room(state, { EMPTY_MS: "5000" });
lh = await open("as=host", NEW);
lh.close();
await room.webSocketError(lh);
check(!kept.get("ended") && alarm <= Date.now() + 5000, "lifetime: an error is taken for a drop, waited for as set");
await later(6000);
check(kept.get("ended"), "lifetime: and then over");

// ---- A party's invite link: the pass, and the party's page ----
// The pass a knock brings in its header is handed on to the host, and kept nowhere.
await fresh();
check(JSON.stringify(await room.look()) === JSON.stringify({ party: false }), "look: no party opened here is said to be none");
const PASS = "pass0123456789abcdefghij";
const ph = await open("as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
const pk = await open("as=knock", { "X-Noobify-Name": "Pia", "X-Noobify-Pass": PASS });
const pknock = last(ph, "knock").knock;
check(pknock.pass === PASS && pknock.name === "Pia", "link: a knock's pass reaches the host with it");
check(!pk.kept.includes(PASS) && ![...kept.values()].some((v) => JSON.stringify(v ?? "").includes(PASS)), "link: and is kept nowhere, the knock's connection nor the room's storage");
await open(`as=knock&name=Q&pass=${PASS}&k=${PASS}`);
check(!("pass" in last(ph, "knock").knock), "link: a pass in the address is never taken (logs keep addresses)");
for (const bad of ["short", "a b".repeat(8), "x".repeat(65), `${PASS}"`, ""]) {
  await open("as=knock", { "X-Noobify-Name": "R", "X-Noobify-Pass": bad });
  check(!("pass" in last(ph, "knock").knock), `link: nor one that couldn't be a pass (${JSON.stringify(bad.slice(0, 12))})`);
}
await open("as=knock", { "X-Noobify-Name": "Old" });
check(!("pass" in last(ph, "knock").knock), "link: a knock with none (an older noobify's) goes as before");
// The host says yes (its noobify, seeing its own pass): in, as any knock let in.
await say(ph, { let: pknock.id });
const ptoken = last(pk, "token")?.token;
check(ptoken && /^[A-Za-z0-9_-]{16,64}$/.test(ptoken), "link: a knock the host lets in gets its token");
// The party's page: what it plays, its host's name and how many, and nothing else.
await say(ph, { now: { track: { uri: "youtube:abc_-1", name: "Redbone", artists: ["Childish Gambino"], art: "https://i.ytimg.com/vi/abc_-1/hq.jpg" }, start: 1, playing: true, party: { host: { name: "Kay", by: "hostby000001", pic: "x" }, members: [{ name: "Pia", by: "pia000000001" }] }, next: [] } });
const pl = await open("as=listener", { "X-Noobify-Token": ptoken });
await say(pl, { ask: { do: "hello", by: "pia000000001", name: "Pia" } });
let seen = await room.look();
check(seen.party && seen.here && seen.size === 2 && seen.host === "Kay" && seen.playing === true, "look: a party on, its host's name and how many are in it");
check(seen.song?.uri === "youtube:abc_-1" && seen.song.name === "Redbone" && seen.song.artists === "Childish Gambino" && seen.song.art === "https://i.ytimg.com/vi/abc_-1/hq.jpg", "look: and the song it plays");
const looked = JSON.stringify(seen);
check(![KEY, ptoken, PASS, "Pia", "pia000000001", "hostby000001", "members"].some((s) => looked.includes(s)), "look: nothing of who else is in it, nor anything that lets anyone in");
await say(ph, { now: { track: { uri: "x:<script>", name: "A\u202eB", artists: 5, art: "javascript:alert(1)" }, playing: false, party: { host: { name: 7 } } } });
seen = await room.look();
check(seen.song?.name === "AB" && seen.song.uri === "" && seen.song.artists === "" && !("art" in seen.song) && !("host" in seen) && seen.playing === false, "look: what isn't fit to show is left out");
await say(ph, { now: { track: null, playing: false } });
check(!("song" in (await room.look())), "look: between songs, no song");
const kb = kept.size;
await room.look();
check(kept.size === kb && kept.get("owner") === KEY, "look: changes nothing");
// The party's own name: what it plays says it, handed on and shown cleaned (one line,
// 48 characters at most, nothing invisible); the host's own word on it comes first.
await say(ph, { now: { track: null, playing: false, party: { host: { name: "Kay" }, title: "  Friday\u202e mix\n" + "x".repeat(80) } } });
const titled = "Friday mix " + "x".repeat(37);
check((await room.look()).title === titled, "title: what it plays names the party, cleaned and held to 48 characters");
check(last(pl, "now").now.party.title === titled, "title: and its listeners hear it cleaned");
await say(ph, { now: { track: null, playing: false, party: { host: { name: "Kay" }, title: "\u200b \u0007" } } });
check(!("title" in (await room.look())) && !("title" in last(pl, "now").now.party), "title: one of nothing but what isn't drawn is none at all");
await say(ph, { title: "  Late\u0007 night\r\n" });
check((await room.look()).title === "Late night", "title: the host names its party, cleaned");
check(!JSON.stringify(last(pl, "now")).includes("Late"), "title: a name alone is handed to nobody: it is for the party's page");
await say(ph, { title: 7 });
check((await room.look()).title === "Late night", "title: what isn't a name changes nothing");
await say(ph, { title: "" });
check(!("title" in (await room.look())), "title: and blank takes it away");
await say(ph, { now: { track: null, playing: false, party: { host: { name: "Kay" }, title: "Friday mix" } } });
check((await room.look()).title === "Friday mix", "title: named again in what it plays");
await say(ph, { title: "" });
check(!("title" in (await room.look())), "title: blank takes it away even when what it played last still names it");
await say(ph, { title: "Late night" });
await say(ph, { now: { track: null, playing: false, party: { host: { name: "Kay" }, title: "Sunday" } } });
check((await room.look()).title === "Sunday", "title: and what it plays next names it over a name said before");
await say(ph, { now: { track: null, playing: false, party: { host: { name: "Kay" } } } });
check((await room.look()).title === "Sunday", "title: an older noobify's now, without one, leaves it as it was");
check(kept.size === kb, "title: kept in no storage");
await drop(ph);
check(JSON.stringify(await room.look()) === JSON.stringify({ party: true, here: false }), "look: its host away for a moment");
// A full room is full, pass or not: the host's yes gives a token, which can't get in.
await fresh();
const fh = await open("as=host", { "X-Noobify-Key": KEY, "X-Noobify-Members": "1" });
for (let i = 0; i < 9; i++) {
  const k = await open("as=knock", { "X-Noobify-Name": "F" + i, "X-Noobify-Pass": PASS });
  await say(fh, { let: last(fh, "knock").knock.id });
  const l = await open("as=listener", { "X-Noobify-Token": last(k, "token").token });
  await say(l, { ask: { do: "hello", by: `full${i}0000000`.slice(0, 12), name: "F" + i } });
}
check((await room.look()).size === 10, "look: ten in a full party");
const tenth = await open("as=knock", { "X-Noobify-Name": "Late", "X-Noobify-Pass": PASS });
check(!tenth && status === 429 && why === "full", "link: a full party is full, with the link or not");
// Ended: said so.
await say(fh, { end: true });
check(JSON.stringify(await room.look()) === JSON.stringify({ party: false, ended: true }), "look: a party over is said to be");
// A member's token is theirs alone, and goes when the host puts them out, connected or not.
await fresh();
{
  const th = await open("as=host", { "X-Noobify-Key": KEY });
  const letIn = async (name) => {
    const k = await open("as=knock", { "X-Noobify-Name": name });
    await say(th, { let: last(th, "knock").knock.id });
    return last(k, "token").token;
  };
  const tok = await letIn("Ana");
  const ana = await open("as=listener", { "X-Noobify-Token": tok, "X-Noobify-By": "ana000000001" });
  await say(ana, { ask: { do: "hello", by: "ana000000001", name: "Ana" } });
  check(!(await open("as=listener", { "X-Noobify-Token": tok, "X-Noobify-By": "eve000000001" })) && status === 403, "token: someone else can't come in on a member's token");
  check(!(await open("as=listener", { "X-Noobify-Token": tok })) && status === 403, "token: nor on it without saying who they are");
  check(ana.readyState === 1, "token: and the member stays in");
  // Said on their first hello (no header): bound then. Before it, one more on the token
  // takes the first one's place; after it, nobody else comes in on it.
  const tok2 = await letIn("Bo");
  const early = await open("as=listener", { "X-Noobify-Token": tok2 });
  const bo = await open("as=listener", { "X-Noobify-Token": tok2 });
  check(early.readyState === 3 && bo.readyState === 1, "token: one connection on a token at a time");
  await say(bo, { ask: { do: "hello", by: "bo0000000001", name: "Bo" } });
  check(!(await open("as=listener", { "X-Noobify-Token": tok2 })) && status === 403 && bo.readyState === 1, "token: bound by their hello, nobody else comes in on it");
  // Put out while away: the token goes all the same.
  await leave(ana);
  await say(th, { remove: "ana000000001", block: false });
  check(!kept.has("m:" + tok) && !(await open("as=listener", { "X-Noobify-Token": tok, "X-Noobify-By": "ana000000001" })) && status === 403, "token: put out while away, their token no longer lets them in");
  // `more` (a listener-started long playlist's rest) reaches the host.
  const tok3 = await letIn("Cy");
  const cy = await open("as=listener", { "X-Noobify-Token": tok3, "X-Noobify-By": "cy0000000001" });
  await say(cy, { ask: { do: "hello", by: "cy0000000001", name: "Cy" } });
  await say(cy, { ask: { do: "more", list: 1, tracks: [{ uri: "youtube:a" }] } });
  check(last(th, "ask").ask.do === "more" && last(th, "ask").ask.by === "cy0000000001", "more: the rest of a long list reaches the host");
  // An id nobody could be put out or paced by never reaches the host.
  const old = await open("as=listener&token=" + (await letIn("Old")));
  for (const by of ["x", "", "a b c d e f", "../../etc", 7, "z".repeat(41)]) {
    await say(old, { ask: { do: "next", by } });
    check(last(th, "ask").ask.do === "next" && !("by" in last(th, "ask").ask), `by: an ask by ${JSON.stringify(by)} goes without it`);
  }
}

// An older listener (no hello, the room's own token) is who its first ask says, from then
// on: it can't ask by a new id each time, nor as someone blocked or in already, and the
// host can put it out.
await fresh();
{
  const oh = await open("as=host&key=hostkey0123456789abcd&token=tok0123456789abcdefgh");
  const asks = () => oh.got.filter((m) => "ask" in m).length;
  const o = await open("as=listener&token=tok0123456789abcdefgh");
  await say(o, { ask: { do: "next", by: "rot000000001" } });
  await say(o, { ask: { do: "next", by: "rot000000002" } });
  check(last(oh, "ask").ask.by === "rot000000001", "no hello: its first id stays its own, whatever it asks by after");
  const ana = await open("as=listener&token=tok0123456789abcdefgh");
  await say(ana, { ask: { do: "hello", by: "ana000000009", name: "Ana" } });
  const spoof = await open("as=listener&token=tok0123456789abcdefgh");
  let n = asks();
  await say(spoof, { ask: { do: "next", by: "ana000000009" } });
  check(spoof.readyState === 3 && ana.readyState === 1 && asks() === n, "no hello: it can't ask as someone in the party");
  await say(oh, { remove: "blk000000001", block: true });
  const blocked = await open("as=listener&token=tok0123456789abcdefgh");
  n = asks();
  await say(blocked, { ask: { do: "queue", by: "blk000000001", tracks: [] } });
  check(blocked.readyState === 3 && asks() === n, "no hello: nor as someone blocked");
  await say(oh, { remove: "rot000000001", block: false });
  n = asks();
  await say(o, { ask: { do: "next", by: "rot000000003" } });
  check(o.readyState === 3 && asks() === n, "no hello: put out, it is let go like anyone");
  // (Known only by its asks, it is never said to have left, as before.)
  const quiet = await open("as=listener&token=tok0123456789abcdefgh");
  await say(quiet, { ask: { do: "next", by: "qui000000001" } });
  await leave(quiet);
  check(!oh.got.some((m) => m.left === "qui000000001"), "no hello: never said to have left");
}

// (The download link, "/download", has a test of its own: test-download.mjs.)
console.log("all good");
