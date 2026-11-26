// noobify.xyz, design d: what moves on the page. Nothing here talks to any server
// but this site; without it the page is whole, only still. It runs in the head, so
// the sections that come in as they're reached are hidden from the first frame.
const root = document.documentElement;
root.classList.add("js");

const still = matchMedia("(prefers-reduced-motion: reduce)");

// The demos that can take a mount's place: each is /demos/NAME.js and .css, loaded
// when its mount comes near. Only the demos <html data-demos="..."> names are asked
// for, so one that isn't on the site yet costs no request and no error. A mount keeps
// its screenshot (.demo-fallback) until its demo has drawn something of its own.
const DEMOS = (root.dataset.demos || "").split(/\s+/).filter(Boolean);
const loaded = new Set();
function loadDemo(name) {
  if (loaded.has(name) || !DEMOS.includes(name)) return;
  loaded.add(name);
  const css = document.createElement("link");
  css.rel = "stylesheet";
  css.href = `/demos/${name}.css`;
  css.onerror = () => css.remove();
  document.head.append(css);
  import(`/demos/${name}.js`).catch(() => css.remove());
}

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
      { rootMargin: "0px 0px -6% 0px", threshold: 0.06 },
    );
    reveals.forEach((el) => io.observe(el));
  }

  // The visualiser's clip plays only while it's in view; asked for less motion, it
  // waits to be played by hand.
  const videos = document.querySelectorAll("video[data-autoplay]");
  if (still.matches) {
    videos.forEach((v) => (v.controls = true));
  } else if ("IntersectionObserver" in window) {
    const lively = new IntersectionObserver(
      (seen) => {
        for (const e of seen) {
          if (e.isIntersecting) e.target.play().catch(() => {});
          else e.target.pause();
        }
      },
      { threshold: 0.3 },
    );
    videos.forEach((v) => lively.observe(v));
  }

  // Themes: each swatch shows that theme's window, and says which one is showing.
  const themes = document.querySelector("[data-themes]");
  if (themes) {
    const buttons = [...themes.querySelectorAll("[data-shot]")];
    const img = themes.querySelector(".theme-frame img");
    const sources = [...themes.querySelectorAll(".theme-frame source")];
    const caption = themes.querySelector(".theme-frame figcaption");
    const sized = (name, ext) => `/img/${name}-640.${ext} 640w, /img/${name}-1024.${ext} 1024w`;
    const show = (b) => {
      const name = b.dataset.shot;
      buttons.forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
      img.classList.add("swapping");
      sources.forEach((s) => (s.srcset = sized(name, s.type === "image/avif" ? "avif" : "webp")));
      img.src = `/img/${name}-1024.png`;
      img.alt = `noobify in the ${b.textContent.trim()} theme.`;
      caption.textContent = b.dataset.cap;
    };
    img.addEventListener("load", () => img.classList.remove("swapping"));
    buttons.forEach((b) => b.addEventListener("click", () => show(b)));
  }

  // Demos load as their mount comes within a screen of the view.
  const mounts = [...document.querySelectorAll("[data-demo]")].filter((m) => DEMOS.includes(m.dataset.demo));
  for (const m of mounts) {
    const drawn = new MutationObserver(() => {
      if ([...m.children].some((c) => !c.classList.contains("demo-fallback"))) {
        m.classList.add("demo-live");
        drawn.disconnect();
      }
    });
    drawn.observe(m, { childList: true });
  }
  if (!mounts.length) return;
  if ("IntersectionObserver" in window) {
    const near = new IntersectionObserver(
      (seen) => {
        for (const e of seen) {
          if (e.isIntersecting) {
            loadDemo(e.target.dataset.demo);
            near.unobserve(e.target);
          }
        }
      },
      { rootMargin: "100% 0px" },
    );
    mounts.forEach((m) => near.observe(m));
  } else {
    mounts.forEach((m) => loadDemo(m.dataset.demo));
  }
});
