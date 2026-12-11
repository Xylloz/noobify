// House Radio tests (no network, deterministic fake clock):
// - Flag-off 404 parity.
// - Default shipped manifest contains clearly marked placeholders and refuses to start!
// - Manifest validator rejects unapproved manifests, placeholder tracks, bad yt_id, >10m tracks.
// - Approved owner-supplied manifest starts cleanly across all 5 stations.
// - Deterministic clock-based schedule (zero cost when empty, exact track/start/position).
// - Guest queueing and vote-skip when listeners are inside; resets cleanly when empty.
//   node relay/test-house-radio.mjs

import worker from "./src/index.js";
import { DEFAULT_RADIO_MANIFEST } from "./src/house_radio_manifest.js";
import {
  STATION_IDS,
  validateManifest,
  validateStationManifest,
  computeSchedulePosition,
  HouseRadioStation,
} from "./src/house_radio.js";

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

// Synthetic test-only valid manifest (strictly test fixtures with synthetic 11-char IDs).
function makeTestApprovedManifest() {
  const mkTracks = (prefix) => [
    { name: `${prefix} Track A`, artists: "Test Artist 1", duration_ms: 120_000, yt_id: `${prefix}000001`.slice(0, 11).padEnd(11, "A") },
    { name: `${prefix} Track B`, artists: "Test Artist 2", duration_ms: 180_000, yt_id: `${prefix}000002`.slice(0, 11).padEnd(11, "B") },
  ];
  return {
    version: 1,
    approved: true,
    stations: [
      { id: "chill", title: "Chill / Study Lo-Fi", tag: "chill", tracks: mkTracks("testCH") },
      { id: "house", title: "House / Club", tag: "house", tracks: mkTracks("testHO") },
      { id: "hiphop", title: "Hip-Hop", tag: "hiphop", tracks: mkTracks("testHH") },
      { id: "citypop", title: "City Pop / Late Night", tag: "citypop", tracks: mkTracks("testCP") },
      { id: "phonk", title: "Phonk / High Energy", tag: "phonk", tracks: mkTracks("testPH") },
    ],
  };
}

// 1. Flag off: 404 parity.
{
  const r = await worker.fetch(new Request("https://relay.example/api/radio"), { PUBLIC_ROOMS_ENABLED: "0" });
  check(r.status === 404 && (await r.text()) === "noobify listen-along relay\n", "flag off: GET /api/radio returns exact 404");
}

// 2. Shipped placeholder manifest: 5 stations present, validator flags placeholders, station refuses to start!
{
  check(DEFAULT_RADIO_MANIFEST.stations.length === 5, "default manifest defines all 5 stations");
  const v = validateManifest(DEFAULT_RADIO_MANIFEST);
  check(!v.ok && v.hasPlaceholders === true, "validator flags default manifest as containing placeholders");

  const st = new HouseRadioStation(DEFAULT_RADIO_MANIFEST.stations[0], { approved: false });
  const startRes = st.start();
  check(!startRes.ok && startRes.error === "placeholder_manifest", "station refuses to start on placeholder manifest");
  check(!st.currentState(fakeNow, 0).ok, "unstarted station refuses to serve currentState");

  // Even if someone flips approved: true without replacing placeholders, station still refuses!
  const sneaky = new HouseRadioStation(DEFAULT_RADIO_MANIFEST.stations[0], { approved: true });
  check(!sneaky.start().ok && sneaky.start().error === "placeholder_manifest", "station refuses to start even if approved=true when tracks are placeholders");

  // HTTP route returns 503 on placeholder station, and GET /api/radio reports ready=false.
  const env = { PUBLIC_ROOMS_ENABLED: "1" };
  const listRes = await (await worker.fetch(new Request("https://relay.example/api/radio"), env)).json();
  check(listRes.approved === false && listRes.stations.length === 5 && listRes.stations.every((s) => s.ready === false && s.reason === "placeholder_manifest"), "GET /api/radio reports all 5 placeholder stations not ready");
  const stRes = await worker.fetch(new Request("https://relay.example/api/radio/chill"), env);
  check(stRes.status === 503 && (await stRes.json()).error === "placeholder_manifest", "GET /api/radio/chill refuses to start with 503 placeholder_manifest");
}

// 3. Validator rejects malformed tracks / unapproved manifest.
{
  const badDur = validateStationManifest({
    id: "chill",
    title: "Chill",
    tag: "chill",
    tracks: [{ name: "Too Long", artists: "X", duration_ms: 700_000, yt_id: "abcdefghijk" }],
  });
  check(!badDur.ok, "validator rejects radio track over 10 minutes");

  const unapproved = makeTestApprovedManifest();
  unapproved.approved = false;
  check(!validateManifest(unapproved).ok, "validator rejects manifest without approved: true");
}

// 4. Approved manifest: deterministic clock schedule (zero cost when empty).
{
  const approved = makeTestApprovedManifest();
  check(validateManifest(approved).ok, "approved manifest with valid tracks passes validator");

  // Station total = 120s + 180s = 300s (300_000 ms).
  const tracks = approved.stations[0].tracks;
  const p0 = computeSchedulePosition(tracks, 0, 0);
  const p1 = computeSchedulePosition(tracks, 60_000, 0);
  const p2 = computeSchedulePosition(tracks, 150_000, 0);
  const pWrap = computeSchedulePosition(tracks, 300_000, 0);
  check(p0.index === 0 && p0.position_ms === 0 && p0.start === 0, "clock t=0 plays track 0 at 0ms");
  check(p1.index === 0 && p1.position_ms === 60_000 && p1.start === 0, "clock t=60s plays track 0 at 60s with exact start=0");
  check(p2.index === 1 && p2.position_ms === 30_000 && p2.start === 120_000, "clock t=150s plays track 1 at 30s with exact start=120s");
  check(pWrap.index === 0 && pWrap.position_ms === 0 && pWrap.start === 300_000, "clock wraps deterministically at total duration");

  // HTTP route serves live deterministic state for approved manifest.
  const env = { PUBLIC_ROOMS_ENABLED: "1", RADIO_MANIFEST: approved };
  const res = await worker.fetch(new Request("https://relay.example/api/radio/citypop"), env);
  const data = await res.json();
  check(res.status === 200 && data.ok === true && data.source === "schedule" && data.now.playing === true, "GET /api/radio/<id> serves live deterministic schedule when approved");
}

// 5. Guest queueing and vote-skip when listeners are inside; clears when empty.
{
  const approved = makeTestApprovedManifest();
  const st = new HouseRadioStation(approved.stations[0], { approved: true, epochMs: 0 });
  check(st.start().ok, "approved station starts");

  const g1 = { id: "g1", name: "Alice", role: "listener", ipHash: "h1" };
  const g2 = { id: "g2", name: "Bob", role: "listener", ipHash: "h2" };

  // Empty station rejects guest queue.
  check(!(await st.enqueueGuest(g1, { name: "Guest Song", duration_ms: 90_000, yt_id: "guestTrack1" }, fakeNow, 0)).ok, "empty station does not accept guest queue");

  // With 2 listeners inside: guest queues a track -> plays guest track!
  const q1 = await st.enqueueGuest(g1, { name: "Guest Song 1", duration_ms: 90_000, yt_id: "guestTrack1" }, fakeNow, 2);
  check(q1.ok, "guest can enqueue track when listeners are inside");
  const cur1 = st.currentState(fakeNow, 2);
  check(cur1.source === "guest_queue" && cur1.now.track.name === "Guest Song 1", "station plays guest queued track");

  // Vote-skip in 2-listener station (ceil(2*0.5)=1): skips guest track back to schedule.
  const vs1 = st.voteSkip(g2, 2, fakeNow + 5000);
  check(vs1.ok && vs1.skipped === true && vs1.state.source === "schedule", "vote-skip skips guest track and resumes schedule");

  // Vote-skip on scheduled track advances to next scheduled track!
  const beforeIdx = vs1.state.index;
  const vs2 = st.voteSkip(g1, 2, fakeNow + 6000);
  check(vs2.ok && vs2.skipped === true && vs2.state.index !== beforeIdx, "vote-skip advances scheduled radio track");

  // When station becomes empty, transient overrides reset to zero-cost deterministic clock.
  const emptyState = st.currentState(fakeNow + 10_000, 0);
  check(emptyState.source === "schedule" && st.scheduleSkipOffsetMs === 0 && st.guestPlaying === null, "empty station resets overrides to pure clock schedule");
}

console.log(`\nhouse-radio: ${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
