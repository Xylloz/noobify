// Explicit coverage for all 20 previously-unnoticed security & protocol rules (Blocker 14):
// 1. guest steering now           11. reaction bucket
// 2. guest moderating             12. roster leaking ipHash
// 3. co-host promoting            13. matchmaker Origin
// 4. banning the host             14. restore after failed mint
// 5. frame cap                    15. pseudonym nonce check
// 6. 7.6 KB now cap               16. radio owner approval
// 7. seat cap at auth             17. ticket expiry check (without alarm purge)
// 8. ban check at auth            18. ticket room binding check (rec.room !== door)
// 9. chat & name filters          19. empty secret fail-closed
// 10. per-room random salt        20. constant-time host key & single-use delete boolean
//   node relay/test-rules-coverage.mjs

import { makeFullEnv, TEST_DIR_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { validateNow, MAX_NOW_BYTES, MAX_FRAME_BYTES, TICKET_TTL_MS, sha256Hex } from "./src/public_room.js";
import { verifyInternalAuth } from "./src/auth_utils.js";
import { RoomPseudonym } from "./src/pseudonym.js";
import { HouseRadioStation } from "./src/house_radio.js";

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
const ORIGIN = { Origin: "https://noobify.xyz" };

async function createRoomAndHost(env, opts = {}, ip = "198.51.100.1") {
  const cr = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify({ title: "Rule Room", name: "Host", ...opts }),
  }), env);
  const d = await cr.json();
  const inst = env.PUBLIC_ROOMS._inst(d.door);
  const b = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${d.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": ip },
  }), env);
  const ws = inst.sockets[b].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: d.ticket } }));
  return { door: d.door, hostKey: d.host_key, ws, id: ws.got[0].self.id, inst };
}

async function joinListener(env, door, name, ip) {
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": ip },
    body: JSON.stringify({ name }),
  }), env);
  const jd = await jr.json();
  const inst = env.PUBLIC_ROOMS._inst(door);
  const b = inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": ip },
  }), env);
  const ws = inst.sockets[b].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: jd.ticket } }));
  return { ws, id: ws.got[0]?.self?.id, ticket: jd.ticket, inst };
}

{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const host = await createRoomAndHost(env);
  const guest = await joinListener(env, host.door, "Guest", "198.51.100.2");
  const cohost = await joinListener(env, host.door, "CoHost", "198.51.100.3");
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "cohost", targetId: cohost.id, enabled: true } }));

  // 1. Guest steering now
  await host.inst.room.webSocketMessage(guest.ws, JSON.stringify({
    now: { track: { name: "Hijack" }, start: fakeNow, playing: true },
  }));
  check(guest.ws.got.at(-1)?.error === "forbidden" && host.inst.room.now === null, "R01: guest cannot steer now");

  // 2. Guest moderating
  await host.inst.room.webSocketMessage(guest.ws, JSON.stringify({ mod: { action: "mute", targetId: cohost.id } }));
  check(guest.ws.got.at(-1)?.error === "forbidden", "R02: guest cannot moderate");

  // 3. Co-host promoting or changing mode
  await host.inst.room.webSocketMessage(cohost.ws, JSON.stringify({ mod: { action: "cohost", targetId: guest.id, enabled: true } }));
  check(cohost.ws.got.at(-1)?.error === "forbidden", "R03: co-host cannot promote another co-host");
  await host.inst.room.webSocketMessage(cohost.ws, JSON.stringify({ mod: { action: "mode", mode: "open" } }));
  check(cohost.ws.got.at(-1)?.error === "forbidden", "R03b: co-host cannot change queue mode");

  // 4. Banning the host
  await host.inst.room.webSocketMessage(cohost.ws, JSON.stringify({ mod: { action: "ban", targetId: host.id } }));
  check(cohost.ws.got.at(-1)?.error === "cannot_ban_host" && host.ws.readyState === 1, "R04: co-host cannot ban the host");

  // 5. Frame cap (> 8 KB)
  const bigFrame = JSON.stringify({ chat: { text: "a".repeat(MAX_FRAME_BYTES + 100) } });
  const victim = await joinListener(env, host.door, "BigFrame", "198.51.100.4");
  await host.inst.room.webSocketMessage(victim.ws, bigFrame);
  check(victim.ws.readyState === 3 && victim.ws.code === 1009, "R05: oversized WebSocket frame (>8 KB) closes socket with 1009");

  // 6. 7.6 KB now cap
  const oversizedNow = { track: { name: "Song" }, start: fakeNow, playing: true, extra: "x".repeat(MAX_NOW_BYTES + 10) };
  check(!validateNow(oversizedNow).ok && validateNow(oversizedNow).error === "now_too_big", "R06: validateNow rejects > 7.6 KB now payload");

  // 9. Chat and name filters
  const badNameJoin = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.5" },
    body: JSON.stringify({ name: "b1tch" }),
  }), env);
  check(badNameJoin.status === 400, "R09a: name filter rejects blocked word on /join");
  await host.inst.room.webSocketMessage(guest.ws, JSON.stringify({ chat: { text: "f.u.c.k" } }));
  check(guest.ws.got.at(-1)?.error === "blocked_chat", "R09b: chat filter rejects blocked word");

  // 11. Reaction bucket
  let reactLimited = false;
  for (let i = 0; i < 12; i++) {
    await host.inst.room.webSocketMessage(guest.ws, JSON.stringify({ react: { e: { heart: 1 } } }));
    if (guest.ws.got.at(-1)?.error === "rate_limited") {
      reactLimited = true;
      break;
    }
  }
  check(reactLimited, "R11: reaction token bucket rate-limits bursts");

  // 12. Roster never leaks ipHash or internal attachment fields
  await host.inst.room.webSocketMessage(guest.ws, JSON.stringify({ roster_sync: { last_seq: 0 } }));
  const rosterWire = JSON.stringify(guest.ws.got.filter((m) => m.roster));
  check(!rosterWire.includes("ipHash") && !rosterWire.includes("rlFrame") && !rosterWire.includes("pendingIp"), "R12: roster never leaks ipHash or internal socket fields");
}

// 7. Seat cap at auth (room fills between mint and auth!)
{
  const { env } = await makeFullEnv();
  const host = await createRoomAndHost(env, { cap: 25 });
  // Mint a valid ticket while room has space.
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.90" },
    body: JSON.stringify({ name: "LateAuth" }),
  }), env);
  const { ticket } = await jr.json();
  // Shrink room cap to current count (1) to simulate room filling before LateAuth connects!
  host.inst.room.cap = 1;
  await host.inst.room.saveMeta();
  const b = host.inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.90" },
  }), env);
  const ws = host.inst.sockets[b].ws;
  await host.inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket } }));
  check(ws.readyState === 3 && ws.code === 4008 && ws.got[0]?.error === "room_full", "R07: seat cap enforced at WebSocket auth");
}

// 8. Ban check at auth (banned AFTER minting ticket, BEFORE WS auth!)
{
  const { env } = await makeFullEnv();
  const host = await createRoomAndHost(env);
  const troll = await joinListener(env, host.door, "Troll", "198.51.100.77");
  // Mint a second ticket for same IP BEFORE ban.
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.77" },
    body: JSON.stringify({ name: "TrollBackup" }),
  }), env);
  const { ticket: backupTicket } = await jr.json();
  // Host bans troll!
  await host.inst.room.webSocketMessage(host.ws, JSON.stringify({ mod: { action: "ban", targetId: troll.id } }));
  // Troll tries to auth with pre-minted ticket!
  const b = host.inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.77" },
  }), env);
  const ws = host.inst.sockets[b].ws;
  await host.inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: backupTicket } }));
  check(ws.readyState === 3 && ws.code === 4003 && ws.got[0]?.error === "banned", "R08: ban check at WS auth blocks pre-minted ticket");
}

// 10. Per-room random salt (not constant!)
{
  const { env } = await makeFullEnv();
  const rA = await createRoomAndHost(env, { title: "Room A" }, "198.51.100.1");
  const rB = await createRoomAndHost(env, { title: "Room B" }, "198.51.100.1");
  const saltA = await rA.inst.state.storage.get("mod:salt");
  const saltB = await rB.inst.state.storage.get("mod:salt");
  check(typeof saltA === "string" && typeof saltB === "string" && saltA !== saltB, "R10: each room gets its own random salt (never constant)");
}

// 13. Matchmaker Origin check
{
  const { env } = await makeFullEnv();
  const bad = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", Origin: "https://evil.example", "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ name: "Evil" }),
  }), env);
  check(bad.status === 403 && (await bad.json()).error === "origin_not_allowed", "R13: matchmaker rejects disallowed Origin (403)");
}

// 14. Matchmaker restores partner to queue after failed duet mint
{
  const { env } = await makeFullEnv();
  await worker.fetch(new Request("https://relay.example/api/match/hiphop/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.11" },
    body: JSON.stringify({ name: "PartnerA" }),
  }), env);
  // Break PUBLIC_ROOMS so mintDuetPair fails!
  env.PUBLIC_ROOMS.get = () => ({ fetch: async () => new Response("fail", { status: 500 }) });
  const failB = await worker.fetch(new Request("https://relay.example/api/match/hiphop/enqueue", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.12" },
    body: JSON.stringify({ name: "PartnerB" }),
  }), env);
  const mm = env.MATCHMAKER._shard("vibe:hiphop").mm;
  check(failB.status === 503 && mm.queue.length === 1 && mm.queue[0].name === "PartnerA", "R14: partner is restored to head of queue when duet mint fails");
}

// 15. Pseudonym nonce check
{
  const p = new RoomPseudonym({ relayOrigin: "https://noobify.xyz" });
  await p.issueChallenge("room_nonce_001", "m1", fakeNow);
  const res = await p.verifyProof("room_nonce_001", "m1", { nonce: "wrong_nonce", pubkey: "A".repeat(43), sig: "A".repeat(86) }, fakeNow);
  check(!res.ok && res.error === "nonce_mismatch", "R15: pseudonym proof rejects mismatched nonce");
}

// 16. House Radio owner approval gate (valid tracks, approved=false -> refuses to start)
{
  const st = new HouseRadioStation({
    id: "chill",
    title: "Chill",
    tag: "chill",
    tracks: [{ name: "Valid Track", artists: "Artist", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }],
  }, { approved: false });
  check(!st.start().ok, "R16: radio station with valid tracks still refuses to start without owner approval");
}

// 17 & 18. Direct ticket expiry check (without alarm purge) & direct ticket room check (rec.room !== door)
{
  const { env } = await makeFullEnv();
  const host = await createRoomAndHost(env);
  // Mint ticket, advance clock WITHOUT firing alarm -> directly exercises `now > rec.exp` in handleAuth!
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.55" },
    body: JSON.stringify({ name: "ExpUser" }),
  }), env);
  const { ticket: expTk } = await jr.json();
  fakeNow += TICKET_TTL_MS + 1000; // no alarm fired!
  const b1 = host.inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.55" },
  }), env);
  const wsExp = host.inst.sockets[b1].ws;
  await host.inst.room.webSocketMessage(wsExp, JSON.stringify({ auth: { ticket: expTk } }));
  check(wsExp.readyState === 3 && wsExp.got[0]?.error === "ticket_expired", "R17: handleAuth directly rejects expired ticket (ticket_expired)");

  // Inject a ticket record whose `room` is another door -> directly exercises `rec.room !== this.door`!
  const crossTk = "C".repeat(32);
  const crossHash = await sha256Hex(crossTk);
  await host.inst.state.storage.put("tk:" + crossHash, {
    room: "other_room_99999",
    role: "listener",
    name: "Cross",
    memberId: "m_cross",
    exp: fakeNow + 30_000,
  });
  const b2 = host.inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.56" },
  }), env);
  const wsCross = host.inst.sockets[b2].ws;
  await host.inst.room.webSocketMessage(wsCross, JSON.stringify({ auth: { ticket: crossTk } }));
  check(wsCross.readyState === 3 && wsCross.got[0]?.error === "wrong_room", "R18: handleAuth directly rejects wrong-room ticket (wrong_room)");
}

// 19. Empty secret fail-closed
{
  const { env } = await makeFullEnv({ DIRECTORY_SECRET: "" });
  const r = await worker.fetch(new Request("https://relay.example/api/rooms"), env);
  check(r.status === 503, "R19a: empty DIRECTORY_SECRET fails closed with 503");
  check(!(await verifyInternalAuth("", "heartbeat", "door1", "1.aa", "")), "R19b: verifyInternalAuth rejects empty secret");
  check(!(await verifyInternalAuth("short", "heartbeat", "door1", `${fakeNow}.${"a".repeat(64)}`, "", fakeNow)), "R19c: verifyInternalAuth rejects short secret");
}

// 20. All internal DO endpoints reject unsigned/forged HMAC calls, name filter at WS auth,
//     room's own /internal/chat-kill, and verifySignedPayload rejects tampered receipt!
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const host = await createRoomAndHost(env);
  const room = host.inst.room;
  const dir = env.DIRECTORY._obj();

  // Direct unsigned calls to EVERY PublicRoom internal endpoint MUST return 403!
  const prInternal = [
    ["/internal/create", { door: "pub_test_00000001" }],
    ["/internal/duet-init", { door: "duet_test_0000001" }],
    ["/internal/config", { door: host.door, tier: "room" }],
    ["/internal/join", { role: "host", name: "Evil" }],
    ["/internal/chat-kill", { disabled: true }],
    ["/internal/close", {}],
  ];
  for (const [path, body] of prInternal) {
    const res = await room.fetch(new Request(`https://public-room${path}`, {
      method: "POST",
      headers: { "content-type": "application/json", "X-Noobify-Door": host.door },
      body: JSON.stringify(body),
    }));
    check(res.status === 403, `R20: unsigned PublicRoom ${path} rejected (403)`);
  }

  // Direct unsigned calls to EVERY Directory internal endpoint MUST return 403!
  const dirInternal = [
    ["GET", "/internal/chat-status", null],
    ["POST", "/internal/chat-kill", { disabled: true }],
    ["POST", "/internal/room-review", { door: host.door, action: "approve" }],
    ["GET", "/internal/match-salt", null],
    ["POST", "/internal/match-block", { pair_key: "a\0b", blocker_hash: "a" }],
    ["POST", "/internal/match-block-check", { pair_keys: ["a\0b"] }],
    ["POST", "/internal/heartbeat", { door: host.door }],
    ["POST", "/internal/hide-review", { door: host.door }],
    ["POST", "/internal/delist", { door: host.door }],
  ];
  for (const [method, path, body] of dirInternal) {
    const res = await dir.fetch(new Request(`https://directory${path}`, {
      method,
      headers: body ? { "content-type": "application/json" } : {},
      ...(body ? { body: JSON.stringify(body) } : {}),
    }));
    check(res.status === 403, `R20: unsigned Directory ${path} rejected (403)`);
  }

  // Name filter at WebSocket auth (passing blocked name in auth frame after clean /join).
  const jr = await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.88" },
    body: JSON.stringify({ name: "CleanName" }),
  }), env);
  const { ticket } = await jr.json();
  const b = host.inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${host.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.88" },
  }), env);
  const wsBadName = host.inst.sockets[b].ws;
  await room.webSocketMessage(wsBadName, JSON.stringify({ auth: { ticket, name: "bitches" } }));
  check(wsBadName.readyState === 3 && wsBadName.code === 4004, "R20: name filter at WS auth rejects blocked override name");

  // Room's own local chatKilled flag stops chat even when Directory says chat_killed=false!
  await room.setChatKilled(true);
  await room.webSocketMessage(host.ws, JSON.stringify({ chat: { text: "local kill" } }));
  check(host.ws.got.at(-1)?.error === "chat_disabled", "R20: room's own local chatKilled flag blocks chat");

  // Tampered match_receipt with complete valid fields (my_hash, peer_hash, future exp) rejected by /block!
  const fakePayloadB64 = btoa(JSON.stringify({
    peer_match_id: "fake_peer_01",
    my_hash: "a".repeat(64),
    peer_hash: "b".repeat(64),
    salt_id: 1,
    exp: fakeNow + 60_000,
  })).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  const badRec = await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.1" },
    body: JSON.stringify({ peer_match_id: "fake_peer_01", match_receipt: `${fakePayloadB64}.${"a".repeat(64)}` }),
  }), env);
  check(badRec.status === 403, "R20: tampered signed match_receipt rejected (403)");

  // R05 & R07: checkV060Ready rejects missing PUBLIC_ROOMS and OWNER_SECRET === DIRECTORY_SECRET on GET /api/rooms!
  const { env: envNoPr } = await makeFullEnv();
  delete envNoPr.PUBLIC_ROOMS;
  check((await worker.fetch(new Request("https://relay.example/api/rooms"), envNoPr)).status === 503, "R05: GET /api/rooms fails closed (503) when PUBLIC_ROOMS missing");
  const { env: envSameSec } = await makeFullEnv({ OWNER_SECRET: TEST_DIR_SECRET });
  check((await worker.fetch(new Request("https://relay.example/api/rooms"), envSameSec)).status === 503, "R07: GET /api/rooms fails closed (503) when OWNER_SECRET === DIRECTORY_SECRET");

  // R18: unbound DIRECTORY fails closed on a fresh room (chatKilled=false)!
  const { env: envUnbound } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const freshHost = await createRoomAndHost(envUnbound);
  envUnbound.DIRECTORY = undefined;
  await freshHost.inst.room.webSocketMessage(freshHost.ws, JSON.stringify({ chat: { text: "unbound" } }));
  check(freshHost.ws.got.at(-1)?.error === "chat_disabled", "R18: unbound DIRECTORY fails closed on fresh room");

  // R19: Directory returning { missing: true } (without chat_killed) fails closed!
  const { env: envMiss } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const missHost = await createRoomAndHost(envMiss);
  envMiss.DIRECTORY = { idFromName: () => "global", get: () => ({ fetch: async () => Response.json({ missing: true }) }) };
  await missHost.inst.room.webSocketMessage(missHost.ws, JSON.stringify({ chat: { text: "missing" } }));
  check(missHost.ws.got.at(-1)?.error === "chat_disabled", "R19: Directory missing=true fails closed");

  // R34: closed/banned socket ignores frames even if readyState is still 1 (pre-TCP-close)!
  const { env: envClosed } = await makeFullEnv();
  const cHost = await createRoomAndHost(envClosed);
  const cGuest = await joinListener(envClosed, cHost.door, "ClosedG", "198.51.100.66");
  cGuest.ws.serializeAttachment({ ...(cGuest.ws.deserializeAttachment() || {}), closed: true });
  cGuest.ws.readyState = 1;
  const beforeClosed = cGuest.ws.got.length;
  await cHost.inst.room.webSocketMessage(cGuest.ws, JSON.stringify({ roster_sync: { last_seq: 0 } }));
  check(cGuest.ws.got.length === beforeClosed, "R34: seen.closed ignores frames even while readyState === 1");

  // R40: concurrent ticket redemption relies on storage.delete() boolean (loser sees rec but delete returns false)!
  const { env: envRace } = await makeFullEnv();
  const rHost = await createRoomAndHost(envRace);
  const raceJoin = await (await worker.fetch(new Request(`https://relay.example/api/rooms/${rHost.door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.70" },
    body: JSON.stringify({ name: "Racer" }),
  }), envRace)).json();
  const b1 = rHost.inst.sockets.length;
  await worker.fetch(new Request(`https://relay.example/api/rooms/${rHost.door}/ws`, {
    headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.70" },
  }), envRace);
  const wsR1 = rHost.inst.sockets[b1].ws;
  // Simulate atomic race loser: storage.get returns the ticket, but storage.delete returns false!
  const origDel = rHost.inst.state.storage.delete;
  rHost.inst.state.storage.delete = async () => false;
  await rHost.inst.room.webSocketMessage(wsR1, JSON.stringify({ auth: { ticket: raceJoin.ticket } }));
  rHost.inst.state.storage.delete = origDel;
  check(wsR1.readyState === 3 && wsR1.got[0]?.error === "invalid_ticket", "R40: ticket redemption fails when storage.delete() returns false");

  // R81: track with clean name + valid yt_id but placeholder: true is still refused!
  const phSt = new HouseRadioStation({
    id: "chill",
    title: "Chill",
    tag: "chill",
    tracks: [{ placeholder: true, name: "Clean Name", artists: "Artist", duration_ms: 180_000, yt_id: "dQw4w9WgXcQ" }],
  }, { approved: true });
  check(!phSt.start().ok && phSt.start().error === "placeholder_manifest", "R81: placeholder: true flag alone refuses station start");
}

console.log(`\nrules-coverage: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
