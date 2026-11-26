// The listening party demo: the app's party panel with its made-up friends (the
// site's pictures use the same ones), coming in one by one and adding songs to the
// shared queue, each song wearing the picture of whoever added it. The next song
// starts for everyone together; then the friends drift off, and the room closes when
// the last one leaves, as a party's room does. You can knock, be let in by the host,
// and add a song too. Nothing is sent anywhere.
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
const FIRST = ["See You Again", "Tyler, The Creator"];
const SONGS = [
  ["Magnolia", "Playboi Carti", "juno"],
  ["Money Trees", "Kendrick Lamar", "rafa.wav"],
  ["EARFQUAKE", "Tyler, The Creator", "kenji"],
  ["Nights", "Frank Ocean", "lou"],
  ["Kill Bill", "SZA", "juno"],
  ["Bad Habit", "Steve Lacy", "you"],
  ["No Idea", "Don Toliver", "you"],
];
// Rows kept for the people and the songs, filled as they come and shown as free
// seats and free slots until then, so the panel never jumps and never gapes.
const SEATS = 5;
const SLOTS = 5;
const crown = () => h("span.nd-pa-crown", { title: "Host", "aria-label": "host" }, "♛");
const face = (name) => h("span.nd-pa-face", { "aria-hidden": "true", vars: { "--f1": PEOPLE[name][0], "--f2": PEOPLE[name][1] } }, name[0].toUpperCase());

export function mount(el) {
  const people = h("ul.nd-pa-people", { "aria-label": "In the party" });
  const queue = h("ol.nd-pa-queue", { "aria-label": "Next up" });
  const count = h("span.nd-pa-count");
  const note = h("p.nd-pa-note");
  const join = h("button.nd-pa-join", { type: "button", on: { click: knock } });
  const bar = h("i");
  const nowTitle = h("b");
  const nowArtist = h("span");
  const now = h("div.nd-pa-now", null, h("span.nd-pa-art", { "aria-hidden": "true" }), h("span.nd-pa-what", null, h("small", null, "Now playing, for everyone"), nowTitle, nowArtist));
  el.replaceChildren(
    h(
      "div.nd-party",
      { role: "group", "aria-label": "Listening party demo, with made-up friends" },
      now,
      h("div.nd-pa-time", { "aria-hidden": "true" }, bar),
      h("div.nd-pa-cols", null, h("section", null, h("h4", null, "Party ", count), people), h("section", null, h("h4", null, "Next up"), queue)),
      h("div.nd-pa-foot", null, join, note),
    ),
  );

  let inside = ["maya"];
  let added = [];
  let playing = FIRST;
  let you = "out"; // out, knocking, in
  let t = 0;
  let song = 0.3;
  // Who and what were shown last, so only what's new comes in with a flourish.
  let shown = new Set();

  function draw() {
    const seen = shown;
    shown = new Set([...inside, ...added.map((s) => s[0]), playing[0]]);
    const rows = inside.map((name) =>
      h(
        "li.nd-pa-person",
        { "data-new": !seen.has(name) && seen.size > 0 },
        face(name),
        h("span.nd-pa-who", null, h("b", null, name, name === "maya" ? crown() : null), h("small", null, name === "maya" ? "Hosting" : STATUS[name] || "Listening")),
      ),
    );
    if (you === "knocking") rows.push(h("li.nd-pa-person.nd-pa-asking", { "data-new": true }, face("you"), h("span.nd-pa-who", null, h("b", null, "you"), h("small", null, "Asking to join…"))));
    if (!inside.length) rows.push(h("li.nd-pa-closed", null, "The last one left, so the room closed. Nothing of it is kept."));
    while (rows.length < SEATS) rows.push(h("li.nd-pa-free", { "aria-hidden": "true" }, h("span.nd-pa-face"), h("span", null, inside.length ? "Free seat" : "")));
    people.replaceChildren(...rows);

    const songs = added.slice(0, SLOTS).map(([title, artist, by]) =>
      h("li.nd-pa-song", { "data-new": !seen.has(title) && seen.size > 0 }, h("span.nd-pa-cover", { "aria-hidden": "true" }, face(by)), h("span.nd-pa-who", null, h("b", null, title), h("small", null, `${artist} · added by ${by}`))),
    );
    for (let i = songs.length; i < SLOTS; i++) songs.push(h("li.nd-pa-free", { "aria-hidden": i > songs.length }, h("span.nd-pa-cover"), h("span", null, i === added.length && inside.length ? "Songs friends add come here" : "")));
    queue.replaceChildren(...songs);

    nowTitle.textContent = playing[0];
    nowArtist.textContent = playing[1];
    if (!seen.has(playing[0]) && seen.size > 0) now.animate?.([{ opacity: 0.2, transform: "translateY(6px)" }, { opacity: 1, transform: "none" }], { duration: 420, easing: "cubic-bezier(.2,.7,.2,1)" });
    count.textContent = `${inside.length} of 10`;
    join.textContent = you === "in" ? (nextYours() ? "Add a song" : "Leave the party") : you === "knocking" ? "Asking…" : "Ask to join";
    join.disabled = you === "knocking";
  }
  const nextYours = () => SONGS.find((s) => s[2] === "you" && !added.includes(s));
  // Said by you doing something: read out. Said by the party moving on its own: shown only.
  const say = (text, byHand) => {
    if (byHand) note.setAttribute("aria-live", "polite");
    else note.removeAttribute("aria-live");
    note.textContent = text;
  };

  function knock() {
    if (you === "out") {
      // Knocking on a party that's winding down finds it as it was at its fullest.
      if (t > 11 || !inside.includes("maya")) restart(11.5);
      you = "knocking";
      say("You knocked. maya decides who comes in.", true);
      draw();
      setTimeout(() => {
        you = "in";
        if (inside.length >= 10) inside.pop();
        inside = [...inside, "you"];
        say("maya let you in. You hear what's playing, in time, and can add songs, play, pause and skip.", true);
        draw();
      }, still.matches ? 300 : 1400);
    } else if (you === "in" && nextYours()) {
      added = [...added, nextYours()];
      say("Added. It shows your picture in everyone's queue.", true);
      draw();
    } else if (you === "in") {
      you = "out";
      inside = inside.filter((n) => n !== "you");
      added = added.filter((s) => s[2] !== "you");
      say("You left. The party carries on without you.", true);
      draw();
    }
  }

  // Until you knock, the party plays itself, over and over: friends come in and fill
  // the queue, the next song starts for everyone, then they leave one by one and the
  // room closes; a moment later maya starts another.
  const leave = (name) => () => (inside = inside.filter((n) => n !== name));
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
    [13, () => {
      playing = added.shift();
      song = 0;
      say(`${playing[0]} starts for everyone at the same moment.`, false);
    }],
    [16.5, leave("lou")],
    [17.3, leave("kenji")],
    [18.1, leave("rafa.wav")],
    [18.9, leave("juno")],
    [19.9, () => {
      inside = [];
      added = [];
      say("The last one out closes the room.", false);
    }],
  ];
  const ROUND = 23;
  function restart(to) {
    t = 0;
    inside = ["maya"];
    added = [];
    playing = FIRST;
    song = 0.3;
    say("Made-up friends. Knock, and the host lets you in.", false);
    playTo(to);
  }
  function playTo(to) {
    for (const [at, act] of SCRIPT) if (t < at && to >= at) act();
    t = to;
  }
  const loop = frames((dt) => {
    // The song plays on while anyone's there; it's about a minute long here.
    if (inside.length) song = Math.min(1, song + dt / 60);
    bar.style.transform = `scaleX(${song})`;
    if (you !== "out") return;
    const before = `${inside.length} ${added.length} ${playing[0]}`;
    playTo(t + dt);
    if (t > ROUND) restart(0);
    if (`${inside.length} ${added.length} ${playing[0]}` !== before) draw();
  });
  // Without motion, it shows the party full, as it would be a little way in.
  restart(still.matches ? 11 : 0);
  bar.style.transform = `scaleX(${song})`;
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
