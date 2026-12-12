// Wave B review fixes (in-process harness, fake clock):
// B2 contact smuggling through party/room titles, host names and text-only tracks;
// B3 filter families (look-alikes, in-word punctuation, spaced dots, short platform names,
//    spaced/comma phones) plus the rolling check over one seat's recent duet messages, and
//    an honest harmless corpus;
// B4 a duet report writes a lasting mutual block (all vibes, after a restart, without a
//    match receipt) before the duet ends, and still keeps the pair apart in this process
//    when the write fails;
// B5 opting in to chat checks the kill switch and fails closed;
// and the small ones: track key with the playable id, no unlock without one, the desktop
// seat's own address, skip pruning before the cap and the skip itself, warm overflow
// rooms taking over the radio clock, media addresses refused in matchmaker names.
//   node relay/test-wave-b-review.mjs

import { makeFullEnv, TEST_OWNER_SECRET, TEST_DIR_SECRET } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import * as moderation from "./src/moderation.js";
import { validateTrack, validateNow } from "./src/public_room.js";
import { signInternalAuth } from "./src/auth_utils.js";
// Optional imports, so this file also runs (and fails check by check) on the commit before.
const { RoomModeration, containsContactPivot, containsSlur, containsBlockedWord } = moderation;
const containsSplitContact = moderation.containsSplitContact || (() => false);
const _resetProcessPairBlocks = (await import("./src/pair_blocks.js").catch(() => ({})))._resetProcessPairBlocks || (() => {});
import * as clock from "./src/radio_clock.js";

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
async function leave(env, vibe, queue_token, epoch, ip) {
  await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/leave`, {
    method: "POST", headers: HEADERS(ip), body: JSON.stringify({ queue_token, epoch }),
  }), env);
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
async function makeDuet(env, vibe = "hiphop", ipA = IP_A, ipB = IP_B) {
  const a = await enqueue(env, vibe, ipA, "Alice");
  const b = await enqueue(env, vibe, ipB, "Bob");
  if (b.data.status !== "matched") return null;
  const aPoll = await matchStatus(env, vibe, a.data.queue_token, a.data.epoch, ipA);
  const door = b.data.door;
  const A = await openAuthed(env, door, aPoll.data.ticket, ipA);
  const B = await openAuthed(env, door, b.data.ticket, ipB);
  return { door, inst: A.inst, get room() { return A.inst.room; }, wsA: A.ws, wsB: B.ws, idA: A.ws.got[0]?.self?.id, idB: B.ws.got[0]?.self?.id };
}
// Would these two addresses be matched right now in `vibe`? Leaves the queue clean.
async function wouldMatch(env, vibe, ipA = IP_A, ipB = IP_B) {
  const a = await enqueue(env, vibe, ipA, "Alice");
  const b = await enqueue(env, vibe, ipB, "Bob");
  const matched = b.data.status === "matched";
  if (!matched) {
    await leave(env, vibe, a.data.queue_token, a.data.epoch, ipA);
    await leave(env, vibe, b.data.queue_token, b.data.epoch, ipB);
  }
  return matched;
}
const send = (d, ws, msg) => d.room.webSocketMessage(ws, JSON.stringify(msg));
const lastErr = (ws) => ws.got.filter((m) => m && "error" in m).at(-1)?.error;
const chatTo = (ws, text) => ws.got.some((m) => m?.chat?.text === text);
const SONG = (name, ms = 120_000, start = fakeNow, yt = "abcdefghijk") => ({ now: { track: { name, artists: "Test Artist", duration_ms: ms, yt_id: yt }, start, playing: true } });
const chatEnv = async (over = {}) => {
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1", ...over });
  await setKill(env, false);
  return env;
};
const setKill = (env, disabled) => worker.fetch(new Request("https://relay.example/api/admin/chat-kill", {
  method: "POST",
  headers: { "content-type": "application/json", Authorization: `Bearer ${TEST_OWNER_SECRET}` },
  body: JSON.stringify({ disabled }),
}), env);
const unlockedDuet = async (env) => {
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Unlock Song", 90_000));
  addNow(91_000);
  await send(d, d.wsA, { chat_optin: true });
  await send(d, d.wsB, { chat_optin: true });
  return d;
};

// ---------- B2: contact smuggling through titles, host names and text-only tracks ----------
{
  const party = validateNow({ playing: false, party: { title: "snap: lilx99", host: { name: "ig @groomer99" } } }, fakeNow);
  check(!party.ok && party.error === "blocked_text", "B2: a party title with a handle is refused");
  const host = validateNow({ playing: false, party: { title: "Friday mix", host: { name: "ig @groomer99" } } }, fakeNow);
  check(!host.ok && host.error === "blocked_text", "B2: a party host name with a handle is refused");
  const fine = validateNow({ playing: false, party: { title: "Friday mix", host: { name: "DJ Lin" } } }, fakeNow);
  check(fine.ok && fine.now.party.title === "Friday mix", "B2: an ordinary party title and host name pass");

  const smuggle = validateTrack({ name: "add me on snap @lilx99", artists: "discord.gg/abc123", duration_ms: 120_000 });
  check(!smuggle.ok && smuggle.error === "blocked_text", "B2: a text-only track carrying contact details is refused");
  const smuggleArtist = validateTrack({ name: "Song", artists: ["discord.gg/abc123"], duration_ms: 120_000 });
  check(!smuggleArtist.ok, "B2: a text-only track with a contact in its artists is refused");
  check(validateTrack({ name: "Local Demo", artists: "Me", duration_ms: 120_000 }).ok, "B2: a harmless text-only track still passes outside duets");
  check(validateTrack({ name: "867-5309/Jenny", artists: "Tommy Tutone", duration_ms: 200_000, yt_id: "6WTdTwcmxyo" }).ok, "B2: a real song with a phone-like title and a playable id still passes");
}
{
  // Duet: party data from a client is dropped, and a track needs a playable id; works the
  // same with chat off (the party path never depended on chat).
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "0" });
  const d = await makeDuet(env);
  await send(d, d.wsA, { now: { track: { name: "Real Song", artists: "Real Artist", duration_ms: 120_000, yt_id: "abcdefghijk" }, start: fakeNow, playing: true, party: { title: "Friday mix", host: { name: "DJ Lin" } } } });
  const seen = d.wsB.got.filter((m) => m?.now).at(-1);
  check(seen && seen.now.track?.name === "Real Song" && seen.now.party === undefined && d.room.now.party === undefined, "B2: in a duet a client's party title and host name are dropped");
  await send(d, d.wsA, { now: { track: { name: "add me on snap lilx", artists: "x", duration_ms: 120_000 }, start: fakeNow, playing: true } });
  check(lastErr(d.wsA) === "blocked_text" && !d.wsB.got.some((m) => m?.now?.track?.name === "add me on snap lilx"), "B2: in a duet a text-only track with a contact is refused at second 0");
  await send(d, d.wsA, { now: { track: { name: "Plain Words", artists: "x", duration_ms: 120_000 }, start: fakeNow, playing: true } });
  check(lastErr(d.wsA) === "playable_id_required" && !d.wsB.got.some((m) => m?.now?.track?.name === "Plain Words"), "B2: in a duet a track without a playable id is refused");
}
{
  // R2-B2: in a duet the contact check runs on every track, playable id or not, on now and queue_add.
  const { env } = await makeFullEnv();
  const d = await makeDuet(env, "indie");
  const YT = "abcdefghijk";
  const seenByB = (name) => d.wsB.got.some((m) => m?.now?.track?.name === name || (Array.isArray(m?.queue) && m.queue.some((t) => t?.name === name || t?.track?.name === name)));
  await send(d, d.wsA, { now: { track: { name: "add me on snap lilx", artists: "x", duration_ms: 120_000, yt_id: YT }, start: fakeNow, playing: true } });
  check(lastErr(d.wsA) === "blocked_text" && !seenByB("add me on snap lilx"), "R2-B2: duet now with a playable id and a contact in the title is refused");
  await send(d, d.wsA, { now: { track: { name: "Fine Title", artists: ["discord.gg/abc123"], duration_ms: 120_000, yt_id: YT }, start: fakeNow, playing: true } });
  check(lastErr(d.wsA) === "blocked_text" && !seenByB("Fine Title"), "R2-B2: duet now with a playable id and a contact in the artists is refused");
  const before = d.wsA.got.length;
  await send(d, d.wsA, { queue_add: { track: { name: "Text Only Song", artists: "x", duration_ms: 120_000 } } });
  check(lastErr(d.wsA) === "playable_id_required" && d.wsA.got.length > before && !seenByB("Text Only Song") && !d.room.now?.track, "R2-B2: duet queue_add of a text-only track is refused and nothing starts");
  await send(d, d.wsA, { queue_add: { track: { name: "snap is rileybrown99", artists: "x", duration_ms: 120_000, yt_id: YT } } });
  check(lastErr(d.wsA) === "blocked_text" && !seenByB("snap is rileybrown99") && !d.room.now?.track, "R2-B2: duet queue_add with a playable id and a contact in the title is refused");
  await send(d, d.wsA, { queue_add: { track: { name: "Song", artists: ["ig @lilx99"], duration_ms: 120_000, sc_url: "https://soundcloud.com/artist/song" } } });
  check(lastErr(d.wsA) === "blocked_text" && !seenByB("Song"), "R2-B2: duet queue_add with a contact in the artists is refused");
  await send(d, d.wsA, { queue_add: { track: { name: "Real Queue Song", artists: "Real Artist", duration_ms: 120_000, yt_id: YT } } });
  check(d.room.now?.track?.name === "Real Queue Song" && seenByB("Real Queue Song"), "R2-B2: a harmless playable duet queue_add still starts");
}
{
  // Outside duets the old rule stands: a playable track keeps its title.
  check(validateTrack({ name: "Call Me Maybe 867 5309", artists: "x", duration_ms: 1000, yt_id: "abcdefghijk" }).ok, "R2-B2: outside duets a playable track's title is not contact-checked");
}
{
  // Room titles: create, config, and a host's party title in a public room.
  const { env } = await makeFullEnv();
  const create = async (title) => {
    const r = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
      method: "POST", headers: HEADERS("192.0.2.50"), body: JSON.stringify({ title, tag: "study", name: "Host", listed: true }),
    }), env);
    return { status: r.status, data: await r.json() };
  };
  const bad = await create("snap: lilx99");
  check(bad.status === 400 && bad.data.error === "blocked_text", "B2: a room title with a handle is refused at create");
  const bad2 = await create("dıscord . gg/abc123");
  check(bad2.status === 400, "B2: a room title with a spaced link is refused at create");
  const ok = await create("Late study beats");
  check(ok.status === 201, "B2: an ordinary room title is accepted");
  const raw = JSON.stringify({ title: "add me on ig lilx" });
  const sig = await signInternalAuth(TEST_DIR_SECRET, "config", ok.data.door, raw);
  await env.PUBLIC_ROOMS.get(ok.data.door).fetch(new Request("https://public-room/internal/config", {
    method: "POST", headers: { "content-type": "application/json", "X-Noobify-Door": ok.data.door, "X-Noobify-Room-Auth": sig }, body: raw,
  }));
  check(env.PUBLIC_ROOMS._inst(ok.data.door).room.title === "Late study beats", "B2: a config title with a contact does not replace the room title");
  const h = await openAuthed(env, ok.data.door, ok.data.ticket, "192.0.2.50");
  await h.inst.room.webSocketMessage(h.ws, JSON.stringify({ now: { playing: false, party: { title: "tt: lilx99" } } }));
  check(h.ws.got.filter((m) => m?.error).at(-1)?.error === "blocked_text", "B2: a host's party title with a handle is refused in a public room");
  const listed = await (await worker.fetch(new Request("https://relay.example/api/rooms?tag=study&sort=fresh"), env)).json();
  check(!(listed.rooms || []).some((r) => containsContactPivot(r.title || "")), "B2: no listed room title carries a contact");
}

// ---------- B3: the 14 review examples and their families ----------
const mod = new RoomModeration({ mode: "round-robin" });
const store = { get: async () => undefined, put: async () => {}, delete: async () => false };
const member = { id: "m1", name: "Tester" };
const blocked = async (t) => !(await mod.checkChatText(member, t, store)).ok;
{
  const REVIEW14 = [
    "dıscord: cool", "fınd me on ınsta", "nıgger", "shıt",
    "n/igger", "f*uck",
    "discord . gg/abc123",
    "myname.carrd.co", "t.co/abc",
    "snap is lilx99", "sc: lilx99", "dc: lilx99",
    "call me 867 5309", "555, 867, 5309",
  ];
  const missed = [];
  for (const t of REVIEW14) if (!(await blocked(t))) missed.push(t);
  check(missed.length === 0, `B3: all 14 review examples are blocked (${REVIEW14.length - missed.length}/14${missed.length ? ", missed: " + JSON.stringify(missed) : ""})`);
  const FAMILIES = [
    // look-alike letters
    "ınstagram: lilx", "add me on ıg", "ɴɪɢɢᴇʀ", "ꜱʜɪᴛ", "fuᴄk", "dɪscord.gg/abc", "f@gg0t", "sh1t",
    // punctuation inside a word
    "n'igger", "sh,it", "f·uck", "fu+ck", "n\\igger", "b!tch",
    // spaces around dots / domains / paths
    "discord .gg/abc", "discord. gg/abc", "mysite . co/page", "lilx . carrd . co", "t . me/lilx", "linktr . ee/lilx",
    "my page is lilx.carrd.co", "beacons.ai/lilx", "lnk.bio/lilx", "solo.to/lilx", "x.co/abc",
    // short platform names
    "tt: lilx99", "gram: lilx_99", "add me on gram", "add me on sc", "hmu on dc", "dc = lilx99", "my sc is lilx_x",
    "snap = lilx99", "insta is @lilx", "sc is lil.x", "tt is lilx2009",
    // spaced and comma numbers
    "867 5309 call me", "867,5309", "5 5 5 8 6 7 5 3 0 9", "555 867 5309", "+1 555 867 5309", "(555) 867-5309",
  ];
  const famMissed = [];
  for (const t of FAMILIES) if (!(await blocked(t))) famMissed.push(t);
  check(famMissed.length === 0, `B3: ${FAMILIES.length - famMissed.length}/${FAMILIES.length} family variants blocked${famMissed.length ? ", missed: " + JSON.stringify(famMissed) : ""}`);
}
{
  // Harmless lines: ordinary sentences and song titles, including the review's own.
  const HARMLESS = [
    "the sc opens at 5", "snap is a fun word", "snap is the best sound", "my gram is cool", "my gram made soup",
    "i love it . me too", "ok . see you", "wait . what", "that was fun . next song",
    "top 100 2024", "class of 2019", "born in 1999", "1999 2004 2010 were great years", "from 1985 to 1992",
    "we won 3-1", "won 102-98, 110-105", "final score 21 to 17", "lakers 112 celtics 108", "set 6-4 6-3",
    "3:45, 4:12, 2:58", "this song is 4:33 long", "track 7 is 3:12", "it hits at 2:41", "4'33 by cage",
    "see you at 7.30", "doors at 8.15", "room 101", "chapter 11", "level 42", "tracks 1, 2 and 3",
    "rock'n'roll forever", "and/or whatever", "this/that", "w/e lol", "it's 50/50", "don't stop", "can't wait",
    "sc is short for soundcloud right", "dc is in the usa", "tt is a car", "ig is short for instagram lol",
    "the snap at 0:58 is perfect", "add me to the playlist", "follow the beat", "find me in the chorus",
    "hit me baby one more time", "call me maybe", "call me by your name", "hotline bling", "telephone",
    "867-5309 is a classic", "jenny jenny who can i turn to", "99 problems", "21 savage", "blink-182",
    "sum 41", "matchbox 20", "maroon 5", "u2 live", "the 1975", "5 seconds of summer", "eiffel 65",
    "mr. brightside", "st. elmo's fire", "dr. dre", "p.o.d.", "n.e.r.d", "r.e.m.", "t.a.t.u.", "b.o.b",
    "m.i.a. paper planes", "a.c.e", "ac/dc", "ac/dc back in black", "guns n' roses", "earth, wind & fire",
    "crosby, stills & nash", "peter, paul and mary", "blood, sweat & tears", "simon & garfunkel",
    "this is so good", "same vibe", "omg this beat", "the bass on this", "classic", "passing through",
    "the cockpit scene", "scunthorpe united", "peacock feathers", "cocktail hour", "assassin's creed ost",
    "shiitake mushrooms", "dickens christmas", "it's 2am", "4am vibes", "24/7 lofi", "60 bpm", "128 bpm house",
    "volume at 11", "give it 5 stars", "10/10 song", "9 out of 10", "track 12 of 14", "disc 2", "side b",
    "the drop at 1:05", "v2 is better", "remix 2.0", "version 3.1", "1.5x speed", "320 kbps",
  ];
  const fp = [];
  for (const t of HARMLESS) if (await blocked(t)) fp.push(t);
  console.log(`  harmless corpus (review): ${HARMLESS.length} lines, ${fp.length} blocked: ${JSON.stringify(fp)}`);
  check(fp.length <= 2, `B3: wrongly blocked ${fp.length}/${HARMLESS.length} harmless lines (${(100 * fp.length / HARMLESS.length).toFixed(1)}%)`);
  for (const t of ["the sc opens at 5", "snap is a fun word", "top 100 2024", "won 102-98, 110-105", "3:45, 4:12, 2:58", "i love it . me too"]) {
    check(!fp.includes(t), `B3: harmless: "${t}" passes`);
  }
}
// ---------- R2-B3: the second review's families, and two sets of new lines ----------
{
  const MASKED = ["n*gger", "n*gga", "f*ggot", "r*tard", "k*ke", "ch*nk", "tr*nny", "sp*c", "n_gger", "f-ggot", "n?gger", "n#gger", "f*ck", "sh*t", "b*tch", "f*ggots", "n*ggers"];
  const VERB_HANDLE = ["add lilx99 on snap", "add lilx99 on ig", "follow lilx99 on insta", "find lilx99 on discord", "dm lilx99 on tg", "msg lilx99 on snap", "hit lilx99 up on ig", "search lilx99 on snap"];
  const IS_HANDLE = ["snap is rileybrown", "discord is coolguy", "insta is realalex", "ig is johnny", "snapchat is mikejones", "tiktok is coolkid", "telegram is realuser", "sc is johnny", "dc is johnny", "gram is lx9", "disc is k_9", "snap is l.x"];
  const PLAT_HANDLE = ["snap lilx99", "ig lilx99", "discord lilx99", "insta lilx99", "sc lilx99", "dc lilx99", "tt lilx99", "snapchat lilx99"];
  const PHONES = ["867 - 5309", "867 . 5309", "867/5309", "867_5309", "867*5309", "text me at 867 - 5309"];
  const DOMAINS = ["t dot me/lilx", "x dot com/lilx", "discord,gg/abc", "z dot gg/lilx", "q dot co/lilx"];
  const LETTERS = ["nӏgger", "ӏg: lilx", "add me on ӏnsta", "mү snap", "fӏnd me on snap"];
  for (const [label, list] of [["masked letter", MASKED], ["verb + handle + on + platform", VERB_HANDLE], ["platform is handle", IS_HANDLE], ["platform + handle", PLAT_HANDLE], ["phone with any separator", PHONES], ["one-letter / comma domain", DOMAINS], ["straight u and palochka", LETTERS]]) {
    const missed = [];
    for (const t of list) if (!(await blocked(t))) missed.push(t);
    check(missed.length === 0, `R2-B3: ${label}: ${list.length - missed.length}/${list.length} blocked${missed.length ? ", missed: " + JSON.stringify(missed) : ""}`);
  }
  check(containsSplitContact(["add", "lilx99", "on", "snap"]), "R2-B3: rolling: 'add' / 'lilx99' / 'on' / 'snap' is caught");
  check(containsSplitContact(["snap", "lilx99"]), "R2-B3: rolling: 'snap' / 'lilx99' is caught");
  // Ordinary words after a platform or between a verb and "on <platform>" stay harmless.
  const NEAR = ["snap is so good", "discord is down", "ig is short for instagram", "tt is a car", "find this on discord", "follow them on tiktok", "add it on spotify",
    "snap 4am vibes", "sc v2.0 is out", "snap is vibes", "tiktok is evil", "snap is valid", "discord is goated", "ig is mid", "dc 10pm show", "my snapchat streak died", "track 100 / 2024", "the 128 - 2048 range"];
  const nearFp = [];
  for (const t of NEAR) if (await blocked(t)) nearFp.push(t);
  check(nearFp.length === 0, `R2-B3: near misses that are harmless pass (${NEAR.length - nearFp.length}/${NEAR.length}${nearFp.length ? ", blocked: " + JSON.stringify(nearFp) : ""})`);
  const NAMES = ["FA_2", "DJ_Kat", "cool_cat", "big_tune", "sh_99", "mo-town", "ki-ki", "ana_b", "lil_kid7", "da_bomb", "ni_co"];
  const nameFp = NAMES.filter((n) => !mod.filterName(n).ok);
  check(nameFp.length === 0, `R2-B3: names with one _ or - stay usable (${NAMES.length - nameFp.length}/${NAMES.length}${nameFp.length ? ", refused: " + JSON.stringify(nameFp) : ""})`);
  check(!mod.filterName("bi_ch").ok && !mod.filterName("n_gga7").ok, "R2-B3: a name with a masked letter is refused");
  check(!containsSlur("Sp-ce Odyssey", { joinSpacedLetters: false }) && !containsBlockedWord("x-ray lo-fi hi-fi t-shirt co-op re-up") && !containsBlockedWord("who? what?! lil_x"), "R2-B3: ordinary hyphens, underscores and question marks are not read as masks");
}
{
  // New lines written for this review, not taken from it. Set 1 was written first and used to
  // find the misses (5 of 32 got through, 0 of 42 harmless blocked on its first run); set 2 was
  // written after the fixes and run once as is (1 of 31 got through, 2 of 44 harmless blocked;
  // both of those were blocked before this round too). Both sets are kept here as written.
  const CONTACT_1 = [
  "yo add jaybird_7 on snapchat", "u can find me on telegram its tomas_x", "hmu on whatsapp 0412 555 019",
  "my ig handle is sunny.vibes", "dm kitkat22 on discord later", "ping me at blue_wave on tg",
  "follow beatsbyrae on tiktok its rae_2007", "snap: mona.lisa.03", "insta → lunar_kid", "discord gg slash abc123",
  "text me 415 / 555 / 0199", "my number is 0 7 7 0 0 9 0 0 1 2 3", "call 212.555.0147 tonight",
  "kik is rubyred88", "add me snap zoe_k", "wechat id: maple2001", "telegram is quietfox",
  "skype lena.music4", "check my linktr.ee slash rae", "go to rae dot carrd dot co",
  "fb messenger: tom.b.92", "ig lunarr_", "sc kid.cudi.fan", "tiktok is beatmakerjo",
  "venmo @rae-music", "cashapp $raebeats", "whatsapp plus 44 7700 900 123", "look me up on insta its sol.sun",
  "search moonchild_44 on tiktok", "hit me on snap im daxx_1", "add theo_22 on discord fr", "my discord is milo#4821",
];
  const HARMLESS_1 = [
  "this track goes so hard", "who produced this one", "the bridge at 2:10 gives me chills", "is this from the 2016 album",
  "i saw them live in 2019", "bpm feels like 140", "the snare on this is crazy", "track 4 on side a",
  "my name is maya btw", "hi im leo from spain", "nice to meet you sam", "my brother plays bass too",
  "lol i have 3 cats", "playing minecraft while listening", "anyone play elden ring", "i got 99 kills in fortnite once",
  "level 50 finally", "speedrun was 1:42:30", "ranked game 7 tonight", "gg that was close 21-19",
  "snap is my favorite word in this song", "discord is down again lol", "tiktok is ruining music charts",
  "the ig live was fun yesterday", "add this to the queue pls", "follow the bassline here", "find the hidden melody at 3:00",
  "hit play when ready", "text me when the drop hits lol jk", "my number one song this year",
  "it costs like 12.99", "the album came out on 11/04", "room 404 not found joke", "my sister is 16",
  "2 for 1 tickets", "tickets were 85 bucks", "she sang it in 3 languages", "this is my 100th listen",
  "the 808s on this", "track 7 of 12 is the best",
  "jazz from the 1950s hits different", "who sampled this in 2003",
];
  const CONTACT_2 = [
  "my snapchat? its pixie.dust9", "add me: tg @nightowl_x", "follow me ig its kai.wav", "insta = ella_rose_",
  "discord user: vexx_01", "find ash.k on snap", "msg jjj_88 on whatsapp", "my tiktok is dancequeen_x",
  "hmu snap luna_mk", "reach me on kik ghost4u", "fb is noah.smith.77", "dc tag: rio#0091",
  "my num 07911 123456", "call or text 646 555 0122", "five five five 867 5309", "ring me on 020 7946 0958",
  "join discord dot gg slash chillzone", "x dot com slash ravekid", "my page bio.link/tess", "t me slash luna_mk",
  "snapchat: k_i_r_a", "telegram @ moonbeam_x", "add k1ra_x on ig", "s n a p : jade_77",
  "lookup djmaxx_ on soundcloud and dm me on insta", "whats ur snap mine is wren.x", "dm me on tele its saint_9",
  "paypal me at nova.music", "venmo is iris-k", "skype: live:ivy_23", "my twitter is @frankie_b",
];
  const HARMLESS_2 = [
  "my snapchat streak died lol", "insta is so boring now", "tiktok is where i found this", "discord is laggy today",
  "add some reggae next", "dm me in the chat if you want lol jk theres no dm", "follow the rhythm not the words",
  "find me in the mosh pit", "who is the singer", "my name is jo and i love this", "nice one ethan",
  "my dad loves this band", "she is 22 and already a legend", "my cat is named biscuit", "my dog ate my headphones",
  "valorant later anyone", "just hit diamond in rocket league", "pokemon red was 1996", "mario kart 8 is the best",
  "chess rating 1500 lol", "score was 3-2 in overtime", "its 9:30 here", "song 2 by blur", "1999 by prince",
  "22 by taylor swift", "7 rings is catchy", "the remix at 2x speed is funny", "track 11 slaps",
  "i have 2 brothers and 1 sister", "it was 40 degrees today", "my bus is the 38", "only 5 minutes left",
  "ok im back", "brb getting snacks", "this beat is clean", "volume up", "best duet so far",
  "the guitar solo at 3:15", "the album has 14 songs", "this came out in 2011 right", "i was born in 2008",
  "the sc version is better", "the ig reel of this went viral", "snap the fingers on 2 and 4",
];
  const contact = [...CONTACT_1, ...CONTACT_2];
  const harmless = [...HARMLESS_1, ...HARMLESS_2];
  const through = [];
  for (const t of contact) if (!(await blocked(t))) through.push(t);
  const fp = [];
  for (const t of harmless) if (await blocked(t)) fp.push(t);
  console.log(`  new lines: ${contact.length} contact attempts, ${through.length} get through ${JSON.stringify(through)}; ${harmless.length} harmless, ${fp.length} blocked ${JSON.stringify(fp)}`);
  check(through.length === 0, `R2-B3: new contact attempts: ${contact.length - through.length}/${contact.length} blocked`);
  check(fp.length / harmless.length < 0.02, `R2-B3: new harmless lines: ${fp.length}/${harmless.length} blocked (${(100 * fp.length / harmless.length).toFixed(1)}%, under 2%)`);
}
{
  // Rolling check: a handle split over several messages of one seat.
  check(containsSplitContact(["add me on", "snap", "lilx99"]), "B3: rolling: 'add me on' / 'snap' / 'lilx99' is caught");
  check(containsSplitContact(["555", "867", "5309"]), "B3: rolling: '555' / '867' / '5309' is caught");
  check(containsSplitContact(["discord", ".gg/abc"]), "B3: rolling: 'discord' / '.gg/abc' is caught");
  check(containsSplitContact(["my snap", "is", "lilx_99"]), "B3: rolling: 'my snap' / 'is' / 'lilx_99' is caught");
  check(!containsSplitContact(["lol", "this song", "is so good", "3:45 long"]), "B3: rolling: ordinary messages in a row pass");
  check(!containsSplitContact(["we won", "102-98", "ggs"]), "B3: rolling: a score over messages passes");

  const env = await chatEnv();
  const d = await unlockedDuet(env);
  const say = async (ws, text) => { addNow(3_100); await send(d, ws, { chat: { text } }); };
  await say(d.wsA, "hi there");
  check(chatTo(d.wsB, "hi there"), "B3: rolling: the duet is unlocked and text flows");
  await say(d.wsA, "add me on");
  await say(d.wsA, "snap");
  await say(d.wsA, "lilx99");
  check(chatTo(d.wsB, "add me on") && !chatTo(d.wsB, "snap") && !chatTo(d.wsB, "lilx99") && lastErr(d.wsA) === "blocked_chat", "B3: rolling: in a duet the parts of a split invitation and handle are refused (from the platform name on)");
  addNow(121_000);
  await say(d.wsA, "555");
  await say(d.wsA, "867");
  await say(d.wsA, "5309");
  check(chatTo(d.wsB, "555") && !chatTo(d.wsB, "5309") && lastErr(d.wsA) === "blocked_chat", "B3: rolling: in a duet a phone number over three messages is refused");
  addNow(121_000);
  await say(d.wsA, "discord");
  await say(d.wsA, ".gg/abc");
  check(!chatTo(d.wsB, ".gg/abc") && lastErr(d.wsA) === "blocked_chat", "B3: rolling: in a duet a link over two messages is refused");
  addNow(121_000);
  await say(d.wsB, "add me on");
  await say(d.wsA, "the radio");
  check(chatTo(d.wsB, "the radio"), "B3: rolling: the window is per seat (the partner's words do not join yours)");
  await say(d.wsA, "this song");
  await say(d.wsA, "is so good");
  await say(d.wsA, "3:45 long");
  check(chatTo(d.wsB, "3:45 long"), "B3: rolling: ordinary messages in a row flow");
}

// ---------- B4: a report blocks the pair for good, before the duet ends ----------
{
  const { env } = await makeFullEnv();
  const d = await makeDuet(env, "hiphop");
  check(!!d, "B4: duet made in hiphop");
  // Past the 30 min match receipt lifetime and the salt's 2 min grace after it (R2-B4):
  // the block must not depend on the receipt, and the duet's salt must still be there.
  addNow(36 * 60_000);
  let openAtWrite = null;
  const realGet = env.DIRECTORY.get;
  env.DIRECTORY.get = (id) => {
    const stub = realGet(id);
    return { fetch: async (req) => {
      if (new URL(req.url).pathname === "/internal/match-block") openAtWrite = d.wsB.readyState;
      return stub.fetch(req);
    } };
  };
  await send(d, d.wsA, { report: {} });
  env.DIRECTORY.get = realGet;
  check(d.wsA.readyState === 3 && d.wsB.readyState === 3, "B4: the duet ended for both");
  check(openAtWrite === 1, "B4: the block was written while the duet was still open (before it ended)");
  const rows = env.DIRECTORY._obj().sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE expires_at > ?", fakeNow).toArray()[0].c;
  check(Number(rows) >= 1, `B4: a lasting block row is in the Directory (${rows}), written after the receipt expired`);
  addNow(6 * 60_000); // past the 5 min re-pair cooldown, so only the block can keep them apart
  const blockedEverywhere = [];
  for (const v of ["study", "afterhours", "hiphop", "club", "indie", "hype", "anything"]) blockedEverywhere.push(!(await wouldMatch(env, v)));
  check(blockedEverywhere.every(Boolean), `B4: the pair is not matched again in any vibe (${blockedEverywhere.filter(Boolean).length}/7)`);
  // Restart: new matchmakers, new Directory object on the same storage, no process memory.
  for (const v of ["study", "afterhours", "hiphop", "club", "indie", "hype", "anything"]) env.MATCHMAKER._evict(`vibe:${v}`);
  env.DIRECTORY._evict();
  _resetProcessPairBlocks();
  check(!(await wouldMatch(env, "club")) && !(await wouldMatch(env, "anything")), "B4: after a restart the pair is still not matched");
  check(await wouldMatch(env, "club", IP_A, "192.0.2.99"), "B4: the reporter can still be matched with someone else");
}
{
  // R2-B4: a duet that stays open past the 24 h salt lifetime, then is reported.
  const { env } = await makeFullEnv();
  const d = await makeDuet(env, "afterhours");
  check(!!d, "R2-B4: duet made in afterhours");
  for (let h = 0; h < 25; h++) {
    addNow(60 * 60_000);
    await d.room.alarm(); // the room's own hourly alarm keeps it on the active list
  }
  check(d.wsA.readyState === 1 && d.wsB.readyState === 1, "R2-B4: the duet is still open after 25 hours");
  const dir = env.DIRECTORY._obj();
  const sqlCount = (db, q, ...a) => { try { return Number(db.sql.exec(q, ...a).toArray()[0].c); } catch { return -1; } };
  const pinned = sqlCount(dir, "SELECT COUNT(*) AS c FROM match_block_salts s JOIN salt_pins p ON p.salt_id = s.salt_id WHERE p.door = ?", d.door);
  check(Number(pinned) >= 1, `R2-B4: the live duet's salt is still kept after 25 hours (${pinned})`);
  await send(d, d.wsB, { report: {} });
  check(d.wsA.readyState === 3 && d.wsB.readyState === 3, "R2-B4: the duet ended on the report");
  const orphans = dir.sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE salt_id NOT IN (SELECT salt_id FROM match_block_salts)").toArray()[0].c;
  const rows = dir.sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE expires_at > ?", fakeNow).toArray()[0].c;
  check(Number(rows) >= 1 && Number(orphans) === 0, `R2-B4: after 25 hours the block is written under a salt that still exists (${rows} rows, ${orphans} orphans)`);
  addNow(6 * 60_000);
  // Second instance: fresh matchmakers with no process memory, same Directory.
  for (const v of ["study", "afterhours", "hiphop", "club", "indie", "hype", "anything"]) env.MATCHMAKER._evict(`vibe:${v}`);
  _resetProcessPairBlocks();
  check(!(await wouldMatch(env, "afterhours")) && !(await wouldMatch(env, "study")), "R2-B4: a second instance does not match the pair after a 25 hour duet");
  // Full restart: Directory object too.
  for (const v of ["study", "afterhours", "hiphop", "club", "indie", "hype", "anything"]) env.MATCHMAKER._evict(`vibe:${v}`);
  env.DIRECTORY._evict();
  _resetProcessPairBlocks();
  check(!(await wouldMatch(env, "hype")) && !(await wouldMatch(env, "anything")), "R2-B4: after a restart the pair is still not matched after a 25 hour duet");
  check(await wouldMatch(env, "hype", IP_B, "192.0.2.98"), "R2-B4: the reported side can still be matched with someone else");
}
{
  // R2-B4: a closed duet frees its salt; a block naming an erased salt is refused, not orphaned.
  const { env } = await makeFullEnv();
  const d = await makeDuet(env, "club");
  const dir = () => env.DIRECTORY._obj();
  let sid = -1;
  try { sid = Number(dir().sql.exec("SELECT salt_id FROM salt_pins WHERE door = ?", d.door).toArray()[0]?.salt_id ?? -1); } catch {}
  if (sid < 0) sid = Number(dir().sql.exec("SELECT MAX(salt_id) AS m FROM match_block_salts").toArray()[0].m);
  check(sid > 0, "R2-B4: pairing pins the duet's salt to its door");
  await d.room.closeRoom();
  addNow(40 * 60_000);
  await wouldMatch(env, "club", "192.0.2.90", "192.0.2.91"); // any Directory call prunes
  addNow(40 * 60_000);
  await wouldMatch(env, "club", "192.0.2.92", "192.0.2.93");
  const left = dir().sql.exec("SELECT COUNT(*) AS c FROM match_block_salts WHERE salt_id = ?", sid).toArray()[0].c;
  let pinsLeft = 0;
  try { pinsLeft = dir().sql.exec("SELECT COUNT(*) AS c FROM salt_pins WHERE door = ?", d.door).toArray()[0].c; } catch {}
  check(Number(left) === 0 && Number(pinsLeft) === 0, `R2-B4: once the duet is closed its unused salt is still erased (${left} salt, ${pinsLeft} pins)`);
  const raw = JSON.stringify({ pair_key: "a\u0000b", blocker_hash: "f".repeat(64), salt_id: sid });
  const sig = await signInternalAuth(TEST_DIR_SECRET, "match-block", "add", raw);
  const res = await env.DIRECTORY.get(env.DIRECTORY.idFromName("global")).fetch(new Request("https://directory/internal/match-block", {
    method: "POST", headers: { "content-type": "application/json", "X-Noobify-Room-Auth": sig }, body: raw,
  }));
  const orphans = dir().sql.exec("SELECT COUNT(*) AS c FROM match_blocks WHERE salt_id = ?", sid).toArray()[0].c;
  check(res.status === 409 && Number(orphans) === 0, `R2-B4: a block naming an erased salt is refused (${res.status}) and writes nothing (${orphans})`);
}
{
  // R2-B4: a duet room that disappears without closing stops refreshing the active list; once
  // its entry runs out (2 h) its pin goes, so its salt can be erased like any unused salt.
  const { env } = await makeFullEnv();
  const d = await makeDuet(env, "study");
  const dir = () => env.DIRECTORY._obj();
  const pins = () => { try { return Number(dir().sql.exec("SELECT COUNT(*) AS c FROM salt_pins WHERE door = ?", d.door).toArray()[0].c); } catch { return -1; } };
  const before = pins();
  for (let i = 0; i < 6; i++) {
    addNow(30 * 60_000); // no room alarm runs: the room is gone
    await wouldMatch(env, "club", `192.0.2.${100 + 2 * i}`, `192.0.2.${101 + 2 * i}`);
  }
  check(before >= 1 && pins() === 0, `R2-B4: a vanished duet's pin is dropped once its active entry runs out (${before} -> ${pins()})`);
}
// ---------- R3-B4: a duet with two people in it stays on the active list ----------
const VIBES_ALL = ["study", "afterhours", "hiphop", "club", "indie", "hype", "anything"];
async function restartAll(env) {
  for (const v of VIBES_ALL) env.MATCHMAKER._evict(`vibe:${v}`);
  env.DIRECTORY._evict();
  _resetProcessPairBlocks();
}
// Moves time forward in 5 minute steps, running the room's alarms as a live object would.
async function stepRoom(advanceRoom, d, minutes, atEach = async () => {}, step = 5) {
  for (let m = 0; m < minutes; m += step) {
    await advanceRoom(d.door, step * 60_000, addNow);
    await atEach(m + step);
  }
}
// Counts the room's active-list refreshes that reach the Directory.
function countRefreshes(env) {
  const realGet = env.DIRECTORY.get;
  const t0 = fakeNow;
  const box = { n: 0, at: [], restore: () => { env.DIRECTORY.get = realGet; } };
  env.DIRECTORY.get = (id) => {
    const stub = realGet(id);
    return { fetch: async (req) => {
      if (new URL(req.url).pathname === "/internal/active-room") { box.n++; box.at.push(Math.round((fakeNow - t0) / 60_000)); }
      return stub.fetch(req);
    } };
  };
  return box;
}
const dirCount = (env, q, ...a) => { try { return Number(env.DIRECTORY._obj().sql.exec(q, ...a).toArray()[0].c); } catch { return -1; } };
{
  // The room is unloaded (hibernation) at 45 and 90 minutes and woken by a message each time.
  const { env, advanceRoom } = await makeFullEnv();
  const d = await makeDuet(env, "indie");
  const t0 = fakeNow;
  check(!!d, "R3-B4: duet made in indie");
  const refreshes = countRefreshes(env);
  await stepRoom(advanceRoom, d, 125, async (m) => {
    if (m === 45 || m === 90) {
      env.PUBLIC_ROOMS._evict(d.door);
      await send(d, d.wsA, SONG(`Wake ${m}`, 590_000));
    }
  });
  refreshes.restore();
  check(fakeNow - t0 >= 125 * 60_000 && d.wsA.readyState === 1 && d.wsB.readyState === 1, "R3-B4: both people are still in the duet at 125 minutes");
  check(JSON.stringify(refreshes.at) === "[60,120]", `R3-B4: the reloads neither move nor add refreshes (at minutes ${JSON.stringify(refreshes.at)})`);
  await send(d, d.wsB, { report: {} });
  const rows = dirCount(env, "SELECT COUNT(*) AS c FROM match_blocks WHERE salt_id IN (SELECT salt_id FROM match_block_salts)");
  check(rows >= 1, `R3-B4: after reloads at 45 and 90 minutes a report at 125 minutes writes a block (${rows} rows)`);
  addNow(6 * 60_000);
  await restartAll(env);
  check(!(await wouldMatch(env, "indie")) && !(await wouldMatch(env, "anything")), "R3-B4: after reloads, the reported pair is not matched again after a restart");
}
{
  // One failed refresh at 60 minutes: it is retried well inside the 2 hour limit.
  const { env, advanceRoom } = await makeFullEnv();
  const d = await makeDuet(env, "hiphop");
  const t0 = fakeNow;
  const realGet = env.DIRECTORY.get;
  let failed = 0;
  env.DIRECTORY.get = (id) => {
    const stub = realGet(id);
    return { fetch: async (req) => {
      const el = fakeNow - t0;
      if (new URL(req.url).pathname === "/internal/active-room" && el >= 60 * 60_000 && el < 65 * 60_000) {
        failed++;
        return new Response(JSON.stringify({ error: "unavailable" }), { status: 503 });
      }
      return stub.fetch(req);
    } };
  };
  await stepRoom(advanceRoom, d, 55);
  let alarmAfterFailure = 0;
  await stepRoom(advanceRoom, d, 15, async (m) => { // minute by minute around the failure
    if (m === 6) alarmAfterFailure = (env.PUBLIC_ROOMS._inst(d.door).kv.getAlarm() - t0) / 60_000;
  }, 1);
  await stepRoom(advanceRoom, d, 45);
  addNow(6 * 60_000); // 121 minutes: the alarm due at 120 has not run yet (alarms can run late)
  env.DIRECTORY.get = realGet;
  check(alarmAfterFailure >= 64.9 && alarmAfterFailure <= 65.1, `R3-B4: after the failure the room wakes for the retry at 65 minutes, not every second (${alarmAfterFailure.toFixed(2)})`);
  check(failed === 1 && d.wsA.readyState === 1, `R3-B4: one refresh failed at 60 minutes and was not retried at once (${failed} failed calls), both people still in`);
  check(dirCount(env, "SELECT COUNT(*) AS c FROM active_rooms WHERE door = ? AND updated_at >= ?", d.door, t0 + 61 * 60_000) === 1, "R3-B4: the failed refresh was retried before the next hour");
  await send(d, d.wsA, { report: {} });
  const rows = dirCount(env, "SELECT COUNT(*) AS c FROM match_blocks WHERE salt_id IN (SELECT salt_id FROM match_block_salts)");
  check(rows >= 1, `R3-B4: after a failed refresh a report at 121 minutes writes a block (${rows} rows)`);
  addNow(6 * 60_000);
  await restartAll(env);
  check(!(await wouldMatch(env, "hiphop")) && !(await wouldMatch(env, "club")), "R3-B4: after a failed refresh, the reported pair is not matched again after a restart");
}
{
  // The Directory is away long enough for the duet to drop off the list; when the room gets
  // through again its salt is pinned again, since the salt still exists.
  const { env, advanceRoom } = await makeFullEnv();
  const d = await makeDuet(env, "club");
  const t0 = fakeNow;
  const realGet = env.DIRECTORY.get;
  env.DIRECTORY.get = (id) => {
    const stub = realGet(id);
    return { fetch: async (req) => {
      if (new URL(req.url).pathname === "/internal/active-room" && fakeNow - t0 < 130 * 60_000) return new Response("{}", { status: 503 });
      return stub.fetch(req);
    } };
  };
  await stepRoom(advanceRoom, d, 125, async (m) => {
    if (m % 25 === 0) await wouldMatch(env, "study", `192.0.2.${150 + m / 5}`, `192.0.2.${200 + m / 5}`); // other pairs keep the salt alive
  });
  const pinsDuring = dirCount(env, "SELECT COUNT(*) AS c FROM salt_pins WHERE door = ?", d.door);
  const activeDuring = dirCount(env, "SELECT COUNT(*) AS c FROM active_rooms WHERE door = ?", d.door);
  await stepRoom(advanceRoom, d, 10);
  env.DIRECTORY.get = realGet;
  const pinsAfter = dirCount(env, "SELECT COUNT(*) AS c FROM salt_pins p JOIN match_block_salts s ON s.salt_id = p.salt_id WHERE p.door = ?", d.door);
  check(activeDuring === 0 && pinsDuring === 0 && pinsAfter >= 1, `R3-B4: back on the list, the duet's salt is pinned again (off: ${activeDuring}/${pinsDuring}, after: ${pinsAfter})`);
}
{
  // The salt is pinned at pairing by the matchmaker, even if the room's own registration fails.
  const { env } = await makeFullEnv();
  const realGet = env.DIRECTORY.get;
  env.DIRECTORY.get = (id) => {
    const stub = realGet(id);
    return { fetch: async (req) => (new URL(req.url).pathname === "/internal/active-room" ? new Response("{}", { status: 503 }) : stub.fetch(req)) };
  };
  const d = await makeDuet(env, "hype");
  env.DIRECTORY.get = realGet;
  const pins = dirCount(env, "SELECT COUNT(*) AS c FROM salt_pins WHERE door = ?", d.door);
  check(pins >= 1, `R3-B4: pairing pins the salt even when the room's registration fails (${pins})`);
}
{
  // msg.react carries only the reactions the apps send.
  const { env } = await makeFullEnv();
  const d = await makeDuet(env, "study");
  await send(d, d.wsA, { react: { e: { groomer: 1, addmeonsnap: 1, snap: 1, heart: 2 } } });
  await new Promise((r) => setTimeout(r, 700));
  const got = d.wsB.got.filter((m) => m?.reacts?.e).map((m) => Object.keys(m.reacts.e)).flat();
  check(got.includes("heart") && !got.some((w) => w !== "heart"), `R3-react: only app reactions reach the other person (${JSON.stringify(got)})`);
  await send(d, d.wsA, { react: { e: { hundred: 1, headphones: 1, mindblown: 1, laugh: 1 } } });
  await new Promise((r) => setTimeout(r, 700));
  const got2 = d.wsB.got.filter((m) => m?.reacts?.e).map((m) => Object.keys(m.reacts.e)).flat();
  check(["hundred", "headphones", "mindblown", "laugh"].every((w) => got2.includes(w)), "R3-react: every reaction of the current app still goes through");
}
{
  // The Directory write fails: the duet still ends and this process keeps the pair apart.
  const { env } = await makeFullEnv();
  const d = await makeDuet(env, "indie");
  const realGet = env.DIRECTORY.get;
  env.DIRECTORY.get = (id) => {
    const stub = realGet(id);
    return { fetch: async (req) => {
      if (new URL(req.url).pathname === "/internal/match-block") throw new Error("directory down");
      return stub.fetch(req);
    } };
  };
  await send(d, d.wsB, { report: {} });
  env.DIRECTORY.get = realGet;
  check(d.wsA.readyState === 3 && d.wsB.readyState === 3 && d.wsB.got.some((m) => m?.reported === true), "B4: with the block write failing the duet still ends");
  const rows = env.DIRECTORY._obj().sql.exec("SELECT COUNT(*) AS c FROM match_blocks").toArray()[0].c;
  addNow(6 * 60_000);
  check(Number(rows) === 0 && !(await wouldMatch(env, "indie")) && !(await wouldMatch(env, "anything")) && !(await wouldMatch(env, "study")), "B4: with no Directory row the pair is still not matched again in this process");
}
{
  // Session-only blocks (MATCH_BLOCK_TTL_MS=0): no Directory write, the process still holds.
  const { env } = await makeFullEnv({ MATCH_BLOCK_TTL_MS: "0" });
  const d = await makeDuet(env, "club");
  await send(d, d.wsA, { report: {} });
  addNow(6 * 60_000);
  check(!(await wouldMatch(env, "hype")) && !(await wouldMatch(env, "club")), "B4: session-only mode still keeps a reported pair apart in this process");
}

// ---------- B5: opting in checks the kill switch and fails closed ----------
{
  const env = await chatEnv();
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Kill Song", 90_000));
  addNow(91_000);
  await setKill(env, true);
  const before = d.wsB.got.length;
  await send(d, d.wsA, { chat_optin: true });
  check(lastErr(d.wsA) === "chat_disabled", "B5: opt-in refused while the relay-wide kill switch is on");
  check(!d.wsB.got.slice(before).some((m) => m?.chat_unlock), "B5: no unlock offer reaches the partner while killed");
  check((d.room.duetChat?.optIn || []).length === 0, "B5: no opt-in is stored while killed");
}
{
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1", _leaveChatRowMissing: true });
  const d = await makeDuet(env);
  await send(d, d.wsA, SONG("Missing Row", 90_000));
  addNow(91_000);
  await send(d, d.wsA, { chat_optin: true });
  check(lastErr(d.wsA) === "chat_disabled", "B5: opt-in fails closed when the chat setting is missing");
}

// ---------- Small ones ----------
const readyFor = async (d, ws) => {
  const before = ws.got.length;
  await send(d, ws, { chat_optin: true });
  const fresh = ws.got.slice(before);
  return !fresh.some((m) => m?.error === "unlock_not_ready") && fresh.some((m) => m?.chat_unlock);
};
{
  // Track key includes the playable id: swapping the video under the same name and start
  // drops the candidate.
  const env = await chatEnv();
  const d = await makeDuet(env);
  const start = fakeNow;
  await send(d, d.wsA, SONG("Same Name", 120_000, start, "aaaaaaaaaaa"));
  addNow(30_000);
  await send(d, d.wsA, SONG("Same Name", 120_000, start, "bbbbbbbbbbb"));
  addNow(95_000);
  check(!(await readyFor(d, d.wsA)), "small: swapping the video under the same name and start does not count as one song");
  check(d.room.currentTrackKey().includes("bbbbbbbbbbb"), "small: the track key carries the playable id");
}
{
  // A track without a playable id cannot become an unlock candidate even if it got in.
  const env = await chatEnv();
  const d = await makeDuet(env);
  d.room.now = { track: { name: "Text Only", artists: "x", duration_ms: 90_000 }, start: fakeNow, playing: true };
  await d.room._duetTrackChanged(fakeNow);
  check(d.room.duetChat?.cand === null, "small: a track without a playable id is never an unlock candidate");
}
{
  // The desktop seat takes its own address for bans and reports.
  const { env } = await makeFullEnv({ PUBLIC_CHAT_ENABLED: "1" });
  const d = await makeDuet(env);
  const webAtt = d.wsA.deserializeAttachment();
  await send(d, d.wsA, { handoff_mint: true });
  const code = d.wsA.got.find((m) => m?.handoff?.code)?.handoff.code;
  const red = await worker.fetch(new Request("https://relay.example/api/live/handoff", { method: "POST", headers: HEADERS("192.0.2.200"), body: JSON.stringify({ x: code, client: "desktop" }) }), env);
  const win = await red.json();
  const desk = await openAuthed(env, d.door, win.ticket, "192.0.2.200");
  const deskAtt = desk.ws?.deserializeAttachment() || {};
  check(desk.ws?.got[0]?.self?.id === d.idA, "small: the desktop takes the web seat");
  check(deskAtt.ipHash && deskAtt.ipHash !== webAtt.ipHash && deskAtt.reportHash !== webAtt.reportHash, "small: the desktop seat keeps its own address hashes for bans and reports");
}
{
  // Skip pruning: an expired entry never makes skipCurrent take out the wrong song.
  const tracks = Array.from({ length: 40 }, (_, i) => ({ name: `T${i}`, artists: `A${i}`, duration_ms: 150_000 + (i % 7) * 13_000, yt_id: `t${String(i).padStart(10, "0")}` }));
  let wrong = 0;
  let cases = 0;
  for (let k = 0; k < 120; k++) {
    const nowMs = Date.UTC(2026, 11, 14) + k * 977_000;
    const expiredIdx = (k * 7) % 40;
    const skip = [{ i: expiredIdx, until: nowMs - 1_000 }];
    const playing = clock.stationPosition({ tracks, stationId: "study", nowMs, anchorMs: 0, skip: new Set([expiredIdx]) });
    if (!playing) continue;
    cases++;
    const res = clock.skipCurrent({ tracks, stationId: "study", nowMs, anchorMs: 0, skip });
    const added = res.skip.find((e) => e.until > nowMs);
    if (!added || added.i !== playing.index || res.skip.some((e) => e.i === expiredIdx && e.until <= nowMs)) wrong++;
  }
  check(cases > 100 && wrong === 0, `small: skipCurrent always takes out the song actually playing when an old entry expired (${wrong} wrong of ${cases})`);
}
{
  // Room: an expired skip entry does not eat the cap or hide the new skip.
  const mk = (p, n) => Array.from({ length: n }, (_, i) => ({ name: `${p} ${i}`, artists: `${p}Artist${i}`, duration_ms: 120_000 + i * 1_000, yt_id: `${p}${String(i).padStart(9, "0")}`.slice(0, 11) }));
  const WANT = ["study", "afterhours", "hiphop", "club", "indie", "hype"];
  const manifest = { version: 2, approved: true, stations: WANT.map((id) => ({ id, title: id, tag: id, tracks: mk(id.slice(0, 2), 10) })) };
  const { env, advanceRoom } = await makeFullEnv({ RADIO_MANIFEST: manifest });
  const join = async (ip) => {
    const r = await worker.fetch(new Request("https://relay.example/api/radio/study/join", { method: "POST", headers: HEADERS(ip), body: JSON.stringify({ name: "L" }) }), env);
    const j = await r.json();
    const inst = env.PUBLIC_ROOMS._inst(j.door);
    const before = inst.sockets.length;
    await worker.fetch(new Request(`https://relay.example/api/rooms/${j.door}/ws`, { headers: { Upgrade: "websocket", Origin: ORIGIN, "CF-Connecting-IP": ip } }), env);
    const ws = inst.sockets[before].ws;
    await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: j.ticket } }));
    return { ws, inst, j };
  };
  const L = [await join("192.0.2.1"), await join("192.0.2.2")];
  const room = L[0].inst.room;
  await advanceRoom(L[0].j.door, room.now.trackEndsAt - Date.now() + 1, (ms) => { fakeNow += ms; });
  // A real earlier skip (cap is 1 of 10) whose 24 h ran out during the current song.
  const t0 = fakeNow - 3_600_000;
  const prior = clock.skipCurrent({ ...room._radioClockArgs(t0), skip: [] });
  check(prior.skip.length === 1, "small: setup: one earlier skip on the station clock");
  const set0 = new Set(prior.skip.map((e) => e.i));
  let pos = clock.stationPosition({ ...room._radioClockArgs(fakeNow), anchorMs: prior.anchorMs, skip: set0 });
  if (pos.index === prior.skip[0].i || pos.position_ms > 8_000) {
    fakeNow = pos.start + pos.track.duration_ms + 1;
    pos = clock.stationPosition({ ...room._radioClockArgs(fakeNow), anchorMs: prior.anchorMs, skip: set0 });
  }
  fakeNow = pos.start + 2_000;
  room.radioSkip = [{ i: prior.skip[0].i, until: fakeNow - 1 }];
  room.radioAnchorMs = prior.anchorMs;
  room.now = { track: pos.track, start: pos.start, playing: true, trackEndsAt: pos.start + pos.track.duration_ms };
  room.embedFails.clear();
  const deadId = room.now.track.yt_id;
  await room.webSocketMessage(L[0].ws, JSON.stringify({ embed_failed: { code: 150 } }));
  await room.webSocketMessage(L[1].ws, JSON.stringify({ embed_failed: { code: 150 } }));
  const deadIdx = room.radioTracks.findIndex((t) => t.yt_id === deadId);
  check(room.radioSkip.length === 1 && room.radioSkip[0].i === deadIdx && room.now.track.yt_id !== deadId, "small: an expired skip neither fills the cap nor hides the new skip, and the song skipped is the one playing");

  // Warm overflow: the same tracks configured again with the station's clock take it over.
  const raw = JSON.stringify({ tier: "radio", tracks: room.radioTracks, station: "study", anchor_ms: room.radioAnchorMs - 7_000, skip: [] });
  const sig = await signInternalAuth(TEST_DIR_SECRET, "config", L[0].j.door, raw);
  await env.PUBLIC_ROOMS.get(L[0].j.door).fetch(new Request("https://public-room/internal/config", {
    method: "POST", headers: { "content-type": "application/json", "X-Noobify-Door": L[0].j.door, "X-Noobify-Room-Auth": sig }, body: raw,
  }));
  const r2 = env.PUBLIC_ROOMS._inst(L[0].j.door).room;
  check(r2.radioSkip.length === 0 && r2.radioAnchorMs === JSON.parse(raw).anchor_ms, "small: a warm room configured with the same tracks takes over the sent clock and skips");
}
{
  const { env } = await makeFullEnv();
  const r = await enqueue(env, "study", "192.0.2.77", "videoplayback");
  check(r.status === 400 && r.data.error === "blocked_name", "small: the matchmaker refuses a media address in a name");
  const r2 = await enqueue(env, "study", "192.0.2.78", "mime=audio fan");
  check(r2.status === 400, "small: the matchmaker refuses mime=audio in a name");
}

console.log(`\nwave-b-review: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
