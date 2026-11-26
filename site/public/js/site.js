// noobify.xyz: what moves on the page. Nothing here talks to any server; without it
// the page is whole, only still. It runs in the head, before the page is drawn, so
// the look and a theme picked last time are there from the first frame.
const root = document.documentElement;
root.classList.add("js");

const still = matchMedia("(prefers-reduced-motion: reduce)");

// What this browser remembers for the page, if it lets us (a private window may not).
const kept = {
  get(key) {
    try {
      return localStorage.getItem(key);
    } catch {
      return null;
    }
  },
  set(key, value) {
    try {
      if (value) localStorage.setItem(key, value);
      else localStorage.removeItem(key);
    } catch {}
  },
};

// The look on trial (see site.css): ?look=a|b|c, kept for the other pages; a by default.
const LOOKS = { a: "ember", b: "skyline", c: "clear" };
const asked = new URLSearchParams(location.search).get("look");
if (asked in LOOKS) kept.set("noobify-look", asked === "a" ? "" : asked);
const look = LOOKS[kept.get("noobify-look")] ? kept.get("noobify-look") : "a";
root.dataset.look = look;

// The app's themes the page can be painted in; none is the look's own colours.
const THEMES = ["dark", "midnight", "light", "ember", "skyline", "clear"];
function paint(theme) {
  if (THEMES.includes(theme)) root.dataset.theme = theme;
  else delete root.dataset.theme;
  // The browser's own bar follows the page's ground.
  const bg = getComputedStyle(root).getPropertyValue("--bg").trim();
  document.querySelectorAll('meta[name="theme-color"]').forEach((m) => {
    if (!m.dataset.was) m.dataset.was = m.content;
    m.content = root.dataset.theme || look !== "a" ? bg : m.dataset.was;
  });
}
let chosen = kept.get("noobify-theme");
paint(chosen);

addEventListener("DOMContentLoaded", () => {
  paint(chosen);
  // The first screen shows the app in the theme the look comes from.
  if (look !== "a") {
    document.querySelectorAll("[data-hero]").forEach((el) => {
      for (const attr of ["src", "srcset"]) {
        if (el.hasAttribute(attr)) el.setAttribute(attr, el.getAttribute(attr).replaceAll("hero-ember", "hero-" + LOOKS[look]));
      }
      if (el.alt) el.alt = el.alt.replace("Ember theme", LOOKS[look] === "skyline" ? "Skyline theme" : "Clear theme");
    });
  }

  // The top bar gets its line once the page has moved under it.
  const top = document.querySelector(".top");
  const edge = () => top.classList.toggle("scrolled", scrollY > 8);
  addEventListener("scroll", edge, { passive: true });
  edge();

  // Menu, on a narrow screen: opens the sections under the bar, and closes when one
  // is picked, on Escape, on a click elsewhere, or once the screen is wide enough to
  // show them in the bar.
  const menu = top.querySelector(".menu-btn");
  const nav = top.querySelector(".nav");
  if (menu && nav) {
    const open = (yes) => {
      top.classList.toggle("open", yes);
      menu.setAttribute("aria-expanded", String(yes));
    };
    menu.addEventListener("click", () => open(!top.classList.contains("open")));
    nav.addEventListener("click", (e) => e.target.closest("a") && open(false));
    addEventListener("keydown", (e) => {
      if (e.key === "Escape" && top.classList.contains("open")) {
        open(false);
        menu.focus();
      }
    });
    addEventListener("click", (e) => top.contains(e.target) || open(false));
    matchMedia("(min-width: 900px)").addEventListener("change", () => open(false));
  }

  // Sections come in as they're reached.
  const reveals = document.querySelectorAll(".reveal");
  if (still.matches || !("IntersectionObserver" in window)) {
    reveals.forEach((el) => el.classList.add("seen"));
  } else {
    const io = new IntersectionObserver(
      (seen) => {
        for (const e of seen) {
          if (e.isIntersecting) {
            e.target.classList.add("seen");
            io.unobserve(e.target);
          }
        }
      },
      { rootMargin: "0px 0px -8% 0px", threshold: 0.08 },
    );
    reveals.forEach((el) => io.observe(el));
  }

  // While in view: the party's friends come in one by one, and the visualiser plays.
  const lively = new IntersectionObserver(
    (seen) => {
      for (const e of seen) {
        const el = e.target;
        if (el.matches(".party-panel")) {
          el.classList.toggle("playing", e.isIntersecting && !still.matches);
        } else if (el.matches("video")) {
          if (e.isIntersecting && !still.matches) {
            el.play().catch(() => (el.controls = true));
          } else {
            el.pause();
          }
        }
      }
    },
    { threshold: 0.25 },
  );
  document.querySelectorAll(".party-panel, video[data-autoplay]").forEach((el) => lively.observe(el));
  // The video plays itself without controls in the way, unless motion is unwelcome
  // or the browser won't let it: then it keeps the controls it has without script,
  // and waits to be played by hand.
  document.querySelectorAll("video[data-autoplay]").forEach((v) => (v.controls = still.matches));

  // Themes: the buttons scroll to their window, say which one is showing, and paint
  // the page in it (Desktop gives the page back its own colours). Pointing at one
  // tries it on; the one picked, by button or by scrolling to it, is remembered.
  const themes = document.querySelector("[data-themes]");
  if (themes) {
    const track = themes.querySelector(".theme-track");
    const buttons = [...themes.querySelectorAll("[data-to]")];
    const slides = [...track.children];
    const mark = (i) => buttons.forEach((b, k) => b.setAttribute("aria-pressed", String(k === i)));
    const choose = (i) => {
      chosen = buttons[i].dataset.theme;
      paint(chosen);
      kept.set("noobify-theme", THEMES.includes(chosen) ? chosen : "");
    };
    // The window nearest the track's left edge. (Each is as wide as the track, but
    // the gap between them adds up, so the scroll over the width drifts off a whole
    // number further along.)
    const from = (i) => slides[i].offsetLeft - slides[0].offsetLeft;
    const nearest = () => {
      let best = 0;
      slides.forEach((_, i) => {
        if (Math.abs(from(i) - track.scrollLeft) < Math.abs(from(best) - track.scrollLeft)) best = i;
      });
      return best;
    };
    const show = (i, smooth) => track.scrollTo({ left: from(i), behavior: smooth && !still.matches ? "smooth" : "auto" });
    // Clicking scrolls past the windows between; only where it stops counts.
    let going = -1;
    buttons.forEach((b, i) => {
      b.addEventListener("click", () => {
        going = i;
        show(i, true);
        mark(i);
        choose(i);
      });
      b.addEventListener("pointerenter", (e) => {
        if (e.pointerType === "mouse") paint(b.dataset.theme);
      });
    });
    themes.querySelector(".theme-tabs").addEventListener("pointerleave", () => paint(chosen));
    const start = buttons.findIndex((b) => b.dataset.theme === chosen);
    if (start > 0) {
      show(start, false);
      mark(start);
    }
    let pending = 0;
    let settle = 0;
    track.addEventListener(
      "scroll",
      () => {
        cancelAnimationFrame(pending);
        pending = requestAnimationFrame(() => {
          const now = nearest();
          if (going < 0) mark(now);
          clearTimeout(settle);
          settle = setTimeout(() => {
            if (going < 0 && buttons[now].dataset.theme !== chosen) choose(now);
            going = -1;
          }, 160);
        });
      },
      { passive: true },
    );
    track.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      e.preventDefault();
      const now = nearest();
      const next = Math.max(0, Math.min(slides.length - 1, now + (e.key === "ArrowRight" ? 1 : -1)));
      buttons[next].click();
    });
  }
});
