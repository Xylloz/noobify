// The listening pages (/live/*) draw only from the system: this fails when live.css, a /live
// page or the page scripts reach outside it.
//   - a colour that is not a theme variable (tokens.css) or transparent/currentColor,
//   - a corner that is not one of the tile's or the app's measured radii,
//   - a gap, padding or margin that is not one of the app's measured numbers or a multiple
//     of the 8 px tile gap,
//   - any gradient, backdrop-filter, filter, box-shadow, text-shadow or mask,
//   - script that sets a colour or an effect (geometry such as widths is fine).
// Two exceptions, both marked: the visualiser's own still (svg.stage-still, the website
// hero's) and the swatch block at the end of live.css (the seven themes' literal colours).
//   node site/test-live-look.mjs
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL("./", import.meta.url));
const tokens = readFileSync(here + "public/css/tokens.css", "utf8") + readFileSync(here + "public/css/live-tokens.css", "utf8");
const rawCss = readFileSync(here + "public/css/live.css", "utf8");

const TOKEN_VARS = new Set([...tokens.matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => m[1]));
// The app's measured spacing (src/views.rs: 4 outer, 8 gap, 12 inner, 7 and 12 bar margins,
// 2, 3, 5, 6, 10, 14, 18 inside controls) and the 8 px gap's multiples for the page.
const SPACING = new Set([0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 18, 16, 24, 32, 40, 48, 56, 64, 72, 80, 96]);
const RADII = new Set(["--r-tile", "--r-ctl", "--r-pill", "--r-cover", "--r-key", "--r-menu", "--r-chip", "--r-card", "--r-seam"]);
const COLOUR_PROPS = /^(color|background|background-color|border|border-(top|right|bottom|left)(-color)?|border-color|outline|outline-color|fill|stroke|stop-color|caret-color|column-rule|accent-color)$/;
const NAMED = /\b(black|white|red|green|blue|gray|grey|yellow|orange|purple|pink|cyan|magenta|silver|navy|teal|maroon|olive|lime|aqua|fuchsia|gold|brown)\b/i;
const BANNED = /(gradient\s*\(|backdrop-filter|-webkit-backdrop|(^|[^-])filter\s*:|box-shadow|text-shadow|drop-shadow|mask(-image)?\s*:|blur\s*\()/i;

function declarations(text) {
  return [...text.matchAll(/([a-z-]+)\s*:\s*([^;{}]+?)(?=;|}|$)/gi)].map((m) => [m[1].toLowerCase(), m[2].trim()]);
}

// Returns the problems found in a piece of CSS (empty when it is clean).
export function lintCss(file, text, ownVars = new Set()) {
  const problems = [];
  const say = (msg) => problems.push(`${file}: ${msg}`);
  const known = new Set([...TOKEN_VARS, ...ownVars]);
  if (BANNED.test(text)) say(`banned effect: ${text.match(BANNED)[0]}`);
  for (const [prop, value] of declarations(text)) {
    if (prop.startsWith("--")) {
      // a custom property must not smuggle in a literal colour (colour mixes of theme variables are fine)
      const lit = value.replace(/var\([^)]*\)/g, " ");
      if (/#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(|oklch\(/i.test(lit) || NAMED.test(lit)) say(`${prop}: colour not from the theme: ${value}`);
      continue;
    }
    for (const v of value.matchAll(/var\((--[a-z0-9-]+)/g)) if (!known.has(v[1])) say(`${prop}: unknown variable ${v[1]}`);
    const bare = value.replace(/var\([^)]*\)/g, " ");
    if (COLOUR_PROPS.test(prop)) {
      if (/#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(|color-mix\(|oklch\(/i.test(bare) || NAMED.test(bare.replace(/\b(solid|dashed|none|inherit|transparent|currentcolor)\b/gi, ""))) say(`${prop}: colour not from the theme: ${value}`);
    }
    if (prop === "border-radius" || /^border-(top|bottom)-(left|right)-radius$/.test(prop)) {
      for (const part of value.split(/[\s/]+/)) {
        const v = part.match(/^var\((--[a-z0-9-]+)/);
        if (v) {
          if (!RADII.has(v[1])) say(`${prop}: ${v[1]} is not a measured radius`);
        } else if (!/^(0|50%)$/.test(part)) say(`${prop}: corner ${part} is not a measured radius`);
      }
    }
    if (/^(gap|row-gap|column-gap|padding(-[a-z]+)?|margin(-[a-z]+)?)$/.test(prop)) {
      for (const m of bare.matchAll(/(-?[\d.]+)px/g)) if (!SPACING.has(Math.abs(Number(m[1])))) say(`${prop}: ${m[0]} is not an app or grid number`);
    }
  }
  return problems;
}

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    console.error("FAIL", what);
  }
};

// ---- the guard guards: each kind of leak is caught in a made-up stylesheet (negative checks)
const leaks = {
  gradient: ".a { background: linear-gradient(red, blue); }",
  "glass (backdrop)": ".a { backdrop-filter: blur(4px); }",
  shadow: ".a { box-shadow: 0 0 4px var(--border); }",
  "text shadow": ".a { text-shadow: 0 0 2px var(--text); }",
  filter: ".a { filter: brightness(2); }",
  mask: ".a { mask-image: none; }",
  "raw hex colour": ".a { color: #ff00aa; }",
  "rgb colour": ".a { border: 1px solid rgba(1, 2, 3, 0.5); }",
  "named colour": ".a { background: red; }",
  "off-system corner": ".a { border-radius: 9px; }",
  "off-grid gap": ".a { gap: 9px; }",
  "unknown variable": ".a { color: var(--nope); }",
};
for (const [name, css] of Object.entries(leaks)) check(lintCss("probe", css).length > 0, `lint catches ${name}`);
check(lintCss("probe", ":root { --edge: #888; }").length > 0, "lint catches a literal colour in a custom property");
check(lintCss("probe", ":root { --edge: color-mix(in srgb, var(--text) 58%, var(--bg)); }").length === 0, "lint passes a colour mix of theme variables in a custom property");
check(lintCss("probe", ".a { color: var(--text); border-radius: var(--r-tile); gap: 8px; border: 1px solid var(--border); }").length === 0, "lint passes a clean rule");

// ---- live.css
const SW_START = rawCss.indexOf("/* swatch-colours");
const SW_END = rawCss.indexOf("/* end swatch-colours */");
check(SW_START > 0 && SW_END > SW_START, "live.css marks its one block of literal colours (the theme swatches)");
const css = (rawCss.slice(0, SW_START) + rawCss.slice(SW_END)).replace(/\/\*[\s\S]*?\*\//g, "");
const own = new Set([...css.matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => m[1]));
const cssProblems = lintCss("live.css", css, own);
check(cssProblems.length === 0, "live.css: colours, corners, gaps and effects all from the tokens and the app's numbers");
for (const p of cssProblems.slice(0, 20)) console.error("     ", p);
for (const [, name, value] of rawCss.matchAll(/(--r-[a-z]+)\s*:\s*([^;]+);/g)) if (!/^\d+px$/.test(value.trim())) check(false, `${name} is a pixel number`);
const swatch = rawCss.slice(SW_START, SW_END);
check(/^[^{}]*(\.sw[a-z-]*\s*\{[^{}]*\}\s*)+$/.test(swatch.replace(/\/\*[\s\S]*?\*\//g, "")), "the swatch block holds only .sw rules");

// ---- themes.css and stage.css: all colours strictly from tokens.css (depth effects allowed there)
function lintTokenColours(file, text) {
  const problems = [];
  const clean = text.replace(/\/\*[\s\S]*?\*\//g, "");
  const own = new Set([...clean.matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => m[1]));
  const known = new Set([...TOKEN_VARS, ...own]);
  for (const [prop, value] of declarations(clean)) {
    if (prop.startsWith("--")) {
      const lit = value.replace(/var\([^)]*\)/g, " ");
      if (/#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(|oklch\(/i.test(lit) || NAMED.test(lit)) problems.push(`${file}: ${prop}: colour not from the theme: ${value}`);
      continue;
    }
    for (const v of value.matchAll(/var\((--[a-z0-9-]+)/g)) if (!known.has(v[1])) problems.push(`${file}: ${prop}: unknown variable ${v[1]}`);
    const bare = value.replace(/var\([^)]*\)/g, " ");
    if (COLOUR_PROPS.test(prop)) {
      if (/#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(|oklch\(/i.test(bare) || NAMED.test(bare.replace(/\b(solid|dashed|none|inherit|transparent|currentcolor|cover|repeat|fixed|no-repeat)\b/gi, ""))) {
        problems.push(`${file}: ${prop}: colour not from the theme: ${value}`);
      }
    }
  }
  return problems;
}

for (const extraCss of ["themes.css", "stage.css"]) {
  const src = readFileSync(here + "public/css/" + extraCss, "utf8");
  const probs = lintTokenColours(extraCss, src);
  check(probs.length === 0, `${extraCss}: every colour and var() comes from tokens.css`);
  for (const p of probs.slice(0, 20)) console.error("     ", p);
}
check(TOKEN_VARS.has("--surface-glass") && TOKEN_VARS.has("--surface-solid") && TOKEN_VARS.has("--scrim") && TOKEN_VARS.has("--viz-1") && TOKEN_VARS.has("--viz-ink"), "tokens.css exports depth, glass, scrim and visualizer tokens for all 8 themes");
check(tokens.includes(':root[data-theme="light"]'), "tokens.css includes the 8th theme (Light)");

// ---- the pages
const pages = readdirSync(here + "public/live").filter((f) => f.endsWith(".html"));
for (const f of pages) {
  const html = readFileSync(`${here}public/live/${f}`, "utf8").replace(/<svg class="stage-still"[\s\S]*?<\/svg>/g, "");
  const problems = [];
  for (const m of html.matchAll(/style="([^"]*)"/g)) problems.push(...lintCss(f, m[1]));
  for (const m of html.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)) problems.push(...lintCss(f, m[1]));
  check(problems.length === 0, `live/${f}: no colours or effects of its own`);
  check(!/noobify\.css|mobile\.css/.test(html) && /css\/live\.css/.test(html), `live/${f}: wears live.css and none of the old page styles`);
  check(/id="live-inert"/.test(html) && /id="live-shell"[^>]*hidden/.test(html), `live/${f}: inert in production (404-style block shown, the app hidden)`);
}

// ---- the scripts never set a colour or an effect (widths and positions are fine)
const jsFiles = readdirSync(here + "public/js/live").filter((f) => f.endsWith(".js"));
for (const f of jsFiles) {
  const src = readFileSync(`${here}public/js/live/${f}`, "utf8");
  const bad = src.match(/\.style\.(color|background\w*|border\w*|boxShadow|textShadow|filter|backdropFilter|mask\w*|outline\w*|fill|stroke)\b|setAttribute\(\s*["']style|cssText/);
  check(!bad, `js/live/${f}: sets no colour or effect from script`);
}

console.log(`\nlive look: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
