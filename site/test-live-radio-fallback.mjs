// House Radio backup videos in the browser's player, no browser, no network: a radio track lists
// up to three videos in yt_ids; when the embed refuses one (101, 150, 2, 5) the next is loaded at
// once, seeking to where the station's clock is NOW (never from the start, never a drift), and an
// old track that has only a yt_id plays as before.

import { candidateIds, createWaterfall, MAX_ATTEMPTS } from "./public/js/live/waterfall.js";
import { SyncPlayer } from "./public/js/live/player.js";
import { readFileSync } from "node:fs";
import { resolveSong, resolveLink } from "./public/js/live/relay.js";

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

const A = "aaaaaaaaaaa";
const B = "bbbbbbbbbbb";
const C = "ccccccccccc";
const D = "ddddddddddd";
const radioTrack = { name: "Song", artists: "Artist", duration_ms: 240000, yt_id: A, yt_ids: [A, B, C] };

check(JSON.stringify(candidateIds(radioTrack)) === JSON.stringify([A, B, C]) && MAX_ATTEMPTS === 3, "ids: a radio track's yt_ids are its videos in order, three at most");
check(JSON.stringify(candidateIds({ yt_id: A, yt_ids: [A, B, C, D] })) === JSON.stringify([A, B, C]), "ids: a fourth is cut");
check(JSON.stringify(candidateIds({ yt_id: A, yt_ids: [A, "bad", B, B] })) === JSON.stringify([A, B]), "ids: malformed and repeated ids are dropped");
check(JSON.stringify(candidateIds({ yt_id: A })) === JSON.stringify([A]), "ids: an older radio track with only yt_id is one video");

let clock = 1_700_000_000_000;
function fakePlayer(state) {
  return {
    loaded: [],
    getVideoData: () => ({ video_id: state.video }),
    loadVideoById(o) { this.loaded.push(o); state.video = o.videoId; },
    cueVideoById() {},
    destroy() {},
  };
}
function makePlayer(tr, startedMsAgo) {
  const p = Object.create(SyncPlayer.prototype);
  const state = { video: tr.yt_id };
  p.destroyed = false;
  p.ytPlayer = fakePlayer(state);
  p.ytReady = true;
  p.now = { playing: true, start: clock - startedMsAgo, track: tr };
  p.currentTrackKey = `${tr.yt_id}:${p.now.start}`;
  p._wf = createWaterfall();
  p._wf.begin(p.currentTrackKey, tr);
  p._clockOffset = () => 0;
  p._armAutoplayCheck = () => {};
  p._emitState = () => {};
  p.tapPill = { hidden: false };
  p.reportedEmbedKeys = new Set();
  p.cards = [];
  p._showFallbackCard = (t, note) => p.cards.push(note);
  p.reports = [];
  p.onEmbedFailed = (code) => p.reports.push(code);
  p.state = state;
  return p;
}
const realNow = Date.now;
Date.now = () => clock;
try {
  // the swap lands at the room's offset: 100 s into the song, not 0
  for (const code of [101, 150, 2, 5]) {
    const p = makePlayer(radioTrack, 100_000);
    p._onYtError({ data: code }, radioTrack);
    const l = p.ytPlayer.loaded[0];
    check(l?.videoId === B && Math.abs(l.startSeconds - 100) < 0.5 && p.cards.length === 0 && p.reports.length === 0, `radio: error ${code} swaps silently to the second video at the room's 100 s`);
  }
  // time passes between two failures: the third video seeks to the clock then, no restart, no drift
  const p = makePlayer(radioTrack, 100_000);
  p._onYtError({ data: 101 }, radioTrack);
  clock += 7_500;
  p._onYtError({ data: 150 }, radioTrack);
  const third = p.ytPlayer.loaded[1];
  check(third?.videoId === C && Math.abs(third.startSeconds - 107.5) < 0.5, "radio: the third video starts at 107.5 s, where the station is by then");
  clock += 1_000;
  p._onYtError({ data: 101 }, radioTrack);
  check(p.ytPlayer.loaded.length === 2 && p.cards.length === 1 && JSON.stringify(p.reports) === JSON.stringify([101]), "radio: when all three fail, the card shows and the room is told once");
  // a track with one video only fails at once, as before
  const old = { name: "Old", duration_ms: 200000, yt_id: D };
  const q = makePlayer(old, 10_000);
  q._onYtError({ data: 101 }, old);
  check(q.ytPlayer.loaded.length === 0 && q.cards.length === 1, "radio: an older track with one video fails as before");
} finally {
  Date.now = realNow;
}

// a radio track is never reported to the relay, even when this page resolved the very same videos;
// a pasted link's video is not either; a searched song of the same page still is, once
{
  const realFetch = globalThis.fetch;
  const sent = [];
  const E = "eeeeeeeeeee";
  const F = "fffffffffff";
  globalThis.fetch = async (url, init = {}) => {
    const u = String(url);
    if (u.includes("/api/resolve/report")) { sent.push(JSON.parse(init.body)); return new Response(null, { status: 204 }); }
    const id = u.includes("url=") ? E : u.includes("pasted-too") ? E : A;
    const cands = id === A ? [A, B, C] : [E, F];
    return new Response(JSON.stringify({ ytId: id, durationMs: 200000, candidates: cands.map((ytId) => ({ ytId })) }), { status: 200 });
  };
  const settle = () => new Promise((r) => setTimeout(r, 10));
  await resolveSong("https://relay.test", "catalog:deezer:1");
  for (const code of [101, 150, 2, 5]) {
    const p = makePlayer(radioTrack, 1_000);
    p._onYtError({ data: code }, radioTrack);
    p._onYtError({ data: 101 }, radioTrack);
  }
  await settle();
  check(sent.length === 0, `radio: no report is sent for a radio track, though the page resolved its videos (${sent.length})`);
  await resolveLink("https://relay.test", "https://www.youtube.com/watch?v=eeeeeeeeeee");
  await resolveSong("https://relay.test", "catalog:deezer:pasted-too");
  const pasted = { name: "L", duration_ms: 200000, yt_id: E, alts: [F] };
  makePlayer(pasted, 1_000)._onYtError({ data: 101 }, pasted);
  await settle();
  check(sent.length === 0, "report: a pasted video is not reported, even if a search resolved it too");
  const searched = { name: "Song", duration_ms: 200000, yt_id: A, alts: [B, C] };
  const s = makePlayer(searched, 1_000);
  s._onYtError({ data: 101 }, searched);
  s._onYtError({ data: 101 }, searched);
  makePlayer(searched, 1_000)._onYtError({ data: 150 }, searched);
  await settle();
  check(sent.length === 1 && sent[0].videoId === A, `report: a searched song still reports, once across swaps and players (${sent.length})`);
  // a song with one video only: its refusal is told too, once
  globalThis.fetch = async (url, init = {}) => {
    if (String(url).includes("/api/resolve/report")) { sent.push(JSON.parse(init.body)); return new Response(null, { status: 204 }); }
    return new Response(JSON.stringify({ ytId: "ggggggggggg", durationMs: 200000 }), { status: 200 });
  };
  sent.length = 0;
  await resolveSong("https://relay.test", "catalog:deezer:7");
  const lone = { name: "Lone", duration_ms: 200000, yt_id: "ggggggggggg" };
  const l = makePlayer(lone, 1_000);
  l._onYtError({ data: 150 }, lone);
  l._onYtError({ data: 150 }, lone);
  await settle();
  check(l.cards.length === 1 && sent.length === 1 && sent[0].videoId === "ggggggggggg", `report: a one-video song that will not embed is reported once (${sent.length})`);
  // an older radio track (yt_id only) in a radio player: the same video was searched, still no report
  sent.length = 0;
  await resolveSong("https://relay.test", "catalog:deezer:8");
  const legacy = { name: "Legacy", duration_ms: 200000, yt_id: "ggggggggggg" };
  const radioPlayer = makePlayer(legacy, 1_000);
  radioPlayer.radio = true;
  radioPlayer._onYtError({ data: 101 }, legacy);
  await settle();
  check(radioPlayer.cards.length === 1 && sent.length === 0, `radio: a track without yt_ids on the radio is never reported (${sent.length})`);
  globalThis.fetch = realFetch;
}

// wiring, read from the source (line endings normalized): both radio players say they are radio
{
  const read = (f) => readFileSync(new URL(`./public/js/live/${f}`, import.meta.url), "utf8").replace(/\r\n/g, "\n");
  check(/this\.radio = radio === true;/.test(read("player.js")), "player.js: the radio option is kept");
  for (const f of ["radio.js", "waitradio.js"]) check(/new SyncPlayer\([\s\S]{0,300}?radio: true/.test(read(f)), `${f}: its player is a radio player`);
  for (const f of ["rooms.js", "duet.js"]) check(!/radio: true/.test(read(f)), `${f}: its player is not`);
}

console.log(`\ntest-live-radio-fallback: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
