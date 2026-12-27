// Reactions that rise from the reaction buttons: fire, heart, note. They float over the page
// beside and above the bar, never over the video (YouTube's rules allow nothing over its player),
// and with reduced motion they only appear in place and fade.

import { el } from "./safe.js";
import { icon } from "./icons.js";
import { motionOk } from "./frame.js";

export const FLOAT_KINDS = Object.freeze({ fire: "fire", heart: "heart", notes: "note" });
// every reaction word the relay knows settles on one of the three
const WORD_TO_KIND = { fire: "fire", hundred: "fire", mindblown: "fire", heart: "heart", hands: "heart", wow: "heart", notes: "note", headphones: "note" };
export const kindOf = (word) => WORD_TO_KIND[word] || null;

const MAX_LIVE = 14;

export function createFloaters({ host = document.body } = {}) {
  const layer = el("div", { className: "floaters", "aria-hidden": "true" });
  host.appendChild(layer);
  let live = 0;

  // The free height above `anchor`: up to the bottom of the video, never past it.
  function room(anchor) {
    const a = anchor?.getBoundingClientRect?.();
    const v = document.querySelector(".player-stage")?.getBoundingClientRect?.();
    const top = a ? a.top : window.innerHeight - 100;
    const limit = v && v.bottom < top ? v.bottom + 8 : 0;
    return Math.max(48, Math.min(top - limit, 280));
  }

  function spawn(kind, anchor) {
    if (!FLOAT_KINDS[kind === "note" ? "notes" : kind] || live >= MAX_LIVE) return;
    const a = anchor?.getBoundingClientRect?.();
    const x = a ? a.left + a.width / 2 : window.innerWidth - 60;
    const y = a ? a.top : window.innerHeight - 100;
    const drift = Math.round((Math.random() - 0.5) * 36);
    const rise = room(anchor);
    const node = el("span", { className: `floater is-${kind}${motionOk() ? "" : " calm"}`, style: { left: `${Math.round(x)}px`, top: `${Math.round(y)}px`, "--rise": `${rise}px`, "--drift": `${drift}px` } }, icon(kind === "note" ? "note" : kind));
    layer.appendChild(node);
    live++;
    const gone = () => {
      if (node.isConnected) node.remove();
      live = Math.max(0, live - 1);
    };
    node.addEventListener("animationend", gone, { once: true });
    setTimeout(gone, 3200);
  }

  return {
    el: layer,
    // a batch from the room: { word: count }; anchor is the button the floaters rise from
    burst(batch, anchor) {
      if (!batch || typeof batch !== "object") return;
      let shown = 0;
      for (const [word, n] of Object.entries(batch)) {
        const kind = kindOf(word);
        if (!kind) continue;
        const count = Math.min(Number(n) || 0, 4);
        for (let i = 0; i < count && shown < 6; i++, shown++) setTimeout(() => spawn(kind, anchor), i * 140 + shown * 60);
      }
    },
    spawn,
    destroy() {
      layer.remove();
    },
  };
}
