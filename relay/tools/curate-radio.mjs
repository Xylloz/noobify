// Offline House Radio curator: builds the six-station manifest from public metadata and
// keeps only tracks verified embeddable. Run by hand; the relay never runs this and makes
// none of these requests: it only reads the finished manifest.
//
//   nice -n 10 node relay/tools/curate-radio.mjs --cache <dir> [--max-requests 1500]
//        [--target 160] [--stations study,hype] [--offline] [--out <manifest.js>] [--report <file.json>]
//
// Sources (public, documented, no account, no key):
//   - Wikidata SPARQL (query.wikidata.org): songs by genre that carry a YouTube video id
//     (P1651), their performers and titles. Deezer and MusicBrainz were not needed: they do
//     not carry YouTube ids, and every candidate must be checked against YouTube itself.
//   - YouTube oEmbed: 200 = exists and public; 401/403/404 = dead.
//   - YouTube embed page (/embed/<id>): previewPlayabilityStatus must be OK and playable in
//     an embed; videoDurationSeconds gives the length (0 or missing = live or unknown).
// It never fetches audio or video.
//
// Manners: one request at a time with a pause per host, a plain client name, every answer
// cached on disk (a rerun asks nothing twice), a hard cap on requests per run. At the first
// sign of a bot check, a consent wall, a 429, or any other refusal, that source is stopped
// for the rest of the run: no retry, no other address, no cookies, no other client name.
// Too few tracks is an acceptable result; an unverified track is never written as verified.

import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";

export const CLIENT_NAME = "NoobifyRadioCurator/0.6 (+https://noobify.xyz)";
export const PAUSE_MS = { wikidata: 2_000, youtube: 1_500 };
export const MIN_SEC = 90;
export const MAX_SEC = 600;
export const MAX_PER_ARTIST = 3;
export const MIN_ARTIST_GAP = 15;
// The daily shuffle moves a track less than one block (radio_clock SHUFFLE_BLOCK = 8) each
// way, so the base order keeps artists 15 + 2*(8-1) apart to stay >= 15 after shuffling.
export const BASE_ARTIST_GAP = 29;

export const STATION_GENRES = {
  study: ["lo-fi hip hop", "chillhop", "chillwave", "downtempo", "trip hop", "instrumental hip hop", "nu jazz", "lo-fi music", "ambient music", "jazz rap"],
  afterhours: ["contemporary R&B", "neo soul", "alternative R&B", "soul music", "quiet storm", "rhythm and blues", "funk"],
  hiphop: ["hip hop music", "pop rap", "trap music", "cloud rap", "emo rap", "conscious hip hop", "alternative hip hop", "gangsta rap", "Southern hip hop"],
  club: ["house music", "deep house", "electronic dance music", "synth-pop", "electropop", "progressive house", "future bass", "French house", "electro house", "synthwave", "techno", "dance-pop"],
  indie: ["indie rock", "indie pop", "alternative rock", "city pop", "dream pop", "shoegaze", "indie folk", "garage rock revival", "post-punk revival", "J-pop"],
  hype: ["phonk", "drift phonk", "drum and bass", "hyperpop", "dubstep", "hardstyle", "brostep", "liquid funk", "video game music", "electronic rock", "nu metal"],
};

const BOT_GATE = /not a bot|captcha|unusual traffic|sign in to confirm|consent\.youtube\.com|before you continue/i;

// ---------- polite client ----------

export class PoliteClient {
  constructor({ cacheDir, maxRequests = 1500, fetchImpl = globalThis.fetch, sleep = (ms) => new Promise((r) => setTimeout(r, ms)), offline = false, log = () => {} }) {
    this.cacheDir = cacheDir;
    this.maxRequests = maxRequests;
    this.fetchImpl = fetchImpl;
    this.sleep = sleep;
    this.offline = offline;
    this.log = log;
    this.requests = 0;
    this.cacheHits = 0;
    this.stopped = {}; // source -> reason
    this.lastAt = {};
    this.perSource = {};
    if (cacheDir) mkdirSync(cacheDir, { recursive: true });
  }

  _cachePath(source, url) {
    return join(this.cacheDir, `${source}-${createHash("sha256").update(url).digest("hex").slice(0, 32)}.json`);
  }

  stop(source, reason) {
    if (!this.stopped[source]) {
      this.stopped[source] = reason;
      this.log(`source ${source} stopped for this run: ${reason}`);
    }
  }

  // Returns { status, data } from cache or one request; { stopped } when the source is
  // stopped, over budget, or offline with nothing cached. `parse(status, text, finalUrl)`
  // returns { data, gate } where gate (a reason) stops the source.
  async get(source, url, { headers = {}, parse }) {
    const path = this.cacheDir ? this._cachePath(source, url) : null;
    if (path && existsSync(path)) {
      this.cacheHits++;
      return JSON.parse(readFileSync(path, "utf8"));
    }
    if (this.stopped[source]) return { stopped: this.stopped[source] };
    if (this.offline) return { stopped: "offline" };
    if (this.requests >= this.maxRequests) {
      this.stop(source, "request budget reached");
      return { stopped: this.stopped[source] };
    }
    const pause = PAUSE_MS[source] ?? 2_000;
    const wait = (this.lastAt[source] || 0) + pause - Date.now();
    if (wait > 0) await this.sleep(wait);
    this.requests++;
    this.perSource[source] = (this.perSource[source] || 0) + 1;
    let res;
    let text = "";
    try {
      res = await this.fetchImpl(url, { headers: { "user-agent": CLIENT_NAME, ...headers }, redirect: "follow", signal: AbortSignal.timeout(20_000) });
      text = await res.text();
    } catch (e) {
      this.lastAt[source] = Date.now();
      this.stop(source, `network error (${e?.name || "error"})`);
      return { stopped: this.stopped[source] };
    }
    this.lastAt[source] = Date.now();
    if (res.status === 429) {
      this.stop(source, "429 too many requests");
      return { stopped: this.stopped[source] };
    }
    const finalUrl = res.url || url;
    const parsed = parse(res.status, text, finalUrl);
    if (parsed.gate) {
      this.stop(source, parsed.gate);
      return { stopped: this.stopped[source] };
    }
    const out = { status: res.status, data: parsed.data };
    if (path) writeFileSync(path, JSON.stringify(out));
    return out;
  }
}

// ---------- parsers (pure) ----------

// A label edited into junk at the source ("Galantis Dilshadilu07celebrity's"): a run of
// letters, two or more digits and letters again inside one word. Real stylised names with
// single digits ("6lack", "C7osure", "STAR6IXSE7EN") are not matched.
export function looksDamaged(text) {
  return typeof text === "string" && /[a-z]{3,}[0-9]{2,}[a-z]{3,}/i.test(text);
}

export function parseOembed(status, text) {
  if (status === 200) {
    try {
      const j = JSON.parse(text);
      return { data: { ok: true, title: String(j.title || ""), author: String(j.author_name || "") } };
    } catch {
      return { gate: "oEmbed answered 200 without JSON" };
    }
  }
  // 403 can be a refusal of this client rather than a dead video: stop the source.
  if (status === 403) return { gate: "oEmbed answered 403 (possible bot check)" };
  if (status === 401 || status === 404) return { data: { ok: false, dead: `oembed_${status}` } };
  return { gate: `oEmbed answered ${status}` };
}

export function parseEmbed(status, text, finalUrl = "") {
  if (BOT_GATE.test(finalUrl) || (status === 200 && BOT_GATE.test(text))) return { gate: "bot check or consent wall on the embed page" };
  if (status !== 200) return { gate: `embed page answered ${status}` };
  const plain = text.replace(/\\"/g, '"');
  const m = plain.match(/"previewPlayabilityStatus":\{"status":"([A-Z_]+)"(?:,"reason":"([^"]{0,200})")?[^}]*?(?:"playableInEmbed":(true|false))?/);
  if (!m) return { gate: "embed page without a playability status" };
  // Playable in an embed only on a clear "true"; missing or anything else counts as not playable.
  const embedFlag = /"previewPlayabilityStatus":\{[^}]*"playableInEmbed":true/.test(plain);
  const dur = plain.match(/"videoDurationSeconds":"(\d+)"/);
  const live = /"isLive(?:Content|Now)?":true|"isLiveContent":true/.test(plain);
  return { data: { status: m[1], reason: m[2] || "", playableInEmbed: embedFlag, seconds: dur ? Number(dur[1]) : 0, live } };
}

export function parseSparql(status, text) {
  if (status !== 200) return { gate: `Wikidata answered ${status}` };
  try {
    const j = JSON.parse(text);
    const rows = (j.results?.bindings || []).map((b) => ({
      yt: b.yt?.value || "",
      title: b.songLabel?.value || "",
      artist: b.performerLabel?.value || "",
      song: (b.song?.value || "").split("/").pop(),
    }));
    return { data: rows };
  } catch {
    return { gate: "Wikidata answered without JSON" };
  }
}

export function sparqlFor(genres, limit = 900) {
  const values = genres.map((g) => `"${g.replace(/"/g, "")}"@en`).join(" ");
  return `SELECT DISTINCT ?song ?songLabel ?yt ?performerLabel WHERE {
  VALUES ?gl { ${values} }
  ?genre rdfs:label ?gl .
  ?song wdt:P136 ?genre ; wdt:P1651 ?yt ; wdt:P175 ?performer .
  SERVICE wikibase:label { bd:serviceParam wikibase:language "en". }
} LIMIT ${limit}`;
}

// ---------- verification ----------

const YT_ID = /^[A-Za-z0-9_-]{11}$/;
const LIVE_TITLE = /\b(24\/7|live ?stream|radio ?24)\b/i;

export async function verifyTrack(client, yt) {
  if (!YT_ID.test(yt)) return { ok: false, why: "bad_id" };
  const watch = encodeURIComponent(`https://www.youtube.com/watch?v=${yt}`);
  const oe = await client.get("youtube", `https://www.youtube.com/oembed?url=${watch}&format=json`, { parse: parseOembed });
  if (oe.stopped) return { ok: false, unchecked: true, why: "source_stopped" };
  if (!oe.data.ok) return { ok: false, why: oe.data.dead };
  if (LIVE_TITLE.test(oe.data.title)) return { ok: false, why: "livestream" };
  const em = await client.get("youtube", `https://www.youtube.com/embed/${yt}`, { headers: { referer: "https://noobify.xyz/" }, parse: parseEmbed });
  if (em.stopped) return { ok: false, unchecked: true, why: "source_stopped" };
  const e = em.data;
  if (e.status !== "OK") return { ok: false, why: `embed_${e.status.toLowerCase()}` };
  if (!e.playableInEmbed) return { ok: false, why: "embed_disabled" };
  if (e.live || !e.seconds) return { ok: false, why: "livestream_or_no_length" };
  if (e.seconds < MIN_SEC || e.seconds > MAX_SEC) return { ok: false, why: "duration_out_of_range" };
  return { ok: true, seconds: e.seconds, channel: oe.data.author };
}

// ---------- arrangement (pure) ----------

// Every credited artist of a track counts: for the per-artist limit and for the gap.
export const keysOf = (t) => {
  const ks = Array.isArray(t.artistKeys) && t.artistKeys.length ? t.artistKeys : [t.artistKey];
  return [...new Set(ks.filter(Boolean))];
};
export const splitArtists = (s) => String(s || "").split(", ").map((a) => a.trim()).filter(Boolean);

// Candidates in artist round-robin order, at most `perArtist` per artist.
export function interleaveByArtist(cands, perArtist) {
  const by = new Map();
  for (const c of cands) {
    const k = c.artistKey;
    if (!by.has(k)) by.set(k, []);
    if (by.get(k).length < perArtist) by.get(k).push(c);
  }
  const out = [];
  const lists = [...by.values()];
  for (let r = 0; lists.some((l) => l.length > r); r++) {
    for (const l of lists) if (l[r]) out.push(l[r]);
  }
  return out;
}

// Base order with every artist at least `gap` songs from its previous song, around the
// cycle's wrap too. Tracks that cannot be placed are returned in `dropped`.
export function arrange(tracks, gap = BASE_ARTIST_GAP) {
  const pool = [...tracks];
  const order = [];
  const lastAt = new Map();
  const dropped = [];
  while (pool.length > 0) {
    const n = order.length;
    const counts = new Map();
    for (const t of pool) for (const k of keysOf(t)) counts.set(k, (counts.get(k) || 0) + 1);
    const weight = (t) => Math.max(...keysOf(t).map((k) => counts.get(k) || 0));
    let best = -1;
    for (let i = 0; i < pool.length; i++) {
      if (keysOf(pool[i]).some((k) => lastAt.has(k) && n - lastAt.get(k) < gap)) continue;
      if (best === -1 || weight(pool[i]) > weight(pool[best])) best = i;
    }
    if (best === -1) {
      dropped.push(...pool.splice(0));
      break;
    }
    const [t] = pool.splice(best, 1);
    for (const k of keysOf(t)) lastAt.set(k, n);
    order.push(t);
  }
  // Wrap: a song near the end too close to its artist's first song next cycle is dropped.
  let changed = true;
  while (changed) {
    changed = false;
    const first = new Map();
    order.forEach((t, i) => { for (const k of keysOf(t)) if (!first.has(k)) first.set(k, i); });
    for (let i = order.length - 1; i >= 0; i--) {
      const t = order[i];
      if (keysOf(t).some((k) => { const f = first.get(k); return f !== i && order.length - i + f < gap; })) {
        dropped.push(...order.splice(i, 1));
        changed = true;
        break;
      }
    }
  }
  return { order, dropped };
}

export const artistKey = (s) => String(s || "").toLowerCase().normalize("NFKD").replace(/[̀-ͯ]/g, "").replace(/[^a-z0-9]+/g, " ").trim();

// ---------- run ----------

function args(argv) {
  const o = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith("--")) continue;
    const k = a.slice(2);
    const next = argv[i + 1];
    if (next === undefined || next.startsWith("--")) o[k] = true;
    else {
      o[k] = next;
      i++;
    }
  }
  return o;
}

export async function curate({ client, stations, target, validateTrack, blockedWord = null, clock, log = () => {} }) {
  const used = new Set();
  const report = {};
  const result = {};
  for (const id of stations) {
    const r = { candidates: 0, checked: 0, verified: 0, unchecked: 0, dropped: {}, artists: 0, hours: 0, min_repeat_hours: 0, min_artist_gap: 0 };
    report[id] = r;
    const drop = (why, n = 1) => { r.dropped[why] = (r.dropped[why] || 0) + n; };
    const q = await client.get("wikidata", `https://query.wikidata.org/sparql?format=json&query=${encodeURIComponent(sparqlFor(STATION_GENRES[id]))}`, { headers: { accept: "application/sparql-results+json" }, parse: parseSparql });
    if (q.stopped) {
      r.source_stopped = q.stopped;
      result[id] = [];
      continue;
    }
    const seen = new Map();
    for (const row of q.data) {
      if (!YT_ID.test(row.yt) || used.has(row.yt)) continue;
      const prev = seen.get(row.yt);
      if (prev) {
        if (row.artist && !/^Q\d+$/.test(row.artist) && !prev.artists.includes(row.artist)) prev.artists.push(row.artist);
        continue;
      }
      seen.set(row.yt, { yt: row.yt, title: row.title, artists: row.artist ? [row.artist] : [], artistKey: artistKey(row.artist) });
    }
    // Only the first three credited artists are written to the manifest; those are the ones counted.
    for (const c of seen.values()) c.artistKeys = c.artists.slice(0, 3).map(artistKey).filter((k) => k && !/^q\d+$/.test(k));
    const cands = [...seen.values()].filter((c) => {
      if (!c.title || /^Q\d+$/.test(c.title) || !c.artistKey || /^q\d+$/.test(c.artistKey)) { drop("no_title_or_artist"); return false; }
      if (looksDamaged(c.title) || c.artists.slice(0, 3).some(looksDamaged)) { drop("damaged_label"); return false; }
      // House Radio plays to strangers: no profanity in a title or artist, not just no slurs.
      if (blockedWord && (blockedWord(c.title) || c.artists.some((a) => blockedWord(a)))) { drop("title_profanity"); return false; }
      const v = validateTrack({ name: c.title, artists: c.artists.slice(0, 3).join(", "), yt_id: c.yt, duration_ms: 180_000 });
      if (!v.ok) { drop(`title_${v.error}`); return false; }
      return true;
    });
    r.candidates = cands.length;
    const ordered = interleaveByArtist(cands, MAX_PER_ARTIST + 1);
    const verified = [];
    const perArtist = new Map();
    for (const c of ordered) {
      if (verified.length >= target) break;
      if (keysOf(c).some((k) => (perArtist.get(k) || 0) >= MAX_PER_ARTIST)) continue;
      const v = await verifyTrack(client, c.yt);
      if (v.unchecked) { r.unchecked++; continue; }
      r.checked++;
      if (!v.ok) { drop(v.why); continue; }
      for (const k of keysOf(c)) perArtist.set(k, (perArtist.get(k) || 0) + 1);
      verified.push({ ...c, seconds: v.seconds });
      used.add(c.yt);
    }
    const { order, dropped } = arrange(verified);
    if (dropped.length) drop("artist_separation", dropped.length);
    for (const d of dropped) used.delete(d.yt);
    const tracks = order.map((c) => ({ name: c.title, artists: c.artists.slice(0, 3).join(", "), duration_ms: c.seconds * 1000, yt_id: c.yt, placeholder: false }));
    Object.assign(r, measureStation(tracks, id, clock));
    result[id] = tracks;
    log(`${id}: candidates ${r.candidates}, checked ${r.checked}, verified ${r.verified}, artists ${r.artists}, ${r.hours} h`);
  }
  return { result, report };
}

// Counts for one station's finished track list: every credited artist counted, repeats and
// artist gaps measured over a simulated week of the real relay clock (daily shuffle included).
export function measureStation(tracks, stationId, clock) {
  const out = { verified: tracks.length, artists: 0, max_per_artist: 0, hours: 0, min_repeat_hours: 0, min_artist_gap: 0 };
  const per = new Map();
  for (const t of tracks) for (const k of new Set(splitArtists(t.artists).map(artistKey))) per.set(k, (per.get(k) || 0) + 1);
  out.artists = per.size;
  out.max_per_artist = Math.max(0, ...per.values());
  out.hours = Number((tracks.reduce((a, t) => a + t.duration_ms, 0) / 3_600_000).toFixed(2));
  if (!clock || tracks.length < 2) return out;
  const DAY = clock.DAY_MS;
  let t = Math.floor(Date.UTC(2026, 11, 14) / DAY) * DAY;
  const end = t + 7 * DAY;
  const lastStart = new Map();
  const lastIdx = new Map();
  let minGap = Infinity;
  let minSep = Infinity;
  let n = 0;
  while (t < end) {
    const p = clock.stationPosition({ tracks, stationId, nowMs: t });
    if (lastStart.has(p.index)) minGap = Math.min(minGap, p.start - lastStart.get(p.index));
    lastStart.set(p.index, p.start);
    for (const ak of new Set(splitArtists(p.track.artists).map(artistKey))) {
      if (lastIdx.has(ak)) minSep = Math.min(minSep, n - lastIdx.get(ak));
      lastIdx.set(ak, n);
    }
    n++;
    t = p.start + p.track.duration_ms;
  }
  out.min_repeat_hours = minGap === Infinity ? 0 : Number((minGap / 3_600_000).toFixed(2));
  out.min_artist_gap = minSep === Infinity ? 0 : minSep;
  return out;
}

// Rebuilds stations from an existing manifest's verified tracks, with no request at all:
// the per-artist limit and the gap now count every credited artist. Tracks are only ever
// removed (never added), in the manifest's own order; the report says how many and why.
export function rebuildFromManifest(manifest, clock) {
  const result = {};
  const report = {};
  for (const st of manifest.stations) {
    const real = st.tracks.filter((t) => t.placeholder === false);
    const r = { before: real.length, dropped: {} };
    const cands = real.map((t) => {
      const artists = splitArtists(t.artists);
      return { yt: t.yt_id, title: t.name, artists, artistKey: artistKey(artists[0]), artistKeys: artists.map(artistKey), seconds: t.duration_ms / 1000 };
    });
    const per = new Map();
    const kept = [];
    for (const c of cands) {
      if (looksDamaged(c.title) || c.artists.some(looksDamaged)) { r.dropped.damaged_label = (r.dropped.damaged_label || 0) + 1; continue; }
      if (keysOf(c).some((k) => (per.get(k) || 0) >= MAX_PER_ARTIST)) { r.dropped.artist_limit = (r.dropped.artist_limit || 0) + 1; continue; }
      for (const k of keysOf(c)) per.set(k, (per.get(k) || 0) + 1);
      kept.push(c);
    }
    const { order, dropped } = arrange(kept);
    if (dropped.length) r.dropped.artist_separation = dropped.length;
    const tracks = order.map((c) => ({ name: c.title, artists: c.artists.join(", "), duration_ms: c.seconds * 1000, yt_id: c.yt, placeholder: false }));
    result[st.id] = tracks;
    report[st.id] = { ...r, ...measureStation(tracks, st.id, clock) };
  }
  return { result, report };
}

export function renderManifest(result, stationDefs, placeholders, date) {
  const lines = [];
  lines.push("// House Radio station manifests: one station per shared vibe (vibes.js).");
  lines.push("//");
  lines.push(`// Written by relay/tools/curate-radio.mjs on ${date}. Every track with placeholder: false`);
  lines.push("// passed, on that day: YouTube oEmbed 200, embed page previewPlayabilityStatus OK and");
  lines.push("// playable in an embed, 90-600 s long, not live; at most 3 per artist, artists kept apart.");
  lines.push("// A station with no verified track keeps placeholders. The owner approves the manifest");
  lines.push("// (approved: true) before any station starts; until then every station refuses to start.");
  lines.push("");
  lines.push("export const DEFAULT_RADIO_MANIFEST = Object.freeze({");
  lines.push("  version: 2,");
  lines.push("  approved: false,");
  lines.push(`  verified_on: ${JSON.stringify(date)},`);
  lines.push("  stations: [");
  for (const def of stationDefs) {
    const tracks = result[def.id]?.length ? result[def.id] : placeholders[def.id];
    lines.push(`    {`);
    lines.push(`      id: ${JSON.stringify(def.id)}, title: ${JSON.stringify(def.title)}, tag: ${JSON.stringify(def.id)}, theme: ${JSON.stringify(def.theme)},`);
    lines.push(`      tracks: [`);
    for (const t of tracks) lines.push(`        ${JSON.stringify(t)},`);
    lines.push(`      ],`);
    lines.push(`    },`);
  }
  lines.push("  ],");
  lines.push("});");
  return lines.join("\n") + "\n";
}

async function main() {
  const o = args(process.argv.slice(2));
  const here = dirname(fileURLToPath(import.meta.url));
  const { VIBE_DEFS, VIBE_IDS } = await import("../src/vibes.js");
  const { validateTrack } = await import("../src/public_room.js");
  const { containsBlockedWord } = await import("../src/moderation.js");
  const clock = await import("../src/radio_clock.js");
  const { DEFAULT_RADIO_MANIFEST } = await import("../src/house_radio_manifest.js");
  if (o["rebuild-from-manifest"] === true) {
    const { result, report } = rebuildFromManifest(DEFAULT_RADIO_MANIFEST, clock);
    const out = typeof o.out === "string" ? o.out : join(here, "..", "src", "house_radio_manifest.js");
    writeFileSync(out, renderManifest(result, VIBE_DEFS, {}, DEFAULT_RADIO_MANIFEST.verified_on || new Date().toISOString().slice(0, 10)));
    const summary = { rebuilt_from: "manifest", requests: 0, stations: report };
    if (typeof o.report === "string") writeFileSync(o.report, JSON.stringify(summary, null, 2));
    console.log(JSON.stringify(summary, null, 2));
    return;
  }
  const stations = typeof o.stations === "string" ? o.stations.split(",").filter((s) => VIBE_IDS.includes(s)) : [...VIBE_IDS];
  const client = new PoliteClient({
    cacheDir: typeof o.cache === "string" ? o.cache : join(tmpdir(), "noobify-radio-curator-cache"),
    maxRequests: Number(o["max-requests"]) || 1500,
    offline: o.offline === true,
    log: (m) => console.log(m),
  });
  const target = Number(o.target) || 160;
  const { result, report } = await curate({ client, stations, target, validateTrack, blockedWord: containsBlockedWord, clock, log: (m) => console.log(m) });
  const placeholders = Object.fromEntries(DEFAULT_RADIO_MANIFEST.stations.map((s) => [s.id, s.tracks.filter((t) => t.placeholder === true)]));
  for (const id of VIBE_IDS) if (!stations.includes(id)) result[id] = DEFAULT_RADIO_MANIFEST.stations.find((s) => s.id === id)?.tracks.filter((t) => t.placeholder === false) || [];
  const date = new Date().toISOString().slice(0, 10);
  const out = typeof o.out === "string" ? o.out : join(here, "..", "src", "house_radio_manifest.js");
  writeFileSync(out, renderManifest(result, VIBE_DEFS, placeholders, date));
  const summary = { date, requests: client.requests, per_source: client.perSource, cache_hits: client.cacheHits, stopped: client.stopped, stations: report };
  if (typeof o.report === "string") writeFileSync(o.report, JSON.stringify(summary, null, 2));
  console.log(JSON.stringify(summary, null, 2));
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  await main();
}
