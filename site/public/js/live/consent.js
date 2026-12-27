// What a visitor has agreed to (18+ and the Terms), kept in this browser only: one localStorage flag, no cookie,
// nothing sent anywhere. The first stranger match and the first chat message in a room carry the wording once.

import { el } from "./safe.js";
import { LEGAL_LINKS } from "./config.js";

const KEY = "noobify-live-consent";

export function hasConsent() {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false; // storage is off: asked each time, which is the safe side
  }
}

export function giveConsent() {
  try {
    localStorage.setItem(KEY, "1");
  } catch {}
}

// "Terms · Privacy · Report abuse", the links that have an address.
export function legalLinks(extraClass = "") {
  const wrap = el("p", { className: `legal-links dim ${extraClass}`.trim() });
  LEGAL_LINKS.filter((l) => l.href).forEach((l, i) => {
    if (i) wrap.append(" · ");
    wrap.append(el("a", { className: "link", href: l.href, text: l.label }));
  });
  return wrap;
}

// "By starting, you confirm you are 18+ and agree to the Terms." (Terms is a link): the compact caption under a button.
export function consentCaption(lead, extraClass = "") {
  const terms = LEGAL_LINKS.find((l) => l.id === "terms");
  return el("p", { className: `consent-caption ${extraClass}`.trim() }, lead, el("a", { className: "link", href: terms.href, text: "Terms" }), ".");
}
