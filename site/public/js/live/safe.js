import { REGION_LINE } from "./config.js";

// Safe text-only DOM builders, URL validators, track link parser, and plain listener copy.
// All untrusted values are inserted via textContent / createTextNode; every external URL
// is checked for exact scheme and host allowlist.

export const VIBES = Object.freeze([
  { id: "study", title: "Lo-Fi & Focus" },
  { id: "afterhours", title: "Late Night R&B & Soul" },
  { id: "hiphop", title: "Hip-Hop & Melodic Rap" },
  { id: "club", title: "House, Electronic & Synth" },
  { id: "indie", title: "Indie, Alt & City Pop" },
  { id: "hype", title: "Gaming, Gym & Phonk" },
]);

export const MATCH_VIBES = Object.freeze([
  { id: "anything", title: "Anything" },
  ...VIBES,
]);

export const REACT_LIST = Object.freeze([
  { id: "heart", label: "Love", icon: "\u2665" },
  { id: "fire", label: "Fire", icon: "\uD83D\uDD25" },
  { id: "headphones", label: "Vibe", icon: "\uD83C\uDFA7" },
  { id: "notes", label: "Groove", icon: "\uD83C\uDFB6" },
  { id: "hands", label: "Clap", icon: "\uD83D\uDE4C" },
  { id: "wow", label: "Wow", icon: "\u2728" },
  { id: "mindblown", label: "Wild", icon: "\uD83E\uDD2F" },
  { id: "hundred", label: "100", icon: "\uD83D\uDCAF" },
]);

export const CHIP_LABELS = Object.freeze({
  hi: "Hey!",
  this_slaps: "This slaps",
  same_vibe: "Same vibe",
  late_night: "Late night mood",
  dedicate_next: "Next one's for you",
  good_pick: "Good pick",
  more_like_this: "More like this",
  not_for_me: "Not my vibe",
  bye: "Catch you later",
  vibe_study: "Lo-Fi & Focus",
  vibe_afterhours: "Late Night R&B",
  vibe_hiphop: "Hip-Hop",
  vibe_club: "House & Synth",
  vibe_indie: "Indie & City Pop",
  vibe_hype: "Hype & Phonk",
});

// A few songs from relay/src/house_radio_manifest.js (checked to play in an embed) offered on an empty stage.
export const STARTER_SONGS = Object.freeze([
  { name: "Nightvision", artists: "Daft Punk", duration_ms: 105000, yt_id: "NQ-mm1H7uJw" },
  { name: "Something About Us", artists: "Daft Punk", duration_ms: 233000, yt_id: "em0MknB6wFo" },
  { name: "Glory Box", artists: "Portishead", duration_ms: 213000, yt_id: "4qQyUi4zfDs" },
  { name: "Porcelain", artists: "Moby", duration_ms: 190000, yt_id: "IJWlBfo5Oj0" },
  { name: "Bridging the Gap", artists: "Nas, Olu Dara", duration_ms: 246000, yt_id: "hq7z3JBKCTE" },
  { name: "Cherish the Day", artists: "Sade", duration_ms: 264000, yt_id: "pKhfoKOTwZY" },
]);

const ALLOWED_ART_HOSTS = new Set([
  "i.ytimg.com",
  "img.youtube.com",
  "i1.sndcdn.com",
  "i2.sndcdn.com",
  "i3.sndcdn.com",
  "i4.sndcdn.com",
  "is1-ssl.mzstatic.com",
  "i.scdn.co",
  "e-cdns-images.dzcdn.net",
  "e-cdn-images.dzcdn.net",
  "cdn-images.dzcdn.net",
  "is2-ssl.mzstatic.com",
  "is3-ssl.mzstatic.com",
  "is4-ssl.mzstatic.com",
  "is5-ssl.mzstatic.com",
]);

const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
const DOOR_RE = /^[A-Za-z0-9_-]{8,64}$/;
const SC_SEG_RE = /^[A-Za-z0-9._-]{1,100}$/;
const HTTPS_PROTO = "https" + ":";

export function vibeTitle(id) {
  const hit = MATCH_VIBES.find((v) => v.id === id);
  return hit ? hit.title : id || "Anything";
}

export function modeLabel(mode) {
  if (mode === "round-robin") return "Taking turns";
  if (mode === "open") return "Anyone can add";
  return "Host picks";
}

export function formatArtists(artists) {
  if (Array.isArray(artists)) return artists.filter((a) => typeof a === "string" && a.trim()).join(", ");
  return typeof artists === "string" ? artists : "";
}

export function formatTime(sec) {
  const s = Math.max(0, Math.floor(Number(sec) || 0));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${m}:${r < 10 ? "0" : ""}${r}`;
}

// Parses "m:ss" (e.g. "3:45", "1:00") or plain seconds ("180") within [minSec, maxSec].
export function parseDurationInput(raw, { minSec = 10, maxSec = 600 } = {}) {
  if (typeof raw === "number" && Number.isFinite(raw)) {
    const s = Math.round(raw);
    return s >= minSec && s <= maxSec ? s : null;
  }
  if (typeof raw !== "string") return null;
  const s = raw.trim();
  if (!s) return null;
  let total = NaN;
  if (/^\d{1,2}:\d{2}$/.test(s)) {
    const [m, r] = s.split(":").map(Number);
    if (r < 60) total = m * 60 + r;
  } else if (/^\d{1,4}$/.test(s)) {
    total = Number(s);
  }
  if (!Number.isInteger(total) || total < minSec || total > maxSec) return null;
  return total;
}

export function isValidDoor(door) {
  return typeof door === "string" && DOOR_RE.test(door);
}

export function safeArtUrl(raw) {
  if (typeof raw !== "string" || !raw || raw.length > 500) return null;
  if (/[\s"'<>\\]/.test(raw)) return null; // as given, before the URL parser can tidy it
  try {
    const u = new URL(raw);
    if (u.protocol !== HTTPS_PROTO) return null;
    if (u.username || u.password) return null;
    if (!ALLOWED_ART_HOSTS.has(u.hostname.toLowerCase())) return null;
    if (/[\s"'<>]/.test(u.href)) return null;
    return u.href;
  } catch {
    return null;
  }
}

export function safeYtThumbUrl(ytId) {
  if (typeof ytId !== "string" || !YT_ID_RE.test(ytId)) return null;
  return [HTTPS_PROTO, "", "i.ytimg.com", "vi", ytId, "hqdefault.jpg"].join("/");
}

export function safeSoundCloudUrl(raw) {
  if (typeof raw !== "string" || !raw || raw.length > 256) return null;
  try {
    const u = new URL(raw.trim());
    if (u.protocol !== HTTPS_PROTO) return null;
    const host = u.hostname.toLowerCase();
    if (host !== "soundcloud.com" && host !== "www.soundcloud.com") return null;
    if (u.username || u.password) return null;
    const parts = u.pathname.split("/").filter(Boolean);
    if (parts.length !== 2 || !parts.every((p) => SC_SEG_RE.test(p))) return null;
    return [HTTPS_PROTO, "", "soundcloud.com", parts[0], parts[1]].join("/");
  } catch {
    return null;
  }
}

export function parseTrackInput(raw) {
  if (typeof raw !== "string") return null;
  const s = raw.trim();
  if (!s) return null;
  if (YT_ID_RE.test(s)) return { yt_id: s };
  if (s.startsWith("youtube:")) {
    const id = s.slice("youtube:".length);
    return YT_ID_RE.test(id) ? { yt_id: id } : null;
  }
  const sc = safeSoundCloudUrl(s);
  if (sc) return { sc_url: sc };
  try {
    const u = new URL(s);
    if (u.protocol !== HTTPS_PROTO) return null;
    if (u.username || u.password) return null;
    const host = u.hostname.toLowerCase();
    if (host === "youtu.be") {
      const id = u.pathname.replace(/^\/+/, "").split("/")[0];
      return YT_ID_RE.test(id) ? { yt_id: id } : null;
    }
    if (host === "youtube.com" || host === "www.youtube.com" || host === "m.youtube.com" || host === "music.youtube.com") {
      const v = u.searchParams.get("v");
      if (v && YT_ID_RE.test(v)) return { yt_id: v };
      const segs = u.pathname.split("/").filter(Boolean);
      if ((segs[0] === "embed" || segs[0] === "shorts" || segs[0] === "live") && YT_ID_RE.test(segs[1] || "")) {
        return { yt_id: segs[1] };
      }
    }
  } catch {
    return null;
  }
  return null;
}

export function safeInviteUrl(door, originStr) {
  if (!isValidDoor(door)) return null;
  try {
    const base = new URL(originStr);
    if (base.protocol !== "http:" && base.protocol !== HTTPS_PROTO) return null;
    return `${base.origin}/live/rooms?door=${encodeURIComponent(door)}`;
  } catch {
    return null;
  }
}

export function safeHandoffUri(code) {
  if (typeof code !== "string" || !/^[A-Za-z0-9_-]{40,200}$/.test(code)) return null;
  return `noobify://live?x=${code}`;
}

export function friendlyError(code, scope) {
  const map = {
    blocked_chat: "Message wasn't sent. Social handles, links, phone numbers, and blocked words aren't allowed here.",
    blocked_name: "That name wasn't accepted. Choose a different name without links, handles, or blocked words.",
    blocked_text: "That title wasn't accepted. Try a simpler title without links or handles.",
    chat_disabled: "Chat is turned off right now.",
    region_unavailable: REGION_LINE,
    duplicate_chat: "You just sent that. Try saying something new.",
    match_paused: "Matching is paused for a little while. Try again in a few minutes.",
    pow_required: "Couldn't start. Reload the page and try again.",
    pow_expired: "That took too long. Try again.",
    pow_invalid: "Couldn't start. Reload the page and try again.",
    pow_replayed: "That took too long. Try again.",
    rate_limited: scope === "chat" ? "Slow down a moment before sending another message." : "Too many tries right now. Wait a few seconds and try again.",
    muted: "You're muted in this room and can't send messages.",
    banned: "You can't rejoin this room.",
    empty_chat: "Type a message first.",
    invalid_chat: "That message couldn't be sent. Try again.",
    host_dj_only: "Only the host can add songs right now. Ask them to allow others to queue.",
    radio_queue_disabled: "House Radio runs on a set schedule, so adding songs is off.",
    radio_skip_disabled: "House Radio runs on a set schedule, so skipping is off.",
    vote_skip_disabled: "Skipping is off while only the host picks songs.",
    vote_required_to_override: "Your partner's song is playing. Use Vote to skip instead.",
    duration_required: "Enter a song length between 0:10 and 10:00.",
    track_too_long: "Songs must be 10 minutes or shorter.",
    queue_full: "The queue is full right now. Wait for a song to finish.",
    queue_quota: "You already have the maximum number of songs in the queue.",
    queue_address_quota: "Too many songs are queued from this connection right now.",
    playable_id_required: "Paste a YouTube or SoundCloud song link.",
    media_url_forbidden: "Direct audio links aren't supported. Paste a YouTube or SoundCloud link.",
    no_matching_room: "No busy room is open for Quick Join right now. Pick a room below or create your own.",
    room_not_found: "That room isn't open anymore. Pick another room or start a new one.",
    room_ended: "That room has closed. Pick another room or start a new one.",
    room_full: "This room is full right now. Try another room or start your own.",
    duet_join_forbidden: "This room is private to the matched pair.",
    origin_not_allowed: "This preview address isn't allowed to connect. Restart the preview server for this page.",
    matchmaker_busy: "Matching is busy right now. Try again in a few seconds.",
    next_cooldown: "You matched many times in a row. Wait a minute before trying again.",
    too_many_queued_from_ip: "Too many tabs are already waiting for a match. Close an extra tab and try again.",
    matchmaker_restarted: "The server restarted while you were waiting. Start matching again.",
    report_too_soon: "Stay in the room for at least 30 seconds before sending a report.",
    not_configured: "Public rooms aren't turned on for this preview server.",
    network_error: "Can't reach the preview server. Check that it's running and try again.",
  };
  return map[code] || "Something went wrong. Please try again.";
}

// Pure text-only DOM element helper (uses createElement and createTextNode only).
export function el(tag, attrs = null, ...children) {
  const node = document.createElement(tag);
  if (attrs) {
    for (const [k, v] of Object.entries(attrs)) {
      if (v === undefined || v === null || v === false) continue;
      if (k === "className") node.className = v;
      else if (k === "text") node.textContent = String(v);
      else if (k === "style" && typeof v === "object") {
        // set through the style object: the page's security policy allows no style attribute
        for (const [sk, sv] of Object.entries(v)) node.style.setProperty(sk, String(sv));
      } else if (k === "dataset") {
        for (const [dk, dv] of Object.entries(v)) {
          if (dv !== undefined && dv !== null) node.dataset[dk] = String(dv);
        }
      } else if (k.startsWith("on") && typeof v === "function") {
        node.addEventListener(k.slice(2).toLowerCase(), v);
      } else if (v === true) {
        node.setAttribute(k, "");
      } else {
        node.setAttribute(k, String(v));
      }
    }
  }
  for (const child of children.flat()) {
    if (child === undefined || child === null || child === false) continue;
    if (typeof child === "string" || typeof child === "number") {
      node.appendChild(document.createTextNode(String(child)));
    } else {
      node.appendChild(child);
    }
  }
  return node;
}

export function clear(node) {
  while (node.firstChild) node.removeChild(node.firstChild);
  return node;
}
