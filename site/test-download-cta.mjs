// Checks the home page's download CTA hierarchy and Chrome .crdownload helper hint:
// - Primary Windows .exe installer CTA points to /download in both .hero and #download;
// - Portable .zip option is styled smaller underneath the primary CTA and points to /releases;
// - macOS & Linux options remain intact and readable;
// - A crisp 1-line helper hint under the download CTA explains Chrome's .crdownload pause (Ctrl+J -> Keep);
// - Rendered DOM checks (desktop 1280x720 + mobile 390x844) confirm visual hierarchy, visibility, and zero overflow.
//   PLAYWRIGHT=/path/to/playwright-core node site/test-download-cta.mjs
import http from "node:http";
import { readFile, stat } from "node:fs/promises";
import { readFileSync } from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const here = (rel) => new URL(rel, import.meta.url);
const pubDir = here("./public/").pathname;

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) (passed++, console.log("ok  ", what));
  else (failed++, console.error("FAIL", what));
};

const html = readFileSync(here("./public/index.html"), "utf8");
const heroHtml = (/<section class="hero"[\s\S]*?<\/section>/.exec(html) || [""])[0];
const getHtml = (/<section class="get" id="download"[\s\S]*?<\/section>/.exec(html) || [""])[0];

// Static HTML & route assertions
const dlBtnRe = /<a class="btn btn-lg dl" href="\/download">(?:(?!<\/a>)[\s\S])*?\.exe(?:(?!<\/a>)[\s\S])*?<\/a>/i;
const dlAltRe = /<p class="dl-alt">(?:(?!<\/p>)[\s\S])*?href="\/releases"(?:(?!<\/p>)[\s\S])*?Portable(?:(?!<\/p>)[\s\S])*?\.zip(?:(?!<\/p>)[\s\S])*?<\/p>/i;
const dlHintRe = /<p class="dl-hint">(?:(?!<\/p>)[\s\S])*?\.crdownload(?:(?!<\/p>)[\s\S])*?Ctrl\+J(?:(?!<\/p>)[\s\S])*?Keep(?:(?!<\/p>)[\s\S])*?<\/p>/i;
check(dlBtnRe.test(heroHtml), "hero: primary /download CTA explicitly names .exe installer");
check(dlBtnRe.test(getHtml), "#download: primary /download CTA explicitly names .exe installer");
check(dlAltRe.test(heroHtml), "hero: secondary portable .zip option links to /releases");
check(dlAltRe.test(getHtml), "#download: secondary portable .zip option links to /releases");
check(dlHintRe.test(heroHtml), "hero: .crdownload / Ctrl+J -> Keep helper hint is present");
check(dlHintRe.test(getHtml), "#download: .crdownload / Ctrl+J -> Keep helper hint is present");
check(/href="#platforms"[^>]*>macOS &amp; Linux<\/a>/.test(heroHtml), "hero: macOS & Linux option remains intact");
check(/href="https:\/\/github\.com\/Xylloz\/noobify-releases\/releases\/latest"/.test(getHtml), "#download: macOS & Linux GitHub link remains intact");

const css = readFileSync(here("./public/css/noobify.css"), "utf8");
check(/\.dl\s+small\s*\{[^}]*opacity:\s*1\b/.test(css), "css: .dl small sets opacity: 1 for full contrast on accent fill");
check(/@media\s*\(max-width:\s*767px\)\s*and\s*\(hover:\s*none\)\s*and\s*\(pointer:\s*coarse\)\s*\{[^}]*\.dl-hint\s*\{\s*display:\s*none\b/.test(css), "css: touch-phone media block hides .dl-hint everywhere");

// Rendered DOM assertions via Playwright (when available)
let pw = null;
try {
  pw = require(process.env.PLAYWRIGHT || "playwright");
} catch {
  if (process.env.REQUIRE_DOM === "1") {
    check(false, "Playwright module could not be loaded (REQUIRE_DOM=1)");
  }
}

if (pw) {
  const MIME = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".webp": "image/webp",
    ".avif": "image/avif",
    ".woff2": "font/woff2",
    ".ico": "image/x-icon",
    ".webmanifest": "application/manifest+json",
  };
  const server = http.createServer(async (req, res) => {
    const urlPath = (req.url || "/").split("?")[0];
    let rel = decodeURIComponent(urlPath);
    if (rel.endsWith("/")) rel += "index.html";
    const full = path.resolve(pubDir, "." + rel);
    if (!full.startsWith(path.resolve(pubDir))) {
      res.writeHead(403);
      return res.end();
    }
    try {
      const st = await stat(full);
      const target = st.isDirectory() ? path.join(full, "index.html") : full;
      const data = await readFile(target);
      const ext = path.extname(target).toLowerCase();
      res.writeHead(200, { "content-type": MIME[ext] || "application/octet-stream" });
      res.end(data);
    } catch {
      res.writeHead(404);
      res.end("Not found");
    }
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await pw.chromium.launch({
    executablePath: process.env.CHROMIUM || undefined,
    args: ["--no-sandbox", "--mute-audio"],
  });

  try {
    for (const [label, vp] of [
      ["desktop 1280x720", { width: 1280, height: 720 }],
      ["mobile 390x844", { width: 390, height: 844 }],
    ]) {
      const ctx = await browser.newContext({ viewport: vp, deviceScaleFactor: 1 });
      await ctx.route(/^https?:\/\/(?!127\.0\.0\.1)/, (route) => route.abort());
      const page = await ctx.newPage();
      const errs = [];
      page.on("pageerror", (e) => errs.push(String(e)));
      await page.goto(origin + "/", { waitUntil: "load" });
      await page.evaluate(async () => {
        await document.fonts.ready;
        document.querySelectorAll(".reveal").forEach((el) => el.classList.add("seen"));
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      });

      const report = await page.evaluate(() => {
        const inspect = (rootSel) => {
          const root = document.querySelector(rootSel);
          const dl = root?.querySelector('a.btn.dl[href="/download"]');
          const alt = root?.querySelector(".dl-alt");
          const altLink = alt?.querySelector('a[href="/releases"]');
          const hint = root?.querySelector(".dl-hint");
          const box = (el) => (el ? el.getBoundingClientRect().toJSON() : null);
          const fs = (el) => (el ? parseFloat(getComputedStyle(el).fontSize) : 0);
          const dlSmall = dl?.querySelector("small");
          return {
            dlText: dl?.textContent?.replace(/\s+/g, " ").trim() || "",
            dlRect: box(dl),
            dlFontSize: fs(dl),
            dlSmallOpacity: dlSmall ? parseFloat(getComputedStyle(dlSmall).opacity) : 0,
            altText: alt?.textContent?.replace(/\s+/g, " ").trim() || "",
            altRect: box(alt),
            altFontSize: fs(alt),
            altHref: altLink?.getAttribute("href") || "",
            hintText: hint?.textContent?.replace(/\s+/g, " ").trim() || "",
            hintRect: box(hint),
            hintFontSize: fs(hint),
          };
        };
        const macBtn = document.querySelector('.hero a.btn-quiet[href="#platforms"]');
        return {
          overflow: document.documentElement.scrollWidth - window.innerWidth,
          hero: inspect(".hero"),
          get: inspect("#download"),
          macVisible: macBtn ? macBtn.getBoundingClientRect().height > 0 : false,
        };
      });

      check(errs.length === 0 && report.overflow <= 0, `${label}: zero page errors and zero horizontal overflow (overflow=${report.overflow})`);

      for (const [sec, data] of [["hero", report.hero], ["#download", report.get]]) {
        check(
          data.dlRect && data.dlRect.height >= 44 && /\.exe\b/i.test(data.dlText) && data.dlSmallOpacity === 1,
          `${label} ${sec}: primary .exe CTA visible, >=44px tall, and .exe badge opacity=1 ("${data.dlText}")`,
        );
        check(
          data.altRect && data.altRect.height > 0 && data.altHref === "/releases" && /portable/i.test(data.altText) && /\.zip\b/i.test(data.altText) && data.altFontSize < data.dlFontSize && data.altRect.top >= data.dlRect.bottom - 1,
          `${label} ${sec}: portable .zip option sits smaller underneath primary CTA (${data.altFontSize}px < ${data.dlFontSize}px)`,
        );
        check(
          data.hintRect && data.hintRect.height > 0 && /\.crdownload/i.test(data.hintText) && /Ctrl\+J/i.test(data.hintText) && /Keep/i.test(data.hintText) && data.hintRect.top >= data.dlRect.bottom - 1,
          `${label} ${sec}: .crdownload / Ctrl+J -> Keep hint visible under CTA`,
        );
      }

      if (vp.width >= 768) {
        check(report.macVisible, `${label} hero: macOS & Linux option remains visible`);
      }

      await ctx.close();
    }
  } finally {
    await browser.close();
    server.close();
  }
}

console.log(failed ? `${passed} ok, ${failed} failed` : `all ${passed} ok`);
process.exit(failed ? 1 : 0);
