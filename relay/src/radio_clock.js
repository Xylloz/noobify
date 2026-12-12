// House Radio clock: where a station is at any moment, from pure math (no timers, no I/O),
// so every listener everywhere computes the same track and the same offset.
//
// - The station plays in cycles. Each cycle plays every live track once, so a cycle's
//   length T is fixed by the tracks and cycle k starts at anchor + k*T.
// - Each cycle's order comes from the day (UTC) its cycle starts: the curator's base order
//   with a Fisher-Yates shuffle inside each block of SHUFFLE_BLOCK tracks, seeded by
//   station and day. A track moves less than one block, so two plays of the same track
//   are never closer than T minus one block's length, the order changes every day, and
//   days change only between cycles (never inside a song).
// - Dead tracks (skip indices, by base position) are left out. When one is added or
//   expires, the anchor moves so the song in progress is not cut and the next starts cleanly.

export const DAY_MS = 86_400_000;
export const SHUFFLE_BLOCK = 8;

// FNV-1a, then mulberry32: small, fast, the same on every runtime.
function hash32(str) {
  let h = 0x811c9dc5;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export const dayOf = (ms) => Math.floor(ms / DAY_MS);

// The day's order of base positions 0..n-1.
export function dailyOrder(n, stationId, day, block = SHUFFLE_BLOCK) {
  const order = Array.from({ length: n }, (_, i) => i);
  const rand = mulberry32(hash32(`${stationId}\0${day}`));
  for (let b = 0; b < n; b += block) {
    const end = Math.min(n, b + block);
    for (let i = end - 1; i > b; i--) {
      const j = b + Math.floor(rand() * (i - b + 1));
      const t = order[i];
      order[i] = order[j];
      order[j] = t;
    }
  }
  return order;
}

function liveOrder(tracks, stationId, day, skip) {
  return dailyOrder(tracks.length, stationId, day).filter((i) => !skip.has(i));
}

function cycleLength(tracks, skip) {
  let total = 0;
  for (let i = 0; i < tracks.length; i++) {
    if (!skip.has(i)) total += Number(tracks[i]?.duration_ms) || 0;
  }
  return total;
}

const toSet = (skip) => (skip instanceof Set ? skip : new Set(Array.isArray(skip) ? skip : []));

// Where the station is at nowMs: { index (base position), track, position_ms, start,
// remaining_ms, cycle, day }, or null when no live track is left.
export function stationPosition({ tracks, stationId, nowMs, anchorMs = 0, skip = [] }) {
  if (!Array.isArray(tracks) || tracks.length === 0) return null;
  const skipSet = toSet(skip);
  const T = cycleLength(tracks, skipSet);
  if (T <= 0) return null;
  const cycle = Math.floor((nowMs - anchorMs) / T);
  const cycleStart = anchorMs + cycle * T;
  const day = dayOf(cycleStart);
  let cursor = cycleStart;
  for (const i of liveOrder(tracks, stationId, day, skipSet)) {
    const dur = Number(tracks[i].duration_ms) || 0;
    if (nowMs < cursor + dur) {
      return { index: i, track: tracks[i], position_ms: nowMs - cursor, start: cursor, remaining_ms: cursor + dur - nowMs, cycle, day };
    }
    cursor += dur;
  }
  return null;
}

// An anchor that puts base position `index` at `positionMs` into its play at nowMs under
// `skip`. The cycle's day depends on where the cycle starts, so both candidate days are tried.
export function anchorFor({ tracks, stationId, skip = [], index, positionMs = 0, nowMs }) {
  const skipSet = toSet(skip);
  if (skipSet.has(index)) return null;
  for (const day of [dayOf(nowMs), dayOf(nowMs) - 1]) {
    let off = 0;
    let found = false;
    for (const i of liveOrder(tracks, stationId, day, skipSet)) {
      if (i === index) {
        found = true;
        break;
      }
      off += Number(tracks[i].duration_ms) || 0;
    }
    if (!found) continue;
    const cycleStart = nowMs - positionMs - off;
    if (dayOf(cycleStart) === day) return cycleStart;
  }
  return null;
}

// The base position that plays after `index` in the order in force at nowMs.
export function nextIndex({ tracks, stationId, nowMs, anchorMs = 0, skip = [] }) {
  const pos = stationPosition({ tracks, stationId, nowMs, anchorMs, skip });
  if (!pos) return null;
  const order = liveOrder(tracks, stationId, pos.day, toSet(skip));
  const k = order.indexOf(pos.index);
  return order[(k + 1) % order.length];
}

// Adds a dead track (the one playing at nowMs) to the skip list until nowMs + ttlMs and
// re-anchors so the following track starts exactly at nowMs. Returns { skip, anchorMs }.
// Expired entries are pruned first (pruneSkips keeps the song in progress where it is), so
// the track skipped is always the one actually playing.
export function skipCurrent({ tracks, stationId, nowMs, anchorMs: anchorIn = 0, skip = [], ttlMs = DAY_MS }) {
  const pruned = pruneSkips({ tracks, stationId, nowMs, anchorMs: anchorIn, skip });
  const entries = pruned.skip;
  const anchorMs = pruned.anchorMs;
  const live = new Set(entries.map((e) => e.i));
  const pos = stationPosition({ tracks, stationId, nowMs, anchorMs, skip: live });
  if (!pos) return { skip: entries, anchorMs };
  const next = nextIndex({ tracks, stationId, nowMs, anchorMs, skip: live });
  const after = [...entries, { i: pos.index, until: nowMs + ttlMs }];
  const afterSet = new Set(after.map((e) => e.i));
  if (afterSet.size >= tracks.length || next === pos.index) return { skip: entries, anchorMs };
  const a = anchorFor({ tracks, stationId, skip: afterSet, index: next, positionMs: 0, nowMs });
  return a === null ? { skip: entries, anchorMs } : { skip: after, anchorMs: a };
}

// Drops expired skip entries without cutting the song in progress. Returns { skip, anchorMs }.
export function pruneSkips({ tracks, stationId, nowMs, anchorMs = 0, skip = [] }) {
  const entries = Array.isArray(skip) ? skip.filter((e) => e && Number.isInteger(e.i)) : [];
  const kept = entries.filter((e) => e.until > nowMs);
  if (kept.length === entries.length) return { skip: entries, anchorMs };
  const pos = stationPosition({ tracks, stationId, nowMs, anchorMs, skip: new Set(entries.map((e) => e.i)) });
  if (!pos) return { skip: kept, anchorMs };
  const a = anchorFor({ tracks, stationId, skip: new Set(kept.map((e) => e.i)), index: pos.index, positionMs: pos.position_ms, nowMs });
  return { skip: kept, anchorMs: a === null ? anchorMs : a };
}
