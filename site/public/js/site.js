// noobify.xyz: what moves on the page. Nothing here talks to any server; without it
// the page is whole, only still.
document.documentElement.classList.add("js");

const still = matchMedia("(prefers-reduced-motion: reduce)");

addEventListener("DOMContentLoaded", () => {
  // The top bar gets its line once the page has moved under it.
  const top = document.querySelector(".top");
  const edge = () => top.classList.toggle("scrolled", scrollY > 8);
  addEventListener("scroll", edge, { passive: true });
  edge();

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
            el.play().catch(() => {});
          } else {
            el.pause();
          }
        }
      }
    },
    { threshold: 0.25 },
  );
  document.querySelectorAll(".party-panel, video[data-autoplay]").forEach((el) => lively.observe(el));
  // Asked for no motion: the video waits to be played by hand.
  document.querySelectorAll("video[data-autoplay]").forEach((v) => {
    if (still.matches) v.controls = true;
  });

  // Themes: the buttons scroll to their window, and say which one is showing.
  const themes = document.querySelector("[data-themes]");
  if (themes) {
    const track = themes.querySelector(".theme-track");
    const buttons = [...themes.querySelectorAll("[data-to]")];
    const slides = [...track.children];
    const mark = (i) => buttons.forEach((b, k) => b.setAttribute("aria-pressed", String(k === i)));
    buttons.forEach((b) =>
      b.addEventListener("click", () => {
        const i = Number(b.dataset.to);
        track.scrollTo({ left: slides[i].offsetLeft - track.offsetLeft, behavior: still.matches ? "auto" : "smooth" });
        mark(i);
      }),
    );
    let pending = 0;
    track.addEventListener(
      "scroll",
      () => {
        cancelAnimationFrame(pending);
        pending = requestAnimationFrame(() => mark(Math.round(track.scrollLeft / track.clientWidth)));
      },
      { passive: true },
    );
    track.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      e.preventDefault();
      const now = Math.round(track.scrollLeft / track.clientWidth);
      const next = Math.max(0, Math.min(slides.length - 1, now + (e.key === "ArrowRight" ? 1 : -1)));
      buttons[next].click();
    });
  }
});
