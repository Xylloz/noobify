// Shared HTTP + WebSocket relay client for House Radio, Public Rooms, and Duets.
// Never puts tickets, receipts, queue tokens, host keys, or handoff codes in URLs or logs.

import { wsBaseFromRelay } from "./config.js";
import { solveWork } from "./pow.js";
import { createWireDecoder, WIRE_VERSION } from "./wire.js";

let plainWireOnlyFromNowOn = false;

// Opportunistic server clock offset from HTTP Date headers (if exposed by CORS or same-origin).
// Ignored below 1.5 s so 1-second HTTP Date rounding does not jitter well-synced clocks.
let clockOffsetMs = 0;

export function getClockOffsetMs() {
  return clockOffsetMs;
}

export function resetClockOffsetMs() {
  clockOffsetMs = 0;
}

export function updateClockOffsetFromDateHeader(dateHeader, nowMs = Date.now()) {
  if (typeof dateHeader !== "string" || !dateHeader.trim()) return clockOffsetMs;
  const serverMs = Date.parse(dateHeader);
  if (!Number.isFinite(serverMs)) return clockOffsetMs;
  const diff = serverMs - nowMs;
  if (Math.abs(diff) <= 1500) {
    clockOffsetMs = 0;
  } else {
    clockOffsetMs = Math.round(diff);
  }
  return clockOffsetMs;
}

export async function relayFetch(relayOrigin, path, { method = "GET", body, headers = {}, keepalive = false, signal } = {}) {
  const reqHeaders = { ...headers };
  let payload;
  if (body !== undefined) {
    reqHeaders["content-type"] = "application/json";
    payload = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch(`${relayOrigin}${path}`, {
      method,
      headers: reqHeaders,
      body: payload,
      mode: "cors",
      credentials: "omit",
      cache: "no-store",
      redirect: "error",
      keepalive,
      signal,
    });
  } catch {
    return { ok: false, status: 0, data: { error: "network_error" } };
  }
  const dateHeader = res.headers?.get?.("date");
  if (dateHeader) updateClockOffsetFromDateHeader(dateHeader);
  let data = {};
  try {
    data = await res.json();
  } catch {
    data = {};
  }
  return { ok: res.ok, status: res.status, data };
}

export function getStations(relayOrigin, signal) {
  return relayFetch(relayOrigin, "/api/radio", { signal });
}

export function getStationNow(relayOrigin, stationId, signal) {
  return relayFetch(relayOrigin, `/api/radio/${encodeURIComponent(stationId)}`, { signal });
}

export function joinStation(relayOrigin, stationId, name) {
  return relayFetch(relayOrigin, `/api/radio/${encodeURIComponent(stationId)}/join`, {
    method: "POST",
    body: { name: name || "Listener" },
  });
}

export function getRooms(relayOrigin, { tag = "", sort = "momentum", limit = 20, offset = 0 } = {}, signal) {
  const q = new URLSearchParams();
  if (tag) q.set("tag", tag);
  q.set("sort", sort);
  q.set("limit", String(limit));
  q.set("offset", String(offset));
  return relayFetch(relayOrigin, `/api/rooms?${q.toString()}`, { signal });
}

export function quickJoinRoom(relayOrigin, { tag = "", exclude = [] } = {}) {
  return relayFetch(relayOrigin, "/api/rooms/quick-join", {
    method: "POST",
    body: { tag, exclude },
  });
}

// The relay's small proof of work, solved before the actions that cost it most (a match, a new
// room). A relay that does not ask for one (404) is simply not given one.
export async function workHeader(relayOrigin, action, signal) {
  const res = await relayFetch(relayOrigin, `/api/pow?action=${encodeURIComponent(action)}`, { signal });
  if (!res.ok || !res.data?.id) return {};
  const nonce = await solveWork({ salt: String(res.data.salt || ""), action: String(res.data.action || action), bits: Number(res.data.bits) || 0 }, { signal });
  return nonce === null ? {} : { "X-Noobify-Work": `${res.data.id}.${nonce}` };
}

export async function createPublicRoom(relayOrigin, { title, tag, name, listed = true }) {
  return relayFetch(relayOrigin, "/api/rooms/create", {
    method: "POST",
    headers: await workHeader(relayOrigin, "rooms_create"),
    body: { title, tag, name, listed },
  });
}

// The bundled popular songs ({ items: [{ id, title, artist, album, art, durationMs, bpm, ytId|null }] }): one file, kept a day.
export function getCatalog(relayOrigin, signal) {
  return relayFetch(relayOrigin, "/api/catalog", { signal });
}

// Search the relay's song catalogue: up to 12 { id, title, artist, album, art, durationMs, explicit }.
export function searchSongs(relayOrigin, q, signal) {
  return relayFetch(relayOrigin, `/api/search?q=${encodeURIComponent(q)}`, { signal });
}

// One person picked this song: its video, length and tempo. { error: "busy" | "none" } when it cannot.
export async function resolveSong(relayOrigin, id, signal) {
  const res = await relayFetch(relayOrigin, `/api/resolve?id=${encodeURIComponent(id)}`, { signal });
  if (res.ok) rememberResolved(relayOrigin, id, res.data);
  return res;
}

// What this page got from /api/resolve?id=, so that a refusal by the embed can be told back. Only
// those videos: a pasted link (/api/resolve?url=) is never remembered, and a video that was pasted is
// left out even when a search also resolved it, so a pasted link is never reported.
const pastedVideos = new Set();
const resolvedVideos = new Map(); // videoId -> { origin, key }
const reportedSongs = new Set(); // origin|key: one report per song per page load
const MAX_REMEMBERED = 60;

function rememberPasted(id) {
  if (typeof id !== "string") return;
  pastedVideos.add(id);
  if (pastedVideos.size > MAX_REMEMBERED) pastedVideos.delete(pastedVideos.values().next().value);
}

function rememberResolved(origin, key, data) {
  const ids = [data?.ytId, ...(Array.isArray(data?.candidates) ? data.candidates.map((c) => c?.ytId) : [])];
  for (const id of ids) {
    if (typeof id !== "string" || !/^[A-Za-z0-9_-]{11}$/.test(id)) continue;
    resolvedVideos.delete(id);
    resolvedVideos.set(id, { origin, key });
    if (resolvedVideos.size > MAX_REMEMBERED) resolvedVideos.delete(resolvedVideos.keys().next().value);
  }
}

// The embed refused a video (error 101 or 150) and the player moved on to the next one: tell the
// relay once, with no wait and no answer read. Nothing but the song's catalogue id, the video id and
// the code is sent, with no credentials. Returns whether a report was sent.
export function reportEmbedRefusal(videoId, code) {
  if (Number(code) !== 101 && Number(code) !== 150) return false;
  const found = resolvedVideos.get(videoId);
  if (!found || pastedVideos.has(videoId)) return false;
  const song = `${found.origin}|${found.key}`;
  if (reportedSongs.has(song)) return false;
  reportedSongs.add(song);
  relayFetch(found.origin, "/api/resolve/report", { method: "POST", body: { key: found.key, videoId, code: Number(code) }, keepalive: true }).catch(() => {});
  return true;
}

// A pasted YouTube address, checked by the relay like a picked song (music, embeddable, not too long):
// { ytId, title, artist, durationMs, candidates } or { error: "none" | "busy" | "invalid_link" }. Only the
// relay reads the address; it asks YouTube about the video alone.
export async function resolveLink(relayOrigin, url, signal) {
  const res = await relayFetch(relayOrigin, `/api/resolve?url=${encodeURIComponent(url)}`, { signal });
  if (res.ok) for (const id of [res.data?.ytId, ...(Array.isArray(res.data?.candidates) ? res.data.candidates.map((c) => c?.ytId) : [])]) rememberPasted(id);
  return res;
}

export function getLyrics(relayOrigin, { artist, title, durationMs }, signal) {
  const q = new URLSearchParams({ artist: artist || "", title: title || "" });
  if (durationMs) q.set("durationMs", String(Math.round(durationMs)));
  return relayFetch(relayOrigin, `/api/lyrics?${q.toString()}`, { signal });
}

export function joinPublicRoom(relayOrigin, door, { name, hostKey } = {}) {
  const headers = {};
  if (hostKey) headers["X-Noobify-Host-Key"] = hostKey;
  return relayFetch(relayOrigin, `/api/rooms/${encodeURIComponent(door)}/join`, {
    method: "POST",
    headers,
    body: { name: name || "Listener" },
  });
}

// Everybody waits in one pool; the relay keeps this path for it ("anything" was its name
// when there was a pool per mood).
const MATCH_PATH = "/api/match/anything";

export async function matchEnqueue(relayOrigin, { name, tags, queueToken } = {}) {
  const body = { name: name || "Stranger" };
  if (tags?.length) body.tags = tags;
  if (queueToken) body.queue_token = queueToken;
  return relayFetch(relayOrigin, `${MATCH_PATH}/enqueue`, {
    method: "POST",
    headers: await workHeader(relayOrigin, "match_enqueue"),
    body,
  });
}

export function matchStatus(relayOrigin, { queueToken, epoch }) {
  const body = { queue_token: queueToken };
  if (epoch) body.epoch = epoch;
  return relayFetch(relayOrigin, `${MATCH_PATH}/status`, {
    method: "POST",
    body,
  });
}

export function matchLeave(relayOrigin, queueToken, { keepalive = false } = {}) {
  return relayFetch(relayOrigin, `${MATCH_PATH}/leave`, {
    method: "POST",
    body: { queue_token: queueToken },
    keepalive,
  });
}

export function matchBlock(relayOrigin, { queueToken, peerMatchId, matchReceipt }) {
  return relayFetch(relayOrigin, `${MATCH_PATH}/block`, {
    method: "POST",
    body: {
      queue_token: queueToken,
      peer_match_id: peerMatchId,
      match_receipt: matchReceipt,
    },
  });
}

// Applies full or delta roster frames from PublicRoom, returning whether seq had a gap.
export function applyRosterUpdate(state, rosterFrame) {
  if (!rosterFrame || typeof rosterFrame !== "object") return { gap: false };
  if (rosterFrame.full && Array.isArray(rosterFrame.members)) {
    state.seq = Number(rosterFrame.seq) || 0;
    state.members = rosterFrame.members.map((m) => ({ ...m }));
    return { gap: false };
  }
  const prev = Number(rosterFrame.prev);
  const seq = Number(rosterFrame.seq);
  if (Number.isInteger(prev) && prev !== state.seq) {
    return { gap: true };
  }
  const delta = rosterFrame.delta;
  if (delta && typeof delta === "object") {
    const byId = new Map(state.members.map((m) => [m.id, m]));
    if (Array.isArray(delta.remove)) {
      for (const id of delta.remove) byId.delete(id);
    }
    if (Array.isArray(delta.add)) {
      for (const m of delta.add) if (m && m.id) byId.set(m.id, { ...m });
    }
    if (Array.isArray(delta.update)) {
      for (const m of delta.update) if (m && m.id) byId.set(m.id, { ...(byId.get(m.id) || {}), ...m });
    }
    state.members = [...byId.values()];
    if (Number.isInteger(seq)) state.seq = seq;
  }
  return { gap: false };
}

export class RoomSocket {
  constructor({ relayOrigin, door, ticket, name, onEvent, onClose }) {
    this.relayOrigin = relayOrigin;
    this.door = door;
    this._ticket = ticket;
    this._name = name;
    this.onEvent = onEvent || (() => {});
    this.onClose = onClose || (() => {});
    this.ws = null;
    this.closedByUser = false;
    this.authed = false;
    this.roster = { seq: 0, members: [] };
  }

  connect() {
    const wsBase = wsBaseFromRelay(this.relayOrigin);
    if (!wsBase) {
      this.onEvent({ type: "error", error: "network_error" });
      return;
    }
    const ws = new WebSocket(`${wsBase}/api/rooms/${encodeURIComponent(this.door)}/ws`);
    this.ws = ws;
    const decode = createWireDecoder();
    let wireBroken = false; // What comes while the socket closes is not read: a frame before it is missing.
    ws.addEventListener("open", () => {
      if (this.closedByUser) {
        try {
          ws.close(1000, "leave");
        } catch {}
        return;
      }
      const auth = { ticket: this._ticket };
      if (this._name) auth.name = this._name;
      if (!plainWireOnlyFromNowOn) auth.wire = WIRE_VERSION;
      this._ticket = null; // Clear single-use ticket from memory after sending.
      this.send({ auth });
    });
    ws.addEventListener("message", (ev) => {
      if (this.closedByUser || wireBroken) return;
      let msg;
      try {
        msg = decode(String(ev.data));
      } catch {
        wireBroken = true;
        plainWireOnlyFromNowOn = true;
        try {
          ws.close(4400, "wire");
        } catch {}
        return;
      }
      if (!msg) return;
      if (msg.authed === true) this.authed = true;
      if (msg.roster) {
        const res = applyRosterUpdate(this.roster, msg.roster);
        if (res.gap) this.send({ roster_sync: {} });
      }
      this.onEvent({ type: "frame", msg, roster: this.roster.members });
    });
    ws.addEventListener("close", (ev) => {
      this.onClose({ code: ev.code, reason: ev.reason || "", byUser: this.closedByUser });
    });
    ws.addEventListener("error", () => {
      this.onEvent({ type: "ws_error" });
    });
  }

  isOpen() {
    return Boolean(this.ws && this.ws.readyState === WebSocket.OPEN);
  }

  send(frame) {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return false;
    try {
      this.ws.send(JSON.stringify(frame));
      return true;
    } catch {
      return false;
    }
  }

  close(code = 1000, reason = "leave") {
    this.closedByUser = true;
    if (this.ws && (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)) {
      try {
        this.ws.close(code, reason);
      } catch {}
    }
  }
}
