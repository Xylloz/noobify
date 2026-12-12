// The six vibes shared by House Radio stations, the 1:1 matchmaker and public room tags
// (plus "anything" for the matchmaker and rooms). One definition, read everywhere.
// Older names stay readable: they map to the vibe that replaced them, so an old client,
// a stored room row or an older manifest still lands in the same queue, list or station.

export const VIBE_DEFS = Object.freeze([
  Object.freeze({ id: "study", title: "Lo-Fi & Focus", theme: "moss", legacy: Object.freeze(["chill"]) }),
  Object.freeze({ id: "afterhours", title: "Late Night R&B & Soul", theme: "midnight", legacy: Object.freeze([]) }),
  Object.freeze({ id: "hiphop", title: "Hip-Hop & Melodic Rap", theme: "ember", legacy: Object.freeze([]) }),
  Object.freeze({ id: "club", title: "House, Electronic & Synth", theme: "skyline", legacy: Object.freeze(["house"]) }),
  Object.freeze({ id: "indie", title: "Indie, Alt & City Pop", theme: "sakura", legacy: Object.freeze(["citypop", "rock"]) }),
  Object.freeze({ id: "hype", title: "Gaming, Gym & Phonk", theme: "ember", legacy: Object.freeze(["phonk"]) }),
]);

export const VIBE_IDS = Object.freeze(VIBE_DEFS.map((v) => v.id));
export const ANY_VIBE = "anything";
export const MATCH_VIBES = Object.freeze([ANY_VIBE, ...VIBE_IDS]);
export const LEGACY_VIBES = Object.freeze(Object.fromEntries(VIBE_DEFS.flatMap((v) => v.legacy.map((old) => [old, v.id]))));

// The current id for a current or older vibe name (case-insensitive), "anything" for
// "anything", or null for anything else.
export function canonicalVibe(name) {
  if (typeof name !== "string") return null;
  const n = name.trim().toLowerCase();
  if (n === ANY_VIBE || VIBE_IDS.includes(n)) return n;
  return LEGACY_VIBES[n] || null;
}

// Every stored spelling of a vibe: its id plus the older names that map to it.
export function vibeSpellings(id) {
  const def = VIBE_DEFS.find((v) => v.id === id);
  return def ? [def.id, ...def.legacy] : [id];
}

export function vibeDef(id) {
  return VIBE_DEFS.find((v) => v.id === canonicalVibe(id)) || null;
}
