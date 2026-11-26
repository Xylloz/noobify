// The synced lyrics demo: a made-up song's words lit one by one as they're "sung", as
// noobify lights a song's when its lyrics are timed word by word. Pressing a line
// jumps to it, as in the app. There is no sound: the clock just runs.
import { frames, h, still } from "../demos.js";

// When each line starts (seconds), and its words. Written for this page.
const SONG = [
  [1.0, "Low sun on the window"],
  [4.2, "and the radio half asleep"],
  [7.6, "I kept the songs you gave me"],
  [10.9, "in a folder, safe and deep"],
  [14.4, "Play it back slow, play it back slow"],
  [18.0, "every word lights up as it goes"],
  [21.6, "Play it back slow, play it back slow"],
  [25.2, "and the night already knows"],
];
const LENGTH = 30;
const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export function mount(el) {
  // Each word's start and end: the line's time shared out by the words' lengths.
  const lines = SONG.map(([start, text], i) => {
    const end = (SONG[i + 1]?.[0] ?? LENGTH - 2) - 0.45;
    const words = text.split(" ");
    const weight = words.reduce((n, w) => n + w.length + 2, 0);
    let at = start;
    return {
      start,
      words: words.map((word) => {
        const from = at;
        at += ((end - start) * (word.length + 2)) / weight;
        return { word, from, to: at };
      }),
    };
  });

  const list = h("div.nd-ly-lines");
  const rows = lines.map((line, i) =>
    h(
      "button.nd-ly-line",
      { type: "button", "aria-label": `Jump to "${SONG[i][1]}", at ${clock(line.start)}`, on: { click: () => jump(line.start - 0.15, true), keydown: (e) => arrows(e, i) } },
      line.words.map((w, k) => [k ? " " : "", (w.el = h("span.nd-ly-word", null, w.word))]),
    ),
  );
  list.append(...rows);
  const toggle = h("button.nd-ly-play", { type: "button" });
  const seek = h("input.nd-ly-seek", { type: "range", min: 0, max: LENGTH, step: 0.1, value: 0, "aria-label": "Position in the song" });
  const now = h("span.nd-ly-time", { "aria-hidden": "true" });
  el.replaceChildren(
    h(
      "div.nd-lyrics",
      { role: "group", "aria-label": "Synced lyrics demo" },
      h(
        "div.nd-ly-head",
        null,
        h("div.nd-ly-art", { "aria-hidden": "true" }),
        h("div.nd-ly-song", null, h("b", null, "Low Sun"), h("span", null, "A made-up song, timed word by word")),
        toggle,
      ),
      list,
      h("div.nd-ly-bar", null, now, seek, h("span.nd-ly-time", { "aria-hidden": "true" }, clock(LENGTH))),
    ),
  );

  let t = 0;
  let wanted = !still.matches;
  let visible = false;
  let current = -2;

  function arrows(e, i) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    rows[Math.max(0, Math.min(rows.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))].focus({ preventScroll: true });
  }
  function jump(to, play) {
    t = Math.max(0, Math.min(LENGTH, to));
    if (play && !loop.running) {
      wanted = true;
      if (visible) loop.start();
    }
    show();
  }
  seek.addEventListener("input", () => jump(Number(seek.value), false));
  toggle.addEventListener("click", () => {
    wanted = !loop.running;
    wanted ? loop.start() : loop.stop();
    show();
  });

  // The lit line kept where the first line starts, at the box's top padding, which
  // the stylesheet sets (the box scrolls, never the page).
  function follow(i, smooth) {
    const row = rows[Math.max(0, i)];
    const lead = parseFloat(getComputedStyle(list).paddingTop) || 0;
    list.scrollTo({ top: row.offsetTop - lead, behavior: smooth && !still.matches ? "smooth" : "auto" });
  }
  function show() {
    let at = -1;
    lines.forEach((line, i) => {
      if (t >= line.start - 0.15) at = i;
    });
    if (at !== current) {
      rows.forEach((row, i) => {
        row.classList.toggle("is-now", i === at);
        row.classList.toggle("is-past", i < at);
        if (i !== at) for (const w of lines[i].words) w.el.style.setProperty("--p", i < at ? 1 : 0);
      });
      follow(at, current !== -2);
      current = at;
    }
    if (at >= 0) {
      for (const w of lines[at].words) {
        const p = Math.max(0, Math.min(1, (t - w.from) / (w.to - w.from)));
        w.el.style.setProperty("--p", p.toFixed(3));
      }
    }
    // Playing round, the words fade out at the song's end and in at its start, so the
    // jump back to the top is never seen.
    const fade = loop.running ? Math.max(0, Math.min(1, (LENGTH - t) / 0.8, t / 0.5)) : 1;
    list.style.opacity = fade.toFixed(3);
    seek.value = t.toFixed(1);
    seek.setAttribute("aria-valuetext", clock(t));
    now.textContent = clock(t);
    toggle.textContent = loop.running ? "Pause" : "Play";
    toggle.setAttribute("aria-label", loop.running ? "Pause the lyrics" : "Play the lyrics");
  }

  const loop = frames((dt) => {
    t += dt;
    if (t >= LENGTH) {
      // Round again, the box put back at its top at once (it's faded out by now).
      t = 0;
      current = -2;
    }
    show();
  });
  still.addEventListener("change", () => {
    wanted = !still.matches;
    wanted && visible ? loop.start() : loop.stop();
    show();
  });
  // Without motion it waits at its first line, lit.
  if (!wanted) t = lines[0].words.at(-1).to;
  requestAnimationFrame(show);
  return {
    play() {
      visible = true;
      if (wanted) loop.start();
      show();
    },
    pause() {
      visible = false;
      loop.stop();
      show();
    },
  };
}
