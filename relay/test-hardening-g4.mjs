// Group 4 polish & open relay bug tests:
// - Zalgo combining-mark cap (>2 -> 2) without harming Vietnamese, Thai, Hindi, Arabic, Hebrew, emoji
// - cards.js .sub overflow-wrap:anywhere
// - Radio closed after 10 min empty does not stick closed (emptySince reset in closeRoom)
// - Matchmaker salt rotation between two waiters uses one shared salt for both receipts
// - Radio overflow at 500 creates/configures redirect_door so joining it succeeds
//   node relay/test-hardening-g4.mjs

import { clean } from "./src/clean.js";
import { tidyStats, cardPage } from "./src/cards.js";
import { signInternalAuth } from "./src/auth_utils.js";
import worker from "./src/index.js";
import { makeFullEnv, FakeSocket } from "./test-v060-harness.mjs";

function installFakeClock(startMs) {
  let now = startMs;
  const orig = Date.now;
  Date.now = () => now;
  return {
    advance(ms) { now += ms; },
    restore() { Date.now = orig; },
  };
}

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

// ---- 1. Zalgo combining-mark cap without harming real languages ----
{
  const zalgo = "Z" + "\u0301\u0302\u0303\u0304\u0305\u0306\u0307\u0308\u0309\u030a\u030b\u030c\u030d\u030e" + "algo";
  const cleaned = clean(zalgo, 64);
  check(cleaned === "Z\u0301\u0302algo", `G4: Zalgo 14 combining marks cut to 2 (got len=${[...cleaned].length})`);

  // Real languages must pass through completely unharmed:
  const samples = [
    ["Vietnamese (NFC)", "Tiếng Việt — Nguyễn Đặng Phương"],
    ["Vietnamese (NFD)", "Tie\u0302\u0301ng Vie\u0323\u0302t"],
    ["Thai", "ผู้หญิง น้ำ สวัสดีครับ"],
    ["Hindi", "नमस्ते हिंदी संगीत कृष्ण ज़िंदगी ज़िंदा"],
    ["Hindi (decomposed nukta+vowel+anusvara)", "ज\u093C\u093F\u0902दगी ज\u093C\u093F\u0902दा"],
    ["Burmese", "ကျောင်း"],
    ["Arabic", "مَرْحَبًا بِكُمْ فِي الشَّمْسِ ٱللَّٰهِ"],
    ["Hebrew", "שָׁלוֹם בְּרֵאשִׁית שַּׁבָּת"],
    ["Tibetan", "སྤྱོད"],
    ["Emoji ZWJ + variation + keycap", "👨‍👩‍👧‍👦 👍🏽 ❤️ 1️⃣ 🎵"],
  ];
  for (const [lang, text] of samples) {
    check(clean(text, 120) === text, `G4/B1: ${lang} preserved unharmed`);
  }
  const nonLatinSpam = "क" + "\u093C".repeat(10);
  check(clean(nonLatinSpam, 64) === "क" + "\u093C".repeat(5), "B1: non-Latin combining mark spam capped at 5");

  // Card text also cuts Zalgo to 2 combining marks.
  const card = tidyStats({
    title: "This week",
    name: zalgo,
    artists: [{ t: zalgo }],
  });
  check(card && card.name === "Z\u0301\u0302algo" && card.artists[0].t === "Z\u0301\u0302algo", "G4: card text cuts Zalgo combining marks to 2");

  // cards.js .sub has overflow-wrap:anywhere.
  const fakeEnv = {
    PLAYLISTS: {
      get: async () => JSON.stringify({ v: 1, kind: "stats", card, at: 1, expires_at: Math.floor(Date.now() / 1000) + 3600 }),
    },
  };
  const res = await cardPage(new Request("https://noobify.xyz/c/abcdefghijkl"), fakeEnv, new URL("https://noobify.xyz/c/abcdefghijkl"), "c", "abcdefghijkl");
  const html = await res.text();
  check(html.includes(".sub{color:var(--dim);margin:0 0 14px;overflow-wrap:anywhere}"), "G4: cards.js .sub includes overflow-wrap:anywhere");
}

// ---- 2. Radio closed after 10 min empty does not stick closed ----
{
  const clock = installFakeClock(1_700_000_000_000);
  try {
    const { env } = await makeFullEnv({
      PUBLIC_ROOMS_ENABLED: "1",
      RADIO_MANIFEST: {
        approved: true,
        epoch_ms: 0,
        stations: [
          { id: "chill", title: "Chill Radio", tag: "chill", tracks: [{ name: "T1", artists: "A", duration_ms: 60_000, yt_id: "testTrack01" }] },
          { id: "house", title: "House", tag: "house", tracks: [{ name: "T2", artists: "A", duration_ms: 60_000, yt_id: "testTrack02" }] },
          { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T3", artists: "A", duration_ms: 60_000, yt_id: "testTrack03" }] },
          { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T4", artists: "A", duration_ms: 60_000, yt_id: "testTrack04" }] },
          { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T5", artists: "A", duration_ms: 60_000, yt_id: "testTrack05" }] },
        ],
      },
    });
    const ORIGIN = { origin: "https://noobify.xyz" };
    const rj1 = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.1" },
      body: JSON.stringify({ name: "L1" }),
    }), env);
    const d1 = await rj1.json();
    const door = d1.door;
    const inst = env.PUBLIC_ROOMS._inst(door);

    // Advance 11 minutes without anyone connecting -> alarm closes the empty radio station.
    clock.advance(11 * 60_000);
    await inst.room.alarm();
    check(inst.room.emptySince === null && inst.room.emptyDeadline === null, "G4: closeRoom resets emptySince and emptyDeadline on radio");

    // Next listener joins later and connects 2 seconds after -> MUST NOT get invalid_ticket!
    const rj2 = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.2" },
      body: JSON.stringify({ name: "L2" }),
    }), env);
    const d2 = await rj2.json();
    clock.advance(2_000);
    await inst.room.alarm();
    const wsRes = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
      headers: { Upgrade: "websocket", ...ORIGIN, "CF-Connecting-IP": "198.51.100.2" },
    }), env);
    const srvWs = inst.sockets.at(-1).ws;
    await inst.room.webSocketMessage(srvWs, JSON.stringify({ auth: { ticket: d2.ticket, name: "L2" } }));
    check(wsRes.status === 101 && srvWs.got.some((m) => m.authed === true), "G4: radio listener connects cleanly >=2s after 10-min empty close");
  } finally {
    clock.restore();
  }
}

// ---- 3. Matchmaker salt rotation between two waiters uses one shared salt ----
{
  const clock = installFakeClock(1_700_100_000_000);
  try {
    const { env } = await makeFullEnv({
      PUBLIC_ROOMS_ENABLED: "1",
      MATCH_BLOCK_TTL_MS: "15000", // 15s salt rotation (< 30s wait window) for deterministic rotation test
    });
    const ORIGIN = { origin: "https://noobify.xyz" };
    // User A enqueues under salt 1.
    const eA = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.40" },
      body: JSON.stringify({ name: "Alice" }),
    }), env);
    const dA = await eA.json();
    check(eA.status === 200 && dA.status === "waiting", "G4: Alice enqueued under salt 1");

    // Advance 16s: salt 1 expires while Alice is still waiting (< 30s wait timeout).
    clock.advance(16_000);

    // User B enqueues under salt 2 -> matches Alice!
    const eB = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.41" },
      body: JSON.stringify({ name: "Bob" }),
    }), env);
    const dB = await eB.json();
    check(eB.status === 200 && dB.status === "matched" && typeof dB.match_receipt === "string", "G4: Bob matched Alice across salt rotation");

    // Alice polls status to get her block receipt.
    const stA = await worker.fetch(new Request("https://relay.example/api/match/chill/status", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.40" },
      body: JSON.stringify({ queue_token: dA.queue_token }),
    }), env);
    const stAData = await stA.json();

    // Alice blocks Bob using her receipt -> MUST actually prevent re-matching!
    const blk = await worker.fetch(new Request("https://relay.example/api/match/chill/block", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.40" },
      body: JSON.stringify({ peer_match_id: stAData.peer_match_id, match_receipt: stAData.match_receipt }),
    }), env);
    check(blk.status === 200, "G4: Alice blocked Bob using post-rotation receipt");

    // Now Alice and Bob re-enqueue -> MUST NOT match each other!
    const eA2 = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.40" },
      body: JSON.stringify({ name: "Alice" }),
    }), env);
    const eB2 = await worker.fetch(new Request("https://relay.example/api/match/chill/enqueue", {
      method: "POST",
      headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.41" },
      body: JSON.stringify({ name: "Bob" }),
    }), env);
    const dB2 = await eB2.json();
    check(eA2.status === 200 && eB2.status === 200 && dB2.status === "waiting", "G4: post-rotation block prevents re-matching (shared salt, no mix)");
  } finally {
    clock.restore();
  }
}

// ---- 4. Radio overflow at 500 creates/configures redirect_door so joining it succeeds ----
{
  const { env } = await makeFullEnv({ PUBLIC_ROOMS_ENABLED: "1" });
  const ORIGIN = { origin: "https://noobify.xyz" };
  const radioDoor = "radio_ovtest_0001";
  const cfgRaw = JSON.stringify({
    door: radioDoor,
    tier: "radio",
    cap: 500,
    title: "Overflow Radio",
    tag: "chill",
    listed: false,
    tracks: [
      { name: "T1", artists: "A", duration_ms: 120_000, yt_id: "testTrack01" },
      { name: "T2", artists: "B", duration_ms: 120_000, yt_id: "testTrack02" },
    ],
    epoch_ms: 0,
  });
  const cfgSig = await signInternalAuth(env.DIRECTORY_SECRET, "config", radioDoor, cfgRaw);
  await env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(radioDoor)).fetch(new Request("https://public-room/internal/config", {
    method: "POST",
    headers: { "content-type": "application/json", "X-Noobify-Door": radioDoor, "X-Noobify-Room-Auth": cfgSig },
    body: cfgRaw,
  }));
  const inst = env.PUBLIC_ROOMS._inst(radioDoor);
  for (let i = 0; i < 500; i++) {
    const s = new FakeSocket();
    s.serializeAttachment({ authed: true, id: `m${i}`, name: `L${i}`, role: "listener" });
    inst.sockets.push({ ws: s, tags: ["conn"] });
  }
  const ovRes = await worker.fetch(new Request(`https://relay.example/api/rooms/${radioDoor}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.50" },
    body: JSON.stringify({ name: "Listener501" }),
  }), env);
  const ovData = await ovRes.json();
  check(ovRes.status === 200 && ovData.overflow === true && ovData.redirect_door === `${radioDoor}-overflow-1`, "G4: full radio returns redirect_door");

  // Joining the returned redirect_door MUST succeed (not 404 room_not_found)!
  const joinOv = await worker.fetch(new Request(`https://relay.example/api/rooms/${ovData.redirect_door}/join`, {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.50" },
    body: JSON.stringify({ name: "Listener501" }),
  }), env);
  const joinOvData = await joinOv.json();
  const ovInst = env.PUBLIC_ROOMS._inst(ovData.redirect_door);
  check(
    joinOv.status === 200 &&
      typeof joinOvData.ticket === "string" &&
      joinOvData.tier === "radio" &&
      Array.isArray(ovInst?.room?.radioTracks) &&
      ovInst.room.radioTracks.length === 2,
    `G4: joining redirect_door succeeds with radio ticket and populated tracks (status=${joinOv.status}, tracks=${ovInst?.room?.radioTracks?.length})`,
  );

  // POST /api/radio/<id>/join at 500 listeners also overflows and returns a valid overflow ticket!
  const { env: envRadApi } = await makeFullEnv({
    PUBLIC_ROOMS_ENABLED: "1",
    RADIO_MANIFEST: {
      approved: true,
      epoch_ms: 0,
      stations: [
        { id: "chill", title: "Chill", tag: "chill", tracks: [{ name: "T1", artists: "A", duration_ms: 60_000, yt_id: "testTrack01" }, { name: "T2", artists: "B", duration_ms: 60_000, yt_id: "testTrack02" }] },
        { id: "house", title: "House", tag: "house", tracks: [{ name: "T2", artists: "A", duration_ms: 60_000, yt_id: "testTrack02" }] },
        { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: [{ name: "T3", artists: "A", duration_ms: 60_000, yt_id: "testTrack03" }] },
        { id: "citypop", title: "City Pop", tag: "citypop", tracks: [{ name: "T4", artists: "A", duration_ms: 60_000, yt_id: "testTrack04" }] },
        { id: "phonk", title: "Phonk", tag: "phonk", tracks: [{ name: "T5", artists: "A", duration_ms: 60_000, yt_id: "testTrack05" }] },
      ],
    },
  });
  // Seed primary radio_chill_0001 with 500 listeners.
  await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.60" },
    body: JSON.stringify({ name: "Seed" }),
  }), envRadApi);
  const primInst = envRadApi.PUBLIC_ROOMS._inst("radio_chill_0001");
  for (let i = 0; i < 500; i++) {
    const s = new FakeSocket();
    s.serializeAttachment({ authed: true, id: `r${i}`, name: `R${i}`, role: "listener" });
    primInst.sockets.push({ ws: s, tags: ["conn"] });
  }
  const radOvJoin = await worker.fetch(new Request("https://relay.example/api/radio/chill/join", {
    method: "POST",
    headers: { "content-type": "application/json", ...ORIGIN, "CF-Connecting-IP": "198.51.100.61" },
    body: JSON.stringify({ name: "Over501" }),
  }), envRadApi);
  const radOvData = await radOvJoin.json();
  const radOvInst = envRadApi.PUBLIC_ROOMS._inst(radOvData.door);
  check(
    radOvJoin.status === 200 &&
      radOvData.door === "radio_chill_0001-overflow-1" &&
      typeof radOvData.ticket === "string" &&
      Array.isArray(radOvInst?.room?.radioTracks) &&
      radOvInst.room.radioTracks.length === 2,
    `G4: POST /api/radio/chill/join at 500 overflows to overflow-1 with ticket and 2 tracks (status=${radOvJoin.status}, door=${radOvData.door})`,
  );
}

console.log(`\nhardening-g4: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
