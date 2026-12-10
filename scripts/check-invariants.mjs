// Layers 1-3 deterministic invariant check: rules no test run would catch, because the
// code that breaks them still works, until the day it doesn't (a deadlock on one frame,
// a request that goes round offline mode, a link that opens a console, a host check a
// crafted address passes). Scans src/**/*.rs, production code only: a file that is a
// `#[cfg(test)] mod` of main.rs is skipped, and so is every item or statement under
// `#[cfg(test)]` (the tests module at the end of a file among them).
//
//   egui-nested-lock      no `ctx.*` / `ui.ctx().*` (nor `ui.input/memory/data/options...`)
//                         inside a `data_mut` / `memory_mut` / `input_mut` / `options_mut`
//                         closure: egui's context is one RwLock, and taking it again while
//                         that closure holds it for writing deadlocks the window
//   raw-http-client       no web client made outside src/http.rs (`ureq::get/post/agent(`,
//                         `Agent::new_with_*`, a `config_builder()` not handed straight to
//                         `http::agent_with`), and the relay connected to (`connect_async`)
//                         nowhere but src/along.rs: offline mode is kept to those two
//   raw-youtube           yt-dlp started (`("yt-dlp")`) or YouTube's hosts asked
//                         (`get("https://www.youtube.com/...")`, `youtubei/`, googlevideo)
//                         nowhere but src/youtube.rs, which paces and gates them
//   raw-open              rundll32 / ShellExecute / `open_link(` nowhere but src/remote.rs:
//                         every link opens through `remote::open_url`
//   substring-host        no `.contains("some.host/")`: a host is read from the address
//                         (`https://evil.example/?x=spotify.link/` contains one too)
//   raw-env               USERPROFILE / USERNAME / APPDATA / LOCALAPPDATA / NOOBIFY_* read
//                         only in src/args.rs and src/config.rs (`config::home_dir`,
//                         `config::user_name`, `args::var`), or under an explicit
//                         `#[cfg(windows)]`
//   tracked-junk          no *.log, *.rar or decisions.tsv in `git ls-files`
//
// Each existing exception is in ALLOWED below, anchored by (rule, file, anchor, count):
// one more of the same, or one fewer (stale), fails.
//
// Usage:
//   node scripts/check-invariants.mjs          check the repository
//   node scripts/check-invariants.mjs --prove  run in-memory mutation & regression self-tests

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");

export const ALLOWED = Object.freeze([
  // substring-host: each reviewed; they sort an address that already came from the
  // site itself or from yt-dlp's own answer, and none decides what is trusted or opened.
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'target.contains("soundcloud.com/")', count: 1, reason: "which extractor yt-dlp is pointed at; a wrong guess only fails to list" },
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'u.contains("youtube.com/") || u.contains("//soundcloud.com/")', count: 2, reason: "a channel link taken from yt-dlp's own JSON" },
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'find(|u| u.contains("//soundcloud.com/"))', count: 1, reason: "the page address in yt-dlp's own JSON for a track" },
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'filter(|u| u.contains("//soundcloud.com/"))', count: 4, reason: "a permalink in SoundCloud's own API answer" },
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'link.contains("//soundcloud.com/")', count: 1, reason: "a channel's link, from a listing, picks SoundCloud's or YouTube's way of listing it" },
  { rule: "substring-host", file: "src/kinship.rs", anchor: 'id.contains("//soundcloud.com/")', count: 1, reason: "a profile link MusicBrainz gave, sorted by platform for its label" },
  { rule: "substring-host", file: "src/main.rs", anchor: 'found.link.contains("//soundcloud.com/")', count: 1, reason: "a channel page's label (SoundCloud or YouTube), its link from the listing" },
  { rule: "substring-host", file: "src/views.rs", anchor: 'page.link.contains("//soundcloud.com/")', count: 1, reason: "a channel page's label (SoundCloud or YouTube), its link from the listing" },
  { rule: "substring-host", file: "src/said.rs", anchor: 'low.contains("last.fm")', count: 1, reason: "an error message's words, naming the service it came from" },
  { rule: "substring-host", file: "src/search.rs", anchor: 'id.contains("soundcloud.com")', count: 1, reason: "a search result's id, sorted by place for its label" },
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'url.contains("on.soundcloud.com/")', count: 1, reason: "short SoundCloud link handed to yt-dlp to resolve" },
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'url.contains("soundcloud.com/")', count: 3, reason: "how yt-dlp's answer for a pasted link is read (set or video)" },
  { rule: "substring-host", file: "src/youtube.rs", anchor: 'page.contains("soundcloud.com/")', count: 1, reason: "pages yt-dlp listed, sorted by site" },
  { rule: "substring-host", file: "src/art.rs", anchor: 'url.contains("scdn.co/image/")', count: 1, reason: "picks a cover size for an address from Spotify's API" },
  { rule: "substring-host", file: "src/art.rs", anchor: 'url.contains("sndcdn.com/")', count: 1, reason: "picks a cover size for an address from SoundCloud's API" },
  { rule: "substring-host", file: "src/views.rs", anchor: 'banner.contains("sndcdn.com/")', count: 1, reason: "a banner's aspect ratio, by where the picture came from" },
  { rule: "substring-host", file: "src/views.rs", anchor: 'url.contains("ytimg.com")', count: 1, reason: "a still is drawn cropped; the address is the art yt-dlp gave" },
  { rule: "substring-host", file: "src/probe.rs", anchor: 'what.contains("soundcloud.com/")', count: 1, reason: "the developer probe (--probe) choosing what to print" },
  // raw-env
  { rule: "raw-env", file: "src/youtube.rs", anchor: 'std::env::var_os("LOCALAPPDATA")', count: 1, reason: "winget's packages folder: Windows' own, unset elsewhere (an empty list)" },
  { rule: "raw-env", file: "src/update.rs", anchor: 'std::env::var("NOOBIFY_NO_STATS")', count: 1, reason: "the owner's silent stats opt-out, read in release builds (args::var is developer builds only)" },
]);

// ---- Lexing

// Rust source as two copies the length of the original, newlines kept: `code`, with
// comments and string/char literals blanked, and `text`, with comments blanked only.
export function lexRust(src) {
  const code = src.split("");
  const text = src.split("");
  const blankBoth = (i) => {
    if (src[i] !== "\n") code[i] = text[i] = " ";
  };
  const blankCode = (i) => {
    if (src[i] !== "\n") code[i] = " ";
  };
  let i = 0;
  while (i < src.length) {
    const ch = src[i];
    const next = src[i + 1];
    if (ch === "/" && next === "/") {
      while (i < src.length && src[i] !== "\n") blankBoth(i++);
      continue;
    }
    if (ch === "/" && next === "*") {
      let depth = 0;
      while (i < src.length) {
        if (src[i] === "/" && src[i + 1] === "*") {
          depth++;
          blankBoth(i++);
          blankBoth(i++);
        } else if (src[i] === "*" && src[i + 1] === "/") {
          depth--;
          blankBoth(i++);
          blankBoth(i++);
          if (depth === 0) break;
        } else blankBoth(i++);
      }
      continue;
    }
    const prevIdent = i > 0 && /[A-Za-z0-9_]/.test(src[i - 1]);
    // Raw strings: r"..", r#".."#, br#".."#
    if (!prevIdent && (ch === "r" || (ch === "b" && next === "r"))) {
      let k = ch === "b" ? i + 2 : i + 1;
      let hashes = 0;
      while (src[k] === "#") {
        hashes++;
        k++;
      }
      if (src[k] === '"') {
        const endSeq = '"' + "#".repeat(hashes);
        const endIdx = src.indexOf(endSeq, k + 1);
        const stop = endIdx < 0 ? src.length : endIdx + endSeq.length;
        while (i <= k) blankCode(i++);
        while (i < stop) blankCode(i++);
        continue;
      }
    }
    if (ch === '"' || (ch === "b" && next === '"' && !prevIdent)) {
      if (ch === "b") blankCode(i++);
      blankCode(i++);
      while (i < src.length) {
        if (src[i] === "\\") {
          blankCode(i++);
          if (i < src.length) blankCode(i++);
          continue;
        }
        if (src[i] === '"') {
          blankCode(i++);
          break;
        }
        blankCode(i++);
      }
      continue;
    }
    if (ch === "'") {
      if (next === "\\") {
        const end = src.indexOf("'", i + 2);
        if (end > i && end - i <= 12 && !src.slice(i, end).includes("\n")) {
          while (i <= end) blankCode(i++);
          continue;
        }
      } else if (next && next !== "\n" && src[i + 2] === "'") {
        blankCode(i++);
        blankCode(i++);
        blankCode(i++);
        continue;
      }
    }
    i++;
  }
  return { code: code.join(""), text: text.join("") };
}

function lineAt(src, index) {
  let line = 1;
  for (let i = 0; i < index && i < src.length; i++) if (src[i] === "\n") line++;
  return line;
}

function matching(code, open) {
  const pairs = { "(": ")", "[": "]", "{": "}" };
  const close = pairs[code[open]];
  let depth = 0;
  for (let i = open; i < code.length; i++) {
    if (code[i] === code[open]) depth++;
    else if (code[i] === close && --depth === 0) return i;
  }
  return code.length;
}

// Where the item or statement an attribute at `at` (its `#`) applies to ends: past any
// further attributes, to the `;` that ends it at its own depth, or to the `}` closing
// its block when nothing that carries it on (`;`, `.`, `?`, `else`) follows.
export function attributeSpan(code, at) {
  let i = code.indexOf("]", at);
  i = matching(code, code.indexOf("[", at)) + 1;
  for (;;) {
    while (i < code.length && /\s/.test(code[i])) i++;
    if (code[i] === "#" && code[i + 1] === "[") i = matching(code, i + 1) + 1;
    else break;
  }
  let depth = 0;
  for (; i < code.length; i++) {
    const c = code[i];
    if (c === "(" || c === "[") depth++;
    else if (c === ")" || c === "]") {
      if (depth === 0) return i;
      depth--;
    } else if (c === "{") {
      const close = matching(code, i);
      if (depth === 0) {
        let k = close + 1;
        while (k < code.length && /\s/.test(code[k])) k++;
        if (code[k] === ";") return k + 1;
        if (!(code[k] === "." || code[k] === "?" || code.startsWith("else", k) || code[k] === "," )) return close + 1;
      }
      i = close;
    } else if (c === "}") return i;
    else if ((c === ";" || c === ",") && depth === 0) return i + 1;
  }
  return code.length;
}

const CFG_TEST = /#\s*\[\s*cfg\s*\(\s*(?:test|all\s*\(\s*test\b[^\]]*)\)\s*\]/g;
const CFG_WINDOWS = /#\s*\[\s*cfg\s*\(\s*(?:windows|target_os\s*=\s*"windows"|all\s*\((?:[^()]|\([^()]*\))*\bwindows\b(?:[^()]|\([^()]*\))*\))\s*\)\s*\]/g;

function spansOf(code, re) {
  const spans = [];
  re.lastIndex = 0;
  let m;
  while ((m = re.exec(code)) !== null) spans.push([m.index, attributeSpan(code, m.index)]);
  return spans;
}

// `src` with everything under `#[cfg(test)]` blanked (newlines kept), lexed.
export function production(src) {
  const { code, text } = lexRust(src);
  const c = code.split("");
  const t = text.split("");
  for (const [a, b] of spansOf(code, CFG_TEST)) {
    for (let i = a; i < b; i++) if (c[i] !== "\n") c[i] = t[i] = " ";
  }
  return { code: c.join(""), text: t.join("") };
}

// ---- Rules

const LOCKING_CLOSURE = /\.\s*(data_mut|memory_mut|input_mut|options_mut)\s*\(/g;
const NESTED_CTX = /(?<![A-Za-z0-9_])ctx\s*\.\s*(?!clone\s*\()[A-Za-z_][A-Za-z0-9_]*\s*\(|\.\s*ctx\s*\(\s*\)\s*\.|(?<![A-Za-z0-9_])ui\s*\.\s*(?:ctx|input|input_mut|memory|memory_mut|data|data_mut|options|options_mut|style|style_mut|request_repaint)\s*\(/;
const RAW_CLIENT = /\bureq\s*::\s*(?:get|post|put|delete|head|patch|request|run|agent)\s*\(|\bnew_with_(?:defaults|config)\s*\(|\bwith_parts\s*\(/;
const RAW_RELAY = /\bconnect_async\s*\(|\btungstenite\s*::\s*connect\s*\(|\bclient_async\s*\(/;
const YT_DLP_CALL = /(?<!\b(?:contains|starts_with|ends_with|find|rfind|replace|split|strip_prefix|strip_suffix|eq_ignore_ascii_case)\s*)\(\s*"yt-dlp(?:\.exe)?"/;
const YT_HOST = /youtubei\/|googlevideo\.com|\b(?:get|post|put|head|delete)\s*\(\s*&?\s*(?:format!\s*\(\s*)?"https?:\/\/(?:[a-z0-9-]+\.)*(?:youtube\.com|youtu\.be|youtube-nocookie\.com)\b/i;
const RAW_OPEN_TEXT = /rundll32|ShellExecute/i;
const RAW_OPEN_CODE = /(?<![A-Za-z0-9_])open_link\s*\(/;
const SUBSTRING_HOST = /\.\s*contains\s*\(\s*"(?:https?:)?(?:\/\/)?(?:[a-z0-9-]+\.)+(?:com|net|org|co|io|fi|be|link|xyz|tv|fm|me|app|dev|ly|gl|gg|us|uk|de)(?:\/[^"]*)?"/i;
const RAW_ENV = /(?<!args::)\b(?:env\s*::\s*)?(?:var|var_os|set_var|remove_var)\s*\(\s*"(USERPROFILE|USERNAME|APPDATA|LOCALAPPDATA|NOOBIFY_[A-Z0-9_]*)"/;

const ENV_HOMES = new Set(["src/args.rs", "src/config.rs"]);

function inSpans(spans, pos) {
  return spans.some(([a, b]) => pos >= a && pos < b);
}

// Every violation in one file's production code (before ALLOWED is applied).
export function scanRust(file, src) {
  const out = [];
  const { code, text } = production(src);
  const lines = src.split("\n");
  const push = (rule, pos, detail) => out.push({ rule, file, line: lineAt(src, pos), source: lines[lineAt(src, pos) - 1] ?? "", detail });

  // egui-nested-lock
  LOCKING_CLOSURE.lastIndex = 0;
  let m;
  while ((m = LOCKING_CLOSURE.exec(code)) !== null) {
    const open = m.index + m[0].length - 1;
    const body = code.slice(open + 1, matching(code, open));
    const nested = NESTED_CTX.exec(body);
    if (nested) push("egui-nested-lock", open + 1 + nested.index, `${m[1]}(...) closure reaches the context again (${nested[0].trim()}): egui's RwLock is held, this deadlocks`);
  }

  // Per line, so each match is reported where it is.
  const codeLines = code.split("\n");
  const textLines = text.split("\n");
  const winSpans = spansOf(code, CFG_WINDOWS);
  let offset = 0;
  for (let n = 0; n < codeLines.length; n++) {
    const cl = codeLines[n];
    const tl = textLines[n];
    const at = (idx) => offset + Math.max(0, idx);
    // (Every match on the line, so an allowed one can't hide a second beside it.)
    const each = (re, line, fn) => {
      for (const x of line.matchAll(new RegExp(re.source, re.flags.includes("g") ? re.flags : re.flags + "g"))) fn(x);
    };
    if (file !== "src/http.rs" && file !== "src/along.rs") {
      each(RAW_CLIENT, cl, (r) => push("raw-http-client", at(r.index), `a web client made outside src/http.rs (${r[0].trim()}): make it with http::agent_with`));
      each(/config_builder\s*\(\s*\)/, cl, (b) => {
        if (!/\bagent_with\s*\(/.test(cl.slice(0, b.index))) push("raw-http-client", at(b.index), "a client's settings not handed straight to http::agent_with");
      });
    }
    if (file !== "src/along.rs") {
      each(RAW_RELAY, cl, (r) => push("raw-http-client", at(r.index), `the relay connected to outside along::connect_why (${r[0].trim()})`));
    }
    if (file !== "src/youtube.rs") {
      for (const re of [YT_DLP_CALL, YT_HOST]) each(re, tl, (y) => push("raw-youtube", at(y.index), `yt-dlp or YouTube's hosts reached outside src/youtube.rs (${y[0].trim()})`));
    }
    if (file !== "src/remote.rs") {
      each(RAW_OPEN_TEXT, tl, (o) => push("raw-open", at(o.index), `a link or file opened past remote::open_url (${o[0].trim()})`));
      each(RAW_OPEN_CODE, cl, (o) => push("raw-open", at(o.index), `a link or file opened past remote::open_url (${o[0].trim()})`));
    }
    each(SUBSTRING_HOST, tl, (h) => push("substring-host", at(h.index), `a host looked for anywhere in an address (${h[0].trim()}): parse its host`));
    if (!ENV_HOMES.has(file)) {
      each(RAW_ENV, tl, (e) => {
        if (!inSpans(winSpans, at(e.index))) push("raw-env", at(e.index), `${e[1]} read raw: use config::home_dir / config::user_name / args::var, or put it under #[cfg(windows)]`);
      });
    }
    offset += cl.length + 1;
  }
  return out;
}

// Applies ALLOWED: each entry takes at most `count` violations of its rule in its file
// whose source line contains its anchor.
export function applyAllowed(violations, allowed = ALLOWED, used = new Map()) {
  const left = [];
  for (const v of violations) {
    const idx = allowed.findIndex((a, k) => a.rule === v.rule && a.file === v.file && v.source.includes(a.anchor) && (used.get(k) ?? 0) < a.count);
    if (idx >= 0) used.set(idx, (used.get(idx) ?? 0) + 1);
    else left.push(v);
  }
  return left;
}

export function trackedJunk(files) {
  return files.filter((f) => /\.(?:log|rar)$/i.test(f) || path.posix.basename(f) === "decisions.tsv").map((f) => ({ rule: "tracked-junk", file: f, line: 0, source: "", detail: "tracked in git: a log, an archive or a decisions sheet belongs outside the repository" }));
}

function walkRs(dir, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, e.name);
    if (e.isDirectory()) walkRs(full, out);
    else if (e.name.endsWith(".rs")) out.push(full);
  }
  return out;
}

// Modules main.rs declares under `#[cfg(test)]`: whole files of tests.
export function testModules(mainRs) {
  return new Set([...mainRs.matchAll(/#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;/g)].map((m) => `src/${m[1]}.rs`));
}

export function gitFiles(repoRoot) {
  try {
    return execFileSync("git", ["ls-files", "-z"], { cwd: repoRoot, encoding: "utf8", windowsHide: true, maxBuffer: 64 << 20, stdio: ["ignore", "pipe", "pipe"] }).split("\0").filter(Boolean);
  } catch {
    // No git here (a copy without .git): what git tracks can't be checked, so the gate fails.
    console.error(`FAIL ${repoRoot} is not a git checkout: what git tracks can't be checked`);
    process.exit(1);
  }
}

export function checkRepo(repoRoot = REPO, allowed = ALLOWED, files = null) {
  const mainRs = fs.readFileSync(path.join(repoRoot, "src", "main.rs"), "utf8");
  const skip = testModules(mainRs);
  const scanned = [];
  let found = [];
  for (const full of walkRs(path.join(repoRoot, "src")).sort()) {
    const rel = path.relative(repoRoot, full).replace(/\\/g, "/");
    if (skip.has(rel)) continue;
    scanned.push(rel);
    found.push(...scanRust(rel, fs.readFileSync(full, "utf8")));
  }
  const used = new Map();
  const violations = applyAllowed(found, allowed, used);
  allowed.forEach((a, k) => {
    const got = used.get(k) ?? 0;
    if (got !== a.count) violations.push({ rule: "stale-allowlist", file: a.file, line: 0, source: "", detail: `ALLOWED entry (${a.rule} ${a.file} :: ${a.anchor}) matched ${got}/${a.count}: update or remove it` });
  });
  violations.push(...trackedJunk(files ?? gitFiles(repoRoot)));
  return { scanned, skipped: [...skip], violations };
}

// ---- --prove

export function runProve(repoRoot = REPO) {
  let failed = 0;
  const check = (ok, label, extra = "") => {
    console.log(ok ? "ok  " : "FAIL", label + (ok || !extra ? "" : ` (${extra})`));
    if (!ok) failed++;
  };
  const rulesIn = (file, src) => scanRust(file, src).map((v) => v.rule);
  const read = (rel) => fs.readFileSync(path.join(repoRoot, rel), "utf8");
  // (Built from parts, so this file's own text never reads as what it looks for.)
  const RUN = ["rund", "ll32.exe"].join("");
  const SHELL = ["Shell", "ExecuteW"].join("");
  const YT = ["yt", "-dlp"].join("");

  // 1. Bad snippets MUST fail, each with its rule.
  const bad = [
    ["egui-nested-lock", "src/views.rs", "fn f(ctx: &Context) { ctx.data_mut(|d| { d.insert_temp(id, 1); ctx.request_repaint(); }); }", "ctx.* inside data_mut"],
    ["egui-nested-lock", "src/views.rs", "fn f(ui: &Ui) { ui.ctx().memory_mut(|m| m.toggle_popup(ui.ctx().screen_rect())); }", "ui.ctx().* inside memory_mut"],
    ["egui-nested-lock", "src/views.rs", "fn f(ui: &Ui) { ui.input_mut(|i| {\n  let w = ui.input(|j| j.time);\n  i.consume_key(m, k)\n}); }", "ui.input inside input_mut, over lines"],
    ["egui-nested-lock", "src/views.rs", "fn f(ctx: &Context) { ctx.options_mut(|o| o.zoom_factor = ctx.zoom_factor()); }", "ctx.* inside options_mut"],
    ["raw-http-client", "src/lyrics.rs", 'fn f() { let _ = ureq::get("https://lrclib.net/").call(); }', "ureq::get outside http.rs"],
    ["raw-http-client", "src/lyrics.rs", "fn f() { let a = ureq::Agent::new_with_defaults(); }", "Agent::new_with_defaults outside http.rs"],
    ["raw-http-client", "src/lyrics.rs", "fn f() { let a: ureq::Agent = ureq::Agent::config_builder().build().into(); }", "config_builder() not handed to http::agent_with"],
    ["raw-http-client", "src/share.rs", "async fn f() { tokio_tungstenite::connect_async(req).await; }", "connect_async outside along.rs"],
    ["raw-youtube", "src/video.rs", `fn f() { let _ = Command::new("${YT}").arg("-J"); }`, "yt-dlp started outside youtube.rs"],
    ["raw-youtube", "src/video.rs", `fn f() { let _ = crate::youtube::tool("${YT}.exe"); }`, "yt-dlp.exe asked for by name outside youtube.rs"],
    ["raw-youtube", "src/dig.rs", 'fn f() { crate::http::post("https://www.youtube.com/youtubei/v1/browse"); }', "YouTube's API asked outside youtube.rs"],
    ["raw-youtube", "src/dig.rs", 'fn f(id: &str) { crate::http::get(&format!("https://music.youtube.com/watch?v={id}")); }', "a YouTube page fetched outside youtube.rs"],
    ["raw-open", "src/main.rs", `fn f() { let _ = std::process::Command::new("${RUN}").arg(url); }`, "rundll32 outside remote.rs"],
    ["raw-open", "src/main.rs", `fn f() { unsafe { ${SHELL}(0, op, file, 0, 0, 1) }; }`, "ShellExecute outside remote.rs"],
    ["raw-open", "src/views.rs", "fn f() { crate::open_link(url); }", "open_link( outside remote.rs"],
    ["substring-host", "src/main.rs", 'fn short(text: &str) -> bool { ["spotify.link/", "spoti.fi/"].iter().any(|h| text.contains(h)) || text.contains("spotify.link/") }', '.contains("spotify.link/")'],
    ["substring-host", "src/main.rs", 'fn f(u: &str) -> bool { u.contains("//open.spotify.com/") }', '.contains("//open.spotify.com/")'],
    ["substring-host", "src/main.rs", 'fn f(u: &str) -> bool { u.contains("youtu.be") }', '.contains("youtu.be")'],
    ["raw-env", "src/importers.rs", 'fn f() { let _ = std::env::var_os("USERPROFILE"); }', "USERPROFILE read raw"],
    ["raw-env", "src/main.rs", 'fn f() { let _ = std::env::var("USERNAME"); }', "USERNAME read raw"],
    ["raw-env", "src/theme.rs", 'fn f() { use std::env; let _ = env::var_os("LOCALAPPDATA"); }', "LOCALAPPDATA read raw, not under cfg(windows)"],
    ["raw-env", "src/along.rs", 'fn f() { let _ = std::env::var("NOOBIFY_RELAY"); }', "NOOBIFY_* read raw (args::var is the way)"],
    ["raw-env", "src/main.rs", '#[cfg(not(windows))]\nfn f() { let _ = std::env::var_os("APPDATA"); }', "APPDATA read under cfg(not(windows))"],
  ];
  for (const [rule, file, snippet, name] of bad) {
    const got = rulesIn(file, snippet);
    check(got.includes(rule), `bad Rust fails [${rule}]: ${name}`, JSON.stringify(got));
  }

  // 2. Good snippets MUST pass with 0 violations.
  const good = [
    ["src/views.rs", "fn f(ctx: &Context) { let open = ctx.data_mut(|d| d.get_temp::<bool>(id)); if open { ctx.request_repaint(); } let c = ctx.data_mut(|d| { let k = ctx.clone(); d.insert_temp(id, 1); }); }", "context calls outside the closure, and ctx.clone() in it"],
    ["src/views.rs", "fn f(ui: &Ui) { ui.data_mut(|d| d.insert_temp(ui.id(), 1)); }", "ui.id() inside data_mut (no lock)"],
    ["src/youtube.rs", `fn f() { let _ = Command::new("${YT}"); crate::http::get("https://www.youtube.com/youtubei/v1/next"); }`, "yt-dlp and YouTube inside youtube.rs"],
    ["src/captions.rs", 'fn f(id: &str) { crate::youtube::yt_dlp(&p).arg(format!("https://www.youtube.com/watch?v={id}")); }', "a YouTube address handed to youtube::yt_dlp"],
    ["src/discord.rs", 'fn f(q: &str) -> String { format!("https://www.youtube.com/results?search_query={q}") }', "a YouTube address only shown, never fetched"],
    ["src/http.rs", 'fn f() { let a = ureq::Agent::new_with_defaults(); let _ = ureq::get("x"); }', "a client made in http.rs"],
    ["src/youtube.rs", "fn f() { let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().timeout_global(None)); }", "config_builder() handed to http::agent_with"],
    ["src/remote.rs", `fn f() { unsafe { ${SHELL}(0, op, file, 0, 0, 1) }; }`, "ShellExecute in remote.rs"],
    ["src/main.rs", '// text.contains("spotify.link/") in a comment\nfn f(u: &::http::Uri) -> bool { matches!(u.host(), Some("spotify.link" | "spoti.fi")) && "a.contains(\\"x.com/\\")".len() > 0 && u.path().contains("/playlist/") }', "comments, strings and path checks pass"],
    ["src/youtube.rs", '#[cfg(windows)]\nfn winget() -> Option<PathBuf> {\n  let local = std::env::var_os("LOCALAPPDATA")?;\n  Some(local.into())\n}', "LOCALAPPDATA under #[cfg(windows)] fn"],
    ["src/theme.rs", 'fn f() {\n  #[cfg(windows)]\n  if let Some(a) = std::env::var_os("APPDATA") { push(a); }\n  #[cfg(all(windows, not(test)))]\n  let w = std::env::var_os("LOCALAPPDATA");\n}', "APPDATA under #[cfg(windows)] statements"],
    ["src/main.rs", 'fn f() -> Option<String> { crate::args::var("NOOBIFY_DEMO_ART").or_else(|| Some(env!("NOOBIFY_VERSION").into())) }', "args::var and env! pass"],
    ["src/config.rs", 'pub fn home_dir() -> Option<PathBuf> { std::env::var_os("USERPROFILE").map(Into::into) }', "config.rs reads the environment"],
    ["src/store.rs", '#[cfg(test)]\npub fn test_profile() {\n  unsafe { std::env::set_var("APPDATA", "x") };\n}\npub fn real() {}', "a #[cfg(test)] fn is not production"],
    ["src/main.rs", 'fn f() {}\n#[cfg(test)]\nmod tests {\n  fn t(ctx: &Context) { ctx.data_mut(|d| ctx.request_repaint()); let _ = std::env::var("USERNAME"); let _ = ureq::get("x"); }\n}', "the tests module is not production"],
  ];
  for (const [file, snippet, name] of good) {
    const got = scanRust(file, snippet);
    check(got.length === 0, `good Rust passes: ${name}`, JSON.stringify(got.map((v) => `${v.rule}@${v.line}`)));
  }

  // 3. The repository itself passes, and every rule bites on its real files.
  {
    const { violations, scanned } = checkRepo(repoRoot);
    check(violations.length === 0, `the repository passes (${scanned.length} production files)`, JSON.stringify(violations.slice(0, 5)));
    check(["src/main.rs", "src/views.rs", "src/youtube.rs", "src/along.rs"].every((f) => scanned.includes(f)) && !scanned.includes("src/stress.rs"), "src/**/*.rs is scanned, #[cfg(test)] modules of main.rs are not");
  }
  const mutate = (rel, from, to, rule, label) => {
    const real = read(rel);
    const mutated = real.replace(from, to);
    const got = applyAllowed(scanRust(rel, mutated)).map((v) => v.rule);
    check(mutated !== real && got.includes(rule), `in-memory mutation [${rule}]: ${label}`, mutated === real ? "anchor not found" : JSON.stringify(got));
  };
  {
    // A real data_mut closure in src/views.rs given a repaint inside it.
    const views = read("src/views.rs");
    const call = /ctx\.data_mut\(\|d\| /.exec(views);
    check(call !== null, "src/views.rs has a ctx.data_mut(|d| ...) closure to mutate");
    if (call) mutate("src/views.rs", call[0], `${call[0]}{ ctx.request_repaint(); d }; ctx.data_mut(|d| `, "egui-nested-lock", "a repaint inside a real ctx.data_mut closure in src/views.rs");
  }
  mutate("src/main.rs", "let Ok(uri) = text.trim().parse::<::http::Uri>() else { return false };", 'if text.contains("spotify.link/") { return true; }\n    let Ok(uri) = text.trim().parse::<::http::Uri>() else { return false };', "substring-host", "short_spotify in src/main.rs back to .contains(\"spotify.link/\")");
  mutate("src/importers.rs", "crate::config::home_dir()", 'std::env::var_os("USERPROFILE").map(PathBuf::from)', "raw-env", "src/importers.rs reading USERPROFILE raw again");
  mutate("src/lyrics.rs", "crate::http::get(", "ureq::get(", "raw-http-client", "src/lyrics.rs asking with ureq::get");
  mutate("src/captions.rs", "crate::youtube::yt_dlp(&pass)", `std::process::Command::new("${YT}")`, "raw-youtube", "src/captions.rs starting yt-dlp itself");
  mutate("src/export.rs", "crate::procs::open(dir)", `std::process::Command::new("${RUN}").arg(dir).spawn()`, "raw-open", "src/export.rs opening through rundll32");
  {
    // An exception's count is a cap, and one that no longer matches is stale.
    const art = read("src/art.rs");
    const anchor = 'url.contains("scdn.co/image/")';
    const twice = art.replace(anchor, `${anchor} || ${anchor}`);
    const got = applyAllowed(scanRust("src/art.rs", twice)).map((v) => v.rule);
    check(art.includes(anchor) && got.includes("substring-host"), "allowlist count cap: a second allowed .contains(\"scdn.co/image/\") on the line in src/art.rs fails", JSON.stringify(got));
    const shifted = applyAllowed(scanRust("src/art.rs", "\n\n\n" + art));
    check(shifted.length === 0, "line-shift resilience: blank lines prepended to src/art.rs still pass", JSON.stringify(shifted));
    const extra = [...ALLOWED, { rule: "substring-host", file: "src/art.rs", anchor: "nothing like this", count: 1, reason: "" }];
    const { violations } = checkRepo(repoRoot, extra);
    check(violations.some((v) => v.rule === "stale-allowlist"), "an allowlist entry that matches nothing fails as stale", JSON.stringify(violations));
  }
  {
    const files = ["src/main.rs", "site/tools/clips12-network.log", "dist/old.rar", "docs/decisions.tsv", "relay/decisions.tsv.md"];
    const got = trackedJunk(files).map((v) => v.file);
    check(JSON.stringify(got) === JSON.stringify(["site/tools/clips12-network.log", "dist/old.rar", "docs/decisions.tsv"]), "tracked *.log, *.rar and decisions.tsv fail; other files pass", JSON.stringify(got));
    const { violations } = checkRepo(repoRoot, ALLOWED, [...gitFiles(repoRoot), "site/tools/showcase-network.log"]);
    check(violations.some((v) => v.rule === "tracked-junk" && v.file === "site/tools/showcase-network.log"), "a log added to git ls-files fails the repository check", JSON.stringify(violations));
  }
  return failed;
}

function sameRealPath(a, b) {
  const norm = (p) => {
    let resolved;
    try {
      resolved = fs.realpathSync(p);
    } catch {
      resolved = path.resolve(p);
    }
    return process.platform === "win32" ? resolved.toLowerCase() : resolved;
  };
  return norm(a) === norm(b);
}

if (process.argv[1] && sameRealPath(fileURLToPath(import.meta.url), process.argv[1])) {
  if (process.argv.includes("--prove")) {
    const failed = runProve(REPO);
    if (failed > 0) {
      console.error(`check-invariants --prove: ${failed} check(s) failed`);
      process.exit(1);
    }
    process.exit(0);
  }
  const { scanned, skipped, violations } = checkRepo(REPO);
  if (violations.length > 0) {
    for (const v of violations) console.error(`FAIL ${v.file}:${v.line} [${v.rule}] ${v.detail}`);
    process.exit(1);
  }
  console.log(`ok   scanned ${scanned.length} production Rust files (${skipped.length} test-only modules skipped): 0 invariant violations`);
  console.log(`ok   verified ${ALLOWED.length} ALLOWED exceptions exact (0 stale), and git tracks no logs, archives or decisions.tsv`);
  process.exit(0);
}
