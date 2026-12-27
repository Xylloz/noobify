// Staging switch and strict loopback ?relay= validator.
// Without the server-injected <meta name="noobify-staging-relay"> (served ONLY by
// site/tools/serve.mjs --staging-relay), this module reports { staging: false, relay: null }
// and ignores ?relay= completely so production deployments remain inert.

// THE LAUNCH SWITCH. false: the live pages stay closed on noobify.xyz (they show their 404-style page, and the home
// page says "Coming"). Flip to true, in this one place, when the live service is deployed: the pages then use
// the production relay below, and the home page links to them.
export const LIVE_LAUNCHED = false;
export const PRODUCTION_RELAY = "https://live.noobify.xyz";

const HTTP_PREFIX = "http" + "://";
const WS_PREFIX = "ws" + "://";
const LOOPBACK_RE = /^127\.0\.0\.([1-9]|[1-9]\d|1\d\d|2[0-4]\d|25[0-4]):(\d{1,5})$/;

export function validateLoopbackRelay(raw) {
  if (typeof raw !== "string") return null;
  const s = raw.trim();
  if (!s || s.length > 64) return null;
  if (!s.startsWith(HTTP_PREFIX)) return null;
  if (/[%@\s\\?#]/.test(s)) return null;
  const rest = s.slice(HTTP_PREFIX.length);
  const m = LOOPBACK_RE.exec(rest);
  if (!m) return null;
  const port = Number(m[2]);
  if (!Number.isInteger(port) || port < 1 || port > 65535 || String(port) !== m[2]) return null;
  try {
    const u = new URL(s);
    if (u.protocol !== "http:" || u.origin !== s || u.port !== m[2]) return null;
    if (u.username || u.password || u.pathname !== "/" || u.search || u.hash) return null;
    return u.origin;
  } catch {
    return null;
  }
}

export function wsBaseFromRelay(httpOrigin) {
  if (httpOrigin === PRODUCTION_RELAY) return "wss://" + PRODUCTION_RELAY.slice("https://".length);
  const valid = validateLoopbackRelay(httpOrigin);
  if (!valid) return null;
  return WS_PREFIX + valid.slice(HTTP_PREFIX.length);
}

export function resolveStagingConfig({ metaContent, search, launched = LIVE_LAUNCHED } = {}) {
  const metaRaw =
    metaContent !== undefined
      ? metaContent
      : typeof document !== "undefined"
        ? document.querySelector('meta[name="noobify-staging-relay"]')?.getAttribute("content") || ""
        : "";
  const defaultRelay = validateLoopbackRelay(metaRaw);
  if (!defaultRelay) {
    // launched: the live service itself (a ?relay= does nothing there); not launched: the page stays closed
    if (launched) return { staging: false, live: true, relay: PRODUCTION_RELAY, wsBase: wsBaseFromRelay(PRODUCTION_RELAY), overrideRejected: false, overrideUsed: false };
    return { staging: false, live: false, relay: null, wsBase: null, overrideRejected: false, overrideUsed: false };
  }

  const queryStr =
    search !== undefined
      ? search
      : typeof location !== "undefined"
        ? location.search
        : "";
  const params = new URLSearchParams(queryStr);
  const rawOverride = params.get("relay");
  if (rawOverride === null || rawOverride === "") {
    return {
      staging: true,
      relay: defaultRelay,
      wsBase: wsBaseFromRelay(defaultRelay),
      overrideRejected: false,
      overrideUsed: false,
    };
  }

  // Reject any percent-encoded characters in the raw query value before URLSearchParams decoding too.
  const rawParamMatch = /(?:^|[?&])relay=([^&]*)/.exec(queryStr);
  const rawEncoded = rawParamMatch ? rawParamMatch[1] : "";
  const hasEncodedHost = /%(?!3A|2F)/i.test(rawEncoded);
  const validOverride = hasEncodedHost ? null : validateLoopbackRelay(rawOverride);
  if (!validOverride) {
    return {
      staging: true,
      relay: defaultRelay,
      wsBase: wsBaseFromRelay(defaultRelay),
      overrideRejected: true,
      overrideUsed: false,
    };
  }

  return {
    staging: true,
    relay: validOverride,
    wsBase: wsBaseFromRelay(validOverride),
    overrideRejected: false,
    overrideUsed: validOverride !== defaultRelay,
  };
}

// Preserves a validated ?relay= override when navigating between /live/ subpages in staging.
export function liveHref(path, cfg) {
  if (!cfg || !cfg.staging || !cfg.overrideUsed || !cfg.relay) return path;
  const sep = path.includes("?") ? "&" : "?";
  return `${path}${sep}relay=${encodeURIComponent(cfg.relay)}`;
}

// ---------- words the owner decides (nothing else in the pages is worded for the law) ----------

// The first time, a caption under the button that starts a stranger match (and under the one that sends a first
// message in a room or on a radio) says this, and Terms and Privacy stand visible; pressing the button records it. What was agreed is kept in this browser only (localStorage), never in a cookie.
// (The button says only "Meet a Stranger" or "Send"; the first time, a small caption under it says this, with Terms a link.)
export const CONSENT_START = "Meet a Stranger";
export const CONSENT_START_NOTE = "By starting, you confirm you are 18+ and agree to the ";
export const CONSENT_SEND_NOTE = "By sending, you confirm you are 18+ and agree to the ";

// Places for the pages the owner will write (drafts come later). Abuse reports go to the one published contact until a
// separate safety address is confirmed (the brand check allows no other address); changing it is this one line.
export const SAFETY_EMAIL = "support@noobify.xyz";
export const LEGAL_LINKS = Object.freeze([
  { id: "terms", label: "Terms", href: "/terms" },
  { id: "privacy", label: "Privacy", href: "/privacy" },
  { id: "report", label: "Report abuse", href: `mailto:${SAFETY_EMAIL}` },
]);

// Said when the relay answers 451 region_unavailable (stranger chat and public rooms are closed for some countries).
export const REGION_LINE = "Stranger chat and public rooms aren't available in your country yet.";

// The badge on /live/ and its explanation, in one place so the words can be replaced. Modest on purpose: only what the
// relay's own behaviour shows (relay/CONTRACT.md section 6), and no promise about what other companies keep.
export const TRUST_BADGE = "Free · No account · Chats are not saved";
export const TRUST_SHORT = "Listening needs no account. Chat messages are not saved after a room closes.";
export const TRUST_LONG =
  "Noobify Live doesn't ask for an account. Chat messages are held in memory only while a room is open and are not written to disk. We don't write IP addresses to our own logs. To keep someone you block from being matched with you again, we keep a short-lived scrambled code for up to 24 hours, then it is deleted. We can't speak for others: YouTube sees the playback requests from your browser, cover art loads from YouTube or music catalogue servers, and Cloudflare carries your connection and may keep its own technical logs.";
