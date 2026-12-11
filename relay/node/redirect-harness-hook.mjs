// Module loader hook that redirects ./test-v060-harness.mjs -> ./node/real-runtime-harness.mjs
// so all 16 existing v0.6.0 test suites (476 checks) run unmodified on the real runtime.mjs!
import { register } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const targetUrl = pathToFileURL(path.join(__dirname, "real-runtime-harness.mjs")).href;

const hookSource = `
export async function resolve(specifier, context, nextResolve) {
  if (specifier.endsWith("test-v060-harness.mjs")) {
    return { url: ${JSON.stringify(targetUrl)}, shortCircuit: true };
  }
  return nextResolve(specifier, context);
}
`;

register("data:text/javascript," + encodeURIComponent(hookSource));
