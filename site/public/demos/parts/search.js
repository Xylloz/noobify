// The one-search demo: what you type comes back as noobify's search lays it out, the
// records first, then YouTube's and SoundCloud's uploads, each marked with where it
// plays from and with a tab per source; SoundCloud's arrive a moment after the rest, a
// dot on its tab meanwhile, as in the app. The results are made up from the words
// typed: nothing is searched for, and nothing leaves the page.
import { frames, h, still } from "../demos.js";

// The app's colours for each source (views.rs's `source_of`).
const SOURCES = { Spotify: "#1ed760", YouTube: "#f05454", SoundCloud: "#ff7733" };
const TABS = ["All", "YouTube", "SoundCloud", "Spotify"];
const FIRST = "see you again";
// The one real answer, as the site's pictures show it; any other is made up.
const KNOWN = { "see you again": "Tyler, The Creator, Kali Uchis" };
const MADE_UP = ["Mara Sol", "Low Tide Club", "The Kettle Hums", "Juniper Static", "Okra Moon"];
const LINK = /^(https?:\/\/)?(open\.spotify\.com|(www\.|m\.)?youtube\.com|youtu\.be|(www\.|on\.)?soundcloud\.com)\//i;

const hash = (s) => [...s].reduce((n, c) => (Math.imul(n, 31) + c.charCodeAt(0)) >>> 0, 7);
const title = (q) => q.replace(/\s+/g, " ").replace(/(^|\s)\S/g, (c) => c.toUpperCase());
const time = (n) => `${2 + (n % 3)}:${String(n % 60).padStart(2, "0")}`;

function results(q) {
  const name = title(q);
  const n = hash(q.toLowerCase());
  const by = KNOWN[q.toLowerCase()] || MADE_UP[n % MADE_UP.length];
  return [
    [name, by, "Spotify"],
    [`${name} (Official Video)`, by, "YouTube"],
    [`${name} (sped up)`, "spedup.daily", "YouTube"],
    [`${name} (bootleg edit)`, "rafa.wav", "SoundCloud"],
    [`${name}, live in the kitchen`, by, "YouTube"],
    [`${name} (slowed + reverb)`, "lou", "SoundCloud"],
    [`${name} (Instrumental)`, by, "Spotify"],
  ].map(([t, a, from], i) => ({ title: t, artist: a, from, length: time(n >> i) }));
}

export function mount(el) {
  const id = "nd-search-" + Math.random().toString(36).slice(2, 8);
  const input = h("input.nd-se-input", { type: "search", id: id + "-q", autocomplete: "off", spellcheck: "false", placeholder: "Search, or paste a playlist link", value: "" });
  const tabs = TABS.map((name, i) =>
    h("button.nd-se-tab", { type: "button", role: "tab", id: `${id}-t${i}`, "aria-controls": id + "-list", on: { click: () => pick(i, false), keydown: (e) => arrows(e, i) } }, h("span", null, name), h("small")),
  );
  const list = h("ul.nd-se-list", { role: "tabpanel", id: id + "-list" });
  const status = h("p.nd-se-status", { "aria-live": "polite" });
  const chips = ["see you again", "afrobeat 1970s", "open.spotify.com/playlist/…"].map((q) => h("button.nd-se-chip", { type: "button", on: { click: () => ask(q, true) } }, q));
  el.replaceChildren(
    h(
      "div.nd-search",
      { role: "group", "aria-label": "Search demo" },
      h(
        "form.nd-se-form",
        { role: "search", on: { submit: (e) => e.preventDefault() } },
        h("label.nd-se-hide", { for: id + "-q" }, "Search (a demo: the results are made up)"),
        h("span.nd-se-glass", { "aria-hidden": "true" }),
        input,
      ),
      h("div.nd-se-chips", null, h("span", null, "Try"), chips),
      h("div.nd-se-tabs", { role: "tablist", "aria-label": "Where songs play from" }, tabs),
      list,
      status,
    ),
  );

  let tab = 0;
  let found = [];
  let late = 0;
  let waiting = false;
  let touched = false;

  function arrows(e, i) {
    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
    e.preventDefault();
    const shown = tabs.filter((t) => !t.hidden);
    const next = shown[(shown.indexOf(tabs[i]) + (e.key === "ArrowRight" ? 1 : shown.length - 1)) % shown.length];
    pick(tabs.indexOf(next), true);
  }
  function pick(i, focus) {
    tab = i;
    if (focus) tabs[i].focus();
    draw();
  }

  // The rows are kept, one for each place in the list, and their words filled in again
  // as the search changes, so typing changes words in place; only a place that wasn't
  // shown before comes in with a flourish.
  const made = [];
  let before = 0;
  function row(r, i) {
    let it = made[i];
    if (!it) {
      it = made[i] = { art: h("span.nd-se-art", { "aria-hidden": "true" }), title: h("b"), artist: h("span"), from: h("span.nd-se-from"), len: h("span.nd-se-len") };
      it.li = h("li.nd-se-row", { on: { animationend: () => it.li.classList.remove("nd-se-new") } }, it.art, h("span.nd-se-what", null, it.title, it.artist), it.from, it.len);
    }
    it.art.style.setProperty("--a", `${hash(r.title) % 360}deg`);
    it.title.textContent = r.title;
    it.artist.textContent = r.artist;
    it.from.textContent = r.from;
    it.from.style.setProperty("--from", SOURCES[r.from]);
    it.len.textContent = r.length || "";
    it.len.hidden = !r.length;
    if (i >= before && !still.matches) it.li.classList.add("nd-se-new");
    return it.li;
  }
  function fill(shown) {
    list.replaceChildren(...shown.map(row));
    before = shown.length;
    more();
  }
  // A list with more below than shows fades out at its foot.
  const more = () => list.classList.toggle("nd-se-more", list.scrollTop + list.clientHeight < list.scrollHeight - 2);
  list.addEventListener("scroll", more, { passive: true });
  new ResizeObserver(more).observe(list);

  function draw() {
    const q = input.value.trim();
    const link = LINK.test(q);
    const from = (r) => (waiting && r.from === "SoundCloud" ? false : true);
    const ready = found.filter(from);
    const counts = TABS.map((name, i) => (i ? ready.filter((r) => r.from === name).length : ready.length));
    tabs.forEach((t, i) => {
      t.hidden = !q || link;
      t.setAttribute("aria-selected", String(i === tab));
      t.tabIndex = i === tab ? 0 : -1;
      t.lastChild.textContent = i === 2 && waiting ? "…" : counts[i];
    });
    list.setAttribute("aria-labelledby", `${id}-t${tab}`);
    if (link) {
      const where = /spotify/i.test(q) ? "Spotify" : /soundcloud/i.test(q) ? "SoundCloud" : "YouTube";
      fill([{ title: "Open this playlist", artist: "Its songs come into noobify, ready to play", from: where }]);
      status.textContent = `A ${where} link: noobify opens the playlist.`;
      return;
    }
    const shown = ready.filter((r) => tab === 0 || r.from === TABS[tab]);
    fill(shown);
    status.textContent = !q ? "Type a song, an artist, anything." : `Made-up results for "${q}". In noobify, one search asks Spotify, YouTube and SoundCloud at once.`;
  }

  function ask(q, byHand) {
    if (byHand) {
      touched = true;
      typing.stop();
      input.value = q;
    }
    clearTimeout(late);
    // A new search starts on All, as in the app.
    tab = 0;
    found = q.trim() ? results(q.trim()) : [];
    waiting = found.length > 0;
    late = setTimeout(() => {
      waiting = false;
      draw();
    }, still.matches ? 0 : 700);
    draw();
  }
  input.addEventListener("input", () => {
    touched = true;
    typing.stop();
    ask(input.value, false);
  });

  // Until it's touched, it types its first search itself once it's seen.
  let typed = 0;
  let since = 0;
  const typing = frames((dt) => {
    if ((since += dt) < 0.07) return;
    since = 0;
    input.value = FIRST.slice(0, ++typed);
    ask(input.value, false);
    if (typed >= FIRST.length) typing.stop();
  });
  if (still.matches) {
    input.value = FIRST;
    ask(FIRST, false);
  } else draw();
  return {
    play() {
      if (!touched && typed < FIRST.length && !still.matches) typing.start();
    },
    pause() {
      typing.stop();
    },
  };
}
