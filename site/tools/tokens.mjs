// Writes site/public/css/tokens.css and live-tokens.css from relay/src/brand.js, the one place noobify's
// web colours are written (site/test-brand.mjs fails while a file differs):
//   node site/tools/tokens.mjs
import { writeFileSync } from "node:fs";
import { siteTokensCss, liveTokensCss } from "../../relay/src/brand.js";

for (const [file, css] of [["tokens.css", siteTokensCss()], ["live-tokens.css", liveTokensCss()]]) {
  const to = new URL(`../public/css/${file}`, import.meta.url);
  writeFileSync(to, css);
  console.log("wrote", to.pathname);
}
