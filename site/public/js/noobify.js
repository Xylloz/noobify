// noobify.xyz: what moves on its pages, and the theme switcher. Nothing here talks to
// any server; without it every page is whole, in Midnight, and only still. (The theme
// worn is set before the first paint by /js/theme.js.)
(() => {
  const root = document.documentElement;
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  // A phone's layout (see /css/mobile.css): the Stage drawn at the screen's full density.
  const narrow = matchMedia("(max-width: 767px)");
  const KEY = "noobify-theme";

  // ---- Themes: <html data-theme>, kept in this browser alone. --------------------------
  const names = { midnight: "Midnight", dusk: "Dusk", ember: "Ember", sakura: "Sakura", moss: "Moss", nord: "Nord", skyline: "Skyline" };
  const now = () => (names[root.dataset.theme] ? root.dataset.theme : "midnight");
  const listeners = [];
  function wear(id, keep = true) {
    if (!names[id]) return;
    root.dataset.theme = id;
    if (keep) {
      try {
        localStorage.setItem(KEY, id);
      } catch {
        /* storage turned off: worn for this visit only */
      }
    }
    sync();
    listeners.forEach((f) => f(id));
  }
  function sync() {
    const id = now();
    for (const b of document.querySelectorAll("[data-wear]")) b.setAttribute("aria-pressed", String(b.dataset.wear === id));
    for (const el of document.querySelectorAll("[data-theme-name]")) el.textContent = names[id];
    const bg = getComputedStyle(root).getPropertyValue("--bg").trim();
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta && bg) meta.setAttribute("content", bg);
    // The themes section's readout: this theme's colours, as the page paints them.
    for (const el of document.querySelectorAll("[data-token]")) el.textContent = getComputedStyle(root).getPropertyValue(`--${el.dataset.token}`).trim();
    // The app, as captured in this theme. Where it never was, a frame with a fallback
    // shows that theme's capture and says so; one without shows nothing.
    for (const frame of document.querySelectorAll("[data-theme-shot]")) {
      const own = frame.querySelector(`[data-shot="${id}"]`);
      const back = frame.dataset.fallback;
      const shot = own || (back && frame.querySelector(`[data-shot="${back}"]`));
      for (const f of frame.querySelectorAll("[data-shot]")) f.hidden = f !== shot;
      frame.hidden = !shot;
      const note = frame.querySelector("[data-shot-note]");
      if (note) {
        note.hidden = !!own || !shot;
        note.textContent = own || !shot ? "" : `This picture is in ${names[back]}. ${names[id]} is in the app pictures further down.`;
      }
    }
    const credit = document.querySelector("[data-theme-about]");
    if (credit) {
      const b = document.querySelector(`[data-wear="${id}"]`);
      credit.textContent = b ? b.dataset.about : "";
    }
  }

  function menus() {
    for (const b of document.querySelectorAll("[data-wear]")) {
      b.addEventListener("click", () => {
        wear(b.dataset.wear);
        const menu = b.closest("details.theme-menu");
        if (menu) {
          menu.open = false;
          menu.querySelector("summary").focus();
        }
      });
    }
    // The bar's menu closes on Escape, and on a click anywhere else.
    for (const menu of document.querySelectorAll("details.theme-menu")) {
      menu.addEventListener("keydown", (e) => {
        if (e.key === "Escape" && menu.open) {
          menu.open = false;
          menu.querySelector("summary").focus();
        }
        // Up and down move between the themes, as in a menu.
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          const items = [...menu.querySelectorAll("[data-wear]")];
          const at = items.indexOf(document.activeElement);
          if (!menu.open) return;
          e.preventDefault();
          const next = at < 0 ? 0 : (at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
          items[next].focus();
        }
      });
      menu.addEventListener("toggle", () => {
        if (menu.open) (menu.querySelector('[aria-pressed="true"]') || menu.querySelector("[data-wear]"))?.focus();
      });
      document.addEventListener("click", (e) => {
        if (menu.open && !menu.contains(e.target)) menu.open = false;
      });
    }
    // A phone's bar: the sections, in a menu that closes once one is picked, on Escape
    // and on a click anywhere else.
    for (const jump of document.querySelectorAll("details.jump")) {
      const shut = () => (jump.open = false);
      for (const a of jump.querySelectorAll("a")) a.addEventListener("click", shut);
      jump.addEventListener("keydown", (e) => {
        if (e.key === "Escape" && jump.open) {
          shut();
          jump.querySelector("summary").focus();
        }
      });
      document.addEventListener("click", (e) => {
        if (jump.open && !jump.contains(e.target)) shut();
      });
    }
    // Another tab picked one: this one follows.
    addEventListener("storage", (e) => {
      if (e.key === KEY && names[e.newValue]) wear(e.newValue, false);
    });
    sync();
  }

  // ---- The bar gets its glass once the page has moved under it. ----------------------
  function bar() {
    const el = document.getElementById("bar");
    if (!el) return;
    const edge = () => el.classList.toggle("scrolled", scrollY > 40);
    addEventListener("scroll", edge, { passive: true });
    edge();
  }

  // ---- Sections come in as they're reached. -------------------------------------------
  function reveals() {
    const all = document.querySelectorAll(".reveal");
    if (still.matches || !("IntersectionObserver" in window)) {
      all.forEach((el) => el.classList.add("seen"));
      return;
    }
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
    all.forEach((el) => io.observe(el));
  }

  // ---- The hero: the app's Stage visualiser (src/scenes.rs), played by the page. -------
  // A wall of light in rows, as a club's LED screen, low notes in the middle and high
  // ones at the edges, each column's peak held a moment above it, standing on a floor
  // that shines back a little of it; the wall flares on each kick. There is no music:
  // the page makes up a steady groove to move it. It plays only while it can be seen,
  // in a tab that is showing, and only when motion is welcome; otherwise the still
  // (the <svg> under it) is all there is.
  function stage() {
    const canvas = document.querySelector("canvas.stage");
    if (!canvas || !canvas.getContext) return;
    const ctx = canvas.getContext("2d");
    const BANDS = 24;
    const fine = new Float32Array(BANDS);
    const caps = new Float32Array(BANDS);
    const held = new Float32Array(BANDS);
    let colours = null;
    let frame = 0;
    let seen = true;
    let last = 0;
    let beat = 0;

    const rgb = (v) => {
      const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(v.trim());
      return m ? [1, 2, 3].map((i) => parseInt(m[i], 16)) : [128, 128, 128];
    };
    const read = () => {
      const css = getComputedStyle(root);
      colours = { a: rgb(css.getPropertyValue("--accent")), b: rgb(css.getPropertyValue("--accent-2")), bg: rgb(css.getPropertyValue("--bg")) };
    };
    const mixc = (p, q, t) => p.map((v, i) => Math.round(v + (q[i] - v) * t));
    const css = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;

    // A groove at 118 beats a minute: a kick on every beat, hats between, the rest of
    // the spectrum breathing on slow waves. The same moment always looks the same.
    function listen(t) {
      const period = 60 / 118;
      const into = (t % period) / period;
      const kick = Math.exp(-into * 9);
      const hat = Math.exp(-Math.abs(into - 0.5) * 18);
      beat = kick;
      for (let i = 0; i < BANDS; i++) {
        const x = i / (BANDS - 1);
        const body = 0.62 * Math.exp(-x * 2.2) + 0.12;
        const wave = 0.16 * Math.sin(t * (0.9 + x * 1.7) + i * 1.3) + 0.1 * Math.sin(t * (2.3 - x) + i * 0.7);
        const lift = kick * 0.34 * Math.exp(-x * 5) + hat * 0.22 * Math.exp(-(1 - x) * 3.5);
        const want = Math.max(0.04, Math.min(0.98, body + wave + lift));
        // Up at once, down slowly, as a meter falls back.
        fine[i] = want > fine[i] ? want : fine[i] + (want - fine[i]) * 0.12;
        if (fine[i] >= caps[i]) {
          caps[i] = fine[i];
          held[i] = 0.5;
        } else if ((held[i] -= 1 / 60) <= 0) {
          caps[i] = Math.max(fine[i], caps[i] - 0.012);
        }
      }
    }

    function draw() {
      const dpr = Math.min(devicePixelRatio || 1, narrow.matches ? 3 : 2);
      const w = Math.round(canvas.clientWidth * dpr);
      const h = Math.round(canvas.clientHeight * dpr);
      if (!w || !h) return;
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      if (!colours) read();
      ctx.clearRect(0, 0, w, h);
      const all = BANDS * 2;
      const gap = 3 * dpr;
      const width = (w - gap * (all - 1)) / all;
      const floor = Math.round(h * 0.88);
      const wall = h * 0.84;
      const ROW = 9 * dpr;
      const LINE = 3 * dpr;
      const bright = 0.72 + 0.28 * beat;
      const hot = mixc(colours.b, [255, 255, 255], 0.55);
      // Up the wall the light runs from the theme's accent into its second, white-hot.
      const shade = (up) => {
        up = Math.max(0, Math.min(1, up));
        const c = up < 0.45 ? colours.a : mixc(colours.a, hot, (up - 0.45) / 0.55);
        const a = (up < 0.45 ? 0.3 + 0.45 * (up / 0.45) : 0.75 + 0.2 * ((up - 0.45) / 0.55)) * bright;
        return css(c, a.toFixed(3));
      };
      const rows = Math.ceil(wall / ROW) + 1;
      const fills = Array.from({ length: rows }, (_, k) => shade((k * ROW + ROW / 2) / wall));
      const band = (n) => (n < BANDS ? BANDS - 1 - n : n - BANDS);
      for (let n = 0; n < all; n++) {
        const x = n * (width + gap);
        const lit = Math.max(2 * dpr, fine[band(n)] * wall);
        let y = floor;
        for (let k = 0; y > floor - lit; k++) {
          const top = Math.max(y - ROW + LINE, floor - lit);
          ctx.fillStyle = fills[k] || fills[rows - 1];
          ctx.fillRect(x, top, width, y - top);
          y -= ROW;
        }
        // The peak, held a moment above the light.
        ctx.fillStyle = css(hot, 0.9);
        ctx.fillRect(x, floor - caps[band(n)] * wall - 5 * dpr, width, 2 * dpr);
        // The floor shines back a little of it.
        const mirror = Math.min(h - floor - dpr, fine[band(n)] * (h - floor) * 1.6);
        const g = ctx.createLinearGradient(0, floor + dpr, 0, floor + dpr + mirror);
        g.addColorStop(0, css(colours.a, 0.3));
        g.addColorStop(1, css(colours.a, 0));
        ctx.fillStyle = g;
        ctx.fillRect(x, floor + dpr, width, mirror);
      }
    }

    function tick(at) {
      frame = 0;
      if (!seen || document.hidden || still.matches) return;
      // (About 60 steps a second whatever the screen's rate, so the groove keeps time.)
      if (at - last >= 15) {
        last = at;
        listen(at / 1000);
        draw();
      }
      frame = requestAnimationFrame(tick);
    }
    const play = () => {
      if (!frame && seen && !document.hidden && !still.matches) frame = requestAnimationFrame(tick);
    };
    const pause = () => {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
    };
    // Less motion asked for: the still alone, the canvas put away.
    const settle = () => {
      if (still.matches) {
        pause();
        canvas.classList.remove("on");
      } else {
        // (Its first frame drawn before it is shown, so the still never gives way to
        // an empty wall.)
        listen(performance.now() / 1000);
        draw();
        canvas.classList.add("on");
        play();
      }
    };

    if ("IntersectionObserver" in window) {
      new IntersectionObserver(([e]) => {
        seen = e.isIntersecting;
        seen ? play() : pause();
      }).observe(canvas);
    }
    document.addEventListener("visibilitychange", () => (document.hidden ? pause() : play()));
    still.addEventListener("change", settle);
    listeners.push(() => {
      read();
      if (!frame) draw();
    });
    addEventListener("resize", () => frame || draw(), { passive: true });
    for (let i = 0; i < BANDS; i++) fine[i] = caps[i] = 0.2;
    settle();
  }

  // ---- Copy: a command to the clipboard, said in the button for a moment. -----------------
  // (Without a clipboard to write to, the buttons stay hidden: the code is selectable.)
  function copies() {
    if (!navigator.clipboard) return root.classList.add("no-copy");
    for (const b of document.querySelectorAll("button.copy[data-copy]")) {
      const label = b.innerHTML;
      b.addEventListener("click", () =>
        navigator.clipboard.writeText(b.dataset.copy).then(
          () => {
            b.textContent = "Copied";
            setTimeout(() => (b.innerHTML = label), 1500);
          },
          () => {},
        ),
      );
    }
  }

  // ---- Rows that scroll sideways on a phone (/css/mobile.css), for a keyboard. ----------
  // A row with something in it that holds no stop for Tab (a picture, a tile with no
  // link, a chip, a command too long for the screen) is a stop itself, its arrow keys
  // scrolling it: a list or a command keeps what it is, a row of tiles or pictures is a
  // region named by its heading. Only on a phone, and only while it runs past the screen;
  // on a wider one nothing here is added, and what was is taken back.
  function rows() {
    const ROWS = ".hero .strip, .stack-pics, .cards, .trio, .checks, .swatches, .readout, .cmds code";
    const STOP = "a[href], button, input, select, textarea, summary";
    const shown = (e) => (e.checkVisibility ? e.checkVisibility() : e.offsetParent !== null);
    const reached = (e) => (e.matches(STOP) && shown(e)) || [...e.querySelectorAll(STOP)].some(shown);
    const all = [...document.querySelectorAll(ROWS)];
    const heading = (row) => row.closest("article, section")?.querySelector("h3, h2")?.textContent.trim().replace(/\s+/g, " ");
    function fit() {
      for (const row of all) {
        const over = narrow.matches && row.scrollWidth > row.clientWidth + 1;
        const stuck = over && (row.children.length ? [...row.children].some((c) => !reached(c)) : true);
        if (stuck && !row.dataset.kb) {
          const added = ["tabindex"];
          row.tabIndex = 0;
          if (row.tagName === "DIV") {
            row.setAttribute("role", "region");
            added.push("role");
          }
          if (row.tagName !== "CODE" && !row.hasAttribute("aria-label") && heading(row)) {
            row.setAttribute("aria-label", heading(row));
            added.push("aria-label");
          }
          row.dataset.kb = added.join(" ");
        } else if (!stuck && row.dataset.kb) {
          for (const a of row.dataset.kb.split(" ")) row.removeAttribute(a);
          delete row.dataset.kb;
        }
      }
    }
    let queued = 0;
    const soon = () => queued || (queued = requestAnimationFrame(() => ((queued = 0), fit())));
    narrow.addEventListener("change", soon);
    addEventListener("resize", soon, { passive: true });
    if (window.ResizeObserver) {
      const watch = new ResizeObserver(soon);
      for (const row of all) watch.observe(row);
    }
    addEventListener("load", soon);
    fit();
  }

  function start() {
    menus();
    bar();
    reveals();
    copies();
    rows();
    stage();
  }
  if (document.readyState === "loading") addEventListener("DOMContentLoaded", start);
  else start();
})();
