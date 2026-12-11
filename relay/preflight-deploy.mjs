#!/usr/bin/env node
// Pre-deploy check for relay/wrangler.toml (D1).
// Refuses to pass while the SYNC KV namespace id (or any active KV namespace id)
// is still the all-zero placeholder.
//   node relay/preflight-deploy.mjs [path/to/wrangler.toml]

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";

export function checkWranglerToml(tomlText) {
  const lines = String(tomlText).replace(/\r\n/g, "\n").split("\n");
  const errors = [];
  let inKv = false;
  let current = null;
  const finish = () => {
    if (!current) return;
    const binding = current.binding || "(unnamed)";
    const id = current.id || "";
    if (!id || /^0+$/.test(id)) {
      errors.push(`KV namespace "${binding}" has placeholder or missing id "${id}"`);
    }
    current = null;
  };

  for (const raw of lines) {
    const line = raw.replace(/#.*$/, "").trim();
    if (!line) continue;
    if (line.startsWith("[")) {
      finish();
      inKv = line === "[[kv_namespaces]]";
      if (inKv) current = { binding: "", id: "" };
      continue;
    }
    if (!inKv || !current) continue;
    const m = /^([A-Za-z0-9_]+)\s*=\s*"([^"]*)"/.exec(line);
    if (!m) continue;
    if (m[1] === "binding") current.binding = m[2];
    if (m[1] === "id") current.id = m[2];
  }
  finish();
  return { ok: errors.length === 0, errors };
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const target = process.argv[2] ? resolve(process.argv[2]) : fileURLToPath(new URL("./wrangler.toml", import.meta.url));
  const text = readFileSync(target, "utf8");
  const res = checkWranglerToml(text);
  if (!res.ok) {
    for (const err of res.errors) console.error(`PREFLIGHT FAIL: ${err}`);
    process.exit(1);
  }
  console.log(`PREFLIGHT OK: ${target}`);
}
