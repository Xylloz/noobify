// The site's clips: noobify itself, filmed (an offscreen run with --record, see
// src/record.rs), each over its poster, a still of the same run. A clip loads as it
// comes near and plays while it can be seen; for anyone who asks for less motion, and
// without script, the poster is all there is. On the site each is the dark take (its
// themes are all dark); the gallery shows both.
//
// <div class="clip clip-NAME" data-clip="NAME"><picture>…</picture><video muted loop
// playsinline preload="none"></video></div>, with /img/clips/NAME-dark|light.webm|mp4.
// On a phone it is NAME-dark|light-m instead: the same clip, the whole window, at a
// phone's lighter size, as are its poster's sources for (max-width: 599px). The video's file is
// chosen here before anything is fetched, so only the one wanted comes.
//
// A clip with data-src="/demos/NAME" (and data-v, its take) is one of the home page's
// demos instead: NAME.webm|mp4, NAME-m on a phone, one take whatever the page wears.
// The demos sit in tabs ([data-demos], see tabs() below): only the tab shown is ever
// near or seen, so only its film is fetched and played, and the pause button holds them all.
(() => {
  const root = document.documentElement;
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const day = matchMedia("(prefers-color-scheme: light)");
  const phone = matchMedia("(max-width: 599px)");
  // Under 768 px a clip marked data-phone plays its phone cut instead: NAME-p.mp4, a 4:3
  // crop on what a phone can read (site/tools/phone_crops.mjs), H.264 alone, so iOS
  // Safari decodes it in hardware; its poster's sources say (max-width: 767px).
  const narrow = matchMedia("(max-width: 767px)");
  // Every theme the site wears is dark (see /css/tokens.css), so its clips are the dark
  // takes; a clip can still keep to one with data-tone, as the gallery's do.
  const tone = () => "dark";

  // Which take the clips are: raised whenever they are refilmed (with the ?v= of the
  // posters in the pages), so a browser holding an older take asks for the new one.
  const TAKE = "8";

  const clips = [];

  // The clip's video in the colours wanted, from where it had got to.
  function load(c) {
    // (A clip can keep to one, data-tone="dark" or "light", as the gallery's do.)
    const cut = "phone" in c.el.dataset && narrow.matches;
    const m = cut ? "-p" : phone.matches ? "-m" : "";
    const want = c.el.dataset.src ? m : (c.el.dataset.tone || tone()) + m;
    if (c.tone === want) return;
    const at = c.tone !== null ? c.video.currentTime : 0;
    c.tone = want;
    const base = c.el.dataset.src ? c.el.dataset.src + want : `/img/clips/${c.name}-${want}`;
    const take = c.el.dataset.v || TAKE;
    c.video.replaceChildren(
      ...(cut
        ? [["mp4", "video/mp4"]]
        : [
            ["webm", "video/webm"],
            ["mp4", "video/mp4"],
          ]
      ).map(([ext, type]) => Object.assign(document.createElement("source"), { src: `${base}.${ext}?v=${take}`, type })),
    );
    c.video.load();
    if (at) c.video.addEventListener("loadedmetadata", () => (c.video.currentTime = at), { once: true });
  }

  // The poster's light sources go by the system's colours, unless the page was painted.
  // (A phone's light source is "(prefers-color-scheme: light) and (max-width: 599px)",
  // and a phone's dark one "(max-width: 599px)": that one is left as it is.)
  function poster(c) {
    const painted = root.dataset.theme;
    const light = "(prefers-color-scheme: light)";
    for (const s of c.el.querySelectorAll("picture source[data-day]")) {
      const said = s.dataset.day;
      if (!said.includes(light)) continue;
      s.media = !painted ? said : tone() === "light" ? said.replace(light, "all") : "not all";
    }
  }

  // Held: its tabs' pause button pressed. (Nothing new is fetched while held.)
  const held = (c) => c.group?.dataset.held === "1";

  function update(c) {
    poster(c);
    // (Nothing is fetched that won't be played, nor before its poster is in: the
    // page's first shot paints as a still first, its film coming after.)
    if (c.near && !still.matches && !held(c) && (!c.img || c.img.complete)) load(c);
    if (c.seen && !still.matches && !held(c) && !document.hidden && c.tone !== null) {
      c.video.play().catch(() => {});
    } else {
      c.video.pause();
      if (still.matches) c.el.classList.remove("live");
    }
  }

  function start() {
    for (const el of document.querySelectorAll("[data-clip]")) {
      const video = el.querySelector("video");
      if (!video) continue;
      // (`tone`: the file loaded, null until one is.)
      const c = { el, video, img: el.querySelector("img"), name: el.dataset.clip, group: el.closest("[data-demos]"), tone: null, near: false, seen: false };
      // (A poster that fails still lets its film come.)
      c.img?.addEventListener("load", () => update(c));
      c.img?.addEventListener("error", () => update(c));
      for (const s of el.querySelectorAll("picture source[media]")) s.dataset.day = s.media;
      // Shown once it moves, so the poster never gives way to a blank frame.
      video.addEventListener("playing", () => el.classList.add("live"));
      clips.push(c);
    }
    if (!clips.length) return;
    const byEl = new Map(clips.map((c) => [c.el, c]));
    if (!("IntersectionObserver" in window)) {
      clips.forEach((c) => ((c.near = c.seen = true), update(c)));
    } else {
      // Fetched a screen ahead; played only while some of it can be seen.
      const near = new IntersectionObserver(
        (seen) => {
          for (const e of seen) {
            const c = byEl.get(e.target);
            if (e.isIntersecting && !c.near) {
              c.near = true;
              update(c);
            }
          }
        },
        { rootMargin: "100% 0px" },
      );
      const view = new IntersectionObserver(
        (seen) => {
          for (const e of seen) {
            const c = byEl.get(e.target);
            c.seen = e.isIntersecting;
            if (c.seen) c.near = true;
            update(c);
          }
        },
        { threshold: 0.15 },
      );
      clips.forEach((c) => (near.observe(c.el), view.observe(c.el)));
    }
    const all = () => clips.forEach(update);
    for (const g of document.querySelectorAll("[data-demos]")) tabs(g, clips.filter((c) => c.group === g), all);
    // A tab or window out of sight plays nothing.
    document.addEventListener("visibilitychange", all);
    still.addEventListener("change", all);
    day.addEventListener("change", all);
    phone.addEventListener("change", all);
    narrow.addEventListener("change", all);
    new MutationObserver(all).observe(root, { attributes: true, attributeFilter: ["data-theme"] });
  }

  // The demos' tabs (WAI-ARIA's tabs, chosen as they are focused): the arrow keys, Home
  // and End move between them, each shows its panel and hides the others. A hidden panel
  // is never near nor seen, so its film is paused at once and fetched only once shown.
  // The pause button (shown only with script, and not to anyone asking for less motion)
  // holds every film in the group: the frame stays, nothing plays or loads until pressed again.
  function tabs(group, mine, all) {
    const list = [...group.querySelectorAll('[role="tab"]')];
    const panel = (t) => document.getElementById(t.getAttribute("aria-controls"));
    const pick = (t, focus) => {
      for (const o of list) {
        const on = o === t;
        o.setAttribute("aria-selected", String(on));
        o.tabIndex = on ? 0 : -1;
        panel(o).hidden = !on;
      }
      for (const c of mine) {
        if (c.el.closest('[role="tabpanel"]').hidden) {
          c.seen = false;
          update(c);
        }
      }
      if (focus) t.focus();
    };
    for (const t of list) {
      t.addEventListener("click", () => pick(t, false));
      t.addEventListener("keydown", (e) => {
        const i = list.indexOf(t);
        const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: list.length - 1 }[e.key];
        if (to === undefined) return;
        e.preventDefault();
        pick(list[(to + list.length) % list.length], true);
      });
    }
    const pause = group.querySelector(".demo-pause");
    if (pause) {
      pause.hidden = false;
      pause.setAttribute("aria-pressed", "false");
      pause.addEventListener("click", () => {
        const hold = group.dataset.held !== "1";
        group.dataset.held = hold ? "1" : "";
        pause.setAttribute("aria-pressed", String(hold));
        all();
      });
    }
  }

  if (document.readyState === "loading") addEventListener("DOMContentLoaded", start);
  else start();
})();
