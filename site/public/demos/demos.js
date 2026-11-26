// noobify's site demos: small working pieces of the app, each a module in parts/ and
// a stylesheet beside this file. Put <div data-demo="visualiser|lyrics|party|dig|search">
// </div> anywhere ("viz" is the visualiser too) and load this file as a module, or
// any of the NAME.js beside it, as a module or a plain script: each just starts this.
// It mounts every [data-demo], or, if the page's <html> or <body> has data-demos="…",
// only the ones named there. What's inside the div is the page without script, and
// is replaced when the demo starts. Each demo loads as it comes near,
// moves only while it can be seen, and holds still for anyone who asks for less
// motion (they can still press play). Colours come from --demo-* custom properties
// (see the gallery, index.html here), so any page can paint them. Nothing here talks
// to any server but this one.

export const still = matchMedia("(prefers-reduced-motion: reduce)");
const here = new URL(".", import.meta.url);

// A colour the page asked for, as [r, g, b, a] (0-255), whatever its CSS syntax:
// painted once onto a pixel and read back.
const pixel = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
export function tone(el, name, fallback) {
  const value = getComputedStyle(el).getPropertyValue(name).trim() || fallback;
  pixel.clearRect(0, 0, 1, 1);
  pixel.fillStyle = fallback;
  pixel.fillStyle = value;
  pixel.fillRect(0, 0, 1, 1);
  return [...pixel.getImageData(0, 0, 1, 1).data];
}

// Calls `then` whenever the page's colours may have changed: a theme or look set on
// the root or body, or the system turning to day or night.
export function restyled(then) {
  const watch = new MutationObserver(then);
  for (const el of [document.documentElement, document.body]) {
    watch.observe(el, { attributes: true, attributeFilter: ["class", "style", "data-theme", "data-look", "data-palette"] });
  }
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", then);
}

// A frame loop that runs only while started; `frame` gets the seconds since the
// last frame (at most a tenth, so a stall doesn't jump) and the time.
export function frames(frame) {
  let id = 0;
  let last = 0;
  const step = (now) => {
    const dt = Math.min(0.1, (now - last) / 1000);
    last = now;
    frame(dt, now / 1000);
    id = requestAnimationFrame(step);
  };
  return {
    start() {
      if (id) return;
      last = performance.now();
      id = requestAnimationFrame(step);
    },
    stop() {
      cancelAnimationFrame(id);
      id = 0;
    },
    get running() {
      return id !== 0;
    },
  };
}

// An element, briefly: h("button.nd-x", { type: "button" }, "text", child…). Custom
// properties go in `vars` and are set through the style object, which the site's
// Content-Security-Policy allows where a style attribute is refused.
export function h(tag, attrs, ...kids) {
  const [name, ...classes] = tag.split(".");
  const el = document.createElement(name || "div");
  if (classes.length) el.className = classes.join(" ");
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k === "on") for (const [ev, fn] of Object.entries(v)) el.addEventListener(ev, fn);
    else if (k === "vars") for (const [p, value] of Object.entries(v)) el.style.setProperty(p, value);
    else if (v !== false && v != null) el.setAttribute(k, v === true ? "" : v);
  }
  el.append(...kids.flat(Infinity).filter((k) => k != null && k !== false));
  return el;
}

// Each demo's stylesheet, once, even if the page linked it itself.
function style(name) {
  const href = new URL(name + ".css", here).href;
  if ([...document.querySelectorAll('link[rel="stylesheet"]')].some((l) => l.href === href)) return;
  document.head.append(h("link", { rel: "stylesheet", href }));
}

const KNOWN = ["visualiser", "lyrics", "party", "dig", "search"];
const ALSO = { viz: "visualiser" };
// The demos the page asked for, if it names them.
const listed = () => {
  const list = document.documentElement.dataset.demos ?? document.body?.dataset.demos;
  return list == null ? null : list.split(/\s+/).filter(Boolean).map((n) => ALSO[n] || n);
};

// Mounted demos play while at least a little of them shows and the tab is in front.
const shown = new Map();
const watch = new IntersectionObserver((seen) => {
  for (const e of seen) {
    const demo = shown.get(e.target);
    if (!demo) continue;
    demo.visible = e.isIntersecting;
    demo.visible && !document.hidden ? demo.play() : demo.pause();
  }
});
document.addEventListener("visibilitychange", () => {
  for (const demo of shown.values()) document.hidden || !demo.visible ? demo.pause() : demo.play();
});

async function mount(el) {
  const name = ALSO[el.dataset.demo] || el.dataset.demo;
  if (!KNOWN.includes(name) || el.dataset.demoState) return;
  el.dataset.demoState = "loading";
  style(name);
  try {
    const { mount } = await import(new URL(`parts/${name}.js`, here).href);
    const demo = await mount(el);
    el.dataset.demoState = "ready";
    demo.visible = false;
    shown.set(el, demo);
    watch.observe(el);
  } catch (err) {
    // Whatever was there without script stays.
    el.dataset.demoState = "failed";
    console.warn("noobify demo", name, err);
  }
}

// They load a screen or so before they're reached, so they're whole when they are.
const near = new IntersectionObserver(
  (seen) => {
    for (const e of seen) {
      if (e.isIntersecting) {
        near.unobserve(e.target);
        mount(e.target);
      }
    }
  },
  { rootMargin: "100% 0px" },
);
function scan() {
  const wanted = listed();
  document.querySelectorAll("[data-demo]:not([data-demo-state])").forEach((el) => {
    if (!wanted || wanted.includes(ALSO[el.dataset.demo] || el.dataset.demo)) near.observe(el);
  });
}
document.readyState === "loading" ? addEventListener("DOMContentLoaded", scan) : scan();
