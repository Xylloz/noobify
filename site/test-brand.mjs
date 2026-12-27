// noobify's one look on the web, checked with no browser and no network:
//   node site/test-brand.mjs
// - every colour relay/src/brand.js takes from the app is what src/theme.rs says now,
// - /css/tokens.css is what brand.js makes, and the pages' theme lists agree with it,
// - every pair of colours the pages draw words in reads at 4.5:1 in every theme,
// - the three old looks are gone (site.css, design d, the relay's purple glass),
// - the pages say nothing they can't back up (platforms, the phone, what's coming),
// - and nothing private (paths, addresses, emails; names are checked outside this
//   repository) is in what's public.
// site/tools/shots.mjs measures the same on the drawn pages, in a browser.
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { THEMES, IDS, DEFAULT, tokens, siteTokensCss, liveTokensCss, chatTokens, contrast, over, rootVars } from "../relay/src/brand.js";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};
const root = new URL("../", import.meta.url);
const read = (f) => readFileSync(new URL(f, root), "utf8").replace(/\r\n/g, "\n");

// ---- The app's colours (src/theme.rs). ---------------------------------------------------
{
  const rs = read("src/theme.rs");
  const rgb = (s) => s.split(",").map((n) => +n.trim());
  const colour = (v) => {
    let m = /^c\(([^)]+)\)$/.exec(v.trim());
    if (m) return rgb(m[1]);
    m = /^rgba\(\[([^\]]+)\],\s*(\d+)\)$/.exec(v.trim());
    if (m) return [...rgb(m[1]), +m[2]];
    return null;
  };
  for (const t of THEMES) {
    const m = new RegExp(`const ${t.id.toUpperCase()}: Palette = Palette \\{([^}]+)\\};`).exec(rs);
    check(!!m, `${t.name}: src/theme.rs still has its palette`);
    if (!m) continue;
    const fields = Object.fromEntries([...m[1].matchAll(/(\w+): (c\([^)]*\)|rgba\(\[[^\]]*\], \w+\))/g)].map((f) => [f[1], f[2]]));
    // (Midnight's lit tile names a constant: its tile is what the pages use.)
    for (const k of ["bg", "tile", "border", "hover", "text", "dim", "accent", "accent2"]) {
      const app = colour(fields[k] || "");
      const ours = t[k].length === 4 && app && app.length === 3 ? t[k].slice(0, 3) : t[k];
      const same = app && JSON.stringify(app) === JSON.stringify(ours) && (t[k].length === 3 || app.length === 4 || t[k][3] === 255);
      check(same, `${t.name}'s ${k} is theme.rs's ${fields[k]}`);
    }
  }
  // The seven are themes the app has.
  check(THEMES.length === 7, `brand.js defines all 7 web themes (${THEMES.length})`);
  for (const t of THEMES) check(new RegExp(`Theme \\{ n: \\d+, name: "${t.name}"`).test(rs), `${t.name} is a theme in the app`);
  check(DEFAULT === "midnight" && IDS[0] === "midnight", "Midnight is the pages' own, and first");
}

// ---- One token file. ----------------------------------------------------------------------
{
  check(read("site/public/css/tokens.css") === siteTokensCss(), "site/public/css/tokens.css is what brand.js makes (run node site/tools/tokens.mjs)");
  check(read("site/public/css/live-tokens.css") === liveTokensCss(), "site/public/css/live-tokens.css is what brand.js makes (run node site/tools/tokens.mjs)");
  {
    // between them the two files hold every token of every theme, once
    const want = THEMES.map((t) => [...tokens(t), ...chatTokens(t)].map(([k, v]) => `--${k}: ${v};`).sort().join(" "));
    const both = siteTokensCss() + liveTokensCss();
    const got = THEMES.map((t) => [...both.matchAll(/^([^{}\n]*)\{([^{}]*)\}/gm)].filter((m) => m[1].includes(`data-theme="${t.id}"`)).flatMap((m) => m[2].match(/--[a-z0-9-]+: [^;]+;/g)).sort().join(" "));
    check(got.every((g, i) => g === want[i]), "the two token files together are every theme's tokens, each once");
  }
  // The live pages wear all seven; the marketing pages six of them, Light left out. Each side has its own scripts.
  const SITE_IDS = IDS.filter((id) => id !== "light");
  const themeJs = read("site/public/js/live/theme-head.js");
  const list = JSON.parse((/var themes = (\[[^\]]+\])/.exec(themeJs) || [])[1] || "[]");
  check(JSON.stringify(list) === JSON.stringify(IDS), "the live pages' head script knows the same seven, in order");
  const siteList = JSON.parse((/var themes = (\[[^\]]+\])/.exec(read("site/public/js/theme.js")) || [])[1] || "[]");
  check(SITE_IDS.length === 6 && JSON.stringify(siteList) === JSON.stringify(SITE_IDS), "the marketing pages' head script knows its six, in order");
  for (const [f, want, how] of [["live/theme-menu.js", IDS, "the same seven"], ["noobify.js", SITE_IDS, "its six"]]) {
    const names = /const names = \{([^}]+)\}/.exec(read(`site/public/js/${f}`));
    check(names && JSON.stringify([...names[1].matchAll(/(\w+):/g)].map((m) => m[1])) === JSON.stringify(want), `${f} knows ${how}, in order`);
  }
  const css = read("site/public/css/noobify.css");
  const liveCss = read("site/public/css/live.css");
  for (const t of THEMES) {
    const want = Object.fromEntries(tokens(t));
    const live = new RegExp(`\\.sw-${t.id} \\{ --s1: (#[0-9a-f]{6}); --s2: (#[0-9a-f]{6}); \\}`).exec(liveCss);
    check(live && live[1] === want.bg && live[2] === want.accent, `${t.name}'s swatch on the live pages is its ground and accent`);
    const m = new RegExp(`\\.sw-${t.id} \\{ --s1: (#[0-9a-f]{6}); --s2: (#[0-9a-f]{6}); --s3: (#[0-9a-f]{6}); \\}`).exec(css);
    if (SITE_IDS.includes(t.id)) check(m && m[1] === want.bg && m[2] === want.accent && m[3] === want["accent-2"], `${t.name}'s swatch is its ground and two accents`);
    else check(!m, `${t.name} has no swatch on the marketing pages`);
  }
  for (const page of ["index.html", "privacy.html", "404.html", "ios/index.html", "ios/support.html", "ios/privacy.html"]) {
    const html = read(`site/public/${page}`);
    const order = [...html.matchAll(/data-wear="(\w+)"/g)].map((m) => m[1]);
    const menus = (html.match(/class="theme-list"/g) || []).length + (html.match(/class="swatches"/g) || []).length;
    check(menus > 0 && order.length === SITE_IDS.length * menus && order.every((id, i) => id === SITE_IDS[i % SITE_IDS.length]), `${page}: its switchers list the six in order`);
    check(html.includes('<link rel="stylesheet" href="/css/tokens.css">\n<link rel="stylesheet" href="/css/noobify.css">') && !html.includes("/css/themes.css") && html.indexOf('<script src="/js/theme.js"></script>') < html.indexOf("<body"), `${page}: wears tokens.css and noobify.css, not the live pages' themes.css, its theme set in the head before the body`);
    check(html.includes('<meta name="theme-color" content="#000000">') && html.includes('<meta name="color-scheme" content="dark">'), `${page}: Midnight's black for the browser's own colours`);
  }
  for (const page of ["index.html", "rooms.html", "radio.html", "duet.html"]) {
    const order = [...read(`site/public/live/${page}`).matchAll(/data-wear="(\w+)"/g)].map((m) => m[1]);
    check(JSON.stringify(order) === JSON.stringify(IDS), `live/${page}: its switcher lists the seven in order`);
  }
  // The relay's pages carry the same tokens in their own <style>, needing nothing from the site.
  const vars = rootVars();
  for (const f of ["page.js", "releases.js", "discord.js"]) {
    const src = read(`relay/src/${f}`);
    check(src.includes("rootVars()") || src.includes("style(null)") || src.includes("${SHELL_CSS}"), `relay/src/${f}: its page wears brand.js's tokens`);
  }
  // (shell.js: the bar and the six themes the party, song, playlist and releases pages share.)
  check(read("relay/src/shell.js").includes("${tokensCss()}"), "relay/src/shell.js: every theme's tokens, from brand.js");
  check(vars.includes("--bg: #000000;") && vars.includes("--accent: #606ef5;"), "and they are Midnight's");
  // Every custom property the relay's pages use is one brand.js defines, or one the page
  // sets itself: an old name (such as --line) would draw nothing.
  for (const f of ["page.js", "lists.js", "releases.js", "discord.js", "shell.js"]) {
    const src = read(`relay/src/${f}`);
    const unknown = [...new Set([...src.matchAll(/var\((--[a-z0-9-]+)/g)].map((m) => m[1]))].filter((v) => !vars.includes(`${v}:`) && !src.includes(`${v}:`));
    check(unknown.length === 0, `relay/src/${f}: every var() it uses is defined${unknown.length ? ": not " + unknown.join(", ") : ""}`);
  }
}

// ---- Contrast of every pair the pages draw words in (including glass & cover scrims). ---
{
  const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const parseRgba = (s) => {
    const m = /rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)/.exec(s || "");
    return m ? [+m[1], +m[2], +m[3], Math.round((m[4] !== undefined ? +m[4] : 1) * 255)] : null;
  };
  for (const t of THEMES) {
    const k = Object.fromEntries(tokens(t));
    const glass = parseRgba(k["surface-glass"]);
    const scrim = parseRgba(k.scrim);
    const scrimStrong = parseRgba(k["scrim-strong"]);
    const grounds = {
      bg: hex(k.bg),
      "bg-alt": hex(k["bg-alt"]),
      tile: hex(k.tile),
      hover: hex(k.hover),
      "tile over bg": over(t.tile, t.bg),
      ...(glass ? { "glass over bg": over(glass, t.bg) } : {}),
    };
    const words = ["text", "dim", "accent-ink", "accent-2-ink", "yes", "no", "catch"];
    const low = [];
    for (const w of words) for (const [g, c] of Object.entries(grounds)) {
      const r = contrast(hex(k[w]), c);
      if (r < 4.5) low.push(`${w} on ${g} ${r.toFixed(2)}`);
    }
    for (const [name, layer] of [["scrim", scrim], ["scrim-strong", scrimStrong]]) {
      if (!layer) continue;
      for (const [coverName, coverRgb] of [["white cover", [255, 255, 255]], ["black cover", [0, 0, 0]]]) {
        const g = over(layer, coverRgb);
        for (const w of ["text", "dim", "accent-ink", "accent-2-ink"]) {
          const r = contrast(hex(k[w]), g);
          if (r < 4.5) low.push(`${w} on ${name} over ${coverName} ${r.toFixed(2)}`);
        }
      }
    }
    const onAccent = contrast(hex(k["on-accent"]), hex(k.accent));
    if (onAccent < 4.5) low.push(`on-accent on accent ${onAccent.toFixed(2)}`);
    const onLarge = contrast(hex(k["on-accent-large"]), hex(k.accent));
    if (onLarge < 3) low.push(`on-accent-large on accent ${onLarge.toFixed(2)} (large text needs 3:1)`);
    check(low.length === 0, `${t.name}: every word colour reads at 4.5:1 on every ground and cover scrim${low.length ? ": " + low.join(", ") : ""}`);
  }
}

// ---- The old looks are gone. --------------------------------------------------------------
{
  check(!existsSync(new URL("site/public/css/site.css", root)) && !existsSync(new URL("site/public/js/site.js", root)) && !existsSync(new URL("site/public/v/d/d.css", root)) && !existsSync(new URL("site/public/v/d/d.js", root)), "site.css, site.js and design d's files are gone");
  const files = [
    ...readdirSync(new URL("site/public/", root), { recursive: true }).map((f) => `site/public/${String(f).replace(/\\/g, "/")}`).filter((f) => /\.(html|css|js|txt|xml|webmanifest)$/.test(f) && !f.startsWith("site/public/demos/")),
    ...readdirSync(new URL("relay/src/", root)).map((f) => `relay/src/${f}`).filter((f) => f.endsWith(".js")),
  ];
  const OLD = [
    [/\/css\/site\.css|\/js\/site\.js|\/v\/d\/|d\.css\b/, "a link to an old stylesheet or script"],
    [/#0d0c12|#b48cff|#6fc8ff|rgba\(22,\s*20,\s*30|rgba\(180,\s*140,\s*255|--a1\b|--a2\b|--faint\b/i, "the relay's purple glass"],
    [/["'-]skyline\b|\bskyline:|Skyline(?:'s| theme)|>Skyline<|catzz|#0b0d15|#ecb870/, "the Skyline theme"],
    [/prefers-color-scheme:\s*light/, "a light look that no theme here has"],
  ];
  for (const [re, what] of OLD) {
    // (clips.js still serves the clips gallery's light takes.)
    const hits = files.filter((f) => f !== "site/public/js/clips.js" && re.test(read(f)));
    check(hits.length === 0, `no ${what} left${hits.length ? ": " + hits.join(", ") : ""}`);
  }
}

// ---- What the pages say, they can back up. --------------------------------------------------
{
  const home = read("site/public/index.html");
  const text = (h) => h.replace(/<[^>]+>/g, " ").replace(/&amp;/g, "&").replace(/\s+/g, " ");
  const all = ["site/public/index.html", "site/public/privacy.html", "site/public/llms.txt", "README.md"].map(read).join("\n");
  // (The privacy page says "no third-party tracking": true, beside the counting it spells out.)
  const claims = ["site/public/index.html", "site/public/privacy.html", "site/public/llms.txt", "README.md"].map(read).join("\n");
  check(!/private beta|TestFlight|on Android/i.test(all) && !/\bApp Store\b|\bGoogle Play\b/.test(all), "no phone app is said to be out, in a beta or on a store");
  check(text(home).includes("iPhone app in development") && /no public build/i.test(text(home)), "the phone is in development, with no public build");
  check(!/zero[- ]knowledge|zero tracking|no tracking|100% private|virus[- ]free|safe because/i.test(claims), "no claim stronger than the code: not zero-knowledge, not 'no tracking' (the relay counts), not 'safe because'");
  check(/Linux x86_64[^<]*glibc 2\.39/.test(home) && /unsigned preview/.test(home) && /Windows 10 &amp; 11/.test(home), "the platforms as they are: Windows the main build, macOS an unsigned preview, Linux on glibc 2.39+");
  const liveLinks = [...new Set([...home.matchAll(/href="(\/live[^"]*)"/g)].map((m) => m[1]))];
  check(liveLinks.join() === "/live/" && !/\d+\s*(listeners|people|rooms)/i.test(home), "the home page links the live pages once, at their door (/live/), with no fabricated counts");
  check(/Update checks are counted once a day per address/.test(home) && /to count downloads and update checks as plain numbers/.test(home), "the page says the relay counts update checks and downloads");
  check(home.includes('href="/download"') && home.includes('href="https://github.com/Xylloz/noobify-releases/releases/latest"') && home.includes('href="https://github.com/Xylloz/noobify"'), "the download, the macOS and Linux files and the source are all linked");
  check(/Get-FileHash/.test(home) && /shasum -a 256/.test(home) && /sha256sum/.test(home) && home.includes('href="/releases"'), "how to check a file's SHA-256, against where the releases publish it");
  check(!/virustotal\.com/i.test(home) && /A few engines can flag a new program just for being unsigned/.test(home), "VirusTotal: no scan claimed on the page, the lookup on /releases, its limits said");
  check(home.includes('id="verify"') && home.includes('href="#verify"'), "the warning's explanation is linked from the hero and beside the download");
  // Everything the app sends that the relay keeps, on the privacy page: shared stats cards
  // and recaps (relay/src/cards.js: /c/ and /r/, a day to 30 days, Delete link), a linked
  // phone's sealed library (relay/src/sync.js, 30 days after the last change), a friend's
  // stats in a party, and NetEase beside LRCLIB for lyrics (src/netease.rs).
  const privacy = read("site/public/privacy.html");
  check(/\/c\/…/.test(privacy) && /\/r\/…/.test(privacy) && /24 hours, 7 days[^.]*30 days/.test(privacy) && /Delete link/.test(privacy), "the privacy page says what a shared stats card or recap holds, for how long, and how to delete it");
  check(/Link Phone/.test(privacy) && /30 days after the last change/.test(privacy) && /opens your stats card/.test(privacy) && /NetEase/.test(privacy), "the privacy page names the phone sync, stats shown in a party, and NetEase's lyrics");
  check(/Your files stay on your PC and are never uploaded\./.test(privacy) && /For your own files, a link carries only title, artists and length, and only if you turn that on\./.test(privacy) && !/left out of the link/.test(privacy), "the privacy page says files stay on your PC and local file title, artists and length go in a playlist link only if turned on");
}

// ---- The iPhone pages speak of the iPhone app alone. ----------------------------------------
// Everything under site/public/ios/, its header, footer, share card, structured data and
// links included: no word of the desktop app's online sources or its downloads, and no
// link to its source. And nothing said that the app's code doesn't back yet: no store, no
// beta to join, no Lock Screen or AirPods controls, no list of formats, no "nothing
// collected" (see the claims in the pages' commit).
{
  const FOREIGN = /yt-dlp|youtube|soundcloud|spotify|apple music|deezer|tidal|bandcamp|amazon music|pandora|qobuz|download|\bstream(s|ing|ed)?\b|export folder|github\.com\/Xylloz\/noobify|href="\/releases/i;
  const UNBACKED = /\bApp Store\b|TestFlight|available now|out now|join the beta|lock ?screen|airpods|\b(mp3|flac|alac|aac|wav|ogg|opus|m4a)\b|no data (is )?collected|collects? no data|no analytics|no tracking/i;
  // A day, month or year said for the app (the privacy page's "Last updated" line aside).
  const MONTH = "(january|february|march|april|may|june|july|august|september|october|november|december)";
  const WHEN = new RegExp(`\\b${MONTH}\\s+\\d|\\b\\d{1,2}(st|nd|rd|th)?\\s+${MONTH}\\b|` + /\b(19|20)\d\d\b|\bQ[1-4]\b|\b(this|next) (spring|summer|autumn|fall|winter|year|month)\b|\bships?\b|\blaunch(es|ing)?\b|coming soon|release date/.source, "i");
  const dir = new URL("site/public/ios/", root);
  const pages = existsSync(dir) ? readdirSync(dir, { recursive: true }).map((f) => `site/public/ios/${String(f).replace(/\\/g, "/")}`).filter((f) => !f.endsWith("/")) : [];
  check(["index.html", "support.html", "privacy.html"].every((f) => pages.includes(`site/public/ios/${f}`)), `the three iPhone pages are there (${pages.length} files under site/public/ios/)`);
  const said = (f) => (/\.(html|txt|xml|css|js|json|svg)$/.test(f) ? read(f) : "");
  const foreign = pages.filter((f) => FOREIGN.test(said(f))).map((f) => `${f}: ${said(f).match(FOREIGN)[0]}`);
  check(pages.length > 0 && foreign.length === 0, `no page under site/public/ios/ names yt-dlp, a streaming service, downloads, streaming, Export folder, /releases or the desktop source${foreign.length ? ": " + foreign.join(", ") : ""}`);
  const unbacked = pages.filter((f) => UNBACKED.test(said(f))).map((f) => `${f}: ${said(f).match(UNBACKED)[0]}`);
  const dated = pages.filter((f) => f.endsWith(".html") && WHEN.test(read(f).replace(/<p class="small">Last updated [^<]*<\/p>/, ""))).map((f) => `${f}: ${read(f).replace(/<p class="small">Last updated [^<]*<\/p>/, "").match(WHEN)[0]}`);
  check(dated.length === 0, `the iPhone pages name no release date or time${dated.length ? ": " + dated.join(", ") : ""}`);
  check(unbacked.length === 0, `the iPhone pages claim no store, beta, Lock Screen or AirPods controls, formats or "nothing collected"${unbacked.length ? ": " + unbacked.join(", ") : ""}`);
  const html = pages.filter((f) => f.endsWith(".html")).map(read);
  check(html.length === 3 && html.every((h) => h.includes('<p class="state state-dev">In development</p>')), "each iPhone page says In development");
  // The one contact: support@noobify.xyz, a mailto link on the help and privacy pages, and no other address.
  const MAIL = '<a class="link" href="mailto:support@noobify.xyz">support@noobify.xyz</a>';
  const [support, privacyIos] = ["site/public/ios/support.html", "site/public/ios/privacy.html"].map((f) => (pages.includes(f) ? read(f) : ""));
  const addresses = [...new Set(html.flatMap((h) => [...h.matchAll(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[a-z]{2,}/g)].map((m) => m[0])))];
  check(support.includes(MAIL) && privacyIos.includes(MAIL) && addresses.join() === "support@noobify.xyz", `the help and privacy pages give support@noobify.xyz as a mailto link, and no other address (${addresses.join(", ") || "none"})`);
  check(!html.some((h) => /respon(d|se)|reply within|get back to you|\bhours?\b|business days?/i.test(h)), "nothing is promised about answering");
  // Syncing starts at Link Phone on the computer (src/sync.rs link(): the key made and the
  // library sent at once), not when a phone pairs: each page that speaks of it says so.
  const linkPhone = html.filter((h) => h.includes("Link Phone"));
  check(linkPhone.length === 3 && linkPhone.every((h) => /[Ss]yncing starts when you click Link Phone in Settings/.test(h) && !/unless you click Link Phone[^.]*pair|then come over|only if you turn it on/.test(h)), "the iPhone pages say syncing starts at Link Phone on the computer, not at pairing");
}

// ---- Nothing private in what's public. ----------------------------------------------------
{
  const files = [
    ...readdirSync(new URL("site/public/", root), { recursive: true }).map((f) => `site/public/${String(f).replace(/\\/g, "/")}`).filter((f) => /\.(html|css|js|txt|xml|webmanifest|svg)$|_headers$/.test(f)),
    ...["page.js", "lists.js", "releases.js", "discord.js", "brand.js", "shell.js"].map((f) => `relay/src/${f}`),
    "README.md",
    "site/tools/shots.mjs",
    "site/tools/serve.mjs",
    "site/test-brand.mjs",
  ];
  // People's and machines' own names are checked by a list kept out of this repository.
  const LEAKS = [
    /\/home\/[a-z]/,
    /[A-Z]:\\Users\\(?!\[user\]|Alice|<)/,
    /\bClaude(?![-A-Za-z])/,
    /ctx_[0-9a-f]{6}|task_[0-9a-f]{6}/,
    /[A-Za-z0-9._%+-]+@(?!example\.com)(?!noobify\.xyz\b)[A-Za-z0-9.-]+\.[a-z]{2,}|(?<![A-Za-z0-9._%+-])(?!support@noobify\.xyz\b)[A-Za-z0-9._%+-]+@noobify\.xyz\b/,
    /\b(10|192\.168|172\.(1[6-9]|2\d|3[01]))\.\d+\.\d+(\.\d+)?\b/,
  ];
  const hits = files.flatMap((f) => {
    const body = read(f);
    return LEAKS.filter((re) => re.test(body)).map((re) => `${f}: ${re}`);
  });
  check(hits.length === 0, `no private paths, addresses, emails or session ids in ${files.length} public files (names: a check kept outside the repository)${hits.length ? ": " + hits.join("; ") : ""}`);
}

console.log(failed ? `${failed} failed` : "all ok");
process.exit(failed ? 1 : 0);
