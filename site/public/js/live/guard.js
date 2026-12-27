// Shared room/action generation and busy guard for House Radio, Public Rooms, and Duets.
// Prevents double-click duplicate requests and drops late async replies after cancel,
// leave, or switching rooms.

export function createRoomGuard() {
  let gen = 0;
  let busy = false;

  return {
    get generation() {
      return gen;
    },
    get isBusy() {
      return busy;
    },
    next() {
      gen += 1;
      busy = false;
      return gen;
    },
    isCurrent(token) {
      return token === gen;
    },
    async runExclusive(fn, { disable = [] } = {}) {
      if (busy) return { skipped: true, stale: false, gen };
      const myGen = ++gen;
      busy = true;
      const targets = disable.filter(Boolean);
      const prevDisabled = targets.map((node) => Boolean(node.disabled));
      for (const node of targets) node.disabled = true;
      try {
        const value = await fn(myGen);
        return { skipped: false, stale: myGen !== gen, gen: myGen, value };
      } finally {
        if (myGen === gen) {
          busy = false;
          targets.forEach((node, idx) => {
            if (node.isConnected !== false) node.disabled = prevDisabled[idx];
          });
        }
      }
    },
  };
}

// Throttles live-region announcements (e.g. reaction bursts) to at most once every intervalMs.
// Emits the first message immediately and coalesces subsequent messages into a single trailing emit.
export function createAnnouncementThrottler({ intervalMs = 4000, onAnnounce, now = () => Date.now(), setTimer = setTimeout, clearTimer = clearTimeout } = {}) {
  let lastSentAt = -Infinity;
  let pendingText = null;
  let timer = null;

  function flush() {
    timer = null;
    if (pendingText === null) return;
    const text = pendingText;
    pendingText = null;
    lastSentAt = now();
    onAnnounce?.(text);
  }

  return {
    push(text) {
      if (!text) return;
      const elapsed = now() - lastSentAt;
      if (elapsed >= intervalMs && !timer) {
        lastSentAt = now();
        onAnnounce?.(text);
        return;
      }
      pendingText = text;
      if (!timer) {
        const wait = Math.max(0, intervalMs - elapsed);
        timer = setTimer(flush, wait);
      }
    },
    destroy() {
      if (timer) {
        clearTimer(timer);
        timer = null;
      }
      pendingText = null;
    },
  };
}
