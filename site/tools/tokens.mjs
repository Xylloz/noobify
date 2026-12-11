// Writes site/public/css/tokens.css from relay/src/brand.js, the one place noobify's
// web colours are written (site/test-brand.mjs fails while the file differs):
//   node site/tools/tokens.mjs
import { writeFileSync } from "node:fs";
import { tokensCss } from "../../relay/src/brand.js";

const to = new URL("../public/css/tokens.css", import.meta.url);
writeFileSync(to, tokensCss());
console.log("wrote", to.pathname);
