// The embed waterfall: one song may come with up to three verified videos (the picked one, then
// up to two others). When the player says a video cannot be embedded, the next one is tried at
// once and silently; only when every one has failed does the song count as unplayable.
//
// Bounded by construction: a video id is tried at most once per track, the list is cut to three,
// and an error that belongs to a video other than the one now loaded (a late one from the video
// just left, or from the previous track) is ignored.

const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;

export const MAX_ATTEMPTS = 3;
export const STALE_REPEAT_MS = 150;
// YouTube IFrame errors that mean "this video will not play in this embed": 2 (bad id),
// 5 (player fault), 100 (gone or private), 101 and 150 (the owner forbids embedding).
export const SWAP_ERROR_CODES = new Set([2, 5, 100, 101, 150]);

// The ids of one track, the picked one first, distinct and valid, no more than MAX_ATTEMPTS.
// A room track names its backups in `alts`; a House Radio track lists all its videos in `yt_ids`
// (whose first is its yt_id): both read here, so the radio swaps with the same rules as a room.
export function candidateIds(track) {
  const out = [];
  const more = [...(Array.isArray(track?.yt_ids) ? track.yt_ids : []), ...(Array.isArray(track?.alts) ? track.alts : [])];
  for (const id of [track?.yt_id, ...more]) {
    if (typeof id === "string" && YT_ID_RE.test(id) && !out.includes(id)) out.push(id);
    if (out.length >= MAX_ATTEMPTS) break;
  }
  return out;
}

export function createWaterfall() {
  let key = "";
  let ids = [];
  let tried = [];
  let swappedAt = -Infinity;
  let swappedOn = 0;
  return {
    // A new track (or the same one again): start over from its first video.
    begin(trackKey, track) {
      if (trackKey === key && ids[0] === track?.yt_id) return;
      key = trackKey;
      ids = candidateIds(track);
      tried = [];
      swappedAt = -Infinity;
    },
    // The video to have loaded for this track now.
    current(trackKey) {
      if (trackKey !== key) return null;
      if (ids.length === 0) return null;
      return ids.find((id) => !tried.includes(id)) || ids[ids.length - 1]; // all failed: stay on the last, never go back
    },
    get tried() {
      return tried.slice();
    },
    // An error from the player. `loadedId` is the video it says is loaded, when it says (null when it does not).
    //   { action: "ignore" }            a late error of another video, or not for this track
    //   { action: "swap", ytId }        load this one now
    //   { action: "fail", code }        nothing left to try: the song cannot play here
    onError(trackKey, code, loadedId, nowMs = Date.now()) {
      if (trackKey !== key) return { action: "ignore" };
      const now = ids.find((id) => !tried.includes(id));
      if (!now) return { action: "ignore" };
      if (typeof loadedId === "string" && loadedId && loadedId !== now) return { action: "ignore" };
      // the same error again, a moment after the swap, is the video just left saying it twice
      // (only when the player does not say which video is loaded: when it does, the check above is the answer)
      if (!loadedId && nowMs - swappedAt < STALE_REPEAT_MS && Number(code) === swappedOn) return { action: "ignore" };
      if (!SWAP_ERROR_CODES.has(Number(code))) return { action: "fail", code: Number(code) || 0 };
      tried.push(now);
      const next = ids.find((id) => !tried.includes(id));
      if (next) {
        swappedAt = nowMs;
        swappedOn = Number(code);
        return { action: "swap", ytId: next };
      }
      return { action: "fail", code: Number(code) || 0 };
    },
  };
}
