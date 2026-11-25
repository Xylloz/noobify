// Plays a room with no network at all: the relay's Room in this process, with the few
// parts of Cloudflare it uses stood in for. Checks who is in a party (hellos, leaving,
// pictures handed on), a party handed on when its host goes, a listener coming back to a
// full room, the rate a host may speak at, messages too big, and that older hosts and
// listeners carry on as before:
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
    this.webSocket = init.webSocket;
  }
};
const { Room } = await import("./src/index.js");

const sockets = [];
const kept = new Map();
let alarm = null;
const state = {
  storage: {
    get: async (k) => kept.get(k),
    put: async (k, v) => void kept.set(k, v),
    delete: async (k) => void kept.delete(k),
    getAlarm: async () => alarm,
    setAlarm: async (t) => void (alarm = t),
    deleteAlarm: async () => void (alarm = null),
  },
  acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
  // (As Cloudflare does: those closing, not yet closed, too.)
  getWebSockets: (tag) => sockets.filter((s) => s.tags.includes(tag) && s.ws.readyState !== 3).map((s) => s.ws),
};
let room = new Room(state);
const check = (ok, what) => { if (!ok) { console.error("FAIL", what); process.exit(1); } console.log("ok  ", what); };
const open = async (q) => {
  const before = sockets.length;
  const r = await room.fetch(new Request(`https://relay/room/x?${q}`));
  return r.status === 101 ? sockets[before].ws : null;
};
const say = (ws, msg) => room.webSocketMessage(ws, JSON.stringify(msg));
const leave = async (ws) => { ws.close(); await room.webSocketClose(ws); };
const settle = () => new Promise((r) => setTimeout(r, 0));
const last = (ws, key) => ws.got.filter((m) => key in m).at(-1);

const host = await open("as=host&key=hostkey0123456789abcd&token=tok0123456789abcdefgh");
check(host.got[0]?.listeners === 0 && Array.isArray(host.got[0]?.here), "a host coming in is told who is here");
const a = await open("as=listener&token=tok0123456789abcdefgh");
const b = await open("as=listener&token=tok0123456789abcdefgh");
say(a, { ask: { do: "hello", by: "aaaaaa111111", name: "Ana", pic: "x".repeat(4000) } });
const hello = last(host, "ask");
check(hello?.ask?.do === "hello" && hello.ask.name === "Ana" && hello.ask.pic.length === 4000, "a listener's hello reaches the host, picture and all");
say(a, { ask: { do: "queue", by: "bbbbbb222222", tracks: [] } });
check(last(host, "ask").ask.by === "aaaaaa111111", "an ask is said to be from who said hello, whoever it claims to be");
say(a, { ask: { do: "hello", by: "cccccc333333", name: "Ana again" } });
check(last(host, "ask").ask.by === "aaaaaa111111", "and a second hello can't change who they are");
say(b, { ask: { do: "next", by: "older-one-01" } });
check(last(host, "ask").ask.by === "older-one-01", "an older listener's asks go as they were");
say(b, { ask: { do: "drop", uri: "youtube:abc", at: 0 } });
check(last(host, "ask").ask.do === "drop", "asks to take a song out or move it reach the host");

// Pictures: to one listener, or to all.
say(host, { faces: [{ id: "f1", pic: "p" }], to: "aaaaaa111111" });
check(last(a, "faces")?.faces?.[0]?.id === "f1" && !last(b, "faces"), "pictures meant for one listener go to them alone");
say(host, { faces: [{ id: "f2", pic: "q" }] });
check(last(a, "faces").faces[0].id === "f2" && last(b, "faces").faces[0].id === "f2", "and the rest to everyone");

// A song with a long queue: too big to keep on the host's socket, kept all the same.
const next = Array.from({ length: 15 }, (_, i) => ({ uri: `youtube:${i}`, name: "N".repeat(150), artists: "A".repeat(100) }));
say(host, { now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true, next } });
check(last(a, "now")?.now?.next?.length === 15, "a song with a long queue reaches the room");
room.now = null; // as after the room slept
const c = await open("as=listener&token=tok0123456789abcdefgh");
check(c.got[0]?.now?.next?.length === 15, "and a listener coming in after the room slept is told it");

// Leaving.
const again = await open("as=listener&token=tok0123456789abcdefgh");
say(again, { ask: { do: "hello", by: "aaaaaa111111", name: "Ana" } });
await leave(a);
check(!host.got.at(-1).left, "a listener back on a new connection isn't said to have left with the old one");
await leave(again);
check(host.got.at(-1).left === "aaaaaa111111", "a listener leaving is said by who they are");
await leave(b);
check(host.got.at(-1).listeners !== undefined && !host.got.at(-1).left, "an older listener leaving is only counted");
const h2 = await open("as=host&key=hostkey0123456789abcd");
check(h2.got[0]?.here?.length === 0 && h2.got[0]?.listeners === 1, "a host back in its room is told who is still there");

// Handing over. A new room: its host ranks who is next in line, and hands on.
const fresh = async () => {
  sockets.length = 0;
  kept.clear();
  alarm = null;
  room = new Room(state);
};
const TOKEN = "tok0123456789abcdefgh";
await fresh();
const old = await open("as=listener&token=" + TOKEN); // a 0.4.5 listener: no lead
say(old, { ask: { do: "hello", by: "oldone000001", name: "Old" } });
const l1 = await open("as=listener&token=" + TOKEN);
say(l1, { ask: { do: "hello", by: "first0000001", name: "First", lead: true } });
const l2 = await open("as=listener&token=" + TOKEN);
say(l2, { ask: { do: "hello", by: "second000002", name: "Second", lead: true } });
// (The host came in after them; it ranks Second ahead, as its own list has them.)
let h = await open("as=host&key=hostkey0123456789abcd&token=" + TOKEN);
say(h, { ask: { do: "hello", by: "second000002", name: "Hijack", lead: true } });
check(!l1.got.some((m) => m.lead) && !l2.got.some((m) => m.lead), "a host saying a listener's words makes nobody host");
say(l1, { heirs: ["first0000001"] });
say(l1, { hand: true });
check(!l1.got.some((m) => m.lead) && h.readyState === 1, "nor does a listener saying the host's");
say(h, { heirs: ["second000002", "first0000001"] });
say(h, { now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } });
// A host that drops is given a moment to come back.
await leave(h);
check(last(l1, "host")?.host === false && alarm > Date.now(), "a host gone is waited for");
h = await open("as=host&key=hostkey0123456789abcd");
check(h && alarm === null, "and back in time, keeps its room");
await leave(h);
await room.alarm();
const told = last(l2, "lead");
check(told?.lead?.key?.length === 32 && !l1.got.some((m) => m.lead) && !old.got.some((m) => m.lead), "gone too long, the first in its line is made host, and only they are told");
check(!(await open("as=host&key=hostkey0123456789abcd")), "the old key no longer opens the room");
// The new host comes in with its key; everyone else is still in, and the door and
// token still let people in.
await leave(l2);
const nh = await open("as=host&key=" + told.lead.key);
check(nh && nh.got[0]?.here?.includes("first0000001") && nh.got[0]?.here?.includes("oldone000001") && alarm === null, "the new host comes in, told who is here");
say(nh, { now: { track: { uri: "youtube:abc", name: "One" }, start: 1, playing: true } });
check(last(old, "now")?.now?.track?.uri === "youtube:abc" && last(l1, "now"), "older and newer listeners follow the new host alike");
const late = await open("as=listener&token=" + TOKEN);
check(late && late.got[0]?.now, "the room's invites still work");
// The new host leaves on purpose: handed on at once, to the one left who can.
say(nh, { heirs: ["first0000001"] });
say(nh, { hand: true });
await settle();
check(last(l1, "lead")?.lead?.key && nh.readyState !== 1, "a host that leaves hands the party on at once");
// A host made but never in: the next is, in time.
await room.alarm();
check(!old.got.some((m) => m.lead), "an older listener is never made host");
check(!kept.get("ended"), "with nobody left to carry it on, the room waits as before");
// Leaving with nobody to hand to ends it.
await fresh();
const o2 = await open("as=listener&token=" + TOKEN);
say(o2, { ask: { do: "hello", by: "oldone000001", name: "Old" } });
const h3 = await open("as=host&key=hostkey0123456789abcd&token=" + TOKEN);
say(h3, { hand: true });
await settle();
await settle();
check(last(o2, "ended")?.ended === true && kept.get("ended"), "a host leaving with nobody to carry the party on ends it");
// An older host that drops is never replaced.
await fresh();
const l4 = await open("as=listener&token=" + TOKEN);
say(l4, { ask: { do: "hello", by: "first0000001", name: "First", lead: true } });
const h4 = await open("as=host&key=hostkey0123456789abcd&token=" + TOKEN);
await leave(h4);
check(alarm === null && !l4.got.some((m) => m.lead), "an older host gone is waited for as before, never replaced");
// A full room. A listener whose connection went (sleep, another Wi-Fi) without the relay
// seeing it close comes back: their old connection gives way to the new one.
await fresh();
const h5 = await open("as=host&key=hostkey0123456789abcd&token=" + TOKEN);
const nine = [];
for (let i = 0; i < 9; i++) {
  const by = `member${i}00000`;
  const l = await open(`as=listener&token=${TOKEN}&by=${by}`);
  say(l, { ask: { do: "hello", by, name: `M${i}`, lead: true } });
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
say(o6, { ask: { do: "hello", by: "member700000", name: "M7" } });
check(stale.readyState === 3 && !h5.got.some((m) => m.left), "a listener's hello on a new connection closes the one they left");

// Over the rate: what says how things are now is dropped, and the host told; its
// answers and its ending the party never are.
await fresh();
const h6 = await open("as=host&key=hostkey0123456789abcd&token=" + TOKEN);
const l6 = await open("as=listener&token=" + TOKEN);
for (let i = 0; i < 35; i++) say(h6, { now: { track: { uri: "youtube:abc", name: "One" }, start: i, playing: true } });
check(l6.got.filter((m) => m.now).length === 30 && last(h6, "slow")?.slow === true, "a host over the rate is told it was slowed");
const k6 = await open("as=knock&name=Dee");
const knock = last(h6, "knock").knock;
say(h6, { let: knock.id });
await settle();
check(last(k6, "token")?.token === TOKEN, "an answer to a knock goes through all the same");
say(h6, { end: true });
await settle();
await settle();
check(last(l6, "ended")?.ended === true && kept.get("ended"), "and so does ending the party");
await fresh();
const h7 = await open("as=host&key=hostkey0123456789abcd&token=" + TOKEN);
const l7 = await open("as=listener&token=" + TOKEN);
say(l7, { ask: { do: "hello", by: "first0000001", name: "First", lead: true } });
for (let i = 0; i < 35; i++) say(h7, { heirs: ["first0000001"] });
say(h7, { hand: true });
await settle();
check(last(l7, "lead")?.lead?.key, "and so does leaving it to the next host");

// Too big: closed. A 0.4.5 listener's hello with its largest picture isn't.
await fresh();
const h8 = await open("as=host&key=hostkey0123456789abcd&token=" + TOKEN);
const l8 = await open("as=listener&token=" + TOKEN);
say(l8, { ask: { do: "hello", by: "oldone000001", name: "Old", pic: "x".repeat(8192) } });
check(l8.readyState === 1 && last(h8, "ask")?.ask?.pic?.length === 8192, "an older listener's largest picture gets through");
say(l8, { ask: { do: "hello", by: "oldone000001", name: "Old", pic: "x".repeat(13000) } });
check(l8.readyState === 3 && l8.code === 1009, "a message too big closes the connection");
console.log("all good");
