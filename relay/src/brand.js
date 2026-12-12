// noobify's look on the web: the one place its colours are written. The site's
// /css/tokens.css is made from this file (node site/tools/tokens.mjs), and the relay's
// pages (page.js, lists.js, releases.js, discord.js) put `rootVars()` in their own
// <style>, so they keep their look on the relay's own address too, with nothing to
// fetch from the site.
//
// Every colour below that the app has is the app's, as src/theme.rs writes it (its
// Palette for each theme; for Skyline, whose colours the app works out from its
// picture, the swatch it stands for it by): site/test-brand.mjs fails when they part.
// Text and dim for Skyline are the site's own, read off the app's Skyline window.
// Everything else (the second ground, a stronger edge, ink on the accent, the
// accent as small text) is worked out from those, so every pair the pages draw
// clears 4.5:1 (checked by the same test, and on the drawn pages by
// site/tools/shots.mjs).

// The seven themes the pages can wear, in the switcher's order; Midnight first, the
// pages' own when nothing is picked.
export const THEMES = [
  {
    id: "midnight",
    name: "Midnight",
    about: "Pure black, deep blue",
    ground: "colour",
    bg: [0, 0, 0],
    tile: [0, 0, 0, 255],
    border: [24, 24, 28],
    hover: [15, 15, 18],
    text: [221, 222, 226],
    dim: [128, 131, 140],
    accent: [96, 110, 245],
    accent2: [122, 162, 255],
  },
  {
    id: "dusk",
    name: "Dusk",
    about: "Indigo slate, terracotta",
    ground: "gradient",
    bg: [13, 14, 24],
    tile: [28, 30, 48, 150],
    border: [68, 68, 92],
    hover: [44, 46, 70],
    text: [228, 233, 244],
    dim: [164, 172, 194],
    accent: [236, 138, 102],
    accent2: [124, 210, 226],
  },
  {
    id: "ember",
    name: "Ember",
    about: "Charcoal and firelight",
    ground: "gradient",
    bg: [15, 10, 8],
    tile: [36, 25, 20, 150],
    border: [88, 58, 42],
    hover: [62, 42, 31],
    text: [248, 237, 227],
    dim: [188, 164, 147],
    accent: [255, 138, 64],
    accent2: [255, 202, 122],
  },
  {
    id: "sakura",
    name: "Sakura",
    about: "Plum, blossom pink",
    ground: "gradient",
    bg: [19, 12, 16],
    tile: [41, 27, 34, 150],
    border: [104, 66, 80],
    hover: [66, 43, 53],
    text: [250, 237, 232],
    dim: [198, 170, 174],
    accent: [255, 143, 176],
    accent2: [255, 198, 162],
  },
  {
    id: "moss",
    name: "Moss",
    about: "Forest floor, jade",
    ground: "gradient",
    bg: [10, 14, 11],
    tile: [24, 33, 27, 150],
    border: [72, 92, 74],
    hover: [40, 54, 44],
    text: [241, 236, 220],
    dim: [170, 180, 160],
    accent: [112, 208, 162],
    accent2: [216, 188, 112],
  },
  {
    id: "nord",
    name: "Nord",
    about: "Arctic slate, frost",
    ground: "gradient",
    bg: [24, 28, 36],
    tile: [40, 46, 58, 165],
    border: [82, 92, 112],
    hover: [56, 63, 79],
    text: [236, 239, 244],
    dim: [178, 188, 204],
    accent: [136, 198, 214],
    accent2: [166, 178, 238],
  },
  {
    id: "skyline",
    name: "Skyline",
    about: "City at night, lamplight",
    ground: "image",
    // (The app's swatch for it: bg, accent, accent2.)
    bg: [22, 26, 36],
    tile: [30, 35, 48, 200],
    border: [58, 64, 84],
    hover: [34, 39, 54],
    text: [232, 233, 238],
    dim: [160, 165, 181],
    accent: [236, 184, 112],
    accent2: [128, 160, 220],
    credit: { by: "catzz.work", url: "https://catzz.work" },
  },
];

export const DEFAULT = "midnight";
export const IDS = THEMES.map((t) => t.id);

// The site's share card (site/tools/og-card.mjs), for a page with no cover of its own to
// show. Versioned by its path: a new card is a new name, never written over this one.
export const OG_CARD = "https://noobify.xyz/img/v6/og-home.jpg";
export const OG_CARD_ALT = "The noobify logo and “All your music. One native player.” beside noobify playing a music video in Theater mode, Midnight theme, with the Stage visualizer glowing under it";

// The picture a link to a page unfurls with: its cover (already escaped for an
// attribute), small, as cover art is; or, with none, the site's card, large.
export const shareTags = (cover) =>
  cover
    ? `<meta property="og:image" content="${cover}">
<meta name="twitter:card" content="summary">`
    : `<meta property="og:image" content="${OG_CARD}">
<meta property="og:image:type" content="image/jpeg">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="${OG_CARD_ALT}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:image" content="${OG_CARD}">
<meta name="twitter:image:alt" content="${OG_CARD_ALT}">`;

// sRGB colour sums (WCAG 2.x).
const lin = (c) => {
  const s = c / 255;
  return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
};
export const luminance = ([r, g, b]) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
export const contrast = (a, b) => {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};
// `top` (with an alpha out of 255, or solid) laid over the solid `under`.
export const over = (top, under) => {
  const a = (top[3] ?? 255) / 255;
  return [0, 1, 2].map((i) => Math.round(top[i] * a + under[i] * (1 - a)));
};
export const mix = (a, b, t) => [0, 1, 2].map((i) => Math.round(a[i] + (b[i] - a[i]) * t));
const hex = (c) => `#${c.slice(0, 3).map((v) => v.toString(16).padStart(2, "0")).join("")}`;
const rgba = (c, a) => `rgba(${c[0]}, ${c[1]}, ${c[2]}, ${a})`;

// The least step from `c` toward `to` that reads at `want`:1 on every one of `on`.
function reach(c, to, on, want = 4.5) {
  for (let t = 0; t <= 1.0001; t += 0.02) {
    const m = mix(c, to, t);
    if (on.every((g) => contrast(m, g) >= want)) return m;
  }
  return to;
}

// Everything a page paints with, for one theme, as [name, value] pairs.
export function tokens(t) {
  const tile = over(t.tile, t.bg);
  // The second ground (alternate sections, tracks): a step from the ground toward the
  // tile's hover, never lighter than the hover itself.
  const alt = mix(t.bg, t.hover, 0.55);
  const grounds = [t.bg, tile, alt, t.hover];
  // The accent as small text: itself where it reads on every ground, else stepped
  // toward the text colour until it does.
  const ink = reach(t.accent, t.text, grounds);
  const ink2 = reach(t.accent2, t.text, grounds);
  // Words on an accent fill: black or white, whichever reads better.
  const onAccent = contrast([0, 0, 0], t.accent) >= contrast([255, 255, 255], t.accent) ? [0, 0, 0] : [255, 255, 255];
  const dim = reach(t.dim, t.text, grounds);
  // A stronger edge, for controls and what is pointed at: the border toward the text.
  const strong = mix(t.border, t.text, 0.22);
  // Yes, With a catch, No (the comparison's marks), each tinted to the theme's text so
  // it reads on its grounds.
  const yes = reach([98, 214, 160], t.text, grounds);
  const no = reach([255, 143, 143], t.text, grounds);
  const catchy = reach([232, 160, 48], t.text, grounds);
  return [
    ["bg", hex(t.bg)],
    ["bg-alt", hex(alt)],
    ["tile", hex(tile)],
    ["tile-a", rgba(t.tile, +((t.tile[3] ?? 255) / 255).toFixed(3))],
    ["border", hex(t.border)],
    ["border-strong", hex(strong)],
    ["hover", hex(t.hover)],
    ["text", hex(t.text)],
    ["dim", hex(dim)],
    ["accent", hex(t.accent)],
    ["accent-2", hex(t.accent2)],
    ["accent-ink", hex(ink)],
    ["accent-2-ink", hex(ink2)],
    ["on-accent", hex(onAccent)],
    ["glow", rgba(t.accent, 0.22)],
    ["glow-2", rgba(t.accent2, 0.16)],
    ["yes", hex(yes)],
    ["no", hex(no)],
    ["catch", hex(catchy)],
  ];
}

// The custom properties for one theme, as the body of a CSS rule.
export const vars = (t) => tokens(t).map(([k, v]) => `--${k}: ${v};`).join(" ");

// What doesn't change from theme to theme: the app's corners (theme::RADIUS for tiles,
// menus 5, chips 6, controls 4) and its two faces. Selawik (the open face made to
// stand in for Segoe UI) comes first for everyone: noobify.xyz serves and preloads it,
// so a Windows visitor no longer downloads it unused, and every system sees the same
// letters. The relay's pages load no fonts, so there it falls through to Segoe UI.
export const SHAPE = {
  "r-tile": "7px",
  "r-menu": "5px",
  "r-chip": "6px",
  "r-ctl": "4px",
  "r-card": "14px",
  font: '"Selawik", "Selawik Fallback", "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif',
  "font-display": '"Selawik", "Selawik Fallback", "Segoe UI Variable Display", "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif',
  mono: '"JetBrains Mono", "Cascadia Mono", "Cascadia Code", ui-monospace, Consolas, monospace',
};
const shape = () => Object.entries(SHAPE).map(([k, v]) => `--${k}: ${v};`).join(" ");

// The relay's pages: Midnight and the shapes, for their <style>.
export const rootVars = () => `:root{${vars(THEMES[0])} ${shape()} color-scheme: dark}`;

// The site's tokens.css, whole.
export function tokensCss() {
  const out = [
    "/* noobify.xyz's colours and shapes. Made by `node site/tools/tokens.mjs` from",
    "   relay/src/brand.js (itself the app's src/theme.rs): never edited by hand.",
    "   Midnight is the page's own; <html data-theme=\"...\"> paints it in another. */",
    `:root { ${shape()} color-scheme: dark; }`,
  ];
  for (const t of THEMES) {
    const sel = t.id === DEFAULT ? `:root, :root[data-theme="${t.id}"]` : `:root[data-theme="${t.id}"]`;
    out.push(`${sel} { ${vars(t)} }`);
  }
  return out.join("\n") + "\n";
}
