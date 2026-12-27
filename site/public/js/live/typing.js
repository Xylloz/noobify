// "Sam is typing…" and "picking now": the small signals the two sides send each other.
// The sending side says "on" at most every few seconds while it goes on and "off" when it stops;
// the receiving side shows it until the next signal or until it has gone quiet.

export const SIGNAL_REFRESH_MS = 3000;
export const SIGNAL_TTL_MS = 6000;

// send(on:boolean). Call .poke() on every key (or every look at the song list), .stop() when it is over.
export function createSignalSender(send, { refreshMs = SIGNAL_REFRESH_MS, idleMs = 4500, now = () => Date.now(), setTimer = setTimeout, clearTimer = clearTimeout } = {}) {
  let on = false;
  let lastSent = -Infinity;
  let idle = null;
  const arm = () => {
    if (idle) clearTimer(idle);
    idle = setTimer(() => stop(), idleMs);
  };
  // quiet: the message just sent already tells the others (their side clears on it), so no frame is spent on "off"
  function stop({ quiet = false } = {}) {
    if (idle) clearTimer(idle);
    idle = null;
    if (on) {
      on = false;
      lastSent = -Infinity;
      if (!quiet) send(false);
    }
  }
  return {
    poke() {
      arm();
      const t = now();
      if (!on || t - lastSent >= refreshMs) {
        on = true;
        lastSent = t;
        send(true);
      }
    },
    stop,
    get on() {
      return on;
    },
  };
}

// who: member id -> expiry. show(Set of ids) is called when the set changes.
export function createSignalBoard(show, { ttlMs = SIGNAL_TTL_MS, now = () => Date.now(), setTimer = setTimeout, clearTimer = clearTimeout } = {}) {
  const until = new Map();
  let timer = null;
  const emit = () => show(new Set(until.keys()));
  function sweep() {
    timer = null;
    const t = now();
    let changed = false;
    for (const [id, exp] of until) {
      if (exp <= t) {
        until.delete(id);
        changed = true;
      }
    }
    if (changed) emit();
    if (until.size) timer = setTimer(sweep, 500);
  }
  return {
    set(id, on) {
      if (!id) return;
      const had = until.has(id);
      if (on) until.set(id, now() + ttlMs);
      else until.delete(id);
      if (had !== on) emit();
      if (until.size && !timer) timer = setTimer(sweep, 500);
    },
    clear() {
      until.clear();
      emit();
    },
    has: (id) => until.has(id),
    destroy() {
      if (timer) clearTimer(timer);
      timer = null;
      until.clear();
    },
  };
}
