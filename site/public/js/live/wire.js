export const WIRE_VERSION = 2;

// Far over what a room's queue holds; a few packed bytes may name no more songs than this.
export const MAX_QUEUE_LEN = 256;

// The packed frames that carry a time, which only the room's time zero gives a meaning.
const TIMED_CODES = new Set([1, 3, 4, 5]);

const ROLES = ["listener", "host", "cohost", "stranger"];
const REACTS = ["heart", "fire", "laugh", "wow", "cry", "hands", "skull", "notes", "hundred", "headphones", "mindblown"];

class UnreadableWireFrame extends Error {}

function unreadable(what) {
  throw new UnreadableWireFrame(`wire: ${what}`);
}

const isObject = (v) => typeof v === "object" && v !== null && !Array.isArray(v);

function tuple(v, minLength, maxLength = minLength) {
  if (!Array.isArray(v) || v.length < minLength || v.length > maxLength) unreadable("tuple");
  return v;
}

function text(v) {
  if (typeof v !== "string") unreadable("text");
  return v;
}

function safeInteger(v) {
  if (!Number.isSafeInteger(v)) unreadable("number");
  return v;
}

function wordAt(list, place) {
  if (!Number.isInteger(place) || place < 0 || place >= list.length) unreadable("place");
  return list[place];
}

function member(v) {
  const [id, name, role, dj] = tuple(v, 4);
  if (dj !== 0 && dj !== 1) unreadable("member");
  return { id: text(id), name: text(name), role: wordAt(ROLES, role), dj: dj === 1 };
}

export function createWireDecoder() {
  let epoch = null;
  let heldQueueTexts = null;

  const time = (v) => safeInteger(safeInteger(v) + epoch);

  const presence = (v, { mayLackName }) => {
    const t = tuple(v, mayLackName ? 1 : 2, 3);
    if (t.length === 1) return { id: text(t[0]), active: false };
    if (t.length === 2) return { id: text(t[0]), name: text(t[1]), active: false };
    return { id: text(t[0]), name: text(t[1]), active: true, expires_at: time(t[2]) };
  };

  const heldSong = (place) => {
    if (!heldQueueTexts || !Number.isInteger(place) || place < 0 || place >= heldQueueTexts.length) unreadable("queue place");
    return JSON.parse(heldQueueTexts[place]);
  };

  const queueFromDelta = (v) => {
    const t = tuple(v, 1, Infinity);
    if (!heldQueueTexts || t[0] !== heldQueueTexts.length) unreadable("queue base");
    const out = [];
    for (const op of t.slice(1)) {
      const room = MAX_QUEUE_LEN - out.length;
      if (room < 1) unreadable("queue length");
      if (isObject(op)) {
        out.push(op);
      } else if (Array.isArray(op)) {
        const [from, count] = tuple(op, 2);
        if (!Number.isInteger(count) || count < 2) unreadable("queue run");
        if (count > room) unreadable("queue length");
        for (let i = 0; i < count; i++) out.push(heldSong(from + i));
      } else {
        out.push(heldSong(op));
      }
    }
    return out;
  };

  const unpack = (code, v) => {
    if (epoch === null && TIMED_CODES.has(code)) unreadable("time before the room's time zero");
    switch (code) {
      case 1: {
        const t = tuple(v, 1, Infinity);
        if (t.length % 2 !== 1) unreadable("reacts");
        const counts = [];
        for (let i = 1; i < t.length; i += 2) {
          if (typeof t[i + 1] !== "number") unreadable("reacts");
          counts.push([typeof t[i] === "string" ? t[i] : wordAt(REACTS, t[i]), t[i + 1]]);
        }
        return ["reacts", { e: Object.fromEntries(counts), at: time(t[0]) }];
      }
      case 2:
        return ["queue", queueFromDelta(v)];
      case 3: {
        const [id, from, name, said, at] = tuple(v, 5);
        return ["chat", { id: text(id), from: text(from), name: text(name), text: text(said), at: time(at) }];
      }
      case 4:
        return ["typing", presence(v, { mayLackName: false })];
      case 5:
        return ["picking", presence(v, { mayLackName: true })];
      case 6: {
        const t = tuple(v, 2, Infinity);
        const seq = safeInteger(t[0]);
        const delta = Array.isArray(t[1]) ? { add: t.slice(1).map(member) } : { remove: t.slice(1).map(text) };
        return ["roster", { seq, prev: seq - 1, delta }];
      }
      case 7: {
        const t = tuple(v, 1, Infinity);
        return ["roster", { seq: safeInteger(t[0]), full: true, members: t.slice(1).map(member) }];
      }
      case 8: {
        const t = tuple(v, 1, 2);
        return ["skip", { reason: text(t[0]), next: t.length === 1 ? null : heldSong(t[1]) }];
      }
      case 9:
        return ["dj_id", v];
      case 10: {
        const [votes, needed] = tuple(v, 2);
        return ["vote_skip", { votes: safeInteger(votes), needed: safeInteger(needed) }];
      }
      default:
        return unreadable("key");
    }
  };

  const noteEpoch = (wire) => {
    if (isObject(wire) && Number.isSafeInteger(wire.t0)) epoch = wire.t0;
  };

  return function decode(raw) {
    let parsed;
    try {
      parsed = JSON.parse(raw);
    } catch {
      return null;
    }
    if (!parsed || typeof parsed !== "object") return null;
    let frame = parsed;
    if (Array.isArray(parsed)) {
      if (parsed.length % 2 !== 0) unreadable("pairs");
      for (let i = 0; i < parsed.length; i += 2) if (parsed[i] === "wire") noteEpoch(parsed[i + 1]);
      const pairs = [];
      for (let i = 0; i < parsed.length; i += 2) {
        const key = parsed[i];
        const value = parsed[i + 1];
        pairs.push(typeof key === "string" ? [key, value] : unpack(key, value));
      }
      frame = Object.fromEntries(pairs);
    } else {
      noteEpoch(frame.wire);
    }
    if (Object.prototype.hasOwnProperty.call(frame, "queue")) {
      heldQueueTexts = Array.isArray(frame.queue) ? frame.queue.map((item) => JSON.stringify(item)) : null;
    }
    return frame;
  };
}
