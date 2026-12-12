// Shared in-process Cloudflare Workers / Durable Object test harness for v0.6.0 tests.
// Includes:
// - Real node:sqlite DO storage.sql shim for Directory.
// - DO storage shim enforcing Cloudflare's 128-key batch delete limit, boolean delete()
//   return for atomic single-use, blockConcurrencyWhile(), and write/alarm counters.
// - Eviction helpers (evictRoom, evictDirectory, evictMatchmaker) that drop all in-memory
//   state while preserving storage and live sockets.

import { DatabaseSync } from "node:sqlite";
import { canonicalVibe } from "./src/vibes.js";
const _resetProcessPairBlocks = (await import("./src/pair_blocks.js").catch(() => ({})))._resetProcessPairBlocks || (() => {});

// Matchmaker shards are keyed by the current vibe id; tests may name a shard by an older
// vibe name ("vibe:chill"), which is the same shard.
const shardId = (id) => {
  const m = /^vibe:(.+)$/.exec(String(id));
  return m && canonicalVibe(m[1]) ? `vibe:${canonicalVibe(m[1])}` : id;
};

export const TEST_DIR_SECRET = "test-directory-secret-key-0123456789abcdef";
export const TEST_OWNER_SECRET = "test-owner-admin-secret-key-fedcba9876543210";

export class FakeSocket {
  constructor() {
    this.got = [];
    this.readyState = 1;
    this.kept = null;
    this.code = null;
    this.reason = null;
  }
  send(s) {
    if (this.readyState !== 1) throw new Error("closed");
    this.got.push(JSON.parse(s));
  }
  close(code = 1000, reason = "") {
    if (this.readyState === 3) return;
    this.readyState = 3;
    this.code = code;
    this.reason = reason;
  }
  serializeAttachment(v) {
    const s = JSON.stringify(v);
    if (s.length > 2048) throw new Error("attachment too big");
    this.kept = s;
  }
  deserializeAttachment() {
    return this.kept ? JSON.parse(this.kept) : null;
  }
}

export function installGlobals() {
  globalThis.WebSocketPair = class {
    constructor() {
      return { 0: new FakeSocket(), 1: new FakeSocket() };
    }
  };
  if (!globalThis.__nativeResponse) {
    const NativeResponse = globalThis.Response;
    globalThis.__nativeResponse = NativeResponse;
    globalThis.Response = class TestResponse {
      constructor(body, init = {}) {
        if (init.status === 101) {
          this.status = 101;
          this.ok = false;
          this.headers = new Headers(init.headers || {});
          this.webSocket = init.webSocket;
          return;
        }
        return new NativeResponse(body, init);
      }
      static json(data, init) {
        return NativeResponse.json(data, init);
      }
      static redirect(url, status) {
        return NativeResponse.redirect(url, status);
      }
    };
  }
}

export function makeKvStorage(counters) {
  const map = new Map();
  let alarm = null;
  const storage = {
    get: async (k) => {
      const v = map.get(k);
      return v === undefined ? undefined : structuredClone(v);
    },
    put: async (k, v) => {
      counters.puts++;
      map.set(k, structuredClone(v));
    },
    delete: async (k) => {
      if (Array.isArray(k)) {
        // Cloudflare DO storage.delete() throws if given > 128 keys!
        if (k.length > 128) throw new Error("Cannot delete more than 128 keys at once");
        let n = 0;
        for (const x of k) {
          if (map.delete(x)) n++;
        }
        counters.deletes++;
        return n;
      }
      counters.deletes++;
      return map.delete(k);
    },
    deleteAll: async () => {
      counters.deletes++;
      map.clear();
    },
    list: async ({ prefix = "" } = {}) => {
      const out = new Map();
      for (const [k, v] of map) {
        if (k.startsWith(prefix)) out.set(k, structuredClone(v));
      }
      return out;
    },
    getAlarm: async () => alarm,
    setAlarm: async (t) => {
      counters.alarms++;
      alarm = t;
    },
    deleteAlarm: async () => {
      alarm = null;
    },
  };
  return {
    storage,
    map,
    getAlarm: () => alarm,
    clearAlarm: () => { alarm = null; },
  };
}

export function makeSqlStorage(counters) {
  const db = new DatabaseSync(":memory:");
  let alarm = null;
  const sql = {
    exec(query, ...bindings) {
      const stmt = db.prepare(query);
      const upper = query.trim().toUpperCase();
      if (upper.startsWith("SELECT")) {
        const rows = stmt.all(...bindings);
        return { toArray: () => rows, one: () => rows[0] };
      }
      counters.sqlWrites++;
      stmt.run(...bindings);
      return { toArray: () => [], one: () => undefined };
    },
  };
  return {
    state: {
      storage: {
        sql,
        getAlarm: async () => alarm,
        setAlarm: async (t) => {
          counters.alarms++;
          alarm = t;
        },
        deleteAlarm: async () => void (alarm = null),
      },
    },
    getAlarm: () => alarm,
    clearAlarm: () => { alarm = null; },
    db,
  };
}

export async function makeFullEnv(overrides = {}) {
  // A fresh env stands for a fresh relay process: no pair blocks carried over in memory.
  if (overrides.keepProcessBlocks !== true) _resetProcessPairBlocks();
  delete overrides.keepProcessBlocks;
  installGlobals();
  const { PublicRoom } = await import("./src/public_room.js");
  const { Directory } = await import("./src/directory.js");
  const { Matchmaker } = await import("./src/matchmaker.js");

  const counters = {
    puts: 0,
    deletes: 0,
    alarms: 0,
    sqlWrites: 0,
    doRequests: 0,
  };

  const passLimiter = { async limit() { return { success: true }; } };
  const env = {
    PUBLIC_ROOMS_ENABLED: "1",
    PUBLIC_CHAT_ENABLED: "0",
    DIRECTORY_SECRET: TEST_DIR_SECRET,
    OWNER_SECRET: TEST_OWNER_SECRET,
    ROOMS_LIST: passLimiter,
    ROOMS_JOIN: passLimiter,
    ROOMS_CREATE: passLimiter,
    OPENS: passLimiter,
    MATCH_ENQUEUE: passLimiter,
    MATCH_STATUS: passLimiter,
    MATCH_STATUS_IP: passLimiter,
    MATCH_BLOCK_IP: passLimiter,
    RADIO_JOIN: passLimiter,
    OWNER_ADMIN: passLimiter,
    ...overrides,
  };

  // Directory DO (singleton "global")
  const dirStore = makeSqlStorage(counters);
  let dirObj = new Directory(dirStore.state, env);
  if (env.PUBLIC_CHAT_ENABLED === "1" && !overrides._leaveChatRowMissing) {
    dirObj.ensureSchema();
    dirObj.setSetting("chat_killed", "0", Date.now());
  }
  env.DIRECTORY = {
    idFromName: (name) => name,
    get: () => ({
      fetch: async (req) => {
        counters.doRequests++;
        return await dirObj.fetch(req);
      },
    }),
    _obj: () => dirObj,
    _store: dirStore,
    _evict: () => {
      dirObj = new Directory(dirStore.state, env);
      return dirObj;
    },
  };

  // PublicRoom DO instances
  const rooms = new Map();
  const makeRoomInst = (door) => {
    const sockets = [];
    const kv = makeKvStorage(counters);
    const state = {
      storage: kv.storage,
      blockConcurrencyWhile: (fn) => Promise.resolve().then(fn),
      acceptWebSocket: (ws, tags) => sockets.push({ ws, tags }),
      getWebSockets: (tag) => sockets.filter((s) => (!tag || s.tags.includes(tag)) && s.ws.readyState !== 3).map((s) => s.ws),
    };
    const room = new PublicRoom(state, env);
    return { room, state, sockets, kv, door };
  };
  env.PUBLIC_ROOMS = {
    idFromName: (name) => name,
    get: (id) => {
      if (!rooms.has(id)) rooms.set(id, makeRoomInst(id));
      const inst = rooms.get(id);
      return {
        fetch: async (req) => {
          counters.doRequests++;
          return await inst.room.fetch(req);
        },
      };
    },
    _inst: (id) => rooms.get(id),
    _evict: (id) => {
      const prev = rooms.get(id);
      if (!prev) return null;
      // Drop all in-memory JS state while keeping storage and live sockets!
      prev.room = new PublicRoom(prev.state, env);
      return prev.room;
    },
  };

  // Matchmaker DO shards
  const mmShards = new Map();
  const makeMmInst = () => {
    const kv = makeKvStorage(counters);
    const state = { storage: kv.storage };
    const mm = new Matchmaker(state, env);
    return { mm, kv, state };
  };
  env.MATCHMAKER = {
    idFromName: (name) => name,
    get: (rawId) => {
      const id = shardId(rawId);
      if (!mmShards.has(id)) mmShards.set(id, makeMmInst());
      const inst = mmShards.get(id);
      return {
        fetch: async (req) => {
          counters.doRequests++;
          return await inst.mm.fetch(req);
        },
      };
    },
    _shard: (id) => mmShards.get(shardId(id)),
    _evict: (id) => {
      const prev = mmShards.get(shardId(id));
      if (!prev) return null;
      prev.mm = new Matchmaker(prev.state, env);
      return prev.mm;
    },
  };

  return {
    env,
    counters,
    rooms,
    mmShards,
    advanceRoom: async (door, ms, setNow) => {
      setNow(ms);
      const inst = rooms.get(door);
      if (!inst) return;
      const windowStart = Date.now();
      let firesInSec = 0;
      while (inst.kv.getAlarm() !== null && inst.kv.getAlarm() <= Date.now()) {
        if (Date.now() - windowStart < 1000 && ++firesInSec > 5) {
          throw new Error(`RUNAWAY_ALARM_LOOP in PublicRoom(${door}): >5 alarms in 1 virtual second`);
        }
        inst.kv.clearAlarm();
        await inst.room.alarm();
      }
    },
    advanceDir: async (ms, setNow) => {
      setNow(ms);
      const windowStart = Date.now();
      let firesInSec = 0;
      while (dirStore.getAlarm() !== null && dirStore.getAlarm() <= Date.now()) {
        if (Date.now() - windowStart < 1000 && ++firesInSec > 5) {
          throw new Error("RUNAWAY_ALARM_LOOP in Directory: >5 alarms in 1 virtual second");
        }
        dirStore.clearAlarm();
        await dirObj.alarm();
      }
    },
    advanceMm: async (vibe, ms, setNow) => {
      setNow(ms);
      const sh = mmShards.get(shardId(`vibe:${vibe}`));
      if (!sh) return;
      const windowStart = Date.now();
      let firesInSec = 0;
      while (sh.kv.getAlarm() !== null && sh.kv.getAlarm() <= Date.now()) {
        if (Date.now() - windowStart < 1000 && ++firesInSec > 5) {
          throw new Error(`RUNAWAY_ALARM_LOOP in Matchmaker(${vibe}): >5 alarms in 1 virtual second`);
        }
        sh.kv.clearAlarm();
        await sh.mm.alarm();
      }
    },
  };
}
