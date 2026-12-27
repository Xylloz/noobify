// Escape twice goes to the next stranger. Escape once still only closes what is open, and typing is
// never interrupted: with words in a field, or a menu, dialog, sheet or list open, it does nothing here.
// In an empty field the first Escape steps out of it, so the second one is never pressed inside a field.

export const NEXT_WINDOW_MS = 3000;

// True when this Escape belongs to something else (or to the person typing).
export function escapeIsTaken(doc = document) {
  const a = doc.activeElement;
  if (a && (a.tagName === "TEXTAREA" || (a.tagName === "INPUT" && a.type !== "checkbox" && a.type !== "range")) && String(a.value || "").length > 0) return true;
  if (a && a.getAttribute?.("aria-expanded") === "true" && a.getAttribute("role") === "combobox") return true;
  if (doc.querySelector("dialog[open]")) return true;
  if (doc.body.classList.contains("sheet-open")) return true;
  if (doc.querySelector(".menu:not([hidden])")) return true;
  if (doc.querySelector(".theme-menu[open]")) return true;
  return false;
}

// hint(text|"") shows or clears the line that says to press it again; onNext() does it.
export function createNextKey({ onNext, hint, doc = document, now = () => Date.now(), setTimer = setTimeout, clearTimer = clearTimeout } = {}) {
  let armedAt = 0;
  let timer = null;
  function disarm() {
    armedAt = 0;
    if (timer) clearTimer(timer);
    timer = null;
    hint?.("");
  }
  function onKey(ev) {
    if (ev.key !== "Escape" || ev.repeat || ev.defaultPrevented || ev.isComposing) return;
    if (escapeIsTaken(doc)) {
      disarm();
      return;
    }
    const field = doc.activeElement;
    const inField = field && (field.tagName === "TEXTAREA" || (field.tagName === "INPUT" && field.type !== "checkbox" && field.type !== "range"));
    if (inField) {
      disarm(); // whoever went back into a field starts over
      field.blur?.();
    }
    const t = now();
    if (armedAt && t - armedAt <= NEXT_WINDOW_MS) {
      disarm();
      onNext?.();
      return;
    }
    armedAt = t;
    hint?.("Press Esc again for Next stranger");
    timer = setTimer(disarm, NEXT_WINDOW_MS);
  }
  doc.addEventListener("keydown", onKey);
  return {
    disarm,
    destroy() {
      disarm();
      doc.removeEventListener("keydown", onKey);
    },
  };
}
