// noobify.xyz, design a: what moves on the page. Nothing here talks to any server;
// without it the page is whole, only still. It runs in the head so the page knows
// from its first frame that things will come in as they're reached.
const root = document.documentElement;
root.classList.add("js");
const still = matchMedia("(prefers-reduced-motion: reduce)");
const wide = matchMedia("(min-width: 980px)");

addEventListener("DOMContentLoaded", () => {
  // The top bar darkens once the page has moved under it, and the hero's screen
  // tilts up flat as it's scrolled to (--p goes 0 to 1).
  const hero = document.querySelector("[data-hero]");
  let queued = false;
  const onScroll = () => {
    queued = false;
    root.classList.toggle("scrolled", scrollY > 8);
    if (hero && !still.matches) {
      const p = Math.min(1, Math.max(0, scrollY / (innerHeight * 0.55)));
      hero.style.setProperty("--p", p.toFixed(3));
    }
  };
  addEventListener(
    "scroll",
    () => {
      if (!queued) {
        queued = true;
        requestAnimationFrame(onScroll);
      }
    },
    { passive: true },
  );
  onScroll();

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

  // The lineup reel: the arrows move it a card at a time, and grey out at its ends.
  const reel = document.querySelector(".reel");
  if (reel) {
    const arrows = document.querySelectorAll("[data-reel]");
    const step = () => (reel.querySelector(".card")?.getBoundingClientRect().width || 300) + 16;
    arrows.forEach((b) =>
      b.addEventListener("click", () => {
        reel.scrollBy({ left: Number(b.dataset.reel) * step(), behavior: still.matches ? "auto" : "smooth" });
      }),
    );
    const ends = () => {
      const max = reel.scrollWidth - reel.clientWidth - 2;
      arrows[0].disabled = reel.scrollLeft <= 2;
      arrows[1].disabled = reel.scrollLeft >= max;
    };
    reel.addEventListener("scroll", ends, { passive: true });
    addEventListener("resize", ends);
    ends();
  }

  // The show: whichever act's caption is mid-screen lights, and its scene is the
  // one on the screen beside it. The visualiser plays only while it's showing.
  const acts = [...document.querySelectorAll("[data-act]")];
  const shots = [...document.querySelectorAll("[data-shot]")];
  const videos = [...document.querySelectorAll("video[data-autoplay]")];
  const playIf = (video, on) => {
    if (on && !still.matches) video.play().catch(() => {});
    else video.pause();
  };
  let current = -1;
  const showAct = (i) => {
    if (i === current) return;
    current = i;
    acts.forEach((a, k) => a.classList.toggle("on", k === i));
    shots.forEach((s, k) => s.classList.toggle("on", k === i));
    if (wide.matches) videos.forEach((v) => playIf(v, v.closest("[data-shot]")?.classList.contains("on")));
  };
  if (acts.length) {
    showAct(0);
    const actIo = new IntersectionObserver(
      (seen) => {
        for (const e of seen) if (e.isIntersecting) showAct(acts.indexOf(e.target));
      },
      { rootMargin: "-45% 0px -45% 0px" },
    );
    acts.forEach((a) => actIo.observe(a));
  }
  // On narrow screens each scene sits under its caption, so a video plays while seen.
  const seenVideo = new IntersectionObserver(
    (seen) => {
      for (const e of seen) {
        const shown = wide.matches ? e.target.closest("[data-shot]")?.classList.contains("on") : true;
        playIf(e.target, e.isIntersecting && shown);
      }
    },
    { threshold: 0.3 },
  );
  videos.forEach((v) => {
    if (still.matches) v.controls = true;
    seenVideo.observe(v);
  });

  // The big numbers count down to how little there is as they come in.
  const counts = document.querySelectorAll("[data-count]");
  if (!still.matches && "IntersectionObserver" in window) {
    const countIo = new IntersectionObserver(
      (seen) => {
        for (const e of seen) {
          if (!e.isIntersecting) continue;
          countIo.unobserve(e.target);
          const el = e.target;
          const to = Number(el.dataset.count);
          const from = to + 99;
          const start = performance.now();
          const tick = (now) => {
            const t = Math.min(1, (now - start) / 1400);
            const eased = 1 - Math.pow(1 - t, 3);
            el.textContent = String(Math.round(from + (to - from) * eased));
            if (t < 1) requestAnimationFrame(tick);
          };
          requestAnimationFrame(tick);
        }
      },
      { threshold: 0.6 },
    );
    counts.forEach((el) => countIo.observe(el));
  }

  // The lighting rig: each switch puts its theme on the screen and tints the light.
  const rig = document.querySelector("[data-rig]");
  const screen = document.querySelector("[data-rig-screen]");
  if (rig && screen) {
    const buttons = [...rig.querySelectorAll("[data-shot-to]")];
    const frames = [...screen.children];
    const pick = (i) => {
      buttons.forEach((b, k) => b.setAttribute("aria-pressed", String(k === i)));
      frames.forEach((f, k) => f.classList.toggle("on", k === i));
      screen.dataset.on = String(i);
    };
    buttons.forEach((b, i) => b.addEventListener("click", () => pick(i)));
    rig.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      const now = buttons.indexOf(document.activeElement);
      if (now < 0) return;
      e.preventDefault();
      const next = (now + (e.key === "ArrowRight" ? 1 : buttons.length - 1)) % buttons.length;
      buttons[next].focus();
      pick(next);
    });
  }
});
