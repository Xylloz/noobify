// Moderation and queue tests (no network, deterministic fake clock):
// - Queue modes: Host-DJ blocks guests, Round-Robin strict 1-per-person rotation, Open.
// - 10-min track cap & unknown-length rejection, per-user queue quota.
// - Vote-skip threshold ceil(active * 0.5), duplicates, leavers, and two honest people
//   behind one address (both 4-person room and 2-person room).
// - Ban evasion with rotated ids/handles, IPv6 /64 normalization, hibernation survival,
//   never returning/leaking IP or hash, and complete wipe on room close.
// - Mute, co-host promotion/demotion.
// - Report anti-weaponization (one address cannot delist; unique reporters required).
// - Chat & name filtering: profanity, RTL, zero-width, confusables, XSS payloads, floods,
//   token buckets, and backpressure.
//   node relay/test-moderation.mjs

class FakeSocket {
  constructor() {
    this.got = [];
    this.readyState = 1;
    this.kept = null;
    this.code = null;
  }
  send(s) {
    if (this.readyState !== 1) throw new Error("closed");
    this.got.push(JSON.parse(s));
  }
  close(code = 1000) {
    this.readyState = 3;
    this.code = code;
  }
  serializeAttachment(v) {
    const s = JSON.stringify(v);
    if (s.length > 2048) throw new Error("attachment too big");
    this.kept = s;
  }
  deserializeAttachment() {
    return this.kept ? JSON.parse(this.kept) : null;
  }
}

globalThis.WebSocketPair = class {
  constructor() {
    return { 0: new FakeSocket(), 1: new FakeSocket() };
  }
};

const NativeResponse = globalThis.Response;
globalThis.Response = class TestResponse {
  constructor(body, init = {}) {
    if (init.status === 101) {
      this.status = 101;
      this.headers = new Headers(init.headers || {});
      this.webSocket = init.webSocket;
      return;
    }
    return new NativeResponse(body, init);
  }
  static json(data, init) {
    return NativeResponse.json(data, init);
  }
};

const worker = (await import("./src/index.js")).default;
const { PublicRoom } = await import("./src/public_room.js");
const {
  RoomModeration,
  MAX_TRACK_DURATION_MS,
  MAX_QUEUE_PER_USER,
  MAX_BACKPRESSURE_PENDING,
  ipv6Slash64,
  normalizeIp,
  sanitizePlainText,
  containsBlockedWord,
} = await import("./src/moderation.js");

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    console.error("FAIL", what);
  }
};

let fakeNow = 1_700_000_000_000;
Date.now = () => fakeNow;

function makeHarness(envOverrides = {}) {
  const instances = new Map();
  const env = { PUBLIC_ROOMS_ENABLED: "1", PUBLIC_CHAT_ENABLED: "1", ...envOverrides };
  const createDO = () => {
    const sockets = [];
    const storageMap = new Map();
    let alarm = null;
    const keys = (k) => (Array.isArray(k) ? k : [k]);
    const state = {
      storage: {
        get: async (k) => storageMap.get(k),
        put: async (k, v) => void storageMap.set(k, v),
        delete: async (k) => void keys(k).forEach((x) => storageMap.delete(x)),
        deleteAll: async () => void storageMap.clear(),
        list: async ({ prefix = "" } = {}) => new Map([...storageMap].filter(([k]) => k.startsWith(prefix))),
        getAlarm: async () => alarm,
        setAlarm: async (t) => void (alarm = t),
        deleteAlarm: async () => void (alarm = null),
      },
      acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
      getWebSockets: (tag) => sockets.filter((s) => (!tag || s.tags.includes(tag)) && s.ws.readyState !== 3).map((s) => s.ws),
    };
    const room = new PublicRoom(state, env);
    return { room, state, sockets, storageMap };
  };
  env.PUBLIC_ROOMS = {
    idFromName: (name) => name,
    get: (id) => {
      if (!instances.has(id)) instances.set(id, createDO());
      return instances.get(id).room;
    },
    _inst: (id) => instances.get(id),
    // Simulate Durable Object hibernation/eviction: recreate JS object with same storage & sockets.
    _hibernate: (id) => {
      const prev = instances.get(id);
      const room = new PublicRoom(prev.state, env);
      room.door = id;
      prev.room = room;
      return room;
    },
  };
  return env;
}

async function joinMember(env, door, { role = "listener", name = "User", ip = "198.51.100.1" } = {}) {
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
    body: JSON.stringify({ role, name }),
  }), env);
  const jdata = await jr.json();
  if (jr.status !== 200) return { joinStatus: jr.status, joinData: jdata, ws: null, inst: env.PUBLIC_ROOMS._inst(door) };
  const inst = env.PUBLIC_ROOMS._inst(door);
  const before = inst.sockets.length;
  const wr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
  }), env);
  const ws = wr.status === 101 ? inst.sockets[before].ws : null;
  if (ws) {
    await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: jdata.ticket, name } }));
  }
  const welcome = ws?.got.find((m) => m.authed);
  return { joinStatus: jr.status, ws, id: welcome?.self?.id, inst };
}

// 1. Queue modes: Host-DJ blocks guests; Round-Robin strict 1-per-person; 10 min cap; unknown length; quota.
{
  const env = makeHarness();
  const door = "room_mod_queue01";
  const host = await joinMember(env, door, { role: "host", name: "Host", ip: "198.51.100.1" });
  const g1 = await joinMember(env, door, { role: "listener", name: "Alice", ip: "198.51.100.2" });
  const g2 = await joinMember(env, door, { role: "listener", name: "Bob", ip: "198.51.100.3" });

  // Default mode is host-dj: guest blocked.
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "Guest Song", duration_ms: 180_000 } },
  }));
  check(g1.ws.got.at(-1)?.error === "host_dj_only", "Host-DJ mode blocks guest queue additions");

  // Host can queue in host-dj.
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({
    queue_add: { track: { name: "Host Song", duration_ms: 180_000 } },
  }));
  check(host.inst.room.moderation.queue.length === 1, "Host-DJ mode allows host queue additions");
  host.inst.room.moderation.dequeueNext();

  // Switch to round-robin.
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "mode", mode: "round-robin" } }));
  check(host.inst.room.moderation.mode === "round-robin", "host switches queue mode to round-robin");

  // Unknown length rejected.
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "No Length" } },
  }));
  check(g1.ws.got.at(-1)?.error === "duration_required", "track with unknown length is rejected");

  // Over 10 minutes rejected.
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "Too Long", duration_ms: MAX_TRACK_DURATION_MS + 1 } },
  }));
  check(g1.ws.got.at(-1)?.error === "track_too_long", "track over 10 minutes is rejected");

  // Exact 10 minutes allowed.
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "A1", duration_ms: MAX_TRACK_DURATION_MS } },
  }));
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "A2", duration_ms: 120_000 } },
  }));
  // Per-user quota (2): 3rd track from Alice rejected.
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "A3", duration_ms: 120_000 } },
  }));
  check(g1.ws.got.at(-1)?.error === "queue_quota", `per-user queue quota (${MAX_QUEUE_PER_USER}) enforced`);

  // Bob submits B1 and B2 -> strict 1-per-person rotation: A1, B1, A2, B2!
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g2.ws, JSON.stringify({
    queue_add: { track: { name: "B1", duration_ms: 120_000 } },
  }));
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g2.ws, JSON.stringify({
    queue_add: { track: { name: "B2", duration_ms: 120_000 } },
  }));
  const order = host.inst.room.moderation.queue.map((q) => q.track.name);
  check(order.join(",") === "A1,B1,A2,B2", `round-robin enforces strict 1-per-person rotation (got ${order.join(",")})`);
}

// 2. Vote-skip: threshold ceil(active * 0.5), duplicates, leavers, shared-IP home test (4-person and 2-person).
{
  const env = makeHarness();
  const door = "room_mod_skip001";
  const u1 = await joinMember(env, door, { role: "host", name: "U1", ip: "203.0.113.10" });
  const u2 = await joinMember(env, door, { role: "listener", name: "U2", ip: "203.0.113.10" }); // same home as U1
  const u3 = await joinMember(env, door, { role: "listener", name: "U3", ip: "203.0.113.20" });
  const u4 = await joinMember(env, door, { role: "listener", name: "U4", ip: "203.0.113.30" });
  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ mod: { action: "mode", mode: "open" } }));

  // 4 active -> ceil(4 * 0.5) = 2 needed.
  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.at(-1)?.vote_skip?.votes === 1 && u1.ws.got.at(-1)?.vote_skip?.needed === 2, "4-person room requires 2 votes (1/2 cast)");

  // Duplicate vote from U1 ignored.
  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.at(-1)?.vote_skip?.votes === 1, "duplicate vote from same member ignored");

  // Two honest people in one home (U2 shares IP with U1): shares U1's vote, so still 1/2!
  await u1.inst.room.webSocketMessage(u2.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.at(-1)?.vote_skip?.votes === 1, "two honest people behind one address share 1 vote in 4-person room");

  // U3 votes (distinct IP) -> 2/2 -> skip triggers!
  await u1.inst.room.webSocketMessage(u3.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.at(-1)?.skip?.reason === "vote_skip", "2nd distinct vote triggers skip in 4-person room");

  // Leaver test: U3 votes (1/2 in 4-person room), then U4 and U2 leave -> 2 active -> ceil(2*0.5)=1 -> skip triggers!
  await u1.inst.room.webSocketMessage(u3.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.at(-1)?.vote_skip?.votes === 1, "vote registered before leavers");
  await u1.inst.room.webSocketClose(u4.ws);
  await u1.inst.room.webSocketClose(u2.ws);
  check(u1.ws.got.some((m) => m.skip?.reason === "vote_skip"), "leaver reducing active count recomputes threshold and triggers skip");

  // 2-person room: ceil(2 * 0.5) = 1 -> a single vote passes immediately (even for two people in one home).
  const env2 = makeHarness();
  const door2 = "room_mod_skip002";
  const h1 = await joinMember(env2, door2, { role: "host", name: "HomeA", ip: "203.0.113.55" });
  const h2 = await joinMember(env2, door2, { role: "listener", name: "HomeB", ip: "203.0.113.55" });
  await h1.inst.room.webSocketMessage(h1.ws, JSON.stringify({ mod: { action: "mode", mode: "open" } }));
  await h1.inst.room.webSocketMessage(h2.ws, JSON.stringify({ vote_skip: true }));
  check(h1.ws.got.at(-1)?.skip?.reason === "vote_skip", "2-person room: ceil(2*0.5)=1 passes on a single vote");
}

// 3. Ban evasion with rotated ids/handles, IPv6 /64, hibernation survival, zero IP/hash leak, wipe on close.
{
  check(ipv6Slash64("2001:db8:85a3:0042:1111:2222:3333:4444") === "2001:0db8:85a3:0042::/64", "IPv6 normalized to /64");
  check(
    normalizeIp("2001:db8:85a3:42::1") === normalizeIp("2001:0db8:85a3:0042:ffff:ffff:ffff:ffff"),
    "two IPv6 addresses in same /64 normalize identically",
  );

  const env = makeHarness();
  const door = "room_mod_ban0001";
  const host = await joinMember(env, door, { role: "host", name: "Host", ip: "198.51.100.1" });
  const troll = await joinMember(env, door, { role: "listener", name: "Troll1", ip: "2001:db8:abcd:0001::1" });

  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "ban", targetId: troll.id } }));
  check(troll.ws.readyState === 3 && troll.ws.code === 4003, "banned user is disconnected");
  // Never leak raw IP or hash in any message sent to host or troll.
  const allWire = JSON.stringify([host.ws.got, troll.ws.got]);
  check(!allWire.includes("2001:db8") && !allWire.includes("ban:"), "no IP address or ban hash ever leaked to clients");

  // Simulate DO hibernation/eviction (fresh JS instance, same storage).
  env.PUBLIC_ROOMS._hibernate(door);

  // Troll tries to evade ban with a new handle, new ticket, and a different IPv6 host in same /64.
  const evade = await joinMember(env, door, { role: "listener", name: "TotallyNewUser", ip: "2001:db8:abcd:0001::9999" });
  check(evade.joinStatus === 403 && evade.joinData.error === "banned", "ban survives hibernation and blocks rotated handle/id in same IPv6 /64");

  // Verify salt and ban hash exist in storage before close, and are wiped on close.
  const beforeKeys = [...host.inst.storageMap.keys()];
  check(beforeKeys.includes("mod:salt") && beforeKeys.some((k) => k.startsWith("ban:")), "salted ban hash stored in DO storage while room is open");

  await env.PUBLIC_ROOMS.get(door).closeRoom();
  const afterKeys = [...host.inst.storageMap.keys()];
  check(!afterKeys.includes("mod:salt") && !afterKeys.some((k) => k.startsWith("ban:")), "room close permanently wipes salt and all ban hashes from storage");
}

// 4. Co-host and mute.
{
  const env = makeHarness();
  const door = "room_mod_roles01";
  const host = await joinMember(env, door, { role: "host", name: "Host", ip: "198.51.100.1" });
  const mod = await joinMember(env, door, { role: "listener", name: "Helper", ip: "198.51.100.2" });
  const guest = await joinMember(env, door, { role: "listener", name: "Guest", ip: "198.51.100.3" });

  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "cohost", targetId: mod.id, enabled: true } }));
  check((mod.ws.deserializeAttachment() || {}).role === "cohost", "host can promote listener to cohost");

  // Co-host can queue in host-dj mode and mute guests.
  await host.inst.room.webSocketMessage(mod.ws, JSON.stringify({
    queue_add: { track: { name: "Cohost Track", duration_ms: 150_000 } },
  }));
  check(host.inst.room.moderation.queue.length === 1, "cohost can queue in host-dj mode");

  await host.inst.room.webSocketMessage(mod.ws, JSON.stringify({ mod: { action: "mute", targetId: guest.id } }));
  await host.inst.room.webSocketMessage(guest.ws, JSON.stringify({ chat: { text: "am i muted?" } }));
  check(guest.ws.got.at(-1)?.error === "muted", "muted listener cannot send chat");
}

// 5. Report anti-weaponization.
{
  const env = makeHarness();
  const door = "room_mod_rep0001";
  let delistCallbacks = 0;
  const host = await joinMember(env, door, { role: "host", name: "Host", ip: "198.51.100.1" });
  host.inst.room.moderation.onDelist = () => { delistCallbacks++; };

  // Same address joining 5 times and reporting cannot delist the room!
  for (let i = 0; i < 5; i++) {
    const sock = await joinMember(env, door, { role: "listener", name: `Sock${i}`, ip: "198.51.100.99" });
    await host.inst.room.webSocketMessage(sock.ws, JSON.stringify({ report: { reason: "spam" } }));
  }
  check(!host.inst.room.moderation.delisted && delistCallbacks === 0, "one address reporting 5 times cannot delist a room");

  // Distinct reporters from distinct addresses reach threshold and delist.
  const r2 = await joinMember(env, door, { role: "listener", name: "Rep2", ip: "198.51.100.50" });
  const r3 = await joinMember(env, door, { role: "listener", name: "Rep3", ip: "198.51.100.51" });
  await host.inst.room.webSocketMessage(r2.ws, JSON.stringify({ report: { reason: "abuse" } }));
  check(!host.inst.room.moderation.delisted, "2 unique reporters below threshold do not delist");
  await host.inst.room.webSocketMessage(r3.ws, JSON.stringify({ report: { reason: "abuse" } }));
  check(host.inst.room.moderation.delisted && delistCallbacks === 1, "3 unique reporter addresses auto-delist the room");
}

// 6. Chat & name filtering (profanity, RTL, zero-width, confusables, XSS, token bucket, backpressure).
{
  const rtl = sanitizePlainText("hello \u202e\u200bworld\u200c!", 64);
  check(rtl === "hello world!", "RTL override and zero-width characters stripped");

  const xss = sanitizePlainText('<script>alert("x")</script><b>hi</b> javascript:evil()', 64);
  check(!xss.includes("<script>") && !xss.includes("<") && !xss.toLowerCase().includes("javascript:") && xss.includes("hi"), "XSS tags and javascript: URI neutralized");

  // Confusable/homoglyph and leet bypass caught (using Cyrillic lookalikes and leet).
  check(containsBlockedWord("\u0430ssh\u043el\u0435"), "profanity filter catches Cyrillic confusable evasion");
  check(containsBlockedWord("b1tch") && containsBlockedWord("sh1t") && containsBlockedWord("f.u.c.k"), "profanity filter catches leet and punctuated evasion");
  check(!containsBlockedWord("classic rock night") && !containsBlockedWord("chill lo-fi study"), "clean phrases are not false-flagged");

  // Token bucket flood protection + backpressure shedding.
  const mod = new RoomModeration({ chatBurst: 3, chatRate: 0.5 });
  const member = { id: "m1", name: "User", role: "listener" };
  check(mod.checkChat(member, "msg 1", fakeNow).ok, "chat burst 1 allowed");
  check(mod.checkChat(member, "msg 2", fakeNow).ok, "chat burst 2 allowed");
  check(mod.checkChat(member, "msg 3", fakeNow).ok, "chat burst 3 allowed");
  check(mod.checkChat(member, "msg 4", fakeNow).error === "rate_limited", "chat flood rejected by token bucket");
  fakeNow += 2500;
  check(mod.checkChat(member, "msg 5", fakeNow).ok, "chat token bucket refills over time");

  mod.pendingPressure = MAX_BACKPRESSURE_PENDING;
  check(mod.checkChat(member, "under pressure", fakeNow).error === "backpressure", "chat sheds cleanly under backpressure");
  check(!mod.allowReaction(member.id, fakeNow), "reactions shed cleanly under backpressure");
}

console.log(`\nmoderation: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
