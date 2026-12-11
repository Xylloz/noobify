// A browser stood in for, for the relay's page tests: a page's own scripts run as they
// are, with the user agent (and touch screen) of a device, to see what that device
// gets. No network, nothing drawn: only whether noobify's buttons are left showing and
// which "noobify://" link, if any, the page opens by itself.
//   import { DEVICES, visit } from "./fake-browser.mjs";
import vm from "node:vm";

// Devices a link may be opened on, and whether noobify runs there: desktops only.
export const DEVICES = [
  { name: "Windows", desktop: true, ua: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36" },
  { name: "macOS", desktop: true, ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15" },
  { name: "macOS (Chrome)", desktop: true, ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36" },
  { name: "Linux", desktop: true, ua: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36" },
  { name: "Linux (Firefox)", desktop: true, ua: "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0" },
  { name: "Android", desktop: false, touch: 5, ua: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36" },
  { name: "Android tablet", desktop: false, touch: 5, ua: "Mozilla/5.0 (Linux; Android 14; SM-X710) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36" },
  { name: "iPhone", desktop: false, touch: 5, ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1" },
  { name: "iPad", desktop: false, touch: 5, ua: "Mozilla/5.0 (iPad; CPU OS 17_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.7 Mobile/15E148 Safari/604.1" },
  // (iPadOS asks for the desktop site by default: a Mac by its user agent, but for its touch screen.)
  { name: "iPad (desktop site)", desktop: false, touch: 5, ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15" },
  { name: "Chrome OS", desktop: false, ua: "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36" },
  { name: "no user agent", desktop: false, ua: "" },
];

const text = (s) => s.replace(/&#(\d+);/g, (_, n) => String.fromCharCode(Number(n)));

// The page opened on a device: `blocked` when its scripts hid noobify's buttons (the
// "notwin" class, under which ".winonly" isn't shown), `opened` the link they went to
// by themselves (null: none), `hash` the address's afterwards.
export function visit(html, device, hash = "") {
  const classes = new Set();
  let opened = null;
  const location = {
    hash,
    get href() {
      return "https://relay.example/";
    },
    set href(to) {
      opened = to;
    },
  };
  const element = (id) => {
    const tag = html.match(new RegExp(`<[a-z]+\\b[^>]*\\bid="${id}"[^>]*>`));
    if (!tag) return null;
    return {
      getAttribute: (name) => {
        const m = tag[0].match(new RegExp(`\\b${name}="([^"]*)"`));
        return m ? text(m[1]) : null;
      },
      classList: { add() {} },
    };
  };
  // (A page's script starts by putting the theme picked before on <html>, then does the
  // rest once the page is read: run here as soon as the scripts have.)
  const ready = [];
  const context = {
    navigator: { userAgent: device.ua, maxTouchPoints: device.touch || 0 },
    location,
    history: { replaceState: (_s, _t, to) => (location.hash = to) },
    document: {
      documentElement: { classList: { add() {} }, getAttribute: () => null, setAttribute() {}, removeAttribute() {} },
      body: { classList: { add: (c) => classes.add(c) } },
      querySelectorAll: () => [],
      getElementById: element,
      addEventListener: (what, fn) => what === "DOMContentLoaded" && ready.push(fn),
    },
    localStorage: { getItem: () => null, setItem() {} },
    setTimeout() {},
  };
  context.window = { addEventListener() {} };
  vm.createContext(context);
  for (const [, script] of html.matchAll(/<script[^>]*>([\s\S]*?)<\/script>/g)) vm.runInContext(script, context);
  for (const fn of ready) fn();
  return { blocked: classes.has("notwin"), opened, hash: location.hash };
}
