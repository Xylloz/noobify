// The song's place is stage.js's: one stage with Video, Visualizer and Lyrics, a living empty state with
// songs to start with, and the YouTube player always visible and uncovered. This file only hands it what
// the room knows: the song, the second, the lyrics, the songs to offer and what a tap on one does.
//
//   const host = createStageHost({ stage, player, relay, starters, onStarter });  host.update(now);  host.destroy();

import { formatArtists } from "./safe.js";
import { getLyrics, getClockOffsetMs } from "./relay.js";
import { targetPositionSec } from "./sync.js";
import { mount, MODES } from "./stage.js";

const MODE_KEY = "noobify-live-stage-mode";

// A wide window (the desktop's) opens split, video left and the words right, until someone picks a view themselves.
const WIDE = "(min-width: 1100px)";
const isWide = () => typeof matchMedia === "function" && matchMedia(WIDE).matches;
function chosenMode() {
  try {
    const m = localStorage.getItem(MODE_KEY);
    return MODES.some((x) => x.id === m) ? m : null;
  } catch {
    return null;
  }
}
const savedMode = () => chosenMode() || (isWide() ? "lyrics" : "video");

// What stage.js reads of a song: the room's track, in its words.
export function songOf(track) {
  if (!track) return null;
  const artists = Array.isArray(track.artists) ? track.artists.filter(Boolean) : track.artists ? [String(track.artists)] : [];
  return {
    id: track.yt_id || track.name || "",
    title: String(track.name || ""),
    artist: artists.join(", "),
    artists,
    durationMs: Number(track.duration_ms) || 0,
    art: track.art || track.cover || "",
    ytId: track.yt_id || "",
  };
}

// starters: the room's tracks ({ name, artists, duration_ms, yt_id }) offered on an empty stage; none when this person may not start one.
export function createStageHost({ stage, player, relay, starters = [], onStarter = null }) {
  let now = null;
  let song = null;
  const offered = starters.map((t) => ({ ...songOf(t), track: t }));
  let auto = false; // true while the page itself (not a person) changes the view
  const inst = mount(stage.mount, {
    playerElement: player.stageEl,
    getTime: () => (now ? targetPositionSec(now, Date.now(), getClockOffsetMs()) : 0),
    getSong: () => song,
    isPlaying: () => Boolean(now?.playing),
    starterSongs: offered,
    onPick: (s) => onStarter?.(s.track),
    aurora: true, // the stage tile's own Aurora (frame.js) is the picture around the video; the stage draws no visualizer of its own
    mode: savedMode(),
    onModeChange: (m) => {
      if (!auto) {
        try {
          localStorage.setItem(MODE_KEY, m);
        } catch {}
      }
      player._syncFrameSize?.();
    },
    fetchLyrics: async (meta, { signal } = {}) => {
      const res = await getLyrics(relay, { artist: formatArtists(song?.artists || meta.artist).split(",")[0].trim(), title: meta.title, durationMs: meta.durationMs }, signal);
      if (!res.ok) throw new Error(`lyrics_${res.status}`);
      return res.data;
    },
  });
  // crossing the width line moves the view only while nobody has chosen one
  const mq = typeof matchMedia === "function" ? matchMedia(WIDE) : null;
  const follow = () => {
    if (chosenMode()) return;
    auto = true;
    try {
      inst.setMode(mq.matches ? "lyrics" : "video");
    } finally {
      auto = false;
    }
  };
  mq?.addEventListener?.("change", follow);
  return {
    get mode() {
      return inst.getMode();
    },
    setMode: inst.setMode,
    setStarters(list) {
      inst.setStarters?.((Array.isArray(list) ? list : []).map((t) => ({ ...songOf(t), track: t })));
    },
    // the song changed (or stopped)
    update(next) {
      now = next?.track ? next : null;
      song = songOf(now?.track);
      inst.setSong(song);
      inst.setPlaying(Boolean(now?.playing));
      player._syncFrameSize?.();
    },
    destroy() {
      mq?.removeEventListener?.("change", follow);
      inst.dispose();
    },
  };
}
