// Always-on House Radio stations:
// - 6 official stations, one per shared vibe (vibes.js): study, afterhours, hiphop, club,
//   indie, hype. Older station names still resolve.
// - Deterministic clock-based schedule (radio_clock.js: daily-seeded shuffle, dead-track
//   skips) from a validated manifest so an empty station costs nothing (zero timers,
//   zero alarms, zero DO wakeups).
// - Refuses to start on placeholder or unapproved manifests until the owner supplies
//   real, approved tracks.
// - Supports guest queueing and vote-skip when listeners are inside.

import { DEFAULT_RADIO_MANIFEST } from "./house_radio_manifest.js";
import { VIBE_IDS, canonicalVibe, vibeDef } from "./vibes.js";
import { stationPosition } from "./radio_clock.js";
import { validateTrack, YT_ID_RE, isAllowedOrigin } from "./public_room.js";
import { RoomModeration, MAX_TRACK_DURATION_MS } from "./moderation.js";
import { signInternalAuth, readJsonBody, safeString, checkV060Ready, clientIpFromRequest, normalizeIpForReport, checkLayeredRateLimit } from "./auth_utils.js";

// One station per shared vibe (vibes.js). A manifest may still name a station by an older
// vibe name (chill, house, citypop, phonk); it is read as the vibe that replaced it.
export const STATION_IDS = VIBE_IDS;

export function stationIdOf(id) {
  const c = canonicalVibe(id);
  return c && STATION_IDS.includes(c) ? c : null;
}

export function findStation(manifest, id) {
  const want = stationIdOf(id);
  if (!want) return null;
  return (manifest?.stations || []).find((s) => stationIdOf(s?.id) === want) || null;
}
export const MIN_RADIO_TRACK_MS = 10_000;

function jsonResponse(body, status = 200, headers = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers },
  });
}

export function isPlaceholderTrack(track) {
  if (!track || typeof track !== "object") return true;
  if (track.placeholder === true) return true;
  if (typeof track.yt_id === "string" && track.yt_id.toUpperCase().includes("PLACEHOLDER")) return true;
  if (typeof track.sc_url === "string" && track.sc_url.toUpperCase().includes("PLACEHOLDER")) return true;
  if (typeof track.name === "string" && track.name.toUpperCase().startsWith("PLACEHOLDER")) return true;
  return false;
}

export function validateStationManifest(station) {
  const errors = [];
  if (!station || typeof station !== "object") {
    return { ok: false, hasPlaceholders: false, errors: ["station must be an object"] };
  }
  if (!stationIdOf(station.id)) {
    errors.push(`unknown station id: ${station.id}`);
  }
  if (typeof station.title !== "string" || !station.title.trim()) {
    errors.push("missing station title");
  }
  if (!Array.isArray(station.tracks) || station.tracks.length === 0) {
    errors.push("station must have at least one track");
    return { ok: false, hasPlaceholders: false, errors };
  }
  let hasPlaceholders = false;
  for (let i = 0; i < station.tracks.length; i++) {
    const t = station.tracks[i];
    if (isPlaceholderTrack(t)) {
      hasPlaceholders = true;
      errors.push(`track[${i}] is a placeholder`);
      continue;
    }
    const checked = validateTrack(t);
    if (!checked.ok) {
      errors.push(`track[${i}]: ${checked.error}`);
      continue;
    }
    if (!t.yt_id && !t.sc_url) {
      errors.push(`track[${i}]: must have yt_id or sc_url`);
    }
    if (t.yt_id && !YT_ID_RE.test(t.yt_id)) {
      errors.push(`track[${i}]: invalid yt_id`);
    }
    if (typeof t.duration_ms !== "number" || t.duration_ms < MIN_RADIO_TRACK_MS || t.duration_ms > MAX_TRACK_DURATION_MS) {
      errors.push(`track[${i}]: duration_ms must be between ${MIN_RADIO_TRACK_MS} and ${MAX_TRACK_DURATION_MS}`);
    }
  }
  return { ok: errors.length === 0 && !hasPlaceholders, hasPlaceholders, errors };
}

export function validateManifest(manifest) {
  const errors = [];
  let hasPlaceholders = false;
  if (!manifest || typeof manifest !== "object") {
    return { ok: false, hasPlaceholders: false, errors: ["manifest must be an object"] };
  }
  if (manifest.approved !== true) {
    errors.push("manifest is not owner-approved (approved !== true)");
  }
  if (!Array.isArray(manifest.stations)) {
    errors.push("manifest.stations must be an array");
    return { ok: false, hasPlaceholders, errors };
  }
  const seen = new Set();
  for (const st of manifest.stations) {
    const res = validateStationManifest(st);
    if (res.hasPlaceholders) hasPlaceholders = true;
    if (!res.ok) errors.push(...res.errors.map((e) => `${st?.id || "?"}: ${e}`));
    if (stationIdOf(st?.id)) seen.add(stationIdOf(st.id));
  }
  for (const reqId of STATION_IDS) {
    if (!seen.has(reqId)) errors.push(`missing required station: ${reqId}`);
  }
  return { ok: errors.length === 0 && !hasPlaceholders, hasPlaceholders, errors };
}

export class HouseRadioStation {
  constructor(stationManifest, options = {}) {
    this.manifest = stationManifest;
    this.approved = options.approved === true;
    this.epochMs = options.epochMs || 0;
    this.started = false;
    this.moderation = new RoomModeration({ mode: "round-robin" });
    // Active override when listeners are inside (guest track or vote-skip offset).
    this.guestPlaying = null; // { track, start, endsAt, by, byName }
    this.scheduleSkipOffsetMs = 0;
  }

  // The station's clock (radio_clock.js); a vote-skip moves the anchor back past the song.
  _pos(nowMs) {
    return stationPosition({
      tracks: this.manifest.tracks,
      stationId: stationIdOf(this.manifest.id) || this.manifest.id,
      nowMs,
      anchorMs: this.epochMs - this.scheduleSkipOffsetMs,
    });
  }

  start() {
    const check = validateStationManifest(this.manifest);
    if (!this.approved || !check.ok) {
      this.started = false;
      return {
        ok: false,
        error: check.hasPlaceholders || !this.approved ? "placeholder_manifest" : "invalid_manifest",
        errors: !this.approved ? ["owner approval required", ...check.errors] : check.errors,
      };
    }
    this.started = true;
    return { ok: true, id: this.manifest.id, title: this.manifest.title };
  }

  // Computes current playback state. Costs nothing when empty (pure clock math).
  currentState(nowMs, activeListeners = 0) {
    if (!this.started) {
      return { ok: false, error: "station_not_started" };
    }
    if (activeListeners <= 0) {
      // Empty station: clear any transient in-memory override and compute purely from clock.
      this.guestPlaying = null;
      this.scheduleSkipOffsetMs = 0;
      const pos = this._pos(nowMs);
      return {
        ok: true,
        source: "schedule",
        now: {
          track: pos.track,
          start: pos.start,
          playing: true,
          party: { title: this.manifest.title },
        },
        index: pos.index,
        position_ms: pos.position_ms,
        remaining_ms: pos.remaining_ms,
        queue: [],
      };
    }

    // If a guest track finished, advance to next guest track or fall back to schedule.
    if (this.guestPlaying && nowMs >= this.guestPlaying.endsAt) {
      this.guestPlaying = null;
      this._promoteGuestIfAny(nowMs);
    }
    if (!this.guestPlaying && this.moderation.queue.length > 0) {
      this._promoteGuestIfAny(nowMs);
    }

    if (this.guestPlaying) {
      return {
        ok: true,
        source: "guest_queue",
        now: {
          track: this.guestPlaying.track,
          start: this.guestPlaying.start,
          playing: true,
          party: { title: this.manifest.title },
        },
        by: this.guestPlaying.by,
        position_ms: nowMs - this.guestPlaying.start,
        remaining_ms: Math.max(0, this.guestPlaying.endsAt - nowMs),
        queue: this.moderation.queue,
      };
    }

    const pos = this._pos(nowMs);
    return {
      ok: true,
      source: "schedule",
      now: {
        track: pos.track,
        start: pos.start,
        playing: true,
        party: { title: this.manifest.title },
      },
      index: pos.index,
      position_ms: pos.position_ms,
      remaining_ms: pos.remaining_ms,
      queue: this.moderation.queue,
    };
  }

  _promoteGuestIfAny(nowMs) {
    const next = this.moderation.dequeueNext();
    if (!next) return false;
    this.guestPlaying = {
      track: next.track,
      start: nowMs,
      endsAt: nowMs + next.track.duration_ms,
      by: next.by,
      byName: next.byName,
    };
    return true;
  }

  async enqueueGuest(member, track, nowMs, activeListeners) {
    if (!this.started) return { ok: false, error: "station_not_started" };
    if (activeListeners <= 0) return { ok: false, error: "station_empty" };
    return await this.moderation.enqueue(member, track, nowMs, { validateTrackFn: validateTrack });
  }

  voteSkip(member, activeListeners, nowMs) {
    if (!this.started) return { ok: false, error: "station_not_started" };
    if (activeListeners <= 0) return { ok: false, error: "station_empty" };
    const res = this.moderation.voteSkip(member, activeListeners);
    if (!res.ok || !res.skipped) return res;

    if (this.guestPlaying) {
      this.guestPlaying = null;
      this._promoteGuestIfAny(nowMs);
    } else if (this.moderation.queue.length > 0) {
      this._promoteGuestIfAny(nowMs);
    } else {
      // Advance schedule past the remaining duration of the current scheduled track.
      const pos = this._pos(nowMs);
      this.scheduleSkipOffsetMs += pos.remaining_ms + 1;
    }
    return { ...res, state: this.currentState(nowMs, activeListeners) };
  }
}

export async function routeRadio(request, env, url) {
  const manifest = env?.RADIO_MANIFEST || DEFAULT_RADIO_MANIFEST;

  if (url.pathname === "/api/radio" || url.pathname === "/api/radio/") {
    if (request.method !== "GET") {
      return new Response("GET only\n", { status: 405, headers: { allow: "GET" } });
    }
    const check = validateManifest(manifest);
    const stations = (manifest.stations || []).map((st) => {
      const sc = validateStationManifest(st);
      const ready = manifest.approved === true && sc.ok;
      const id = stationIdOf(st.id) || st.id;
      return {
        id,
        title: st.title,
        tag: id,
        theme: vibeDef(id)?.theme || null,
        ready,
        ...(ready ? {} : { reason: sc.hasPlaceholders || !manifest.approved ? "placeholder_manifest" : "invalid_manifest" }),
      };
    });
    return jsonResponse({ approved: manifest.approved === true, valid: check.ok, stations });
  }

  // POST /api/radio/<id>/join — wires an approved House Radio station to its live radio PublicRoom
  // (tier="radio", mode="round-robin") so listeners can queue tracks and vote-skip.
  const joinMatch = url.pathname.match(/^\/api\/radio\/([a-z]+)\/join$/);
  if (joinMatch) {
    if (request.method !== "POST") {
      return new Response("POST only\n", { status: 405, headers: { allow: "POST" } });
    }
    if (!isAllowedOrigin(request, env)) {
      return jsonResponse({ error: "origin_not_allowed" }, 403);
    }
    const ip = clientIpFromRequest(request);
    const p48 = normalizeIpForReport(request.headers.get("CF-Connecting-IP") || "");
    if (!(await checkLayeredRateLimit(env, { ipBinding: "RADIO_JOIN", ipKey: ip, prefix48Key: p48 }))) {
      return jsonResponse({ error: "rate_limited" }, 429);
    }
    const ready = checkV060Ready(env);
    if (!ready.ok) return jsonResponse({ error: ready.reason }, 503);
    const stManifest = findStation(manifest, joinMatch[1]);
    if (!stManifest) return jsonResponse({ error: "station_not_found" }, 404);
    const id = stManifest.id;
    const station = new HouseRadioStation(stManifest, { approved: manifest.approved === true });
    const started = station.start();
    if (!started.ok) {
      return jsonResponse({ error: started.error, station_id: id }, 503);
    }
    const parsed = await readJsonBody(request);
    if (!parsed.ok) return jsonResponse({ error: parsed.error }, parsed.status);

    const baseDoor = `radio_${id}_0001`;
    let targetDoor = baseDoor;
    const state = station.currentState(Date.now(), 1);
    const joinRaw = JSON.stringify({ role: "listener", name: safeString(parsed.body.name, "Listener") });
    for (let hop = 0; hop <= 10; hop++) {
      const stub = env.PUBLIC_ROOMS.get(env.PUBLIC_ROOMS.idFromName(targetDoor));
      if (hop === 0) {
        const cfgRaw = JSON.stringify({ door: targetDoor, tier: "radio", cap: 500, title: stManifest.title, tag: stationIdOf(stManifest.id), listed: true, now: state.now, tracks: stManifest.tracks, epoch_ms: 0, station: stationIdOf(stManifest.id) });
        const cfgSig = await signInternalAuth(env.DIRECTORY_SECRET, "config", targetDoor, cfgRaw);
        const cfgRes = await stub.fetch(new Request("https://public-room/internal/config", {
          method: "POST",
          headers: { "content-type": "application/json", "X-Noobify-Door": targetDoor, "X-Noobify-Room-Auth": cfgSig },
          body: cfgRaw,
        }));
        if (!cfgRes || !cfgRes.ok) {
          return jsonResponse({ error: "station_config_failed", status: cfgRes?.status || 500 }, 503);
        }
      }
      const joinSig = await signInternalAuth(env.DIRECTORY_SECRET, "internal-join", targetDoor, joinRaw);
      const res = await stub.fetch(new Request("https://public-room/internal/join", {
        method: "POST",
        headers: { "content-type": "application/json", "X-Noobify-Door": targetDoor, "X-Noobify-Room-Auth": joinSig },
        body: joinRaw,
      }));
      if (!res.ok) return res;
      const data = await res.json();
      if (data.overflow === true && typeof data.redirect_door === "string" && hop < 10) {
        targetDoor = data.redirect_door;
        continue;
      }
      return jsonResponse({
        ...data,
        door: targetDoor,
        ...(targetDoor !== baseDoor ? { overflow_from: baseDoor } : {}),
        station: { id: stationIdOf(id), title: stManifest.title, theme: vibeDef(id)?.theme || null },
        now: data.now || state.now,
      });
    }
    return jsonResponse({ error: "room_full", cap: 500 }, 429);
  }

  const m = url.pathname.match(/^\/api\/radio\/([a-z]+)$/);
  if (m) {
    if (request.method !== "GET") {
      return new Response("GET only\n", { status: 405, headers: { allow: "GET" } });
    }
    const stManifest = findStation(manifest, m[1]);
    if (!stManifest) return jsonResponse({ error: "station_not_found" }, 404);
    const id = stManifest.id;
    const station = new HouseRadioStation(stManifest, { approved: manifest.approved === true });
    const started = station.start();
    if (!started.ok) {
      return jsonResponse({
        error: started.error,
        station_id: id,
        message: "Station manifest contains placeholder tracks or lacks owner approval.",
      }, 503);
    }
    const state = station.currentState(Date.now(), 0);
    return jsonResponse({
      station: { id: stationIdOf(stManifest.id), title: stManifest.title, tag: stationIdOf(stManifest.id), theme: vibeDef(stManifest.id)?.theme || null },
      ...state,
    });
  }

  return null;
}
