// The phone's own frames of the app: a crop of each picture and film the home page
// shows, on the part a phone can read (the video and its lyrics, the cover and the Stage,
// the party panel, the playlist, the crates), instead of the whole window shrunk to a
// third. Made from the desktop's files already in public/, so nothing is refilmed; the
// pages name them in <source media="(max-width: 767px)"> and /js/clips.js plays the
// films (NAME-p.mp4) on a phone in place of the -m ones.
//   SHARP=/path/to/node_modules/sharp node site/tools/phone_crops.mjs
// Films: H.264 High 3.1, yuv420p, moov first (faststart), no sound, so iOS Safari
// plays them inline; their posters are their first frame.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const sharp = require(process.env.SHARP || "sharp");
const pub = fileURLToPath(new URL("../public/", import.meta.url));
const at = (p) => join(pub, p);

// Each crop as [x, y, w, h] in the source's own pixels: 4:3 for the plate and the films
// (a full-width frame), 5:4 for the spotlights' pictures (cards in a row that scrolls).
const STILLS = [
  { from: "img/v6/now-midnight-2400.webp", box: [170, 124, 1500, 1125], ar: 4 / 3, to: "img/v6/now-midnight-p", widths: [720, 1080] },
  { from: "img/hero-ember-1600.webp", box: [94, 62, 1203, 902], ar: 4 / 3, to: "img/v6/now-ember-p", widths: [720, 1080] },
  { from: "img/v6/party-sakura-2560.webp", box: [949, 132, 1590, 1272], ar: 5 / 4, to: "img/v6/party-sakura-p", widths: [720, 1080] },
  { from: "img/v6/library-moss-2560.webp", box: [580, 139, 1200, 960], ar: 5 / 4, to: "img/v6/library-moss-p", widths: [720, 1080] },
  { from: "img/v6/crates-nord-1280.webp", box: [284, 71, 605, 484], ar: 5 / 4, to: "img/v6/crates-nord-p", widths: [605] },
];
const FILMS = [
  { from: "demos/theater-midnight.mp4", box: [250, 80, 720, 540], to: "demos/theater-midnight-p" },
  { from: "demos/video-ember.mp4", box: [120, 72, 848, 636], to: "demos/video-ember-p" },
  { from: "demos/theater-sakura.mp4", box: [250, 80, 720, 540], to: "demos/theater-sakura-p" },
  { from: "img/clips/hero-dark.mp4", box: [100, 67, 1213, 910], to: "img/clips/hero-dark-p" },
];
const FILM_W = 720;
const FILM_H = 540;

const check = ([, , w, h], ar = 4 / 3) => {
  if (Math.abs(w / h - ar) > 0.003) throw new Error(`not ${ar.toFixed(3)}: ${w}x${h}`);
};

async function still({ from, box, ar, to, widths }) {
  check(box, ar);
  const [left, top, width, height] = box;
  const cut = await sharp(at(from)).extract({ left, top, width, height }).toBuffer();
  for (const w of widths) {
    const img = sharp(cut).resize(w, Math.round(w / ar), { kernel: "lanczos3" });
    await img.clone().avif({ quality: 52, effort: 6 }).toFile(at(`${to}-${w}.avif`));
    await img.clone().webp({ quality: 80, effort: 6 }).toFile(at(`${to}-${w}.webp`));
  }
}

function film({ from, box, to }) {
  check(box);
  const [x, y, w, h] = box;
  const ff = (args) => execFileSync("ffmpeg", ["-v", "error", "-y", ...args], { stdio: "inherit", windowsHide: true });
  ff(["-i", at(from), "-vf", `crop=${w}:${h}:${x}:${y},scale=${FILM_W}:${FILM_H}:flags=lanczos,fps=30`, "-c:v", "libx264", "-profile:v", "high", "-level", "3.1", "-pix_fmt", "yuv420p", "-preset", "slow", "-crf", "27", "-g", "60", "-movflags", "+faststart", "-an", "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact", at(`${to}.mp4`)]);
  return to;
}

async function poster(to) {
  const dir = mkdtempSync(join(tmpdir(), "crop-"));
  try {
    const png = join(dir, "first.png");
    execFileSync("ffmpeg", ["-v", "error", "-y", "-i", at(`${to}.mp4`), "-frames:v", "1", png], { stdio: "inherit", windowsHide: true });
    await sharp(png).avif({ quality: 52, effort: 6 }).toFile(at(`${to}.avif`));
    await sharp(png).webp({ quality: 80, effort: 6 }).toFile(at(`${to}.webp`));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

for (const s of STILLS) await still(s);
for (const f of FILMS) await poster(film(f));
console.log(`${STILLS.length} stills and ${FILMS.length} films cropped for the phone`);
