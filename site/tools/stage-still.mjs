// Prints the hero's still Stage wall (one moment of the app's Stage visualiser,
// src/scenes.rs): what index.html shows without script or with less motion asked for,
// before /js/noobify.js plays it on a <canvas>. Its colours are the theme's, by class
// (see .stage-still in /css/noobify.css), so it repaints with the page.
//   node site/tools/stage-still.mjs
export const BANDS = 24;
// The moment: loud low down (the middle of the wall), falling off toward the edges.
export const level = (i) => Math.max(0.06, Math.min(0.96, 0.84 * Math.exp(-i / 10) + 0.1 + 0.07 * Math.sin(i * 1.7 + 0.6)));

export function svg() {
  const W = 960, H = 400, gap = 4, all = BANDS * 2;
  const width = (W - gap * (all - 1)) / all;
  const floor = Math.round(H * 0.88), wall = H * 0.84;
  const band = (n) => (n < BANDS ? BANDS - 1 - n : n - BANDS);
  const f = (v) => +v.toFixed(1);
  const cols = [], caps = [], shine = [];
  for (let n = 0; n < all; n++) {
    const x = f(n * (width + gap));
    const lit = level(band(n)) * wall;
    cols.push(`<rect x="${x}" y="${f(floor - lit)}" width="${f(width)}" height="${f(lit)}"/>`);
    caps.push(`<rect x="${x}" y="${f(floor - Math.min(wall, lit + 14))}" width="${f(width)}" height="3"/>`);
    shine.push(`<rect x="${x}" y="${floor + 2}" width="${f(width)}" height="${f(Math.min(H - floor - 2, lit * 0.16))}"/>`);
  }
  return `<svg class="stage-still" viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMax slice" aria-hidden="true" focusable="false">
<defs><linearGradient id="st-g" gradientUnits="userSpaceOnUse" x1="0" y1="${floor}" x2="0" y2="${f(floor - wall)}"><stop class="lo" offset="0" stop-opacity=".55"/><stop class="lo" offset=".45" stop-opacity=".85"/><stop class="hi" offset="1"/></linearGradient><linearGradient id="st-f" x1="0" y1="0" x2="0" y2="1"><stop class="lo" offset="0" stop-opacity=".35"/><stop class="lo" offset="1" stop-opacity="0"/></linearGradient><pattern id="st-r" width="8" height="14" patternUnits="userSpaceOnUse" y="${floor % 14}"><rect class="rule" width="8" height="4"/></pattern></defs>
<g fill="url(#st-g)">${cols.join("")}</g><rect class="rules" width="${W}" height="${floor}" fill="url(#st-r)"/><g fill="url(#st-g)" opacity=".9">${caps.join("")}</g><g fill="url(#st-f)">${shine.join("")}</g>
</svg>`;
}

if (import.meta.url === `file://${process.argv[1]}`) console.log(svg());
