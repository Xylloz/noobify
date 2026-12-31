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
//   raw-message-box       MessageBox / `rfd::MessageDialog` nowhere but src/message_box.rs, which
//                         shows none in a run nobody watches (--offscreen)
//   raw-spinner           no `egui::Spinner` nor `ui.spinner()`: they redraw the window as often
//                         as the screen allows. src/spinner.rs turns thirty times a second
//   substring-host        no `.contains("some.host/")`: a host is read from the address
//                         (`https://evil.example/?x=spotify.link/` contains one too)
//   raw-env               USERPROFILE / USERNAME / APPDATA / LOCALAPPDATA / NOOBIFY_* read
//                         only in src/args.rs and src/config.rs (`config::home_dir`,
//                         `config::user_name`, `args::var`), or under an explicit
//                         `#[cfg(windows)]`
//   raw-file-write        `fs::write(` / `File::create(` straight onto a file: a full disk or a
//                         crash leaves half of it. `config::save` writes it whole or not at all
//   held-back-look        a look scenes.rs holds back named to anyone (in the app's words, the
//                         README, the changelog, the site), or `LOOKS` listed without `offered`
//   shader-contract       every uniform of a src/*.glsl set by the call its type takes, what one
//                         stage hands on taken alike by the other, and no `pow` of a bare base
//   unchecked-slice       (src/views*.rs, src/views/) no `rows[first..last]` by two names: a
//                         range worked out from a scroll can start after it ends or run past
//                         the list, and the window closes. `.get(first..last)` can't
//   relay-fail-open       (relay/src/**/*.js, relay/node/*.mjs but its tests) no
//                         `catch { return true }`: a check that breaks refuses
//   relay-raw-limit       a rate limit asked (`.limit({`) nowhere but in
//                         relay/src/auth_utils.js, which takes an IPv6 address by its /64
//                         and refuses when the limit is missing or fails
//   raw-image-decode      a picture's bytes decoded (`image::load_from_memory`,
//                         `ImageReader::...`, `image::open`) nowhere but src/decode.rs,
//                         which looks at its size before making room for it
//   unbounded-read        no `read_to_end(` (nor a reader's `read_to_string(&mut ..)`)
//                         without `.take(..)` before it: what a file, a helper or the
//                         network sends is as long as they like
//   wire-full-struct      no `Track` read whole from JSON in the files that hear others
//                         (along, share, reactions, member_stats, sync): each field of it
//                         that nobody looked at is trusted
//   bare-command          no `Command::new("explorer" | "cmd" | "powershell")`: Windows looks
//                         in the program's own folder first, so by its full path only
//   raw-client-ip         `CF-Connecting-IP` read only in relay/src/auth_utils.js, which
//                         counts an IPv6 home as one
//   fail-open-catch       no `catch { return true }` in relay/src: a check that broke has
//                         not let anyone in
//   installer-asks-silent installer.iss asks for administrator rights only where a silent
//                         run (an update, a test) never comes
//   installer-full-paths  installer.iss runs Windows' own tools by their full path, in
//                         Windows' own folder
//   installer-phone-firewall  installer.iss opens Windows' firewall for the phone only when
//                         ticked by hand, on private networks, to this network and Tailscale
//   unpinned-action       every action in .github/workflows by its 40-digit commit
//   tracked-junk          no logs, archives, decisions sheets, local secrets or tools' own
//                         folders in `git ls-files`
//   line-endings          every text file kept, and checked out on every system, with LF
//
// And only with --public-release, before the source is published:
//
//   private-email         no personal mailbox
//   private-path          no home folder but the made-up ones the tests use
//   private-word          no name of the people and tools behind it (kept as hashes here)
//   private-id            no live KV namespace id in a wrangler*.toml
//
// Each existing exception is in ALLOWED below, anchored by (rule, file, anchor, count):
// one more of the same, or one fewer (stale), fails.
//
// Usage:
//   node scripts/check-invariants.mjs          check the repository
//   node scripts/check-invariants.mjs --prove  run in-memory mutation & regression self-tests
//   node scripts/check-invariants.mjs --public-release
//                                              the same check, and the privacy scan of
//                                              every tracked file

import fs from "node:fs";
import path from "node:path";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");

export const ALLOWED = Object.freeze([
  // substring-host: each reviewed; they sort a picture's address or an error's words,
  // and none decides what is trusted, asked or opened. (Which site a link is of is
  // `youtube::ChannelLink`'s and `is_sound_link`'s to say, from its parsed host.)
  { rule: "substring-host", file: "src/said.rs", anchor: 'low.contains("last.fm")', count: 1, reason: "an error message's words, naming the service it came from" },
  { rule: "substring-host", file: "src/art.rs", anchor: 'url.contains("scdn.co/image/")', count: 1, reason: "picks a cover size for an address from Spotify's API" },
  { rule: "substring-host", file: "src/art.rs", anchor: 'url.contains("sndcdn.com/")', count: 1, reason: "picks a cover size for an address from SoundCloud's API" },
  { rule: "substring-host", file: "src/views.rs", anchor: 'banner.contains("sndcdn.com/")', count: 1, reason: "a banner's aspect ratio, by where the picture came from" },
  { rule: "substring-host", file: "src/views.rs", anchor: 'url.contains("ytimg.com")', count: 1, reason: "a still is drawn cropped; the address is the art yt-dlp gave" },
  // raw-env
  { rule: "raw-env", file: "src/youtube.rs", anchor: 'std::env::var_os("LOCALAPPDATA")', count: 1, reason: "winget's packages folder: Windows' own, unset elsewhere (an empty list)" },
  // raw-file-write
  { rule: "raw-file-write", file: "src/config.rs", anchor: "std::fs::write(&temp, contents)", count: 1, reason: "config::save itself" },
  { rule: "raw-file-write", file: "src/export.rs", anchor: "std::fs::write(&part, bytes)", count: 1, reason: "a .part file, then renamed (write_atomic)" },
  { rule: "raw-file-write", file: "src/update.rs", anchor: "std::fs::File::create(&part)", count: 1, reason: "a .part file, renamed once its checksum holds" },
  { rule: "raw-file-write", file: "src/origin.rs", anchor: "std::fs::File::create(path)", count: 1, reason: "put_synced: a new file beside the list, on the disk before it takes the list's place" },
  { rule: "raw-file-write", file: "src/youtube.rs", anchor: "std::fs::write(to, bytes)?", count: 1, reason: "put: a copy made aside, which takes the kept one's place only once it runs" },
  { rule: "raw-file-write", file: "src/youtube.rs", anchor: "std::fs::File::create(&self.of.path)", count: 1, reason: "a song as it arrives; played as whole only with its .ok beside it" },
  { rule: "raw-file-write", file: "src/bank_place.rs", anchor: 'std::fs::write(&test, b"ok")?', count: 1, reason: "tries whether the folder can be written, and removes it" },
  { rule: "raw-file-write", file: "src/e2e.rs", anchor: "std::fs::File::create(to)", count: 1, reason: "test runs only: a picture for the test that asked" },
  { rule: "raw-file-write", file: "src/probe.rs", anchor: "std::fs::write(out, ", count: 1, reason: "developer probe: a report" },
  { rule: "raw-file-write", file: "src/record.rs", anchor: "std::fs::write(", count: 2, reason: "developer recording: its frame times" },
  { rule: "raw-file-write", file: "src/record.rs", anchor: "std::fs::File::create(path)?", count: 1, reason: "developer recording: a frame" },
  { rule: "raw-file-write", file: "src/speed.rs", anchor: "std::fs::write(&s.file, ", count: 1, reason: "developer speed run: its results" },
  { rule: "raw-env", file: "src/update.rs", anchor: 'std::env::var("NOOBIFY_NO_STATS")', count: 1, reason: "the owner's silent stats opt-out, read in release builds (args::var is developer builds only)" },
  // raw-message-box
  { rule: "raw-message-box", file: "src/views/parcel.rs", anchor: "rfd::MessageDialog::new()", count: 1, reason: "asked after a save dialog somebody clicked through, and not at all when message_box::quiet()" },
  // raw-client-ip: the relay's routes from before auth_utils.js had these. Counted
  // exactly, so none is added, and each goes as its route moves over. (stats: whether an
  // address was said at all, and the one handed to its object, which normalizes it.)
  ...Object.entries({ directory: 4, feedback: 1, house_radio: 1, live_handoff: 1, lyrics: 1, matchmaker: 2, pow: 1, public_room: 4, search: 6, stats: 2 })
    .map(([name, count]) => ({ rule: "raw-client-ip", file: `relay/src/${name}.js`, anchor: "request.headers.get(", count, reason: "an older route, to be moved to auth_utils.js" })),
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
const made = new Map(); // (asked for by several rules)
export function production(src) {
  if (!made.has(src)) made.set(src, withoutTests(src));
  return made.get(src);
}

function withoutTests(src) {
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

const RAW_WRITE = /\bfs\s*::\s*write\s*\(|\bFile\s*::\s*create(?:_new)?\s*\(/;
const RAW_BOX = /\bMessageBox(?:Ex|Indirect)?[AW]\s*\(|\bMessageDialog\b|\bTaskDialog(?:Indirect)?\s*\(/;
const RAW_SPINNER = /\begui\s*::\s*(?:widgets\s*::\s*)?Spinner\b|\.\s*spinner\s*\(\s*\)/;
const RAW_DECODE = /\bload_from_memory(?:_with_format)?\s*\(|\bImageReader\s*::|\bimage\s*::\s*(?:open|load)\s*\(/;
const READ_ALL = /\.\s*(?:read_to_end\s*\(|read_to_string\s*\(\s*&)/g;
const WIRE_TRACK = /\bfrom_(?:value|slice|str|reader)\s*::\s*<\s*(?:(?:Vec|Option)\s*<\s*)*(?:[A-Za-z_]\w*\s*::\s*)*Track\b|:\s*(?:(?:Vec|Option)\s*<\s*)*(?:[A-Za-z_]\w*\s*::\s*)*Track\s*>*\s*=\s*serde_json\s*::\s*from_/;
const WIRE_FILES = new Set(["src/along.rs", "src/share.rs", "src/reactions.rs", "src/member_stats.rs", "src/sync.rs"]);
const BARE_COMMAND = /\b(?:Command\s*::\s*new|quiet_cmd)\s*\(\s*"(?:explorer|cmd|powershell|pwsh)(?:\.exe)?"/i;

const UNCHECKED_SLICE = /&?[a-zA-Z0-9_.]+\[[a-zA-Z_][a-zA-Z0-9_]*\.\.[a-zA-Z_][a-zA-Z0-9_]*\]/;
const VIEW_FILES = /^src\/views(?:[^/]*\.rs$|\/)/;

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

  // unbounded-read: a `.take(` in the same expression, over as many lines as it runs.
  READ_ALL.lastIndex = 0;
  while ((m = READ_ALL.exec(code)) !== null) {
    const before = code.slice(0, m.index);
    const from = Math.max(before.lastIndexOf(";"), before.lastIndexOf("{"), before.lastIndexOf("}")) + 1;
    if (!/\.\s*take\s*\(\s*[^)\s]/.test(before.slice(from))) push("unbounded-read", m.index, `read to its end however long it is (${m[0].trim()}): .take(..) first, or procs::read_most`);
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
    if (file !== "src/message_box.rs") {
      each(RAW_BOX, cl, (b) => push("raw-message-box", at(b.index), `a box past src/message_box.rs (${b[0].trim()}): a run nobody watches would wait on it for ever`));
    }
    each(RAW_SPINNER, cl, (s) => push("raw-spinner", at(s.index), `egui's own spinner (${s[0].trim()}) redraws without a limit: use crate::spinner::Spinner`));
    if (file !== "src/decode.rs") {
      each(RAW_DECODE, cl, (d) => push("raw-image-decode", at(d.index), `a picture decoded outside src/decode.rs (${d[0].trim()}): use decode::decode_image`));
    }
    if (WIRE_FILES.has(file)) {
      each(WIRE_TRACK, cl, (w) => push("wire-full-struct", at(w.index), "a whole Track read from what someone else sent: read a WireTrack and check it"));
    }
    if (VIEW_FILES.test(file)) {
      each(UNCHECKED_SLICE, cl, (s) => push("unchecked-slice", at(s.index), `${s[0].trim()} panics when the range is the wrong way round or past the end: .get(..) it`));
    }
    each(BARE_COMMAND, tl, (c) => push("bare-command", at(c.index), `a Windows tool started by its name alone (${c[0].trim()}): give its full path`));
    each(SUBSTRING_HOST, tl, (h) => push("substring-host", at(h.index), `a host looked for anywhere in an address (${h[0].trim()}): parse its host`));
    if (!ENV_HOMES.has(file)) {
      each(RAW_ENV, tl, (e) => {
        if (!inSpans(winSpans, at(e.index))) push("raw-env", at(e.index), `${e[1]} read raw: use config::home_dir / config::user_name / args::var, or put it under #[cfg(windows)]`);
      });
    }
    each(RAW_WRITE, cl, (w) => push("raw-file-write", at(w.index), `${w[0].trim()} straight onto a file: crate::config::save writes it whole or not at all`));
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

const FAIL_OPEN = /\bcatch\s*(?:\([^)]*\)\s*)?\{\s*(?:(?:\/\/[^\n]*\n|\/\*[^]*?\*\/)\s*)*return\s+true\b/g;
const RAW_LIMIT = /\.\s*limit\s*(?:\?\.\s*)?\(\s*\{/g;

// Every violation in one of the relay's own files.
export function scanRelay(file, raw) {
  const src = raw.replace(/\r\n/g, "\n");
  const out = [];
  // (Lines that are only a comment are blanked, their length kept.)
  const text = src.replace(/^[ \t]*(?:\/\/|\/?\*).*$/gm, (l) => " ".repeat(l.length));
  const lines = src.split("\n");
  const push = (rule, pos, detail) => out.push({ rule, file, line: lineAt(src, pos), source: lines[lineAt(src, pos) - 1] ?? "", detail });
  for (const m of src.matchAll(FAIL_OPEN)) push("relay-fail-open", m.index, "a check that breaks lets everyone through: refuse instead");
  if (file !== "relay/src/auth_utils.js") {
    for (const m of src.matchAll(RAW_LIMIT)) push("relay-raw-limit", m.index, "a rate limit asked past auth_utils.js (admit, checkRouteRateLimit)");
  }
  // (relay/node is the server in front: it is what writes the header down.)
  if (!file.startsWith("relay/src/")) return out;
  if (file !== "relay/src/auth_utils.js") {
    for (const m of text.matchAll(/cf-connecting-ip/gi)) push("raw-client-ip", m.index, "who is asking read raw: use auth_utils.js, which counts an IPv6 home as one");
  }
  for (const m of text.matchAll(/\bcatch\s*(?:\([^)]*\))?\s*\{[^{}]*?\breturn\s+true\b|\.\s*catch\s*\(\s*(?:\w+|\([^)]*\))\s*=>\s*(?:true\b|\{[^{}]*?\breturn\s+true\b)/g)) {
    push("fail-open-catch", m.index + m[0].length - 1, "a check that failed lets everyone in: return false");
  }
  return out;
}

// installer.iss: Windows' own tools by full path, and run in Windows' own folder.
export function scanInstaller(file, src) {
  const out = [];
  src.split("\n").forEach((line, n) => {
    if (/^\s*(?:;|\/\/)/.test(line)) return;
    const push = (detail) => out.push({ rule: "installer-full-paths", file, line: n + 1, source: line, detail });
    const asks = (detail) => out.push({ rule: "installer-asks-silent", file, line: n + 1, source: line, detail });
    if (/\bShellExec(?:AsOriginalUser)?\s*\(\s*'runas'/i.test(line) && !/else if not Silent then\s*$/.test(src.split("\n")[n - 1] ?? "")) asks("Windows asks for an administrator here: only right after `else if not Silent then`");
    if (/^\s*PrivilegesRequired\s*=\s*(?!lowest)/i.test(line)) asks("every run would ask for an administrator");
    if (/\{cmd\}/i.test(line)) push("{cmd} is whatever ComSpec says: {sys}\\cmd.exe");
    for (const m of line.matchAll(/(?<!\{sys\}\\)\b(?:tasklist|taskkill|find|findstr|cmd|powershell|reg|sc|net|netsh)(?:\.exe\b|\s+\/)/gi)) push(`a Windows tool by its name alone (${m[0].trim()}): {sys}\\ first`);
    if (/\b(?:Shell)?Exec\s*\(\s*(?:'runas'\s*,)?\s*(?:ExpandConstant\s*\(\s*)?'\{sys\}/i.test(line) && /,\s*''\s*,\s*SW_/i.test(line)) push("a Windows tool run without saying in which folder: ExpandConstant('{sys}')");
    const door = (detail) => out.push({ rule: "installer-phone-firewall", file, line: n + 1, source: line, detail });
    if (/^\s*Name:\s*"phone"/i.test(line) && !/;\s*Flags:\s*(?:\w+\s+)*unchecked\b/i.test(line)) door("the firewall is opened only by whoever ticks it: Flags: unchecked");
    if (/\badvfirewall\s+set\b|\bset\s+rule\b|New-NetFirewallRule/i.test(line)) door("the firewall changed another way than by `add rule`, which is what is checked here");
    if (/\badd\s+rule\b/i.test(line)) {
      // (As far as the statement goes: it may run over lines.)
      const rule = src.split("\n").slice(n).join("\n").split(/;\s*(?:\r?\n|$)/)[0];
      const said = (name) => [...rule.matchAll(new RegExp(`\\b${name}=([^\\s"']*)`, "gi"))].map((m) => m[1]);
      for (const [name, only] of [["profile", "private"], ["remoteip", "LocalSubnet,100.64.0.0/10"]]) {
        const is = said(name);
        if (is.length !== 1 || is[0].toLowerCase() !== only.toLowerCase()) door(`the phone's way in is for home networks and Tailscale alone: ${name}=${only}, not ${is.length ? is.join(" and ") : "left out"}`);
      }
    }
  });
  return out;
}

// A workflow's actions: a tag can be moved to other code, a commit can't.
export function scanWorkflow(file, src) {
  const out = [];
  src.split("\n").forEach((line, n) => {
    const uses = /^\s*(?:-\s*)?uses:\s*["']?([^\s"'#]+)/.exec(line);
    if (uses && !uses[1].startsWith("./") && !/@[0-9a-f]{40}$/.test(uses[1])) out.push({ rule: "unpinned-action", file, line: n + 1, source: line, detail: `${uses[1]} can be changed under us: its 40-digit commit` });
  });
  return out;
}

const JUNK = [/\.(?:log|rar)$/i, /(?:^|\/)decisions\.tsv$/i, /(?:^|\/)\.(?:crew|claude|orc[a])\//i, /(?:^|\/)\.dev\.vars[^/]*$/i];

export function trackedJunk(files) {
  return files.filter((f) => JUNK.some((j) => j.test(f))).map((f) => ({ rule: "tracked-junk", file: f, line: 0, source: "", detail: "tracked in git: a log, an archive, a decisions sheet, local secrets or a tool's own folder belongs outside the repository" }));
}

// ---- --public-release

// Home folders the tests and comments make up.
const MADE_UP = new Set(["a", "ada", "alex", "alice", "bob", "carol", "dana", "erin", "frank", "grace", "kim", "listener", "me", "sam", "someone", "u", "x", "x.mp3", "zo", "public", "runner"]);
const HOME_PATH = /(?:(?<![\w.])\/home\/|(?<![\w.])\/Users\/|\b[A-Za-z]:(?:\\+|\/)Users(?:\\+|\/))([A-Za-z0-9_.-]+)/g;
const MAILBOX = /[A-Za-z0-9._%+-]+@((?:gmail|googlemail|outlook|hotmail|live|msn|yahoo|ymail|icloud|me|mac|proton|protonmail|pm|gmx|aol|fastmail)\.[a-z]{2,3}|users\.noreply\.github\.com)\b/gi;
// Names that are nobody else's business, as the start of the SHA-256 of each in lower
// case: written out here, this very list would publish them.
const PRIVATE_WORDS = new Set(["e0c924608fdcda85", "5a9e67380adf22a6", "a426e5dd9239d9ab", "6d7cd4295692cf69", "e37a2f31347770f6", "8ce6f88a58ca9670", "255c050a246cb8a0", "8db1898bc5dfb2cb", "c6d5c4e4e3d3f93d", "ac0a3dfd6dddb209", "0f0ba471a97a7f32", "93643857b87ceed6"]);
const wordHash = (w) => createHash("sha256").update(w.toLowerCase()).digest("hex").slice(0, 16);

// Every private thing in one tracked file. (A test sheet of real song names may hold any
// word, so `words` can be left out for it: none is today.)
export function scanPrivate(file, src, words = PRIVATE_WORDS, seen = new Map()) {
  const out = [];
  const push = (rule, pos, detail) => out.push({ rule, file, line: lineAt(src, pos), source: "", detail });
  for (const m of src.matchAll(MAILBOX)) push("private-email", m.index, "a personal mailbox");
  for (const m of src.matchAll(HOME_PATH)) if (!MADE_UP.has(m[1].toLowerCase())) push("private-path", m.index, "someone's own home folder");
  for (const m of src.matchAll(/[A-Za-z][A-Za-z0-9]{3,23}/g)) {
    const w = m[0].toLowerCase();
    if (!seen.has(w)) seen.set(w, words.has(wordHash(w)));
    if (seen.get(w)) push("private-word", m.index, "a name of the people or tools behind this, not for the public");
  }
  if (/(?:^|\/)wrangler[^/]*\.toml/.test(file)) {
    for (const m of src.matchAll(/^[ \t]*(?:preview_)?id\s*=\s*"([^"]*)"/gm)) if (!/^0+$/.test(m[1])) push("private-id", m.index, "a live KV namespace's id: zeros here, the real one in an untracked override");
  }
  return out;
}

export function checkPrivate(repoRoot = REPO, files = null) {
  const seen = new Map();
  const out = [];
  for (const f of files ?? gitFiles(repoRoot)) {
    out.push(...scanPrivate(`${f} (its name)`, f, PRIVATE_WORDS, seen));
    const full = path.join(repoRoot, f);
    if (!fs.existsSync(full) || !fs.statSync(full).isFile()) continue;
    const bytes = fs.readFileSync(full);
    if (!bytes.subarray(0, 8192).includes(0)) out.push(...scanPrivate(f, bytes.toString("utf8"), PRIVATE_WORDS, seen));
  }
  return out;
}

// ---- Looks held back (src/scenes.rs says which)

export function heldBack(scenes) {
  const { code, text } = production(scenes);
  const held = (/\bHELD_BACK\s*:[^=]*=\s*&?\[([^\]]*)\]/.exec(code)?.[1] ?? "").split(",").map((s) => s.trim()).filter(Boolean);
  const names = new Map([...(/\bLOOKS\s*:[^=]*=\s*\[(.*?)\]\s*;/s.exec(text)?.[1] ?? "").matchAll(/\(\s*(\w+)\s*,\s*"([^"]+)"\s*\)/g)].map((m) => [m[1], m[2]]));
  return { looks: names.size, names: held.map((h) => names.get(h) ?? h) };
}

// Where a look is drawn or driven by a test, whichever it is.
const LOOK_HOMES = new Set(["src/scenes.rs", "src/flow.rs", "src/e2e.rs"]);

export function scanLooks(file, src, names) {
  const out = [];
  const rust = file.endsWith(".rs");
  if (rust && LOOK_HOMES.has(file)) return out;
  const { code, text } = rust ? production(src) : { code: "", text: src };
  for (const name of names) {
    for (const m of text.matchAll(new RegExp(name.replace(/\s+/g, "\\s+"), "gi"))) out.push({ rule: "held-back-look", file, line: lineAt(src, m.index), source: "", detail: `"${name}" is held back (src/scenes.rs), and is named here` });
  }
  for (const m of code.matchAll(/(?<![A-Za-z0-9_])LOOKS\s*(?:\.\s*(?:iter|into_iter|map|each_ref)\b|\[[^\]]*%)|\bin\s+&?(?:crate::)?(?:scenes::)?LOOKS\b(?!\s*\.)/g)) {
    const end = code.slice(m.index).search(/[;{]/);
    if (!/\boffered\s*\(/.test(code.slice(m.index, end < 0 ? undefined : m.index + end))) out.push({ rule: "held-back-look", file, line: lineAt(src, m.index), source: "", detail: "LOOKS gone through without scenes::offered: a look held back is offered here" });
  }
  return out;
}

// ---- Shaders

const SETTER = { sampler2D: "1_i32", int: "1_i32", bool: "1_i32", float: "1_f32", vec2: "2_f32", vec3: "3_f32", vec4: "4_f32" };

// `glsl` against `rs`, the file that builds and drives it.
export function scanShader(file, glslSrc, rsFile, rsSrc) {
  const out = [];
  const glsl = lexRust(glslSrc).code; // (comments alike)
  const rs = production(rsSrc).text;
  const push = (detail, at = 0) => out.push({ rule: "shader-contract", file, line: lineAt(glslSrc, at), source: "", detail });
  const places = new Map([...rs.matchAll(/(\w+)\s*:\s*at\(\s*"(u_\w+)"\s*\)/g)].map((m) => [m[2], m[1]]));
  const uniforms = [...glsl.matchAll(/\buniform\s+(?:(?:highp|mediump|lowp)\s+)?(\w+)\s+(\w+)\s*(\[[^\]]*\])?\s*;/g)];
  if (uniforms.length === 0) push("no uniform found: the shader reads differently from what this check knows");
  for (const u of uniforms) {
    const [, type, name, array] = u;
    const want = `uniform_${SETTER[type]}${array ? "_slice" : ""}`;
    const set = [...rs.matchAll(new RegExp(`\\.\\s*(uniform_\\w+)\\(\\s*\\w+\\.${places.get(name)}\\b`, "g"))].map((m) => m[1]);
    if (!places.has(name)) push(`${name} is never looked up in ${rsFile}`, u.index);
    else if (set.length === 0) push(`${name} is never set in ${rsFile}: it stays 0`, u.index);
    else if (set.some((s) => s !== want)) push(`${name} is a ${type}${array ?? ""}, set by ${set.join(", ")} in ${rsFile} and not ${want}: the card refuses it`, u.index);
  }
  for (const name of places.keys()) if (!uniforms.some((u) => u[2] === name)) push(`${rsFile} looks up ${name}, which the shader hasn't`);
  // What the vertex stage hands on is what the fragment stage takes, in kind and in type.
  const [, vertex, fragment] = /#ifdef VERTEX\b([\s\S]*?)\n#else\b([\s\S]*)/.exec(glsl) ?? [];
  if (!vertex) push("no #ifdef VERTEX ... #else: the two stages can't be told apart");
  else {
    const varyings = (stage, way) => new Map([...stage.matchAll(new RegExp(`^[ \\t]*((?:flat|smooth|centroid)[ \\t]+)?${way}[ \\t]+(\\w+)[ \\t]+(v_\\w+)`, "gm"))].map((m) => [m[3], `${(m[1] ?? "").trim()} ${m[2]}`.trim()]));
    const [given, taken] = [varyings(vertex, "out"), varyings(fragment, "in")];
    for (const name of new Set([...given.keys(), ...taken.keys()])) if (given.get(name) !== taken.get(name)) push(`${name} is handed on as "${given.get(name) ?? "nothing"}" and taken as "${taken.get(name) ?? "nothing"}": the program doesn't link`);
  }
  for (const m of glsl.matchAll(/\bpow\s*\(\s*(?!max\s*\()/g)) push("pow of a base that can be 0 or less is undefined on some cards: write it out, or pow(max(x, 1e-6), y)", m.index);
  return out;
}

// ---- Line endings (`git ls-files --eol`)

export function lineEndings(eol) {
  return eol.split("\0").flatMap((row) => {
    const [, blob, attr, file] = /^i\/(\S*)\s+w\/\S*\s+attr\/(.*?)\s*\t(.*)$/s.exec(row) ?? [];
    if (!file || !["lf", "crlf", "mixed"].includes(blob)) return []; // (a picture, or empty)
    const detail = blob !== "lf" ? `kept with ${blob} line endings in git` : /\beol=lf\b/.test(attr) ? "" : "checked out with CRLF on Windows, where include_str! and the script checks read it otherwise: .gitattributes gives it no eol=lf";
    return detail ? [{ rule: "line-endings", file, line: 0, source: "", detail }] : [];
  });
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

// Modules `file` declares under `#[cfg(test)]`: whole files of tests.
export function testModules(src, file = "src/main.rs") {
  const inside = file === "src/main.rs" ? "src" : file.replace(/\.rs$/, "");
  return [...src.matchAll(/#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*(?:#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]\s*)?(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;/g)].map((m) => (m[1] ? path.posix.join(path.posix.dirname(file), m[1]) : `${inside}/${m[2]}.rs`));
}

// The relay is kept in a repository of its own: checked when it is checked out at relay/.
const hasRelay = (repoRoot) => fs.existsSync(path.join(repoRoot, "relay", "src"));

// The relay's own code: what runs, not its tests.
function relayFiles(repoRoot) {
  if (!hasRelay(repoRoot)) return [];
  const list = (dir, ends) => fs.readdirSync(path.join(repoRoot, dir), { recursive: true }).map((f) => `${dir}/${String(f).replace(/\\/g, "/")}`)
    .filter((f) => f.endsWith(ends) && !f.includes("/node_modules/") && !path.basename(f).startsWith("test-"));
  return [...list("relay/src", ".js"), ...list("relay/node", ".mjs")].sort();
}

function gitList(repoRoot, ...how) {
  try {
    return execFileSync("git", ["ls-files", "-z", ...how], { cwd: repoRoot, encoding: "utf8", windowsHide: true, maxBuffer: 64 << 20, stdio: ["ignore", "pipe", "pipe"] });
  } catch {
    // No git here (a copy without .git): what git tracks can't be checked, so the gate fails.
    console.error(`FAIL ${repoRoot} is not a git checkout: what git tracks can't be checked`);
    process.exit(1);
  }
}

export const gitFiles = (repoRoot) => gitList(repoRoot).split("\0").filter(Boolean);

// What a listener reads outside the app.
const PUBLIC_TEXT = /^(?:README|CHANGELOG)\.md$|^(?:site\/(?:public|src)|relay\/src)\/.*\.(?:html|js|mjs|txt|json|xml|webmanifest)$/;

export function checkRepo(repoRoot = REPO, allowed = ALLOWED, files = null) {
  const read = (rel) => fs.readFileSync(path.join(repoRoot, rel), "utf8");
  const sources = new Map(walkRs(path.join(repoRoot, "src")).sort().map((full) => path.relative(repoRoot, full).replace(/\\/g, "/")).map((rel) => [rel, read(rel)]));
  const skip = new Set([...sources].flatMap(([rel, src]) => testModules(src, rel)));
  const tracked = files ?? gitFiles(repoRoot);
  const held = heldBack(sources.get("src/scenes.rs"));
  const scanned = [];
  let found = held.looks > 0 ? [] : [{ rule: "held-back-look", file: "src/scenes.rs", line: 0, source: "", detail: "LOOKS not found: which looks are held back can't be checked" }];
  for (const [rel, src] of sources) {
    if (skip.has(rel)) continue;
    scanned.push(rel);
    found.push(...scanRust(rel, src), ...scanLooks(rel, src, held.names));
    for (const [, glsl] of production(src).text.matchAll(/include_str!\(\s*"([^"]+\.glsl)"\s*\)/g)) {
      const at = path.posix.join(path.posix.dirname(rel), glsl);
      found.push(...scanShader(at, read(at), rel, src));
    }
  }
  for (const rel of tracked.filter((f) => PUBLIC_TEXT.test(f) && fs.existsSync(path.join(repoRoot, f)))) found.push(...scanLooks(rel, read(rel), held.names));
  found.push(...lineEndings(gitList(repoRoot, "--eol")));
  const relay = relayFiles(repoRoot);
  for (const rel of relay) found.push(...scanRelay(rel, fs.readFileSync(path.join(repoRoot, rel), "utf8")));
  const others = (dir, ext, scan) => {
    const full = path.join(repoRoot, dir);
    for (const name of fs.existsSync(full) ? fs.readdirSync(full).sort() : []) {
      if (ext.test(name)) found.push(...scan(`${dir}/${name}`, read(`${dir}/${name}`)));
    }
  };
  others(".github/workflows", /\.ya?ml$/, scanWorkflow);
  found.push(...scanInstaller("installer.iss", read("installer.iss")));
  const used = new Map();
  const violations = applyAllowed(found, allowed, used);
  allowed.forEach((a, k) => {
    if (a.file.startsWith("relay/") && !relay.length) return;
    const got = used.get(k) ?? 0;
    if (got !== a.count) violations.push({ rule: "stale-allowlist", file: a.file, line: 0, source: "", detail: `ALLOWED entry (${a.rule} ${a.file} :: ${a.anchor}) matched ${got}/${a.count}: update or remove it` });
  });
  violations.push(...trackedJunk(tracked));
  return { scanned, relay, skipped: [...skip], violations };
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
  const BOX = ["Message", "BoxW"].join("");
  const YT = ["yt", "-dlp"].join("");
  const SHEET = ["decisions", ".tsv"].join("");
  const relayThere = hasRelay(repoRoot);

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
    ["raw-message-box", "src/main.rs", `fn f() { unsafe { ${BOX}(null, text, title, MB_OK) }; }`, "a Windows message box outside message_box.rs"],
    ["raw-message-box", "src/views.rs", "fn f() { rfd::MessageDialog::new().show(); }", "rfd's message box outside message_box.rs"],
    ["raw-message-box", "src/views.rs", "fn f() { rfd::MessageDialog::default().show(); }", "rfd's message box made another way"],
    ["raw-spinner", "src/views.rs", "fn f(ui: &mut Ui) { ui.add(egui::Spinner::new().size(14.0)); }", "egui::Spinner drawn"],
    ["raw-spinner", "src/views.rs", "fn f(ui: &mut Ui) { ui.spinner(); }", "ui.spinner() drawn"],
    ["substring-host", "src/main.rs", 'fn short(text: &str) -> bool { ["spotify.link/", "spoti.fi/"].iter().any(|h| text.contains(h)) || text.contains("spotify.link/") }', '.contains("spotify.link/")'],
    ["substring-host", "src/main.rs", 'fn f(u: &str) -> bool { u.contains("//open.spotify.com/") }', '.contains("//open.spotify.com/")'],
    ["substring-host", "src/main.rs", 'fn f(u: &str) -> bool { u.contains("youtu.be") }', '.contains("youtu.be")'],
    ["raw-env", "src/importers.rs", 'fn f() { let _ = std::env::var_os("USERPROFILE"); }', "USERPROFILE read raw"],
    ["raw-env", "src/main.rs", 'fn f() { let _ = std::env::var("USERNAME"); }', "USERNAME read raw"],
    ["raw-env", "src/theme.rs", 'fn f() { use std::env; let _ = env::var_os("LOCALAPPDATA"); }', "LOCALAPPDATA read raw, not under cfg(windows)"],
    ["raw-env", "src/along.rs", 'fn f() { let _ = std::env::var("NOOBIFY_RELAY"); }', "NOOBIFY_* read raw (args::var is the way)"],
    ["raw-env", "src/main.rs", '#[cfg(not(windows))]\nfn f() { let _ = std::env::var_os("APPDATA"); }', "APPDATA read under cfg(not(windows))"],
    ["raw-file-write", "src/poster.rs", "fn f(p: &Path, b: Vec<u8>) { let _ = std::fs::write(p, b); }", "fs::write straight onto a file"],
    ["raw-file-write", "src/library.rs", "use std::fs::{self, File};\nfn f(p: &Path) { let mut out = File::create(p)?; }", "File::create straight onto a file"],
    ["raw-image-decode", "src/theme.rs", "fn f(b: &[u8]) { let p = image::load_from_memory(b).unwrap().to_rgb8(); }", "load_from_memory outside decode.rs"],
    ["raw-image-decode", "src/local.rs", "fn f(p: &Path) { let r = image::ImageReader::open(p); }", "ImageReader::open outside decode.rs"],
    ["raw-image-decode", "src/library.rs", "fn f(p: &Path) { let r = image::open(p); }", "image::open outside decode.rs"],
    ["unbounded-read", "src/procs.rs", "fn f(mut p: impl Read) { let mut b = Vec::new(); let _ = p.read_to_end(&mut b); }", "read_to_end without .take()"],
    ["unbounded-read", "src/procs.rs", "fn f(mut p: impl Read) { let q = p.by_ref().take(9);\n let _ = p.read_to_end(&mut b); }", "a .take() in the statement before doesn't count"],
    ["unbounded-read", "src/e2e.rs", "fn f(mut p: File) { let mut s = String::new(); p.read_to_string(&mut s); }", "a reader's read_to_string without .take()"],
    ["wire-full-struct", "src/along.rs", "fn f(v: Value) { let t = serde_json::from_value::<Track>(v); }", "from_value::<Track> in along.rs"],
    ["wire-full-struct", "src/share.rs", "fn f(b: &[u8]) { let t = serde_json::from_slice::<Vec<crate::api::Track>>(b); }", "from_slice::<Vec<api::Track>> in share.rs"],
    ["wire-full-struct", "src/reactions.rs", "fn f(v: Value) { let t: Track = serde_json::from_value(v)?; }", "let t: Track = from_value(..) in reactions.rs"],
    ["bare-command", "src/procs.rs", 'fn f() { let _ = Command::new("explorer").arg(x); }', "explorer by its name alone"],
    ["bare-command", "src/update.rs", 'fn f() { let _ = std::process::Command::new("cmd.exe"); }', "cmd.exe by its name alone"],
    ["bare-command", "src/update.rs", 'fn f() { let _ = crate::procs::quiet_cmd("powershell"); }', "powershell by its name alone"],
    ["unchecked-slice", "src/views.rs", "fn f() { crate::playfirst::in_view(tracks, &shown[first..last]); }", "&shown[first..last] in views.rs"],
    ["unchecked-slice", "src/views/side.rs", "fn f() { let rows = self.queue[from..to].to_vec(); }", "self.queue[from..to] in views/"],
    ["substring-host", "src/youtube.rs", 'fn f(link: &str) -> bool { link.contains("//soundcloud.com/") }', '.contains("//soundcloud.com/") in youtube.rs, once excused'],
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
    ["src/library.rs", "fn f(p: &Path, b: &str) { let _ = crate::config::save(p, b); let _ = File::open(p); self.write(b); }\n#[cfg(test)]\nfn t() { std::fs::write(p, b).unwrap(); }", "config::save, reading, and a test's own files"],
    ["src/main.rs", 'fn f() {}\n#[cfg(test)]\nmod tests {\n  fn t(ctx: &Context) { ctx.data_mut(|d| ctx.request_repaint()); let _ = std::env::var("USERNAME"); let _ = ureq::get("x"); }\n}', "the tests module is not production"],
    ["src/decode.rs", "fn f(b: &[u8]) { let r = image::ImageReader::new(Cursor::new(b)); }", "a picture decoded in decode.rs"],
    ["src/analyze.rs", "fn f(p: impl Read) { let _ = p\n  .take(MOST as u64 + 1)\n  .read_to_end(&mut bytes); let s = std::fs::read_to_string(x); let b = r.body_mut().read_to_string(); }", "a bounded read over lines, and whole-file helpers"],
    ["src/along.rs", "fn f(v: Value) { let t = serde_json::from_value::<WireTrack>(v); let m = serde_json::from_value::<Member>(w); }", "a WireTrack read in along.rs"],
    ["src/procs.rs", 'fn f() { let _ = Command::new(explorer()); let _ = Command::new("xdg-open"); }', "Explorer by its full path"],
    ["src/views.rs", 'fn f() { g(shown.get(first..last).unwrap_or(&[])); let a = &row[..1]; let b = &s[i..]; let c = [0..n]; let d = "x[a..b]"; }\n#[cfg(test)]\nfn t() { let w = &src[start..end]; }', "a checked slice, a one-sided one, a string and a test's own"],
    ["src/stats.rs", "fn f() { let a = &days[from..to]; }", "a slice outside the views"],
  ];
  for (const [file, snippet, name] of good) {
    const got = scanRust(file, snippet);
    check(got.length === 0, `good Rust passes: ${name}`, JSON.stringify(got.map((v) => `${v.rule}@${v.line}`)));
  }

  const others = [
    [scanRelay, "raw-client-ip", "relay/src/lists.js", 'const ip = request.headers.get("cf-connecting-ip");', "the caller's address read outside auth_utils.js"],
    [scanRelay, "fail-open-catch", "relay/src/lists.js", "try {\n  return await ok();\n} catch (e) {\n  // no limiter\n  return true;\n}", "catch (e) { return true } over lines"],
    [scanRelay, "fail-open-catch", "relay/src/lists.js", "const ok = await ask().catch(() => true);", ".catch(() => true)"],
    [scanInstaller, "installer-full-paths", "installer.iss", "  Exec(ExpandConstant('{cmd}'), '/C x', '', SW_HIDE, ewWaitUntilTerminated, R);", "{cmd}"],
    [scanInstaller, "installer-full-paths", "installer.iss", "  P := '/C tasklist /FI \"IMAGENAME eq noobify.exe\" | find /I \"noobify.exe\"';", "tasklist and find by name"],
    [scanInstaller, "installer-full-paths", "installer.iss", "  Exec(ExpandConstant('{sys}\\taskkill.exe'), '/F', '', SW_HIDE, ewNoWait, R);", "run without saying in which folder"],
    [scanInstaller, "installer-full-paths", "installer.iss", "  P := '/C netsh.exe advfirewall';", "netsh by its name"],
    [scanInstaller, "installer-asks-silent", "installer.iss", "  ShellExec('runas', ExpandConstant('{sys}\\cmd.exe'), P, ExpandConstant('{sys}'), SW_HIDE, ewNoWait, R);", "administrator rights asked for in a silent run"],
    [scanInstaller, "installer-asks-silent", "installer.iss", "PrivilegesRequired=admin", "administrator rights asked for by every run"],
    [scanInstaller, "installer-phone-firewall", "installer.iss", "  T := 'add rule name=\"x\" dir=in action=allow profile=any remoteip=LocalSubnet,100.64.0.0/10';", "the phone let in on every network"],
    [scanInstaller, "installer-phone-firewall", "installer.iss", "  T := 'add rule name=\"x\" dir=in action=allow remoteip=LocalSubnet,100.64.0.0/10';", "a firewall rule with no profile"],
    [scanInstaller, "installer-phone-firewall", "installer.iss", "  T := 'add rule name=\"x\" dir=in profile=private,public remoteip=LocalSubnet,100.64.0.0/10';", "the phone let in on public networks too"],
    [scanInstaller, "installer-phone-firewall", "installer.iss", "  T := 'add rule name=\"x\" dir=in profile=private';", "a firewall rule for any address"],
    [scanInstaller, "installer-phone-firewall", "installer.iss", "  T := 'add rule name=\"x\" dir=in profile=private remoteip=any';", "a firewall rule for any address, said"],
    [scanInstaller, "installer-phone-firewall", "installer.iss", 'Name: "phone"; Description: "x"; GroupDescription: "Phone:"', "the phone's firewall ticked for everyone"],
    [scanWorkflow, "unpinned-action", ".github/workflows/release.yml", "      - uses: actions/checkout@v4", "an action by its tag"],
  ];
  for (const [scan, rule, file, snippet, name] of others) {
    const got = scan(file, snippet).map((v) => v.rule);
    check(got.includes(rule), `bad file fails [${rule}]: ${name}`, JSON.stringify(got));
  }
  for (const [scan, file, snippet, name] of [
    [scanRelay, "relay/src/auth_utils.js", 'return normalizeIp(request.headers.get("CF-Connecting-IP") || "");', "auth_utils.js reads the caller's address"],
    [scanRelay, "relay/src/lists.js", "// CF-Connecting-IP is auth_utils.js's to read\ntry { a(); return true; } catch { return false; }", "a comment, and a catch that returns false"],
    [scanInstaller, "installer.iss", "  Exec(ExpandConstant('{sys}\\taskkill.exe'), '/F', ExpandConstant('{sys}'), SW_HIDE, ewNoWait, R);", "a full path in {sys}"],
    [scanWorkflow, ".github/workflows/release.yml", `      - uses: actions/checkout@${"a1".repeat(20)} # v4\n      - uses: ./here`, "an action by its commit"],
  ]) {
    const got = scan(file, snippet);
    check(got.length === 0, `good file passes: ${name}`, JSON.stringify(got));
  }

  // 3. The repository itself passes, and every rule bites on its real files.
  {
    const { violations, scanned } = checkRepo(repoRoot);
    check(violations.length === 0, `the repository passes (${scanned.length} production files)`, JSON.stringify(violations.slice(0, 5)));
    check(["src/main.rs", "src/views.rs", "src/youtube.rs", "src/along.rs"].every((f) => scanned.includes(f)) && !["src/stress.rs", "src/views/sweep.rs", "src/horizon_tests.rs"].some((f) => scanned.includes(f)), "src/**/*.rs is scanned, #[cfg(test)] modules are not");
  }
  const mutate = (rel, from, to, rule, label, scan = scanRust) => {
    const real = read(rel);
    const mutated = real.replace(from, to);
    const got = applyAllowed(scan(rel, mutated)).map((v) => v.rule);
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
  mutate("src/poster.rs", "crate::config::save(&path, b)", "std::fs::write(&path, b)", "raw-file-write", "src/poster.rs writing the picture straight onto the file picked");
  mutate("src/export.rs", "crate::procs::open(dir)", `std::process::Command::new("${RUN}").arg(dir).spawn()`, "raw-open", "src/export.rs opening through rundll32");
  mutate("src/theme.rs", /crate::decode::\w+\(/, "image::load_from_memory(", "raw-image-decode", "src/theme.rs decoding a cover itself again");
  mutate("src/procs.rs", "pipe.by_ref().take(most).read_to_end", "pipe.read_to_end", "unbounded-read", "src/procs.rs reading a helper without end");
  mutate("src/along.rs", "from_value::<Member>", "from_value::<Track>", "wire-full-struct", "src/along.rs reading a whole Track from the relay");
  mutate("src/procs.rs", "Command::new(explorer())", 'Command::new("explorer")', "bare-command", "src/procs.rs starting explorer by its name");
  mutate("src/views.rs", "shown.get(visible.clone()).unwrap_or(&[])", "&shown[first..last]", "unchecked-slice", "src/views.rs slicing a table's rows by what was scrolled to, unchecked");
  mutate("src/youtube.rs", /is_sound_link\(&?(\w+)\)/, '$1.contains("//soundcloud.com/")', "substring-host", "src/youtube.rs looking for soundcloud.com anywhere in a link again");
  if (relayThere) mutate("relay/src/lists.js", "export async function createList(request, env, url) {", 'export async function createList(request, env, url) {\n  const other = request.headers.get("CF-Connecting-IP");', "raw-client-ip", "a raw address read in relay/src/lists.js", scanRelay);
  if (relayThere) mutate("relay/src/lists.js", "export async function createList(request, env, url) {", "export async function createList(request, env, url) {\n  try { x(); } catch { return true; }", "fail-open-catch", "a catch { return true } in relay/src/lists.js", scanRelay);
  mutate("installer.iss", "{sys}\\tasklist.exe", "tasklist.exe", "installer-full-paths", "installer.iss running tasklist by its name", scanInstaller);
  mutate("installer.iss", "else if not Silent then", "else", "installer-asks-silent", "installer.iss asking for an administrator in a silent run", scanInstaller);
  mutate("installer.iss", "profile=private", "profile=any", "installer-phone-firewall", "installer.iss letting the phone in on every network", scanInstaller);
  mutate("installer.iss", " profile=private", "", "installer-phone-firewall", "installer.iss naming no network", scanInstaller);
  mutate("installer.iss", "remoteip=LocalSubnet,100.64.0.0/10", "remoteip=any", "installer-phone-firewall", "installer.iss letting any address in", scanInstaller);
  mutate("installer.iss", "; Flags: unchecked", "", "installer-phone-firewall", "installer.iss ticking the phone's firewall by itself", scanInstaller);
  mutate(".github/workflows/release.yml", /@[0-9a-f]{40}/, "@v4", "unpinned-action", "release.yml using an action by its tag", scanWorkflow);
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
  // Looks held back, in the shapes they got out before.
  {
    const scenes = read("src/scenes.rs");
    const { looks, names } = heldBack(scenes);
    check(looks >= 6 && names.length > 0, "src/scenes.rs says which looks there are, and which are held back", JSON.stringify({ looks, names }));
    const [name = "Harmonic Phase"] = names;
    const leaks = (file, src) => scanLooks(file, src, [name]).length;
    const swap = (rel, from, to, label) => {
      const real = read(rel);
      check(real.includes(from) && leaks(rel, real) === 0 && leaks(rel, real.replace(from, to)) > 0, `in-memory mutation [held-back-look]: ${label}`);
    };
    swap("src/settings.rs", "stage aurora liquid horizon classic preview", `stage aurora liquid horizon ${name.toLowerCase()} classic preview`, "the settings' search words name it again");
    swap("src/settings.rs", "LOOKS.iter().filter(|l| offered(l.0)).copied().unzip()", "LOOKS.iter().copied().unzip()", "the settings' choice lists every look again");
    swap("src/views.rs", "LOOKS.iter().cycle().skip(place(*style) + 1).find(|l| offered(l.0));", "Some(LOOKS[(place(*style) + 1) % LOOKS.len()]);", "a click steps on to every look again");
    swap("CHANGELOG.md", "### New", `### New\n- **${name}**: a new look.`, "the changelog announces it");
    check(leaks("src/views.rs", "fn f() { for (n, _) in crate::scenes::LOOKS { add(n); } }") === 1 && leaks("src/views.rs", `// ${name} stands in\nfn f() { let n = LOOKS[place(s)].1; }`) === 0, "for ... in LOOKS fails; a comment and a look's own name pass");
    check(heldBack(scenes.replace("&[PHASE]", "&[]")).names.length === 0, "with nothing held back, nothing is looked for");
  }
  // The shader and the file that drives it.
  {
    const [glsl, rs] = [read("src/horizon.glsl"), read("src/horizon.rs")];
    const wrong = (g, r) => scanShader("src/horizon.glsl", g, "src/horizon.rs", r).map((v) => v.detail);
    check(wrong(glsl, rs).length === 0, "src/horizon.glsl and src/horizon.rs agree", wrong(glsl, rs).join("; "));
    const broken = (which, from, to, says, label) => {
      const got = which === "glsl" ? wrong(glsl.replace(from, to), rs) : wrong(glsl, rs.replace(from, to));
      check((which === "glsl" ? glsl : rs).includes(from) && got.some((d) => d.includes(says)), `in-memory mutation [shader-contract]: ${label}`, got.join("; "));
    };
    broken("glsl", "uniform vec2 u_rows;", "uniform vec3 u_rows;", "u_rows is a vec3", "a uniform's type changed in the shader alone");
    broken("glsl", "uniform vec3 u_glint;", "uniform vec3 u_shine;", "u_shine is never looked up", "a uniform renamed in the shader alone");
    broken("rs", "gl.uniform_1_f32(at.ribbons.as_ref(), ribbons as f32);", "", "u_ribbons is never set", "a uniform looked up and never set");
    broken("rs", "gl.uniform_1_f32(at.ribbons.as_ref(), ribbons as f32);", "gl.uniform_1_i32(at.ribbons.as_ref(), ribbons);", "u_ribbons is a float", "a float set as a whole number");
    broken("rs", "gl.uniform_3_f32_slice(at.colors.as_ref(), &colors);", "gl.uniform_3_f32(at.colors.as_ref(), 0.0, 0.0, 0.0);", "u_colors is a vec3[5]", "only the first of five colours set");
    broken("glsl", "flat in vec2 v_occ_w;", "in vec2 v_occ_w;", "v_occ_w is handed on", "flat dropped in one stage");
    broken("glsl", "in vec3 v_occlude;", "in vec2 v_occlude;", "v_occlude is handed on", "a varying's type changed in one stage");
    broken("glsl", "rem * sqrt(rem)", "pow(rem, 1.5)", "pow of a base", "pow(1.0 - under, 1.5) back");
  }
  // Line endings, as `git ls-files --eol` says them.
  {
    const row = (i, attr, file) => `i/${i}  w/lf   attr/${attr} \t${file}\0`;
    const got = lineEndings(row("lf", "text=auto eol=lf", "a.rs") + row("-text", "text=auto eol=lf", "b.png") + row("none", "", "empty") + row("crlf", "text=auto eol=lf", "c.rs") + row("mixed", "text eol=lf", "d.sh") + row("lf", "", "src/horizon.glsl")).map((v) => v.file);
    check(JSON.stringify(got) === JSON.stringify(["c.rs", "d.sh", "src/horizon.glsl"]), "CRLF or mixed in git, and text without eol=lf, fail; LF text, pictures and empty files pass", JSON.stringify(got));
    check(gitList(repoRoot, "--eol").split("\0").length > 500 && lineEndings(gitList(repoRoot, "--eol")).length === 0, "every text file tracked is LF everywhere");
  }
  {
    const rules = (file, src) => scanRelay(file, src).map((v) => v.rule);
    for (const src of ["try { return (await l.limit(k)).success; } catch { return true; }", "try { a(); } catch (e) {\n  // (no limit: fine)\n  return true;\n}"]) {
      check(rules("relay/src/lists.js", src).includes("relay-fail-open"), "bad JS fails [relay-fail-open]", src);
    }
    check(rules("relay/src/lists.js", "const { success } = await env.SHARES.limit({ key: ip });").includes("relay-raw-limit"), "bad JS fails [relay-raw-limit]: a limit asked by the raw address");
    check(scanRelay("relay/src/lists.js", "a();\ntry { b(); } catch { return true; }")[0]?.line === 2, "and says the line");
    check(rules("relay/src/lists.js", 'try { a(); } catch { return false; }\nif (!(await admit(env, request, "SHARES", "share"))) return true;').length === 0, "good JS passes: refused when it breaks, asked through admit");
    if (relayThere) {
      const auth = read("relay/src/auth_utils.js");
      const open = auth.replace(".success === true;\n  } catch {\n    return false;", ".success === true;\n  } catch {\n    return true;");
      check(open !== auth && rules("relay/src/auth_utils.js", auth).length === 0 && rules("relay/src/auth_utils.js", open).includes("relay-fail-open"), "in-memory mutation [relay-fail-open]: checkRouteRateLimit letting through when it breaks");
      const { relay } = checkRepo(repoRoot);
      check(["relay/src/index.js", "relay/src/auth_utils.js", "relay/node/runtime.mjs"].every((f) => relay.includes(f)) && !relay.some((f) => f.includes("test-") || f.includes("node_modules")), "the relay's code is scanned, its tests and packages are not");
    }
  }
  {
    const files = ["src/main.rs", "site/tools/clips12-network.log", "dist/old.rar", `docs/${SHEET}`, `relay/${SHEET}.md`];
    const got = trackedJunk(files).map((v) => v.file);
    check(JSON.stringify(got) === JSON.stringify(["site/tools/clips12-network.log", "dist/old.rar", `docs/${SHEET}`]), "tracked *.log, *.rar and decisions sheets fail; other files pass", JSON.stringify(got));
    const { violations } = checkRepo(repoRoot, ALLOWED, [...gitFiles(repoRoot), "site/tools/showcase-network.log"]);
    check(violations.some((v) => v.rule === "tracked-junk" && v.file === "site/tools/showcase-network.log"), "a log added to git ls-files fails the repository check", JSON.stringify(violations));
  }
  {
    for (const f of [".crew/mutants.toml", ".claude/settings.json", `site/.orc${"a"}/state.json`, "relay/.dev.vars", "relay/.dev.vars.local", `a/${SHEET}`, "x.log"]) {
      check(trackedJunk([f]).length === 1, `tracked ${f} fails [tracked-junk]`);
    }
    const fine = ["src/crew.rs", ".github/workflows/release.yml", ".gitignore", "docs/dev.vars.md"];
    check(trackedJunk(fine).length === 0, "ordinary files are not junk", JSON.stringify(trackedJunk(fine)));
  }
  {
    // (Put together here, so the scan of this file finds nothing.)
    const at = "@";
    const home = ["", "home", ""].join("/");
    const words = new Set([wordHash("Quuxly")]);
    const ID = 'id = "0123456789abcdef0123456789abcdef"';
    for (const [rule, file, text, name] of [
      ["private-email", "README.md", `write to some.body${at}gmail.com`, "a personal mailbox"],
      ["private-path", "src/a.rs", `// see ${home}realperson/notes`, "a real home folder"],
      ["private-path", "src/a.rs", `"C:${"\\\\"}Users${"\\\\"}Realperson${"\\\\"}x"`, "a real Windows home folder, escaped"],
      ["private-word", "src/a.rs", "// as QUUXLY asked", "a private name, in any case"],
      ["private-id", "relay/wrangler.toml", ID, "a live KV id"],
    ]) {
      const got = scanPrivate(file, text, words).map((v) => v.rule);
      check(got.includes(rule), `public release fails [${rule}]: ${name}`, JSON.stringify(got));
    }
    const fine = scanPrivate("relay/wrangler.toml", `support${at}noobify.xyz, me${at}example.com, ${home}someone/Music\nid = "${"0".repeat(32)}"`, words);
    check(fine.length === 0, "public release passes: the public address, made-up homes and a zeroed KV id", JSON.stringify(fine));
    check(PRIVATE_WORDS.size >= 10 && [...PRIVATE_WORDS].every((h) => /^[0-9a-f]{16}$/.test(h)), "the private names are kept as hashes");
    const mine = checkPrivate(repoRoot, ["scripts/check-invariants.mjs"]);
    check(mine.length === 0, "this file itself holds nothing private", JSON.stringify(mine));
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
  const { scanned, relay, skipped, violations } = checkRepo(REPO);
  const publicRelease = process.argv.includes("--public-release");
  if (publicRelease) violations.push(...checkPrivate(REPO));
  if (violations.length > 0) {
    for (const v of violations) console.error(`FAIL ${v.file}:${v.line} [${v.rule}] ${v.detail}`);
    process.exit(1);
  }
  console.log(`ok   scanned ${scanned.length} production Rust files (${skipped.length} test-only modules skipped) and ${relay.length} of the relay's: 0 invariant violations`);
  const looked = ALLOWED.filter((a) => relay.length || !a.file.startsWith("relay/")).length;
  console.log(`ok   verified ${looked} ALLOWED exceptions exact (0 stale), and git tracks no logs, archives, decisions sheets, local secrets or tools' folders`);
  if (publicRelease) console.log("ok   nothing private in any tracked file");
  process.exit(0);
}
