// The one switch for the web pages' place on this page: while they are not launched, the page says "Coming" and
// links nowhere under /live/. It is on in the local preview (the server's staging meta) or when LIVE_LAUNCHED in
// /js/live/config.js is true. Without script the page stays as it ships: "Coming".
import { LIVE_LAUNCHED, resolveStagingConfig } from "/js/live/config.js";

if (LIVE_LAUNCHED || resolveStagingConfig().staging) {
  for (const e of document.querySelectorAll('[data-live="on"]')) e.hidden = false;
  for (const e of document.querySelectorAll('[data-live="off"]')) e.hidden = true;
}
