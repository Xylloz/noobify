// Cloudflare Workers & Durable Objects runtime adapter for Node.js (v22.5+ / node:sqlite).
// Runs the unmodified relay/src/ codebase on a single Linux VPS with:
// - Per-object FIFO execution gate (serializes storage awaits, yields on inter-DO fetches outside blockConcurrencyWhile)
// - Tiered storage: volatile keys (now, tk:*, rosterSeq, pc:*, drops) stay in memory;
//   safety/durability keys (bans, mutes, salts, host keys, owner removals, ended, meta, alarms)
//   persist to owner-only (0600) WAL SQLite and write only on change.
// - Zero-JSON in-memory WebSocket attachments (2048-byte limit, clone-on-read isolation)
// - Persistent alarms surviving restarts with overdue firing on startup
// - Idle DO unloading and empty-room WAL erasure
// - Bounded-memory rate limiters matching relay/wrangler.toml

import { AsyncLocalStorage } from "node:async_hooks";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export const MAX_ATTACHMENT_BYTES = 2048;
export const DIRECT_DO_CALL = Symbol.for("noobify.directDoCall");
export const MAX_DELETE_BATCH_KEYS = 128;
export const DEFAULT_MAX_BUFFERED_BYTES = 256 * 1024;
export const DEFAULT_MAX_PREATTACH_BYTES = 64 * 1024;
export const DEFAULT_MAX_GLOBAL_BUFFERED_BYTES = 256 * 1024 * 1024;
export const DEFAULT_IDLE_TTL_MS = 120_000;
export const DEFAULT_IDLE_SWEEP_MS = 30_000;
export const DEFAULT_ERASURE_TRUNCATE_MS = 5_000;
export const DEFAULT_ALARM_RETRY_BASE_MS = 500;
const MAX_TIMEOUT_MS = 2_147_483_647;

// Keys that stay strictly in memory and are never written to SQLite.
// Everything else (bans, mutes, salts, host keys, owner removals, ended tombstones,
// room metadata / empty-room deadline, stats tallies) persists to SQLite on change.
export function isMemoryOnlyKey(key) {
  if (key === "now" || key === "rosterSeq" || key === "drops") return true;
  if (key.startsWith("tk:") || key.startsWith("ps:")) return true;
  return false;
}

function freezeDeep(v) {
  if (v === null || typeof v !== "object" || Object.isFrozen(v)) return v;
  Object.freeze(v);
  if (Array.isArray(v)) {
    for (let i = 0; i < v.length; i++) freezeDeep(v[i]);
  } else {
    const keys = Object.keys(v);
    for (let i = 0; i < keys.length; i++) freezeDeep(v[keys[i]]);
  }
  return v;
}

// Fast deep clone for plain JSON-compatible attachment/storage values (no JSON.parse).
export function cloneValue(v) {
  if (v === null || typeof v !== "object") return v;
  if (Array.isArray(v)) {
    const out = new Array(v.length);
    for (let i = 0; i < v.length; i++) out[i] = cloneValue(v[i]);
    return out;
  }
  const out = {};
  const keys = Object.keys(v);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    out[k] = cloneValue(v[k]);
  }
  return out;
}

export function enforceOwnerOnlyPerms(filePath) {
  for (const suffix of ["", "-wal", "-shm"]) {
    const p = filePath + suffix;
    try {
      fs.chmodSync(p, 0o600);
    } catch {
      // File may not exist yet (e.g. -wal before first write).
    }
  }
}

export function openPrivateSqlite(filePath) {
  const dir = path.dirname(filePath);
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  try {
    fs.chmodSync(dir, 0o700);
  } catch {
    // Best-effort on non-standard filesystems.
  }
  if (!fs.existsSync(filePath)) {
    const fd = fs.openSync(filePath, "a", 0o600);
    fs.closeSync(fd);
  }
  enforceOwnerOnlyPerms(filePath);
  const db = new DatabaseSync(filePath);
  db.exec("PRAGMA journal_mode = WAL;");
  db.exec("PRAGMA synchronous = NORMAL;");
  db.exec("PRAGMA secure_delete = ON;");
  // R3-2: non-blocking boot WAL checkpoint (busy_timeout=0) so an external reader
  // cannot stall boot for 5s; dirty flags start true so the 5s timer retries if busy.
  try {
    db.exec("PRAGMA busy_timeout = 0;");
    db.prepare("PRAGMA wal_checkpoint(TRUNCATE)").get();
  } catch {
    // Retried by periodic erasure timer.
  } finally {
    db.exec("PRAGMA busy_timeout = 5000;");
  }
  enforceOwnerOnlyPerms(filePath);
  return db;
}

// Install Cloudflare Workers globals: WebSocketPair and Response(null, { status: 101, webSocket }).
let _globalsInstalled = false;
export function installWorkersGlobals(options = {}) {
  const defaultUseJson = options.useJsonAttachments === true;
  if (!_globalsInstalled) {
    const NativeResponse = globalThis.Response;
    globalThis.__nativeResponse = NativeResponse;
    class WorkersResponse extends NativeResponse {
      constructor(body, init) {
        if (init && init.status === 101) {
          const obj = Object.create(WorkersResponse.prototype);
          Object.defineProperties(obj, {
            status: { value: 101, enumerable: true },
            statusText: { value: "Switching Protocols", enumerable: true },
            ok: { value: false, enumerable: true },
            headers: { value: new Headers(init.headers || {}), enumerable: true },
            webSocket: { value: init.webSocket ?? null, enumerable: true },
            body: { value: null, enumerable: true },
            bodyUsed: { value: false, enumerable: true },
          });
          return obj;
        }
        super(body, init);
      }
      static json(data, init) {
        return NativeResponse.json(data, init);
      }
      static redirect(url, status) {
        return NativeResponse.redirect(url, status);
      }
      static error() {
        return NativeResponse.error();
      }
    }
    globalThis.Response = WorkersResponse;
    _globalsInstalled = true;
  }

  globalThis.__relayUseJsonAttachments = defaultUseJson;
  globalThis.WebSocketPair = class WebSocketPair {
    constructor() {
      const useJson = Boolean(globalThis.__relayUseJsonAttachments);
      const server = new RelayWebSocket({ useJsonAttachments: useJson });
      const client = new RelayWebSocket({ useJsonAttachments: useJson, peer: server });
      server._peer = client;
      return { 0: client, 1: server };
    }
  };
}

// Server-side Hibernatable WebSocket adapter bridging relay/src DOs to ws or uWebSockets.js.
export class RelayWebSocket {
  constructor({
    useJsonAttachments = false,
    peer = null,
    maxBufferedBytes = DEFAULT_MAX_BUFFERED_BYTES,
    maxPreAttachBytes = DEFAULT_MAX_PREATTACH_BYTES,
    globalBudget = null,
  } = {}) {
    this.readyState = 1; // OPEN
    this._peer = peer;
    this._transport = null; // { send(data), close(code, reason), getBufferedAmount(), terminate() }
    this._preAttachQueue = [];
    this._preAttachBytes = 0;
    this._maxPreAttachBytes = maxPreAttachBytes;
    this._pendingClose = null;
    this._useJsonAttachments = useJsonAttachments;
    this._attachmentObj = null;
    this._attachmentJson = null;
    this._maxBufferedBytes = maxBufferedBytes;
    this._globalBudget = globalBudget;
    this._closedByServer = false;
    this._onSlowClose = null;
    this._tags = [];
    this._acceptsUtf8Buffer = true;
  }

  _attachTransport(transport, { maxBufferedBytes, globalBudget, onSlowClose } = {}) {
    if (typeof maxBufferedBytes === "number" && maxBufferedBytes > 0) {
      this._maxBufferedBytes = maxBufferedBytes;
    }
    if (globalBudget) this._globalBudget = globalBudget;
    this._onSlowClose = onSlowClose || null;
    this._transport = transport;
    if (this._preAttachQueue.length > 0) {
      const queued = this._preAttachQueue;
      this._preAttachQueue = [];
      this._preAttachBytes = 0;
      for (let i = 0; i < queued.length; i++) {
        if (this.readyState !== 1) break;
        this._sendToTransport(queued[i]);
      }
    }
    if (this._pendingClose) {
      const { code, reason } = this._pendingClose;
      this._pendingClose = null;
      this.readyState = 3;
      try {
        this._transport.close(code, reason);
      } catch {}
    }
  }

  _sendToTransport(data, preFramed = null) {
    if (!this._transport) return;
    const buffered = this._transport.getBufferedAmount();
    const payloadBytes = Buffer.isBuffer(data)
      ? data.byteLength
      : typeof data === "string"
        ? Buffer.byteLength(data, "utf8")
        : (data?.byteLength || 0);
    if (buffered + payloadBytes > this._maxBufferedBytes) {
      // Per-socket slow reader backpressure protection.
      this._closeAsSlowReader();
      return;
    }
    if (this._globalBudget && this._globalBudget.currentBytes() + payloadBytes > this._globalBudget.maxTotalBytes) {
      // B2 + A2: evict the largest stuck slow-reader socket(s) first, INCLUDING `this`
      // if `this` is the biggest hog, sparing smaller honest sockets.
      if (typeof this._globalBudget.evictLargest === "function") {
        if (typeof this._globalBudget.noteSocket === "function") {
          this._globalBudget.noteSocket(this);
        }
        for (let i = 0; i < 8; i++) {
          if (this.readyState !== 1) return;
          if (this._globalBudget.currentBytes() + payloadBytes <= this._globalBudget.maxTotalBytes) break;
          const freed = this._globalBudget.evictLargest(null);
          if (freed <= 0) break;
        }
      }
      if (this.readyState !== 1) return;
      if (buffered > 0 && this._globalBudget.currentBytes() + payloadBytes > this._globalBudget.maxTotalBytes) {
        this._closeAsSlowReader();
        return;
      }
    }
    this._transport.send(data, preFramed);
    if (this._globalBudget && typeof this._globalBudget.noteSocket === "function") {
      this._globalBudget.noteSocket(this);
    }
  }

  _closeAsSlowReader() {
    this.readyState = 3;
    this._closedByServer = true;
    if (this._onSlowClose) this._onSlowClose(this);
    try {
      if (typeof this._transport.terminate === "function") {
        this._transport.terminate(1008, "slow_reader");
      } else {
        this._transport.close(1008, "slow_reader");
      }
    } catch {}
  }

  send(data, preFramed = null) {
    if (this.readyState !== 1) {
      throw new Error("WebSocket is not open");
    }
    if (!this._transport) {
      // T5: cap pre-attach queue bytes so an unattached socket can never grow memory unbounded.
      const payloadBytes = typeof data === "string" ? Buffer.byteLength(data, "utf8") : (data?.byteLength || 0);
      if (this._preAttachBytes + payloadBytes > this._maxPreAttachBytes) {
        this.close(1008, "preattach_overflow");
        return;
      }
      this._preAttachBytes += payloadBytes;
      this._preAttachQueue.push(data);
      return;
    }
    this._sendToTransport(data, preFramed);
  }

  close(code = 1000, reason = "") {
    if (this.readyState === 3) return;
    this.readyState = 3;
    this._closedByServer = true;
    const safeCode = Number.isInteger(code) && (code === 1000 || (code >= 3000 && code <= 4999) || (code >= 1001 && code <= 1014 && code !== 1004 && code !== 1005 && code !== 1006))
      ? code
      : 1000;
    const safeReason = typeof reason === "string" ? reason.slice(0, 120) : "";
    if (!this._transport) {
      this._pendingClose = { code: safeCode, reason: safeReason };
      return;
    }
    try {
      this._transport.close(safeCode, safeReason);
    } catch {}
  }

  serializeAttachment(value) {
    const json = JSON.stringify(value);
    if (Buffer.byteLength(json, "utf8") > MAX_ATTACHMENT_BYTES) {
      throw new Error("WebSocket attachment exceeds 2048 byte limit");
    }
    if (this._useJsonAttachments) {
      this._attachmentJson = json;
      this._attachmentObj = null;
    } else {
      // C-06: clone + deep-freeze once on write so deserializeAttachment() is zero-copy
      // and callers cannot mutate stored attachment state by accident.
      this._attachmentObj = freezeDeep(cloneValue(value));
      this._attachmentJson = null;
    }
  }

  deserializeAttachment() {
    if (this._useJsonAttachments) {
      return this._attachmentJson === null ? null : JSON.parse(this._attachmentJson);
    }
    return this._attachmentObj;
  }
}

// Per-DO FIFO execution gate matching Cloudflare Durable Object ordering:
// - One event runs at a time per DO; storage calls never let another event interleave.
// - blockConcurrencyWhile() holds the gate across all awaits including external fetches.
// - Inter-DO stub.fetch() outside blockConcurrencyWhile() releases the caller's gate
//   while in flight and re-acquires it on return, preventing AB-BA deadlocks and freezes.
const activeDoContext = new AsyncLocalStorage();

export const DEFAULT_MAX_OBJECT_QUEUE = 256;
export const DEFAULT_MAX_SOCKET_QUEUE = 64;
export const DEFAULT_MAX_IP_QUEUE = 128;

export class ObjectQueueOverflowError extends Error {
  constructor(message = "object_queue_overflow") {
    super(message);
    this.name = "ObjectQueueOverflowError";
  }
}

class ObjectGate {
  constructor(bypass = false, maxQueue = DEFAULT_MAX_OBJECT_QUEUE) {
    this.bypass = bypass;
    this.maxQueue = maxQueue;
    this.locked = false;
    this.queue = [];
    this.blockDepth = 0;
    this.inFlight = 0;
  }

  acquire(bounded = false) {
    if (this.bypass) return Promise.resolve();
    if (!this.locked) {
      this.locked = true;
      return Promise.resolve();
    }
    if (bounded && this.queue.length >= this.maxQueue) {
      return Promise.reject(new ObjectQueueOverflowError());
    }
    return new Promise((resolve) => {
      this.queue.push(resolve);
    });
  }

  release() {
    if (this.bypass) return;
    if (this.queue.length > 0) {
      const next = this.queue.shift();
      next();
    } else {
      this.locked = false;
    }
  }

  async run(host, fn, { bounded = false } = {}) {
    this.inFlight++;
    try {
      await this.acquire(bounded);
    } catch (err) {
      this.inFlight--;
      throw err;
    }
    const ev = { host, held: !this.bypass, ended: false, reacquirePromise: null };
    try {
      return await activeDoContext.run(ev, fn);
    } finally {
      ev.ended = true;
      if (ev.held) {
        ev.held = false;
        this.release();
      }
      this.inFlight--;
    }
  }

  // B4 invariant: cross-DO calls MUST form a DAG (Matchmaker -> PublicRoom -> Directory).
  // Cyclic parallel cross-DO calls are prohibited by design and would risk AB-BA waiting.
  async runWithoutLock(ev, fn) {
    if (this.bypass || this.blockDepth > 0 || !ev || ev.ended) {
      return await fn();
    }
    // Release at most once per event, even across parallel Promise.all() cross-DO calls.
    if (ev.held) {
      ev.held = false;
      this.release();
    }
    try {
      return await fn();
    } finally {
      if (!ev.ended && !ev.held) {
        if (!ev.reacquirePromise) {
          ev.reacquirePromise = this.acquire().then(() => {
            ev.reacquirePromise = null;
            if (ev.ended) {
              this.release();
            } else {
              ev.held = true;
            }
          });
        }
        await ev.reacquirePromise;
      }
    }
  }

  get pendingCount() {
    return this.queue.length;
  }
}

export class DurableObjectId {
  constructor(namespace, name) {
    this._namespace = namespace;
    this.name = name;
    this._str = `${namespace}:${name}`;
  }
  toString() {
    return this._str;
  }
  equals(other) {
    return Boolean(other && other._str === this._str);
  }
}

// SQLite-backed + memory-tiered KV storage for a single Durable Object.
// Atomicity note (Cloudflare difference #2): multi-key put(entries) and delete(keys[])
// execute inside a single synchronous SQLite transaction (BEGIN IMMEDIATE..COMMIT).
// Single-key calls inside one DO event are serialized by ObjectGate; because cross-DO
// fetches may yield the gate to another DO sharing kv.sqlite, we do not hold an open
// SQLite transaction across awaits. Every persisted key (meta, mod:salt, ban:*, mute:*,
// x:*, key, owner) is independently valid if a crash occurs between separate puts.
class TieredKvStorage {
  constructor({ db, dbPath, namespace, objectId, alarmScheduler, onWrite, markErasureDirty, stmts = null }) {
    this._db = db;
    this._dbPath = dbPath;
    this._ns = namespace;
    this._id = objectId;
    this._alarms = alarmScheduler;
    this._onWrite = onWrite || null;
    this._markErasureDirty = markErasureDirty || null;
    this._mem = new Map();
    this._persisted = new Map(); // key -> cloned object/value
    this._persistedJson = new Map(); // key -> last JSON written to SQLite (for write-on-change)
    this._hydrated = false;

    // C-04: share 4 prepared do_kv statements across all DOs on kvDb instead of 4 per room.
    this._stmtLoadAll = stmts?.loadAll || db.prepare("SELECT k, v FROM do_kv WHERE ns = ? AND obj_id = ?");
    this._stmtPut = stmts?.put || db.prepare("INSERT OR REPLACE INTO do_kv (ns, obj_id, k, v) VALUES (?, ?, ?, ?)");
    this._stmtDelOne = stmts?.delOne || db.prepare("DELETE FROM do_kv WHERE ns = ? AND obj_id = ? AND k = ?");
    this._stmtDelAll = stmts?.delAll || db.prepare("DELETE FROM do_kv WHERE ns = ? AND obj_id = ?");
  }

  _runInTx(fn) {
    this._db.exec("BEGIN IMMEDIATE;");
    try {
      const res = fn();
      this._db.exec("COMMIT;");
      return res;
    } catch (err) {
      try {
        this._db.exec("ROLLBACK;");
      } catch {}
      throw err;
    }
  }

  _ensureHydrated() {
    if (this._hydrated) return;
    const rows = this._stmtLoadAll.all(this._ns, this._id);
    for (let i = 0; i < rows.length; i++) {
      const row = rows[i];
      this._persistedJson.set(row.k, row.v);
      try {
        this._persisted.set(row.k, JSON.parse(row.v));
      } catch {
        this._persisted.set(row.k, row.v);
      }
    }
    this._hydrated = true;
  }

  getPersistedKeyCount() {
    this._ensureHydrated();
    return this._persisted.size;
  }

  async get(keyOrKeys) {
    this._ensureHydrated();
    if (Array.isArray(keyOrKeys)) {
      const out = new Map();
      for (let i = 0; i < keyOrKeys.length; i++) {
        const k = keyOrKeys[i];
        const v = isMemoryOnlyKey(k) ? this._mem.get(k) : this._persisted.get(k);
        if (v !== undefined) out.set(k, cloneValue(v));
      }
      return out;
    }
    const v = isMemoryOnlyKey(keyOrKeys) ? this._mem.get(keyOrKeys) : this._persisted.get(keyOrKeys);
    return v === undefined ? undefined : cloneValue(v);
  }

  async put(keyOrEntries, value) {
    this._ensureHydrated();
    if (typeof keyOrEntries === "object" && keyOrEntries !== null && !Array.isArray(keyOrEntries)) {
      const entries = Object.entries(keyOrEntries);
      if (entries.length > 1) {
        this._runInTx(() => {
          for (let i = 0; i < entries.length; i++) {
            this._putOne(entries[i][0], entries[i][1]);
          }
        });
      } else if (entries.length === 1) {
        this._putOne(entries[0][0], entries[0][1]);
      }
      return;
    }
    this._putOne(keyOrEntries, value);
  }

  _putOne(key, value) {
    if (isMemoryOnlyKey(key)) {
      this._mem.set(key, cloneValue(value));
      return;
    }
    const json = JSON.stringify(value);
    const prevJson = this._persistedJson.get(key);
    if (prevJson === json) {
      // Unchanged: skip SQLite write.
      return;
    }
    this._stmtPut.run(this._ns, this._id, key, json);
    this._persistedJson.set(key, json);
    this._persisted.set(key, cloneValue(value));
    // Overwriting an existing key (e.g. salt rotation) leaves old bytes in WAL until truncated.
    if (prevJson !== undefined && this._markErasureDirty) {
      this._markErasureDirty("kv");
    }
    if (this._onWrite) this._onWrite("kv_put", key);
  }

  async delete(keyOrKeys) {
    this._ensureHydrated();
    if (Array.isArray(keyOrKeys)) {
      if (keyOrKeys.length > MAX_DELETE_BATCH_KEYS) {
        throw new Error(`Cannot delete more than ${MAX_DELETE_BATCH_KEYS} keys at once`);
      }
      if (keyOrKeys.length > 1) {
        return this._runInTx(() => {
          let deleted = 0;
          for (let i = 0; i < keyOrKeys.length; i++) {
            if (this._deleteOne(keyOrKeys[i])) deleted++;
          }
          return deleted;
        });
      }
      return keyOrKeys.length === 1 && this._deleteOne(keyOrKeys[0]) ? 1 : 0;
    }
    return this._deleteOne(keyOrKeys);
  }

  _deleteOne(key) {
    if (isMemoryOnlyKey(key)) {
      return this._mem.delete(key);
    }
    const existed = this._persisted.delete(key);
    this._persistedJson.delete(key);
    if (existed) {
      this._stmtDelOne.run(this._ns, this._id, key);
      if (this._markErasureDirty) this._markErasureDirty("kv");
      if (this._onWrite) this._onWrite("kv_delete", key);
    }
    return existed;
  }

  async deleteAll() {
    this._ensureHydrated();
    const hadPersisted = this._persisted.size > 0;
    this._mem.clear();
    this._persisted.clear();
    this._persistedJson.clear();
    if (hadPersisted) {
      this._stmtDelAll.run(this._ns, this._id);
      // T3 + A1: secure_delete=ON zeroes pages in kv.sqlite immediately; batched WAL
      // truncation flushes and truncates kv.sqlite-wal within <=10s without blocking
      // the event loop per room close.
      if (this._markErasureDirty) this._markErasureDirty("kv");
      if (this._onWrite) this._onWrite("kv_deleteAll", "*");
    }
  }

  async list(options = {}) {
    this._ensureHydrated();
    const { prefix = "", start, end, limit, reverse = false } = options;
    const allKeys = [];
    for (const k of this._mem.keys()) {
      if (k.startsWith(prefix)) allKeys.push(k);
    }
    for (const k of this._persisted.keys()) {
      if (k.startsWith(prefix)) allKeys.push(k);
    }
    allKeys.sort();
    if (reverse) allKeys.reverse();
    const out = new Map();
    for (let i = 0; i < allKeys.length; i++) {
      const k = allKeys[i];
      if (start !== undefined && k < start) continue;
      if (end !== undefined && k >= end) continue;
      const v = isMemoryOnlyKey(k) ? this._mem.get(k) : this._persisted.get(k);
      out.set(k, cloneValue(v));
      if (typeof limit === "number" && out.size >= limit) break;
    }
    return out;
  }

  async getAlarm() {
    return this._alarms.getAlarm(this._ns, this._id);
  }

  async setAlarm(scheduledTime) {
    const ts = scheduledTime instanceof Date ? scheduledTime.getTime() : Number(scheduledTime);
    if (!Number.isFinite(ts)) throw new Error("Invalid alarm timestamp");
    this._alarms.setAlarm(this._ns, this._id, Math.floor(ts));
  }

  async putAndSetAlarm(entries, scheduledTime) {
    this._ensureHydrated();
    const ts = scheduledTime instanceof Date ? scheduledTime.getTime() : Number(scheduledTime);
    if (!Number.isFinite(ts)) throw new Error("Invalid alarm timestamp");
    const keys = Object.keys(entries);
    this._runInTx(() => {
      for (let i = 0; i < keys.length; i++) {
        this._putOne(keys[i], entries[keys[i]]);
      }
      this._alarms.setAlarm(this._ns, this._id, Math.floor(ts));
    });
  }

  async deleteAlarm() {
    this._alarms.deleteAlarm(this._ns, this._id);
  }
}

// SQLite storage.sql adapter for SQLite-backed Durable Objects (Directory).
class SqlStorageAdapter {
  constructor({ db, onWrite, markErasureDirty }) {
    this._db = db;
    this._onWrite = onWrite || null;
    this._markErasureDirty = markErasureDirty || null;
    this._stmtCache = new Map();
  }

  _prepare(query) {
    let stmt = this._stmtCache.get(query);
    if (!stmt) {
      stmt = this._db.prepare(query);
      if (this._stmtCache.size > 200) {
        const oldest = this._stmtCache.keys().next().value;
        this._stmtCache.delete(oldest);
      }
      this._stmtCache.set(query, stmt);
    }
    return stmt;
  }

  exec(query, ...bindings) {
    const stmt = this._prepare(query);
    const upper = query.trimStart().slice(0, 12).toUpperCase();
    const isRead = upper.startsWith("SELECT") || upper.startsWith("PRAGMA") || upper.startsWith("WITH") || upper.startsWith("EXPLAIN");
    if (isRead) {
      const rows = stmt.all(...bindings);
      return {
        toArray: () => rows,
        one: () => rows[0],
        rowsRead: rows.length,
        rowsWritten: 0,
        [Symbol.iterator]() {
          return rows[Symbol.iterator]();
        },
      };
    }
    const info = stmt.run(...bindings);
    const changes = Number(info?.changes ?? 0);
    // C-09: mark directory WAL dirty for TRUNCATE on actual DELETEs (and salt rotations);
    // routine INSERT/UPDATE writes are handled by non-blocking PASSIVE checkpoints.
    if (changes > 0 && this._markErasureDirty && (upper.startsWith("DELETE") || query.includes("match_block_salts"))) {
      this._markErasureDirty("dir");
    }
    if (this._onWrite) this._onWrite("sql_write", query.slice(0, 48), changes);
    return {
      toArray: () => [],
      one: () => undefined,
      rowsRead: 0,
      rowsWritten: changes,
      [Symbol.iterator]() {
        return [][Symbol.iterator]();
      },
    };
  }

  transaction(fn) {
    this._db.exec("BEGIN IMMEDIATE");
    try {
      const res = fn();
      this._db.exec("COMMIT");
      return res;
    } catch (err) {
      try {
        this._db.exec("ROLLBACK");
      } catch {}
      throw err;
    }
  }
}

// Persistent alarm scheduler backed by SQLite do_alarms table (T4):
// - Keeps the SQLite row until the handler succeeds, then compare-and-deletes on
//   alarm_ms so any new alarm set inside the handler is preserved.
// - Retries throwing alarms with exponential backoff (never drops an alarm).
// - Overdue alarms at boot run in the background without blocking server.listen(),
//   and any persisted room with meta but no alarm row is re-armed on startup.
class AlarmScheduler {
  constructor(db, onFire, { nowFn = () => Date.now(), retryBaseMs = DEFAULT_ALARM_RETRY_BASE_MS, onError = null, markErasureDirty = null } = {}) {
    this._db = db;
    this._onFire = onFire;
    this._now = nowFn;
    this._retryBaseMs = retryBaseMs;
    this._onError = onError;
    this._markErasureDirty = markErasureDirty;
    this._timers = new Map(); // "ns\0id" -> Timeout
    this._scheduledAt = new Map(); // "ns\0id" -> last persisted alarmMs (C-01 write-on-change)
    this._attempts = new Map(); // "ns\0id" -> consecutive failure count
    this._gen = new Map(); // "ns\0id" -> monotonic generation counter (B1: preserves same-ms re-arm)
    this._running = new Set(); // "ns\0id" currently executing
    this._closed = false;

    this._stmtGet = db.prepare("SELECT alarm_ms FROM do_alarms WHERE ns = ? AND obj_id = ?");
    this._stmtSet = db.prepare("INSERT OR REPLACE INTO do_alarms (ns, obj_id, alarm_ms) VALUES (?, ?, ?)");
    this._stmtDel = db.prepare("DELETE FROM do_alarms WHERE ns = ? AND obj_id = ?");
    this._stmtDelIfMatch = db.prepare("DELETE FROM do_alarms WHERE ns = ? AND obj_id = ? AND alarm_ms = ?");
    this._stmtAll = db.prepare("SELECT ns, obj_id, alarm_ms FROM do_alarms ORDER BY alarm_ms ASC");
    this._stmtOrphanRooms = db.prepare(
      `SELECT DISTINCT kv.ns, kv.obj_id
       FROM do_kv kv
       LEFT JOIN do_alarms a ON a.ns = kv.ns AND a.obj_id = kv.obj_id
       WHERE kv.ns = 'PUBLIC_ROOMS' AND kv.k = 'meta' AND a.alarm_ms IS NULL`,
    );
  }

  _key(ns, objId) {
    return `${ns}\0${objId}`;
  }

  getAlarm(ns, objId) {
    if (ns === "MATCHMAKER") {
      const v = this._scheduledAt.get(this._key(ns, objId));
      return v !== undefined ? v : null;
    }
    const row = this._stmtGet.get(ns, objId);
    return row ? Number(row.alarm_ms) : null;
  }

  setAlarm(ns, objId, alarmMs) {
    const k = this._key(ns, objId);
    // C-01: write-on-change — skip SQLite write and timer churn when alarm time is unchanged.
    if (this._scheduledAt.get(k) === alarmMs && (this._timers.has(k) || this._running.has(k))) {
      return;
    }
    this._gen.set(k, (this._gen.get(k) || 0) + 1);
    if (ns !== "MATCHMAKER") {
      this._stmtSet.run(ns, objId, alarmMs);
    }
    this._scheduledAt.set(k, alarmMs);
    this._attempts.delete(k);
    this._scheduleTimer(ns, objId, alarmMs);
  }

  deleteAlarm(ns, objId) {
    const k = this._key(ns, objId);
    const prev = this._timers.get(k);
    if (prev) {
      clearTimeout(prev);
      this._timers.delete(k);
    }
    this._scheduledAt.delete(k);
    this._attempts.delete(k);
    this._gen.delete(k); // A4: prune _gen when alarm is deleted
    if (ns === "MATCHMAKER") return;
    const existing = this._stmtGet.get(ns, objId);
    if (existing) {
      this._stmtDel.run(ns, objId);
      if (this._markErasureDirty) this._markErasureDirty("kv");
    }
  }

  async _executeAlarm(ns, objId) {
    const k = this._key(ns, objId);
    if (this._closed || this._running.has(k)) return;
    const firedAt = this.getAlarm(ns, objId);
    if (firedAt === null) return;
    if (firedAt > this._now() + 5) {
      this._scheduleTimer(ns, objId, firedAt);
      return;
    }
    this._running.add(k);
    const startGen = this._gen.get(k) || 0;
    try {
      await this._onFire(ns, objId);
      // Compare-and-delete only if handler did not re-set alarm (even to the same millisecond).
      this._attempts.delete(k);
      if (!this._closed && (this._gen.get(k) || 0) === startGen) {
        const info = ns === "MATCHMAKER" ? null : this._stmtDelIfMatch.run(ns, objId, firedAt);
        this._scheduledAt.delete(k);
        this._gen.delete(k); // A4: prune _gen once alarm row is cleared
        if (Number(info?.changes || 0) > 0 && this._markErasureDirty) {
          this._markErasureDirty("kv");
        }
      }
    } catch (err) {
      if (this._onError) this._onError(ns, err);
      if (!this._closed) {
        const failCount = (this._attempts.get(k) || 0) + 1;
        this._attempts.set(k, failCount);
        const backoff = Math.min(60_000, this._retryBaseMs * (2 ** Math.min(failCount - 1, 6)));
        this._scheduleDelay(ns, objId, backoff);
      }
    } finally {
      this._running.delete(k);
      // B1: if an alarm was rescheduled and came due while this handler was still running,
      // re-arm it with a >=100ms floor so it is neither lost nor able to spin.
      if (!this._closed && !this._timers.has(k)) {
        const remaining = this.getAlarm(ns, objId);
        if (remaining !== null) {
          this._scheduleDelay(ns, objId, Math.max(100, remaining - this._now()));
        }
      }
    }
  }

  _scheduleDelay(ns, objId, delayMs) {
    if (this._closed) return;
    const k = this._key(ns, objId);
    const prev = this._timers.get(k);
    if (prev) clearTimeout(prev);
    const clamped = Math.max(0, Math.min(MAX_TIMEOUT_MS, Math.floor(delayMs)));
    const t = setTimeout(() => {
      this._timers.delete(k);
      if (this._closed) return;
      const current = this.getAlarm(ns, objId);
      if (current === null) return;
      if (current > this._now() + 5) {
        this._scheduleTimer(ns, objId, current);
        return;
      }
      this._executeAlarm(ns, objId).catch(() => {});
    }, clamped);
    if (typeof t.unref === "function") t.unref();
    this._timers.set(k, t);
  }

  _scheduleTimer(ns, objId, alarmMs) {
    if (this._closed) return;
    let delay = Math.max(0, alarmMs - this._now());
    // A5: if an alarm handler re-arms itself to `now`, enforce >=100ms floor so it cannot spin.
    if (this._running.has(this._key(ns, objId))) {
      delay = Math.max(100, delay);
    }
    this._scheduleDelay(ns, objId, delay);
  }

  // Re-arm any orphaned public rooms with persisted meta but no alarm, schedule future alarms,
  // and fire overdue alarms asynchronously so slow alarms never block server.listen().
  startBackground() {
    const now = this._now();
    const orphans = this._stmtOrphanRooms.all();
    for (let i = 0; i < orphans.length; i++) {
      this._stmtSet.run(orphans[i].ns, orphans[i].obj_id, now);
    }
    const rows = this._stmtAll.all();
    let overdueCount = 0;
    for (let i = 0; i < rows.length; i++) {
      const row = rows[i];
      if (Number(row.alarm_ms) <= now) {
        overdueCount++;
        this._scheduleDelay(row.ns, row.obj_id, 0);
      } else {
        this._scheduleTimer(row.ns, row.obj_id, Number(row.alarm_ms));
      }
    }
    return overdueCount;
  }

  // Synchronous helper for controlled-clock tests to advance & fire all due alarms.
  async fireDueNow() {
    let fired = 0;
    const now = this._now();
    const rows = this._stmtAll.all();
    for (let i = 0; i < rows.length; i++) {
      const row = rows[i];
      if (Number(row.alarm_ms) <= now) {
        await this._executeAlarm(row.ns, row.obj_id);
        fired++;
      }
    }
    for (const [k, alarmMs] of [...this._scheduledAt.entries()]) {
      if (k.startsWith("MATCHMAKER\0") && alarmMs <= now) {
        await this._executeAlarm("MATCHMAKER", k.slice("MATCHMAKER\0".length));
        fired++;
      }
    }
    return fired;
  }

  stop() {
    this._closed = true;
    for (const t of this._timers.values()) clearTimeout(t);
    this._timers.clear();
  }
}

// Host container for a single Durable Object instance.
class DurableObjectHost {
  constructor({
    namespace,
    objectId,
    Cls,
    env,
    storage,
    bypassGate = false,
    maxObjectQueue = DEFAULT_MAX_OBJECT_QUEUE,
    maxSocketQueue = DEFAULT_MAX_SOCKET_QUEUE,
    maxIpQueue = DEFAULT_MAX_IP_QUEUE,
    onPoisoned = null,
    onMaybeUnload = null,
    hasPendingAlarm = null,
  }) {
    this.namespace = namespace;
    this.objectId = objectId;
    this.gate = new ObjectGate(bypassGate, maxObjectQueue);
    this.maxSocketQueue = maxSocketQueue;
    this.maxIpQueue = maxIpQueue;
    this._socketPending = new Map(); // open RelayWebSocket -> queued message count
    this._ipPending = new Map(); // normalized client IP/64 -> total open queued message count across sockets
    this._ipSockets = new Map(); // normalized client IP/64 -> Set<RelayWebSocket>
    this._liveQueued = 0; // total queued messages across non-closed sockets
    this.sockets = new Set(); // RelayWebSocket
    this.lastActivityAt = Date.now();
    this.storage = storage;
    this._onPoisoned = onPoisoned;
    this._onMaybeUnload = onMaybeUnload;
    this._hasPendingAlarm = hasPendingAlarm;

    const host = this;
    this.state = {
      id: new DurableObjectId(namespace, objectId),
      storage,
      blockConcurrencyWhile(fn) {
        host.gate.blockDepth++;
        return Promise.resolve()
          .then(fn)
          .finally(() => {
            host.gate.blockDepth = Math.max(0, host.gate.blockDepth - 1);
          });
      },
      acceptWebSocket(ws, tags = []) {
        ws._tags = Array.isArray(tags) ? [...tags] : [];
        ws._doHost = host;
        host.sockets.add(ws);
        host.lastActivityAt = Date.now();
      },
      getWebSockets(tag) {
        const out = [];
        for (const ws of host.sockets) {
          if (ws.readyState === 3) continue;
          if (!tag || ws._tags.includes(tag)) out.push(ws);
        }
        return out;
      },
      getTags(ws) {
        return ws && Array.isArray(ws._tags) ? [...ws._tags] : [];
      },
      setWebSocketAutoResponse() {
        // No-op: ping/pong handled at transport layer.
      },
    };

    this.instance = new Cls(this.state, env);
  }

  touch() {
    this.lastActivityAt = Date.now();
  }

  get openSocketCount() {
    let n = 0;
    for (const ws of this.sockets) {
      if (ws.readyState !== 3) n++;
    }
    return n;
  }

  async dispatchFetch(request) {
    this.touch();
    const req = typeof request === "string" ? new Request(request) : request;
    return await this.gate.run(this, async () => {
      this.touch();
      try {
        return await this.instance.fetch(req);
      } catch (err) {
        // A7 + R2-2: reset poisoned DO instance ONLY when no sockets AND no other queued/in-flight requests exist.
        if (this.openSocketCount === 0 && this.gate.inFlight === 1 && this._onPoisoned) {
          this._onPoisoned(this.objectId);
        }
        throw err;
      }
    });
  }

  async dispatchDirect(methodName, ...args) {
    this.touch();
    return await this.gate.run(this, async () => {
      this.touch();
      const fn = this.instance?.[methodName];
      if (typeof fn !== "function") {
        throw new Error(`direct_method_missing:${methodName}`);
      }
      try {
        return await fn.apply(this.instance, args);
      } catch (err) {
        if (this.openSocketCount === 0 && this.gate.inFlight === 1 && this._onPoisoned) {
          this._onPoisoned(this.objectId);
        }
        throw err;
      }
    });
  }

  _subtractSocketPending(ws) {
    const prev = this._socketPending.get(ws) || 0;
    if (prev <= 0) return 0;
    this._socketPending.delete(ws);
    this._liveQueued = Math.max(0, this._liveQueued - prev);
    const ipKey = ws._clientIpKey || null;
    if (ipKey) {
      const ipLeft = (this._ipPending.get(ipKey) || 0) - prev;
      if (ipLeft <= 0) this._ipPending.delete(ipKey);
      else this._ipPending.set(ipKey, ipLeft);
    }
    return prev;
  }

  _evictSocket(targetWs, reason) {
    // Release pending counts immediately so an already-closed socket can never
    // inflate room/IP counts or keep winning "worst flooder" to shield another flooder.
    this._subtractSocketPending(targetWs);
    const ipKey = targetWs._clientIpKey || null;
    if (ipKey) {
      const set = this._ipSockets.get(ipKey);
      if (set) {
        set.delete(targetWs);
        if (set.size === 0) this._ipSockets.delete(ipKey);
      }
    }
    try {
      targetWs.close(1008, reason);
    } catch {}
    try {
      targetWs._transport?.terminate?.(1008, reason);
    } catch {}
  }

  // B4: on per-room queue overflow, rank strictly by per-socket pending among OPEN sockets
  // (never by address total, never closing sockets with 0 pending). Returns true if incomingWs was evicted.
  _evictTopFlooder(incomingWs, reason) {
    const HIGH_SOCKET_PENDING = 8;
    const incomingPending = this._socketPending.get(incomingWs) || 0;
    let evictedIncoming = false;
    let evictedAny = false;
    while (this._liveQueued >= this.gate.maxQueue) {
      let worstWs = null;
      let worstWsCount = 0;
      for (const [s, cnt] of this._socketPending) {
        if (s.readyState !== 3 && cnt > worstWsCount) {
          worstWsCount = cnt;
          worstWs = s;
        }
      }
      // Never evict a socket with 0 pending; evict if clearly flooding (> HIGH_SOCKET_PENDING)
      // or strictly higher than both 2 and the incoming honest socket's pending count.
      if (!worstWs || worstWsCount <= 0) break;
      if (worstWsCount <= HIGH_SOCKET_PENDING && !(worstWsCount > 2 && worstWsCount > incomingPending)) {
        break;
      }
      if (worstWs === incomingWs) evictedIncoming = true;
      this._evictSocket(worstWs, reason);
      evictedAny = true;
    }
    return evictedIncoming || (!evictedAny && false);
  }

  async dispatchWebSocketMessage(ws, message) {
    if (ws.readyState === 3) return { dropped: true, reason: "closed" };
    const HIGH_SOCKET_PENDING = 8;
    const ipKey = ws._clientIpKey || null;
    const pending = this._socketPending.get(ws) || 0;
    let ipPending = ipKey ? (this._ipPending.get(ipKey) || 0) : 0;

    if (pending >= this.maxSocketQueue) {
      this._evictSocket(ws, "frame_flood");
      return { dropped: true, reason: "frame_flood" };
    }
    if (ipKey && ipPending >= this.maxIpQueue) {
      // B4: act ONLY on open sockets on this address with a high pending count of their own;
      // never close low/zero-pending bystanders sharing the same NAT address.
      const socks = this._ipSockets.get(ipKey);
      if (socks && socks.size > 0) {
        const high = [];
        for (const s of socks) {
          if (s.readyState === 3) continue;
          const cnt = this._socketPending.get(s) || 0;
          if (cnt > HIGH_SOCKET_PENDING) high.push([s, cnt]);
        }
        high.sort((a, b) => b[1] - a[1]);
        for (const [s] of high) {
          if ((this._ipPending.get(ipKey) || 0) < this.maxIpQueue) break;
          this._evictSocket(s, "frame_flood");
        }
      }
      if (ws.readyState === 3) {
        return { dropped: true, reason: "frame_flood" };
      }
      ipPending = this._ipPending.get(ipKey) || 0;
      if (ipPending >= this.maxIpQueue) {
        // Total queued work for this address stays strictly bounded <= maxIpQueue by dropping
        // the excess frame without disconnecting honest low-pending users sharing the address.
        return { dropped: true, reason: "ip_queue_full" };
      }
    }
    if (!this.gate.bypass && this.gate.locked && this._liveQueued >= this.gate.maxQueue) {
      const wasSelf = this._evictTopFlooder(ws, "queue_overflow");
      if (wasSelf || ws.readyState === 3) {
        return { dropped: true, reason: "queue_overflow" };
      }
      if (this._liveQueued >= this.gate.maxQueue) {
        // Room queue remains full with no single high-pending flooder: drop frame without closing honest ws.
        return { dropped: true, reason: "queue_overflow" };
      }
    }

    const curPending = this._socketPending.get(ws) || 0;
    this._socketPending.set(ws, curPending + 1);
    this._liveQueued++;
    if (ipKey) {
      this._ipPending.set(ipKey, (this._ipPending.get(ipKey) || 0) + 1);
      let set = this._ipSockets.get(ipKey);
      if (!set) {
        set = new Set();
        this._ipSockets.set(ipKey, set);
      }
      set.add(ws);
    }
    this.touch();
    try {
      await this.gate.run(
        this,
        async () => {
          if (ws.readyState === 3) return;
          this.touch();
          if (typeof this.instance.webSocketMessage === "function") {
            await this.instance.webSocketMessage(ws, message);
          }
        },
        { bounded: false },
      );
      return { dropped: false };
    } finally {
      const prev = this._socketPending.get(ws);
      if (prev !== undefined) {
        const left = prev - 1;
        if (left <= 0) this._socketPending.delete(ws);
        else this._socketPending.set(ws, left);
        this._liveQueued = Math.max(0, this._liveQueued - 1);
        if (ipKey) {
          const ipLeft = (this._ipPending.get(ipKey) || 1) - 1;
          if (ipLeft <= 0) this._ipPending.delete(ipKey);
          else this._ipPending.set(ipKey, ipLeft);
        }
      }
    }
  }

  _forgetSocketTracking(ws) {
    this._subtractSocketPending(ws);
    const ipKey = ws._clientIpKey || null;
    if (ipKey) {
      const set = this._ipSockets.get(ipKey);
      if (set) {
        set.delete(ws);
        if (set.size === 0) this._ipSockets.delete(ipKey);
      }
    }
  }

  async dispatchWebSocketClose(ws, code, reason, wasClean) {
    this.touch();
    this.sockets.delete(ws);
    this._forgetSocketTracking(ws);
    ws.readyState = 3;
    return await this.gate.run(this, async () => {
      this.touch();
      if (typeof this.instance.webSocketClose === "function") {
        await this.instance.webSocketClose(ws, code, reason, wasClean);
      }
    });
  }

  async dispatchWebSocketError(ws, error) {
    this.touch();
    this.sockets.delete(ws);
    this._forgetSocketTracking(ws);
    ws.readyState = 3;
    return await this.gate.run(this, async () => {
      this.touch();
      if (typeof this.instance.webSocketError === "function") {
        await this.instance.webSocketError(ws, error);
      }
    });
  }

  canUnloadEnded() {
    if (!this.instance || this.instance.ended !== true || this.instance.tier === "radio") return false;
    if (this.openSocketCount > 0) return false;
    if (this.gate.inFlight > 0 || this.gate.locked || this.gate.queue.length > 0) return false;
    if (this._hasPendingAlarm && this._hasPendingAlarm()) return false;
    return true;
  }

  async dispatchAlarm() {
    const res = await this.gate.run(this, async () => {
      try {
        if (typeof this.instance.alarm === "function") {
          await this.instance.alarm();
        }
      } catch (err) {
        if (this.openSocketCount === 0 && this.gate.inFlight === 1 && this._onPoisoned) {
          this._onPoisoned(this.objectId);
        }
        throw err;
      } finally {
        if (!this.instance?.ended) this.touch();
      }
    });
    if (this._onMaybeUnload && this.canUnloadEnded()) {
      this._onMaybeUnload(this.objectId);
    }
    return res;
  }
}

// Durable Object Namespace binding (env.PUBLIC_ROOMS, env.DIRECTORY, env.MATCHMAKER, env.ROOMS, env.STATS).
class LocalDurableObjectNamespace {
  constructor({
    name,
    Cls,
    getEnv,
    createStorage,
    bypassGate = false,
    maxObjectQueue = DEFAULT_MAX_OBJECT_QUEUE,
    maxSocketQueue = DEFAULT_MAX_SOCKET_QUEUE,
    maxIpQueue = DEFAULT_MAX_IP_QUEUE,
    alarmScheduler = null,
  }) {
    this.name = name;
    this._Cls = Cls;
    this._getEnv = getEnv;
    this._createStorage = createStorage;
    this._bypassGate = bypassGate;
    this._maxObjectQueue = maxObjectQueue;
    this._maxSocketQueue = maxSocketQueue;
    this._maxIpQueue = maxIpQueue;
    this._alarmScheduler = alarmScheduler;
    this._hosts = new Map(); // objectId -> DurableObjectHost
  }

  idFromName(name) {
    return new DurableObjectId(this.name, String(name));
  }

  idFromString(str) {
    const prefix = `${this.name}:`;
    const id = str.startsWith(prefix) ? str.slice(prefix.length) : str;
    return new DurableObjectId(this.name, id);
  }

  newUniqueId() {
    return new DurableObjectId(this.name, randomBytes(16).toString("hex"));
  }

  _getOrCreateHost(objectId) {
    let host = this._hosts.get(objectId);
    if (!host) {
      const storage = this._createStorage(this.name, objectId);
      host = new DurableObjectHost({
        namespace: this.name,
        objectId,
        Cls: this._Cls,
        env: this._getEnv(),
        storage,
        bypassGate: this._bypassGate,
        maxObjectQueue: this._maxObjectQueue,
        maxSocketQueue: this._maxSocketQueue,
        maxIpQueue: this._maxIpQueue,
        onPoisoned: (id) => {
          if (this._hosts.get(id) === host) this._hosts.delete(id);
        },
        onMaybeUnload: (id) => {
          if (this._hosts.get(id) === host && host.canUnloadEnded()) {
            this._hosts.delete(id);
          }
        },
        hasPendingAlarm: () => (this._alarmScheduler ? this._alarmScheduler.getAlarm(this.name, objectId) !== null : false),
      });
      this._hosts.set(objectId, host);
    }
    return host;
  }

  get(id) {
    const objectId = id instanceof DurableObjectId ? id.name : String(id);
    const ns = this;
    return {
      id: id instanceof DurableObjectId ? id : new DurableObjectId(ns.name, objectId),
      async fetch(input, init) {
        const req = input instanceof Request ? input : new Request(input, init);
        const target = ns._getOrCreateHost(objectId);
        const callerEv = activeDoContext.getStore();
        const caller = callerEv?.host;
        if (caller && caller !== target) {
          return await caller.gate.runWithoutLock(callerEv, () => target.dispatchFetch(req));
        }
        return await target.dispatchFetch(req);
      },
      async [DIRECT_DO_CALL](methodName, ...args) {
        const target = ns._getOrCreateHost(objectId);
        const callerEv = activeDoContext.getStore();
        const caller = callerEv?.host;
        if (caller && caller !== target) {
          return await caller.gate.runWithoutLock(callerEv, () => target.dispatchDirect(methodName, ...args));
        }
        return await target.dispatchDirect(methodName, ...args);
      },
    };
  }

  sweepIdle(idleTtlMs, now = Date.now()) {
    let unloaded = 0;
    for (const [id, host] of this._hosts) {
      if (host.openSocketCount > 0) continue;
      if (host.gate.inFlight > 0 || host.gate.locked || host.gate.queue.length > 0) continue;
      if (host.canUnloadEnded() || now - host.lastActivityAt >= idleTtlMs) {
        this._hosts.delete(id);
        unloaded++;
      }
    }
    return unloaded;
  }

  get loadedCount() {
    return this._hosts.size;
  }

  getAllOpenSockets() {
    const out = [];
    for (const host of this._hosts.values()) {
      for (const ws of host.sockets) {
        if (ws.readyState === 1) out.push(ws);
      }
    }
    return out;
  }

  getMetrics() {
    let sockets = 0;
    let queued = 0;
    for (const host of this._hosts.values()) {
      sockets += host.openSocketCount;
      queued += host.gate.pendingCount;
    }
    return { loaded: this._hosts.size, sockets, queued };
  }
}

// Bounded-memory fixed-window rate limiter matching Cloudflare Workers ratelimits API (R2-1 + R3-1):
// - Maintains two expiry-ordered Maps (_unblocked and _blocked) so every insert is O(1)
//   at 50,000 keys regardless of whether entries are live, expired, or blocked in front.
// - Never evicts an active blocked entry (count >= limit); refreshes expired keys at the back
//   so expiry order is strictly preserved and sweepExpired breaks at the first unexpired entry.
export class BoundedRateLimiter {
  constructor({ name, limit, period, maxKeys = 50_000, nowFn = () => Date.now() }) {
    this.name = name;
    this.limitCount = limit;
    this.periodMs = period * 1000;
    this.maxKeys = maxKeys;
    this._now = nowFn;
    this._unblocked = new Map(); // key -> { count, resetAt } (count < limitCount, ordered by resetAt)
    this._blocked = new Map(); // key -> { count, resetAt } (count >= limitCount, ordered by resetAt)
  }

  // Read-only pre-check for server.mjs (never mutates or double-charges honest callers).
  isBlocked({ key }) {
    if (typeof key !== "string" || key.length === 0) return true;
    const rec = this._blocked.get(key);
    if (!rec) return false;
    return this._now() < rec.resetAt;
  }

  _sweepMap(map, now, maxScan) {
    let scanned = 0;
    for (const [k, v] of map) {
      if (now < v.resetAt) break; // Maps are ordered by resetAt ascending (R3-1).
      map.delete(k);
      if (++scanned >= maxScan) break;
    }
  }

  async limit({ key }) {
    if (typeof key !== "string" || key.length === 0) {
      return { success: false };
    }
    const now = this._now();

    const blk = this._blocked.get(key);
    if (blk) {
      if (now < blk.resetAt) return { success: false };
      this._blocked.delete(key);
      const next = { count: 1, resetAt: now + this.periodMs };
      if (this.limitCount <= 1) this._blocked.set(key, next);
      else this._unblocked.set(key, next);
      return { success: true };
    }

    const unb = this._unblocked.get(key);
    if (unb) {
      if (now < unb.resetAt) {
        unb.count++;
        if (unb.count >= this.limitCount) {
          this._unblocked.delete(key);
          this._blocked.set(key, unb);
        }
        return { success: true };
      }
      // Expired: delete and re-insert at back to maintain strict resetAt ordering (R3-1).
      this._unblocked.delete(key);
      const next = { count: 1, resetAt: now + this.periodMs };
      if (this.limitCount <= 1) this._blocked.set(key, next);
      else this._unblocked.set(key, next);
      return { success: true };
    }

    if (this.size >= this.maxKeys) {
      this._sweepMap(this._blocked, now, 32);
      this._sweepMap(this._unblocked, now, 32);
      if (this.size >= this.maxKeys) {
        // O(1) eviction of oldest unblocked entry; never evicts any blocked entry.
        const oldestUnblocked = this._unblocked.keys().next().value;
        if (oldestUnblocked === undefined) {
          return { success: false };
        }
        this._unblocked.delete(oldestUnblocked);
      }
    }

    const fresh = { count: 1, resetAt: now + this.periodMs };
    if (this.limitCount <= 1) this._blocked.set(key, fresh);
    else this._unblocked.set(key, fresh);
    return { success: true };
  }

  sweepExpired(now = this._now(), maxScan = Infinity) {
    this._sweepMap(this._blocked, now, maxScan);
    this._sweepMap(this._unblocked, now, maxScan);
  }

  get size() {
    return this._unblocked.size + this._blocked.size;
  }
}

// Parse [[ratelimits]] blocks (both active and commented v0.6.0 blocks) from relay/wrangler.toml.
export function parseWranglerRateLimits(tomlText) {
  const limits = {};
  const lines = tomlText.split(/\r?\n/);
  let inBlock = false;
  let cur = {};
  const flush = () => {
    if (cur.name && Number.isFinite(cur.limit) && Number.isFinite(cur.period)) {
      limits[cur.name] = { limit: cur.limit, period: cur.period };
    }
    cur = {};
  };
  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i].trim().replace(/^#\s?/, "").trim();
    if (raw === "[[ratelimits]]") {
      if (inBlock) flush();
      inBlock = true;
      cur = {};
      continue;
    }
    if (inBlock) {
      if (raw.startsWith("[[") || (raw.startsWith("[") && raw.endsWith("]"))) {
        flush();
        inBlock = false;
        continue;
      }
      const nameMatch = /^name\s*=\s*"([A-Z0-9_]+)"/.exec(raw);
      if (nameMatch) cur.name = nameMatch[1];
      const simpleMatch = /^simple\s*=\s*\{\s*limit\s*=\s*(\d+)\s*,\s*period\s*=\s*(\d+)\s*\}/.exec(raw);
      if (simpleMatch) {
        cur.limit = Number(simpleMatch[1]);
        cur.period = Number(simpleMatch[2]);
      }
    }
  }
  if (inBlock) flush();
  return limits;
}

// Default rate-limit budgets matching relay/wrangler.toml (used if wrangler.toml is not adjacent).
export const DEFAULT_RATE_LIMITS = {
  OPENS: { limit: 10, period: 60 },
  KNOCKS: { limit: 12, period: 60 },
  TOKENS: { limit: 10, period: 60 },
  SHARES: { limit: 10, period: 60 },
  SYNCS: { limit: 30, period: 60 },
  ROOMS_LIST: { limit: 60, period: 60 },
  ROOMS_JOIN: { limit: 180, period: 60 },
  ROOMS_CREATE: { limit: 15, period: 60 },
  MATCH_ENQUEUE: { limit: 60, period: 60 },
  MATCH_STATUS: { limit: 120, period: 60 },
  MATCH_STATUS_IP: { limit: 1200, period: 60 },
  MATCH_BLOCK_IP: { limit: 120, period: 60 },
  RADIO_JOIN: { limit: 60, period: 60 },
  OWNER_ADMIN: { limit: 30, period: 60 },
};

export function getActiveDoEvent() {
  return activeDoContext.getStore();
}

export async function createNodeRuntime({
  dataDir,
  envVars = {},
  wranglerTomlPath,
  idleTtlMs = DEFAULT_IDLE_TTL_MS,
  idleSweepMs = DEFAULT_IDLE_SWEEP_MS,
  erasureTruncateMs = DEFAULT_ERASURE_TRUNCATE_MS,
  alarmRetryBaseMs = DEFAULT_ALARM_RETRY_BASE_MS,
  nowFn = () => Date.now(),
  useJsonAttachments = false,
  rateLimitMaxKeys = 50_000,
  rateLimitOverrides = null,
  maxObjectQueue = DEFAULT_MAX_OBJECT_QUEUE,
  maxSocketQueue = DEFAULT_MAX_SOCKET_QUEUE,
  maxIpQueue = DEFAULT_MAX_IP_QUEUE,
  onStorageWrite = null,
  onRuntimeError = null,
  _disableOrderingGateForTest = false,
} = {}) {
  if (!dataDir) {
    throw new Error("dataDir is required");
  }
  installWorkersGlobals({ useJsonAttachments });

  const relayMod = await import("../src/index.js");
  const worker = relayMod.default;
  const { Room, PublicRoom, Directory, Matchmaker, StatsCounter } = relayMod;

  const kvDbPath = path.join(dataDir, "kv.sqlite");
  const dirDbPath = path.join(dataDir, "directory.sqlite");
  const kvDb = openPrivateSqlite(kvDbPath);
  const dirDb = openPrivateSqlite(dirDbPath);

  kvDb.exec(`
    CREATE TABLE IF NOT EXISTS do_kv (
      ns TEXT NOT NULL,
      obj_id TEXT NOT NULL,
      k TEXT NOT NULL,
      v TEXT NOT NULL,
      PRIMARY KEY (ns, obj_id, k)
    );
    CREATE TABLE IF NOT EXISTS do_alarms (
      ns TEXT NOT NULL,
      obj_id TEXT NOT NULL,
      alarm_ms INTEGER NOT NULL,
      PRIMARY KEY (ns, obj_id)
    );
  `);
  enforceOwnerOnlyPerms(kvDbPath);
  enforceOwnerOnlyPerms(dirDbPath);

  // Load rate limit budgets from relay/wrangler.toml if present, falling back to defaults.
  let rateLimitSpecs = { ...DEFAULT_RATE_LIMITS };
  const candidateToml = wranglerTomlPath || path.resolve(path.dirname(new URL(import.meta.url).pathname), "../wrangler.toml");
  if (fs.existsSync(candidateToml)) {
    const parsed = parseWranglerRateLimits(fs.readFileSync(candidateToml, "utf8"));
    rateLimitSpecs = { ...rateLimitSpecs, ...parsed };
  }
  if (rateLimitOverrides) {
    rateLimitSpecs = { ...rateLimitSpecs, ...rateLimitOverrides };
  }

  // T3 + A1 + R2-3 + R3-2: start dirty flags as true so a busy read across restart
  // is guaranteed to retry WAL truncation on the periodic timer after boot.
  let kvDirtyForTruncate = true;
  let dirDirtyForTruncate = true;
  const erasureStats = {
    busyCount: 0,
    consecutiveBusyKv: 0,
    consecutiveBusyDir: 0,
    get kvDirty() { return kvDirtyForTruncate; },
    get dirDirty() { return dirDirtyForTruncate; },
  };
  const markErasureDirty = (which) => {
    if (which === "kv") kvDirtyForTruncate = true;
    else if (which === "dir") dirDirtyForTruncate = true;
  };
  let lastBusyLogAt = 0;
  const tryTruncateWal = (db, dbPath, label) => {
    let busy = false;
    try {
      db.exec("PRAGMA busy_timeout = 0;");
      const row = db.prepare("PRAGMA wal_checkpoint(TRUNCATE)").get();
      busy = Number(row?.busy ?? 0) !== 0;
    } catch {
      busy = true;
    } finally {
      try {
        db.exec("PRAGMA busy_timeout = 5000;");
      } catch {}
    }
    if (busy) {
      erasureStats.busyCount++;
      const cKey = label === "kv" ? "consecutiveBusyKv" : "consecutiveBusyDir";
      erasureStats[cKey]++;
      // A6: rate-limit busy checkpoint warning (2nd failure, then at most once/min)
      // and state clearly that deleted data is still on disk.
      const now = nowFn();
      if (erasureStats[cKey] >= 2 && (lastBusyLogAt === 0 || now - lastBusyLogAt >= 60_000)) {
        lastBusyLogAt = now;
        process.stderr.write(`[relay-node] erasure_wal_truncate_busy db=${label} consecutive=${erasureStats[cKey]} deleted_data_still_on_disk=true\n`);
      }
      return false;
    }
    if (label === "kv") erasureStats.consecutiveBusyKv = 0;
    else erasureStats.consecutiveBusyDir = 0;
    enforceOwnerOnlyPerms(dbPath);
    return true;
  };
  const tryPassiveCheckpoint = (db) => {
    try {
      db.exec("PRAGMA busy_timeout = 0;");
      db.prepare("PRAGMA wal_checkpoint(PASSIVE)").get();
    } catch {
      // Non-blocking best-effort checkpoint.
    } finally {
      try {
        db.exec("PRAGMA busy_timeout = 5000;");
      } catch {}
    }
  };
  const flushErasureNow = () => {
    if (kvDirtyForTruncate) {
      if (tryTruncateWal(kvDb, kvDbPath, "kv")) {
        kvDirtyForTruncate = false;
      }
    } else {
      tryPassiveCheckpoint(kvDb);
    }
    if (dirDirtyForTruncate) {
      if (tryTruncateWal(dirDb, dirDbPath, "dir")) {
        dirDirtyForTruncate = false;
      }
    } else {
      tryPassiveCheckpoint(dirDb);
    }
  };
  let erasureTimer = null;
  if (erasureTruncateMs > 0) {
    erasureTimer = setInterval(flushErasureNow, erasureTruncateMs);
    if (typeof erasureTimer.unref === "function") erasureTimer.unref();
  }

  const namespaces = {};
  const errorCounts = { alarm: 0, wsHandler: 0 };
  const alarms = new AlarmScheduler(
    kvDb,
    async (ns, objId) => {
      const nsObj = namespaces[ns];
      if (!nsObj) return;
      const host = nsObj._getOrCreateHost(objId);
      await host.dispatchAlarm();
    },
    {
      nowFn,
      retryBaseMs: alarmRetryBaseMs,
      markErasureDirty,
      onError(ns, err) {
        errorCounts.alarm++;
        if (onRuntimeError) onRuntimeError("alarm", ns, err?.name || "Error");
      },
    },
  );

  const env = { ...envVars };

  // Create bounded rate limiters for all configured bindings.
  const limiters = {};
  for (const [name, spec] of Object.entries(rateLimitSpecs)) {
    if (env[name] === null) {
      // Explicit null in envVars allows tests to simulate a missing limiter.
      delete env[name];
      continue;
    }
    if (env[name] && typeof env[name].limit === "function") {
      limiters[name] = env[name];
      continue;
    }
    const lim = new BoundedRateLimiter({
      name,
      limit: spec.limit,
      period: spec.period,
      maxKeys: rateLimitMaxKeys,
      nowFn,
    });
    limiters[name] = lim;
    env[name] = lim;
  }

  // Periodic background sweep of expired rate-limiter keys (A3).
  const limiterSweepTimer = setInterval(() => {
    const now = nowFn();
    for (const lim of Object.values(limiters)) {
      if (typeof lim.sweepExpired === "function") lim.sweepExpired(now);
    }
  }, 30_000);
  if (typeof limiterSweepTimer.unref === "function") limiterSweepTimer.unref();

  // C-04: compile the 4 do_kv statements ONCE on kvDb and share across all DO instances.
  const sharedKvStmts = {
    loadAll: kvDb.prepare("SELECT k, v FROM do_kv WHERE ns = ? AND obj_id = ?"),
    put: kvDb.prepare("INSERT OR REPLACE INTO do_kv (ns, obj_id, k, v) VALUES (?, ?, ?, ?)"),
    delOne: kvDb.prepare("DELETE FROM do_kv WHERE ns = ? AND obj_id = ? AND k = ?"),
    delAll: kvDb.prepare("DELETE FROM do_kv WHERE ns = ? AND obj_id = ?"),
  };

  const createKvStorage = (ns, objId) =>
    new TieredKvStorage({
      db: kvDb,
      dbPath: kvDbPath,
      namespace: ns,
      objectId: objId,
      alarmScheduler: alarms,
      onWrite: onStorageWrite,
      markErasureDirty,
      stmts: sharedKvStmts,
    });

  const createDirectoryStorage = (ns, objId) => {
    const sqlAdapter = new SqlStorageAdapter({ db: dirDb, onWrite: onStorageWrite, markErasureDirty });
    return {
      sql: sqlAdapter,
      getAlarm: async () => alarms.getAlarm(ns, objId),
      setAlarm: async (t) => {
        const ts = t instanceof Date ? t.getTime() : Number(t);
        if (!Number.isFinite(ts)) throw new Error("Invalid alarm timestamp");
        alarms.setAlarm(ns, objId, Math.floor(ts));
      },
      deleteAlarm: async () => alarms.deleteAlarm(ns, objId),
    };
  };

  const getEnv = () => env;
  namespaces.ROOMS = new LocalDurableObjectNamespace({
    name: "ROOMS",
    Cls: Room,
    getEnv,
    createStorage: createKvStorage,
    bypassGate: _disableOrderingGateForTest,
  });
  namespaces.PUBLIC_ROOMS = new LocalDurableObjectNamespace({
    name: "PUBLIC_ROOMS",
    Cls: PublicRoom,
    getEnv,
    createStorage: createKvStorage,
    bypassGate: _disableOrderingGateForTest,
    maxObjectQueue,
    maxSocketQueue,
    maxIpQueue,
    alarmScheduler: alarms,
  });
  namespaces.DIRECTORY = new LocalDurableObjectNamespace({
    name: "DIRECTORY",
    Cls: Directory,
    getEnv,
    createStorage: createDirectoryStorage,
    bypassGate: _disableOrderingGateForTest,
  });
  namespaces.MATCHMAKER = new LocalDurableObjectNamespace({
    name: "MATCHMAKER",
    Cls: Matchmaker,
    getEnv,
    createStorage: createKvStorage,
    bypassGate: _disableOrderingGateForTest,
  });
  namespaces.STATS = new LocalDurableObjectNamespace({
    name: "STATS",
    Cls: StatsCounter,
    getEnv,
    createStorage: createKvStorage,
    bypassGate: _disableOrderingGateForTest,
  });

  env.ROOMS = namespaces.ROOMS;
  env.PUBLIC_ROOMS = namespaces.PUBLIC_ROOMS;
  env.DIRECTORY = namespaces.DIRECTORY;
  env.MATCHMAKER = namespaces.MATCHMAKER;
  env.STATS = namespaces.STATS;

  // ExecutionContext waitUntil tracker.
  const pendingWaitUntil = new Set();
  const makeCtx = () => ({
    waitUntil(promise) {
      const p = Promise.resolve(promise).catch(() => {});
      pendingWaitUntil.add(p);
      p.finally(() => pendingWaitUntil.delete(p));
    },
    passThroughOnException() {},
  });

  // Periodic idle DO unloading sweep.
  let idleTimer = null;
  if (idleSweepMs > 0) {
    idleTimer = setInterval(() => {
      const now = Date.now();
      for (const ns of Object.values(namespaces)) {
        ns.sweepIdle(idleTtlMs, now);
      }
    }, idleSweepMs);
    if (typeof idleTimer.unref === "function") idleTimer.unref();
  }

  let closed = false;

  return {
    worker,
    env,
    namespaces,
    limiters,
    rateLimitSpecs,
    kvDb,
    dirDb,
    kvDbPath,
    dirDbPath,
    makeCtx,
    alarms,
    errorCounts,
    erasureStats,
    async fetch(request) {
      return await worker.fetch(request, env, makeCtx());
    },
    startAlarms() {
      return alarms.startBackground();
    },
    async fireDueAlarms() {
      return await alarms.fireDueNow();
    },
    sweepIdle(ttlMs = idleTtlMs, now = Date.now()) {
      let total = 0;
      for (const ns of Object.values(namespaces)) {
        total += ns.sweepIdle(ttlMs, now);
      }
      return total;
    },
    getAllOpenSockets() {
      const out = [];
      for (const ns of Object.values(namespaces)) {
        const list = ns.getAllOpenSockets();
        for (let i = 0; i < list.length; i++) out.push(list[i]);
      }
      return out;
    },
    getMetrics() {
      const pub = namespaces.PUBLIC_ROOMS.getMetrics();
      const priv = namespaces.ROOMS.getMetrics();
      const dir = namespaces.DIRECTORY.getMetrics();
      const mm = namespaces.MATCHMAKER.getMetrics();
      return {
        sockets: pub.sockets + priv.sockets,
        rooms: pub.loaded + priv.loaded,
        publicRooms: pub.loaded,
        privateRooms: priv.loaded,
        directoryLoaded: dir.loaded,
        matchmakerShards: mm.loaded,
        queue: pub.queued + priv.queued + dir.queued + mm.queued,
        waitUntilPending: pendingWaitUntil.size,
      };
    },
    async drainWaitUntil(timeoutMs = 3000) {
      if (pendingWaitUntil.size === 0) return;
      await Promise.race([
        Promise.allSettled([...pendingWaitUntil]),
        new Promise((r) => setTimeout(r, timeoutMs)),
      ]);
    },
    flushErasureNow,
    checkpointAndClose() {
      if (closed) return;
      closed = true;
      if (idleTimer) clearInterval(idleTimer);
      if (erasureTimer) clearInterval(erasureTimer);
      clearInterval(limiterSweepTimer);
      alarms.stop();
      // R3-2: non-blocking shutdown WAL checkpoints (busy_timeout=0) so an external reader
      // cannot stall SIGTERM drain for 5s.
      tryTruncateWal(kvDb, kvDbPath, "kv");
      tryTruncateWal(dirDb, dirDbPath, "dir");
      try {
        kvDb.close();
      } catch {}
      try {
        dirDb.close();
      } catch {}
      enforceOwnerOnlyPerms(kvDbPath);
      enforceOwnerOnlyPerms(dirDbPath);
    },
  };
}
