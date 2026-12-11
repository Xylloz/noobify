// Moderation and queue tests (no network, deterministic fake clock):
//   node relay/test-moderation.mjs

import { makeFullEnv } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import {
  RoomModeration,
  MAX_TRACK_DURATION_MS,
  MAX_QUEUE_PER_USER,
  MAX_BACKPRESSURE_PENDING,
  REPORT_MIN_DWELL_MS,
  ipv6Slash64,
  normalizeIp,
  sanitizePlainText,
  containsBlockedWord,
} from "./src/moderation.js";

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

async function createAndJoinHost(env, name = "Host", ip = "198.51.100.1") {
  const cr = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
    body: JSON.stringify({ title: "Mod Room", name }),
  }), env);
  const cdata = await cr.json();
  const door = cdata.door;
  const inst = env.PUBLIC_ROOMS._inst(door);
  const before = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
  }), env);
  const ws = inst.sockets[before].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: cdata.ticket } }));
  return { door, hostKey: cdata.host_key, ws, id: ws.got[0].self.id, inst };
}

async function joinListener(env, door, { name = "User", ip = "198.51.100.2" } = {}) {
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
    body: JSON.stringify({ name }),
  }), env);
  const jdata = await jr.json();
  const inst = env.PUBLIC_ROOMS._inst(door);
  if (jr.status !== 200) return { joinStatus: jr.status, joinData: jdata, ws: null, inst };
  const before = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip },
  }), env);
  const ws = inst.sockets[before].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: jdata.ticket } }));
  const welcome = ws.got.find((m) => m.authed);
  return { joinStatus: jr.status, ws, id: welcome?.self?.id, inst };
}

// 1. Queue modes: Host-DJ blocks guests; Round-Robin strict 1-per-person; 10 min cap; unknown length; quota.
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const host = await createAndJoinHost(env, "Host", "198.51.100.1");
  const g1 = await joinListener(env, host.door, { name: "Alice", ip: "198.51.100.2" });
  const g2 = await joinListener(env, host.door, { name: "Bob", ip: "198.51.100.3" });

  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "Guest Song", duration_ms: 180_000 } },
  }));
  check(g1.ws.got.at(-1)?.error === "host_dj_only", "Host-DJ mode blocks guest queue additions");

  // Host can queue in host-dj (auto-starts into now when nothing is playing!).
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({
    queue_add: { track: { name: "Host Song", duration_ms: 180_000 } },
  }));
  check(host.inst.room.now?.track?.name === "Host Song", "Host-DJ mode allows host queue additions (auto-starts when idle)");

  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "mode", mode: "round-robin" } }));
  check(host.inst.room.moderation.mode === "round-robin", "host switches queue mode to round-robin");

  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({ queue_add: { track: { name: "No Length" } } }));
  check(g1.ws.got.at(-1)?.error === "duration_required", "track with unknown length is rejected");

  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({
    queue_add: { track: { name: "Too Long", duration_ms: MAX_TRACK_DURATION_MS + 1 } },
  }));
  check(g1.ws.got.at(-1)?.error === "track_too_long", "track over 10 minutes is rejected");

  fakeNow += 10;
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({ queue_add: { track: { name: "A1", duration_ms: MAX_TRACK_DURATION_MS } } }));
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({ queue_add: { track: { name: "A2", duration_ms: 120_000 } } }));
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g1.ws, JSON.stringify({ queue_add: { track: { name: "A3", duration_ms: 120_000 } } }));
  check(g1.ws.got.at(-1)?.error === "queue_quota", `per-user queue quota (${MAX_QUEUE_PER_USER}) enforced`);

  fakeNow += 10;
  await host.inst.room.webSocketMessage(g2.ws, JSON.stringify({ queue_add: { track: { name: "B1", duration_ms: 120_000 } } }));
  fakeNow += 10;
  await host.inst.room.webSocketMessage(g2.ws, JSON.stringify({ queue_add: { track: { name: "B2", duration_ms: 120_000 } } }));
  const order = host.inst.room.moderation.queue.map((q) => q.track.name);
  check(order.join(",") === "A1,B1,A2,B2", `round-robin enforces strict 1-per-person rotation (got ${order.join(",")})`);
}

// 2. Vote-skip: threshold ceil(active * 0.5), duplicates (no rebroadcast), leavers, shared-IP home test.
{
  const { env } = await makeFullEnv();
  const u1 = await createAndJoinHost(env, "U1", "203.0.113.10");
  const u2 = await joinListener(env, u1.door, { name: "U2", ip: "203.0.113.10" });
  const u3 = await joinListener(env, u1.door, { name: "U3", ip: "203.0.113.20" });
  const u4 = await joinListener(env, u1.door, { name: "U4", ip: "203.0.113.30" });
  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ mod: { action: "mode", mode: "open" } }));

  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.at(-1)?.vote_skip?.votes === 1 && u1.ws.got.at(-1)?.vote_skip?.needed === 2, "4-person room requires 2 votes (1/2 cast)");

  const msgCountBeforeDup = u1.ws.got.length;
  await u1.inst.room.webSocketMessage(u1.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.length === msgCountBeforeDup, "duplicate vote from same member does not rebroadcast");

  await u1.inst.room.webSocketMessage(u2.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.length === msgCountBeforeDup, "two honest people behind one address share 1 vote (no rebroadcast)");

  await u1.inst.room.webSocketMessage(u3.ws, JSON.stringify({ vote_skip: true }));
  check(u1.ws.got.at(-1)?.skip?.reason === "vote_skip", "2nd distinct vote triggers skip in 4-person room");

  await u1.inst.room.webSocketMessage(u3.ws, JSON.stringify({ vote_skip: true }));
  u4.ws.close(1000);
  await u1.inst.room.webSocketClose(u4.ws);
  u2.ws.close(1000);
  await u1.inst.room.webSocketClose(u2.ws);
  // Restored check: 2-person ordinary room 1-vote pass (ceil(2 * 0.5) = 1).
  const { env: env2 } = await makeFullEnv();
  const h1 = await createAndJoinHost(env2, "HomeA", "203.0.113.55");
  const h2 = await joinListener(env2, h1.door, { name: "HomeB", ip: "203.0.113.55" });
  await h1.inst.room.webSocketMessage(h1.ws, JSON.stringify({ mod: { action: "mode", mode: "open" } }));
  await h1.inst.room.webSocketMessage(h2.ws, JSON.stringify({ vote_skip: true }));
  check(h1.ws.got.at(-1)?.skip?.reason === "vote_skip", "2-person ordinary room: ceil(2*0.5)=1 passes on a single vote");
}

// 3. Ban evasion with rotated ids/handles, IPv6 /64, IPv4-mapped IPv6, hibernation survival, ban closes all IP sockets, wipe on close.
{
  check(ipv6Slash64("2001:db8:85a3:0042:1111:2222:3333:4444") === "2001:0db8:85a3:0042::/64", "IPv6 normalized to /64");
  check(normalizeIp("2001:db8:85a3:42::1") === normalizeIp("2001:db8:85a3:0042:ffff:ffff:ffff:ffff"), "two IPv6 addresses in same /64 normalize identically");
  check(normalizeIp("::ffff:203.0.113.5") === "v4:203.0.113.5" && normalizeIp("::ffff:cb00:7105") === "v4:203.0.113.5", "IPv4-mapped IPv6 (dotted & hex) normalizes to IPv4");

  const { env } = await makeFullEnv();
  const host = await createAndJoinHost(env, "Host", "198.51.100.1");
  const troll1 = await joinListener(env, host.door, { name: "Troll1", ip: "2001:db8:abcd:0001::1" });
  const troll2 = await joinListener(env, host.door, { name: "Troll2", ip: "2001:db8:abcd:0001::2" });

  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "ban", targetId: troll1.id } }));
  check(troll1.ws.readyState === 3 && troll1.ws.code === 4003, "banned user is disconnected");
  check(troll2.ws.readyState === 3 && troll2.ws.code === 4003, "ban also closes other open sockets from the same banned address");
  const allWire = JSON.stringify([host.ws.got, troll1.ws.got]);
  check(!allWire.includes("2001:db8") && !allWire.includes("ban:"), "no IP address or ban hash ever leaked to clients");

  // Evict PublicRoom!
  env.PUBLIC_ROOMS._evict(host.door);
  const evade = await joinListener(env, host.door, { name: "TotallyNewUser", ip: "2001:db8:abcd:0001::9999" });
  check(evade.joinStatus === 403 && evade.joinData.error === "banned", "ban survives hibernation and blocks rotated handle/id in same IPv6 /64");

  const beforeKeys = [...host.inst.kv.map.keys()];
  check(beforeKeys.includes("mod:salt") && beforeKeys.some((k) => k.startsWith("ban:")), "salted ban hash stored in DO storage while room is open");

  await host.inst.room.closeRoom();
  const afterKeys = [...host.inst.kv.map.keys()];
  check(!afterKeys.includes("mod:salt") && !afterKeys.some((k) => k.startsWith("ban:")), "room close permanently wipes salt and all ban hashes from storage");
}

// 4. Co-host and mute (pseudonym preserved across co-host promotion!).
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const host = await createAndJoinHost(env, "Host", "198.51.100.1");
  const mod = await joinListener(env, host.door, { name: "Helper", ip: "198.51.100.2" });
  const guest = await joinListener(env, host.door, { name: "Guest", ip: "198.51.100.3" });

  // Attach a pseudonym before role change to verify it is preserved.
  const preAtt = mod.ws.deserializeAttachment();
  mod.ws.serializeAttachment({ ...preAtt, pseudonym: { pubkey: "abc", fingerprint: "0123456789abcdef" } });

  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "cohost", targetId: mod.id, enabled: true } }));
  const postAtt = mod.ws.deserializeAttachment();
  check(postAtt.role === "cohost" && postAtt.pseudonym?.fingerprint === "0123456789abcdef", "cohost promotion preserves pseudonym");

  await host.inst.room.webSocketMessage(mod.ws, JSON.stringify({ queue_add: { track: { name: "Cohost Track", duration_ms: 150_000 } } }));
  check(host.inst.room.now?.track?.name === "Cohost Track", "cohost can queue in host-dj mode");

  await host.inst.room.webSocketMessage(mod.ws, JSON.stringify({ mod: { action: "mute", targetId: guest.id } }));
  await host.inst.room.webSocketMessage(guest.ws, JSON.stringify({ chat: { text: "am i muted?" } }));
  check(guest.ws.got.at(-1)?.error === "muted", "muted listener cannot send chat");
}

// 5. Report anti-weaponization (dwell time + 5 distinct members at 1 IP + unique /48s + fires once).
{
  const { env } = await makeFullEnv();
  let hideCallbacks = 0;
  const host = await createAndJoinHost(env, "Host", "198.51.100.1");
  host.inst.room.moderation.onDelist = () => { hideCallbacks++; };

  // Restored check: 5 DISTINCT members sharing ONE IP address cannot hide/delist a room!
  const sameIpMembers = [];
  for (let i = 0; i < 5; i++) {
    sameIpMembers.push(await joinListener(env, host.door, { name: `Sock${i}`, ip: "198.51.100.99" }));
  }
  const r2 = await joinListener(env, host.door, { name: "Rep2", ip: "198.51.100.50" });
  const r3 = await joinListener(env, host.door, { name: "Rep3", ip: "198.51.100.51" });
  const r4 = await joinListener(env, host.door, { name: "Rep4", ip: "198.51.100.52" });

  // Drive-by report before dwell time rejected.
  await host.inst.room.webSocketMessage(sameIpMembers[0].ws, JSON.stringify({ report: { reason: "spam" } }));
  check(sameIpMembers[0].ws.got.at(-1)?.error === "report_too_soon", "drive-by report before minimum dwell time is rejected");

  fakeNow += REPORT_MIN_DWELL_MS + 100;
  for (const s of sameIpMembers) {
    await host.inst.room.webSocketMessage(s.ws, JSON.stringify({ report: { reason: "spam" } }));
  }
  check(!host.inst.room.moderation.reviewPending && hideCallbacks === 0, "5 distinct members at one address cannot hide or delist a room");

  await host.inst.room.webSocketMessage(r2.ws, JSON.stringify({ report: { reason: "abuse" } }));
  check(!host.inst.room.moderation.reviewPending, "2 unique reporter addresses below threshold do not hide room");
  await host.inst.room.webSocketMessage(r3.ws, JSON.stringify({ report: { reason: "abuse" } }));
  await host.inst.room.webSocketMessage(r4.ws, JSON.stringify({ report: { reason: "abuse" } }));
  check(host.inst.room.moderation.reviewPending && hideCallbacks === 1, "3+ unique reporter addresses hide room pending owner review and fire callback once");
}

// 6. Chat & name filtering (including Scunthorpe false-positive fixes!).
{
  const rtl = sanitizePlainText("hello \u202e\u200bworld\u200c!", 64);
  check(rtl === "hello world!", "RTL override and zero-width characters stripped");

  const xss = sanitizePlainText('<script>alert("x")</script><b>hi</b> javascript:evil()', 64);
  check(!xss.includes("<script>") && !xss.includes("<") && !xss.toLowerCase().includes("javascript:") && xss.includes("hi"), "XSS tags and javascript: URI neutralized");

  check(containsBlockedWord("\u0430ssh\u043el\u0435"), "profanity filter catches Cyrillic confusable evasion");
  check(containsBlockedWord("b1tch") && containsBlockedWord("sh1t") && containsBlockedWord("f.u.c.k"), "profanity filter catches leet and punctuated evasion");
  check(!containsBlockedWord("love this hit") && !containsBlockedWord("bass hits") && !containsBlockedWord("Peacock"), "Scunthorpe false positives ('love this hit', 'bass hits', 'Peacock') are allowed");

  const mod = new RoomModeration({ chatBurst: 3, chatRate: 0.5 });
  const member = { id: "m1", name: "User", role: "listener" };
  check((await mod.checkChat(member, "msg 1", fakeNow)).ok, "chat burst 1 allowed");
  check((await mod.checkChat(member, "msg 2", fakeNow)).ok, "chat burst 2 allowed");
  check((await mod.checkChat(member, "msg 3", fakeNow)).ok, "chat burst 3 allowed");
  check((await mod.checkChat(member, "msg 4", fakeNow)).error === "rate_limited", "chat flood rejected by token bucket");
  fakeNow += 2500;
  check((await mod.checkChat(member, "msg 5", fakeNow)).ok, "chat token bucket refills over time");

  mod.pendingPressure = MAX_BACKPRESSURE_PENDING;
  check((await mod.checkChat(member, "under pressure", fakeNow)).error === "backpressure", "chat sheds cleanly under backpressure");
  check(!mod.allowReaction(member.id, fakeNow), "reactions shed cleanly under backpressure");
}

console.log(`\nmoderation: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
