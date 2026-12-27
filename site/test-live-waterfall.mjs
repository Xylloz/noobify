// The embed waterfall in the browser's player and the pasted-link box, no browser, no network:
// a video the embed refuses (101, 150, also 2, 5) is swapped for the song's next verified one at
// once, each at most once per track, late errors of the video left are ignored, and only when all
// have failed does the song count as unplayable.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { createWaterfall, candidateIds, SWAP_ERROR_CODES, MAX_ATTEMPTS } from "./public/js/live/waterfall.js";
import { SyncPlayer } from "./public/js/live/player.js";
import { altsOf } from "./public/js/live/omnibox.js";
import { resolveSong, resolveLink, reportEmbedRefusal } from "./public/js/live/relay.js";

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
const track = { name: "Song", yt_id: A, alts: [B, C] };

check(JSON.stringify(candidateIds(track)) === JSON.stringify([A, B, C]) && MAX_ATTEMPTS === 3, "candidates: the picked video first, then its alternatives, three at most");
check(JSON.stringify(candidateIds({ yt_id: A, alts: [A, B, "bad", B, C, D] })) === JSON.stringify([A, B, C]), "candidates: repeats, malformed ids and a fourth are dropped");
check(candidateIds({ name: "x" }).length === 0 && candidateIds(null).length === 0, "candidates: a track with no video has none");
check([101, 150, 2, 5].every((c) => SWAP_ERROR_CODES.has(c)), "errors that swap: 101, 150, 2 and 5");

// a fake YouTube player and a SyncPlayer made without a page
function fakePlayer(state) {
  return {
    loaded: [],
    cued: [],
    getVideoData: () => ({ video_id: state.video }),
    loadVideoById({ videoId }) { this.loaded.push(videoId); state.video = videoId; },
    cueVideoById({ videoId }) { this.cued.push(videoId); state.video = videoId; },
    destroy() {},
  };
}
function makePlayer(tr, { playing = true } = {}) {
  const p = Object.create(SyncPlayer.prototype);
  const state = { video: tr.yt_id };
  p.destroyed = false;
  p.ytPlayer = fakePlayer(state);
  p.ytReady = true;
  p.now = { playing, start: Date.now() - 5000, track: tr };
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

{
  const p = makePlayer(track);
  const t0 = performance.now();
  p._onYtError({ data: 101 }, track);
  const ms = performance.now() - t0;
  check(JSON.stringify(p.ytPlayer.loaded) === JSON.stringify([B]) && p.cards.length === 0 && p.reports.length === 0, "player: error 101 loads the second video at once, with no card and no report");
  check(ms < 400, `player: the swap takes ${ms.toFixed(1)} ms (under 400)`);
  check(p._wf.current(p.currentTrackKey) === B && p.loadedYtId === B, "player: the song now stands on the second video, so a room update does not bring the failed one back");
  p._onYtError({ data: 150 }, track);
  check(JSON.stringify(p.ytPlayer.loaded) === JSON.stringify([B, C]) && p.cards.length === 0, "player: error 150 on the second loads the third");
  p._onYtError({ data: 101 }, track);
  check(p.ytPlayer.loaded.length === 2 && p.cards.length === 1 && /can't play here/.test(p.cards[0]) && JSON.stringify(p.reports) === JSON.stringify([101]) && p.ytError === 101, "player: when the third fails too, the card says it can't play here and the room is told once");
  check(p._wf.current(p.currentTrackKey) === C && JSON.stringify(p._wf.tried) === JSON.stringify([A, B, C]), "player: every video was tried exactly once, and it stays on the last");
  p._onYtError({ data: 101 }, track);
  p._onYtError({ data: 150 }, track);
  check(p.ytPlayer.loaded.length === 2 && p.reports.length === 1 && p.cards.length === 1, "player: errors after the end change nothing: no loop, no second report");
}
{
  // 2 and 5 swap too
  for (const code of [2, 5]) {
    const p = makePlayer(track);
    p._onYtError({ data: code }, track);
    check(p.ytPlayer.loaded[0] === B, `player: error ${code} swaps`);
  }
}
{
  // a late error of the video just left is ignored: it does not burn the new video
  const p = makePlayer(track);
  p._onYtError({ data: 101 }, track);
  p.state.video = A; // the player still names the old video: the error was its
  p._onYtError({ data: 150 }, track);
  p.state.video = B;
  check(p.ytPlayer.loaded.length === 1 && JSON.stringify(p._wf.tried) === JSON.stringify([A]), "player: a late error naming the video left is ignored");
  // the same error repeated within a moment of the swap, from a player that does not say which video
  const q = makePlayer(track);
  q.ytPlayer.getVideoData = () => ({});
  q._onYtError({ data: 150 }, track);
  q._onYtError({ data: 150 }, track);
  check(q.ytPlayer.loaded.length === 1 && JSON.stringify(q._wf.tried) === JSON.stringify([A]), "player: the same error again at once is the old video saying it twice");
}
{
  // errors of another track are ignored; a new track starts over
  const p = makePlayer(track);
  const wf = p._wf;
  const oldKey = p.currentTrackKey;
  const next = { name: "Next", yt_id: D, alts: [] };
  p.currentTrackKey = `${D}:1`;
  wf.begin(p.currentTrackKey, next);
  check(wf.onError(oldKey, 101, A).action === "ignore", "waterfall: an error for the previous track is ignored");
  p.ytPlayer = fakePlayer({ video: D });
  p._onYtError({ data: 101 }, next);
  check(p.cards.length === 1 && p.reports.length === 1 && p.ytPlayer.loaded.length === 0, "player: a song with one video only fails at once, as before");
}
{
  // a paused room is cued, not played
  const p = makePlayer(track, { playing: false });
  p._onYtError({ data: 101 }, track);
  check(p.ytPlayer.cued[0] === B && p.ytPlayer.loaded.length === 0, "player: a paused song is cued on the next video, not started");
}
{
  // an error that is not an embed refusal does not walk the list
  const wf = createWaterfall();
  wf.begin("k", track);
  const v = wf.onError("k", 3, A);
  check(v.action === "fail" && wf.tried.length === 0, "waterfall: an unrelated error code is not swapped on");
}

{
  // a fast repeat of the same code on the second video, which the player confirms is loaded, is a real failure
  const wf = createWaterfall();
  wf.begin("k", track);
  const first = wf.onError("k", 101, A, 1000);
  const second = wf.onError("k", 101, B, 1050);
  check(first.action === "swap" && second.action === "swap" && second.ytId === C, "waterfall: the same error 50 ms later on the confirmed-loaded second video moves on to the third");
  const wf2 = createWaterfall();
  wf2.begin("k", track);
  wf2.onError("k", 101, A, 1000);
  check(wf2.onError("k", 101, null, 1050).action === "ignore", "waterfall: with no loaded video named, the same error within 150 ms is still the old one repeating");
}
{
  // after every video failed, the same song updated again (reconnect, pause, resume) keeps the card
  const p = makePlayer({ name: "S", yt_id: A, alts: [] });
  p.trackEl = { textContent: "" };
  p.artistEl = { textContent: "" };
  p._setStatus = () => {};
  p._tick = () => {};
  let shown = 0;
  p._showCoverCard = () => shown++;
  let played = 0;
  p._playYouTube = () => played++;
  p._onYtError({ data: 150 }, p.now.track);
  const before = p.cards.length;
  p.setNow({ ...p.now, playing: false });
  p.setNow({ ...p.now, playing: true });
  check(before === 1 && p.ytError === 150 && shown === 0 && played === 0 && p.cards.length === 1, "player: a later update of the same song after every video failed leaves the failure and its card alone");
  const other = { name: "T", yt_id: D, alts: [] };
  p.setNow({ playing: true, start: p.now.start + 1, track: other });
  check(played === 1, "player: a different song plays again");
}

// the report back to the relay: one, fire and forget, only for /api/resolve?id= results
{
  const realFetch = globalThis.fetch;
  const sent = [];
  globalThis.fetch = async (url, init = {}) => {
    const u = String(url);
    if (u.includes("/api/resolve/report")) { sent.push({ url: u, init }); return new Response(null, { status: 204 }); }
    if (u.includes("url=")) return new Response(JSON.stringify({ ytId: D, durationMs: 200000, title: "L", artist: "", candidates: [{ ytId: D, kind: "altAudio" }] }), { status: 200 });
    return new Response(JSON.stringify({ ytId: A, durationMs: 200000, candidates: [{ ytId: A, kind: "record" }, { ytId: B, kind: "officialVideo" }, { ytId: C, kind: "altAudio" }] }), { status: 200 });
  };
  const relay = "https://relay.test";
  await resolveSong(relay, "catalog:deezer:42");
  const p = makePlayer(track);
  p._onYtError({ data: 101 }, track);
  p._onYtError({ data: 150 }, track);
  await new Promise((r) => setTimeout(r, 10));
  check(sent.length === 1, `report: two swaps of one song send exactly one report (${sent.length})`);
  const body = JSON.parse(sent[0].init.body);
  check(sent[0].init.method === "POST" && body.key === "catalog:deezer:42" && body.videoId === A && body.code === 101 && Object.keys(body).sort().join() === "code,key,videoId", "report: POST {key, videoId, code} and nothing else");
  check(sent[0].init.credentials === "omit" && sent[0].url === `${relay}/api/resolve/report`, "report: no credentials, to the relay that resolved it");
  check(reportEmbedRefusal(A, 150) === false && sent.length === 1, "report: a later refusal of the same song in this page load sends nothing");
  // other codes do not report; a second song does
  await resolveSong(relay, "catalog:deezer:43");
  check(reportEmbedRefusal(A, 100) === false && reportEmbedRefusal(A, 2) === false, "report: only 101 and 150");
  // a pasted link stays a pasted link
  await resolveLink(relay, "https://www.youtube.com/watch?v=ddddddddddd");
  const linkTrack = { name: "L", yt_id: D, alts: [] };
  const q = makePlayer({ name: "L", yt_id: D, alts: [A] });
  q._onYtError({ data: 150 }, linkTrack);
  await new Promise((r) => setTimeout(r, 10));
  check(reportEmbedRefusal(D, 101) === false && sent.length === 1, "report: a pasted link's video is never reported");
  globalThis.fetch = realFetch;
}

// what the box passes on from a resolve answer
check(JSON.stringify(altsOf({ ytId: A, candidates: [{ ytId: A, kind: "record" }, { ytId: B, kind: "officialVideo" }, { ytId: C, kind: "altAudio" }, { ytId: D }] })) === JSON.stringify([B, C]), "omnibox: a picked song carries the other two verified videos, never the first, never more than two");
check(altsOf({ ytId: A }).length === 0 && altsOf(null).length === 0 && altsOf({ ytId: A, candidates: [{ ytId: "x'y" }] }).length === 0, "omnibox: no candidates or a malformed one gives none");

// wiring, read from the source (line endings normalized)
{
  const read = (rel) => readFileSync(fileURLToPath(new URL(rel, import.meta.url)), "utf8").replace(/\r\n/g, "\n");
  const player = read("./public/js/live/player.js");
  const omni = read("./public/js/live/omnibox.js");
  check(/onError: \(ev\) => this\._onYtError\(ev, track\)/.test(player) && /this\._wf\.begin\(key, tr\)/.test(player), "player.js: the IFrame error goes to the waterfall, and a new track begins it");
  check(!/probeYouTubeInfo/.test(omni) && /resolveLink\(relay, `https:\/\/www\.youtube\.com\/watch\?v=\$\{link\.yt_id\}`\)/.test(omni), "omnibox.js: a pasted link is checked by the relay by its id alone, not read from the player");
  check(/Open in Noobify Desktop/.test(omni) && /saySendToDesktop\("That link can't be played here\."\)/.test(omni), "omnibox.js: a refused link offers Open in Noobify Desktop");
}

console.log(`\ntest-live-waterfall: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
