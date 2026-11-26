// noobify.xyz, design B: what moves on the page. Nothing here talks to any server
// but this site; without it the page is whole, only still. It runs in the head, so
// the sections that come in as they're reached are hidden from the first frame.
const root = document.documentElement;
root.classList.add("js");

const still = matchMedia("(prefers-reduced-motion: reduce)");

addEventListener("DOMContentLoaded", () => {
  // The bar gets its glass once the cover has moved under it.
  const bar = document.getElementById("bar");
  const edge = () => bar.classList.toggle("scrolled", scrollY > 40);
  addEventListener("scroll", edge, { passive: true });
  edge();

  // The city drifts slower than the page, while the cover is in view.
  const cover = document.querySelector(".cover");
  const sky = cover && cover.querySelector(".sky");
  if (sky) {
    let frame = 0;
    let shown = true;
    const drift = () => {
      frame = 0;
      if (still.matches || !shown) {
        sky.style.transform = "";
        return;
      }
      sky.style.transform = `translate3d(0, ${Math.round(scrollY * 0.28)}px, 0)`;
    };
    new IntersectionObserver(([e]) => {
      shown = e.isIntersecting;
    }).observe(cover);
    addEventListener("scroll", () => frame || (frame = requestAnimationFrame(drift)), { passive: true });
    still.addEventListener("change", drift);
    drift();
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
      { rootMargin: "0px 0px -8% 0px", threshold: 0.06 },
    );
    reveals.forEach((el) => io.observe(el));
  }

  // The visualiser's video plays only while it's in view; asked for no motion, it
  // waits to be played by hand.
  const videos = document.querySelectorAll("video[data-autoplay]");
  videos.forEach((v) => {
    if (still.matches) v.controls = true;
  });
  const lively = new IntersectionObserver(
    (seen) => {
      for (const e of seen) {
        if (e.isIntersecting && !still.matches) e.target.play().catch(() => {});
        else e.target.pause();
      }
    },
    { threshold: 0.25 },
  );
  videos.forEach((v) => lively.observe(v));
});
