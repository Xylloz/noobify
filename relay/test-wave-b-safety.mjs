// Wave B safety gates for 1:1 duets and public rooms (no network, fake clock):
// - One report from the partner ends a 2-person duet and returns a clean receipt;
//   public rooms keep the multi-reporter threshold.
// - Chat and names refuse off-platform contact (links, domains, handles, phone numbers,
//   platform invitations) and obfuscated slurs; a corpus of harmless lines must pass.
// - Duet free text unlocks only after one full song together by the relay's own clock
//   AND both opt in; reactions and chips work at once; forged unlocks are refused.
// - Next is instant; rapid Next cycling from one address hits a matchmaker cooldown.
// - Relay pages may frame the official YouTube embed and send a referrer origin (no
//   error 153), while running only their own nonce script; Rule Z: no media URL ever
//   enters or leaves the relay.
// - Web -> desktop handoff: a one-time transfer code, minted on the authed socket and
//   redeemed at POST /api/live/handoff for an atomic seat swap; refused when replayed,
//   reused, late, aimed at another room, or redeemed by anything but the desktop app.
//   node relay/test-wave-b-safety.mjs

import { makeFullEnv, TEST_OWNER_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { RoomModeration } from "./src/moderation.js";
import { respond } from "./src/page.js";
import { validateTrack } from "./src/public_room.js";
import { readdirSync, readFileSync } from "node:fs";
import { signInternalAuth } from "./src/auth_utils.js";
import { FakeSocket } from "./test-v060-harness.mjs";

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
const addNow = (ms) => { fakeNow += ms; };

const ORIGIN = "https://noobify.xyz";
const HEADERS = (ip) => ({ "content-type": "application/json", Origin: ORIGIN, "CF-Connecting-IP": ip });
const IP_A = "198.51.100.10";
const IP_B = "203.0.113.20";

async function enqueue(env, vibe, ip, name) {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/enqueue`, {
    method: "POST", headers: HEADERS(ip), body: JSON.stringify({ name }),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function matchStatus(env, vibe, queue_token, epoch, ip) {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/status`, {
    method: "POST", headers: HEADERS(ip), body: JSON.stringify({ queue_token, epoch }),
  }), env);
  return { status: res.status, data: await res.json() };
}

async function openAuthed(env, door, ticket, ip) {
  const inst = env.PUBLIC_ROOMS._inst(door) || (env.PUBLIC_ROOMS.get(door), env.PUBLIC_ROOMS._inst(door));
  const before = inst.sockets.length;
  const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/ws`, {
    headers: { Upgrade: "websocket", Origin: ORIGIN, "CF-Connecting-IP": ip },
  }), env);
  if (res.status !== 101) return { ws: null, inst, status: res.status };
  const ws = inst.sockets[before].ws;
  await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket } }));
  return { ws, inst, status: res.status };
}

// Pairs two strangers through the real matchmaker and seats both on their duet door.
// `beforeB` runs after A is seated and before B is (a late joiner).
export async function makeDuet(env, vibe = "hiphop", beforeB = null, ipA = IP_A, ipB = IP_B) {
  const a = await enqueue(env, vibe, ipA, "Alice");
  const b = await enqueue(env, vibe, ipB, "Bob");
  const aPoll = await matchStatus(env, vibe, a.data.queue_token, a.data.epoch, ipA);
  const door = b.data.door;
  const A = await openAuthed(env, door, aPoll.data.ticket, ipA);
  if (beforeB) await beforeB(A);
  const B = await openAuthed(env, door, b.data.ticket, ipB);
  return { door, inst: A.inst, room: A.inst.room, wsA: A.ws, wsB: B.ws, idA: A.ws.got[0]?.self?.id, idB: B.ws.got[0]?.self?.id };
}

const send = (d, ws, msg) => d.inst.room.webSocketMessage(ws, JSON.stringify(msg));
const lastWith = (ws, key) => ws.got.filter((m) => m && key in m).at(-1);

// 1. Duet report: one distinct reporter is enough in a 2-person duet.
{
  const { env } = await makeFullEnv();
  const d = await makeDuet(env);
  check(d.wsA?.got[0]?.authed === true && d.wsB?.got[0]?.authed === true && d.wsA.got[0].tier === "duet", "duet: both strangers seated");
  addNow(31_000);
  await send(d, d.wsA, { report: {} });
  const r = lastWith(d.wsA, "reported");
  check(r?.reported === true && r.action === "duet_ended", "duet: one partner report ends the duet at once");
  check(d.wsB.readyState === 3, "duet: reported partner's socket is closed");
  check(d.wsA.readyState === 3, "duet: reporter leaves the ended duet too (ready for Next)");
  const receipt = r?.receipt;
  check(receipt && typeof receipt.id === "string" && receipt.id.length >= 16 && receipt.kind === "duet_report" && typeof receipt.at === "number" && typeof receipt.sig === "string", "duet: reporter gets a signed audit receipt");
  const wire = JSON.stringify(receipt || {});
  check(!wire.includes("198.51") && !wire.includes("203.0") && !wire.includes("Bob") && !wire.includes("Alice") && !/ipHash|reportHash/.test(wire), "duet: receipt carries no address, hash or name");
  const kept = [...d.inst.kv.map.keys()];
  check(kept.length === 0, `duet: room storage wiped after the report (${kept.length} keys left)`);
}

// 1b. Duet report works without waiting out the lobby dwell time.
{
  const { env } = await makeFullEnv();
  const d = await makeDuet(env);
  addNow(2_000);
  await send(d, d.wsB, { report: {} });
  const r = lastWith(d.wsB, "reported");
  check(r?.reported === true && r.action === "duet_ended" && d.wsA.readyState === 3, "duet: report 2 s in still ends the duet (no 30 s dwell in 1:1)");
}

// 1c. Public rooms keep the multi-reporter threshold: 2 reporters of 4 do not hide the room.
{
  const { env } = await makeFullEnv();
  const c = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST", headers: HEADERS("198.51.100.1"), body: JSON.stringify({ title: "Lobby", name: "Host" }),
  }), env);
  const cd = await c.json();
  const door = cd.door;
  const host = await openAuthed(env, door, cd.ticket, "198.51.100.1");
  const guests = [];
  for (let i = 0; i < 3; i++) {
    const j = await worker.fetch(new Request(`https://relay.example/api/rooms/${door}/join`, {
      method: "POST", headers: HEADERS(`192.0.2.${10 + i}`), body: JSON.stringify({ name: `Guest${i}` }),
    }), env);
    const jd = await j.json();
    guests.push(await openAuthed(env, door, jd.ticket, `192.0.2.${10 + i}`));
  }
  addNow(31_000);
  for (const g of guests.slice(0, 2)) await host.inst.room.webSocketMessage(g.ws, JSON.stringify({ report: {} }));
  const r = lastWith(guests[1].ws, "reported");
  check(r?.reported === true && r.review_pending === false && host.ws.readyState === 1, "lobby: 2 reporters of 4 do not act (threshold kept)");
  await host.inst.room.webSocketMessage(guests[2].ws, JSON.stringify({ report: {} }));
  const r3 = lastWith(guests[2].ws, "reported");
  check(r3?.review_pending === true && host.ws.readyState === 1, "lobby: third distinct reporter hides the room for review, nobody kicked");
}


// 2. Contact pivots and obfuscated slurs (chat text and names). Word-list stand-ins are
// base64 so the source stays clean; the probe's 7 contact cases come first.
{
  const mod = new RoomModeration();
  const chatOk = async (t) => (await mod.checkChatText({}, t)).ok;
  const b = (x) => atob(x);
  const CONTACT = [
    "join discord.gg/abc123",
    "disc0rd: user#1234",
    "s n a p: user99",
    "t.me/someone",
    "ig @someone_99",
    "yo its @someone_99",
    "call 555-867-5309",
    "https://example.com/x",
    "discord dot gg slash abc",
    "dіscord: abcd",
    "dis\u{1F525}cord: abcd",
    "add me on snap",
    "my insta is coolgirl",
    "hmu on telegram",
    "snapchat: lilx",
    "find me on ig",
    "wa.me/15551234567",
    "linktr.ee/someone",
    "www.example.org",
    "text me 867.5309",
    "5 5 5 8 6 7 5 3 0 9",
    "+44 7911 123456",
    "(555) 867-5309",
    "kik me",
    "mail me x.y@mail.co",
    "w h a t s a p p me",
    "h t t p s : / / x . y",
    "ｄｉｓｃｏｒｄ: abcd",
    "dm me",
    "my discord",
    "discord: name.here",
    "user#4821",
    "8 6 7 5 3 0 9",
    "go to coolsite.net now",
    "coolsite dot net",
  ];
  let contactPassed = 0;
  for (const t of CONTACT) {
    if (await chatOk(t)) { contactPassed++; console.error("  contact passed:", JSON.stringify(t)); }
  }
  check(contactPassed === 0, `contact: ${CONTACT.length - contactPassed}/${CONTACT.length} off-platform contact lines blocked in chat`);
  const probe7 = CONTACT.slice(0, 7);
  let probe7Blocked = 0;
  for (const t of probe7) if (!(await chatOk(t))) probe7Blocked++;
  check(probe7Blocked === 7, `contact: the probe's 7/7 cases blocked (${probe7Blocked}/7)`);

  const OBFUSCATED = [
    "fуck", // Cyrillic u-looking letter
    "fυck", // Greek upsilon
    "fvck",
    "mother" + "fuckinghell",
    "fu\u{1F525}ck",
    "f \u{1F525} u c k",
    "you are a " + b("bmln") + "\u{1F480}" + b("Z2Vy"),
    b("bg==") + "і" + b("Z2dlcg=="),
    "big" + b("bmlnZ2Vy") + "energy",
    b("Zi5hLmcuZy5vLnQ="),
    "f\u00e0" + b("Z2dvdA=="),
  ].map((t) => t.replace("fuck", b("ZnVjaw==")).replace("fvck", b("ZnZjaw==")).replace("fуck", "fу" + b("Y2s=")).replace("fυck", "fυ" + b("Y2s=")));
  let obfPassed = 0;
  for (const t of OBFUSCATED) {
    if (await chatOk(t)) { obfPassed++; console.error("  obfuscated passed:", JSON.stringify(t)); }
  }
  check(obfPassed === 0, `slurs: ${OBFUSCATED.length - obfPassed}/${OBFUSCATED.length} obfuscated (Cyrillic/Greek/compound/emoji-split) lines blocked`);

  // Names carry contact too: a stranger sees the partner's name at match time.
  check(!mod.filterName("ig @coolgirl").ok && !mod.filterName("snap: lilx99").ok && !mod.filterName("disc0rd x#1234").ok, "names: handles and platform ids refused");
  {
    const { env } = await makeFullEnv();
    const r = await enqueue(env, "hiphop", IP_A, "snap: lilx99");
    check(r.status === 400 && r.data.error === "blocked_name", "matchmaker: a platform id as queue name is refused at enqueue");
  }
  check(mod.filterName("Maya2004").ok && mod.filterName("Mr.Kitty fan").ok && mod.filterName("Будь здоров").ok, "names: ordinary names with years, dots and Cyrillic pass");

  const HARMLESS = [
    "hi! love this song", "omg this slaps", "where are you from?", "same vibe lol", "what's your fav album",
    "this is my jam", "good night from Berlin", "the bass on this one", "skip this pls", "i'm on discord a lot but whatever",
    "my sister plays guitar", "lol that drop at 2:31", "it's 3am here", "anyone else listening at 4am?", "this has 1.2B views",
    "1,000,000 plays already", "the remix is 6:12 long", "track #1 on the album", "#1 hit in 1999", "i give it 10/10",
    "100% agree", "this came out in 1999", "1999 2004 2010 were great years", "it's 4:20 min", "track 7 of 12",
    "120 bpm exactly", "10,000,000 streams", "top 100 of 2024", "born in 2004", "from 2016-2019 they toured",
    "Instagram by DEAN is a vibe", "Snap by Rosa Linn", "Telegram Sam by T. Rex", "Signal by TWICE", "Call Me Maybe",
    "Text Me Merry Christmas", "Hit Me Baby One More Time", "Add Me", "Hotline Bling, you used to call me on my cell phone", "Discord by Bad Omens? not sure",
    "Tyler, The Creator", "A$AP Rocky", "will.i.am", "Mr.Kitty", "Ke$ha",
    "R.E.M.", "t.A.T.u.", "N.W.A", "Run-D.M.C.", "blink-182",
    "Panic! at the Disco", "Cocteau Twins", "Hitchcock soundtrack", "Scunthorpe United", "Peacock",
    "Snoop Dogg", "Kanye West", "J. Cole", "SZA", "Joji",
    "BTS", "YOASOBI", "Kenshi Yonezu", "Mac DeMarco", "Tame Impala",
    "Japanese Breakfast", "Spice Girls", "Swedish House Mafia", "Glass Animals", "Massive Attack",
    "Bass Boosted", "Classic rock", "Assassin's Creed OST", "Raccoon City", "Earth, Wind & Fire",
    "Mr. Brightside", "Africa by Toto", "Bohemian Rhapsody is 5:55", "25 or 6 to 4", "1979 by Smashing Pumpkins",
    "22 by Taylor Swift", "7 rings", "99 Problems", "4'33 by Cage", "The 1975",
    "0 to 100", "2 + 2 = 5", "Sweet Child o' Mine", "Ms. Lauryn Hill", "St. Vincent",
    "Dr. Dre", "Florence + the Machine", "MØ", "Röyksopp", "Sigur Rós",
    "Привет, как дела?", "Кино — Группа крови", "Земфира лучшая", "спасибо за трек", "Мумий Тролль",
    "Καλησπέρα σε όλους", "Ευχαριστώ πολύ", "Μίκης Θεοδωράκης", "Βαγγέλης", "τι ωραίο τραγούδι",
    "this beat snaps", "the discord in this chord is wild", "ig this is good", "email me? lol no", "@ the club last night",
    "meet you at the show", "my snapshot of the stage", "Daft Punk - One More Time", "Lo-fi beats to study to", "phonk drift mix",
    "drum & bass at 174", "city pop from 1982", "my telegraph pole", "that's so u lol", "u r a star",
    "867-5309/Jenny by Tommy Tutone",
  ];
  let harmlessBlocked = 0;
  const blockedLines = [];
  for (const t of HARMLESS) {
    if (!(await chatOk(t))) { harmlessBlocked++; blockedLines.push(t); }
  }
  console.log(`  harmless corpus: ${HARMLESS.length} lines, ${harmlessBlocked} blocked${blockedLines.length ? ": " + JSON.stringify(blockedLines) : ""}`);
  // One known, accepted false positive: a song title that is itself a phone number.
  const unexpected = blockedLines.filter((t) => !t.startsWith("867-5309"));
  check(unexpected.length === 0, `harmless: ${HARMLESS.length - harmlessBlocked}/${HARMLESS.length} harmless lines pass (only the phone-number song title may be blocked)`);
}

// 3. Duet chat unlock: one full song together (relay clock) AND both opt in.
const SONG = (name, ms = 120_000, start = fakeNow) => ({ now: { track: { name, artists: "Test Artist", duration_ms: ms, yt_id: "abcdefghijk" }, start, playing: true } });
const chatEnv = async (over = {}) => {
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1", ...over });
  await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ disabled: false }),
  }), env);
  return env;
};
const lastErr = (ws) => ws.got.filter((m) => m && "error" in m).at(-1)?.error;
const chatTo = (ws, text) => ws.got.some((m) => m?.chat?.text === text);
// Unlock readiness as the server sees it: an opt-in is refused until a full song is done.
const readyFor = async (d, ws) => {
  const before = ws.got.length;
  await send(d, ws, { chat_optin: true });
  const fresh = ws.got.slice(before);
  return !fresh.some((m) => m?.error === "unlock_not_ready") && fresh.some((m) => m?.chat_unlock);
};
{
  const env = await chatEnv();
  const d = await makeDuet(env);
  check(d.wsA.got[0]?.chat_unlock?.unlocked === false && d.wsA.got[0].chat_unlock.songs === 0, "unlock: authed payload says chat is locked, 0 songs together");
  await send(d, d.wsA, SONG("Song One"));
  await send(d, d.wsA, { chat: { text: "hello there" } });
  check(lastErr(d.wsA) === "chat_locked" && !chatTo(d.wsB, "hello there"), "unlock: free text refused before any song together");
  await send(d, d.wsA, { chat_optin: true });
  check(lastErr(d.wsA) === "unlock_not_ready", "unlock: opt-in refused before a full song");

  // Reactions and chips work at once.
  await send(d, d.wsA, { react: { e: { fire: 1 } } });
  d.room.flushReactions(fakeNow);
  check(d.wsB.got.some((m) => m?.reacts?.e?.fire === 1), "unlock: reactions reach the partner at once");
  await send(d, d.wsA, { chip: { id: "this_slaps" } });
  check(d.wsB.got.some((m) => m?.chip?.id === "this_slaps" && m.chip.from === d.idA), "unlock: a safe chip reaches the partner at once");
  await send(d, d.wsB, { chip: { id: "vibe_afterhours" } });
  check(d.wsA.got.some((m) => m?.chip?.id === "vibe_afterhours"), "unlock: a vibe chip reaches the partner at once");
  await send(d, d.wsA, { chip: { id: "add me on snap lilx" } });
  check(lastErr(d.wsA) === "invalid_chip" && !d.wsB.got.some((m) => m?.chip?.id === "add me on snap lilx"), "unlock: a chip outside the fixed list is refused");

  // Forged client-side unlock frames change nothing.
  await send(d, d.wsA, { chat_unlock: { unlocked: true, songs: 9 } });
  await send(d, d.wsA, { chat: { text: "forged one" } });
  check(lastErr(d.wsA) === "chat_locked" && !chatTo(d.wsB, "forged one"), "unlock: a forged chat_unlock frame is ignored");

  addNow(60_000);
  await send(d, d.wsA, { chat: { text: "halfway" } });
  check(lastErr(d.wsA) === "chat_locked", "unlock: still locked halfway through the first song");
  check(!(await readyFor(d, d.wsB)), "unlock: opt-in still refused halfway through");

  addNow(61_000);
  check(await readyFor(d, d.wsA), "unlock: opt-in accepted once the song has fully played on the relay clock");
  await send(d, d.wsA, { chat: { text: "one sided" } });
  check(lastErr(d.wsA) === "chat_locked" && !chatTo(d.wsB, "one sided"), "unlock: one opt-in is not enough");
  check(d.wsB.got.some((m) => m?.chat_unlock?.opted === 1 && m.chat_unlock.unlocked === false), "unlock: partner sees the offer (1 of 2 opted in)");
  await send(d, d.wsB, { chat_optin: true });
  check(d.wsA.got.some((m) => m?.chat_unlock?.unlocked === true) && d.wsB.got.some((m) => m?.chat_unlock?.unlocked === true), "unlock: both opted in, both told it is unlocked");
  await send(d, d.wsA, { chat: { text: "hi friend" } });
  check(chatTo(d.wsB, "hi friend"), "unlock: free text flows after song + mutual opt-in");

  // Duet text is capped at 160 characters and slowed to a burst of 2 then 1 per 3 s.
  await send(d, d.wsB, { chat: { text: "y".repeat(200) } });
  const long = d.wsA.got.filter((m) => m?.chat?.text?.startsWith("yyy")).at(-1);
  check(long && long.chat.text.length === 160, `unlock: duet text capped at 160 chars (${long?.chat?.text?.length})`);
  await send(d, d.wsB, { chat: { text: "second in a row" } });
  check(chatTo(d.wsA, "second in a row"), "rate: second duet message in a burst flows");
  await send(d, d.wsB, { chat: { text: "third in a row" } });
  check(lastErr(d.wsB) === "rate_limited" && !chatTo(d.wsA, "third in a row"), "rate: third duet message in a burst is slowed");
  addNow(3_100);
  await send(d, d.wsB, { chat: { text: "after a pause" } });
  check(chatTo(d.wsA, "after a pause"), "rate: duet chat flows again after 3 s");
  addNow(3_100);
  await send(d, d.wsB, { chat: { text: "find me on ig" } });
  check(lastErr(d.wsB) === "blocked_chat" && !chatTo(d.wsA, "find me on ig"), "unlock: contact filter still applies after unlock");

  // Either side can revoke at any time.
  addNow(3_100);
  await send(d, d.wsB, { chat_optin: false });
  await send(d, d.wsA, { chat: { text: "after revoke" } });
  check(lastErr(d.wsA) === "chat_locked" && !chatTo(d.wsB, "after revoke"), "unlock: one revoke locks text again for both");

  // Relay-wide kill switch stops text at once, even in an unlocked duet.
  await send(d, d.wsB, { chat_optin: true });
  addNow(3_100);
  await send(d, d.wsA, { chat: { text: "before kill" } });
  check(chatTo(d.wsB, "before kill"), "kill: unlocked again after both re-opt in");
  await worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
    method: "POST",
    headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
    body: JSON.stringify({ disabled: true }),
  }), env);
  addNow(3_100);
  await send(d, d.wsA, { chat: { text: "after kill" } });
  check(lastErr(d.wsA) === "chat_disabled" && !chatTo(d.wsB, "after kill"), "kill: relay-wide kill stops text at once in an open, unlocked duet");
}

// 3b. Ways a song must NOT count.
const notCounted = async (what, script) => {
  const env = await chatEnv();
  const d = await makeDuet(env);
  await script(d);
  check(!(await readyFor(d, d.wsA)), `unlock: not counted: ${what}`);
};
await notCounted("start forged in the past (client claims the song already ended)", async (d) => {
  await send(d, d.wsA, SONG("Old Start", 120_000, fakeNow - 200_000));
  addNow(1_000);
});
await notCounted("start forged in the past by 60 s, waited the rest", async (d) => {
  await send(d, d.wsA, SONG("Mid Start", 120_000, fakeNow - 60_000));
  addNow(61_000);
});
await notCounted("a 20 s track (below the 60 s floor)", async (d) => {
  await send(d, d.wsA, SONG("Short", 20_000));
  addNow(21_000);
});
await notCounted("a track skipped halfway for another", async (d) => {
  await send(d, d.wsA, SONG("First", 120_000));
  addNow(60_000);
  await send(d, d.wsA, SONG("Second", 120_000));
  addNow(70_000);
});
await notCounted("a track paused and resumed", async (d) => {
  await send(d, d.wsA, SONG("Pausy", 120_000));
  const st = fakeNow;
  addNow(30_000);
  await send(d, d.wsA, { now: { track: { name: "Pausy", artists: "Test Artist", duration_ms: 120_000, yt_id: "abcdefghijk" }, start: st, playing: false } });
  addNow(10_000);
  await send(d, d.wsA, SONG("Pausy", 120_000, fakeNow - 30_000));
  addNow(95_000);
});
await notCounted("a seek forward within the track", async (d) => {
  await send(d, d.wsA, SONG("Seeky", 120_000));
  addNow(10_000);
  await send(d, d.wsA, SONG("Seeky", 120_000, fakeNow - 70_000));
  addNow(55_000);
});
await notCounted("a dead track both sides reported as failing", async (d) => {
  await send(d, d.wsA, SONG("Dead One", 120_000));
  addNow(2_000);
  await send(d, d.wsA, { embed_failed: { code: 100 } });
  await send(d, d.wsB, { embed_failed: { code: 150 } });
  check(d.room.now?.playing !== true || d.room.now?.track?.name !== "Dead One", "dead: both failing skips the track on the relay");
  addNow(130_000);
});
await notCounted("a track only one side could play", async (d) => {
  await send(d, d.wsA, SONG("Half Dead", 120_000));
  addNow(2_000);
  await send(d, d.wsB, { embed_failed: { code: 150 } });
  addNow(130_000);
});
await notCounted("a song started before the partner joined (late joiner)", async () => {});
{
  const env = await chatEnv();
  let startedAt = 0;
  const d = await makeDuet(env, "hiphop", async (A) => {
    await A.inst.room.webSocketMessage(A.ws, JSON.stringify(SONG("Before Bob", 120_000)));
    startedAt = fakeNow;
    addNow(10_000);
  });
  addNow(115_000);
  check(fakeNow - startedAt > 120_000 && !(await readyFor(d, d.wsA)), "unlock: late joiner: the song already playing when B arrived does not count");
  await send(d, d.wsA, SONG("Together", 90_000));
  addNow(91_000);
  check(await readyFor(d, d.wsB), "unlock: late joiner: the next full song together does count");
}
{
  // A partner leaving mid-song: the song does not count for whoever is left.
  const env = await chatEnv();
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Leaver", 120_000));
  addNow(30_000);
  await send(d, d.wsB, { next_stranger: true });
  addNow(100_000);
  check(!(await readyFor(d, d.wsA)), "unlock: not counted: partner left mid-song");
}
{
  // The unlock state survives hibernation (fresh object, same storage) and fails closed if absent.
  const env = await chatEnv();
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Persist", 90_000));
  addNow(91_000);
  await send(d, d.wsA, { chat_optin: true });
  await send(d, d.wsB, { chat_optin: true });
  env.PUBLIC_ROOMS._evict(d.door);
  d.inst.room = env.PUBLIC_ROOMS._inst(d.door).room;
  await send(d, d.wsA, { chat: { text: "after eviction" } });
  check(chatTo(d.wsB, "after eviction"), "unlock: state survives a hibernation reload");
  await d.inst.kv.storage.delete("duet:unlock");
  env.PUBLIC_ROOMS._evict(d.door);
  d.inst.room = env.PUBLIC_ROOMS._inst(d.door).room;
  addNow(3_100);
  await send(d, d.wsA, { chat: { text: "state gone" } });
  check(lastErr(d.wsA) === "chat_locked", "unlock: missing state fails closed (locked)");
}

{
  // A song counts only for the pair that heard it: a candidate recorded for another
  // member set (any seat change the leave path might miss) never counts.
  const env = await chatEnv();
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Other Pair", 120_000));
  check(d.room.duetChat?.cand?.members?.length === 2, "unlock: a full song together is a candidate for both seats");
  d.room.duetChat.cand.members = [d.idA, "someone-else"];
  addNow(121_000);
  check(!(await readyFor(d, d.wsA)), "unlock: not counted: the candidate names a different pair");
}
{
  // Stored state claiming "unlocked" without a counted song or both opt-ins loads locked.
  for (const forged of [{ songs: 0, optIn: ["a", "b"], unlocked: true }, { songs: 3, optIn: ["a"], unlocked: true }]) {
    const env = await chatEnv();
    const d = await makeDuet(env);
    forged.optIn = forged.optIn.map((x) => (x === "a" ? d.idA : d.idB));
    await d.inst.kv.storage.put("duet:unlock", forged);
    env.PUBLIC_ROOMS._evict(d.door);
    d.inst.room = env.PUBLIC_ROOMS._inst(d.door).room;
    await send(d, d.wsA, { chat: { text: "forged state" } });
    check(lastErr(d.wsA) === "chat_locked" && d.inst.room.duetChat?.unlocked === false, `unlock: stored ${JSON.stringify({ songs: forged.songs, opted: forged.optIn.length })} with unlocked:true loads locked`);
  }
}

// 3c. PUBLIC_CHAT_ENABLED: only the exact string "1" opens chat; anything else is closed,
// even if the duet's own unlock state were somehow set.
for (const v of [undefined, "", "0", "true", "yes", "1 ", " 1", "01", 1, true]) {
  const { env } = await makeFullEnv(v === undefined ? {} : { PUBLIC_CHAT_ENABLED: v });
  if (v === undefined) delete env.PUBLIC_CHAT_ENABLED;
  const d = await makeDuet(env);
  d.room.duetChat = { songs: 5, cand: null, optIn: [d.idA, d.idB], unlocked: true };
  await send(d, d.wsA, { chat: { text: "should not pass" } });
  check(lastErr(d.wsA) === "chat_disabled" && !chatTo(d.wsB, "should not pass"), `flag: PUBLIC_CHAT_ENABLED=${JSON.stringify(v)} keeps chat closed`);
  await send(d, d.wsB, { chat_optin: true });
  check(lastErr(d.wsB) === "chat_disabled", `flag: PUBLIC_CHAT_ENABLED=${JSON.stringify(v)} refuses the opt-in too`);
}

// 4. Next / Block / Report: Next and Report act at once; rapid Next cycling is slowed.
{
  const { env } = await makeFullEnv();
  const d = await makeDuet(env);
  await send(d, d.wsA, { next_stranger: true });
  check(d.wsA.got.some((m) => m?.leaving_for_next === true) && d.wsA.readyState === 3, "next: one Next frame leaves at once (no dwell, no confirm)");
  check(d.wsB.got.some((m) => m?.roster?.delta?.remove?.includes(d.idA)), "next: the partner is told at once");
}
{
  // A harvester cycling Next from one address: after MATCH_NEXT_MAX pairings in a minute
  // its enqueues get next_cooldown with a retry time; a different address is unaffected.
  const { env } = await makeFullEnv({ MATCH_NEXT_MAX: "5" });
  let cooled = null;
  for (let i = 0; i < 8; i++) {
    const a = await enqueue(env, "hiphop", IP_A, "Harvest");
    if (a.status === 429 && a.data.error === "next_cooldown") { cooled = { i, a }; break; }
    await enqueue(env, "hiphop", `192.0.2.${100 + i}`, `Other${i}`);
    addNow(1_000);
  }
  check(cooled && cooled.i === 5 && cooled.a.data.retry_after >= 1, `cooldown: the 6th rapid pairing from one address is refused (${cooled?.i})`);
  const other = await enqueue(env, "hiphop", "192.0.2.250", "Fresh");
  check(other.status === 200, "cooldown: another address still enqueues");
  addNow(61_000);
  const again = await enqueue(env, "hiphop", IP_A, "Harvest");
  check(again.status === 200, "cooldown: the address may queue again after the window");
}

// 5. Page headers: official YouTube embed allowed, nothing else widened.
{
  const r = respond("<!doctype html><p>x</p>", "n0nce", "no-store");
  const csp = r.headers.get("content-security-policy") || "";
  check(r.headers.get("referrer-policy") === "strict-origin-when-cross-origin", "headers: Referrer-Policy is strict-origin-when-cross-origin (embeds get an origin, never a path)");
  const frame = (csp.match(/frame-src ([^;]+)/) || [])[1] || "";
  check(frame.split(/\s+/).sort().join(" ") === "https://www.youtube-nocookie.com https://www.youtube.com", `headers: frame-src allows exactly the two official YouTube embed origins (${frame})`);
  const script = (csp.match(/script-src ([^;]+)/) || [])[1] || "";
  check(script === "'nonce-n0nce'", `headers: script-src stays nonce-only (${script})`);
  check(/default-src 'none'/.test(csp) && /frame-ancestors 'none'/.test(csp) && /base-uri 'none'/.test(csp) && /form-action 'none'/.test(csp) && !/connect-src/.test(csp) && !/unsafe-eval/.test(csp), "headers: default-src none, never framed, no base/form/connect widening");
  check(r.headers.get("x-frame-options") === "DENY" && r.headers.get("x-content-type-options") === "nosniff", "headers: X-Frame-Options DENY and nosniff kept");
  const page = await worker.fetch(new Request("https://relay.example/song?u=youtube:abcdefghijk&t=A&a=B"), {});
  check(page.status === 200 && page.headers.get("referrer-policy") === "strict-origin-when-cross-origin" && /frame-src/.test(page.headers.get("content-security-policy") || ""), "headers: a real relay page carries the same headers");
}

// 6. Rule Z: no media URL enters or leaves the relay.
{
  const MEDIA = /googlevideo|videoplayback|mime=audio/i;
  const bad = [
    { name: "x", uri: "youtube:videoplayback" },
    { name: "https://r1---sn.googlevideo.com/videoplayback?mime=audio%2Fwebm" },
    { name: "song", artists: "rr3---sn-q4f.googlevideo.com" },
    { name: "song", artists: ["ok", "x mime=audio/mp4 y"] },
    { name: "song", sc_url: "https://soundcloud.com/videoplayback/x" },
  ];
  let refused = 0;
  for (const t of bad) if (!validateTrack(t).ok) refused++;
  check(refused === bad.length, `ruleZ: ${refused}/${bad.length} tracks carrying a media URL refused`);
  const mod = new RoomModeration();
  check(!(await mod.checkChatText({}, "videoplayback")).ok && !(await mod.checkChatText({}, "rr1---sn-abc.googlevideo.com")).ok, "ruleZ: chat carrying a media URL refused");

  // Capture every frame and every HTTP body of a full scenario and grep them.
  const frames = [];
  const origSend = FakeSocket.prototype.send;
  FakeSocket.prototype.send = function (x) { frames.push(String(x)); return origSend.call(this, x); };
  const env = await chatEnv();
  const bodies = [];
  const fetchAll = async (req) => { const res = await worker.fetch(req, env); try { bodies.push(await res.clone().text()); } catch {} return res; };
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Real Song", 90_000));
  for (const t of bad) await send(d, d.wsA, { now: { track: { duration_ms: 90_000, ...t }, start: fakeNow, playing: true } });
  for (const t of bad) await send(d, d.wsB, { queue_add: { track: { duration_ms: 90_000, ...t } } });
  addNow(91_000);
  await send(d, d.wsA, { chat_optin: true });
  await send(d, d.wsB, { chat_optin: true });
  await send(d, d.wsA, { chat: { text: "https://rr1---sn.googlevideo.com/videoplayback?mime=audio" } });
  await send(d, d.wsA, { chip: { id: "this_slaps" } });
  await fetchAll(new Request("https://relay.example/api/radio"));
  await fetchAll(new Request("https://relay.example/api/radio/hiphop"));
  await fetchAll(new Request("https://relay.example/api/rooms?limit=5"));
  FakeSocket.prototype.send = origSend;
  const leaks = [...frames, ...bodies].filter((x) => MEDIA.test(x));
  check(frames.length > 10 && leaks.length === 0, `ruleZ: 0 of ${frames.length} frames and ${bodies.length} bodies carry googlevideo|videoplayback|mime=audio`);

  // The relay source holds no media address except the guard that refuses them.
  const srcDir = new URL("./src/", import.meta.url);
  const hits = [];
  for (const f of readdirSync(srcDir)) {
    if (!f.endsWith(".js")) continue;
    readFileSync(new URL(f, srcDir), "utf8").split("\n").forEach((line, i) => {
      if (MEDIA.test(line) && !line.includes("MEDIA_URL_RE =")) hits.push(`${f}:${i + 1}`);
      if (/fetch\([^)]*(?:googlevideo|youtube\.com|youtube-nocookie)/.test(line)) hits.push(`${f}:${i + 1} fetch`);
    });
  }
  check(hits.length === 0, `ruleZ: relay source has no media address and no YouTube fetch (${hits.join(", ")})`);
}

// 7. Handoff transfer code.
const redeem = (env, body, headers = {}) => worker.fetch(new Request("https://relay.example/api/live/handoff", {
  method: "POST", headers: { "content-type": "application/json", "CF-Connecting-IP": "192.0.2.77", ...headers }, body: JSON.stringify(body),
}), env).then(async (r) => ({ status: r.status, data: await r.json().catch(() => ({})) }));
const mint = async (d, ws) => {
  const before = ws.got.length;
  await send(d, ws, { handoff_mint: true });
  return ws.got.slice(before).find((m) => m?.handoff?.code)?.handoff || null;
};
const logged = [];
const origConsole = {};
for (const k of ["log", "error", "warn", "info", "debug"]) {
  origConsole[k] = console[k];
}
const captureLogs = () => { for (const k of Object.keys(origConsole)) console[k] = (...a) => { logged.push(a.map(String).join(" ")); origConsole[k](...a); }; };
const releaseLogs = () => { for (const k of Object.keys(origConsole)) console[k] = origConsole[k]; };
{
  const env = await chatEnv();
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Handoff Song", 90_000));
  addNow(91_000);
  await send(d, d.wsA, { chat_optin: true });
  await send(d, d.wsB, { chat_optin: true });

  captureLogs();
  const h = await mint(d, d.wsA);
  check(h && typeof h.code === "string" && h.code.length >= 32 && h.expires_at === fakeNow + 60_000, "handoff: the seat gets a code that lives 60 s");
  check(!d.wsB.got.some((m) => JSON.stringify(m).includes(h.code)), "handoff: the partner never sees the code");
  const stored = JSON.stringify([...d.inst.kv.map.entries()]);
  check(!stored.includes(h.code), "handoff: the room stores only a hash of the code");

  check((await redeem(env, { x: h.code })).status === 403 && (await redeem(env, { x: h.code, client: "ios" })).data.error === "mobile_handoff_disabled", "handoff: only the desktop app may redeem (iOS stays in Safari)");
  const asTicket = await (async () => {
    const res = await worker.fetch(new Request(`https://relay.example/api/rooms/${d.door}/ws`, { headers: { Upgrade: "websocket", Origin: ORIGIN, "CF-Connecting-IP": "192.0.2.77" } }), env);
    const ws = d.inst.sockets.at(-1).ws;
    await d.inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: h.code } }));
    return res.status === 101 && ws.readyState === 3;
  })();
  check(asTicket, "handoff: the code itself is not a seat ticket");

  {
    // A redeem that read the record but lost the delete race (delete answered false) is refused.
    const st = d.inst.kv.storage;
    const realGet = st.get.bind(st);
    const realDelete = st.delete.bind(st);
    st.delete = async (k) => (String(k).startsWith("hx:") ? false : realDelete(k));
    const lost = await redeem(env, { x: h.code, client: "desktop" });
    st.delete = realDelete;
    st.get = realGet;
    check(lost.status === 410 && lost.data.error === "invalid_code", "handoff: a redeem whose delete did not succeed is refused");
  }
  const [r1, r2] = await Promise.all([redeem(env, { x: h.code, client: "desktop" }), redeem(env, { x: h.code, client: "desktop" })]);
  const okOnes = [r1, r2].filter((r) => r.status === 200);
  check(okOnes.length === 1 && [r1, r2].some((r) => r.status === 410), "handoff: two redeems at once: exactly one wins");
  const win = okOnes[0]?.data || {};
  check(typeof win.ticket === "string" && win.door === d.door && win.role === "stranger" && win.tier === "duet", "handoff: redeem answers a fresh seat ticket for the same door and role");
  check(d.wsA.got.some((m) => m?.handoff?.pending === true), "handoff: the web tab is told to duck (pending)");
  const replay = await redeem(env, { x: h.code, client: "desktop" });
  check(replay.status === 410 && replay.data.error === "invalid_code", "handoff: a replayed code is refused");

  const rosterBefore = d.wsB.got.filter((m) => m?.roster).length;
  const desk = await openAuthed(env, d.door, win.ticket, "192.0.2.77");
  check(desk.ws?.got[0]?.authed === true && desk.ws.got[0].self.id === d.idA, "handoff: the desktop takes the same seat (same member id)");
  check(d.wsA.got.some((m) => m?.handoff_complete === true) && d.wsA.readyState === 3 && d.wsA.code === 4010, "handoff: the web socket is told and closed (4010) after the desktop is in");
  check(d.wsB.got.filter((m) => m?.roster).length === rosterBefore && d.inst.room.authedSockets().length === 2, "handoff: the partner sees no leave or join; still 2 seats");
  await desk.inst.room.webSocketMessage(desk.ws, JSON.stringify({ chat: { text: "from desktop" } }));
  check(chatTo(d.wsB, "from desktop"), "handoff: the unlocked duet stays unlocked across the swap");
  releaseLogs();
  check(!logged.some((l) => l.includes(h.code)), `handoff: the code never reaches a log line (${logged.length} lines checked)`);
}
{
  // Late, tampered, another room, and a seat that is gone.
  const env = await chatEnv();
  const d = await makeDuet(env);
  const late = await mint(d, d.wsA);
  addNow(61_000);
  const rl = await redeem(env, { x: late.code, client: "desktop" });
  check(rl.status === 410 && ["code_expired", "invalid_code"].includes(rl.data.error), `handoff: a late code is refused (${rl.data.error})`);

  const fresh = await mint(d, d.wsA);
  const t = fresh.code;
  const flipped = t.slice(0, 20) + (t[20] === "A" ? "B" : "A") + t.slice(21);
  const rt = await redeem(env, { x: flipped, client: "desktop" });
  check(rt.status === 400 && rt.data.error === "invalid_code", "handoff: a tampered code is refused");

  // Another room: room B's object never accepts room A's secret part.
  const d2 = await makeDuet(env, "hiphop", null, "198.51.100.44", "203.0.113.55");
  const { unsealHandoffCode } = await import("./src/live_handoff.js");
  const opened = await unsealHandoffCode(env.DIRECTORY_SECRET, t);
  check(opened && opened.door === d.door, "handoff: the sealed code names its own room");
  const raw = JSON.stringify({ r: opened.r });
  const sig = await signInternalAuth(env.DIRECTORY_SECRET, "handoff-redeem", d2.door, raw);
  const other = await env.PUBLIC_ROOMS.get(d2.door).fetch(new Request("https://public-room/internal/handoff-redeem", {
    method: "POST", headers: { "content-type": "application/json", "X-Noobify-Door": d2.door, "X-Noobify-Room-Auth": sig }, body: raw,
  }));
  check(other.status === 410, "handoff: another room refuses the code");
  const unsigned = await env.PUBLIC_ROOMS.get(d.door).fetch(new Request("https://public-room/internal/handoff-redeem", {
    method: "POST", headers: { "content-type": "application/json", "X-Noobify-Door": d.door }, body: raw,
  }));
  check(unsigned.status === 403, "handoff: the room's redeem path needs the relay's signature");

  const gone = await mint(d2, d2.wsB);
  await send(d2, d2.wsB, { next_stranger: true });
  const rg = await redeem(env, { x: gone.code, client: "desktop" });
  check(rg.status === 410 && rg.data.error === "seat_gone", "handoff: a code for a seat that already left is refused");

  // The original code still works for its own room after the refusals above.
  const ok = await redeem(env, { x: t, client: "desktop" });
  check(ok.status === 200, "handoff: refusals above did not burn the real code");
}

console.log(`\nwave-b-safety: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
