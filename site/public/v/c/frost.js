// noobify.xyz, design c: what moves on the page. Nothing here talks to any server but
// this one; without it the page is whole, only still. It runs in the head so the
// sections that come in as they're reached are hidden from the first frame.
document.documentElement.classList.add("js");

const still = matchMedia("(prefers-reduced-motion: reduce)");

addEventListener("DOMContentLoaded", () => {
  // The bar gets its line once the page has moved under it.
  const bar = document.querySelector(".bar");
  const edge = () => bar.classList.toggle("scrolled", scrollY > 8);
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
          if (!e.isIntersecting) continue;
          e.target.classList.add("seen");
          io.unobserve(e.target);
        }
      },
      { rootMargin: "0px 0px -6% 0px", threshold: 0.06 },
    );
    reveals.forEach((el) => io.observe(el));
  }

  // The visualiser's clip plays only while it's in view, and waits to be played by
  // hand for anyone who asked for less motion.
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

  // Interactive demos (site/public/demos), for those the page lists in data-demos:
  // each mount keeps its screenshot until its demo has drawn something of its own.
  const wanted = (document.body.dataset.demos || "").split(/\s+/).filter(Boolean);
  const mounts = [...document.querySelectorAll("[data-demo]")].filter((m) => wanted.includes(m.dataset.demo));
  const fetched = new Set();
  const load = (name) => {
    if (fetched.has(name)) return;
    fetched.add(name);
    const css = document.createElement("link");
    css.rel = "stylesheet";
    css.href = `/demos/${name}.css`;
    document.head.append(css);
    const js = document.createElement("script");
    js.src = `/demos/${name}.js`;
    document.head.append(js);
  };
  for (const m of mounts) {
    const drawn = new MutationObserver(() => {
      if ([...m.children].some((c) => !c.classList.contains("demo-fallback"))) {
        m.classList.add("demo-live");
        drawn.disconnect();
      }
    });
    drawn.observe(m, { childList: true });
  }
  if (mounts.length && "IntersectionObserver" in window) {
    const near = new IntersectionObserver(
      (seen) => {
        for (const e of seen) {
          if (!e.isIntersecting) continue;
          load(e.target.dataset.demo);
          near.unobserve(e.target);
        }
      },
      { rootMargin: "600px 0px" },
    );
    mounts.forEach((m) => near.observe(m));
  } else {
    mounts.forEach((m) => load(m.dataset.demo));
  }
});
