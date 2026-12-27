// Optional interests for the stranger match: up to five short words, kept in memory only.
// The relay checks and cleans them again; what comes back from it is another person's typing
// as much as yours, so it is only ever shown as text.
import { el, clear } from "./safe.js";
import { icon } from "./icons.js";

export const MAX_TAGS = 5;
export const MAX_TAG_CHARS = 24;

export function cleanTag(raw) {
  return typeof raw === "string" ? raw.replace(/[<>\p{Cc}]/gu, "").toLowerCase().replace(/\s+/g, " ").trim() : "";
}

// The tags a relay reply carries, as short plain strings whatever it sent.
export function safeTags(raw) {
  if (!Array.isArray(raw)) return [];
  const out = raw.map(cleanTag).map((t) => [...t].slice(0, MAX_TAG_CHARS).join("")).filter(Boolean);
  return [...new Set(out)].slice(0, MAX_TAGS);
}

// The line both see when they meet.
export function iceLine(match) {
  const shared = match?.matchKind === "tag" ? safeTags(match.sharedTags) : [];
  return shared.length ? `You both like: ${shared.join(", ")}` : "Matched with a random stranger";
}

// The field under the start button. Enter or a comma adds a pill, Backspace in an empty field
// takes the last one back, a pill's own button removes it. take() adds what is still being
// typed and returns the list.
export function createTagInput({ tags = [], label, onChange } = {}) {
  let list = safeTags(tags);
  const pills = el("ul", { className: "tag-pills", "aria-label": "Your interests" });
  const note = el("p", { className: "tag-note", role: "status", "aria-live": "polite", hidden: true });
  const input = el("input", { type: "text", id: "duet-tags", className: "tag-field", placeholder: "Type one, press Enter", autocomplete: "off", autocapitalize: "none", spellcheck: "false", enterkeyhint: "done", "aria-describedby": "duet-tags-note" });
  note.id = "duet-tags-note";
  const box = el("div", { className: "tag-box" }, pills, input);

  const say = (text) => {
    note.textContent = text;
    note.hidden = !text;
  };
  function render() {
    clear(pills);
    pills.hidden = list.length === 0;
    for (const t of list) {
      pills.appendChild(
        el(
          "li",
          { className: "tag-pill" },
          el("span", { className: "ell", text: t }),
          el("button", { type: "button", className: "tag-x", "aria-label": `Remove ${t}`, onClick: () => { set(list.filter((x) => x !== t)); say(""); input.focus(); } }, icon("x")),
        ),
      );
    }
    const full = list.length >= MAX_TAGS;
    input.readOnly = full;
    input.placeholder = full ? "That's all five" : list.length ? "Add another" : "Type one, press Enter";
  }
  function set(next) {
    list = next;
    render();
    onChange?.([...list]);
  }
  // Adds each part; what is too long stays in the field so it can be shortened.
  function add(parts) {
    const next = [...list];
    let left = "";
    say("");
    for (const raw of parts) {
      const t = cleanTag(raw);
      if (!t || next.includes(t)) continue;
      if ([...t].length > MAX_TAG_CHARS) {
        left = t;
        say(`Keep each interest to ${MAX_TAG_CHARS} characters or fewer.`);
      } else if (next.length >= MAX_TAGS) {
        say("Five interests at most. Remove one to add another.");
        break;
      } else {
        next.push(t);
      }
    }
    input.value = left;
    if (next.length !== list.length) set(next);
  }
  input.addEventListener("input", () => {
    if (!/[,\n]/.test(input.value)) return;
    const parts = input.value.split(/[,\n]/);
    const rest = parts.pop(); // after the last comma: still being typed
    add(parts);
    if (!input.value && rest.trim() && list.length < MAX_TAGS) input.value = rest.trimStart();
  });
  input.addEventListener("keydown", (ev) => {
    if (ev.isComposing) return;
    if (ev.key === "Enter") {
      ev.preventDefault();
      add([input.value]);
    } else if (ev.key === "Backspace" && !input.value && list.length) {
      ev.preventDefault();
      set(list.slice(0, -1));
      say("");
    }
  });
  render();
  return {
    el: el("div", { className: "tag-input" }, el("label", { for: "duet-tags", className: "tag-label", text: label }), box, note),
    take() {
      if (input.value.trim()) add(input.value.split(","));
      return [...list];
    },
  };
}
