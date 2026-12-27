// The theme switcher of the live pages: <html data-theme>, kept in this browser alone and worn before the first paint
// by /js/live/theme-head.js. The marketing pages have their own (/js/noobify.js), so neither can change the other.
(() => {
  const root = document.documentElement;
  const KEY = "noobify-theme";
  const names = { midnight: "Midnight", dusk: "Dusk", ember: "Ember", sakura: "Sakura", moss: "Moss", nord: "Nord", light: "Light" };
  const now = () => (names[root.dataset.theme] ? root.dataset.theme : "midnight");
  function wear(id) {
    if (!names[id]) return;
    root.dataset.theme = id;
    try {
      localStorage.setItem(KEY, id);
    } catch {
      /* storage turned off: worn for this visit only */
    }
    sync();
    window.dispatchEvent(new CustomEvent("noobify-theme", { detail: id }));
  }
  function sync() {
    const id = now();
    for (const b of document.querySelectorAll("[data-wear]")) b.setAttribute("aria-pressed", String(b.dataset.wear === id));
    for (const el of document.querySelectorAll("[data-theme-name]")) el.textContent = names[id];
    const bg = getComputedStyle(root).getPropertyValue("--bg").trim();
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta && bg) meta.setAttribute("content", bg);
    const scheme = document.querySelector('meta[name="color-scheme"]');
    if (scheme) scheme.setAttribute("content", id === "light" ? "light" : "dark");
  }
  function start() {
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
    sync();
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
