// The home page kept calm, checked in a browser: no taller than 9,000 px at 1440, each
// feature spotlight with at most three callouts of at most 20 words, no list of
// chapters to jump between, and no lines drawn between or across the spotlights.
// site/tools/shots.mjs runs it; on its own, against any copy of the site:
//   PLAYWRIGHT=/path/to/node_modules/playwright node site/tools/calm.mjs http://localhost:8790
import { createRequire } from "node:module";

export const MOST_TALL = 9000;

// What the page says of itself, read in the page (`page.evaluate(MEASURE)`).
export const MEASURE = () => {
  const words = (t) => t.trim().split(/\s+/).filter(Boolean).length;
  const feats = document.getElementById("features");
  const spots = feats ? [...feats.querySelectorAll("article")] : [];
  // A callout: a term with its line, or an item of a list, outside the pictures.
  const calls = spots.map((a) => {
    const items = [...a.querySelectorAll("dt, li")].filter((e) => !e.closest("figure"));
    return {
      id: a.id,
      n: items.length,
      long: items.map((e) => (e.tagName === "DT" ? `${e.textContent} ${e.nextElementSibling?.textContent || ""}` : e.textContent)).map((t) => [words(t), t.trim().slice(0, 40)]).filter(([n]) => n > 20),
    };
  });
  // A chapter list: a list of links to places on this page, or numbered chapters (01, 02...).
  const chapters = feats
    ? [...feats.querySelectorAll("ol, ul")].filter((l) => l.querySelectorAll('a[href^="#"]').length >= 2).length +
      ([...feats.querySelectorAll("*")].filter((e) => !e.children.length && /^0\d$/.test(e.textContent.trim())).length >= 3 ? 1 : 0)
    : 0;
  // A divider: a line across (a thin box, or a drawn edge) at least 240 px long, other
  // than a picture's own frame.
  const lines = feats
    ? [...feats.querySelectorAll("*")].filter((e) => {
        if (e.closest("figure") || !e.checkVisibility()) return false;
        const r = e.getBoundingClientRect(), s = getComputedStyle(e);
        const edge = ["Top", "Bottom"].some((k) => parseFloat(s[`border${k}Width`]) >= 1 && s[`border${k}Style`] !== "none" && s[`border${k}Color`] !== "rgba(0, 0, 0, 0)");
        return r.width >= 240 && ((r.height > 0 && r.height <= 4 && s.backgroundColor !== "rgba(0, 0, 0, 0)") || edge || e.tagName === "HR");
      }).map((e) => e.className || e.tagName)
    : [];
  return { tall: document.documentElement.scrollHeight, spots: spots.length, calls, chapters, lines: [...new Set(lines)] };
};

// Each finding as `check` takes it: (ok, what).
export function verdicts(m) {
  return [
    [m.tall <= MOST_TALL, `the home page at 1440 is ${m.tall} px tall (no more than ${MOST_TALL})`],
    [m.spots >= 1 && m.calls.every((c) => c.n <= 3), `each feature spotlight has at most 3 callouts (${m.calls.map((c) => `${c.id}: ${c.n}`).join(", ")})`],
    [m.calls.every((c) => !c.long.length), `every callout is 20 words or fewer${m.calls.some((c) => c.long.length) ? ": " + m.calls.flatMap((c) => c.long.map(([n, t]) => `${n} words "${t}…"`)).slice(0, 4).join("; ") : ""}`],
    [m.chapters === 0, `the features have no chapter list (${m.chapters} found)`],
    [m.lines.length === 0, `no lines drawn between or across the spotlights${m.lines.length ? ": " + m.lines.slice(0, 6).join(", ") : ""}`],
  ];
}

export async function measure(browser, origin) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  await page.goto(origin + "/", { waitUntil: "networkidle" });
  await page.evaluate(() => document.querySelectorAll(".reveal").forEach((e) => e.classList.add("seen")));
  // (Measured with every picture in: a lazy one not yet loaded can be laid out shorter.)
  await page.evaluate(async () => {
    for (const i of document.images) {
      i.loading = "eager";
      try { await i.decode(); } catch {}
    }
  });
  await page.waitForTimeout(300);
  const m = await page.evaluate(MEASURE);
  await ctx.close();
  return m;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT || "playwright");
  const browser = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});
  const m = await measure(browser, process.argv[2] || "http://localhost:8790");
  let failed = 0;
  for (const [ok, what] of verdicts(m)) {
    console.log(ok ? "ok  " : "FAIL", what);
    if (!ok) failed++;
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
}
