// What every page the relay serves on noobify.xyz shares with the site: its bar (the
// name, Home, Releases, GitHub, the seven themes as dots), the seven themes' colours
// (brand.js's tokensCss, so a theme picked on noobify.xyz is worn here too, from the
// first paint), the buttons, and the foot. A page's one script starts with `boot`.
//
// Nothing here loads anything: no font, no stylesheet, no picture but noobify.xyz's own
// icon. Skyline wears its colours here; its city is the site's alone (these pages ask
// for no picture they don't need).

import { THEMES, tokensCss } from "./brand.js";

export const SITE = "https://noobify.xyz/";
export const SOURCE = "https://github.com/Xylloz/noobify";
export const ICON = "https://noobify.xyz/favicon.svg";
// Where the site keeps the theme a visitor picked (site/public/js/theme.js).
const KEY = "noobify-theme";

const hex = (c) => `#${c.slice(0, 3).map((v) => v.toString(16).padStart(2, "0")).join("")}`;

// The bar. `here`: which of Home and Releases this page is, if either.
export const bar = (here = "") => `<header class="bar"><div class="bar-in">
<a class="brand" href="${SITE}"><img src="${ICON}" alt="" width="26" height="26"><b>noob<span>ify</span></b></a>
<nav class="nav" aria-label="Site"><a href="${SITE}"${here === "home" ? ' aria-current="page"' : ""}>Home</a><a href="/releases"${here === "releases" ? ' aria-current="page"' : ""}>Releases</a><a href="${SOURCE}">GitHub</a></nav>
<div class="dots" role="group" aria-label="Paint this page in a theme">${THEMES.map((t) => `<button type="button" class="dot dot-${t.id}" data-wear="${t.id}" aria-pressed="${t.id === "midnight"}" title="${t.name}"><span class="sr">${t.name}</span></button>`).join("")}</div>
<a class="btn btn-sm" href="/download">Download</a>
</div></header>`;

// The theme picked before, on <html> before anything is drawn; then the dots, once the
// page is read. Starts the page's one script (and is all of it, for some).
export const boot = `(function () {
  var root = document.documentElement, ids = ${JSON.stringify(THEMES.map((t) => t.id))};
  root.classList.add("js");
  try { var t = localStorage.getItem("${KEY}"); if (ids.indexOf(t) > 0) root.setAttribute("data-theme", t); } catch (e) {}
  document.addEventListener("DOMContentLoaded", function () {
    var dots = document.querySelectorAll(".dot");
    var now = function () { var t = root.getAttribute("data-theme"); return ids.indexOf(t) >= 0 ? t : "midnight"; };
    var show = function () { for (var i = 0; i < dots.length; i++) dots[i].setAttribute("aria-pressed", String(dots[i].getAttribute("data-wear") === now())); };
    for (var i = 0; i < dots.length; i++) dots[i].addEventListener("click", function () {
      var t = this.getAttribute("data-wear");
      if (t === "midnight") root.removeAttribute("data-theme"); else root.setAttribute("data-theme", t);
      try { localStorage.setItem("${KEY}", t); } catch (e) {}
      show();
    });
    show();
  });
})();`;

// The looks every page shares. The moods' grounds glow with their two accents, as they
// do on the site and in the app; Midnight's is flat black.
export const SHELL_CSS = `${tokensCss()}
*{box-sizing:border-box}
html,body{margin:0}
body{background:var(--bg);color:var(--text);font:16px/1.55 var(--font);-webkit-font-smoothing:antialiased;overflow-x:hidden;min-height:100vh;display:flex;flex-direction:column}
body::before{content:"";position:fixed;inset:0;z-index:-1;pointer-events:none;opacity:0;background:radial-gradient(60% 55% at 85% 0%,var(--glow),transparent 70%),radial-gradient(50% 45% at 0% 100%,var(--glow-2),transparent 70%)}
:root[data-theme="dusk"] body::before,:root[data-theme="ember"] body::before,:root[data-theme="sakura"] body::before,:root[data-theme="moss"] body::before,:root[data-theme="nord"] body::before,:root[data-theme="skyline"] body::before{opacity:1}
a{color:var(--accent-2-ink)}
.sr{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap}
:focus-visible{outline:2px solid var(--accent-2);outline-offset:2px;border-radius:var(--r-ctl)}
.bar{position:sticky;top:0;z-index:5;background:color-mix(in srgb,var(--bg) 86%,transparent);-webkit-backdrop-filter:blur(14px);backdrop-filter:blur(14px);border-bottom:1px solid var(--border)}
.bar-in{display:flex;align-items:center;flex-wrap:wrap;gap:0 20px;width:min(100% - 32px,1120px);margin:0 auto;min-height:60px}
.brand{display:inline-flex;align-items:center;gap:9px;min-height:44px;font:600 17px var(--font);color:var(--text);text-decoration:none}
.brand img{width:26px;height:26px;flex:none}
.brand b{font-weight:inherit}
.brand b span{color:var(--accent-ink)}
.nav{display:flex;gap:2px 6px;margin-right:auto}
.nav a{display:inline-flex;align-items:center;min-height:44px;padding:0 8px;font:500 14px var(--font);color:var(--dim);text-decoration:none;border-radius:var(--r-chip)}
.nav a:hover{color:var(--text);background:var(--hover)}
.nav a[aria-current]{color:var(--text);box-shadow:inset 0 -2px 0 var(--accent);border-radius:0}
.dots{display:none;align-items:center;gap:2px}
.js .dots{display:flex}
.dot{display:grid;place-items:center;width:28px;height:44px;padding:0;border:0;background:none;cursor:pointer}
.dot::before{content:"";width:16px;height:16px;border-radius:50%;background:conic-gradient(from 200deg,var(--s1) 0 50%,var(--s2) 50% 75%,var(--s3) 75% 100%);box-shadow:inset 0 0 0 1px rgba(140,140,150,.45);transition:transform .12s}
.dot:hover::before{transform:scale(1.15)}
.dot[aria-pressed="true"]::before{box-shadow:0 0 0 2px var(--bg),0 0 0 4px var(--text)}
${THEMES.map((t) => `.dot-${t.id}{--s1:${hex(t.bg)};--s2:${hex(t.accent)};--s3:${hex(t.accent2)}}`).join("\n")}
.btn{display:inline-flex;align-items:center;justify-content:center;gap:8px;min-height:48px;padding:0 22px;border-radius:var(--r-chip);font:650 16px var(--font);text-decoration:none;background:var(--accent);color:var(--on-accent);border:1px solid transparent;cursor:pointer}
.btn:hover{background:color-mix(in srgb,var(--accent) 86%,#fff)}
.btn-sm{min-height:36px;padding:0 14px;font-size:14px}
.btn-ghost{background:var(--hover);color:var(--text);border-color:var(--border-strong)}
.btn-ghost:hover{background:var(--hover);border-color:var(--accent)}
.foot{margin-top:auto;border-top:1px solid var(--border);background:var(--bg-alt)}
.foot-in{display:flex;flex-wrap:wrap;align-items:center;gap:4px 20px;width:min(100% - 32px,1120px);margin:0 auto;padding:18px 0 22px}
.foot p{margin:0 auto 0 0;color:var(--dim);font-size:14px}
.foot a{display:inline-flex;align-items:center;min-height:44px;font-size:14px;color:var(--dim)}
.foot a:hover{color:var(--text)}
@media (max-width:719px){.bar-in{padding:2px 0}.nav{order:3;flex-basis:100%;margin:0 0 2px -8px}.dots{margin-left:auto}.bar .btn-sm{display:none}}
@media (min-width:720px){.btn-sm{min-height:40px}}
@media (max-width:719px){.nav{order:0;flex-basis:auto;margin:0 -8px 0 auto}.dots{order:3;flex-basis:100%;margin:0 0 2px -14px}.dot{width:44px}}
@media (max-width:767px){.btn-sm{min-height:44px}}
@media (prefers-reduced-motion:reduce){.dot::before{transition:none}}`;

// The foot: what noobify is, in one line, and where else to go.
export const foot = (said = "A free, open-source music player. Windows first; macOS and Linux builds too.") =>
  `<footer class="foot"><div class="foot-in"><p>${said}</p><a href="${SITE}">noobify.xyz</a><a href="/download">Download</a><a href="${SOURCE}">Source code</a><a href="${SITE}privacy">Privacy</a></div></footer>`;
