// The room, as the app draws it: a stage tile (title, facts, the video), a side tile with
// tabs, and the player bar. Rooms, House Radio and the duet all stand in this one frame.

import { el, clear, formatArtists, STARTER_SONGS } from "./safe.js";
import { createStageHost } from "./stagehost.js";
import { createFloaters } from "./floaters.js";
import {
  topTitle,
  $,
  setView,
  mountBar,
  topActions,
  createStage,
  createSide,
  createBar,
  createPopover,
  iconButton,
  bindViewport,
  cover,
} from "./frame.js";

// opts.tabs: [{ id, label, icon, panel }]
// opts.menu: nodes shown in the "more" menu (invite, mode, desktop, safety)
// opts.reactions: the reactions panel (createReactionsPanel): its three quick buttons sit in the bar, the rest open from the smile
// opts.relay: the relay's address (lyrics come from it)
// opts.onStarter: (track) => void, when someone taps one of the songs offered on an empty stage; canStart() says whether this person may put a song on
// opts.leave: the leave button (kept in the top bar)
// opts.skip: the vote-skip button (kept in the player bar)
// opts.picked: (now) => "Wren picked this", added after the artist under the video
// opts.quietHead: the title row is then only for screen readers
// opts.headTitle: text for the chip in the top bar (the room's name lives there, not in a title row)
export function createRoomFrame({ tabs, menu = [], reactions = null, leave = null, skip = null, extraTop = [], picked = null, headTitle = null, quietHead = false, relay = "", onStarter = null, canStart = () => true }) {
  setView("room");
  bindViewport();
  const app = $("live-app");
  clear(app);
  const stage = createStage();
  const side = createSide({ tabs });
  const bar = createBar();
  mountBar(bar);
  app.append(stage.el, side.el);

  // A wide window's bar is a deck: reactions, the sound pill in the middle and Vote to skip over the scrubber;
  // the stage views and the side panels are pills at the end. A phone keeps its buttons where they were.
  const deckL = el("div", { className: "deck-l" });
  const deckM = el("div", { className: "deck-m" });
  const deckR = el("div", { className: "deck-r" });
  let stageHost = null;
  const deckSync = el("span", { className: "deck-sync", "aria-hidden": "true" });
  deckM.appendChild(deckSync);
  const deck = el("div", { className: "deck" }, deckL, deckM, deckR);
  bar.seek.appendChild(deck);

  // the player's pieces: the video in the stage, the words and seek in the bar, volume at its end
  const mounts = {
    stage: stage.holder,
    tap: stage.underTap, // moved to the deck's middle on a wide window (see place below)
    status: stage.note,
    meta: bar.meta,
    progress: bar.seek,
    controls: bar.ctl,
  };

  // bar end: phone buttons for the side tabs, the smile, skip
  const popovers = [];
  for (const b of side.phoneBtns) bar.acts.appendChild(b);
  let reactBtn = null;
  const floaters = createFloaters();
  if (reactions) {
    bar.acts.appendChild(reactions.quickEl);
    reactBtn = iconButton("smile", "More reactions", () => {}, "react-open");
    bar.acts.appendChild(reactBtn);
    popovers.push(createPopover({ trigger: reactBtn, content: reactions.el, label: "Reactions", anchor: "bottom" }));
  }
  if (skip) bar.acts.appendChild(skip);

  // the bar's left zone (a wide window): a heart and an overflow menu beside the title. The menu's items hand over to the
  // buttons the page already has (the invite link, Report, Leave), so there is one of each.
  const findBtn = (re) => menu.flatMap((n) => [n, ...(n?.querySelectorAll ? n.querySelectorAll("button") : [])]).find((n) => n && n.tagName === "BUTTON" && re.test(n.textContent || n.getAttribute("aria-label") || ""));
  const heartBtn = iconButton("heart", "Love this song", () => reactions?.quickEl?.querySelector('[data-react="heart"]')?.click(), "now-heart");
  const overflowBtn = iconButton("more", "More", () => {}, "now-more");
  const overflowItems = el("div", { className: "menu-in" });
  for (const [label, re, fallback] of [["Copy link", /invite|copy/i, null], ["Report", /report/i, null], ["Leave room", null, leave]]) {
    const target = re ? findBtn(re) : fallback;
    if (!target) continue;
    overflowItems.appendChild(el("button", { type: "button", className: "qbtn", text: label, onClick: () => { popovers.find((p) => p.trigger === overflowBtn)?.close?.(); target.click(); } }));
  }
  const nowActs = el("div", { className: "now-acts" }, heartBtn);
  if (overflowItems.childElementCount) {
    nowActs.appendChild(overflowBtn);
    const pop = createPopover({ trigger: overflowBtn, content: overflowItems, label: "More", anchor: "bottom" });
    pop.trigger = overflowBtn;
    popovers.push(pop);
  }
  bar.now.appendChild(nowActs);

  // Side panel tabs live in the side panel on wide windows and as phone buttons in the bar on narrow windows
  // (no duplicate view/panel pills in the bottom bar on wide windows).
  const pillObs = null;
  const syncPills = () => {};

  // wide: reactions, the sound pill and skip go in the deck; narrow: back where a phone has them
  const wideQ = typeof matchMedia === "function" ? matchMedia("(min-width: 1100px)") : { matches: false };
  function place() {
    const wide = wideQ.matches;
    const quick = reactions?.quickEl;
    if (quick) (wide ? deckL : bar.acts).appendChild(quick);
    if (reactBtn) (wide ? deckL : bar.acts).appendChild(reactBtn);
    if (skip) (wide ? deckR : bar.acts).appendChild(skip);
    const tap = stage.underTap.querySelector(".tap-sound-pill") || deckM.querySelector(".tap-sound-pill") || bar.acts.querySelector(".tap-sound-pill");
    if (tap) (wide ? deckM : bar.acts).prepend(tap);
    deck.hidden = !wide;
  }
  wideQ.addEventListener?.("change", place);
  place();

  // top bar: leave and the menu
  let moreBtn = null;
  if (menu.length) {
    moreBtn = iconButton("more", "Room menu", () => {}, "more-open");
    popovers.push(createPopover({ trigger: moreBtn, content: el("div", { className: "menu-in" }, ...menu), label: "Room menu", anchor: "top" }));
  }
  topActions(...extraTop, leave, moreBtn);
  if (headTitle) {
    topTitle(el("span", { className: "chip-title", text: headTitle }));
    if (quietHead) stage.head.classList.add("quiet"); // the name is in the header chip; the title row stays for screen readers
  }

  return {
    stage,
    side,
    bar,
    mounts,
    floaters,
    reactBtn,
    moreBtn,
    // the safety dialogs open from the menu; the menu steps aside so it is not left behind them
    closeMenu() {
      for (const p of popovers) p.close?.();
    },
    // keeps the bar's cover and edge in step with what the player is showing
    watch(player) {
      stageHost = createStageHost({ stage, player, relay, starters: onStarter && canStart() ? STARTER_SONGS : [], onStarter: (t) => canStart() && onStarter?.(t) });
      // the sync state beside the sound pill (the scrubber's own readout stays for screen readers)
      if (player.syncReadoutEl && typeof MutationObserver === "function") {
        const mirror = () => (deckSync.textContent = player.syncReadoutEl.textContent || "");
        new MutationObserver(mirror).observe(player.syncReadoutEl, { childList: true, characterData: true, subtree: true });
        mirror();
      }
      const set = player.setNow.bind(player);
      player.setNow = (now) => {
        set(now);
        stageHost.update(now);
        place(); // the player has put the sound pill in its place; a wide window's deck takes it
        syncPills();
        const t = now?.track;
        stage.under.hidden = !t;
        if (t) {
          stage.underT.textContent = t.name || "";
          const by = picked ? picked(now) : "";
          stage.underS.textContent = [formatArtists(t.artists), by].filter(Boolean).join(" · ");
        }
        bar.setCover(now?.track || null);
        bar.setPlaying(Boolean(now?.track));
      };
      const ended = player.setEnded?.bind(player);
      if (ended) {
        player.setEnded = (...a) => {
          ended(...a);
          stageHost.update(null);
          stage.under.hidden = true;
          bar.setPlaying(false);
        };
      }
    },
    // update empty-stage starter songs when queue permissions change (e.g., host opens queue or promotes co-host)
    syncCanStart() {
      stageHost?.setStarters?.(onStarter && canStart() ? STARTER_SONGS : []);
    },
    // reactions arrive as a batch { word: n }: they rise from the reaction buttons, below the video
    react(batch) {
      const quick = reactions?.quickEl?.querySelector("button");
      const anchor = quick && quick.offsetParent ? quick : reactBtn;
      floaters.burst(batch, anchor);
    },
    destroy() {
      wideQ.removeEventListener?.("change", place);
      pillObs?.disconnect();
      for (const p of popovers) p.destroy();
      stageHost?.destroy();
      floaters.destroy();
      topActions();
    },
  };
}

export { cover };
