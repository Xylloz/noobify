// Offline tests for the House Radio curator (relay/tools/curate-radio.mjs): its manners
// (stop a source at the first refusal, no retry, cache, budget), its verification (only
// embeddable, right-length, non-live videos), and its arrangement (artists kept apart).
// No network: every request goes to a fake fetch.
//   node relay/test-curator.mjs

import { mkdtempSync, rmSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import {
  PoliteClient, parseEmbed, parseOembed, verifyTrack, arrange, interleaveByArtist, curate, renderManifest,
  rebuildFromManifest, measureStation, MAX_PER_ARTIST,
  CLIENT_NAME, BASE_ARTIST_GAP, MIN_ARTIST_GAP,
} from "./tools/curate-radio.mjs";
import { validateTrack } from "./src/public_room.js";
import * as clock from "./src/radio_clock.js";
import { VIBE_DEFS } from "./src/vibes.js";
import { validateManifest, validateStationManifest } from "./src/house_radio.js";

let passed = 0;
let failed = 0;
const check = (c, msg) => {
  if (c) passed++;
  else {
    failed++;
    console.log("FAIL", msg);
  }
};

const embedHtml = ({ status = "OK", embed = true, seconds = 200, live = false } = {}) =>
  `<html><script>var x = {"embedded_player_response":"{\\"previewPlayabilityStatus\\":{\\"status\\":\\"${status}\\",\\"playableInEmbed\\":${embed}},\\"videoDurationSeconds\\":\\"${seconds}\\"${live ? ',\\"isLiveContent\\":true' : ""}}"}</script></html>`;
const resp = (status, body, url = "") => ({ status, url, text: async () => body });
const fakeFetch = (routes, log) => async (url, init) => {
  log.push({ url, ua: init?.headers?.["user-agent"], cookie: init?.headers?.cookie });
  for (const [re, fn] of routes) if (re.test(url)) return fn(url);
  return resp(404, "");
};
const tmp = () => mkdtempSync(join(tmpdir(), "curator-test-"));
const noSleep = async () => {};

// 1. Parsers.
{
  const ok = parseEmbed(200, embedHtml());
  check(ok.data?.status === "OK" && ok.data.playableInEmbed === true && ok.data.seconds === 200 && !ok.data.live, "parse: embeddable video, 200 s");
  check(parseEmbed(200, embedHtml({ embed: false })).data?.playableInEmbed === false, "parse: playableInEmbed false is read");
  check(parseEmbed(200, embedHtml({ status: "UNPLAYABLE" })).data?.status === "UNPLAYABLE", "parse: unplayable status is read");
  check(parseEmbed(200, embedHtml({ live: true })).data?.live === true, "parse: live content is read");
  check(!!parseEmbed(200, "<html>Sign in to confirm you're not a bot</html>").gate, "parse: bot check is a gate");
  check(!!parseEmbed(200, embedHtml(), "https://consent.youtube.com/m?continue=x").gate, "parse: consent redirect is a gate");
  check(!!parseEmbed(200, "<html>nothing here</html>").gate, "parse: a page without a status is a gate, not a pass");
  check(!!parseEmbed(503, "").gate, "parse: a 503 embed page is a gate");
  check(parseOembed(404, "Not Found").data?.dead === "oembed_404" && parseOembed(401, "").data?.dead === "oembed_401", "parse: oEmbed 401/404 = dead track");
  check(!!parseOembed(500, "").gate && !!parseOembed(200, "<html>").gate, "parse: oEmbed 500 or non-JSON is a gate");
}

// 1b. Review: a 403 may be a bot check (stop the source); no clear "playable in embed"
// answer counts as not playable.
{
  check(!!parseOembed(403, "Forbidden").gate, "parse: oEmbed 403 stops the source (possible bot check)");
  const noFlag = `<html>{"embedded_player_response":"{\\"previewPlayabilityStatus\\":{\\"status\\":\\"OK\\"},\\"videoDurationSeconds\\":\\"200\\"}"}</html>`;
  const p = parseEmbed(200, noFlag);
  check(p.data?.status === "OK" && p.data.playableInEmbed === false, "parse: no playableInEmbed answer counts as not playable");
}

// 2. Manners: one refusal stops the source for the run; no retry, no cookie, plain name.
{
  const dir = tmp();
  const log = [];
  let n = 0;
  const client = new PoliteClient({
    cacheDir: dir, sleep: noSleep,
    fetchImpl: fakeFetch([[/oembed/, () => (++n === 2 ? resp(429, "") : resp(200, '{"title":"T","author_name":"A"}'))], [/embed\//, () => resp(200, embedHtml())]], log),
  });
  const a = await verifyTrack(client, "aaaaaaaaaaa");
  const b = await verifyTrack(client, "bbbbbbbbbbb");
  const c = await verifyTrack(client, "ccccccccccc");
  check(a.ok === true && a.seconds === 200, "manners: first track verified");
  check(b.unchecked && c.unchecked && !b.ok && !c.ok, "manners: after a 429 later tracks are unchecked, never verified");
  check(client.stopped.youtube?.includes("429"), "manners: 429 stops the source");
  check(log.length === 3, `manners: no retry after the 429 (${log.length} requests)`);
  check(log.every((l) => l.ua === CLIENT_NAME && !l.cookie), "manners: one plain client name, no cookie");
  check(!/@|mail/i.test(CLIENT_NAME) && /^[A-Za-z]+\/[0-9.]+ \(\+https:\/\/[a-z.]+\)$/.test(CLIENT_NAME), "manners: the client name is a plain product name and site, no personal detail");
  rmSync(dir, { recursive: true, force: true });
}
{
  const dir = tmp();
  const log = [];
  const client = new PoliteClient({
    cacheDir: dir, sleep: noSleep,
    fetchImpl: fakeFetch([[/oembed/, () => resp(200, '{"title":"T","author_name":"A"}')], [/embed\//, () => resp(200, "<p>Before you continue to YouTube</p>")]], log),
  });
  const a = await verifyTrack(client, "aaaaaaaaaaa");
  const b = await verifyTrack(client, "bbbbbbbbbbb");
  check(!a.ok && a.unchecked && b.unchecked && log.length === 2, `manners: consent wall stops the source at once (${log.length} requests)`);
  rmSync(dir, { recursive: true, force: true });
}
{
  // Cache: a rerun asks nothing twice. Budget: a hard cap per run.
  const dir = tmp();
  const log = [];
  const routes = [[/oembed/, () => resp(200, '{"title":"T","author_name":"A"}')], [/embed\//, () => resp(200, embedHtml())]];
  const c1 = new PoliteClient({ cacheDir: dir, sleep: noSleep, fetchImpl: fakeFetch(routes, log) });
  await verifyTrack(c1, "aaaaaaaaaaa");
  const first = log.length;
  const c2 = new PoliteClient({ cacheDir: dir, sleep: noSleep, fetchImpl: fakeFetch(routes, log) });
  const again = await verifyTrack(c2, "aaaaaaaaaaa");
  check(first === 2 && log.length === 2 && again.ok && c2.cacheHits === 2, "cache: a rerun answers from disk, no request");
  check(readdirSync(dir).length === 2, "cache: one file per answer");
  const c3 = new PoliteClient({ cacheDir: dir, sleep: noSleep, maxRequests: 3, fetchImpl: fakeFetch(routes, log) });
  for (const id of ["bbbbbbbbbbb", "ccccccccccc", "ddddddddddd"]) await verifyTrack(c3, id);
  check(c3.requests === 3 && c3.stopped.youtube === "request budget reached", `budget: stops at the cap (${c3.requests})`);
  const c4 = new PoliteClient({ cacheDir: dir, sleep: noSleep, offline: true, fetchImpl: fakeFetch(routes, log) });
  check((await verifyTrack(c4, "eeeeeeeeeee")).unchecked && c4.requests === 0, "offline: nothing cached means unchecked, no request");
  rmSync(dir, { recursive: true, force: true });
}
{
  // Pause between requests to one host.
  const dir = tmp();
  const waits = [];
  const client = new PoliteClient({
    cacheDir: dir, sleep: async (ms) => { waits.push(ms); },
    fetchImpl: fakeFetch([[/oembed/, () => resp(200, '{"title":"T","author_name":"A"}')], [/embed\//, () => resp(200, embedHtml())]], []),
  });
  await verifyTrack(client, "aaaaaaaaaaa");
  check(waits.length === 1 && waits[0] > 1_000, `manners: pauses between requests (${waits.map((w) => Math.round(w)).join(",")} ms)`);
  rmSync(dir, { recursive: true, force: true });
}

// 3. Verification outcomes: only embeddable, 90-600 s, not live.
{
  const cases = [
    [{}, true, "embeddable 200 s"],
    [{ embed: false }, false, "embedding disabled"],
    [{ status: "UNPLAYABLE" }, false, "unplayable"],
    [{ status: "LOGIN_REQUIRED" }, false, "age or login wall"],
    [{ seconds: 45 }, false, "too short"],
    [{ seconds: 3_600 }, false, "too long (a mix)"],
    [{ seconds: 0 }, false, "no length"],
    [{ live: true }, false, "live content"],
  ];
  for (const [opt, want, what] of cases) {
    const dir = tmp();
    const client = new PoliteClient({ cacheDir: dir, sleep: noSleep, fetchImpl: fakeFetch([[/oembed/, () => resp(200, '{"title":"T","author_name":"A"}')], [/embed\//, () => resp(200, embedHtml(opt))]], []) });
    const v = await verifyTrack(client, "aaaaaaaaaaa");
    check(v.ok === want && !v.unchecked, `verify: ${what} -> ${want ? "kept" : "dropped (" + v.why + ")"}`);
    rmSync(dir, { recursive: true, force: true });
  }
  const dir = tmp();
  const client = new PoliteClient({ cacheDir: dir, sleep: noSleep, fetchImpl: fakeFetch([[/oembed/, () => resp(404, "Not Found")]], []) });
  const v = await verifyTrack(client, "aaaaaaaaaaa");
  check(!v.ok && v.why === "oembed_404" && client.requests === 1, "verify: deleted video dropped after oEmbed alone");
  check((await verifyTrack(client, "not an id")).why === "bad_id" && client.requests === 1, "verify: a malformed id is never requested");
  rmSync(dir, { recursive: true, force: true });
}

// 4. Arrangement: artists at least BASE_ARTIST_GAP apart in the base order, around the wrap,
// and at least MIN_ARTIST_GAP apart after the real daily shuffle.
{
  const t = [];
  for (let a = 0; a < 70; a++) for (let k = 0; k < (a < 25 ? 3 : 1); k++) t.push({ artistKey: "a" + a, yt: `${a}-${k}` });
  const { order, dropped } = arrange(interleaveByArtist(t, 3));
  const n = order.length;
  let minBase = Infinity;
  for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) {
    if (order[i].artistKey === order[j].artistKey) minBase = Math.min(minBase, j - i, n - j + i);
  }
  check(minBase >= BASE_ARTIST_GAP, `arrange: base order keeps artists >= ${BASE_ARTIST_GAP} apart incl. wrap (min ${minBase}, ${n} kept, ${dropped.length} dropped)`);
  check(n + dropped.length === t.length, "arrange: every track is kept or reported dropped");
  const tracks = order.map((o) => ({ name: o.yt, artists: o.artistKey, duration_ms: 200_000, yt_id: "abcdefghijk" }));
  let minShuffled = Infinity;
  for (let day = 20_000; day < 20_030; day++) {
    const ord = clock.dailyOrder(tracks.length, "study", day);
    const seq = [...ord, ...ord].map((i) => tracks[i].artists);
    const last = new Map();
    seq.forEach((a, i) => { if (last.has(a)) minShuffled = Math.min(minShuffled, i - last.get(a)); last.set(a, i); });
  }
  check(minShuffled >= MIN_ARTIST_GAP, `arrange: >= ${MIN_ARTIST_GAP} songs between one artist's songs after 30 daily shuffles (min ${minShuffled})`);
  const few = arrange([{ artistKey: "x", yt: 1 }, { artistKey: "x", yt: 2 }, { artistKey: "y", yt: 3 }]);
  check(few.order.length === 2 && few.dropped.length === 1, "arrange: a tiny station drops the repeat it cannot space out");
}

// 4b. Review: every credited artist counts for the limit of 3 and the gap of 15.
{
  // "R" is the second artist on many songs: counting only first artists let 6 through.
  const t = [];
  for (let i = 0; i < 6; i++) t.push({ artistKey: `lead${i}`, artistKeys: [`lead${i}`, "r"], yt: `r${i}` });
  for (let a = 0; a < 60; a++) t.push({ artistKey: `solo${a}`, artistKeys: [`solo${a}`], yt: `s${a}` });
  const per = new Map();
  const kept = [];
  for (const c of t) {
    const ks = c.artistKeys;
    if (ks.some((k) => (per.get(k) || 0) >= MAX_PER_ARTIST)) continue;
    for (const k of ks) per.set(k, (per.get(k) || 0) + 1);
    kept.push(c);
  }
  const { order } = arrange(kept);
  const pos = order.map((o, i) => (o.artistKeys.includes("r") ? i : -1)).filter((i) => i >= 0);
  let minGap = Infinity;
  for (let i = 1; i < pos.length; i++) minGap = Math.min(minGap, pos[i] - pos[i - 1]);
  if (pos.length > 1) minGap = Math.min(minGap, order.length - pos.at(-1) + pos[0]);
  check(pos.length <= MAX_PER_ARTIST && minGap >= BASE_ARTIST_GAP, `artists: a featured artist is limited and spaced too (${pos.length} songs, min gap ${minGap})`);

  const mani = { stations: [{ id: "hype", tracks: [
    ...Array.from({ length: 6 }, (_, i) => ({ name: `Feat ${i}`, artists: `Lead ${i}, Rudi`, duration_ms: 200_000, yt_id: `ftfeat${String(i).padStart(5, "0")}`, placeholder: false })),
    ...Array.from({ length: 60 }, (_, i) => ({ name: `Solo ${i}`, artists: `Solo Artist ${i}`, duration_ms: 200_000, yt_id: `soloxx${String(i).padStart(5, "0")}`, placeholder: false })),
  ] }] };
  const rb = rebuildFromManifest(mani, clock);
  const m = measureStation(rb.result.hype, "hype", clock);
  check(m.max_per_artist <= MAX_PER_ARTIST && rb.report.hype.dropped.artist_limit === 3, `rebuild: the shared artist is cut to ${MAX_PER_ARTIST} (dropped ${rb.report.hype.dropped.artist_limit})`);
  check(m.min_artist_gap >= MIN_ARTIST_GAP, `rebuild: every credited artist is >= ${MIN_ARTIST_GAP} songs apart over a week of daily shuffles (min ${m.min_artist_gap})`);
  check(rb.result.hype.every((t) => mani.stations[0].tracks.some((o) => o.yt_id === t.yt_id && o.duration_ms === t.duration_ms)), "rebuild: only removes tracks, never adds one");
}
{
  // A label damaged at the source is dropped; real stylised names with digits are kept.
  const { looksDamaged } = await import("./tools/curate-radio.mjs");
  check(typeof looksDamaged === "function" && looksDamaged("Galantis Dilshadilu07celebrity's"), "damaged: letters, two digits and letters in one word are caught");
  check(!["6lack", "C7osure (You Like)", "STAR6IXSE7EN", "Three 6 Mafia, 8Ball & MJG", "blink-182", "Sum 41", "U2"].some(looksDamaged), "damaged: real names with digits are kept");
  const mani = { stations: [{ id: "club", tracks: [
    { name: "Hunter", artists: "Galantis Dilshadilu07celebrity's", duration_ms: 204_000, yt_id: "damagedxx01", placeholder: false },
    ...Array.from({ length: 40 }, (_, i) => ({ name: `Solo ${i}`, artists: `Solo Artist ${i}`, duration_ms: 200_000, yt_id: `soloyy${String(i).padStart(5, "0")}`, placeholder: false })),
  ] }] };
  const rb = rebuildFromManifest(mani, clock);
  check(!rb.result.club.some((t) => t.yt_id === "damagedxx01") && rb.report.club.dropped.damaged_label === 1, "damaged: the rebuild drops a damaged label and reports it");
}

// 5. End to end on fakes: only verified tracks reach the manifest; a stopped source leaves
// a station honest (placeholders, 0 verified), never filled with unchecked tracks.
{
  const dir = tmp();
  const rows = [];
  for (let i = 0; i < 40; i++) rows.push({ yt: { value: `vid${String(i).padStart(8, "0")}` }, songLabel: { value: `Song ${i}` }, performerLabel: { value: `Artist ${i % 20}` }, song: { value: `http://www.wikidata.org/entity/Q${i}` } });
  rows.push({ yt: { value: "vidprofanex" }, songLabel: { value: "Shitty Song" }, performerLabel: { value: "Y" }, song: { value: "x/Q8" } });
  rows.push({ yt: { value: "vid00000001" }, songLabel: { value: "Song 1" }, performerLabel: { value: "Q6060" }, song: { value: "x/Q1" } });
  rows.push({ yt: { value: "vidbadbadba" }, songLabel: { value: "videoplayback mime=audio" }, performerLabel: { value: "Z" }, song: { value: "x/Q9" } });
  rows.push({ yt: { value: "viddamaged1" }, songLabel: { value: "Hunter" }, performerLabel: { value: "Galantis Dilshadilu07celebrity's" }, song: { value: "x/Q10" } });
  const dead = new Set(["vid00000003", "vid00000007"]);
  const routes = [
    [/query\.wikidata/, () => resp(200, JSON.stringify({ results: { bindings: rows } }))],
    [/oembed/, (u) => (dead.has(decodeURIComponent(u).match(/v=([\w-]{11})/)[1]) ? resp(404, "") : resp(200, '{"title":"T","author_name":"A"}'))],
    [/embed\//, (u) => resp(200, embedHtml({ embed: !u.endsWith("vid00000005") }))],
  ];
  const log = [];
  const client = new PoliteClient({ cacheDir: dir, sleep: noSleep, fetchImpl: fakeFetch(routes, log) });
  const { containsBlockedWord } = await import("./src/moderation.js");
  const { result, report } = await curate({ client, stations: ["study"], target: 100, validateTrack, blockedWord: containsBlockedWord, clock });
  const ids = result.study.map((t) => t.yt_id);
  check(!ids.includes("vid00000003") && !ids.includes("vid00000007") && !ids.includes("vid00000005"), "e2e: dead and non-embeddable videos are not in the station");
  check(!ids.includes("vidbadbadba") && report.study.dropped.title_media_url_forbidden === 1, "e2e: a media-URL title is dropped by the relay's own validator");
  check(!ids.includes("vidprofanex") && report.study.dropped.title_profanity === 1, "e2e: a profane title is dropped (strangers listen together)");
  check(!ids.includes("viddamaged1") && report.study.dropped.damaged_label === 1, "e2e: a label damaged at the source is dropped");
  check(result.study.every((t) => !/(^|, )Q\d+(,|$)/.test(t.artists)), "e2e: unresolved Wikidata ids never appear as artists");
  check(report.study.dropped.oembed_404 === 2 && report.study.dropped.embed_disabled === 1, "e2e: drop reasons are counted");
  check(result.study.every((t) => t.placeholder === false && t.duration_ms === 200_000), "e2e: kept tracks carry the verified length");
  check(report.study.verified === result.study.length && report.study.artists > 0 && report.study.min_repeat_hours > 0, `e2e: report counts (${report.study.verified} verified, ${report.study.artists} artists, ${report.study.min_repeat_hours} h)`);
  check(!log.some((l) => /googlevideo|videoplayback|\.m3u8|\/videoplayback/.test(l.url)), "e2e: no audio or video address is ever requested");
  check(log.every((l) => /^https:\/\/(query\.wikidata\.org|www\.youtube\.com\/(oembed|embed\/))/.test(l.url)), "e2e: only the documented public endpoints are asked");

  const placeholders = Object.fromEntries(VIBE_DEFS.map((v) => [v.id, [{ name: "Placeholder", artists: "None", duration_ms: 200_000, yt_id: "abcdefghijk", placeholder: true }]]));
  const src = renderManifest({ study: result.study }, VIBE_DEFS, placeholders, "2026-12-12");
  const mod = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));
  const m = mod.DEFAULT_RADIO_MANIFEST;
  check(m.approved === false && m.stations.length === 6, "manifest: six stations, waiting for owner approval");
  check(m.stations.find((s) => s.id === "study").tracks.length === result.study.length && m.stations.find((s) => s.id === "hype").tracks.every((t) => t.placeholder === true), "manifest: a station without verified tracks keeps placeholders");
  check(validateStationManifest(m.stations.find((s) => s.id === "study")).ok === true, "manifest: a curated station passes the relay's station validator");
  const vm = validateManifest(m);
  check(vm.ok === false && vm.errors.every((e) => /approved|placeholder/.test(e)), `manifest: the whole manifest is refused only for approval and placeholders (${vm.errors.length} errors)`);

  const stoppedDir = tmp();
  const c2 = new PoliteClient({ cacheDir: stoppedDir, sleep: noSleep, fetchImpl: fakeFetch([[/query\.wikidata/, () => resp(429, "")]], []) });
  const r2 = await curate({ client: c2, stations: ["hype"], target: 100, validateTrack, clock });
  check(r2.result.hype.length === 0 && r2.report.hype.source_stopped && r2.report.hype.verified === 0, "e2e: a stopped seed source reports 0 verified, honestly");
  rmSync(dir, { recursive: true, force: true });
  rmSync(stoppedDir, { recursive: true, force: true });
}

console.log(`\ncurator: ${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
