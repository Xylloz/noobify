// Layer 2 zero-popup static check for Windows background child processes.
// Scans scripts/, relay/, qa/, and src/ (plus src-tauri/src/ if present) to catch:
//   - Node spawn / spawnSync / execFile / execFileSync / exec / execSync missing `windowsHide: true`
//   - Node powershell.exe / pwsh invocations missing `-WindowStyle Hidden`
//   - Embedded or .ps1 PowerShell `Start-Process` missing `-WindowStyle Hidden`
//   - Rust `Command::new(...)` missing `creation_flags(0x0800_0000)` / `CREATE_NO_WINDOW`
//     (except explicitly documented GUI / non-Windows / test-sentinel allowlist entries)
//
// Usage:
//   node scripts/check-no-popup.mjs          check the repository
//   node scripts/check-no-popup.mjs --prove  run in-memory mutation & regression self-tests

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");

const SKIP_DIRS = new Set([".git", "node_modules", "target", "dist", ".wrangler"]);

// Explicit allowlist for Rust `Command::new(...)` sites that intentionally launch a
// user-facing Windows GUI app via `procs::outside`, run only on non-Windows (`xdg-open`),
// or are a `#[cfg(test)]` dummy sentinel. Every entry is pinned to exact `file:line` and
// checked for staleness so new unguarded `Command::new` calls always fail.
export const ALLOWED_RUST = Object.freeze({
  "src/export.rs:1315": { kind: "GUI_OUTSIDE", reason: "procs::outside(explorer) opens exported folder in Windows Explorer" },
  "src/export.rs:1317": { kind: "NON_WINDOWS", reason: "#[cfg(not(windows))] xdg-open folder" },
  "src/main.rs:1190": { kind: "GUI_OUTSIDE", reason: "procs::outside(rundll32.exe) opens https URL in default browser" },
  "src/main.rs:1192": { kind: "NON_WINDOWS", reason: "#[cfg(not(windows))] xdg-open URL" },
  "src/main.rs:5323": { kind: "GUI_OUTSIDE", reason: "procs::outside(explorer /select) reveals saved track" },
  "src/settings.rs:433": { kind: "GUI_OUTSIDE", reason: "procs::outside(explorer | xdg-open) opens folder from Settings" },
  "src/update.rs:811": { kind: "GUI_OUTSIDE", reason: "procs::outside(setup.exe /VERYSILENT) runs Inno Setup GUI installer out of job" },
  "src/update.rs:828": { kind: "GUI_OUTSIDE", reason: "procs::outside(current_exe) relaunches GUI noobify.exe after Smart App Control alert" },
  "src/views.rs:4207": { kind: "GUI_OUTSIDE", reason: "procs::outside(explorer /select) reveals local track file" },
  "src/youtube.rs:2606": { kind: "TODO(native)", reason: "cfg!(test) sentinel Command::new(\"noobify-tests-start-no-yt-dlp\") never spawns a real binary" },
});

const JS_PREFIX_KEYWORDS = new Set([
  "return", "case", "throw", "typeof", "void", "delete",
  "in", "of", "instanceof", "new", "yield", "await", "else", "do",
]);

const JS_DECL_KEYWORDS = new Set(["function", "class", "import", "export", "get", "set"]);

const NODE_SPAWN_FNS = new Set(["spawn", "spawnSync", "execFile", "execFileSync", "exec", "execSync"]);
const NODE_CP_OBJECTS = new Set(["child_process", "childProcess", "cp"]);

function lineAt(src, index) {
  let line = 1;
  for (let i = 0; i < index && i < src.length; i++) {
    if (src.charCodeAt(i) === 10) line++;
  }
  return line;
}

function isIdentStart(ch) {
  return /[A-Za-z_$]/.test(ch);
}

function isIdentPart(ch) {
  return /[A-Za-z0-9_$]/.test(ch);
}

// Lexes JS/MJS source into:
//   - `code`: same length as `src` with comments, strings, regexes, and static template
//     text replaced by spaces (preserving `\n`), while keeping `${ ... }` interpolation code.
//   - `strings`: extracted string/template literal contents (excluding comments and regexes)
//     for scanning embedded PowerShell `Start-Process` invocations.
export function lexJs(src) {
  const out = new Array(src.length);
  const strings = [];
  let i = 0;
  let line = 1;
  let lastSig = "other"; // "expr_end" | "other"
  const templateStack = []; // brace depth of active `${ ... }` interpolations

  const blank = (pos) => {
    const ch = src[pos];
    out[pos] = ch === "\n" ? "\n" : " ";
    if (ch === "\n") line++;
  };

  const keep = (pos) => {
    const ch = src[pos];
    out[pos] = ch;
    if (ch === "\n") line++;
  };

  function consumeTemplateTail(startLine, buf) {
    let text = buf;
    while (i < src.length) {
      const ch = src[i];
      if (ch === "\\") {
        text += src.slice(i, i + 2);
        blank(i++);
        if (i < src.length) blank(i++);
        continue;
      }
      if (ch === "`") {
        blank(i++);
        strings.push({ line: startLine, text, kind: "template" });
        lastSig = "expr_end";
        return;
      }
      if (ch === "$" && src[i + 1] === "{") {
        text += "${...}";
        keep(i++);
        keep(i++);
        templateStack.push({ braceDepth: 0, startLine, text });
        lastSig = "other";
        return;
      }
      text += ch;
      blank(i++);
    }
    strings.push({ line: startLine, text, kind: "template" });
  }

  while (i < src.length) {
    const ch = src[i];
    const next = src[i + 1];

    // Line comment
    if (ch === "/" && next === "/") {
      while (i < src.length && src[i] !== "\n") blank(i++);
      continue;
    }

    // Block comment
    if (ch === "/" && next === "*") {
      blank(i++);
      blank(i++);
      while (i < src.length) {
        if (src[i] === "*" && src[i + 1] === "/") {
          blank(i++);
          blank(i++);
          break;
        }
        blank(i++);
      }
      continue;
    }

    // String literal ('...' or "...")
    if (ch === "'" || ch === '"') {
      const quote = ch;
      const startLine = line;
      let text = "";
      blank(i++);
      while (i < src.length) {
        if (src[i] === "\\") {
          text += src.slice(i, i + 2);
          blank(i++);
          if (i < src.length) blank(i++);
          continue;
        }
        if (src[i] === quote) {
          blank(i++);
          break;
        }
        text += src[i];
        blank(i++);
      }
      strings.push({ line: startLine, text, kind: "string" });
      lastSig = "expr_end";
      continue;
    }

    // Template literal start
    if (ch === "`") {
      const startLine = line;
      blank(i++);
      consumeTemplateTail(startLine, "");
      continue;
    }

    // Closing `}` of a `${ ... }` template interpolation
    if (ch === "}" && templateStack.length > 0) {
      const top = templateStack[templateStack.length - 1];
      if (top.braceDepth === 0) {
        templateStack.pop();
        keep(i++);
        consumeTemplateTail(top.startLine, top.text);
        continue;
      }
      top.braceDepth--;
      keep(i++);
      lastSig = "expr_end";
      continue;
    }

    if (ch === "{" && templateStack.length > 0) {
      templateStack[templateStack.length - 1].braceDepth++;
      keep(i++);
      lastSig = "other";
      continue;
    }

    // Regex literal vs division operator
    if (ch === "/" && lastSig !== "expr_end") {
      blank(i++);
      let inClass = false;
      while (i < src.length) {
        if (src[i] === "\\") {
          blank(i++);
          if (i < src.length) blank(i++);
          continue;
        }
        if (src[i] === "[") {
          inClass = true;
          blank(i++);
          continue;
        }
        if (src[i] === "]") {
          inClass = false;
          blank(i++);
          continue;
        }
        if (src[i] === "/" && !inClass) {
          blank(i++);
          while (i < src.length && /[A-Za-z]/.test(src[i])) blank(i++);
          break;
        }
        if (src[i] === "\n") break;
        blank(i++);
      }
      lastSig = "expr_end";
      continue;
    }

    // Identifiers and keywords
    if (isIdentStart(ch)) {
      const start = i;
      while (i < src.length && isIdentPart(src[i])) keep(i++);
      const word = src.slice(start, i);
      lastSig = JS_PREFIX_KEYWORDS.has(word) ? "other" : "expr_end";
      continue;
    }

    // Numbers
    if (/[0-9]/.test(ch)) {
      while (i < src.length && /[0-9A-Za-z_.]/.test(src[i])) keep(i++);
      lastSig = "expr_end";
      continue;
    }

    // Whitespace
    if (/\s/.test(ch)) {
      keep(i++);
      continue;
    }

    // Increment / decrement preserve expr_end
    if ((ch === "+" && next === "+") || (ch === "-" && next === "-")) {
      keep(i++);
      keep(i++);
      lastSig = "expr_end";
      continue;
    }

    keep(i++);
    lastSig = ch === ")" || ch === "]" || ch === "}" ? "expr_end" : "other";
  }

  return { code: out.join(""), strings };
}

function findMatchingParen(code, openIdx) {
  let depth = 0;
  for (let i = openIdx; i < code.length; i++) {
    const ch = code[i];
    if (ch === "(") depth++;
    else if (ch === ")") {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function splitTopLevelArgs(argsCode, argsRaw) {
  const parts = [];
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  let start = 0;
  for (let i = 0; i < argsCode.length; i++) {
    const ch = argsCode[i];
    if (ch === "(") paren++;
    else if (ch === ")") paren--;
    else if (ch === "[") bracket++;
    else if (ch === "]") bracket--;
    else if (ch === "{") brace++;
    else if (ch === "}") brace--;
    else if (ch === "," && paren === 0 && bracket === 0 && brace === 0) {
      parts.push({ code: argsCode.slice(start, i), raw: argsRaw.slice(start, i) });
      start = i + 1;
    }
  }
  parts.push({ code: argsCode.slice(start), raw: argsRaw.slice(start) });
  return parts;
}

// Checks whether a single top-level call argument is an options object literal
// containing `windowsHide: true` at its top-level object property depth (immune to
// nested call expressions like `[execFileSync(..., { windowsHide: true })]`).
function argHasTopLevelWindowsHide(argCode) {
  const trimmed = argCode.trim();
  if (!trimmed.startsWith("{")) return false;
  // Extract only characters at paren=0, bracket=0, brace=1 so nested objects/calls cannot spoof.
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  let topProps = "";
  for (let i = 0; i < trimmed.length; i++) {
    const ch = trimmed[i];
    if (ch === "{") {
      brace++;
      if (brace === 1) continue;
    } else if (ch === "}") {
      brace--;
      continue;
    } else if (ch === "(") {
      paren++;
      continue;
    } else if (ch === ")") {
      paren--;
      continue;
    } else if (ch === "[") {
      bracket++;
      continue;
    } else if (ch === "]") {
      bracket--;
      continue;
    }
    if (brace === 1 && paren === 0 && bracket === 0) topProps += ch;
  }
  return /\bwindowsHide\s*:\s*true\b/.test(topProps);
}

function prevWordBefore(code, idx) {
  let j = idx - 1;
  while (j >= 0 && /\s/.test(code[j])) j--;
  if (j < 0) return { prevChar: "", word: "" };
  if (!isIdentPart(code[j])) return { prevChar: code[j], word: "" };
  const end = j + 1;
  while (j >= 0 && isIdentPart(code[j])) j--;
  return { prevChar: code[j] ?? "", word: code.slice(j + 1, end) };
}

function fileDefinesHiddenPsHelper(src, helperName) {
  const escaped = helperName.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const fnRe = new RegExp(`(?:function\\s+${escaped}\\b|\\b(?:const|let|var)\\s+${escaped}\\s*=)([\\s\\S]{0,600})`, "m");
  const m = fnRe.exec(src);
  if (!m) return false;
  return /['"]-WindowStyle['"]\s*,\s*['"]Hidden['"]/i.test(m[1]);
}

function checkPowerShellStatements(filePath, baseLine, text, violations) {
  // Join PowerShell backtick line continuations without losing starting line accuracy.
  const lines = text.split(/\r?\n/);
  for (let idx = 0; idx < lines.length; idx++) {
    let logical = lines[idx];
    const startLine = baseLine + idx;
    while (/`\s*$/.test(logical) && idx + 1 < lines.length) {
      idx++;
      logical = logical.replace(/`\s*$/, " ") + lines[idx];
    }
    const statements = logical.split(";");
    for (const stmt of statements) {
      if (!/\bStart-Process\s+(?:-\w|['"$])/i.test(stmt)) continue;
      if (!/(?:^|\s)-WindowStyle\s+Hidden(?:\s|$|[;)"'`])/i.test(stmt)) {
        violations.push({
          file: filePath,
          line: startLine,
          rule: "ps-start-process-missing-hidden",
          detail: "PowerShell Start-Process missing `-WindowStyle Hidden`",
        });
      }
    }
  }
}

export function scanJsSource(filePath, src) {
  const violations = [];
  const { code, strings } = lexJs(src);

  const callRe = /\b([A-Za-z_$][A-Za-z0-9_$]*)\s*\(/g;
  let m;
  while ((m = callRe.exec(code)) !== null) {
    const fn = m[1];
    if (!NODE_SPAWN_FNS.has(fn)) continue;

    const matchStart = m.index;
    const openParen = m.index + m[0].length - 1;

    // Check what precedes the identifier:
    //   - Ignore declarations (`function spawn(...)`, `class ...`)
    //   - Ignore `.exec(...)` / member calls EXCEPT known child_process namespaces (`cp.spawn`, `child_process.execFile`, etc.)
    const before = prevWordBefore(code, matchStart);
    if (JS_DECL_KEYWORDS.has(before.word)) continue;
    if (before.prevChar === ".") {
      let dotIdx = matchStart - 1;
      while (dotIdx >= 0 && /\s/.test(code[dotIdx])) dotIdx--;
      const obj = prevWordBefore(code, dotIdx);
      if (!NODE_CP_OBJECTS.has(obj.word)) continue;
    }

    const closeParen = findMatchingParen(code, openParen);
    if (closeParen < 0) continue;

    const argsCode = code.slice(openParen + 1, closeParen);
    const argsRaw = src.slice(openParen + 1, closeParen);
    const args = splitTopLevelArgs(argsCode, argsRaw);
    const line = lineAt(src, matchStart);

    const hasHide = args.some((a) => argHasTopLevelWindowsHide(a.code));
    if (!hasHide) {
      violations.push({
        file: filePath,
        line,
        rule: "node-missing-windows-hide",
        detail: `${fn}(...) missing top-level \`windowsHide: true\` option`,
      });
    }

    // If launching powershell.exe / pwsh directly, also enforce `-WindowStyle Hidden`.
    const firstArgRaw = (args[0]?.raw ?? "").trim();
    if (/^['"`](?:powershell(?:\.exe)?|pwsh(?:\.exe)?)['"`]$/i.test(firstArgRaw)) {
      const secondArgRaw = (args[1]?.raw ?? "").trim();
      const inlineHidden =
        /['"]-WindowStyle['"]\s*,\s*['"]Hidden['"]/i.test(secondArgRaw) ||
        /-WindowStyle\s+Hidden\b/i.test(secondArgRaw);
      const helperMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s*\(/.exec(secondArgRaw);
      const helperHidden = helperMatch ? fileDefinesHiddenPsHelper(src, helperMatch[1]) : false;
      if (!inlineHidden && !helperHidden) {
        violations.push({
          file: filePath,
          line,
          rule: "node-powershell-missing-hidden",
          detail: `${fn}(${firstArgRaw}, ...) missing \`-WindowStyle Hidden\` argument`,
        });
      }
    }
  }

  for (const s of strings) {
    if (/\bStart-Process\b/i.test(s.text)) {
      checkPowerShellStatements(filePath, s.line, s.text, violations);
    }
  }

  return violations;
}

export function scanPs1Source(filePath, src) {
  // Strip PowerShell `<# ... #>` block comments and `# ...` line comments (preserving `\n`).
  const out = new Array(src.length);
  let i = 0;
  let inSingle = false;
  let inDouble = false;
  while (i < src.length) {
    const ch = src[i];
    const next = src[i + 1];
    if (!inSingle && !inDouble && ch === "<" && next === "#") {
      out[i++] = " ";
      out[i++] = " ";
      while (i < src.length) {
        if (src[i] === "#" && src[i + 1] === ">") {
          out[i++] = " ";
          out[i++] = " ";
          break;
        }
        out[i] = src[i] === "\n" ? "\n" : " ";
        i++;
      }
      continue;
    }
    if (!inSingle && !inDouble && ch === "#") {
      while (i < src.length && src[i] !== "\n") {
        out[i++] = " ";
      }
      continue;
    }
    if (!inDouble && ch === "'") {
      inSingle = !inSingle;
      out[i++] = ch;
      continue;
    }
    if (!inSingle && ch === "`" && inDouble && i + 1 < src.length) {
      out[i++] = ch;
      out[i++] = src[i];
      continue;
    }
    if (!inSingle && ch === '"') {
      inDouble = !inDouble;
      out[i++] = ch;
      continue;
    }
    out[i++] = ch;
  }

  const violations = [];
  checkPowerShellStatements(filePath, 1, out.join(""), violations);
  return violations;
}

// Lexes Rust source by replacing comments (`//`, nested `/* ... */`), normal/byte/raw
// string literals, and char literals with spaces while preserving `\n` and lifetimes.
export function stripRust(src) {
  const out = new Array(src.length);
  let i = 0;
  const blank = (pos) => {
    out[pos] = src[pos] === "\n" ? "\n" : " ";
  };

  while (i < src.length) {
    const ch = src[i];
    const next = src[i + 1];

    // Line comment
    if (ch === "/" && next === "/") {
      while (i < src.length && src[i] !== "\n") blank(i++);
      continue;
    }

    // Nested block comment
    if (ch === "/" && next === "*") {
      let depth = 1;
      blank(i++);
      blank(i++);
      while (i < src.length && depth > 0) {
        if (src[i] === "/" && src[i + 1] === "*") {
          depth++;
          blank(i++);
          blank(i++);
        } else if (src[i] === "*" && src[i + 1] === "/") {
          depth--;
          blank(i++);
          blank(i++);
        } else {
          blank(i++);
        }
      }
      continue;
    }

    // Raw string / raw byte string: r"...", r#"..."#, br#"..."#, c"...", cr#"..."#
    if ((ch === "r" || ch === "b" || ch === "c") && (i === 0 || !/[A-Za-z0-9_]/.test(src[i - 1]))) {
      let k = i;
      if ((ch === "b" || ch === "c") && src[k + 1] === "r") k += 2;
      else if (ch === "r") k += 1;
      else if ((ch === "b" || ch === "c") && src[k + 1] === '"') {
        // Byte/C string literal: b"..." or c"..."
        blank(i++);
        blank(i++);
        while (i < src.length) {
          if (src[i] === "\\") {
            blank(i++);
            if (i < src.length) blank(i++);
            continue;
          }
          if (src[i] === '"') {
            blank(i++);
            break;
          }
          blank(i++);
        }
        continue;
      } else {
        k = -1;
      }

      if (k > i) {
        let hashes = 0;
        while (k < src.length && src[k] === "#") {
          hashes++;
          k++;
        }
        if (src[k] === '"') {
          while (i <= k) blank(i++);
          const endSeq = '"' + "#".repeat(hashes);
          const endIdx = src.indexOf(endSeq, i);
          const stop = endIdx < 0 ? src.length : endIdx + endSeq.length;
          while (i < stop) blank(i++);
          continue;
        }
      }
    }

    // Normal string literal
    if (ch === '"') {
      blank(i++);
      while (i < src.length) {
        if (src[i] === "\\") {
          blank(i++);
          if (i < src.length) blank(i++);
          continue;
        }
        if (src[i] === '"') {
          blank(i++);
          break;
        }
        blank(i++);
      }
      continue;
    }

    // Char literal vs lifetime ('a)
    if (ch === "'") {
      if (src[i + 1] === "\\") {
        // Escaped char literal like '\'', '\n', '\x00', '\u{1234}'
        const endQuote = src.indexOf("'", i + 2);
        if (endQuote > i && endQuote - i <= 12 && !src.slice(i, endQuote).includes("\n")) {
          while (i <= endQuote) blank(i++);
          continue;
        }
      } else if (src[i + 1] && src[i + 1] !== "\n" && src[i + 2] === "'") {
        blank(i++);
        blank(i++);
        blank(i++);
        continue;
      }
    }

    out[i] = ch;
    i++;
  }
  return out.join("");
}

const RUST_NO_WINDOW_RE = /\.creation_flags\s*\([^)]*(?:0x0*800_?0000\b|CREATE_NO_WINDOW\b)[^)]*\)/;

function findEnclosingFnEnd(code, pos) {
  // Walk backward to find the enclosing `fn ... {` block, then forward to its matching `}`.
  let depth = 0;
  let openBrace = -1;
  for (let i = pos; i >= 0; i--) {
    const ch = code[i];
    if (ch === "}") depth++;
    else if (ch === "{") {
      if (depth === 0) {
        const prefix = code.slice(Math.max(0, i - 400), i);
        if (/\bfn\s+[A-Za-z_][A-Za-z0-9_]*[^{;]*$/.test(prefix)) {
          openBrace = i;
          break;
        }
      } else {
        depth--;
      }
    }
  }
  if (openBrace < 0) return Math.min(code.length, pos + 600);
  let d = 0;
  for (let i = openBrace; i < code.length; i++) {
    if (code[i] === "{") d++;
    else if (code[i] === "}") {
      d--;
      if (d === 0) return i;
    }
  }
  return code.length;
}

function findRustStatementBounds(code, pos) {
  // Start of current statement (after previous `;` or `{` at current nesting level).
  let start = 0;
  let paren = 0;
  let brace = 0;
  for (let i = pos - 1; i >= 0; i--) {
    const ch = code[i];
    if (ch === ")") paren++;
    else if (ch === "(") {
      if (paren > 0) paren--;
    } else if (ch === "}") brace++;
    else if (ch === "{") {
      if (brace > 0) brace--;
      else {
        // Keep walking if this `{` is part of `let [mut] x = match ... {`
        const before = code.slice(Math.max(0, i - 160), i);
        if (/\blet\s+(?:mut\s+)?[A-Za-z_][A-Za-z0-9_]*[^;{}]*=\s*(?:match|if)\b/.test(before)) {
          continue;
        }
        start = i + 1;
        break;
      }
    } else if (ch === ";" && paren === 0 && brace === 0) {
      start = i + 1;
      break;
    }
  }

  let end = code.length;
  paren = 0;
  brace = 0;
  for (let i = pos; i < code.length; i++) {
    const ch = code[i];
    if (ch === "(") paren++;
    else if (ch === ")") {
      if (paren > 0) paren--;
    } else if (ch === "{") brace++;
    else if (ch === "}") {
      if (brace > 0) brace--;
      else {
        end = i;
        break;
      }
    } else if (ch === ";" && paren === 0 && brace === 0) {
      end = i + 1;
      break;
    }
  }
  return { start, end };
}

export function scanRustSource(filePath, src, allowedMap = ALLOWED_RUST, matchedAllowed = null) {
  const violations = [];
  const code = stripRust(src);
  const cmdRe = /(?<![A-Za-z0-9_])Command::new\s*\(/g;
  let m;
  while ((m = cmdRe.exec(code)) !== null) {
    const pos = m.index;
    const line = lineAt(src, pos);
    const { start, end } = findRustStatementBounds(code, pos);
    const stmt = code.slice(start, end);

    // 1. Direct method chain: `Command::new(...).creation_flags(0x0800_0000)`
    if (RUST_NO_WINDOW_RE.test(stmt)) continue;

    // 2. Bound variable: `let [mut] <var> = ... Command::new(...) ...;` followed by `<var>....creation_flags(0x0800_0000)` in same fn
    const letMatch = /^\s*let\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\b/.exec(stmt);
    if (letMatch) {
      const varName = letMatch[1];
      const fnEnd = findEnclosingFnEnd(code, pos);
      const restOfFn = code.slice(end, fnEnd);
      const varChainRe = new RegExp(
        `(?<![A-Za-z0-9_])${varName}\\b[^;]*?\\.creation_flags\\s*\\([^)]*(?:0x0*800_?0000\\b|CREATE_NO_WINDOW\\b)[^)]*\\)`,
      );
      if (varChainRe.test(restOfFn)) continue;
    }

    const key = `${filePath}:${line}`;
    if (allowedMap && Object.prototype.hasOwnProperty.call(allowedMap, key)) {
      if (matchedAllowed) matchedAllowed.add(key);
      continue;
    }

    violations.push({
      file: filePath,
      line,
      rule: "rust-missing-create-no-window",
      detail: "Rust Command::new(...) missing creation_flags(0x0800_0000) / CREATE_NO_WINDOW (and not in ALLOWED_RUST)",
    });
  }
  return violations;
}

function walkFiles(dir, exts, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (SKIP_DIRS.has(entry.name)) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkFiles(full, exts, out);
    } else if (exts.includes(path.extname(entry.name).toLowerCase())) {
      out.push(full);
    }
  }
  return out;
}

export function checkRepo(repoRoot = REPO, allowedMap = ALLOWED_RUST) {
  const targets = [
    ...walkFiles(path.join(repoRoot, "scripts"), [".mjs", ".js", ".ps1"]),
    ...walkFiles(path.join(repoRoot, "relay"), [".js", ".mjs"]),
    ...walkFiles(path.join(repoRoot, "qa"), [".mjs", ".js", ".ps1"]),
    ...walkFiles(path.join(repoRoot, "src"), [".rs"]),
    ...walkFiles(path.join(repoRoot, "src-tauri", "src"), [".rs"]),
  ].sort();

  const violations = [];
  const matchedAllowed = new Set();
  const counts = { js: 0, ps1: 0, rs: 0 };

  for (const full of targets) {
    const rel = path.relative(repoRoot, full).replace(/\\/g, "/");
    const ext = path.extname(full).toLowerCase();
    const src = fs.readFileSync(full, "utf8");
    if (ext === ".mjs" || ext === ".js") {
      counts.js++;
      violations.push(...scanJsSource(rel, src));
    } else if (ext === ".ps1") {
      counts.ps1++;
      violations.push(...scanPs1Source(rel, src));
    } else if (ext === ".rs") {
      counts.rs++;
      violations.push(...scanRustSource(rel, src, allowedMap, matchedAllowed));
    }
  }

  for (const key of Object.keys(allowedMap)) {
    if (!matchedAllowed.has(key)) {
      violations.push({
        file: key.split(":")[0],
        line: Number(key.split(":")[1]) || 0,
        rule: "stale-rust-allowlist",
        detail: `ALLOWED_RUST entry "${key}" did not match any unguarded Command::new — update or remove it`,
      });
    }
  }

  return { targets, counts, violations, matchedAllowed };
}

export function runProve(repoRoot = REPO) {
  let failed = 0;
  const check = (ok, label, extra = "") => {
    console.log(ok ? "ok  " : "FAIL", label + (ok || !extra ? "" : ` (${extra})`));
    if (!ok) failed++;
  };

  // Construct negative PowerShell Start-Process snippets dynamically so scanning this file
  // itself never flags its own negative self-test fixtures.
  const SP = ["Start", "-Process"].join("");

  // 1. Bad Node snippets MUST fail
  const badNodeCases = [
    ["bare spawn missing windowsHide", 'spawn("ffmpeg", ["-version"]);', "node-missing-windows-hide"],
    ["spawnSync missing windowsHide", 'spawnSync("git", ["status"], { stdio: "ignore" });', "node-missing-windows-hide"],
    ["execFile missing windowsHide", 'execFile("taskkill.exe", ["/PID", "1"], { timeout: 1000 }, cb);', "node-missing-windows-hide"],
    ["execFileSync missing windowsHide", 'execFileSync("wslpath", ["-w", "."]);', "node-missing-windows-hide"],
    ["execSync missing windowsHide", 'execSync("dir");', "node-missing-windows-hide"],
    ["cp.spawn missing windowsHide", 'cp.spawn("yt-dlp", ["--version"], { stdio: "pipe" });', "node-missing-windows-hide"],
    ["nested-call windowsHide spoofing caught", 'spawn("outer", [execFileSync("inner", [], { windowsHide: true })]);', "node-missing-windows-hide"],
    ["string-literal windowsHide spoofing caught", 'spawn("outer", ["windowsHide: true"]);', "node-missing-windows-hide"],
    ["comment windowsHide spoofing caught", 'spawn("outer", [] /* windowsHide: true */);', "node-missing-windows-hide"],
    ["template interpolation execFileSync missing windowsHide", 'const s = `a ${execFileSync("wslpath", ["-w", x])} b`;', "node-missing-windows-hide"],
    ["powershell.exe missing -WindowStyle Hidden", 'execFile("powershell.exe", ["-NoProfile", "-Command", "1"], { windowsHide: true });', "node-powershell-missing-hidden"],
    ["embedded PowerShell Start-Process missing -WindowStyle Hidden", `const ps = \`${SP} -FilePath calc.exe -PassThru\`;`, "ps-start-process-missing-hidden"],
  ];

  for (const [name, snippet, expectedRule] of badNodeCases) {
    const got = scanJsSource("<prove-js>", snippet);
    check(got.some((v) => v.rule === expectedRule), `bad JS fails: ${name}`, JSON.stringify(got));
  }

  // Bad .ps1 snippet MUST fail
  {
    const got = scanPs1Source("<prove-ps1>", `${SP} -FilePath "noobify.exe" -PassThru\n`);
    check(got.some((v) => v.rule === "ps-start-process-missing-hidden"), "bad PS1 fails: Start-Process missing -WindowStyle Hidden", JSON.stringify(got));
  }

  // 2. Good Node snippets MUST pass with 0 violations (including comments, strings, regexes, .exec)
  const goodNode = `
    // spawn("not-real") and ${SP} -FilePath calc.exe
    /* execFileSync("also-comment") */
    const msg = "spawn('in-string') execSync('in-string')";
    const re1 = /spawn\\(|execFileSync|${SP}/;
    const m = /^foo(\\d+)$/.exec("foo1");
    const m2 = re1.exec(msg);
    const a = spawn("ffmpeg", ["-version"], { windowsHide: true, stdio: "ignore" });
    const b = spawnSync("git", ["status"], { stdio: "pipe", windowsHide: true });
    const c = execFile("powershell.exe", ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", "1"], { windowsHide: true });
    const d = execFileSync("wslpath", ["-w", "."], { windowsHide: true });
    const ps = \`${SP} -FilePath \${q(exe)} -WindowStyle Hidden -PassThru\`;
  `;
  {
    const got = scanJsSource("<prove-good-js>", goodNode);
    check(got.length === 0, "good JS passes (ignores comments, strings, regexes, .exec)", JSON.stringify(got));
  }

  // Good .ps1 snippet MUST pass
  {
    const goodPs1 = `# ${SP} -FilePath ignored.exe\n${SP} -FilePath "noobify.exe" -WindowStyle Hidden -PassThru\n`;
    const got = scanPs1Source("<prove-good-ps1>", goodPs1);
    check(got.length === 0, "good PS1 passes (ignores comments, accepts -WindowStyle Hidden)", JSON.stringify(got));
  }

  // 3. Bad Rust snippets MUST fail
  const badRustCases = [
    ["chained Command::new missing creation_flags", 'fn f() { Command::new("yt-dlp").arg("--version").output(); }'],
    ["bound Command::new missing creation_flags", 'fn f() { let mut cmd = std::process::Command::new("ffmpeg"); let _ = cmd.spawn(); }'],
    ["wrong creation_flags(0)", 'fn f() { let mut c = Command::new("cmd"); c.creation_flags(0); }'],
    ["second unbound Command::new not masked by first", 'fn f() { let mut c = Command::new("ok"); c.creation_flags(0x0800_0000); let _ = Command::new("bad").spawn(); }'],
  ];
  for (const [name, snippet] of badRustCases) {
    const got = scanRustSource("<prove-rs>", snippet, {});
    check(got.some((v) => v.rule === "rust-missing-create-no-window"), `bad Rust fails: ${name}`, JSON.stringify(got));
  }

  // 4. Good Rust snippets MUST pass
  const goodRust = `
    // Command::new("comment")
    /* nested /* Command::new("nested-comment") */ still comment */
    fn f<'a>(s: &'a str) -> Command {
      let _ = "Command::new(\\"in-string\\")";
      let _ = r#"Command::new("in-raw-string")"#;
      let _ch = '"';
      let mut c = match Some(s) {
        Some(exe) => Command::new(exe),
        None => Command::new("yt-dlp"),
      };
      c.creation_flags(0x0800_0000);
      let _ = Command::new("ffmpeg").arg("-version").creation_flags(CREATE_NO_WINDOW).status();
      c
    }
  `;
  {
    const got = scanRustSource("<prove-good-rs>", goodRust, {});
    check(got.length === 0, "good Rust passes (ignores comments/strings/raw-strings/lifetimes, accepts 0x0800_0000 & CREATE_NO_WINDOW)", JSON.stringify(got));
  }

  // 5. Real-file in-memory mutation probes (proving live repo flags are genuinely enforced)
  {
    const bench = fs.readFileSync(path.join(repoRoot, "scripts", "bench-ram.mjs"), "utf8");
    const mutated = bench.replace("windowsHide: true", "/* cut */");
    const got = scanJsSource("scripts/bench-ram.mjs", mutated);
    check(got.some((v) => v.rule === "node-missing-windows-hide"), "in-memory mutation: cutting windowsHide in scripts/bench-ram.mjs fails", JSON.stringify(got));
  }
  {
    const e2e = fs.readFileSync(path.join(repoRoot, "scripts", "features-e2e.mjs"), "utf8");
    const mutated = e2e.replace("-WindowStyle Hidden -PassThru", "-PassThru");
    const got = scanJsSource("scripts/features-e2e.mjs", mutated);
    check(got.some((v) => v.rule === "ps-start-process-missing-hidden"), "in-memory mutation: cutting -WindowStyle Hidden from Start-Process in scripts/features-e2e.mjs fails", JSON.stringify(got));
  }
  {
    const chaos = fs.readFileSync(path.join(repoRoot, "qa", "chaos-noobify.mjs"), "utf8");
    const mutated = chaos.replace('{ stdio: "ignore", windowsHide: true }', '{ stdio: "ignore" }');
    const got = scanJsSource("qa/chaos-noobify.mjs", mutated);
    check(got.some((v) => v.rule === "node-missing-windows-hide"), "in-memory mutation: cutting windowsHide from taskkill in qa/chaos-noobify.mjs fails", JSON.stringify(got));
  }
  {
    const yt = fs.readFileSync(path.join(repoRoot, "src", "youtube.rs"), "utf8");
    const mutated = yt.replace("c.creation_flags(0x0800_0000);", "// cut");
    const got = scanRustSource("src/youtube.rs", mutated, ALLOWED_RUST);
    check(got.length >= 2 && got.every((v) => v.rule === "rust-missing-create-no-window"), "in-memory mutation: cutting creation_flags(0x0800_0000) in src/youtube.rs fails", JSON.stringify(got));
  }
  {
    const procs = fs.readFileSync(path.join(repoRoot, "src", "procs.rs"), "utf8");
    const mutated = procs.replace(".creation_flags(0x0800_0000)", "");
    const got = scanRustSource("src/procs.rs", mutated, ALLOWED_RUST);
    check(got.some((v) => v.rule === "rust-missing-create-no-window"), "in-memory mutation: cutting creation_flags(0x0800_0000) in src/procs.rs fails", JSON.stringify(got));
  }

  return failed;
}

if (process.argv[1] && path.resolve(fileURLToPath(import.meta.url)) === path.resolve(process.argv[1])) {
  const args = process.argv.slice(2);
  if (args.includes("--prove")) {
    const failed = runProve(REPO);
    if (failed > 0) {
      console.error(`check-no-popup --prove: ${failed} check(s) failed`);
      process.exit(1);
    }
    process.exit(0);
  }

  const { counts, violations, matchedAllowed } = checkRepo(REPO, ALLOWED_RUST);
  if (violations.length > 0) {
    for (const v of violations) {
      console.error(`FAIL ${v.file}:${v.line} [${v.rule}] ${v.detail}`);
    }
    process.exit(1);
  }

  console.log(`ok   scanned ${counts.js} JS/MJS, ${counts.ps1} PS1, ${counts.rs} Rust files: 0 unguarded spawns`);
  console.log(`ok   verified ${matchedAllowed.size}/${Object.keys(ALLOWED_RUST).length} ALLOWED_RUST entries exact (0 stale)`);
  process.exit(0);
}
