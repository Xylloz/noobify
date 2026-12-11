// Phones' synced libraries with no network at all: the relay's handler in this process,
// its KV store and rate limit stood in for. Checks a library written, read back, written
// over in turn and deleted (the happy path); another token refused (403); a stale
// revision refused (409) and a missing one (428); a read of what is already held (304);
// too big (413); an id or token that isn't one (400); the rate limit (429); and that
// nothing but the sealed bytes, the token's hash and the revision is kept:
//   node test-sync.mjs
import worker from "./src/index.js";
import { MOST_BYTES, KEEP } from "./src/sync.js";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

class Kv {
  constructor() {
    this.kept = new Map();
  }
  async getWithMetadata(k, opts) {
    const e = this.kept.get(k);
    if (!e) return { value: null, metadata: null };
    if (!opts || opts.type !== "arrayBuffer") this.notBytes = true;
    return { value: e.value.slice(0), metadata: e.metadata };
  }
  async put(k, v, opts) {
    this.kept.set(k, { value: v, metadata: opts.metadata, ttl: opts.expirationTtl });
  }
  async delete(k) {
    this.kept.delete(k);
  }
}

let left = Infinity;
const env = { SYNC: new Kv(), SYNCS: { limit: async () => ({ success: left-- > 0 }) } };
const site = "https://relay.example";
const ask = (path, init = {}) => worker.fetch(new Request(`${site}${path}`, { ...init, headers: { "CF-Connecting-IP": "203.0.113.9", ...(init.headers || {}) } }), env);

const id = "52631064427e2f8be3847766fe5be3de";
const token = "3e411cddc27f70f2743f44a213401cd819772ea3c2b48aecbc9f3d543f870475";
const other = "f".repeat(64);
const sealed = (n, fill = 7) => new Uint8Array(n).fill(fill);
const put = (body, headers = {}, at = id) => ask(`/api/sync/${at}`, { method: "PUT", body, headers: { "X-Sync-Write-Token": token, "content-type": "application/octet-stream", ...headers } });

// The happy path.
{
  const first = await put(sealed(100));
  check(first.status === 201 && first.headers.get("etag") === '"1"', "a first write is kept, as revision 1");
  check((await first.json()).rev === 1, "and says so");
  const kept = env.SYNC.kept.get(id);
  check(kept.ttl === KEEP && KEEP === 2592000, "for 30 days");
  check(Object.keys(kept.metadata).sort().join() === "rev,wh" && kept.metadata.wh !== token && /^[0-9a-f]{64}$/.test(kept.metadata.wh), "with only its revision and the token's hash beside it");
  check(kept.metadata.wh === "751b28734ac3e1cd6cdf3056097a5c9779d95bd853a5afd8c1e3438f16b591b4", "the token's SHA-256 as the test vectors give it");
  check(env.SYNC.kept.size === 1, "under its id alone");
  const read = await ask(`/api/sync/${id}`);
  const bytes = new Uint8Array(await read.arrayBuffer());
  check(read.status === 200 && bytes.length === 100 && bytes.every((b) => b === 7), "read back byte for byte");
  check(read.headers.get("etag") === '"1"' && read.headers.get("content-type") === "application/octet-stream" && read.headers.get("cache-control") === "no-store", "with its revision as the ETag, never cached");
  const head = await ask(`/api/sync/${id}`, { method: "HEAD" });
  check(head.status === 200 && head.headers.get("etag") === '"1"', "HEAD says the revision");
  // Written over in turn: the TTL slides.
  kept.ttl = 5;
  const second = await put(sealed(120, 9), { "If-Match": '"1"' });
  check(second.status === 200 && second.headers.get("etag") === '"2"', "written over revision 1 as revision 2");
  check(env.SYNC.kept.get(id).ttl === KEEP, "each write keeps it 30 days more");
  const again = await ask(`/api/sync/${id}`);
  check(new Uint8Array(await again.arrayBuffer())[0] === 9 && again.headers.get("etag") === '"2"', "and read as written last");
  const weak = await put(sealed(40), { "If-Match": 'W/"2"' });
  check(weak.status === 200 && weak.headers.get("etag") === '"3"', "a weak ETag names its revision too");
}

// 304.
{
  const same = await ask(`/api/sync/${id}`, { headers: { "If-None-Match": '"3"' } });
  check(same.status === 304 && same.headers.get("etag") === '"3"' && (await same.arrayBuffer()).byteLength === 0, "a read of what is already held is 304, with nothing");
  const older = await ask(`/api/sync/${id}`, { headers: { "If-None-Match": '"2"' } });
  check(older.status === 200, "an older one is read whole");
}

// 403.
{
  const theirs = await put(sealed(50), { "X-Sync-Write-Token": other, "If-Match": '"3"' });
  check(theirs.status === 403, "another token can't write it");
  const gone = await ask(`/api/sync/${id}`, { method: "DELETE", headers: { "X-Sync-Write-Token": other } });
  check(gone.status === 403 && env.SYNC.kept.has(id), "nor delete it");
  check(env.SYNC.kept.get(id).metadata.rev === 3, "and nothing changed");
}

// 409 and 428.
{
  const stale = await put(sealed(50), { "If-Match": '"2"' });
  check(stale.status === 409 && stale.headers.get("etag") === '"3"' && (await stale.json()).rev === 3, "a stale revision is refused, with the one kept");
  const blind = await put(sealed(50));
  check(blind.status === 428 && env.SYNC.kept.get(id).metadata.rev === 3, "a write without If-Match over a kept library is refused");
  const fresh = "0".repeat(32);
  const gone = await put(sealed(50), { "If-Match": '"5"' }, fresh);
  check(gone.status === 409 && !env.SYNC.kept.has(fresh), "a write over a revision no longer kept is refused");
  const zero = await put(sealed(50), { "If-Match": '"0"' }, fresh);
  check(zero.status === 201 && env.SYNC.kept.get(fresh).metadata.rev === 1, "a first write may say revision 0");
  env.SYNC.kept.delete(fresh);
}

// 413.
{
  const big = await put(sealed(MOST_BYTES + 1), { "If-Match": '"3"' });
  check(big.status === 413, "more than 1 MB is refused");
  check(MOST_BYTES === 1048576, "1 MB is 1048576 bytes");
  const said = await ask(`/api/sync/${id}`, { method: "PUT", body: "x", headers: { "X-Sync-Write-Token": token, "If-Match": '"3"', "content-length": String(MOST_BYTES + 1) } });
  check(said.status === 413, "and so is a request that says it is");
  const most = await put(sealed(MOST_BYTES), { "If-Match": '"3"' });
  check(most.status === 200, "1 MB itself is taken");
}

// 400.
{
  for (const bad of ["short", "52631064427E2F8BE3847766FE5BE3DE", `${id}0`, "../../etc", "g".repeat(32)]) {
    const r = await ask(`/api/sync/${encodeURIComponent(bad)}`);
    check(r.status === 400, `${bad} isn't an id`);
  }
  check((await put(sealed(50), { "X-Sync-Write-Token": "", "If-Match": '"4"' })).status === 400, "a write without a token is refused");
  check((await put(sealed(50), { "X-Sync-Write-Token": "nope", "If-Match": '"4"' })).status === 400, "a token that isn't one is refused");
  check((await put(sealed(27), { "If-Match": '"4"' })).status === 400, "fewer bytes than a nonce and a tag is refused");
  check((await ask(`/api/sync/${"1".repeat(32)}`)).status === 404, "a library never written is 404");
  check((await ask(`/api/sync/${id}`, { method: "POST" })).status === 405, "POST isn't one of its ways");
}

// The delete.
{
  const gone = await ask(`/api/sync/${id}`, { method: "DELETE", headers: { "X-Sync-Write-Token": token } });
  check(gone.status === 204 && !env.SYNC.kept.has(id), "deleted with its token");
  check((await ask(`/api/sync/${id}`)).status === 404, "and gone");
  check((await ask(`/api/sync/${id}`, { method: "DELETE", headers: { "X-Sync-Write-Token": token } })).status === 404, "deleted again: 404");
}

// 429.
{
  left = 2;
  check((await ask(`/api/sync/${id}`)).status === 404, "within the rate limit");
  check((await put(sealed(50))).status === 201, "a write within it");
  const over = await ask(`/api/sync/${id}`);
  check(over.status === 429 && over.headers.get("retry-after") === "60", "past it: 429");
  const overPut = await put(sealed(50), { "If-Match": '"1"' });
  check(overPut.status === 429 && env.SYNC.kept.get(id).metadata.rev === 1, "and a write past it changes nothing");
  left = Infinity;
}

check(!env.SYNC.notBytes, "always read back as bytes");

// Without SYNC set up.
{
  const bare = await worker.fetch(new Request(`${site}/api/sync/${id}`), {});
  check(bare.status === 503, "a relay without SYNC says so");
}

// P1-2: streamed body cap, auth/If-Match before reading body, and second If-Match check at write.
{
  // Prepare rev 1 on a fresh id.
  const raceId = "a".repeat(32);
  check((await put(sealed(60, 1), {}, raceId)).status === 201, "P1-2: seed sync rev 1");

  // Wrong token must reject BEFORE reading any stream bytes.
  let pulledBadTok = 0;
  const badTokStream = new ReadableStream({
    pull(c) {
      pulledBadTok++;
      c.enqueue(new Uint8Array(64).fill(2));
      c.close();
    },
  }, { highWaterMark: 0 });
  const rBadTok = await ask(`/api/sync/${raceId}`, { method: "PUT", body: badTokStream, duplex: "half", headers: { "X-Sync-Write-Token": other, "If-Match": '"1"' } });
  check(rBadTok.status === 403 && pulledBadTok === 0, `P1-2: wrong token rejects 403 before reading body (pulled=${pulledBadTok})`);

  // Stale If-Match must reject BEFORE reading any stream bytes.
  let pulledStale = 0;
  const staleStream = new ReadableStream({
    pull(c) {
      pulledStale++;
      c.enqueue(new Uint8Array(64).fill(2));
      c.close();
    },
  }, { highWaterMark: 0 });
  const rStale = await ask(`/api/sync/${raceId}`, { method: "PUT", body: staleStream, duplex: "half", headers: { "X-Sync-Write-Token": token, "If-Match": '"0"' } });
  check(rStale.status === 409 && pulledStale === 0, `P1-2: stale If-Match rejects 409 before reading body (pulled=${pulledStale})`);

  // Missing If-Match must reject 428 BEFORE reading any stream bytes.
  let pulledNoMatch = 0;
  const noMatchStream = new ReadableStream({
    pull(c) {
      pulledNoMatch++;
      c.enqueue(new Uint8Array(64).fill(2));
      c.close();
    },
  }, { highWaterMark: 0 });
  const rNoMatch = await ask(`/api/sync/${raceId}`, { method: "PUT", body: noMatchStream, duplex: "half", headers: { "X-Sync-Write-Token": token } });
  check(rNoMatch.status === 428 && pulledNoMatch === 0, `P1-2: missing If-Match rejects 428 before reading body (pulled=${pulledNoMatch})`);

  // Endless chunked body without Content-Length stops reading past MOST_BYTES.
  let readBytes = 0;
  let cancelled = false;
  const bigChunk = new Uint8Array(64 * 1024).fill(3);
  const endless = new ReadableStream({
    pull(c) {
      readBytes += bigChunk.byteLength;
      c.enqueue(bigChunk);
    },
    cancel() {
      cancelled = true;
    },
  });
  const rBig = await ask(`/api/sync/${raceId}`, { method: "PUT", body: endless, duplex: "half", headers: { "X-Sync-Write-Token": token, "If-Match": '"1"' } });
  check(rBig.status === 413 && cancelled && readBytes <= MOST_BYTES + 128 * 1024, `P1-2: endless streamed sync stops at 413 (read ${readBytes}, cancelled=${cancelled})`);

  // Slow upload: while streaming with If-Match "1", a concurrent PUT advances rev to 2.
  // The second If-Match check at write time must reject the slow upload with 409 and preserve rev 2!
  let releaseSecondChunk;
  const secondGate = new Promise((r) => (releaseSecondChunk = r));
  let step = 0;
  const slowStream = new ReadableStream({
    async pull(c) {
      if (step === 0) {
        step = 1;
        c.enqueue(sealed(32, 4));
      } else if (step === 1) {
        step = 2;
        await secondGate;
        c.enqueue(sealed(32, 4));
        c.close();
      }
    },
  });
  const slowPut = ask(`/api/sync/${raceId}`, { method: "PUT", body: slowStream, duplex: "half", headers: { "X-Sync-Write-Token": token, "If-Match": '"1"' } });
  // Wait a tick so slowPut passes the pre-check and begins reading chunk 1.
  await new Promise((r) => setTimeout(r, 15));
  const fastPut = await put(sealed(64, 9), { "If-Match": '"1"' }, raceId);
  check(fastPut.status === 200 && fastPut.headers.get("etag") === '"2"', "P1-2: concurrent fast PUT advances rev to 2");
  releaseSecondChunk();
  const slowRes = await slowPut;
  check(slowRes.status === 409 && slowRes.headers.get("etag") === '"2"', "P1-2: slow upload rejected with 409 at write time");
  const finalRead = await ask(`/api/sync/${raceId}`);
  const finalBytes = new Uint8Array(await finalRead.arrayBuffer());
  check(finalRead.headers.get("etag") === '"2"' && finalBytes[0] === 9, "P1-2: newer rev 2 was not overwritten by slow upload");
  env.SYNC.kept.delete(raceId);
}

// Nothing logged: the handler never writes to the console.
{
  const said = [];
  const was = { log: console.log, warn: console.warn, error: console.error, info: console.info };
  for (const k of Object.keys(was)) console[k] = (...a) => said.push(a);
  await put(sealed(50), { "If-Match": '"1"' });
  await ask(`/api/sync/${id}`);
  await ask(`/api/sync/${id}`, { method: "DELETE", headers: { "X-Sync-Write-Token": token } });
  Object.assign(console, was);
  check(said.length === 0, "nothing logged, the address least of all");
}

if (failed) {
  console.log(`${failed} failed`);
  process.exit(1);
}
