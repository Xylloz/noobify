// Browser race, ghost-connection, and review-item proof tests for Two Doors:
//   PLAYWRIGHT=/path/to/playwright-core CHROMIUM=/path/to/chrome nice -n 10 node site/test-live-races.mjs
// Optional env SITE_SERVE_PATH=/path/to/serve.mjs runs the exact same suite against another tree
// (e.g. backup commit b68308c) to prove B2 race tests fail before the fix and pass after.
//
// Covers:
// - B2.1: Double-click Create room (delayed /api/rooms/create) -> 1 request, 1 socket
// - B2.2: Double-click Quick Join (delayed /api/rooms/quick-join) -> 1 request, 1 socket
// - B2.3: Leaving while joining (Public Rooms & House Radio, delayed join) -> 0 ghost sockets
// - B2.4: Switching rooms during reconnect (House Radio & Public Rooms, delayed reconnect join) -> 0 ghost sockets
// - B2.5: Duet double-clicks (Find a match, Next stranger, Find another match) -> 1 enqueue each, 0 ghost queue slots
// - B2.6: Duet Cancel while enqueue is in flight -> late token cancelled at relay, 0 ghost places in relay queue
// - A2: Unlisted room door leaves address bar on join; Copy invite link and reload still work
// - A4, A5, A6: Player onReady track mismatch, visibilitychange catch-up, destroy() while YouTube loads
// - A10: Test hook window.__noobifyPlayerState absent in inert mode

import http from "node:http";
import net from "node:net";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
import path from "node:path";
import { solveWork } from "./public/js/live/pow.js";

const require = createRequire(import.meta.url);
const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");
const PLAYWRIGHT_PATH = process.env.PLAYWRIGHT || "playwright-core";
const CHROMIUM_PATH = process.env.CHROMIUM || undefined;
const SERVE_PATH = process.env.SITE_SERVE_PATH
  ? path.resolve(process.env.SITE_SERVE_PATH)
  : path.join(HERE, "tools", "serve.mjs");

const { serve } = await import(pathToFileURL(SERVE_PATH).href);
const pw = require(PLAYWRIGHT_PATH);
const chromium = pw.chromium || pw.default?.chromium;
if (!chromium) throw new Error(`Could not load chromium from ${PLAYWRIGHT_PATH}`);

let passed = 0;
let failed = 0;
const failures = [];
function check(ok, what) {
  if (ok) {
    passed++;
    console.log("ok  ", what);
  } else {
    failed++;
    failures.push(what);
    console.error("FAIL", what);
  }
}

// The one search box lives in the queue tab of the side tile: type the name, take the first row.
async function openQueueTab(p) {
  const tab = p.locator('button[role="tab"][data-tab="queue"]');
  if (!(await tab.isVisible().catch(() => false))) await p.locator('.side-rail button[data-tab="queue"], .phone-btn[data-tab="queue"]').locator("visible=true").first().click();
  await tab.click();
}
async function addSong(p, name) {
  await openQueueTab(p);
  const box = p.locator(".omni-input");
  await box.fill("");
  await box.fill(name);
  await p.locator(".omni-row").first().waitFor({ state: "visible", timeout: 8000 });
  await box.press("ArrowDown");
  await box.press("Enter");
}
// The work the relay asks for before it takes a place in line, for a direct probe of the relay.
async function workFor(relayOrigin) {
  const c = await fetch(`${relayOrigin}/api/pow?action=match_enqueue`).then((r) => r.json());
  const nonce = await solveWork({ salt: c.salt, action: c.action, bits: c.bits });
  return { "X-Noobify-Work": `${c.id}.${nonce}` };
}
// The one Start button.
async function pressStart(p) {
  await p.locator(".start-btn").click();
}

async function waitForEval(page, fn, arg, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const v = await page.evaluate(fn, arg);
      if (v) return v;
    } catch {}
    await new Promise((r) => setTimeout(r, 60));
  }
  throw new Error(`waitForEval timeout after ${timeoutMs}ms`);
}

function startStagingRelay(origin) {
  const stagingScript = path.join(process.env.FLOW_RELAY_DIR || path.join(REPO, "relay"), "node", "staging.mjs");
  const child = spawn(process.execPath, [stagingScript, "--port", "0", "--chat", "--second-address", "--origin", origin], {
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: true,
  });
  let out = "";
  let errOut = "";
  child.stderr.on("data", (d) => (errOut += d));
  const ready = new Promise((resolve, reject) => {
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
  return {
    ready,
    async stop() {
      const done = new Promise((r) => child.once("exit", r));
      child.kill("SIGTERM");
      await Promise.race([done, new Promise((r) => setTimeout(r, 5000))]);
    },
  };
}

// Transparent HTTP + WebSocket counting and delay proxy in front of staging.mjs.
async function startRelayProxy(initialTargetPort = 0) {
  let targetPort = initialTargetPort;
  const httpLog = [];
  const wsLog = [];
  const activeSockets = new Set();
  const delays = []; // { match: (method, url) => bool, ms: number, onHit?: () => void }

  function matchDelay(method, url) {
    for (const d of delays) {
      if (d.match(method, url)) return d;
    }
    return null;
  }

  const server = http.createServer(async (req, res) => {
    const chunks = [];
    for await (const c of req) chunks.push(c);
    const body = chunks.length ? Buffer.concat(chunks) : undefined;
    const rec = { method: req.method, url: req.url, status: 0, at: Date.now() };
    httpLog.push(rec);

    const hit = matchDelay(req.method, req.url);
    if (hit) {
      hit.onHit?.(rec);
      await new Promise((r) => setTimeout(r, hit.ms));
    }

    const fwd = http.request(
      {
        hostname: "127.0.0.1",
        port: targetPort,
        method: req.method,
        path: req.url,
        headers: { ...req.headers, host: `127.0.0.1:${targetPort}` },
      },
      (up) => {
        rec.status = up.statusCode || 0;
        res.writeHead(up.statusCode || 502, up.headers);
        up.pipe(res);
      },
    );
    fwd.on("error", () => {
      if (!res.headersSent) res.writeHead(502);
      res.end();
    });
    if (body) fwd.write(body);
    fwd.end();
  });

  server.on("upgrade", (req, clientSock, head) => {
    const m = String(req.url || "").match(/^\/api\/rooms\/([^/]+)\/ws/);
    const door = m ? decodeURIComponent(m[1]) : "";
    const rec = { url: req.url, door, at: Date.now(), open: true };
    wsLog.push(rec);

    const upstream = net.connect(targetPort, "127.0.0.1", () => {
      const lines = [`${req.method} ${req.url} HTTP/${req.httpVersion}`];
      for (let i = 0; i < req.rawHeaders.length; i += 2) {
        const k = req.rawHeaders[i];
        const v = k.toLowerCase() === "host" ? `127.0.0.1:${targetPort}` : req.rawHeaders[i + 1];
        lines.push(`${k}: ${v}`);
      }
      upstream.write(`${lines.join("\r\n")}\r\n\r\n`);
      if (head && head.length) upstream.write(head);
      clientSock.pipe(upstream);
      upstream.pipe(clientSock);
    });

    const pair = { clientSock, upstream, rec };
    activeSockets.add(pair);
    const cleanup = () => {
      rec.open = false;
      activeSockets.delete(pair);
    };
    clientSock.on("close", () => {
      cleanup();
      upstream.destroy();
    });
    upstream.on("close", () => {
      cleanup();
      clientSock.destroy();
    });
    clientSock.on("error", () => upstream.destroy());
    upstream.on("error", () => clientSock.destroy());
  });

  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const port = server.address().port;

  return {
    port,
    origin: `http://127.0.0.1:${port}`,
    setTargetPort(p) {
      targetPort = p;
    },
    httpLog,
    wsLog,
    clearDelays() {
      delays.length = 0;
    },
    addDelay(match, ms, onHit) {
      delays.push({ match, ms, onHit });
    },
    resetLogs() {
      httpLog.length = 0;
      wsLog.length = 0;
    },
    countHttp(method, urlPred) {
      return httpLog.filter((r) => r.method === method && (typeof urlPred === "string" ? r.url === urlPred : urlPred(r.url))).length;
    },
    countWs(doorPred = null) {
      return wsLog.filter((w) => (!doorPred ? true : typeof doorPred === "string" ? w.door === doorPred : doorPred(w.door))).length;
    },
    openWsCount(doorPred = null) {
      return [...activeSockets].filter((p) => (!doorPred ? true : typeof doorPred === "string" ? p.rec.door === doorPred : doorPred(p.rec.door))).length;
    },
    dropActiveSockets() {
      for (const pair of [...activeSockets]) {
        pair.clientSock.destroy();
        pair.upstream.destroy();
      }
    },
    async stop() {
      this.dropActiveSockets();
      await new Promise((r) => server.close(r));
    },
  };
}

// ---- Main ------------------------------------------------------------------------------
let relay = null;
let proxy = null;
let siteSrv = null;
let inertSrv = null;
let browser = null;

try {
  proxy = await startRelayProxy(0);
  siteSrv = await serve(0, { stagingRelay: proxy.origin });
  inertSrv = await serve(0);
  const siteBase = `http://localhost:${siteSrv.address().port}`;
  const inertBase = `http://localhost:${inertSrv.address().port}`;

  relay = startStagingRelay(siteBase);
  const relayPort = await relay.ready;
  proxy.setTargetPort(relayPort);
  let relay2 = `http://127.0.0.2:${relayPort}`;

  browser = await chromium.launch({
    headless: true,
    executablePath: CHROMIUM_PATH,
    args: ["--num-raster-threads=4", "--no-sandbox", "--disable-dev-shm-usage"],
  });

  // Block external network requests so YouTube script never stalls offline tests.
  async function newCtx() {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 } });
    await ctx.route("**/*", (route) => {
      const url = route.request().url();
      if (url.startsWith("http://localhost:") || url.startsWith("http://127.0.0.") || url.startsWith("ws://127.0.0.")) {
        return route.continue();
      }
      return route.abort();
    });
    return ctx;
  }

  // ---- B2.1: Public Rooms double-click Create room --------------------------------------
  try {
    const ctx = await newCtx();
    const page = await ctx.newPage();
    proxy.resetLogs();
    proxy.clearDelays();
    proxy.addDelay((m, u) => m === "POST" && u === "/api/rooms/create", 500);

    await page.goto(`${siteBase}/live/rooms`, { waitUntil: "domcontentloaded" });
    await waitForEval(page, () => Boolean(document.querySelector("#create-room-title")));
    await page.click(".lobby-host");
    await page.fill("#create-room-title", "Double Click Guard Room");
    await page.selectOption("#create-room-vibe", "club");

    // Trigger two rapid clicks within 20ms while /api/rooms/create is delayed 500ms.
    await page.evaluate(() => {
      const btn = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Create room");
      btn?.click();
      btn?.click();
    });

    await waitForEval(page, () => document.querySelector(".room-topbar h1")?.textContent === "Double Click Guard Room");
    await new Promise((r) => setTimeout(r, 700));

    const createCalls = proxy.countHttp("POST", "/api/rooms/create");
    const wsOpens = proxy.countWs();
    const openNow = proxy.openWsCount();
    check(createCalls === 1 && wsOpens === 1 && openNow === 1, `B2.1 double-click Create room: 1 create (${createCalls}), 1 WS upgrade (${wsOpens}), 1 open WS (${openNow})`);
    proxy.clearDelays();
    await ctx.close();
  } catch (err) {
    proxy.clearDelays();
    check(false, `B2.1 threw: ${err.message}`);
  }

  // ---- B2.2: Public Rooms double-click Quick Join ---------------------------------------
  try {
    const ctxHost = await newCtx();
    const ctxBg = await newCtx();
    const ctxQj = await newCtx();
    const pHost = await ctxHost.newPage();
    const pBg = await ctxBg.newPage();
    const pQj = await ctxQj.newPage();

    proxy.clearDelays();
    // Create a listed playing room with 2 listeners so Quick Join matches it cleanly.
    await pHost.goto(`${siteBase}/live/rooms`, { waitUntil: "domcontentloaded" });
    await waitForEval(pHost, () => Boolean(document.querySelector("#create-room-title")));
    await pHost.click(".lobby-host");
    await pHost.fill("#create-room-title", "Quick Join Race Room");
    await pHost.selectOption("#create-room-vibe", "indie");
    await pHost.click('button:has-text("Create room")');
    await waitForEval(pHost, () => document.querySelector(".room-topbar h1")?.textContent === "Quick Join Race Room");
    const roomUrl = pHost.url();
    const door = new URL(roomUrl).searchParams.get("door");

    // Start a song so playing=1
    await addSong(pHost, "Nightvision");
    await waitForEval(pHost, () => document.querySelector(".now-track")?.textContent?.includes("Nightvision"));

    // Second listener joins so listeners>=2
    await pBg.goto(roomUrl, { waitUntil: "domcontentloaded" });
    await waitForEval(pBg, () => document.querySelector(".room-facts")?.textContent?.includes("2 listening"));

    // Now test double-clicking Quick Join with 500ms delay!
    await pQj.goto(`${siteBase}/live/rooms`, { waitUntil: "domcontentloaded" });
    await waitForEval(pQj, () => Boolean([...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Quick Join")));
    await pQj.click('button.chip-btn:has-text("Indie, Alt & City Pop")');
    proxy.resetLogs();
    proxy.addDelay((m, u) => m === "POST" && u === "/api/rooms/quick-join", 500);

    await pQj.evaluate(() => {
      const btn = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Quick Join");
      btn?.click();
      btn?.click();
    });

    await waitForEval(pQj, () => document.querySelector(".room-topbar h1")?.textContent === "Quick Join Race Room");
    await new Promise((r) => setTimeout(r, 700));

    const qjCalls = proxy.countHttp("POST", "/api/rooms/quick-join");
    const wsForDoor = proxy.countWs(door);
    check(qjCalls === 1 && wsForDoor === 1, `B2.2 double-click Quick Join: 1 quick-join (${qjCalls}), 1 WS upgrade (${wsForDoor})`);

    proxy.clearDelays();
    await ctxQj.close();
    await ctxBg.close();
    await ctxHost.close();
  } catch (err) {
    proxy.clearDelays();
    check(false, `B2.2 threw: ${err.message}`);
  }

  // ---- B2.3: Leaving while joining (Public Rooms & House Radio) -------------------------
  try {
    const ctx = await newCtx();
    const page = await ctx.newPage();

    // House Radio: click Tune in with 650ms delay, click Cancel after 100ms
    await page.goto(`${siteBase}/live/radio`, { waitUntil: "domcontentloaded" });
    await waitForEval(page, () => document.querySelectorAll(".station-card").length === 6);
    proxy.resetLogs();
    proxy.clearDelays();
    proxy.addDelay((m, u) => m === "POST" && u === "/api/radio/club/join", 650);

    await page.click('.station-card[data-station-id="club"] button');
    await new Promise((r) => setTimeout(r, 120));
    const hasCancelRadio = await page.evaluate(() => {
      const btn = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Cancel");
      if (!btn) return false;
      btn.click();
      return true;
    });
    await new Promise((r) => setTimeout(r, 900));
    const radioWsAfterCancel = proxy.countWs();
    const stayedOnRadioDir = await page.evaluate(() => document.querySelectorAll(".station-card").length === 6);
    check(
      hasCancelRadio && radioWsAfterCancel === 0 && stayedOnRadioDir,
      `B2.3a leave while joining House Radio: cancel=${hasCancelRadio}, ws=${radioWsAfterCancel}, stayedOnDir=${stayedOnRadioDir}`,
    );

    // Public Rooms: create a room first, then navigate to directory & join with 650ms delay, cancel mid-flight
    proxy.clearDelays();
    await page.goto(`${siteBase}/live/rooms`, { waitUntil: "domcontentloaded" });
    await waitForEval(page, () => Boolean(document.querySelector("#create-room-title")));
    await page.click(".lobby-host");
    await page.fill("#create-room-title", "Cancel Mid Join Room");
    await page.click('button:has-text("Create room")');
    await waitForEval(page, () => document.querySelector(".room-topbar h1")?.textContent === "Cancel Mid Join Room");
    const door = new URL(page.url()).searchParams.get("door");
    await page.click('button:has-text("Leave room")');
    await waitForEval(page, () => Boolean(document.querySelector("#create-room-title")));

    proxy.resetLogs();
    proxy.addDelay((m, u) => m === "POST" && u === `/api/rooms/${door}/join`, 650);
    await page.goto(`${siteBase}/live/rooms?door=${encodeURIComponent(door)}`, { waitUntil: "domcontentloaded" });
    await new Promise((r) => setTimeout(r, 150));
    const hasCancelRoom = await page.evaluate(() => {
      const btn = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Cancel");
      if (!btn) return false;
      btn.click();
      return true;
    });
    await new Promise((r) => setTimeout(r, 950));
    const roomWsAfterCancel = proxy.countWs(door);
    const stayedOnRoomsDir = await page.evaluate(() => Boolean(document.querySelector("#create-room-title")));
    check(
      hasCancelRoom && roomWsAfterCancel === 0 && stayedOnRoomsDir,
      `B2.3b leave while joining Public Room: cancel=${hasCancelRoom}, ws=${roomWsAfterCancel}, stayedOnDir=${stayedOnRoomsDir}`,
    );

    proxy.clearDelays();
    await ctx.close();
  } catch (err) {
    proxy.clearDelays();
    check(false, `B2.3 threw: ${err.message}`);
  }

  // ---- B2.4: Switching rooms during reconnect (House Radio + Public Rooms) --------------
  try {
    // House Radio reconnect switch
    const ctx = await newCtx();
    const page = await ctx.newPage();
    proxy.clearDelays();
    await page.goto(`${siteBase}/live/radio`, { waitUntil: "domcontentloaded" });
    await waitForEval(page, () => document.querySelectorAll(".station-card").length === 6);
    await page.click('.station-card[data-station-id="club"] button');
    await waitForEval(page, () => document.querySelector(".chat-sys")?.textContent?.includes("Joined"));
    const clubDoor = proxy.wsLog[proxy.wsLog.length - 1]?.door;

    proxy.resetLogs();
    let reconnectInFlight;
    const reconnectStarted = new Promise((r) => (reconnectInFlight = r));
    proxy.addDelay(
      (m, u) => m === "POST" && u === "/api/radio/club/join",
      800,
      () => reconnectInFlight?.(),
    );

    // Drop the active socket -> attemptReconnect triggers after 1.2s and hits our 800ms delay.
    proxy.dropActiveSockets();
    await reconnectStarted;
    // Immediately switch to "study" while "club" reconnect join is still in flight!
    await page.click('button:has-text("Leave room")');
    await waitForEval(page, () => document.querySelectorAll(".station-card").length === 6);
    await page.click('.station-card[data-station-id="study"] button');
    await waitForEval(page, () => document.querySelector(".room-topbar h1")?.textContent?.includes("Focus"));
    await new Promise((r) => setTimeout(r, 1100));

    const staleClubWs = proxy.countWs(clubDoor);
    const activeHeading = await page.evaluate(() => document.querySelector(".room-topbar h1")?.textContent || "");
    const openWs = proxy.openWsCount();
    check(
      staleClubWs === 0 && activeHeading.includes("Focus") && openWs === 1,
      `B2.4a switch station during Radio reconnect: staleClubWs=${staleClubWs}, heading="${activeHeading}", openWs=${openWs}`,
    );
    proxy.clearDelays();
    await ctx.close();

    // Public Rooms reconnect switch
    const ctxR = await newCtx();
    const pageR = await ctxR.newPage();
    await pageR.goto(`${siteBase}/live/rooms`, { waitUntil: "domcontentloaded" });
    await waitForEval(pageR, () => Boolean(document.querySelector("#create-room-title")));
    await pageR.click(".lobby-host");
    await pageR.fill("#create-room-title", "Reconnect Room Alpha");
    await pageR.click('button:has-text("Create room")');
    await waitForEval(pageR, () => document.querySelector(".room-topbar h1")?.textContent === "Reconnect Room Alpha");
    await waitForEval(pageR, () => document.querySelector(".chat-sys")?.textContent?.includes("Joined"));
    const doorA = new URL(pageR.url()).searchParams.get("door");

    proxy.resetLogs();
    let roomReconnHit;
    const roomReconnStarted = new Promise((r) => (roomReconnHit = r));
    proxy.addDelay(
      (m, u) => m === "POST" && u === `/api/rooms/${doorA}/join`,
      800,
      () => roomReconnHit?.(),
    );

    proxy.dropActiveSockets();
    await roomReconnStarted;
    await pageR.click('button:has-text("Leave room")');
    await waitForEval(pageR, () => Boolean(document.querySelector("#create-room-title")));
    await pageR.click(".lobby-host");
    await pageR.fill("#create-room-title", "Reconnect Room Beta");
    await pageR.click('button:has-text("Create room")');
    await waitForEval(pageR, () => document.querySelector(".room-topbar h1")?.textContent === "Reconnect Room Beta");
    await new Promise((r) => setTimeout(r, 1100));

    const staleAlphaWs = proxy.countWs(doorA);
    const curHeadingR = await pageR.evaluate(() => document.querySelector(".room-topbar h1")?.textContent || "");
    const openWsR = proxy.openWsCount();
    check(
      staleAlphaWs === 0 && curHeadingR === "Reconnect Room Beta" && openWsR === 1,
      `B2.4b switch room during Public Room reconnect: staleAlphaWs=${staleAlphaWs}, heading="${curHeadingR}", openWs=${openWsR}`,
    );
    proxy.clearDelays();
    await ctxR.close();
  } catch (err) {
    proxy.clearDelays();
    check(false, `B2.4 threw: ${err.message}`);
  }

  // ---- B2.5 & B2.6: Duet double-clicks + Cancel while enqueue in flight -----------------
  try {
    const ctxA = await newCtx();
    const ctxB = await newCtx();
    const pageA = await ctxA.newPage();
    const pageB = await ctxB.newPage();

    // B2.5a: Double-click the start button
    await pageA.goto(`${siteBase}/live/duet`, { waitUntil: "domcontentloaded" });
    await waitForEval(pageA, () => Boolean(document.querySelector(".start-btn")));
    proxy.resetLogs();
    proxy.clearDelays();
    proxy.addDelay((m, u) => m === "POST" && u === "/api/match/anything/enqueue", 500);

    await pageA.evaluate(() => {
      const go = document.querySelector(".start-btn");
      go?.click();
      go?.click();
    });
    await waitForEval(pageA, () => document.querySelector(".wait-card .wait-line")?.textContent?.includes("in line"));
    await new Promise((r) => setTimeout(r, 300));
    const findEnqueues = proxy.countHttp("POST", "/api/match/anything/enqueue");
    check(findEnqueues === 1, `B2.5a double-click Meet a Stranger: 1 enqueue (${findEnqueues})`);

    // Cancel cleanly and verify 0 ghost queue slots at real relay using 127.0.0.2!
    proxy.clearDelays();
    await pageA.click('button:has-text("Cancel")');
    await waitForEval(pageA, () => Boolean(document.querySelector(".start-btn")));
    await new Promise((r) => setTimeout(r, 250));
    const probeAfterCancel = await fetch(`${relay2}/api/match/anything/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", Origin: siteBase, ...(await workFor(relay2)) },
      body: JSON.stringify({ name: "ProbeUser" }),
    }).then((r) => r.json());
    if (probeAfterCancel?.queue_token) {
      await fetch(`${relay2}/api/match/anything/leave`, {
        method: "POST",
        headers: { "content-type": "application/json", Origin: siteBase },
        body: JSON.stringify({ queue_token: probeAfterCancel.queue_token }),
      });
    }
    check(
      probeAfterCancel.status === "waiting" && probeAfterCancel.position === 1,
      `B2.5a relay queue clean after Cancel (status=${probeAfterCancel.status}, pos=${probeAfterCancel.position})`,
    );

    // B2.5b: Match two tabs -> double-click Next stranger -> 1 enqueue; then leave -> double-click Find another match -> 1 enqueue
    await pressStart(pageA);
    await pageB.goto(`${siteBase}/live/duet?relay=${encodeURIComponent(relay2)}`, { waitUntil: "domcontentloaded" });
    await waitForEval(pageB, () => Boolean(document.querySelector(".start-btn")));
    await pressStart(pageB);
    await waitForEval(pageA, () => document.querySelector(".room-topbar h1")?.textContent === "Meet a stranger over a song");
    await waitForEval(pageB, () => document.querySelector(".room-topbar h1")?.textContent === "Meet a stranger over a song");

    proxy.resetLogs();
    proxy.addDelay((m, u) => m === "POST" && u === "/api/match/anything/enqueue", 500);
    await pageA.evaluate(() => {
      const btn = document.querySelector(".next-btn");
      btn?.click();
      btn?.click();
    });
    await waitForEval(pageA, () => document.querySelector(".wait-card .wait-line")?.textContent?.includes("in line"));
    await new Promise((r) => setTimeout(r, 300));
    const nextEnqueues = proxy.countHttp("POST", "/api/match/anything/enqueue");
    check(nextEnqueues === 1, `B2.5b double-click Next stranger: 1 enqueue (${nextEnqueues})`);

    proxy.clearDelays();
    await pageA.click('button:has-text("Cancel")');
    await waitForEval(pageA, () => Boolean(document.querySelector(".start-btn")));

    // B2.5c: Match again on a fresh relay (one pool, and it never pairs the same two twice in a row), leave to ended screen, then double-click Find another match
    await relay.stop();
    relay = startStagingRelay(siteBase);
    const freshPort = await relay.ready;
    proxy.setTargetPort(freshPort);
    relay2 = `http://127.0.0.2:${freshPort}`;
    await pageA.goto(`${siteBase}/live/duet`, { waitUntil: "domcontentloaded" });
    await waitForEval(pageA, () => Boolean(document.querySelector(".start-btn")));
    await pressStart(pageA);
    await pageB.goto(`${siteBase}/live/duet?relay=${encodeURIComponent(relay2)}`, { waitUntil: "domcontentloaded" });
    await waitForEval(pageB, () => Boolean(document.querySelector(".start-btn")));
    await pressStart(pageB);
    await waitForEval(pageA, () => document.querySelector(".room-topbar h1")?.textContent === "Meet a stranger over a song");
    await pageA.click('button:has-text("Leave room")');
    await waitForEval(pageA, () => Boolean([...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Next stranger")));
    // Clean up B so A doesn't match B
    await pageB.goto(`${siteBase}/live/`, { waitUntil: "domcontentloaded" });

    proxy.resetLogs();
    proxy.addDelay((m, u) => m === "POST" && u === "/api/match/anything/enqueue", 500);
    await pageA.evaluate(() => {
      const btn = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Next stranger");
      btn?.click();
      btn?.click();
    });
    await waitForEval(pageA, () => document.querySelector(".wait-card .wait-line")?.textContent?.includes("in line"));
    await new Promise((r) => setTimeout(r, 300));
    const retryEnqueues = proxy.countHttp("POST", "/api/match/anything/enqueue");
    check(retryEnqueues === 1, `B2.5c double-click Find another match: 1 enqueue (${retryEnqueues})`);
    proxy.clearDelays();
    await pageA.click('button:has-text("Cancel")');
    await waitForEval(pageA, () => Boolean(document.querySelector(".start-btn")));

    // B2.6: Cancel while POST /api/match/anything/enqueue is in flight (delayed 700ms)!
    await pageA.goto(`${siteBase}/live/duet`, { waitUntil: "domcontentloaded" });
    await waitForEval(pageA, () => Boolean(document.querySelector(".start-btn")));
    proxy.resetLogs();
    proxy.clearDelays();
    let enqInFlight;
    const enqStarted = new Promise((r) => (enqInFlight = r));
    proxy.addDelay(
      (m, u) => m === "POST" && u === "/api/match/anything/enqueue",
      700,
      () => enqInFlight?.(),
    );

    await pressStart(pageA);
    await enqStarted;
    await new Promise((r) => setTimeout(r, 80));
    const cancelledInFlight = await pageA.evaluate(() => {
      const btn = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Cancel");
      if (!btn) return false;
      btn.click();
      return true;
    });

    // Wait past the 700ms delayed enqueue response + leave call
    await new Promise((r) => setTimeout(r, 1100));
    const lateLeaves = proxy.countHttp("POST", "/api/match/anything/leave");
    const backOnStart = await pageA.evaluate(() => Boolean(document.querySelector(".start-btn")));
    const ghostWs = proxy.countWs();

    // Probe real relay from 127.0.0.2: must wait #1 (ZERO ghost queue slots)!
    const probeAfter = await fetch(`${relay2}/api/match/anything/enqueue`, {
      method: "POST",
      headers: { "content-type": "application/json", Origin: siteBase, ...(await workFor(relay2)) },
      body: JSON.stringify({ name: "RealStranger" }),
    }).then((r) => r.json());
    if (probeAfter?.queue_token) {
      await fetch(`${relay2}/api/match/anything/leave`, {
        method: "POST",
        headers: { "content-type": "application/json", Origin: siteBase },
        body: JSON.stringify({ queue_token: probeAfter.queue_token }),
      });
    }
    check(
      cancelledInFlight && lateLeaves >= 1 && backOnStart && ghostWs === 0 && probeAfter.status === "waiting" && probeAfter.position === 1,
      `B2.6 Cancel while enqueue in flight: cancelled=${cancelledInFlight}, lateLeaves=${lateLeaves}, onStart=${backOnStart}, ws=${ghostWs}, relayProbe=${probeAfter.status}#${probeAfter.position}`,
    );

    proxy.clearDelays();
    await ctxA.close();
    await ctxB.close();
  } catch (err) {
    proxy.clearDelays();
    check(false, `B2.5/B2.6 threw: ${err.message} @ ${String(err.stack).split("\n").filter((l) => l.includes("test-live-races")).slice(0, 2).join(" ")}`);
  }

  // ---- A2: Unlisted room door leaves address bar; Copy invite link & reload still work --
  try {
    const ctxH = await newCtx();
    const ctxL = await newCtx();
    const pageH = await ctxH.newPage();
    const pageL = await ctxL.newPage();

    // Capture clipboard write on host
    await pageH.addInitScript(() => {
      window.__copiedText = "";
      Object.defineProperty(navigator, "clipboard", {
        value: {
          writeText: async (t) => {
            window.__copiedText = t;
          },
        },
        configurable: true,
      });
    });

    await pageH.goto(`${siteBase}/live/rooms`, { waitUntil: "domcontentloaded" });
    await waitForEval(pageH, () => Boolean(document.querySelector("#create-room-title")));
    await pageH.click(".lobby-host");
    await pageH.fill("#create-room-title", "Secret Basement Session");
    await pageH.uncheck("#create-room-listed");
    await pageH.click('button:has-text("Create room")');
    await waitForEval(pageH, () => document.querySelector(".room-topbar h1")?.textContent === "Secret Basement Session");
    await waitForEval(pageH, () => document.querySelector(".chat-sys")?.textContent?.includes("Joined"));

    const hostHasDoorInUrl = pageH.url().includes("door=");
    await pageH.click("button.more-open");
    await pageH.click('button:has-text("Copy invite link")');
    await pageH.keyboard.press("Escape").catch(() => {});
    await new Promise((r) => setTimeout(r, 100));
    const copiedInvite = await pageH.evaluate(() => window.__copiedText);

    // Start a track so now.party.title propagates to the unlisted listener too.
    await addSong(pageH, "Nightvision");
    await waitForEval(pageH, () => document.querySelector(".now-track")?.textContent?.includes("Nightvision"));

    check(!hostHasDoorInUrl && copiedInvite.includes("/live/rooms?door=pub_"), `A2 host unlisted room: door scrubbed from URL (${!hostHasDoorInUrl}), Copy invite link works (${copiedInvite.includes("door=pub_")})`);

    // Listener joins by invite link -> door leaves address bar -> reload rejoins unlisted room!
    await pageL.goto(copiedInvite, { waitUntil: "domcontentloaded" });
    await waitForEval(pageL, () => document.querySelector(".room-topbar h1")?.textContent === "Secret Basement Session");
    await waitForEval(pageL, () => document.querySelector(".chat-sys")?.textContent?.includes("Joined"));
    const listenerHasDoorAfterJoin = pageL.url().includes("door=");
    await pageL.reload({ waitUntil: "domcontentloaded" });
    await waitForEval(pageL, () => document.querySelector(".room-topbar h1")?.textContent === "Secret Basement Session");
    await waitForEval(pageL, () => document.querySelector(".chat-sys")?.textContent?.includes("Joined"));
    const listenerHasDoorAfterReload = pageL.url().includes("door=");

    check(!listenerHasDoorAfterJoin && !listenerHasDoorAfterReload, `A2 listener unlisted room: door scrubbed after join (${!listenerHasDoorAfterJoin}) and reload rejoins cleanly (${!listenerHasDoorAfterReload})`);

    await ctxL.close();
    await ctxH.close();
  } catch (err) {
    check(false, `A2 threw: ${err.message}`);
  }

  // ---- A4, A5, A6: Player onReady mismatch, visibility catch-up, destroy while loading --
  try {
    const ctx = await newCtx();
    const page = await ctx.newPage();
    const errs = [];
    page.on("pageerror", (e) => errs.push(e.message));

    await page.addInitScript(() => {
      window.__ytEvents = { created: [], loaded: [], seeks: [], destroyed: 0, state: 1, currentTime: 0 };
      window.YT = {
        Player: class MockYT {
          constructor(el, opts) {
            this.videoId = opts.videoId;
            this.muted = true;
            this.destroyed = false;
            window.__ytEvents.created.push(opts.videoId);
            const iframe = document.createElement("iframe");
            iframe.srcdoc = '<!doctype html><html data-theme="midnight"><meta name="color-scheme" content="dark"><link rel="stylesheet" href="/css/tokens.css"><link rel="stylesheet" href="/css/noobify.css"><body></body></html>';
            el.replaceWith(iframe);
            window.__ytLast = this;
            setTimeout(() => {
              opts.events?.onReady?.({ target: this });
              setTimeout(() => opts.events?.onStateChange?.({ data: 1 }), 40);
            }, 550);
          }
          setVolume() {}
          mute() { this.muted = true; }
          unMute() { this.muted = false; }
          isMuted() { return this.muted; }
          setSize() {}
          seekTo(sec) {
            window.__ytEvents.seeks.push(sec);
            window.__ytEvents.currentTime = sec;
          }
          playVideo() { window.__ytEvents.state = 1; }
          pauseVideo() { window.__ytEvents.state = 2; }
          loadVideoById(arg) {
            const id = typeof arg === "string" ? arg : arg.videoId;
            this.videoId = id;
            window.__ytEvents.loaded.push(id);
          }
          cueVideoById(arg) {
            const id = typeof arg === "string" ? arg : arg.videoId;
            this.videoId = id;
            window.__ytEvents.loaded.push(id);
          }
          getPlayerState() { return window.__ytEvents.state; }
          getCurrentTime() { return window.__ytEvents.currentTime; }
          destroy() {
            if (!this.destroyed) {
              this.destroyed = true;
              window.__ytEvents.destroyed += 1;
            }
          }
        },
      };
    });

    // A6: Destroy while YouTube is still loading (leave station at 150ms, before 550ms onReady!)
    await page.goto(`${siteBase}/live/radio`, { waitUntil: "domcontentloaded" });
    await waitForEval(page, () => document.querySelectorAll(".station-card").length === 6);
    await page.click('.station-card[data-station-id="club"] button');
    await waitForEval(page, () => window.__ytEvents.created.length === 1);
    await new Promise((r) => setTimeout(r, 120));
    await page.click('button:has-text("Leave room")');
    await waitForEval(page, () => document.querySelectorAll(".station-card").length === 6);
    await new Promise((r) => setTimeout(r, 700));
    const a6 = await page.evaluate(() => ({ destroyed: window.__ytEvents.destroyed, created: window.__ytEvents.created.length }));
    check(a6.created === 1 && a6.destroyed >= 1 && errs.length === 0, `A6 destroy player while YouTube loads: destroyed=${a6.destroyed}, pageErrors=${errs.length}`);

    // A4 & A5: Join Public Room, play Track 1, skip to Track 2 BEFORE onReady fires -> verify loadVideoById(Track 2); then trigger visibilitychange catch-up!
    await page.goto(`${siteBase}/live/rooms`, { waitUntil: "domcontentloaded" });
    await waitForEval(page, () => Boolean(document.querySelector("#create-room-title")));
    await page.click(".lobby-host");
    await page.fill("#create-room-title", "Player Lifecycle Room");
    await page.click('button:has-text("Create room")');
    await waitForEval(page, () => document.querySelector(".room-topbar h1")?.textContent === "Player Lifecycle Room");
    await page.evaluate(() => {
      window.__ytEvents.created = [];
      window.__ytEvents.loaded = [];
      window.__ytEvents.seeks = [];
    });

    // Add Track 1 (Nightvision) + Track 2 (Something About Us), then immediately vote-skip while Track 1 onReady is still pending!
    await addSong(page, "Nightvision");
    await waitForEval(page, () => window.__ytEvents.created.length === 1);
    await addSong(page, "Something About Us");
    await page.click('button:has-text("Vote to skip")');

    // Wait for delayed onReady to fire and reconcile!
    await new Promise((r) => setTimeout(r, 900));
    const a4 = await page.evaluate(() => ({
      created: window.__ytEvents.created,
      loaded: window.__ytEvents.loaded,
      nowTrack: document.querySelector(".now-track")?.textContent || "",
    }));
    check(
      a4.nowTrack.includes("Something About Us") && a4.loaded.includes("em0MknB6wFo"),
      `A4 onReady compares current song with loaded one: created=${a4.created.join(",")}, loaded=${a4.loaded.join(",")}, now="${a4.nowTrack}"`,
    );

    // A5: Simulate large drift + visibilitychange -> immediate seekTo catch-up!
    const seeksBefore = await page.evaluate(() => {
      window.__ytEvents.currentTime = 40; // drifted far from ~1s elapsed
      return window.__ytEvents.seeks.length;
    });
    await page.evaluate(() => {
      Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await new Promise((r) => setTimeout(r, 120));
    const seeksAfter = await page.evaluate(() => window.__ytEvents.seeks.length);
    check(seeksAfter > seeksBefore && errs.length === 0, `A5 visibilitychange catches up drifted player: seeks ${seeksBefore} -> ${seeksAfter}, pageErrors=${errs.length}`);

    await ctx.close();
  } catch (err) {
    check(false, `A4/A5/A6 threw: ${err.message}`);
  }

  // ---- A10: Test hook absent in inert mode ----------------------------------------------
  try {
    const ctx = await newCtx();
    const page = await ctx.newPage();
    await page.goto(`${inertBase}/live/`, { waitUntil: "domcontentloaded" });
    await new Promise((r) => setTimeout(r, 250));
    const hasHook = await page.evaluate(() => typeof window.__noobifyPlayerState !== "undefined");
    check(!hasHook, `A10 inert mode does not expose window.__noobifyPlayerState (exposed=${hasHook})`);
    await ctx.close();
  } catch (err) {
    check(false, `A10 threw: ${err.message}`);
  }
} finally {
  if (browser) await browser.close();
  if (siteSrv) siteSrv.close();
  if (inertSrv) inertSrv.close();
  if (proxy) await proxy.stop();
  if (relay) await relay.stop();
}

console.log(`\ntest-live-races: ${passed} passed, ${failed} failed`);
if (failures.length) console.error("Failed checks:\n - " + failures.join("\n - "));
process.exit(failed === 0 ? 0 : 1);
