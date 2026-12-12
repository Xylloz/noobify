// The share card's frame: nothing cut at its edges. Runs site/tools/og-card.mjs --check (the
// frame made and looked at, no browser, nothing written) on the home card's film and on two
// frames drawn here, and wants each refused or let through as it should be:
//   SHARP=/path/to/sharp node site/test-og-card.mjs        (needs ffmpeg for the film)
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const sharp = require(process.env.SHARP || "sharp");
const tool = fileURLToPath(new URL("./tools/og-card.mjs", import.meta.url));

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const dir = mkdtempSync(join(tmpdir(), "og-card-test-"));
try {
  // 4:3, black, white bands near its top and bottom: a 16:10 crop of it cuts them.
  const [W, H] = [800, 600];
  const bands = Buffer.alloc(W * H * 3, 0);
  for (let y = 0; y < H; y++) for (let x = 40; x < W - 40; x++) if ((y >= 20 && y < 80) || (y >= 520 && y < 580)) bands.fill(255, (y * W + x) * 3, (y * W + x) * 3 + 3);
  await sharp(bands, { raw: { width: W, height: H, channels: 3 } }).png().toFile(join(dir, "bands.png"));
  // 16:10, a grey card in the middle, its edges see-through white: nothing is cut.
  const [w, h] = [1280, 800];
  const clear = Buffer.alloc(w * h * 4, 255);
  for (let i = 0; i < w * h; i++) clear[i * 4 + 3] = 0;
  for (let y = 100; y < 700; y++) for (let x = 100; x < 1180; x++) clear.fill(120, (y * w + x) * 4, (y * w + x) * 4 + 3), (clear[(y * w + x) * 4 + 3] = 255);
  await sharp(clear, { raw: { width: w, height: h, channels: 4 } }).png().toFile(join(dir, "clear.png"));

  const run = (args) => {
    try {
      execFileSync(process.execPath, [tool, "--check", "1", ...args], { stdio: "pipe", windowsHide: true });
      return { code: 0, said: "" };
    } catch (e) {
      return { code: e.status, said: String(e.stderr) };
    }
  };
  const cases = [
    ["the home card's own crop", [], null],
    ['the old crop that showed "AY" at the left', ["--focus", "0.442,0.486", "--span", "0.736"], ["left", "right"]],
    ["a box that cuts the lyrics at its bottom", ["--box", "0.0172,0.1167,0.7422,0.50"], ["bottom"]],
    ["a narrow box that cuts the film at its left and right", ["--box", "0.15,0.1167,0.40,0.7278"], ["left", "right"]],
    ["a box taller than the player", ["--box", "0.0172,0.1167,0.7422,0.80"], ["bottom"]],
    ["a 4:3 frame with bands a 16:10 crop cuts", ["--frame", join(dir, "bands.png"), "--focus", "0.5,0.5"], ["top", "bottom"]],
    ["see-through edges, whole box", ["--frame", join(dir, "clear.png"), "--box", "0,0,1,1"], null],
    ["see-through edges, 16:10 crop", ["--frame", join(dir, "clear.png"), "--focus", "0.5,0.5"], null],
  ];
  for (const [what, args, edges] of cases) {
    const { code, said } = run(args);
    if (!edges) check(code === 0, `${what}: let through (exit ${code}${said ? ", " + said.trim() : ""})`);
    else check(code === 1 && edges.every((e) => said.includes(e)), `${what}: refused at its ${edges.join(" and ")} edge (exit ${code}: ${said.trim() || "nothing said"})`);
  }
} finally {
  rmSync(dir, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
