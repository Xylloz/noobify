// The listening party demo: the app's party panel with its made-up friends (the
// site's pictures use the same ones), coming in one by one and adding songs to the
// shared queue, each song wearing the picture of whoever added it. You can knock,
// be let in by the host, and add a song too. Nothing is sent anywhere.
import { frames, h, still } from "../demos.js";

// Made-up people, in the colours of their pictures on the site (site/tools/showcase_party.py).
const PEOPLE = {
  maya: ["#f4a259", "#5b3758"],
  juno: ["#ff8a78", "#7a3cdc"],
  "rafa.wav": ["#46d2b4", "#184696"],
  kenji: ["#fac45a", "#e25c3c"],
  lou: ["#82aaff", "#28286e"],
  you: ["var(--nd-accent)", "var(--nd-accent-2)"],
};
const STATUS = { juno: "Listening", "rafa.wav": "Playing from SoundCloud", kenji: "Listening", lou: "Getting the song ready" };
// Real songs, as the site's pictures of the queue show them.
const SONGS = [
  ["Magnolia", "Playboi Carti", "juno"],
  ["Money Trees", "Kendrick Lamar", "rafa.wav"],
  ["EARFQUAKE", "Tyler, The Creator", "kenji"],
  ["Nights", "Frank Ocean", "lou"],
  ["Kill Bill", "SZA", "juno"],
  ["Bad Habit", "Steve Lacy", "you"],
  ["No Idea", "Don Toliver", "you"],
];
const crown = () => h("span.nd-pa-crown", { title: "Host", "aria-label": "host" }, "♛");
const face = (name) => h("span.nd-pa-face", { "aria-hidden": "true", vars: { "--f1": PEOPLE[name][0], "--f2": PEOPLE[name][1] } }, name[0].toUpperCase());

export function mount(el) {
  const people = h("ul.nd-pa-people", { "aria-label": "In the party" });
  const queue = h("ol.nd-pa-queue", { "aria-label": "Next up" });
  const count = h("span.nd-pa-count");
  const note = h("p.nd-pa-note", { "aria-live": "polite" });
  const join = h("button.nd-pa-join", { type: "button", on: { click: knock } });
  const bar = h("i");
  el.replaceChildren(
    h(
      "div.nd-party",
      { role: "group", "aria-label": "Listening party demo, with made-up friends" },
      h(
        "div.nd-pa-now",
        null,
        h("span.nd-pa-art", { "aria-hidden": "true" }),
        h("span.nd-pa-what", null, h("small", null, "Now playing, for everyone"), h("b", null, "See You Again"), h("span", null, "Tyler, The Creator")),
      ),
      h("div.nd-pa-time", { "aria-hidden": "true" }, bar),
      h(
        "div.nd-pa-cols",
        null,
        h("section", null, h("h4", null, "Party ", count), people),
        h("section", null, h("h4", null, "Next up"), queue),
      ),
      h("div.nd-pa-foot", null, join, note),
    ),
  );

  let inside = ["maya"];
  let added = [];
  let you = "out"; // out, knocking, in
  let t = 0;
  let song = 0.3;
  // Who and what were shown last, so only what's new comes in with a flourish.
  let shown = new Set();

  function draw() {
    const seen = shown;
    shown = new Set([...inside, ...added.map((s) => s[0])]);
    people.replaceChildren(
      ...inside.map((name) =>
        h(
          "li.nd-pa-person",
          { "data-new": !seen.has(name) && seen.size > 0 },
          face(name),
          h("span.nd-pa-who", null, h("b", null, name === "you" ? "you" : name, name === "maya" ? crown() : null), h("small", null, name === "maya" ? "Hosting" : STATUS[name] || "Listening")),
        ),
      ),
    );
    if (you === "knocking") people.append(h("li.nd-pa-person.nd-pa-asking", null, face("you"), h("span.nd-pa-who", null, h("b", null, "you"), h("small", null, "Asking to join…"))));
    queue.replaceChildren(
      ...added.map(([title, artist, by]) =>
        h("li.nd-pa-song", { "data-new": !seen.has(title) && seen.size > 0 }, h("span.nd-pa-cover", { "aria-hidden": "true" }, face(by)), h("span.nd-pa-who", null, h("b", null, title), h("small", null, `${artist} · added by ${by}`))),
      ),
    );
    if (!added.length) queue.append(h("li.nd-pa-empty", null, "Songs friends add come here."));
    count.textContent = `${inside.length} of 10`;
    join.textContent = you === "in" ? (nextYours() ? "Add a song" : "Leave the party") : you === "knocking" ? "Asking…" : "Ask to join";
    join.disabled = you === "knocking";
  }
  const nextYours = () => SONGS.find((s) => s[2] === "you" && !added.includes(s));

  function knock() {
    if (you === "out") {
      you = "knocking";
      note.textContent = "You knocked. maya decides who comes in.";
      draw();
      setTimeout(() => {
        you = "in";
        if (inside.length >= 10) inside.pop();
        inside = [...inside, "you"];
        note.textContent = "maya let you in. You hear what maya plays, in time, and can add songs.";
        draw();
      }, still.matches ? 300 : 1400);
    } else if (you === "in" && nextYours()) {
      added = [...added, nextYours()];
      note.textContent = "Added. It shows your picture in everyone's queue.";
      draw();
    } else if (you === "in") {
      you = "out";
      inside = inside.filter((n) => n !== "you");
      added = added.filter((s) => s[2] !== "you");
      note.textContent = "You left. The party carries on without you.";
      draw();
    }
  }

  // Until you knock, the friends come in one by one and fill the queue, over and over.
  const SCRIPT = [
    [1, () => (inside = [...inside, "juno"])],
    [2.2, () => added.push(SONGS[0])],
    [3.2, () => (inside = [...inside, "rafa.wav"])],
    [4.4, () => added.push(SONGS[1])],
    [5.4, () => (inside = [...inside, "kenji"])],
    [6.6, () => added.push(SONGS[2])],
    [7.6, () => (inside = [...inside, "lou"])],
    [8.8, () => added.push(SONGS[3])],
    [10, () => added.push(SONGS[4])],
  ];
  function playTo(to) {
    for (const [at, act] of SCRIPT) if (t < at && to >= at) act();
    t = to;
  }
  const loop = frames((dt) => {
    song = (song + dt / 60) % 1;
    bar.style.transform = `scaleX(${song})`;
    if (you !== "out") return;
    const before = inside.length + added.length;
    playTo(t + dt);
    if (t > 14) {
      t = 0;
      inside = ["maya"];
      added = [];
    }
    if (inside.length + added.length !== before || t === 0) draw();
  });
  // Without motion, it shows the party full, as it would be a little way in.
  if (still.matches) playTo(11);
  bar.style.transform = `scaleX(${song})`;
  note.textContent = "Made-up friends. Knock, and the host lets you in.";
  draw();
  return {
    play() {
      if (!still.matches) loop.start();
    },
    pause() {
      loop.stop();
    },
  };
}
