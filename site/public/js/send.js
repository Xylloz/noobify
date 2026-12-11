// "Send it to my PC": noobify is a desktop app, so on a phone the page's first offer is
// to pass its own link on to a PC, through the phone's share sheet, or copied for
// pasting where there's none. Nothing is sent anywhere by this page; no server is
// asked and nothing is kept. Without this script the buttons stay hidden and the
// plain download links are all there is.
(() => {
  const root = document.documentElement;
  const canonical = document.querySelector('link[rel="canonical"]');
  const url = canonical ? canonical.href : location.href.split("#")[0];
  const title = "noobify, a free music player for your computer";

  // A copy that works where the async clipboard isn't allowed (an http page, an older
  // browser): a hidden field selected and copied.
  function copyOld(text) {
    const field = document.createElement("textarea");
    field.value = text;
    field.setAttribute("readonly", "");
    field.className = "sr";
    document.body.append(field);
    field.select();
    let ok = false;
    try {
      ok = document.execCommand("copy");
    } catch {
      ok = false;
    }
    field.remove();
    return ok;
  }

  async function copy(text) {
    try {
      if (navigator.clipboard && window.isSecureContext) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch {
      /* fall through to the old way */
    }
    return copyOld(text);
  }

  // The note under a button: said once, then gone after a while.
  function say(button, words) {
    const note = button.closest(".hero-copy, .get-card, .bar")?.querySelector(".sent");
    if (!note) return;
    note.textContent = words;
    clearTimeout(note._t);
    note._t = setTimeout(() => (note.textContent = ""), 6000);
  }

  async function send(button) {
    if (navigator.share) {
      try {
        await navigator.share({ title, text: "Open this on your PC to get noobify:", url });
        return;
      } catch (e) {
        // Closed the share sheet: nothing to do.
        if (e && e.name === "AbortError") return;
      }
    }
    if (await copy(url)) say(button, "Link copied. Paste it on your PC.");
    else say(button, `Open ${url.replace(/^https?:\/\//, "").replace(/\/$/, "")} on your PC.`);
  }

  function start() {
    const buttons = document.querySelectorAll("[data-send]");
    if (!buttons.length) return;
    buttons.forEach((b) => b.addEventListener("click", () => send(b)));
    // Only now, with the script here to answer them, are the buttons shown (on a phone).
    root.classList.add("can-send");
  }

  if (document.readyState === "loading") addEventListener("DOMContentLoaded", start);
  else start();
})();
