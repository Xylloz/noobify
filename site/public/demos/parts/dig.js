// The Dig demo: a shuffle through the app's own crates (crates.js, written from
// src/dig.rs by site/tools/crates.py), narrowed by sound, part of the world and time
// as the Dig's filters narrow them. The sleeves are drawn here from the page's colours:
// they stand for crates, not for any record.
import data from "../crates.js";
import { frames, h, still } from "../demos.js";

const hash = (s) => [...s].reduce((n, c) => (Math.imul(n, 31) + c.charCodeAt(0)) >>> 0, 7);

export function mount(el) {
  const crates = data.crates.map(([name, place, region, family, era]) => ({ name, place, region, family, era }));

  const pickers = [
    ["Sound", "family", data.families],
    ["Part of the world", "region", data.regions],
    ["Time", "era", data.eras],
  ].map(([label, key, names]) => {
    const select = h("select.nd-dig-select", { on: { change: () => shuffle(true) } }, h("option", { value: "" }, "Any"), names.map((n, i) => h("option", { value: i }, n)));
    return { key, select, el: h("label.nd-dig-pick", null, h("span", null, label), select) };
  });
  const sleeve = h("div.nd-dig-sleeve", { "aria-hidden": "true" }, h("i"));
  const name = h("b.nd-dig-name");
  const place = h("span.nd-dig-place");
  const tags = h("span.nd-dig-tags");
  const card = h("div.nd-dig-card", { "aria-live": "polite", "aria-atomic": "true" }, sleeve, h("div.nd-dig-text", null, h("span.nd-dig-kicker", null, "Crate"), name, place, tags));
  const count = h("span.nd-dig-count");
  const button = h("button.nd-dig-shuffle", { type: "button", on: { click: () => shuffle(true) } }, "Shuffle");
  el.replaceChildren(
    h(
      "div.nd-dig",
      { role: "group", "aria-label": "Dig demo: shuffle through noobify's crates" },
      h("div.nd-dig-filters", null, pickers.map((p) => p.el)),
      h("div.nd-dig-deck", null, h("div.nd-dig-edge"), h("div.nd-dig-edge"), card),
      h("div.nd-dig-foot", null, button, count),
    ),
  );

  let recent = [];
  let touched = false;
  const matching = () => crates.filter((c) => pickers.every((p) => p.select.value === "" || c[p.key] === Number(p.select.value)));

  function show(c) {
    const n = hash(c.name);
    sleeve.className = `nd-dig-sleeve nd-dig-f${c.family}`;
    sleeve.style.setProperty("--a", `${n % 360}deg`);
    sleeve.style.setProperty("--x", `${20 + (n % 60)}%`);
    name.textContent = c.name;
    place.textContent = c.place;
    tags.replaceChildren(h("span", null, data.families[c.family]), h("span", null, data.regions[c.region]));
    if (c.era === 6) tags.append(h("span.nd-dig-now", null, "Happening now"));
  }

  // A crate not among the last few shown, from those the filters let through.
  function shuffle(byHand) {
    if (byHand) touched = true;
    const pool = matching();
    count.textContent = pool.length ? `${pool.length} of ${crates.length} crates` : "No crate is all of those";
    button.disabled = !pool.length;
    card.toggleAttribute("aria-live", byHand);
    if (!pool.length) return;
    const fresh = pool.filter((c) => !recent.includes(c));
    const next = (fresh.length ? fresh : pool)[Math.floor(Math.random() * (fresh.length || pool.length))];
    recent = [next, ...recent].slice(0, Math.min(6, pool.length - 1));
    if (still.matches || !card.animate || !name.textContent) return show(next);
    // The one shown flips away like a record in a crate, and the next comes up.
    card.animate([{ transform: "none", opacity: 1 }, { transform: "translateY(-14px) rotate(-3deg)", opacity: 0 }], { duration: 160, easing: "ease-in" }).onfinish = () => {
      show(next);
      card.animate([{ transform: "translateY(18px)", opacity: 0 }, { transform: "none", opacity: 1 }], { duration: 260, easing: "cubic-bezier(.2,.7,.2,1)" });
    };
  }

  // Until it's touched it flips on by itself every few seconds while it can be seen.
  let since = 0;
  const loop = frames((dt) => {
    if (touched) return loop.stop();
    if ((since += dt) > 3.6) {
      since = 0;
      shuffle(false);
    }
  });
  shuffle(false);
  return {
    play() {
      if (!touched && !still.matches) loop.start();
    },
    pause() {
      loop.stop();
    },
  };
}
