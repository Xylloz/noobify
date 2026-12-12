// Wave B: six shared vibes across House Radio, the matchmaker and room tags (older names
// still readable), the deterministic daily shuffle with dead-track skipping, and the
// shipped manifest's honesty (no network, fake clock):
//   node relay/test-wave-b-radio.mjs

import { makeFullEnv } from "./test-v060-harness.mjs";
import worker from "./src/index.js";
import { VIBES } from "./src/matchmaker.js";
import * as radio from "./src/house_radio.js";
import { DEFAULT_RADIO_MANIFEST } from "./src/house_radio_manifest.js";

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

const vibes = await import("./src/vibes.js").catch(() => null);
const HEADERS = (ip) => ({ "content-type": "application/json", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip });
const enqueue = async (env, vibe, ip, name = "Stranger") => {
  const res = await worker.fetch(new Request(`https://relay.example/api/match/${vibe}/enqueue`, {
    method: "POST", headers: HEADERS(ip), body: JSON.stringify({ name }),
  }), env);
  return { status: res.status, data: await res.json() };
};

// 1. The six vibes, their titles and themes, one definition.
const WANT = [
  ["study", "Lo-Fi & Focus", "moss"],
  ["afterhours", "Late Night R&B & Soul", "midnight"],
  ["hiphop", "Hip-Hop & Melodic Rap", "ember"],
  ["club", "House, Electronic & Synth", "skyline"],
  ["indie", "Indie, Alt & City Pop", "sakura"],
  ["hype", "Gaming, Gym & Phonk", "ember"],
];
{
  const defs = vibes?.VIBE_DEFS || [];
  check(defs.length === 6 && WANT.every(([id, title, theme], i) => defs[i]?.id === id && defs[i].title === title && defs[i].theme === theme), "vibes: exactly the six vibes with their titles and themes");
  check(JSON.stringify(VIBES) === JSON.stringify(["anything", ...WANT.map((w) => w[0])]), `vibes: matchmaker offers anything + the six (${VIBES.join(",")})`);
  check(JSON.stringify(radio.STATION_IDS) === JSON.stringify(WANT.map((w) => w[0])), `vibes: radio stations are the same six (${radio.STATION_IDS.join(",")})`);
  const { KNOWN_TAGS } = await import("./src/directory.js");
  check(["anything", ...WANT.map((w) => w[0])].every((t) => KNOWN_TAGS.has(t)), "vibes: room tags accept the same six plus anything");
  const legacy = { chill: "study", house: "club", citypop: "indie", rock: "indie", phonk: "hype", hiphop: "hiphop", anything: "anything", CHILL: "study" };
  check(vibes && Object.entries(legacy).every(([o, n]) => vibes.canonicalVibe(o) === n) && vibes.canonicalVibe("polka") === null, "vibes: every older name reads as its new vibe");
}

// 2. Matchmaker: an old client and a new client meet in the same queue.
{
  const { env } = await makeFullEnv();
  const a = await enqueue(env, "chill", "198.51.100.1", "OldClient");
  const b = await enqueue(env, "study", "198.51.100.2", "NewClient");
  check(a.data.status === "waiting" && b.data.status === "matched", "matchmaker: /chill and /study pair with each other");
  const c = await enqueue(env, "phonk", "198.51.100.3", "Old");
  const d = await enqueue(env, "hype", "198.51.100.4", "New");
  check(c.data.status === "waiting" && d.data.status === "matched", "matchmaker: /phonk and /hype pair with each other");
  const bad = await enqueue(env, "polka", "198.51.100.5");
  check(bad.status === 400 && bad.data.error === "invalid_vibe" && bad.data.vibes.includes("afterhours") && !bad.data.vibes.includes("chill"), "matchmaker: unknown vibe refused, listing the new names");
  const ah = await enqueue(env, "afterhours", "198.51.100.6");
  check(ah.status === 200 && ah.data.status === "waiting", "matchmaker: the new afterhours vibe queues");
}

// 3. Room tags: a room tagged with an old name lists under the new one; old stored rows too.
{
  const { env } = await makeFullEnv();
  const cr = await worker.fetch(new Request("https://relay.example/api/rooms/create", {
    method: "POST", headers: HEADERS("198.51.100.9"), body: JSON.stringify({ title: "Old Tag Room", name: "Host", tag: "citypop" }),
  }), env);
  check(cr.status === 201, "tags: a room created with an older tag is accepted");
  const list = async (tag) => (await (await worker.fetch(new Request(`https://relay.example/api/rooms?tag=${tag}&sort=fresh`), env)).json()).rooms || [];
  const byNew = await list("indie");
  const byOld = await list("citypop");
  check(byNew.length === 1 && byNew[0].tag === "indie" && byOld.length === 1 && byOld[0].tag === "indie", "tags: it lists under the new tag (and the old query), sent as the new name");
  // A row stored before the rename (older tag in the Directory) still lists under the new tag.
  const db = env.DIRECTORY._store.db;
  db.prepare("UPDATE rooms SET tag = 'rock'").run();
  const old = await list("indie");
  check(old.length === 1 && old[0].tag === "indie", "tags: a row stored under an older tag still lists, sent as the new name");
}

// 4. Radio routes: six stations with themes; older station names and older manifests resolve.
{
  const env = { PUBLIC_ROOMS_ENABLED: "1" };
  const listRes = await (await worker.fetch(new Request("https://relay.example/api/radio"), env)).json();
  check(listRes.stations.length === 6 && WANT.every(([id, , theme]) => listRes.stations.some((s) => s.id === id && s.theme === theme)), "radio: /api/radio lists the six stations with themes");
  const legacyRes = await worker.fetch(new Request("https://relay.example/api/radio/chill"), env);
  check(legacyRes.status !== 404, `radio: /api/radio/chill still resolves (to study) (${legacyRes.status})`);
  const mk = (p) => [
    { name: `${p} A`, artists: "Artist A", duration_ms: 120_000, yt_id: `${p}AAAAAAAAAA`.slice(0, 11) },
    { name: `${p} B`, artists: "Artist B", duration_ms: 180_000, yt_id: `${p}BBBBBBBBBB`.slice(0, 11) },
  ];
  const oldManifest = { version: 1, approved: true, stations: ["chill", "house", "hiphop", "citypop", "phonk"].map((id) => ({ id, title: id, tag: id, tracks: mk(id[0]) })) };
  const r = await worker.fetch(new Request("https://relay.example/api/radio/study"), { ...env, RADIO_MANIFEST: oldManifest });
  const rd = await r.json();
  check(r.status === 200 && rd.station?.id === "study", "radio: an older manifest's chill station serves /api/radio/study");
  const v = radio.validateManifest(oldManifest);
  check(!v.ok && v.errors.some((e) => e.includes("afterhours")), "radio: an older manifest is readable but reported as missing the new afterhours station");
}

// 5. Deterministic daily shuffle clock with dead-track skipping.
const clock = await import("./src/radio_clock.js").catch(() => null);
const N = 160;
const STATION = "study";
const synth = Array.from({ length: N }, (_, i) => ({ name: `T${i}`, artists: `Artist${i % 54}`, duration_ms: 150_000 + ((i * 7919) % 150_001), yt_id: `x${String(i).padStart(10, "0")}` }));
const T = synth.reduce((a, t) => a + t.duration_ms, 0);
const maxDur = Math.max(...synth.map((t) => t.duration_ms));
const DAY = 86_400_000;
const DAY0 = Math.floor(1_700_000_000_000 / DAY) * DAY;
// Plays from `from` until `to`, track by track, as the clock says.
const walk = (from, to, opts = {}) => {
  const plays = [];
  let t = from;
  let cuts = 0;
  while (t < to) {
    const p = clock.stationPosition({ tracks: synth, stationId: STATION, nowMs: t, ...opts });
    if (!p) break;
    if (plays.length > 0 && p.position_ms !== 0) cuts++;
    plays.push({ index: p.index, start: p.start, end: p.start + p.track.duration_ms, artist: p.track.artists });
    t = p.start + p.track.duration_ms;
  }
  return { plays, cuts };
};
if (!clock) {
  check(false, "clock: radio_clock.js exists");
} else {
  // Determinism and sync: any listener, any instance, same answer; start + offset = now.
  let syncOk = true;
  for (let k = 0; k < 200; k++) {
    const t = DAY0 + Math.floor(((k * 2654435761) % 1000) / 1000 * 3 * DAY);
    const a = clock.stationPosition({ tracks: synth, stationId: STATION, nowMs: t });
    const b = clock.stationPosition({ tracks: synth.map((x) => ({ ...x })), stationId: STATION, nowMs: t });
    if (!a || a.index !== b.index || a.start !== b.start || a.start + a.position_ms !== t || a.position_ms < 0 || a.remaining_ms <= 0) syncOk = false;
  }
  check(syncOk, "clock: 200 random instants: every computation agrees to the millisecond");

  // A week of play: no cuts (days change only between cycles), every track once per cycle.
  const week = walk(DAY0, DAY0 + 7 * DAY);
  const continuous = week.plays.every((p, i) => i === 0 || p.start === week.plays[i - 1].end);
  check(continuous && week.cuts === 0, `clock: a week plays back to back with 0 cuts (${week.plays.length} songs)`);
  const lastStart = new Map();
  let minGap = Infinity;
  for (const p of week.plays) {
    if (lastStart.has(p.index)) minGap = Math.min(minGap, p.start - lastStart.get(p.index));
    lastStart.set(p.index, p.start);
  }
  const bound = T - clock.SHUFFLE_BLOCK * maxDur;
  console.log(`  cycle ${(T / 3_600_000).toFixed(2)} h; shortest gap between two plays of one song over a week ${(minGap / 3_600_000).toFixed(2)} h`);
  check(minGap >= bound && minGap >= 8 * 3_600_000, `clock: no song repeats within ${(minGap / 3_600_000).toFixed(2)} h (>= 8 h and >= cycle minus one block)`);
  let minSep = Infinity;
  const lastPos = new Map();
  week.plays.forEach((p, i) => {
    if (lastPos.has(p.artist)) minSep = Math.min(minSep, i - lastPos.get(p.artist));
    lastPos.set(p.artist, i);
  });
  check(minSep >= 15, `clock: an artist never returns within 15 songs over a week (min ${minSep})`);
  const o1 = clock.dailyOrder(N, STATION, 100);
  const o2 = clock.dailyOrder(N, STATION, 101);
  const diff = o1.filter((x, i) => x !== o2[i]).length;
  check(diff / N >= 0.5 && JSON.stringify(o1) === JSON.stringify(clock.dailyOrder(N, STATION, 100)), `clock: the order changes day to day (${diff}/${N} moved) and is the same all day`);
  check(JSON.stringify(clock.dailyOrder(N, "hype", 100)) !== JSON.stringify(o1), "clock: each station has its own shuffle");

  // Dead track: skipped from that instant; the next song starts exactly then; gone for 24 h; back after.
  let skipStartOk = true;
  for (let k = 0; k < 60; k++) {
    const t0 = DAY0 + 1_000 + k * 1_447_003; // spread over ~1 day, including around midnight
    const before = clock.stationPosition({ tracks: synth, stationId: STATION, nowMs: t0 });
    const s1 = clock.skipCurrent({ tracks: synth, stationId: STATION, nowMs: t0 });
    const after = clock.stationPosition({ tracks: synth, stationId: STATION, nowMs: t0, anchorMs: s1.anchorMs, skip: s1.skip.map((e) => e.i) });
    const nxt = clock.nextIndex({ tracks: synth, stationId: STATION, nowMs: t0 });
    if (!after || after.start !== t0 || after.position_ms !== 0 || after.index !== nxt || after.index === before.index) skipStartOk = false;
  }
  check(skipStartOk, "skip: in 60 cases (around midnight too) the next song starts exactly when the dead one is skipped");
  const t0 = DAY0 + 5 * 3_600_000 + 12_345;
  const dead = clock.stationPosition({ tracks: synth, stationId: STATION, nowMs: t0 }).index;
  const s1 = clock.skipCurrent({ tracks: synth, stationId: STATION, nowMs: t0 });
  const during = walk(t0, t0 + DAY - 3_600_000, { anchorMs: s1.anchorMs, skip: s1.skip.map((e) => e.i) });
  check(during.cuts === 0 && !during.plays.some((p) => p.index === dead), `skip: the dead song does not play for the next 23 h (0 of ${during.plays.length})`);
  const tExp = t0 + DAY + 61_000;
  const withSkip = clock.stationPosition({ tracks: synth, stationId: STATION, nowMs: tExp, anchorMs: s1.anchorMs, skip: s1.skip.map((e) => e.i) });
  const pr = clock.pruneSkips({ tracks: synth, stationId: STATION, nowMs: tExp, anchorMs: s1.anchorMs, skip: s1.skip });
  const afterPrune = clock.stationPosition({ tracks: synth, stationId: STATION, nowMs: tExp, anchorMs: pr.anchorMs, skip: pr.skip.map((e) => e.i) });
  check(pr.skip.length === 0 && afterPrune.index === withSkip.index && afterPrune.position_ms === withSkip.position_ms, "skip: when the 24 h end, the song in progress is not cut");
  const back = walk(tExp, tExp + T + DAY, { anchorMs: pr.anchorMs, skip: [] });
  check(back.cuts === 0 && back.plays.some((p) => p.index === dead), "skip: after 24 h the song returns to the rotation");
  const all = clock.skipCurrent({ tracks: synth.slice(0, 1), stationId: STATION, nowMs: t0 });
  check(all.skip.length === 0, "skip: the last live song is never skipped (the station never goes silent)");
}

// 6. Radio rooms: listeners' failed embeds take a dead song out for a day, carefully.
{
  const mk = (p, n) => Array.from({ length: n }, (_, i) => ({ name: `${p} ${i}`, artists: `${p}Artist${i}`, duration_ms: 120_000 + i * 1_000, yt_id: `${p}${String(i).padStart(9, "0")}`.slice(0, 11) }));
  const manifest = { version: 2, approved: true, stations: WANT.map(([id, title]) => ({ id, title, tag: id, tracks: mk(id.slice(0, 2), 20) })) };
  const { env, advanceRoom } = await makeFullEnv({ RADIO_MANIFEST: manifest });
  const join = async (ip) => {
    const r = await worker.fetch(new Request("https://relay.example/api/radio/study/join", { method: "POST", headers: HEADERS(ip), body: JSON.stringify({ name: "L" }) }), env);
    const j = await r.json();
    const inst = env.PUBLIC_ROOMS._inst(j.door);
    const before = inst.sockets.length;
    await worker.fetch(new Request(`https://relay.example/api/rooms/${j.door}/ws`, { headers: { Upgrade: "websocket", Origin: "https://noobify.xyz", "CF-Connecting-IP": ip } }), env);
    const ws = inst.sockets[before].ws;
    await inst.room.webSocketMessage(ws, JSON.stringify({ auth: { ticket: j.ticket } }));
    return { ws, inst, j };
  };
  const L = [await join("192.0.2.1"), await join("192.0.2.2"), await join("192.0.2.3")];
  const room = L[0].inst.room;
  check(L[0].j.now?.start === room.now?.start && L[0].j.now?.track?.yt_id === room.now?.track?.yt_id, "radio: the join answer carries the room's own now");
  check(L.every((l) => l.ws.got[0]?.now?.track?.yt_id === room.now.track.yt_id && l.ws.got[0].now.start === room.now.start), "radio: every listener gets the same song and start");
  // Move to the start of the next song so reports land inside the 10 s window.
  await advanceRoom(L[0].j.door, room.now.trackEndsAt - Date.now() + 1, (ms) => { fakeNow += ms; });
  const deadId = room.now.track.yt_id;
  fakeNow += 2_000;
  await room.webSocketMessage(L[0].ws, JSON.stringify({ embed_failed: { code: 150 } }));
  check(room.now.track.yt_id === deadId && room.radioSkip.length === 0, "radio: one failing listener does not skip for everyone");
  await room.webSocketMessage(L[1].ws, JSON.stringify({ embed_failed: { code: 100 } }));
  check(room.radioSkip.length === 1 && room.now.track.yt_id !== deadId && room.now.start === fakeNow, "radio: two distinct listeners (half the room) failing skips at once; the next song starts now");
  check(L[2].ws.got.some((m) => m?.skip?.reason === "embed_failed" && m.now?.start === fakeNow), "radio: every listener is moved to the next song together");
  // Re-joining configures the room again with the same tracks: the skip and clock stay.
  const anchor = room.radioAnchorMs;
  await join("192.0.2.4");
  check(room.radioSkip.length === 1 && room.radioAnchorMs === anchor, "radio: a new join does not reset the skip list or clock");
  // Reports after the first 10 s of a song do not count.
  const id2 = room.now.track.yt_id;
  fakeNow += 11_000;
  await room.webSocketMessage(L[0].ws, JSON.stringify({ embed_failed: { code: 150 } }));
  await room.webSocketMessage(L[1].ws, JSON.stringify({ embed_failed: { code: 150 } }));
  await room.webSocketMessage(L[2].ws, JSON.stringify({ embed_failed: { code: 150 } }));
  check(room.now.track.yt_id === id2 && room.radioSkip.length === 1, "radio: failures reported after the first 10 s are ignored");
  // At most 10% of a station (2 of 20) can be out at once.
  for (let k = 0; k < 3; k++) {
    await advanceRoom(L[0].j.door, room.now.trackEndsAt - Date.now() + 1, (ms) => { fakeNow += ms; });
    fakeNow += 1_000;
    for (const l of L) await room.webSocketMessage(l.ws, JSON.stringify({ embed_failed: { code: 150 } }));
  }
  check(room.radioSkip.length === 2, `radio: never more than 10% of a station skipped (${room.radioSkip.length} of 20)`);
  const leak = [...L[0].ws.got, ...L[1].ws.got].filter((m) => JSON.stringify(m).includes("192.0.2"));
  check(leak.length === 0, "radio: failure reports carry no address back out");
}

console.log(`\nwave-b-radio: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
