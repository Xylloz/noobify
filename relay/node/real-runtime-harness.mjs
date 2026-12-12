// Real-runtime drop-in replacement for relay/test-v060-harness.mjs.
// Backs makeFullEnv() with the REAL relay/node/runtime.mjs:
// - Real node:sqlite (kv.sqlite + directory.sqlite, WAL, NORMAL, secure_delete=ON)
// - Real TieredKvStorage & SqlStorageAdapter
// - Real AlarmScheduler with controlled external clock (nowFn: () => Date.now())
// - Real per-DO FIFO ObjectGate (including T1 per-event lock ownership)
// - Real RelayWebSocket (zero-JSON attachments, 2048-byte cap)

import { canonicalVibe } from "../src/vibes.js";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createNodeRuntime, getActiveDoEvent, installWorkersGlobals, RelayWebSocket } from "./runtime.mjs";

export const TEST_DIR_SECRET = "test-directory-secret-key-0123456789abcdef";
export const TEST_OWNER_SECRET = "test-owner-admin-secret-key-fedcba9876543210";

const _openRuntimes = [];
process.on("exit", () => {
  for (const { rt, dir } of _openRuntimes) {
    try { rt.checkpointAndClose(); } catch {}
    try { fs.rmSync(dir, { recursive: true, force: true }); } catch {}
  }
});

// Expose RelayWebSocket with test-compatible .got / .code / .reason capture
export class FakeSocket extends RelayWebSocket {
  constructor() {
    super({ useJsonAttachments: false });
    this.got = [];
    this.code = null;
    this.reason = null;
    this._attachTransport({
      send: (s) => {
        this.got.push(JSON.parse(s));
      },
      close: (code = 1000, reason = "") => {
        this.code = code;
        this.reason = reason;
      },
      terminate: (code = 1008, reason = "") => {
        this.code = code;
        this.reason = reason;
      },
      getBufferedAmount: () => 0,
    });
  }
}

export function installGlobals() {
  installWorkersGlobals({ useJsonAttachments: false });
  // Attach .got / .code / .reason capture onto RelayWebSockets created by WebSocketPair
  // so existing tests can inspect frames sent by DOs without a TCP socket.
  globalThis.WebSocketPair = class RealRuntimeWebSocketPair {
    constructor() {
      const server = new FakeSocket();
      const client = new FakeSocket();
      server._peer = client;
      client._peer = server;
      return { 0: client, 1: server };
    }
  };
}

export async function makeFullEnv(overrides = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "noobify-real-v060-"));
  const counters = {
    puts: 0,
    deletes: 0,
    alarms: 0,
    sqlWrites: 0,
    doRequests: 0,
  };

  const passLimiter = { async limit() { return { success: true }; } };
  const envVars = {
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

  const rt = await createNodeRuntime({
    dataDir: dir,
    envVars,
    idleSweepMs: 0,
    erasureTruncateMs: 0,
    nowFn: () => Date.now(),
    onStorageWrite: (op) => {
      if (op === "kv_put") counters.puts++;
      else if (op === "kv_delete" || op === "kv_deleteAll") counters.deletes++;
      else if (op === "sql_write") counters.sqlWrites++;
    },
  });
  _openRuntimes.push({ rt, dir });

  // Re-install FakeSocket-backed WebSocketPair AFTER createNodeRuntime's installWorkersGlobals()
  installGlobals();

  // Instrument alarm writes on real AlarmScheduler
  const origSetAlarm = rt.alarms.setAlarm.bind(rt.alarms);
  rt.alarms.setAlarm = (ns, objId, alarmMs) => {
    counters.alarms++;
    return origSetAlarm(ns, objId, alarmMs);
  };

  const env = rt.env;

  // Ensure Directory singleton is initialized and match test-v060-harness chat_killed setup
  const dirHost = rt.namespaces.DIRECTORY._getOrCreateHost("global");
  if (env.PUBLIC_CHAT_ENABLED === "1" && !overrides._leaveChatRowMissing) {
    dirHost.instance.ensureSchema();
    dirHost.instance.setSetting("chat_killed", "0", Date.now());
  }

  // Wrap namespace .get() to count doRequests while preserving real ObjectGate & storage
  const wrapNamespace = (nsObj, kind) => {
    const origGet = nsObj.get.bind(nsObj);
    const proxy = {
      idFromName: (name) => nsObj.idFromName(name),
      idFromString: (s) => nsObj.idFromString(s),
      newUniqueId: () => nsObj.newUniqueId(),
      get: (id) => {
        const key = typeof id === "object" && id?.name ? id.name : String(id);
        nsObj._getOrCreateHost(key);
        const stub = origGet(id);
        return {
          id: stub.id,
          fetch: async (req, init) => {
            counters.doRequests++;
            return await stub.fetch(req, init);
          },
        };
      },
    };
    if (kind === "dir") {
      proxy._obj = () => nsObj._getOrCreateHost("global").instance;
      proxy._store = {
        state: nsObj._getOrCreateHost("global").state,
        getAlarm: () => rt.alarms.getAlarm("DIRECTORY", "global"),
        clearAlarm: () => rt.alarms.deleteAlarm("DIRECTORY", "global"),
        db: rt.dirDb,
      };
      proxy._evict = () => {
        // Drop in-memory JS instance while keeping real SQLite DB and alarms!
        nsObj._hosts.delete("global");
        return nsObj._getOrCreateHost("global").instance;
      };
    } else if (kind === "room") {
      proxy._inst = (id) => {
        const key = typeof id === "object" && id?.name ? id.name : String(id);
        const h = nsObj._getOrCreateHost(key);
        const socketsProxy = new Proxy([], {
          get(_t, prop) {
            const arr = [...h.sockets].map((ws) => ({ ws, tags: ws._tags || [] }));
            if (prop === "push") {
              return (...items) => {
                for (const item of items) {
                  if (item?.ws) h.state.acceptWebSocket(item.ws, item.tags || []);
                }
                return h.sockets.size;
              };
            }
            const val = Reflect.get(arr, prop);
            return typeof val === "function" ? val.bind(arr) : val;
          },
          set(_t, prop, val) {
            if (prop === "length" && val === 0) {
              h.sockets.clear();
              return true;
            }
            return true;
          },
        });
        return {
          get room() { return h.instance; },
          state: h.state,
          sockets: socketsProxy,
          kv: {
            storage: h.storage,
            get map() {
              h.storage._ensureHydrated();
              const combined = new Map(h.storage._persisted);
              for (const [k, v] of h.storage._mem) combined.set(k, v);
              return combined;
            },
            getAlarm: () => rt.alarms.getAlarm("PUBLIC_ROOMS", key),
            clearAlarm: () => rt.alarms.deleteAlarm("PUBLIC_ROOMS", key),
          },
          door: key,
        };
      };
      proxy._evict = (id) => {
        const key = typeof id === "object" && id?.name ? id.name : String(id);
        const prev = nsObj._hosts.get(key);
        if (!prev) return null;
        const Cls = prev.instance.constructor;
        prev.instance = new Cls(prev.state, env);
        return prev.instance;
      };
    } else if (kind === "mm") {
      const wrappedMm = new WeakSet();
      const ensureMintYield = (h) => {
        const mm = h.instance;
        if (wrappedMm.has(mm)) return mm;
        wrappedMm.add(mm);
        // Move test-injected mintDuetPair pauses (e.g. test-stage-b-abuse.mjs B12) onto
        // the real cross-DO yield boundary without modifying the original test file.
        let currentFn = mm.mintDuetPair.bind(mm);
        Object.defineProperty(mm, "mintDuetPair", {
          configurable: true,
          enumerable: true,
          get() {
            return currentFn;
          },
          set(customFn) {
            currentFn = async (...args) => {
              const ev = getActiveDoEvent();
              if (ev && ev.host === h) {
                return await h.gate.runWithoutLock(ev, () => customFn.apply(mm, args));
              }
              return await customFn.apply(mm, args);
            };
          },
        });
        return mm;
      };
      proxy._shard = (id) => {
        const key = typeof id === "object" && id?.name ? id.name : String(id);
        const h = nsObj._hosts.get(key);
        if (!h) return undefined;
        return {
          get mm() { return ensureMintYield(h); },
          state: h.state,
          kv: {
            storage: h.storage,
            get map() {
              h.storage._ensureHydrated();
              const combined = new Map(h.storage._persisted);
              for (const [k, v] of h.storage._mem) combined.set(k, v);
              return combined;
            },
            getAlarm: () => rt.alarms.getAlarm("MATCHMAKER", key),
            clearAlarm: () => rt.alarms.deleteAlarm("MATCHMAKER", key),
          },
        };
      };
      proxy._evict = (id) => {
        const key = typeof id === "object" && id?.name ? id.name : String(id);
        const prev = nsObj._hosts.get(key);
        if (!prev) return null;
        const Cls = prev.instance.constructor;
        prev.instance = new Cls(prev.state, env);
        return prev.instance;
      };
    }
    return proxy;
  };

  env.DIRECTORY = wrapNamespace(rt.namespaces.DIRECTORY, "dir");
  env.PUBLIC_ROOMS = wrapNamespace(rt.namespaces.PUBLIC_ROOMS, "room");
  env.MATCHMAKER = wrapNamespace(rt.namespaces.MATCHMAKER, "mm");

  // Controlled-clock alarm advancers using the REAL AlarmScheduler + ObjectGate!
  async function advanceObject(nsName, objId, ms, setNow) {
    setNow(ms);
    const windowStart = Date.now();
    let firesInSec = 0;
    while (true) {
      const due = rt.alarms.getAlarm(nsName, objId);
      if (due === null || due > Date.now()) break;
      if (Date.now() - windowStart < 1000 && ++firesInSec > 5) {
        throw new Error(`RUNAWAY_ALARM_LOOP in ${nsName}(${objId}): >5 alarms in 1 virtual second`);
      }
      await rt.alarms._executeAlarm(nsName, objId);
    }
  }

  return {
    env,
    counters,
    rooms: rt.namespaces.PUBLIC_ROOMS._hosts,
    mmShards: rt.namespaces.MATCHMAKER._hosts,
    advanceRoom: (door, ms, setNow) => advanceObject("PUBLIC_ROOMS", door, ms, setNow),
    advanceDir: (ms, setNow) => advanceObject("DIRECTORY", "global", ms, setNow),
    advanceMm: (vibe, ms, setNow) => advanceObject("MATCHMAKER", `vibe:${canonicalVibe(vibe) || vibe}`, ms, setNow),
  };
}
