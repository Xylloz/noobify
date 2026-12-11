// Group 3 speed & caching hardening tests: C-01/A-01/C-08, C-02/C-05, C-04,
// C-06/C-07/C-09/C-11, and C-03.
//   node relay/node/test-hardening-g3.mjs

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createNodeRuntime, isMemoryOnlyKey } from "./runtime.mjs";
import { SHARE_PAGE_CACHE_CONTROL, styleHashOf } from "../src/cards.js";

const DIR_SECRET = "g3-test-directory-secret-0123456789abcdef";
const OWNER_SECRET = "g3-test-owner-secret-0123456789abcdef0123";
const ORIGIN = { origin: "https://noobify.xyz" };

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

// ---- C-08: ps: is memory-only ----
check(isMemoryOnlyKey("ps:challenge123") === true, "C-08: ps:* pseudonym challenges are memory-only");
check(isMemoryOnlyKey("pc:typo") === false, "C-08: old pc: typo is no longer matched");

// ---- C-01, C-02, C-04, C-05, C-06, C-07, C-09 ----
{
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-g3-"));
  const writes = [];
  const rt = await createNodeRuntime({
    dataDir: tmpDir,
    idleSweepMs: 0,
    erasureTruncateMs: 0,
    envVars: {
      PUBLIC_ROOMS_ENABLED: "1",
      PUBLIC_CHAT_ENABLED: "1",
      DIRECTORY_SECRET: DIR_SECRET,
      OWNER_SECRET: OWNER_SECRET,
    },
    onStorageWrite(kind, key) {
      writes.push({ kind, key });
    },
  });

  try {
    // Enable chat in Directory (chat starts killed until owner enables).
    const enableChat = await rt.fetch(new Request("https://relay.local/api/admin/chat-kill", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${OWNER_SECRET}`, "cf-connecting-ip": "198.51.100.1" },
      body: JSON.stringify({ disabled: false }),
    }));
    check(enableChat.status === 200, "C-07: enabled public chat via admin endpoint");

    // Create a listed room and connect host + listener.
    const cr = await rt.fetch(new Request("https://relay.local/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "cf-connecting-ip": "198.51.100.2" },
      body: JSON.stringify({ title: "Speed Room", tag: "chill", listed: true, cap: 50 }),
    }));
    const crData = await cr.json();
    const door = crData.door;

    const wsRes = await rt.fetch(new Request(`https://relay.local/api/rooms/${door}/ws`, {
      headers: { upgrade: "websocket", ...ORIGIN, "cf-connecting-ip": "198.51.100.2" },
    }));
    const hostWs = wsRes.webSocket._peer;
    const hostDo = hostWs._doHost;
    await hostDo.dispatchWebSocketMessage(hostWs, JSON.stringify({ auth: { ticket: crData.ticket, name: "Host" } }));

    // C-06: frozen attachment prevents accidental caller mutation.
    const att = hostWs.deserializeAttachment();
    check(Object.isFrozen(att), "C-06: deserializeAttachment() returns frozen object");
    let threwOnMutate = false;
    try {
      att.role = "hacked";
    } catch {
      threwOnMutate = true;
    }
    check(threwOnMutate && hostWs.deserializeAttachment().role === "host", "C-06: mutating attachment throws and cannot corrupt state");

    // C-01: sending multiple `now` track updates does 0 SQLite writes to mod:state, meta, or do_alarms.
    await hostDo.dispatchWebSocketMessage(hostWs, JSON.stringify({
      now: { track: { uri: "youtube:dQw4w9WgXcQ", name: "Track 1", artists: "A", duration_ms: 180_000 }, start: Date.now(), playing: true },
    }));
    writes.length = 0;
    for (let i = 2; i <= 6; i++) {
      await hostDo.dispatchWebSocketMessage(hostWs, JSON.stringify({
        now: { track: { uri: "youtube:dQw4w9WgXcQ", name: `Track ${i}`, artists: "A", duration_ms: 180_000 }, start: Date.now(), playing: true },
      }));
    }
    const kvPutsOnNow = writes.filter((w) => w.kind === "kv_put");
    check(kvPutsOnNow.length === 0, `C-01: 5 track changes wrote 0 kv_put rows (got ${kvPutsOnNow.length})`);

    // C-02: GET /api/rooms caches for 5s (0 SQLite reads/writes on hit) and invalidates AT ONCE on delist.
    const list1 = await rt.fetch(new Request("https://relay.local/api/rooms", { headers: { "cf-connecting-ip": "198.51.100.5" } }));
    const body1 = await list1.json();
    check(list1.status === 200 && body1.rooms.some((r) => r.door === door), "C-02: GET /api/rooms lists newly created room");

    // Second GET /api/rooms within 5s must be served from cache (0 SQLite writes, even without hitting Directory).
    writes.length = 0;
    const list2 = await rt.fetch(new Request("https://relay.local/api/rooms", { headers: { "cf-connecting-ip": "198.51.100.5" } }));
    const body2 = await list2.json();
    check(list2.status === 200 && body2.rooms.some((r) => r.door === door) && writes.length === 0, "C-02: cached GET /api/rooms does 0 SQLite writes");

    // Delist via owner review -> room MUST leave GET /api/rooms AT ONCE (not up to 5s later).
    const revDelist = await rt.fetch(new Request("https://relay.local/api/admin/room-review", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${OWNER_SECRET}`, "cf-connecting-ip": "198.51.100.1" },
      body: JSON.stringify({ door, action: "delist" }),
    }));
    check(revDelist.status === 200, "C-02: owner delisted room");
    const list3 = await rt.fetch(new Request("https://relay.local/api/rooms", { headers: { "cf-connecting-ip": "198.51.100.5" } }));
    const body3 = await list3.json();
    check(!body3.rooms.some((r) => r.door === door), "C-02: delisted room left GET /api/rooms immediately");

    // C-07: chat works with pushed flag, and stops AT ONCE everywhere on chat-kill (even if push failed or room loads later).
    await hostDo.dispatchWebSocketMessage(hostWs, JSON.stringify({ chat: { text: "hello before kill" } }));
    const sentBefore = hostDo.instance.chatHistory.length;
    check(sentBefore === 1, "C-07: chat accepted before kill");

    // Intercept PUBLIC_ROOMS.get().fetch to simulate a failed /internal/chat-kill push!
    const origGet = rt.env.PUBLIC_ROOMS.get.bind(rt.env.PUBLIC_ROOMS);
    rt.env.PUBLIC_ROOMS.get = (id) => {
      const stub = origGet(id);
      return {
        ...stub,
        async fetch(req, init) {
          const u = typeof req === "string" ? req : req.url;
          if (u.includes("/internal/chat-kill")) {
            throw new Error("simulated_push_failure");
          }
          return stub.fetch(req, init);
        },
      };
    };
    const killRes = await rt.fetch(new Request("https://relay.local/api/admin/chat-kill", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${OWNER_SECRET}`, "cf-connecting-ip": "198.51.100.1" },
      body: JSON.stringify({ disabled: true }),
    }));
    const killData = await killRes.json();
    rt.env.PUBLIC_ROOMS.get = origGet;
    check(killRes.status === 200 && killData.failed_rooms >= 1, "C-07: simulated failed chat-kill push recorded");

    // Room whose push failed MUST still refuse chat immediately!
    await hostDo.dispatchWebSocketMessage(hostWs, JSON.stringify({ chat: { text: "should be refused" } }));
    check(hostDo.instance.chatHistory.length === 1, "C-07: room whose push failed refused chat immediately");

    // A brand-new room loaded AFTER the kill must ALSO refuse chat immediately!
    const cr2 = await rt.fetch(new Request("https://relay.local/api/rooms/create", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "cf-connecting-ip": "198.51.100.3" },
      body: JSON.stringify({ title: "Later Room", tag: "chill", listed: false, cap: 50 }),
    }));
    const cr2Data = await cr2.json();
    const ws2Res = await rt.fetch(new Request(`https://relay.local/api/rooms/${cr2Data.door}/ws`, {
      headers: { upgrade: "websocket", ...ORIGIN, "cf-connecting-ip": "198.51.100.3" },
    }));
    const host2Ws = ws2Res.webSocket._peer;
    const host2Do = host2Ws._doHost;
    await host2Do.dispatchWebSocketMessage(host2Ws, JSON.stringify({ auth: { ticket: cr2Data.ticket, name: "Host2" } }));
    await host2Do.dispatchWebSocketMessage(host2Ws, JSON.stringify({ chat: { text: "late room chat" } }));
    check(host2Do.instance.chatHistory.length === 0, "C-07: room loaded after chat-kill refused chat immediately");

    // C-04: shared do_kv statements across DOs.
    check(hostDo.storage._stmtPut === host2Do.storage._stmtPut, "C-04: DOs share compiled do_kv prepared statements");

    // C-01 persistence check: ban an IP hash in room 2, close runtime, reopen, verify ban survives!
    const banHash = await host2Do.instance.moderation.hashIp(host2Do.storage, "203.0.113.99", DIR_SECRET);
    await host2Do.instance.moderation.banIpHash(host2Do.storage, banHash);

    // C-04: unload ended rooms at once, never one with open socket.
    check(hostDo.canUnloadEnded() === false, "C-04: active room with open socket cannot unload");
    await hostDo.dispatchWebSocketClose(hostWs, 1000, "bye", true);
    // Simulate empty-grace expiry alarm firing -> closeRoom() -> immediate unload!
    hostDo.instance.emptyDeadline = Date.now() - 1;
    await hostDo.dispatchAlarm();
    check(!rt.namespaces.PUBLIC_ROOMS._hosts.has(door), "C-04: ended room unloaded immediately after close");

    await host2Do.dispatchWebSocketClose(host2Ws, 1000, "bye", true);
    rt.checkpointAndClose();

    // Reopen against same dataDir and verify ban survived restart.
    const rt2 = await createNodeRuntime({
      dataDir: tmpDir,
      idleSweepMs: 0,
      erasureTruncateMs: 0,
      envVars: {
        PUBLIC_ROOMS_ENABLED: "1",
        PUBLIC_CHAT_ENABLED: "1",
        DIRECTORY_SECRET: DIR_SECRET,
        OWNER_SECRET: OWNER_SECRET,
      },
    });
    const host2Reopened = rt2.namespaces.PUBLIC_ROOMS._getOrCreateHost(cr2Data.door);
    await host2Reopened.instance.ensureLoaded(cr2Data.door);
    const stillBanned = await host2Reopened.instance.moderation.isIpBanned(host2Reopened.storage, "203.0.113.99", DIR_SECRET);
    check(stillBanned === true, "C-01: room ban persisted immediately and survived restart");
    rt2.checkpointAndClose();
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

// ---- C-03: /l/<id> style hash + SHARE_PAGE_CACHE_CONTROL ----
{
  check(SHARE_PAGE_CACHE_CONTROL === "no-store", "C-03: SHARE_PAGE_CACHE_CONTROL is no-store");
  const { listPage } = await import("../src/lists.js");
  const fakeEnv = {
    PLAYLISTS: {
      get: async () => JSON.stringify({ title: "Mix", tracks: [{ u: "youtube:dQw4w9WgXcQ", t: "Song", a: "Artist" }], at: 1, expires_at: Math.floor(Date.now() / 1000) + 3600 }),
    },
  };
  const res = await listPage(new Request("https://noobify.xyz/l/abcdefghij"), fakeEnv, new URL("https://noobify.xyz/l/abcdefghij"), "abcdefghij");
  const html = await res.text();
  const csp = res.headers.get("content-security-policy") || "";
  const styleBlock = (html.match(/<style>([\s\S]*?)<\/style>/) || [])[1] || "";
  const expectedHash = await styleHashOf(styleBlock);
  check(
    res.status === 200 &&
      res.headers.get("cache-control") === "no-store" &&
      csp.includes(`style-src '${expectedHash}'`) &&
      !csp.includes("unsafe-inline"),
    "C-03: /l/<id> uses exact SHA-256 style-src hash and keeps no-store",
  );
}

console.log(`\nhardening-g3: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
