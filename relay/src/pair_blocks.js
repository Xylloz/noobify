// Pairs that must never be matched again in this process: written by a duet room when one
// partner reports the other, checked by every vibe's matchmaker. The lasting copy lives in
// the Directory (match_blocks, kept across restarts); this one still holds when that write
// fails, and holds across all six vibes because every matchmaker in the process shares it.
// Keys are keyed hashes of a pair's addresses, never an address.

const MAX_ENTRIES = 20_000;
export const PROCESS_PAIR_BLOCK_MS = 24 * 3600_000;

const blocks = new Map(); // pair key -> expires at (ms)

export function addProcessPairBlock(key, now = Date.now(), ttlMs = PROCESS_PAIR_BLOCK_MS) {
  if (typeof key !== "string" || key.length === 0 || key.length > 200) return false;
  if (blocks.size >= MAX_ENTRIES) {
    for (const [k, exp] of blocks) if (exp <= now) blocks.delete(k);
    // Still full: drop the oldest entry rather than refuse a new block.
    if (blocks.size >= MAX_ENTRIES) blocks.delete(blocks.keys().next().value);
  }
  blocks.set(key, Math.max(blocks.get(key) || 0, now + ttlMs));
  return true;
}

export function isProcessPairBlocked(key, now = Date.now()) {
  if (typeof key !== "string" || key.length === 0) return false;
  const exp = blocks.get(key);
  if (exp === undefined) return false;
  if (exp <= now) {
    blocks.delete(key);
    return false;
  }
  return true;
}

// Tests only.
export function _resetProcessPairBlocks() {
  blocks.clear();
}
