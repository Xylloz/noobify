// The match moment settles into the room: each piece (the cover, the two of you) glides
// from where it stood to where it lives now. Fixed-position copies move; the real parts stay
// put and appear when the copies land. Under 600 ms; not run at all with reduced motion.

import { motionOk } from "./frame.js";

export const SETTLE_MS = 520;

// A piece as it stands now: where it is, its type size and a copy of it. Taken BEFORE the room
// replaces the page, because the room clears the page and the piece is gone by then.
export function snapshot(node) {
  if (!node || !node.isConnected) return null;
  const rect = node.getBoundingClientRect();
  if (!rect.width) return null;
  return { rect: { left: rect.left, top: rect.top, width: rect.width, height: rect.height }, fontSize: getComputedStyle(node).fontSize, copy: node.cloneNode(true) };
}

const running = new Set(); // { ghost, anim, to }

function release(run) {
  if (!running.delete(run)) return;
  try {
    run.anim?.cancel();
  } catch {}
  run.ghost.remove();
  // the real part shows again unless another move still holds it
  if (![...running].some((r) => r.to === run.to)) run.to.style.visibility = "";
}

// Stops every move at once: the copies go, the real parts show. Nothing may lie over the video, over the
// next screen, or stay hidden.
export function cancelSettle() {
  for (const run of [...running]) release(run);
}

if (typeof document !== "undefined") {
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) cancelSettle();
  });
}

// The player is on screen: a move must not start now (or it would pass over the video).
function playerShowing() {
  const host = document.querySelector(".player-frame-host");
  return Boolean(host && host.querySelector("iframe") && !host.hidden && !host.classList.contains("is-loading") && host.getBoundingClientRect().width > 0);
}

// pairs: [{ from: snapshot(), to: Element }]
export function settle(pairs) {
  cancelSettle();
  if (!motionOk() || typeof Element.prototype.animate !== "function" || document.hidden || playerShowing()) return Promise.resolve();
  const done = [];
  for (const { from, to } of pairs) {
    if (!from || !to || !to.isConnected) continue;
    const a = from.rect;
    const b = to.getBoundingClientRect();
    if (!a.width || !b.width) continue;
    const ghost = from.copy;
    ghost.removeAttribute("id");
    ghost.setAttribute("aria-hidden", "true");
    ghost.classList.add("ghost");
    Object.assign(ghost.style, { position: "fixed", left: `${a.left}px`, top: `${a.top}px`, width: `${a.width}px`, height: `${a.height}px`, margin: "0", zIndex: "50", pointerEvents: "none" });
    document.body.appendChild(ghost);
    to.style.visibility = "hidden";
    const run = { ghost, anim: null, to };
    running.add(run);
    try {
      run.anim = ghost.animate(
        [
          { left: `${a.left}px`, top: `${a.top}px`, width: `${a.width}px`, height: `${a.height}px`, fontSize: from.fontSize },
          { left: `${b.left}px`, top: `${b.top}px`, width: `${b.width}px`, height: `${b.height}px`, fontSize: getComputedStyle(to).fontSize },
        ],
        { duration: SETTLE_MS, easing: "cubic-bezier(.2,.7,.2,1)", fill: "forwards" },
      );
    } catch {
      release(run);
      continue;
    }
    done.push(run.anim.finished.catch(() => {}).then(() => release(run)));
  }
  return Promise.all(done).then(() => {});
}
