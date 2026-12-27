// The pieces the page tests and the pictures need, started on loopback ports of their own: the staging relay,
// a thin front in front of it (tools/relay-front.mjs, which can close a "country" or add room cards on demand),
// and the site with staging switched on.
//   const stack = await startStack();  stack.site  stack.relay  stack.second  await stack.mode({ region: true });  await stack.stop();
import { spawn } from "node:child_process";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { serve } from "./serve.mjs";
import { start as startFront } from "./relay-front.mjs";

const REPO = path.resolve(fileURLToPath(new URL("../../", import.meta.url)));
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

function freePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.once("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const p = s.address().port;
      s.close(() => resolve(p));
    });
  });
}

export async function startStack({ relayDir = process.env.FLOW_RELAY_DIR || path.join(REPO, "relay") } = {}) {
  const sitePort = await freePort();
  const child = spawn(process.execPath, [path.join(relayDir, "node", "staging.mjs"), "--port", "0", "--chat", "--second-address", "--origin", `http://localhost:${sitePort}`], { stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
  let out = "";
  let err = "";
  child.stderr.on("data", (d) => (err += d));
  const upstream = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`relay did not start: ${err}`)), 20_000);
    child.stdout.on("data", (d) => {
      out += d;
      const m = out.match(/staging relay on http:\/\/127\.0\.0\.1:(\d+)/);
      if (m && (/second stranger: http:\/\/127\.0\.0\.2:/.test(out) || /staging: no second address/.test(out))) {
        clearTimeout(timer);
        resolve(Number(m[1]));
      }
    });
    child.once("exit", (c) => {
      clearTimeout(timer);
      reject(new Error(`relay exited (${c}): ${err}`));
    });
  });
  const front = await startFront({ upstream });
  const relayPort = front.port;
  const site = await serve(sitePort, { stagingRelay: `http://127.0.0.1:${relayPort}` });
  return {
    front,
    relayPort,
    site: `http://localhost:${sitePort}`,
    relay: `http://127.0.0.1:${relayPort}`,
    second: `http://127.0.0.2:${relayPort}`,
    async mode(patch) {
      await fetch(`http://127.0.0.1:${relayPort}/__front`, { method: "POST", body: JSON.stringify(patch) });
    },
    async stop() {
      site.close();
      front.close();
      const done = new Promise((r) => child.once("exit", r));
      child.kill("SIGTERM");
      await Promise.race([done, wait(8000).then(() => child.kill("SIGKILL"))]);
    },
  };
}
