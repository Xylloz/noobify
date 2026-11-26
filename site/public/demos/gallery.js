// The palette switcher: the demos see the change and repaint.
for (const b of document.querySelectorAll("[data-p]")) {
  b.addEventListener("click", () => {
    const p = b.dataset.p;
    if (p) document.documentElement.dataset.palette = p;
    else delete document.documentElement.dataset.palette;
    document.querySelectorAll("[data-p]").forEach((o) => o.setAttribute("aria-pressed", String(o === b)));
  });
}
