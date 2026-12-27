// The one frame every live page wears: the desktop app's own, in the browser. A top bar,
// a stage tile (the song), a side tile with tabs (chat, queue, people) that folds to a
// rail on a computer and opens as a sheet on a phone, and the player bar at the bottom.
// The pages fill it in; nothing here talks to the relay.

import { el, clear, safeArtUrl, safeYtThumbUrl } from "./safe.js";
import { icon } from "./icons.js";

const SIDE_KEY = "noobify-live-side";
const phone = typeof matchMedia === "function" ? matchMedia("(max-width: 767px)") : { matches: false, addEventListener() {} };
const reduced = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : { matches: true };

export const isPhone = () => phone.matches;
export const motionOk = () => !reduced.matches;
export const $ = (id) => document.getElementById(id);

/* ---------- views: front (the website's door), list (a page of the app), room (the Theater) ---------- */

export function setView(view) {
  document.body.dataset.view = view;
  clear($("top-title"));
  clear($("top-actions"));
  closeSheet();
  const bar = $("live-bar");
  if (bar) {
    clear(bar);
    bar.hidden = true;
    bar.classList.remove("on");
  }
  const app = $("live-app");
  if (app) app.className = view === "room" ? "mid room" : view === "list" ? "mid list" : "front-main";
}

export function mountBar(bar) {
  const host = $("live-bar");
  clear(host);
  host.appendChild(bar.el);
  host.hidden = false;
}

export function topActions(...nodes) {
  const host = $("top-actions");
  clear(host);
  for (const n of nodes) if (n) host.appendChild(n);
}

export function topTitle(node) {
  const host = $("top-title");
  clear(host);
  if (node) host.appendChild(node);
}

/* ---------- small parts ---------- */

export function avatar(name, { size = "", on = false } = {}) {
  const letter = (String(name || "?").trim()[0] || "?").toUpperCase();
  return el("span", { className: `av${size ? ` ${size}` : ""}${on ? " on" : ""}`, "aria-hidden": "true", text: letter });
}

// A cover: the song's own art, or the video's thumbnail cut to a square without the
// letterbox bars YouTube puts on it; a quiet note when there is none.
export function cover(track, { label = "" } = {}) {
  const art = safeArtUrl(track?.art);
  const yt = !art && track?.yt_id ? safeYtThumbUrl(track.yt_id) : null;
  const root = el("span", { className: `cov${yt ? " yt" : ""}`, role: label ? "img" : null, "aria-label": label || null });
  const note = () => {
    clear(root);
    root.classList.remove("yt");
    root.appendChild(icon("note"));
  };
  if (art || yt) {
    const img = el("img", { src: art || yt, alt: "", loading: "lazy", decoding: "async", referrerpolicy: "no-referrer" });
    img.addEventListener("error", note);
    root.appendChild(img);
  } else {
    note();
  }
  return root;
}

export function quad(tracks) {
  const root = el("span", { className: "quad", "aria-hidden": "true" });
  for (const t of tracks.slice(0, 4)) root.appendChild(cover(t));
  return root;
}

export function iconButton(name, label, onClick, cls = "") {
  return el("button", { type: "button", className: `ibtn ${cls}`.trim(), "aria-label": label, onClick }, icon(name));
}

export function badge(text) {
  return el("span", { className: "badge", text: text === 0 ? "0" : String(text || ""), hidden: text === "" || text == null });
}

/* ---------- the side tile ---------- */

function readFold() {
  try {
    return localStorage.getItem(SIDE_KEY) === "folded";
  } catch {
    return false;
  }
}
function saveFold(folded) {
  try {
    localStorage.setItem(SIDE_KEY, folded ? "folded" : "open");
  } catch {}
}

export function closeSheet() {
  document.body.classList.remove("sheet-open");
}

// tabs: [{ id, label, icon, panel }]. Panels stay in the DOM; only the picked one shows.
export function createSide({ tabs, label = "Chat, queue and people" }) {
  const ids = tabs.map((t) => t.id);
  const tablist = el("div", { className: "tabs", role: "tablist", "aria-label": label });
  const body = el("div", { className: "side-body" });
  const rail = el("div", { className: "side-rail", role: "toolbar", "aria-label": label });
  const root = el("aside", { className: "tile side col", "aria-label": label });
  const parts = {};
  const phoneBtns = [];
  let picked = tabs[0].id;

  const fold = el("button", {
    type: "button",
    className: "ibtn sm fold-btn",
    "aria-label": "Fold side panel",
    "aria-expanded": "true",
    onClick: () => setFolded(true),
  }, icon("fold"));
  const grab = el("button", { type: "button", className: "grab", "aria-label": "Close", onClick: () => closeSheet() });
  const close = el("button", { type: "button", className: "ibtn sm sheet-close", "aria-label": "Close", onClick: () => closeSheet() }, icon("x"));

  for (const t of tabs) {
    const b = el("button", {
      type: "button",
      role: "tab",
      id: `tab-${t.id}`,
      "aria-controls": `panel-${t.id}`,
      "aria-selected": "false",
      tabindex: "-1",
      dataset: { tab: t.id },
      onClick: () => select(t.id),
      onKeydown: (ev) => {
        const i = ids.indexOf(picked);
        if (ev.key === "ArrowRight" || ev.key === "ArrowLeft") {
          ev.preventDefault();
          const next = ids[(i + (ev.key === "ArrowRight" ? 1 : -1) + ids.length) % ids.length];
          select(next);
          parts[next].tab.focus();
        }
      },
    });
    const bdg = badge("");
    b.append(el("span", { text: t.label }), bdg);
    const lockMark = icon("lock");
    lockMark.classList.add("lockmark");
    lockMark.setAttribute("hidden", "");
    b.appendChild(lockMark);
    const p = el("section", { className: "side-panel", role: "tabpanel", id: `panel-${t.id}`, "aria-labelledby": `tab-${t.id}`, hidden: true }, t.panel);
    const rb = el("button", {
      type: "button",
      className: "ibtn rail-btn",
      "aria-label": t.label,
      dataset: { tab: t.id },
      onClick: () => open(t.id),
    }, icon(t.icon || "chat"));
    const rbadge = badge("");
    rb.appendChild(rbadge);
    const pb = el("button", {
      type: "button",
      className: "ibtn phone-btn",
      "aria-label": t.label,
      dataset: { tab: t.id },
      onClick: () => open(t.id),
    }, icon(t.icon || "chat"));
    const pbadge = badge("");
    pb.appendChild(pbadge);
    phoneBtns.push(pb);
    tablist.appendChild(b);
    body.appendChild(p);
    rail.appendChild(rb);
    parts[t.id] = { tab: b, panel: p, badge: bdg, railBadge: rbadge, phoneBadge: pbadge, railBtn: rb, phoneBtn: pb, lock: lockMark, label: t.label };
  }
  const extra = el("span", { className: "tabs-x" });
  tablist.append(el("span", { className: "sp" }), extra, fold, close);
  root.append(grab, tablist, body, rail);

  function select(id) {
    if (!parts[id]) return;
    picked = id;
    for (const [k, p] of Object.entries(parts)) {
      const on = k === id;
      p.tab.setAttribute("aria-selected", String(on));
      p.tab.tabIndex = on ? 0 : -1;
      p.panel.hidden = !on;
    }
  }
  function setFolded(folded, { keep = true } = {}) {
    root.classList.toggle("is-folded", folded);
    fold.setAttribute("aria-expanded", String(!folded));
    if (keep) saveFold(folded);
  }
  // Opens the side tile on this tab: unfolds it on a computer, lifts the sheet on a phone.
  function open(id) {
    if (id) select(id);
    if (isPhone()) {
      document.body.classList.add("sheet-open");
    } else {
      setFolded(false);
    }
    const target = id ? parts[id].panel.querySelector("input:not([disabled]), button:not([disabled])") : null;
    if (target && !isPhone()) target.focus({ preventScroll: true });
  }
  select(picked);
  setFolded(readFold(), { keep: false });

  return {
    el: root,
    extra,
    phoneBtns,
    select,
    open,
    setFolded,
    get picked() {
      return picked;
    },
    isFolded: () => root.classList.contains("is-folded"),
    // The tab's count, and the same on the folded rail's button. Hidden when not known.
    badge(id, n) {
      const p = parts[id];
      if (!p) return;
      const text = n === null || n === undefined || n === "" ? "" : String(n);
      for (const b of [p.badge, p.railBadge, p.phoneBadge]) {
        b.textContent = text;
        b.hidden = text === "";
      }
      for (const b of [p.railBtn, p.phoneBtn]) b.setAttribute("aria-label", text ? `${p.label}, ${text}` : p.label);
    },
    lock(id, locked) {
      const p = parts[id];
      if (!p) return;
      p.lock.toggleAttribute("hidden", !locked);
      p.railBtn.dataset.locked = locked ? "1" : "0";
      p.tab.setAttribute("aria-label", locked ? `${p.label}, locked` : p.label);
    },
  };
}

/* ---------- the player bar ---------- */

export function createBar() {
  const coverSlot = el("span", { className: "cover-slot" }, cover(null));
  const meta = el("div", { className: "now-text" });
  const now = el("div", { className: "now" }, coverSlot, meta);
  const seek = el("div", { className: "mid2" });
  const ctl = el("div", { className: "ctl" });
  const acts = el("div", { className: "acts" });
  const end = el("div", { className: "end" }, ctl, acts);
  const root = el("div", { className: "bar-in" }, now, seek, end);
  return {
    el: root,
    now,
    coverSlot,
    meta,
    seek,
    ctl,
    acts,
    end,
    setCover(track) {
      clear(coverSlot);
      coverSlot.appendChild(cover(track));
    },
    setPlaying(on) {
      $("live-bar")?.classList.toggle("on", Boolean(on));
    },
  };
}

/* ---------- the stage tile ---------- */

export function createStage() {
  const titleEl = el("h1", { className: "room-title ell", text: "" });
  const roleMark = el("span", { className: "role-mark", hidden: true });
  const factsEl = el("div", { className: "room-facts" });
  const head = el("div", { className: "room-topbar" }, titleEl, roleMark, factsEl);
  // On single-row compact topbars (e.g. 320px), keep the room name visible and drop any chip whole if it cannot fit.
  let fittingFacts = false;
  const fitFacts = () => {
    if (fittingFacts || !head.isConnected) return;
    fittingFacts = true;
    try {
      const chips = [...factsEl.querySelectorAll(".fact-item")];
      for (const c of chips) c.hidden = false;
      if (chips.length === 0 || getComputedStyle(head).flexWrap !== "nowrap") return;
      const fits = () => {
        const tw = titleEl.getBoundingClientRect().width;
        return head.scrollWidth <= head.clientWidth + 1 && (tw >= 90 || !titleEl.textContent?.trim());
      };
      if (fits()) return;
      // Prefer keeping the short listener count or Offline status chip; drop long vibe/mode chips whole first.
      const order = chips
        .map((c, i) => ({ c, i, keep: /\blistening\b|^offline$|^connecting/i.test((c.textContent || "").trim()) }))
        .sort((a, b) => (a.keep !== b.keep ? (a.keep ? 1 : -1) : b.i - a.i));
      for (const item of order) {
        if (fits()) break;
        item.c.hidden = true;
      }
    } finally {
      fittingFacts = false;
    }
  };
  if (typeof ResizeObserver === "function") new ResizeObserver(fitFacts).observe(head);
  if (typeof MutationObserver === "function") new MutationObserver(fitFacts).observe(factsEl, { childList: true, characterData: true, subtree: true });
  const banner = el("div", { className: "banner-slot" });
  const strip = el("div", { className: "strip-slot" });
  // The 16:9 place of the song is stage.js's: it draws the empty state, the three views and the words around the
  // YouTube player, which it keeps visible and uncovered. `holder` keeps the player's pieces until stage.js takes them.
  const holder = el("div", { className: "stage-holder", hidden: true });
  const mount = el("div", { className: "stage-mount" }, holder);
  const vwrap = el("div", { className: "vwrap" }, mount);
  const note = el("div", { className: "stage-note" });
  // the song's title and artist under the video, and the three ways to see it
  const underT = el("p", { className: "under-t ell", text: "" });
  const underS = el("p", { className: "under-s ell", text: "" });
  const underTap = el("div", { className: "under-tap" });
  const under = el("div", { className: "under", hidden: true }, el("div", { className: "under-txt" }, underT, underS), underTap);
  // the Aurora lives in this tile only: never behind the top bar, the side tile, or a page with no stage
  const aurora = el("div", { className: "stage-aurora", "aria-hidden": "true" });
  const root = el("main", { className: "tile stage-t", id: "main" }, aurora, head, banner, strip, vwrap, under, note);
  import("../bgviz.js")
    .then((mod) => {
      if (aurora.isConnected) mod.startBackground?.("playing", { host: aurora });
    })
    .catch(() => {});
  return { el: root, titleEl, roleMark, factsEl, head, banner, strip, vwrap, mount, holder, note, under, underT, underS, underTap };
}

/* ---------- the phone: its keyboard and its sheet ---------- */

let viewportBound = false;
export function bindViewport() {
  if (viewportBound) return;
  viewportBound = true;
  const root = document.documentElement;
  let tallest = window.innerHeight;
  let lastWidth = window.innerWidth;
  const sync = () => {
    const vv = window.visualViewport;
    const h = vv ? vv.height : window.innerHeight;
    if (window.innerWidth !== lastWidth) {
      lastWidth = window.innerWidth;
      tallest = window.innerHeight;
    } else {
      tallest = Math.max(tallest, window.innerHeight);
    }
    // The shell is exactly as tall as what can be seen, so a keyboard never hides the message field.
    root.style.setProperty("--vvh", `${Math.round(h)}px`);
    const ae = document.activeElement;
    const typing = Boolean(
      ae &&
        (ae.tagName === "TEXTAREA" ||
          (ae.tagName === "INPUT" && !/^(button|submit|reset|checkbox|radio|range|color|file|hidden)$/i.test(ae.type || "text"))),
    );
    document.body.classList.toggle("kb", Boolean(isPhone() && typing && h < tallest - 120));
    // The sheet starts under the playing video (never over it); when no video is playing yet, stay below the turn/top bar with room to read chat.
    const frame = document.querySelector(".stage-frame");
    const isEmpty = frame?.dataset?.stageEmpty === "1";
    const video = isEmpty ? null : document.querySelector(".stage-player-slot") || frame || document.querySelector(".player-stage");
    const turnBar = document.querySelector(".turn");
    const topBar = document.querySelector("#live-top");
    const anchorEl = (turnBar && turnBar.getBoundingClientRect().height > 0 ? turnBar : null) || topBar;
    const minTop = anchorEl ? Math.ceil(anchorEl.getBoundingClientRect().bottom + 8) : 60;
    const sheetTop = isPhone()
      ? video
        ? Math.ceil(video.getBoundingClientRect().bottom + 8)
        : Math.max(minTop, Math.round(h * 0.28))
      : 0;
    root.style.setProperty("--sheet-top", `${sheetTop}px`);
  };
  window.addEventListener("resize", sync, { passive: true });
  window.visualViewport?.addEventListener("resize", sync, { passive: true });
  document.addEventListener("focusin", () => setTimeout(sync, 60));
  document.addEventListener("focusout", () => setTimeout(sync, 60));
  if (typeof ResizeObserver === "function") new ResizeObserver(sync).observe(document.body);
  if (typeof MutationObserver === "function") {
    new MutationObserver(() => requestAnimationFrame(sync)).observe(document.body, { attributes: true, attributeFilter: ["class"] });
  }
  setInterval(sync, 700);
  sync();
  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape" && document.body.classList.contains("sheet-open")) closeSheet();
  });
}


/* ---------- a small menu that opens under its button, closes on Escape or a click outside ---------- */

export function createPopover({ trigger, content, label, anchor = "top" }) {
  const root = el("div", { className: `menu pop-${anchor}`, role: "group", "aria-label": label || null, hidden: true }, content);
  document.body.appendChild(root);
  trigger.setAttribute("aria-expanded", "false");
  trigger.setAttribute("aria-haspopup", "true");
  const close = ({ focus = false } = {}) => {
    if (root.hidden) return;
    root.hidden = true;
    trigger.setAttribute("aria-expanded", "false");
    if (focus) trigger.focus();
  };
  const place = () => {
    const r = trigger.getBoundingClientRect();
    const w = root.offsetWidth || 220;
    root.style.left = `${Math.max(4, Math.min(window.innerWidth - w - 4, r.right - w))}px`;
    if (anchor === "top") {
      root.style.top = `${Math.round(r.bottom + 6)}px`;
      root.style.bottom = "auto";
    } else {
      root.style.bottom = `${Math.round(window.innerHeight - r.top + 6)}px`;
      root.style.top = "auto";
    }
  };
  const open = () => {
    root.hidden = false;
    trigger.setAttribute("aria-expanded", "true");
    place();
    root.querySelector("button:not([disabled]), select, input")?.focus();
  };
  trigger.addEventListener("click", (ev) => {
    ev.stopPropagation();
    if (root.hidden) open();
    else close({ focus: true });
  });
  const onDoc = (ev) => {
    if (!root.hidden && !root.contains(ev.target) && !trigger.contains(ev.target)) close();
  };
  document.addEventListener("click", onDoc);
  root.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      ev.stopPropagation();
      close({ focus: true });
    }
  });
  window.addEventListener("resize", () => !root.hidden && place(), { passive: true });
  return {
    el: root,
    open,
    close,
    destroy() {
      document.removeEventListener("click", onDoc);
      root.remove();
    },
  };
}

/* ---------- the profile button: your name lives behind a small button at the top right ---------- */

const NAME_KEY = "noobify-live-name";
export function getName(fallback = "") {
  try {
    return sessionStorage.getItem(NAME_KEY) || fallback;
  } catch {
    return fallback;
  }
}

// The one way to change the name: stores it (an empty name removes it) and tells every field showing it.
export function setName(value) {
  const v = String(value || "").trim().slice(0, 32);
  try {
    if (v) sessionStorage.setItem(NAME_KEY, v);
    else sessionStorage.removeItem(NAME_KEY);
  } catch {}
  window.dispatchEvent(new CustomEvent("live-name", { detail: v }));
}

export function initProfile() {
  if (document.querySelector(".profile-btn")) return;
  const anchor = document.querySelector(".theme-menu");
  if (!anchor) return;
  const ico = el("span", { className: "profile-ico", "aria-hidden": "true" }, icon("user"));
  const av = el("span", { className: "av", "aria-hidden": "true", hidden: true });
  const pn = el("span", { className: "pn" });
  const btn = el("button", { type: "button", className: "profile-btn" }, ico, av, pn);
  const input = el("input", { type: "text", id: "profile-name", maxlength: "32", placeholder: "Your name", autocomplete: "off", value: getName("") });
  const paint = () => {
    const n = getName("");
    const hasName = Boolean(n.trim());
    ico.hidden = hasName;
    av.hidden = !hasName;
    av.textContent = hasName ? n.trim()[0].toUpperCase() : "";
    pn.textContent = hasName ? n : "Choose a name";
    btn.classList.toggle("has-name", hasName);
    btn.setAttribute("aria-label", hasName ? `Your name: ${n}. Change it` : "Choose a name");
  };
  input.addEventListener("input", () => setName(input.value));
  // another field (the room's name box) changed it: this one follows
  window.addEventListener("live-name", () => {
    const n = getName("");
    if (input.value.trim() !== n) input.value = n;
    paint();
  });
  input.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      ev.preventDefault();
      pop.close({ focus: true });
    }
  });
  const content = el("div", { className: "menu-in" }, el("label", { for: "profile-name", className: "profile-l", text: "Your name" }), input, el("p", { className: "dim profile-n", text: "Shown to the people you listen with. Not saved after you close the tab." }));
  anchor.before(btn);
  const pop = createPopover({ trigger: btn, content, label: "Your name", anchor: "top" });
  paint();
}
