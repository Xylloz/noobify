// Unit and non-browser integration checks for Two Doors web pages and staging switch:
//   nice -n 10 node site/test-live-unit.mjs
// Covers:
// - loopback-only --staging-relay parser and CLI arg parsing (including hostile values);
// - client ?relay= validator in staging vs inert mode (including hostile/encoded values);
// - URL/text sanitization and zero innerHTML usage in site/public/js/live/;
// - sync clock and drift detection; proof of work, search helpers, typing signals and the Escape-twice key;
// - serve.mjs inert mode (no meta, untouched _headers CSP) vs staging mode (injected meta + widened CSP on /live/* only);
// - staging.mjs CORS/Origin acceptance on 127.0.0.1 and 127.0.0.2 for http://localhost:8790 (SSH tunnel form).

import { readFileSync, readdirSync } from "node:fs";
import http from "node:http";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import path from "node:path";
import { serve, parseLoopbackRelayUrl, parseServeArgs, isLocalLoopbackFetchUrl } from "./tools/serve.mjs";
import { validateLoopbackRelay, resolveStagingConfig, liveHref, wsBaseFromRelay, LIVE_LAUNCHED, PRODUCTION_RELAY } from "./public/js/live/config.js";
import { safeArtUrl, safeYtThumbUrl, safeSoundCloudUrl, parseTrackInput, parseDurationInput, modeLabel, friendlyError, safeInviteUrl, safeHandoffUri } from "./public/js/live/safe.js";
import { targetPositionSec, computeDriftSec, needsResync } from "./public/js/live/sync.js";
import { applyRosterUpdate, relayFetch, getClockOffsetMs, resetClockOffsetMs, updateClockOffsetFromDateHeader } from "./public/js/live/relay.js";
import { sha256Short, leadingZeroBits, workText, workBits, solveWork } from "./public/js/live/pow.js";
import { asLink, normalize, searchBundled, mergeRows, rowFromServer, dedupeKey } from "./public/js/live/omnibox.js";
import { createSignalSender, createSignalBoard } from "./public/js/live/typing.js";
import { createNextKey, NEXT_WINDOW_MS } from "./public/js/live/nextkey.js";
import { createHash } from "node:crypto";
import { createRoomGuard, createAnnouncementThrottler } from "./public/js/live/guard.js";
import { THEMES, tokens as brandTokens, contrast as wcagContrast, luminance as wcagLuminance } from "../relay/src/brand.js";

let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    console.error("FAIL", what);
  }
};

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");

// ---- 1. Loopback relay validation (serve.mjs + config.js) -------------------------------
const GOOD_RELAYS = [
  "http://127.0.0.1:8787",
  "http://127.0.0.2:8787",
  "http://127.0.0.2:8788",
  "http://127.0.0.1:1",
  "http://127.0.0.254:65535",
];
const HOSTILE_RELAYS = [
  "",
  "http://127.0.0.1.evil.com:8787",
  "http://127.0.0.1:8787@evil.com",
  "http://user:pass@127.0.0.1:8787",
  "http://user@127.0.0.1:8787",
  "https://127.0.0.1:8787",
  "ws://127.0.0.1:8787",
  "javascript:alert(1)",
  "http://localhost:8787",
  "http://[::1]:8787",
  "http://192.168.1.1:8787",
  "http://10.0.0.1:8787",
  "http://127.0.1.1:8787",
  "http://127.0.0.0:8787",
  "http://127.0.0.255:8787",
  "http://127.0.0.1",
  "http://127.0.0.1:0",
  "http://127.0.0.1:08787",
  "http://127.0.0.1:65536",
  "http://127.0.0.1:8787/",
  "http://127.0.0.1:8787/api",
  "http://127.0.0.1:8787?x=1",
  "http://127.0.0.1:8787#x",
  "http://%31%32%37.0.0.1:8787",
  "http://127.0.0.1%2e.evil.com:8787",
  "http://127.0.0.1\\@evil.com:8787",
  "http://2130706433:8787",
  "http://0x7f000001:8787",
];

for (const g of GOOD_RELAYS) {
  check(parseLoopbackRelayUrl(g) === g && validateLoopbackRelay(g) === g, `accepts valid loopback relay ${g}`);
}
for (const bad of HOSTILE_RELAYS) {
  check(parseLoopbackRelayUrl(bad) === null && validateLoopbackRelay(bad) === null, `rejects hostile relay ${JSON.stringify(bad)}`);
}

// CLI args parser in serve.mjs
{
  const ok = parseServeArgs(["8790", "--staging-relay", "http://127.0.0.1:8787"]);
  check(ok.port === 8790 && ok.stagingRelay === "http://127.0.0.1:8787", "parseServeArgs accepts --staging-relay loopback");
  let threw = false;
  try {
    parseServeArgs(["8790", "--staging-relay", "https://evil.example"]);
  } catch {
    threw = true;
  }
  check(threw, "parseServeArgs refuses non-loopback --staging-relay");

  // A7: Anchored loopback fetch URL check in serve.mjs
  check(isLocalLoopbackFetchUrl("http://localhost:8790/live/"), "isLocalLoopbackFetchUrl accepts http://localhost:8790/live/");
  check(isLocalLoopbackFetchUrl("http://127.0.0.1:8787/api/radio"), "isLocalLoopbackFetchUrl accepts http://127.0.0.1:8787/api/radio");
  check(isLocalLoopbackFetchUrl("http://127.0.0.2:8787/api/rooms"), "isLocalLoopbackFetchUrl accepts http://127.0.0.2:8787/api/rooms");
  for (const hostile of [
    "http://127.0.0.1.evil.com/api",
    "http://127.0.0.1:8787@evil.com/api",
    "http://localhost:8790.evil.com/api",
    "http://user:pass@localhost:8790/api",
    "https://127.0.0.1:8787/api",
    "http://127.0.0.1:0/api",
    "http://127.0.0.0:8787/api",
  ]) {
    check(!isLocalLoopbackFetchUrl(hostile), `isLocalLoopbackFetchUrl rejects ${hostile}`);
  }
}

// ---- 2. Staging switch & ?relay= gating -------------------------------------------------
{
  const inert = resolveStagingConfig({ metaContent: "", search: "?relay=http://127.0.0.2:8787" });
  check(!inert.staging && inert.relay === null && inert.wsBase === null, "without staging meta, page is inert and ?relay= does nothing");

  const hostileMeta = resolveStagingConfig({ metaContent: "https://evil.example", search: "?relay=http://127.0.0.1:8787" });
  check(!hostileMeta.staging && hostileMeta.relay === null, "non-loopback meta value stays inert");

  const stagingDefault = resolveStagingConfig({ metaContent: "http://127.0.0.1:8787", search: "" });
  check(stagingDefault.staging && stagingDefault.relay === "http://127.0.0.1:8787" && stagingDefault.wsBase === "ws://127.0.0.1:8787" && !stagingDefault.overrideUsed, "staging mode uses default relay when ?relay= absent");

  const stagingSecond = resolveStagingConfig({ metaContent: "http://127.0.0.1:8787", search: "?relay=http://127.0.0.2:8787" });
  check(stagingSecond.staging && stagingSecond.relay === "http://127.0.0.2:8787" && stagingSecond.wsBase === "ws://127.0.0.2:8787" && stagingSecond.overrideUsed && !stagingSecond.overrideRejected, "staging mode accepts ?relay=http://127.0.0.2:8787");
  check(liveHref("/live/duet", stagingSecond) === "/live/duet?relay=http%3A%2F%2F127.0.0.2%3A8787", "liveHref preserves valid staging ?relay= override");

  const encodedHost = resolveStagingConfig({ metaContent: "http://127.0.0.1:8787", search: "?relay=http%3A%2F%2F%31%32%37.0.0.2:8787" });
  check(encodedHost.staging && encodedHost.relay === "http://127.0.0.1:8787" && encodedHost.overrideRejected, "staging mode rejects percent-encoded host in ?relay=");

  for (const bad of HOSTILE_RELAYS.filter(Boolean)) {
    const res = resolveStagingConfig({ metaContent: "http://127.0.0.1:8787", search: `?relay=${encodeURIComponent(bad)}` });
    check(res.staging && res.relay === "http://127.0.0.1:8787" && res.overrideRejected && !res.overrideUsed, `staging ?relay= rejects hostile value ${JSON.stringify(bad)}`);
  }
}

// ---- 3. Safe URL validators & zero innerHTML in live JS ---------------------------------
{
  check(safeArtUrl("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg") !== null, "safeArtUrl accepts i.ytimg.com");
  check(safeArtUrl("http://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg") === null, "safeArtUrl rejects http");
  check(safeArtUrl("https://evil.example/a.jpg") === null, "safeArtUrl rejects unknown host");
  check(safeArtUrl("https://user:pass@i.ytimg.com/a.jpg") === null, "safeArtUrl rejects credentials");
  check(safeArtUrl("javascript:alert(1)") === null, "safeArtUrl rejects javascript:");

  check(safeSoundCloudUrl("https://soundcloud.com/artist-1/track-2") === "https://soundcloud.com/artist-1/track-2", "safeSoundCloudUrl accepts valid track URL");
  check(safeSoundCloudUrl("https://evil.example/a/b") === null, "safeSoundCloudUrl rejects other host");
  check(safeSoundCloudUrl("http://soundcloud.com/a/b") === null, "safeSoundCloudUrl rejects http");

  check(parseTrackInput("https://www.youtube.com/watch?v=NQ-mm1H7uJw")?.yt_id === "NQ-mm1H7uJw", "parseTrackInput parses youtube watch URL");
  check(parseTrackInput("https://youtu.be/em0MknB6wFo")?.yt_id === "em0MknB6wFo", "parseTrackInput parses youtu.be URL");
  check(parseTrackInput("youtube:4qQyUi4zfDs")?.yt_id === "4qQyUi4zfDs", "parseTrackInput parses youtube:<id>");
  check(parseTrackInput("javascript:alert(1)") === null, "parseTrackInput rejects javascript:");
  check(parseTrackInput("https://evil.example/watch?v=dQw4w9WgXcQ") === null, "parseTrackInput rejects non-YouTube host");

  check(safeInviteUrl("pub_AbCdEfGh12345678", "http://localhost:8790") === "http://localhost:8790/live/rooms?door=pub_AbCdEfGh12345678", "safeInviteUrl builds clean door link");
  check(safeInviteUrl("<script>alert(1)</script>", "http://localhost:8790") === null, "safeInviteUrl rejects hostile door");
  check(safeHandoffUri("a".repeat(60)) === `noobify://live?x=${"a".repeat(60)}`, "safeHandoffUri accepts valid code");
  check(safeHandoffUri("javascript:alert(1)") === null, "safeHandoffUri rejects invalid code");

  check(safeYtThumbUrl("NQ-mm1H7uJw") === "https://i.ytimg.com/vi/NQ-mm1H7uJw/hqdefault.jpg", "safeYtThumbUrl builds safe thumbnail URL");
  check(safeYtThumbUrl("../evil") === null && safeYtThumbUrl("short") === null, "safeYtThumbUrl rejects invalid IDs");

  check(parseDurationInput("3:45") === 225, "parseDurationInput parses m:ss");
  check(parseDurationInput("1:00") === 60, "parseDurationInput parses 1:00");
  check(parseDurationInput("180") === 180, "parseDurationInput parses plain seconds");
  check(parseDurationInput("0:05") === null && parseDurationInput("10:01") === null && parseDurationInput("3:65") === null && parseDurationInput("abc") === null, "parseDurationInput rejects out-of-range and invalid formats");

  check(modeLabel("host-dj") === "Host picks" && modeLabel("round-robin") === "Taking turns" && modeLabel("open") === "Anyone can add", "modeLabel uses plain listener wording");

  const sampleCodes = ["blocked_chat", "blocked_name", "blocked_text", "network_error", "origin_not_allowed", "host_dj_only", "room_full", "unknown_internal_code"];
  const jargonHits = sampleCodes.filter((c) => /staging\.mjs|--origin|Relay error|Host DJ|Round-robin|127\.0\.0\./i.test(friendlyError(c)));
  check(jargonHits.length === 0, `friendlyError contains zero developer jargon or server addresses (${jargonHits.join(", ")})`);

  const jsDir = path.join(HERE, "public", "js", "live");
  const jsFiles = readdirSync(jsDir).filter((f) => f.endsWith(".js"));
  const innerHtmlHits = jsFiles.filter((f) => /\binnerHTML\b|\bouterHTML\b|insertAdjacentHTML|document\.write/.test(readFileSync(path.join(jsDir, f), "utf8")));
  check(jsFiles.length >= 8 && innerHtmlHits.length === 0, `zero innerHTML/outerHTML/insertAdjacentHTML across ${jsFiles.length} live JS modules${innerHtmlHits.length ? ": " + innerHtmlHits.join(", ") : ""}`);
}

// ---- 4. Sync math, and roster deltas ----------------------------
{
  const nowState = { track: { name: "Test", yt_id: "NQ-mm1H7uJw", duration_ms: 105_000 }, start: 100_000, playing: true };
  check(targetPositionSec(nowState, 130_000, 0) === 30, "targetPositionSec computes 30s elapsed");
  check(targetPositionSec(nowState, 250_000, 0) === 105, "targetPositionSec clamps at track duration");
  check(computeDriftSec(33.5, nowState, 130_000, 0) === 3.5, "computeDriftSec computes +3.5s drift");
  check(needsResync(33.5, nowState, 130_000, 0) === true, "needsResync triggers above 2s threshold");
  check(needsResync(31.2, nowState, 130_000, 0) === false, "needsResync stays quiet within 2s threshold");

  const rState = { seq: 0, members: [] };
  applyRosterUpdate(rState, { seq: 1, full: true, members: [{ id: "a", name: "A", role: "host" }] });
  const okDelta = applyRosterUpdate(rState, { seq: 2, prev: 1, delta: { add: [{ id: "b", name: "B", role: "listener" }] } });
  const gapDelta = applyRosterUpdate(rState, { seq: 5, prev: 4, delta: { remove: ["b"] } });
  check(!okDelta.gap && rState.members.length === 2 && gapDelta.gap, "applyRosterUpdate handles full, delta, and seq gap detection");

  // B2: createRoomGuard busy + generation helper
  {
    const g = createRoomGuard();
    const btn = { disabled: false, isConnected: true };
    let resolveSlow;
    const p1 = g.runExclusive(
      async (gen) => {
        await new Promise((r) => (resolveSlow = r));
        return gen;
      },
      { disable: [btn] },
    );
    check(g.isBusy === true && btn.disabled === true, "createRoomGuard: marks busy and disables button while running");
    const p2 = await g.runExclusive(async () => "second");
    check(p2.skipped === true, "createRoomGuard: skips concurrent double-click call");
    resolveSlow();
    const r1 = await p1;
    check(!r1.skipped && !r1.stale && g.isBusy === false && btn.disabled === false, "createRoomGuard: clears busy and restores button on completion");

    // Invalidation mid-flight via next()
    let resolveLate;
    const pLate = g.runExclusive(async (gen) => {
      await new Promise((r) => (resolveLate = r));
      return g.isCurrent(gen);
    });
    const newGen = g.next();
    check(g.isBusy === false && g.isCurrent(newGen), "createRoomGuard: next() clears busy and advances generation");
    resolveLate();
    const rLate = await pLate;
    check(rLate.stale === true && rLate.value === false, "createRoomGuard: late await detects stale generation");
  }

  // A8: createAnnouncementThrottler coalesces reaction bursts
  {
    let clock = 10_000;
    const emitted = [];
    let pendingCb = null;
    let pendingDelay = 0;
    let cleared = 0;
    const th = createAnnouncementThrottler({
      intervalMs: 4000,
      onAnnounce: (txt) => emitted.push({ at: clock, txt }),
      now: () => clock,
      setTimer: (cb, ms) => {
        pendingCb = cb;
        pendingDelay = ms;
        return 1;
      },
      clearTimer: () => {
        pendingCb = null;
        cleared += 1;
      },
    });
    th.push("Room reacted: fire +1");
    clock += 500;
    th.push("Room reacted: heart +1");
    clock += 500;
    th.push("Room reacted: vibe +2");
    check(emitted.length === 1 && pendingDelay === 3500, "createAnnouncementThrottler: emits first immediately and schedules trailing burst");
    clock += 3500;
    pendingCb();
    check(emitted.length === 2 && emitted[1].txt.includes("vibe +2"), "createAnnouncementThrottler: coalesces rapid burst into one trailing announcement");
    clock += 200;
    th.push("Room reacted: clap +1");
    th.destroy();
    check(cleared === 1 && pendingCb === null, "createAnnouncementThrottler: destroy cancels pending announcement");
  }

  // A3: Date header clock offset helper
  {
    resetClockOffsetMs();
    const baseMs = Date.UTC(2026, 11, 13, 12, 0, 0);
    updateClockOffsetFromDateHeader(new Date(baseMs + 800).toUTCString(), baseMs);
    check(getClockOffsetMs() === 0, "updateClockOffsetFromDateHeader ignores sub-1.5s rounding jitter");
    updateClockOffsetFromDateHeader(new Date(baseMs + 8000).toUTCString(), baseMs);
    check(getClockOffsetMs() === 8000, "updateClockOffsetFromDateHeader tracks >1.5s server skew");
    check(targetPositionSec(nowState, 130_000, getClockOffsetMs()) === 38, "targetPositionSec applies server clock offset");
    resetClockOffsetMs();
  }

  // A1: relayFetch uses redirect: "error" and rejects 302 redirects
  {
    const redirSrv = http.createServer((_req, res) => {
      res.writeHead(302, { Location: "http://127.0.0.1:1/elsewhere" });
      res.end();
    });
    await new Promise((r) => redirSrv.listen(0, "127.0.0.1", r));
    try {
      const origin = `http://127.0.0.1:${redirSrv.address().port}`;
      const r = await relayFetch(origin, "/api/radio");
      check(!r.ok && r.status === 0 && r.data?.error === "network_error", "relayFetch refuses HTTP redirects (redirect: error)");
    } finally {
      redirSrv.close();
    }
  }

  // A10: player.js gates window.__noobifyPlayerState strictly on previewMode
  {
    const playerSrc = readFileSync(path.join(HERE, "public", "js", "live", "player.js"), "utf8");
    check(
      playerSrc.includes("if (this.previewMode && typeof window !== \"undefined\")") &&
      playerSrc.includes("this.destroyed = true;"),
      "player.js gates test state hook on previewMode and guards destroy()",
    );
  }
}

// ---- 4b. Proof of work, search helpers, typing signals, Escape twice -----------------------
{
  const hex = (w) => w.map((x) => (x >>> 0).toString(16).padStart(8, "0")).join("");
  for (const t of ["", "abc", "salt:match_enqueue:7f", "x".repeat(55)]) {
    check(hex(sha256Short(new TextEncoder().encode(t))) === createHash("sha256").update(t).digest("hex"), `pow: sha256 of "${t.slice(0, 12)}" matches the platform's`);
  }
  check(leadingZeroBits([0, 0x00ffffff]) === 40 && leadingZeroBits([0x80000000]) === 0 && leadingZeroBits([0, 0, 0, 0, 0, 0, 0, 0]) === 256, "pow: leading zero bits counted across words");
  check(workText("s", "rooms_create", "n1") === "s:rooms_create:n1", "pow: the hashed text is <salt>:<action>:<nonce>");
  const sol = await solveWork({ salt: "abcDEF123", action: "match_enqueue", bits: 12 });
  check(sol !== null && workBits("abcDEF123", "match_enqueue", typeof sol === "object" ? sol.nonce : sol) >= 12, "pow: solveWork finds a nonce with the asked zero bits");
  check((await solveWork({ salt: "bad salt!", action: "match_enqueue", bits: 8 })) === null, "pow: a salt with odd characters is refused");
  check((await solveWork({ salt: "ok", action: "match_enqueue", bits: 40 })) === null, "pow: an absurd difficulty is refused, not ground at");

  check(asLink("Nightvision") === null && asLink("dQw4w9WgXcQ")?.yt_id === "dQw4w9WgXcQ" && asLink("https://youtu.be/dQw4w9WgXcQ")?.yt_id === "dQw4w9WgXcQ", "omnibox: an eleven-letter song name is searched, not read as a video id");
  check(normalize("  Beyoncé — Halo!! ") === "beyonce halo", "omnibox: normalize drops accents, marks and extra spaces");
  const mk = (title, artist, ytId = "") => ({ nt: normalize(title), na: normalize(artist), row: { id: `catalog:${title}`, title, artist, ytId, key: dedupeKey(title, artist) } });
  const items = [mk("Night Drive", "Someone"), mk("Nightvision", "Daft Punk", "NQ-mm1H7uJw"), mk("Midnight City", "M83")];
  const hit = searchBundled(items, "night");
  check(hit.length === 3 && hit[0].title !== "Midnight City", "omnibox: titles that start with the words come before ones that only hold them");
  check(searchBundled(items, "daft night").map((r) => r.title).join() === "Nightvision", "omnibox: every word must match, in title or artist");
  check(searchBundled(items, "   ").length === 0, "omnibox: an empty query finds nothing");
  const shown = [{ key: "a|x", id: "1", art: "" }, { key: "b|y", id: "2", art: "" }];
  const merged = mergeRows(shown, [{ key: "c|z", id: "3" }, { key: "a|x", id: "9", art: "u", album: "Al" }]);
  check(merged.map((r) => r.id).join() === "1,2,3" && merged[0].art === "u", "omnibox: rows already shown never move; the server's new ones go below");
  check(mergeRows(shown, Array.from({ length: 30 }, (_, i) => ({ key: `k${i}|q`, id: `n${i}` }))).length === 12, "omnibox: at most twelve rows");
  check(rowFromServer({ id: "x", title: "T" }) === null && rowFromServer({ id: "catalog:1", title: "" }) === null, "omnibox: items that are not songs are dropped");
  check(rowFromServer({ id: "catalog:1", title: "T", artist: "A", ytId: "bad id" }).ytId === "", "omnibox: a malformed video id is not kept");

  // typing: on at most every few seconds, off when it stops
  {
    let t = 0;
    const timers = [];
    const sent = [];
    const s = createSignalSender((on) => sent.push(on), { now: () => t, setTimer: (fn, ms) => timers.push({ fn, ms }) - 1, clearTimer: () => {} });
    s.poke(); s.poke(); s.poke();
    check(sent.join() === "true", "typing: a burst of keys sends 'on' once");
    t = 3500; s.poke();
    check(sent.join() === "true,true", "typing: it is refreshed after the refresh time");
    s.stop();
    check(sent.join() === "true,true,false" && !s.on, "typing: stop sends 'off'");
    s.stop();
    check(sent.length === 3, "typing: stopping twice sends nothing more");
    s.poke(); s.stop({ quiet: true });
    check(sent.join() === "true,true,false,true" && !s.on, "typing: a quiet stop (after a sent message) spends no 'off' frame");
  }
  {
    let t = 0;
    const shownSets = [];
    let pending = null;
    const b = createSignalBoard((set) => shownSets.push([...set].join()), { now: () => t, setTimer: (fn) => (pending = fn), clearTimer: () => {} });
    b.set("u1", true);
    check(shownSets.at(-1) === "u1", "typing: a marked member is shown");
    t = 7000; pending?.();
    check(shownSets.at(-1) === "", "typing: and goes when no signal comes for the time to live");
    b.set("u2", true); b.set("u2", false);
    check(shownSets.at(-1) === "", "typing: an 'off' signal clears at once");
  }

  // Escape twice
  {
    const listeners = [];
    const doc = { addEventListener: (_, f) => listeners.push(f), removeEventListener: () => {}, activeElement: { tagName: "BODY" }, body: { classList: { contains: () => false } }, querySelector: () => null };
    let t = 1000;
    const hints = [];
    let next = 0;
    const k = createNextKey({ onNext: () => next++, hint: (h) => hints.push(h), doc, now: () => t, setTimer: () => 1, clearTimer: () => {} });
    const press = () => listeners[0]({ key: "Escape", repeat: false, defaultPrevented: false });
    press();
    check(next === 0 && /again/i.test(hints.at(-1)), "nextkey: the first Escape only says to press it again");
    t += 500; press();
    check(next === 1, "nextkey: the second Escape within the window goes to the next stranger");
    t += 10 * NEXT_WINDOW_MS; press(); t += NEXT_WINDOW_MS + 100; press();
    check(next === 1, "nextkey: two Escapes too far apart do nothing");
    doc.activeElement = { tagName: "INPUT", type: "text", value: "half a message" };
    t += 100; press(); t += 100; press();
    check(next === 1, "nextkey: never while typing in a box");
    k.destroy();
  }
}

// ---- 5. serve.mjs inert mode vs --staging-relay mode ------------------------------------
{
  const headersRaw = readFileSync(path.join(HERE, "public", "_headers"), "utf8");
  const blocks = Object.fromEntries(headersRaw.split(/\r?\n(?=\S)/).filter((b) => /^\//.test(b)).map((b) => [b.split(/\r?\n/)[0].trim(), b]));
  const cspOf = (b) => (b.match(/^\s*Content-Security-Policy: (.*)$/m) || [])[1] || "";
  const siteCsp = cspOf(blocks["/*"]);
  check(siteCsp.includes("connect-src 'self' https://live.noobify.xyz wss://live.noobify.xyz") && !headersRaw.includes("127.0.0.1") && !/frame-src/.test(siteCsp) && /img-src 'self';/.test(siteCsp), "site/public/_headers stays strictly locked for every page but /live");
  for (const k of ["/live", "/live/*"]) {
    const csp = cspOf(blocks[k] || "");
    check(/^\s*! Content-Security-Policy$/m.test(blocks[k] || "") && csp.includes("frame-src https://www.youtube-nocookie.com;") && csp.includes("connect-src 'self' https://live.noobify.xyz wss://live.noobify.xyz;") && csp.includes("script-src 'self' https://www.youtube.com") && /img-src 'self' https:\/\/i\.ytimg\.com/.test(csp) && !/'unsafe-|127\.0\.0|\*\s*;|http:\/\//.test(csp) && /default-src 'none'/.test(csp), `_headers ${k}: the live pages' policy is ready (live service, nocookie player, cover hosts; no unsafe, no loopback)`);
  }

  const inertSrv = await serve(0);
  try {
    const base = `http://localhost:${inertSrv.address().port}`;
    for (const p of ["/live/", "/live/radio", "/live/rooms", "/live/duet"]) {
      const r = await fetch(`${base}${p}?relay=http://127.0.0.1:8787`);
      const html = await r.text();
      const csp = r.headers.get("content-security-policy") || "";
      check(r.status === 200 && !html.includes("noobify-staging-relay") && html.includes("This track isn't here.") && !csp.includes("127.0.0.1") && /frame-src https:\/\/www\.youtube-nocookie\.com(;|$)/.test(csp), `inert serve.mjs ${p}: no staging meta, no widened CSP, shows 404-style inert screen`);
    }
  } finally {
    inertSrv.close();
  }

  const stageSrv = await serve(0, { stagingRelay: "http://127.0.0.1:8787" });
  try {
    const base = `http://localhost:${stageSrv.address().port}`;
    const rLive = await fetch(`${base}/live/`);
    const htmlLive = await rLive.text();
    const cspLive = rLive.headers.get("content-security-policy") || "";
    check(rLive.status === 200 && htmlLive.includes('<meta name="noobify-staging-relay" content="http://127.0.0.1:8787">') && cspLive.includes("http://127.0.0.1:8787") && cspLive.includes("ws://127.0.0.2:8787") && /frame-src https:\/\/www\.youtube-nocookie\.com(;|$)/.test(cspLive), "staging serve.mjs /live/: injects staging meta and widens CSP in memory");

    const rHome = await fetch(`${base}/`);
    const cspHome = rHome.headers.get("content-security-policy") || "";
    const htmlHome = await rHome.text();
    check(rHome.status === 200 && htmlHome.includes("noobify-staging-relay") && !cspHome.includes("127.0.0.1") && !cspHome.includes("frame-src"), "staging serve.mjs /: the home page gets the staging meta (it opens the live links) but its policy stays locked");
  } finally {
    stageSrv.close();
  }
}

// ---- 6. Prove staging.mjs accepts http://localhost:8790 on BOTH 127.0.0.1 & 127.0.0.2 ---
{
  const stagingScript = path.join(REPO, "relay", "node", "staging.mjs");
  const child = spawn(process.execPath, [stagingScript, "--port", "0", "--chat", "--second-address"], {
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: true,
  });
  let out = "";
  let errOut = "";
  child.stderr.on("data", (d) => (errOut += d));
  try {
    const port = await new Promise((resolve, reject) => {
      const t = setTimeout(() => reject(new Error(`staging start timeout: ${errOut}`)), 15_000);
      child.stdout.on("data", (d) => {
        out += d;
        const m = out.match(/staging relay on http:\/\/127\.0\.0\.1:(\d+)/);
        if (m && /second stranger: http:\/\/127\.0\.0\.2:/.test(out)) {
          clearTimeout(t);
          resolve(Number(m[1]));
        }
      });
      child.once("exit", (code) => {
        clearTimeout(t);
        reject(new Error(`staging exited early (${code}): ${errOut}`));
      });
    });

    const origin = "http://localhost:8790";
    for (const addr of ["127.0.0.1", "127.0.0.2"]) {
      const r1 = await fetch(`http://${addr}:${port}/api/radio`, { headers: { Origin: origin } });
      const d1 = await r1.json();
      check(r1.status === 200 && r1.headers.get("access-control-allow-origin") === origin && d1.stations?.length === 6, `staging.mjs on ${addr} accepts Origin ${origin} on GET /api/radio`);

      const pre = await fetch(`http://${addr}:${port}/api/match/anything/enqueue`, { method: "OPTIONS", headers: { Origin: origin } });
      check(pre.status === 204 && pre.headers.get("access-control-allow-origin") === origin, `staging.mjs on ${addr} accepts CORS preflight for ${origin}`);

      const bad = await fetch(`http://${addr}:${port}/api/match/anything/enqueue`, { method: "OPTIONS", headers: { Origin: "https://evil.example" } });
      check(bad.status === 403, `staging.mjs on ${addr} refuses untrusted origin on preflight`);
    }
  } finally {
    const done = new Promise((r) => child.once("exit", r));
    child.kill("SIGTERM");
    await Promise.race([done, new Promise((r) => setTimeout(r, 5000))]);
  }
}

    // ---- 7. Midnight default on all four /live/ pages + 7-theme contrast & layer guard ----
{
  const livePages = ["index.html", "radio.html", "rooms.html", "duet.html"];
  for (const name of livePages) {
    const html = readFileSync(path.join(HERE, "public", "live", name), "utf8");
    const hasMidnightAttr = /<html\b[^>]*\bdata-theme="midnight"/.test(html);
    const hasBlackMeta = html.includes('<meta name="theme-color" content="#000000">');
    const hasMidnightLabel = html.includes("<span data-theme-name>Midnight</span>");
    const hasMidnightPressed = /data-wear="midnight"\s+aria-pressed="true"/.test(html);
    const hasNordUnpressed = /data-wear="nord"\s+aria-pressed="false"/.test(html);
    const themeScriptInHead = html.indexOf('<script src="/js/live/theme-head.js"></script>') > 0 && html.indexOf('<script src="/js/live/theme-head.js"></script>') < html.indexOf("<body");
    check(
      hasMidnightAttr && hasBlackMeta && hasMidnightLabel && hasMidnightPressed && hasNordUnpressed && themeScriptInHead,
      `site/public/live/${name} defaults to Midnight with theme-head.js in <head> before <body>`,
    );
  }

  const liveCss = readFileSync(path.join(HERE, "public", "css", "live.css"), "utf8");
  const parseHex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  // live.css paints from the tokens alone; the one colour it makes is the edge of a control,
  // a mix of the theme's text and ground (checked here for all seven themes).
  const edgeMix = liveCss.match(/--ctl-edge:\s*color-mix\(in srgb,\s*var\(--text\)\s*(\d+)%,\s*var\(--bg\)\)/);
  check(Boolean(edgeMix), "live.css derives control edges (--ctl-edge) from the theme's text and ground");
  const edgePct = edgeMix ? Number(edgeMix[1]) / 100 : 0.58;
  const mixHex = (a, b, p) => "#" + [0, 1, 2].map((i) => Math.round(parseHex(a)[i] * p + parseHex(b)[i] * (1 - p)).toString(16).padStart(2, "0")).join("");
  check(!/:root\[data-theme/.test(liveCss.replace(/\/\* swatch-colours[\s\S]*$/, "")), "live.css has no per-theme colour overrides outside the swatch block (themes change one attribute)");

  for (const t of THEMES) {
    const m = Object.fromEntries(brandTokens(t));
    const grounds = ["bg", "tile", "bg-alt", "hover"];
    const textTokens = ["text", "dim", "accent-ink", "accent-2-ink", "yes", "no", "catch"];
    const lows = [];
    for (const ink of textTokens) {
      for (const g of grounds) {
        const cr = wcagContrast(parseHex(m[ink]), parseHex(m[g]));
        if (cr < 4.5) lows.push(`${ink}/${g}=${cr.toFixed(2)}`);
      }
    }
    const onAcc = wcagContrast(parseHex(m["on-accent"]), parseHex(m.accent));
    if (onAcc < 4.5) lows.push(`on-accent/accent=${onAcc.toFixed(2)}`);
    for (const g of ["bg", "tile"]) {
      const cr = wcagContrast(parseHex(m.accent), parseHex(m[g]));
      if (cr < 3.0) lows.push(`accent/${g}=${cr.toFixed(2)}`);
    }
    const edge = mixHex(m.text, m.bg, edgePct);
    for (const g of grounds) {
      const cr = wcagContrast(parseHex(edge), parseHex(m[g]));
      if (cr < 3.0) lows.push(`control-edge/${g}=${cr.toFixed(2)}`);
    }
    check(lows.length === 0, `live.css ${t.name}: >= 4.5:1 text/dim, >= 3:1 control edges and accent${lows.length ? " (" + lows.join(", ") + ")" : ""}`);
  }
}

// ---- the launch switch: closed in production until it is flipped; the production relay is accepted ----
{
  check(LIVE_LAUNCHED === false, "LIVE_LAUNCHED ships false: production stays closed until the owner flips it");
  check(wsBaseFromRelay(PRODUCTION_RELAY) === "wss://live.noobify.xyz" && PRODUCTION_RELAY === "https://live.noobify.xyz", "config accepts the production relay origin (https and wss)");
  check(wsBaseFromRelay("https://live.noobify.xyz.evil.example") === null && wsBaseFromRelay("https://evil.example") === null && wsBaseFromRelay("http://live.noobify.xyz") === null, "config still rejects look-alike and plain-http relay origins");
  const closed = resolveStagingConfig({ metaContent: "", search: "?relay=http://127.0.0.2:8787", launched: false });
  check(!closed.staging && !closed.live && closed.relay === null, "switch off: the live pages stay closed in production");
  const open = resolveStagingConfig({ metaContent: "", search: "?relay=http://127.0.0.2:8787", launched: true });
  check(open.live === true && !open.staging && open.relay === "https://live.noobify.xyz" && open.wsBase === "wss://live.noobify.xyz" && !open.overrideUsed, "switch on: the pages use the production relay and ignore ?relay=");
  const home = readFileSync(path.join(HERE, "public", "index.html"), "utf8");
  const tags = [...home.matchAll(/<[^>]*\bhref="\/live[^"]*"[^>]*>/g)];
  const bare = [];
  for (const m of tags) {
    // the link, or an element around it, must carry data-live="on" and hidden
    const before = home.slice(0, m.index);
    const open = before.lastIndexOf("<article") > before.lastIndexOf("</article>") ? before.slice(before.lastIndexOf("<article")) : "";
    const own = /data-live="on"[^>]*hidden|hidden[^>]*data-live="on"/.test(m[0]);
    const li = /<li data-live="on" hidden>\s*$/.test(before.slice(-80));
    const para = /<p class="spot-soon" data-live="on" hidden>(?:(?!<\/p>)[\s\S])*$/.test(before);
    const art = /<article[^>]*data-live="on" hidden>/.test(open.slice(0, 200));
    if (!(own || li || para || art)) bare.push(m[0].slice(0, 60));
  }
  check(tags.length === 3 && tags.every((m) => /href="\/live\/"/.test(m[0])) && bare.length === 0, `index.html: its one link to /live/ (in the bar, the phone's menu and the hero: ${tags.length}) sits behind the launch switch (hidden until it is on)${bare.length ? ": " + bare.join(" | ") : ""}`);
  check((home.match(/state-soon">Coming/g) || []).length >= 2, "index.html: with the switch off the page says Coming");
  const sw = readFileSync(path.join(HERE, "public", "js", "live-switch.js"), "utf8");
  check(/LIVE_LAUNCHED/.test(sw) && !/127\.0|live\.noobify/.test(sw), "live-switch.js reads the one constant and names no host");
}

// ---- cover addresses: raw whitespace and quote characters are refused before the URL parser can tidy them ----
{
  const good = "https://e-cdns-images.dzcdn.net/images/cover/x/250x250.jpg";
  check(safeArtUrl(good) === good, "safeArtUrl: a cover on an allowed host passes");
  const bad = [good + " ", " " + good, good + '"onerror=1', "https://e-cdns-images.dzcdn.net/a b.jpg", good + "'", good + "<", good + "\\x", good.replace("https://", "https://\t")];
  check(bad.every((b) => safeArtUrl(b) === null), "safeArtUrl: whitespace, quotes, angle brackets and backslashes in the given text are refused");
}

// ---- every call to get the desktop app, anywhere under /live, goes to the home page "/" ----
{
  const root = fileURLToPath(new URL("./public/", import.meta.url));
  const files = [...readdirSync(path.join(root, "live")).filter((n) => n.endsWith(".html")).map((n) => path.join(root, "live", n)), ...readdirSync(path.join(root, "js", "live")).filter((n) => n.endsWith(".js")).map((n) => path.join(root, "js", "live", n))];
  const bad = [];
  let appLinks = 0;
  for (const f of files) {
    const src = readFileSync(f, "utf8");
    // any address in an href (markup or el({ href })): never a download page, a release page or GitHub
    for (const m of src.matchAll(/href(?:=|:\s*)["'`]([^"'`]*)["'`]/g)) {
      if (/github\.com|\/releases|\/download|\/get\b|\.exe\b|\.dmg\b|\.AppImage\b/i.test(m[1])) bad.push(`${path.basename(f)}: ${m[1]}`);
    }
    if (/github\.com[^"'`\s]*releases/i.test(src)) bad.push(`${path.basename(f)}: a GitHub releases address`);
    // a link whose words are about getting the app must go to "/"
    for (const m of src.matchAll(/<a\b[^>]*href="([^"]*)"[^>]*>\s*(?:Get the app|Download[^<]*)<\/a>/gi)) {
      appLinks++;
      if (m[1] !== "/") bad.push(`${path.basename(f)}: "${m[0].slice(0, 60)}"`);
    }
  }
  check(appLinks >= 4 && bad.length === 0, `/live: ${appLinks} get-the-app links, all to "/"; no download, release or GitHub address in ${files.length} live files${bad.length ? " (" + bad.join(", ") + ")" : ""}`);
}

// ---- YouTube: every embed uses the no-cookie host; a video id is checked before it is used ----
{
  const dir = path.join(HERE, "public", "js", "live");
  const calls = [];
  for (const f of readdirSync(dir).filter((n) => n.endsWith(".js"))) {
    const src = readFileSync(path.join(dir, f), "utf8");
    for (const m of src.matchAll(/new\s+(?:window\.)?YT\.Player\(/g)) {
      const rest = src.slice(m.index, m.index + 700);
      calls.push({ f, ok: /host:\s*YT_EMBED_HOST/.test(rest.slice(0, rest.indexOf("playerVars"))) });
    }
  }
  check(calls.length >= 2 && calls.every((c) => c.ok), `every new YT.Player call carries the no-cookie host (${calls.length} calls, ${calls.filter((c) => c.ok).length} with it)`);
  const src = readFileSync(path.join(dir, "player.js"), "utf8");
  check(/YT_EMBED_HOST = "https:\/\/www\.youtube-nocookie\.com"/.test(src) && /YT_ID_RE = \/\^\[A-Za-z0-9_-\]\{11\}\$\//.test(src) && /YT_ID_RE\.test\(String\(activeYtId\)\)/.test(src), "player.js: the host is no-cookie and the id is re-checked (11 characters of A-Z a-z 0-9 _ -) before it is used");
}

// ---- what the pages say to a visitor: no feature name that is not ours, no promise nobody can keep ----
{
  const root = fileURLToPath(new URL("./public/", import.meta.url));
  const relaySrc = fileURLToPath(new URL("../relay/src/", import.meta.url));
  const files = [];
  const walk = (d, base, keep) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const f = path.join(d, e.name);
      if (e.isDirectory()) walk(f, base, keep);
      else if (keep(path.relative(base, f).split(path.sep).join("/"))) files.push(f); // the same path on every system
    }
  };
  // every page and text file of the site, the live pages' scripts, and the relay's own pages (relay/src/*.js)
  walk(root, root, (rel) => /\.(html|txt)$/.test(rel) || /^js\/live\/.*\.js$/.test(rel));
  walk(relaySrc, relaySrc, (rel) => /\.js$/.test(rel));
  // text a visitor reads: code comments are left out
  const shown = (src) => src.replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "").replace(/<!--[\s\S]*?-->/g, "");
  const BANNED = [/Two Strangers/i, /Zero-Log/i, /Ephemeral\s*[·|]/i, /never logs?\b/i, /100\s?% safe/i, /plaintext IPs/i];
  const hits = [];
  for (const f of files) {
    const text = shown(readFileSync(f, "utf8"));
    for (const re of BANNED) if (re.test(text)) hits.push(`${path.basename(f)}: ${re}`);
  }
  check(files.length > 60 && hits.length === 0, `${files.length} files (all pages, 404, ios, the relay's pages): no "Two Strangers", no zero-log or never-logs promise${hits.length ? " (" + hits.join(", ") + ")" : ""}`);
}

// probeYouTubeInfo checks the id itself: a bad one never reaches the player API
{
  const { probeYouTubeInfo } = await import("./public/js/live/player.js");
  let made = 0;
  const saved = { document: globalThis.document, window: globalThis.window };
  globalThis.document = { createElement() { made++; throw new Error("no element for a bad id"); }, body: {} };
  globalThis.window = { YT: { Player: function () { made++; } } };
  const bad = ["abc&cc_load_policy=1", "../../../evil", "short", "dQw4w9WgXcQ&autoplay=1", "dQw4w9WgXc ", "", null, 42];
  const out = [];
  for (const b of bad) out.push(await probeYouTubeInfo(b, 50));
  globalThis.document = saved.document;
  globalThis.window = saved.window;
  check(out.every((x) => x === null) && made === 0, `probeYouTubeInfo: ${bad.length} bad ids give null and touch no player (${made} created)`);
}

console.log(`\ntest-live-unit: ${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
