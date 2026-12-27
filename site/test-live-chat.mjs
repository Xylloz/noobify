// The chat of the live pages, in real pages against the staging relay: the others on the left with a face and a name
// of their own colour, you on the right in the accent with neither; one person's run of messages under one name;
// events as quiet pills in the middle; times on hover and focus; and it keeps up only for a reader who is at the end.
// Who is "you" is the relay's seat id and nothing else: two people of one name are told apart.
//   PLAYWRIGHT=/path/to/playwright CHROMIUM=/path/to/chrome SHARP=/path/to/sharp node site/test-live-chat.mjs
// (SHOTS_DIR=<folder> also writes pictures.)
import { createRequire } from "node:module";
import { mkdirSync, readFileSync } from "node:fs";
import { startStack } from "./tools/flow-stack.mjs";
import { MOCK_YT } from "./tools/mock-yt.mjs";
import { THEMES, chatTokens, contrast } from "../relay/src/brand.js";

const req = createRequire(import.meta.url);
const pw = req(process.env.PLAYWRIGHT || "playwright");
const sharp = req(process.env.SHARP || "sharp");
const SHOTS = process.env.SHOTS_DIR || "";
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
let passed = 0;
let failed = 0;
const check = (ok, what) => {
  if (ok) (passed++, console.log("ok  ", what));
  else (failed++, console.error("FAIL", what));
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(fn, ms = 8000, step = 40) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (await fn().catch(() => false)) return true;
    await wait(step);
  }
  return false;
}
const read = (f) => readFileSync(new URL(`./public/js/live/${f}`, import.meta.url), "utf8").replace(/\r\n/g, "\n");

// ---- the parts, without a page ----
{
  const src = read("ui.js");
  const part = (name, end) => src.slice(src.indexOf(`export ${name}`), src.indexOf(end, src.indexOf(`export ${name}`)) + end.length).replace("export ", "");
  const [whoHue, isFromSelf] = new Function(`const WHO_HUES = 12; ${part("function whoHue", "\n}")} ${part("const isFromSelf", ";\n")} return [whoHue, isFromSelf];`)();
  const ids = Array.from({ length: 600 }, (_, i) => `s${(i * 7919).toString(36)}`);
  const per = new Array(12).fill(0);
  for (const id of ids) per[whoHue(id)]++;
  check(ids.every((id) => whoHue(id) === whoHue(id)) && per.every((n) => n > 25 && n < 85), `a seat's name colour is always the same one, and the twelve are shared out evenly (${per.join(" ")} of 600)`);
  check(isFromSelf({ from: "a1", name: "Sam" }, "a1") && !isFromSelf({ from: "b2", name: "Sam" }, "a1") && !isFromSelf({ name: "Sam" }, "") && !isFromSelf({ from: "", name: "Sam" }, "") && !isFromSelf({ from: undefined }, undefined), "you are the seat id: never a name, and never two missing ids");
  for (const f of ["duet.js", "rooms.js", "radio.js"]) {
    const calls = [...read(f).matchAll(/addMessage\(([^;]*)\);/g)].map((m) => m[1]);
    check(calls.length === 1 && /self: (isOwn|isFromSelf\(msg\.chat, \w+\))/.test(calls[0]) && (!/isOwn/.test(calls[0]) || /const isOwn = isFromSelf\(msg\.chat, selfMember\.id\);/.test(read(f))), `${f}: its one message call takes "you" from isFromSelf`);
  }
  const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const low = [];
  for (const t of THEMES) {
    const k = Object.fromEntries(chatTokens(t));
    const r = contrast(hex(k["on-mine"]), hex(k.mine));
    if (r < 4.5) low.push(`${t.id} ${r.toFixed(2)}`);
  }
  check(low.length === 0, `the words on your bubble are at least 4.5:1 in all ${THEMES.length} themes${low.length ? ": " + low.join(", ") : ""}`);
  check(Object.fromEntries(chatTokens(THEMES[0])).mine === "#4f5dff", "Midnight's is #4F5DFF");
}

const SIZES = [[1440, 900], [375, 812]];
const browser = await pw.chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ["--no-sandbox"] });
const errors = [];
let stack = await startStack();

async function visitor(path, name, { width, height }, second = false) {
  const ctx = await browser.newContext({ viewport: { width, height }, hasTouch: width < 600, isMobile: width < 600, reducedMotion: "reduce" });
  await ctx.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
  await ctx.route(/(ytimg|dzcdn)\.[a-z]+\//, (r) => r.abort());
  await ctx.addInitScript((name) => {
    if (name) sessionStorage.setItem("noobify-live-name", name);
    const Real = window.WebSocket;
    window.__chats = [];
    window.WebSocket = class extends Real {
      constructor(...a) {
        super(...a);
        window.__ws = this;
        this.addEventListener("message", (e) => {
          try {
            const m = JSON.parse(e.data);
            if (m.authed && m.self?.id) window.__self = m.self.id;
            if (m.chat?.text) window.__chats.push(m.chat);
          } catch {}
        });
      }
    };
    // a message as the relay would send it, from any seat and any time
    window.__hear = (chat) => window.__ws.dispatchEvent(new MessageEvent("message", { data: JSON.stringify({ chat: { id: Math.random().toString(36), ...chat } }) }));
  }, name);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${path}: ${e.message}`));
  const url = new URL(path, stack.site);
  if (second) url.searchParams.set("relay", stack.second);
  await page.goto(url.href, { waitUntil: "domcontentloaded" });
  return { ctx, page, name, phone: width < 768 };
}
const inputShown = (v) => v.page.locator(".chat-form input").isVisible();
async function openChat(v) {
  await until(() => v.page.evaluate(() => !!window.__self && !!document.querySelector(".chat-form")), 20000);
  await wait(300);
  if (!(await inputShown(v))) await v.page.locator(v.phone ? '.phone-btn[data-tab="chat"]' : '[role="tab"]#tab-chat').first().click();
  return until(() => inputShown(v), 8000);
}
async function say(v, text) {
  await v.page.fill(".chat-form input", text);
  await v.page.press(".chat-form input", "Enter");
  const there = await until(() => v.page.evaluate((t) => window.__chats.some((c) => c.text === t), text), 5000);
  await wait(650);
  return there;
}

const MEET = {
  duet: async (size) => {
    const a = await visitor("/live/duet", "Sam", size);
    const b = await visitor("/live/duet", "Sam", { width: 1280, height: 800 }, true);
    for (const v of [a, b]) {
      await v.page.waitForSelector(".start-btn");
      await v.page.click(".start-btn");
      await wait(300);
    }
    return [a, b];
  },
  // (public listening parties are the rooms page)
  party: async (size) => {
    const a = await visitor("/live/rooms", "Sam", size);
    await a.page.click(".lobby-host");
    await a.page.fill("#create-room-title", "Chat Room");
    await a.page.locator('form[aria-label="Create a public room"] button[type="submit"]').click();
    await a.page.locator(".room-topbar h1").waitFor({ state: "visible" });
    await until(() => a.page.evaluate(() => /room|code|#/.test(location.href) && !!window.__self));
    const at = await a.page.evaluate(() => location.pathname + location.search + location.hash);
    const b = await visitor(at, "Sam", { width: 1280, height: 800 }, true);
    const c = await visitor(at, "Kay", { width: 1280, height: 800 });
    return [a, b, c];
  },
  radio: async (size) => {
    const a = await visitor("/live/radio", "Sam", size);
    const b = await visitor("/live/radio", "Sam", { width: 1280, height: 800 }, true);
    const c = await visitor("/live/radio", "Kay", { width: 1280, height: 800 });
    for (const v of [a, b, c]) {
      await v.page.waitForSelector(".station-card", { timeout: 12000 });
      await v.page.locator(".station-card").first().locator("button").click();
    }
    return [a, b, c];
  },
};

// what the chat looks like, as laid out
const layout = (page) =>
  page.evaluate(() => {
    const box = (e) => { const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height }; };
    const log = document.querySelector(".chat-log");
    return {
      log: box(log),
      wide: log.scrollWidth - log.clientWidth,
      self: window.__self,
      items: [...log.children].map((g) => {
        const s = getComputedStyle(g);
        return {
          box: box(g),
          sys: g.classList.contains("chat-sys"),
          mine: g.classList.contains("mine"),
          radius: s.borderRadius,
          align: s.textAlign,
          names: [...g.querySelectorAll(".chat-author")].map((e) => e.textContent),
          faces: [...g.querySelectorAll(".av")].map((e) => e.textContent),
          hue: (g.className.match(/who-(\d+)/) || [])[1],
          nameColour: g.querySelector(".chat-author") ? getComputedStyle(g.querySelector(".chat-author")).color : "",
          faceColour: g.querySelector(".av") ? getComputedStyle(g.querySelector(".av")).color : "",
          lines: [...g.querySelectorAll(".chat-line")].map((e) => ({ ...box(e), text: e.querySelector(".chat-text").textContent, bg: getComputedStyle(e).backgroundColor, r: ["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map((k) => getComputedStyle(e)[`border${k}Radius`]).join(" ") })),
          text: g.textContent,
        };
      }),
    };
  });

// the words taken away, what is behind them read from the picture: the worst of every pixel
async function worstContrast(page, sel, most = 14) {
  const n = Math.min(most, await page.evaluate((sel) => (window.__probe = [...document.querySelectorAll(sel)].reverse()).length, sel));
  let worst = 99;
  for (let i = 0; i < n; i++) {
    const { ink, clip } = await page.evaluate((i) => {
      const e = window.__probe[i];
      const log = document.querySelector(".chat-log");
      const range = document.createRange();
      range.selectNodeContents(e);
      const l = log.getBoundingClientRect();
      log.scrollTop += range.getBoundingClientRect().top - l.top - l.height / 2;
      const r = range.getBoundingClientRect();
      const c = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
      c.fillStyle = getComputedStyle(e).color;
      c.fillRect(0, 0, 1, 1);
      e.style.setProperty("-webkit-text-fill-color", "transparent", "important");
      return { ink: [...c.getImageData(0, 0, 1, 1).data].slice(0, 3), clip: { x: Math.max(0, Math.floor(r.left)), y: Math.max(Math.ceil(l.top), Math.floor(r.top)), width: Math.ceil(r.width), height: Math.ceil(Math.min(r.height, l.bottom - r.top)) } };
    }, i);
    const d = (await sharp(await page.screenshot({ clip })).removeAlpha().raw().toBuffer({ resolveWithObject: true })).data;
    for (let p = 0; p < d.length; p += 3) worst = Math.min(worst, contrast(ink, [d[p], d[p + 1], d[p + 2]]));
    await page.evaluate((i) => window.__probe[i].style.removeProperty("-webkit-text-fill-color"), i);
  }
  return [n, worst];
}

try {
  for (const kind of ["duet", "party", "radio"]) {
    for (const [width, height] of SIZES) {
      const at = `${kind} ${width}x${height}`;
      const people = await MEET[kind]({ width, height });
      const [a, b, c] = people;
      const open = [];
      for (const v of people) open.push(await openChat(v));
      check(open.every(Boolean), `${at}: everyone is in and has the chat open`);
      const ids = await Promise.all(people.map((v) => v.page.evaluate(() => window.__self)));
      check(new Set(ids).size === people.length, `${at}: the relay gave each tab a seat id of its own`);

      // two people called Sam talk
      const sent = [await say(a, "one from me"), await say(a, "two from me"), await say(b, "hello from the other one"), await say(b, "still me"), await say(b, "and again"), await say(a, "three from me")];
      if (c) sent.push(await say(c, "Kay here"));
      check(sent.every(Boolean), `${at}: every message was sent and heard`);
      await wait(400);

      const la = await layout(a.page);
      const lb = await layout(b.page);
      const said = (l) => l.items.filter((i) => !i.sys);
      const texts = (l, mine) => said(l).filter((i) => i.mine === mine).flatMap((i) => i.lines.map((x) => x.text)).join("|");
      const A = "one from me|two from me|three from me";
      const B = "hello from the other one|still me|and again";
      const K = c ? "|Kay here" : "";
      const names = await a.page.evaluate(() => [...new Set(window.__chats.map((c) => c.name))].join());
      check(names === (c ? "Sam,Kay" : "Sam"), `${at}: both are called Sam on the wire (${names})`);
      check(texts(la, true) === A && texts(la, false) === B + K, `${at}: on one Sam's page only that Sam's messages are on the right`);
      check(texts(lb, true) === B && texts(lb, false) === A + K, `${at}: on the other Sam's page only the other's`);
      if (c) {
        const lc = await layout(c.page);
        check(texts(lc, true) === "Kay here" && texts(lc, false) === "one from me|two from me|hello from the other one|still me|and again|three from me", `${at}: and for a third person both Sams are on the left`);
        const want = await c.page.evaluate(() => window.__chats.map((c) => c.from));
        const hueOf = (text) => said(lc).find((i) => i.lines.some((l) => l.text === text))?.hue;
        check(hueOf("one from me") === hueOf("three from me") && said(la).find((i) => i.names[0] === "Kay")?.hue === said(lb).find((i) => i.names[0] === "Kay")?.hue && new Set(want).size === 3, `${at}: a person keeps one name colour, the same on everyone's page (${said(lc).map((i) => i.hue ?? "you").join(", ")})`);
      }

      for (const [who, l, v] of [["phone or desk", la, a], ["the other", lb, b]]) {
        if (who === "the other" && width < 600) continue; // (measured at the first size)
        const mine = said(l).filter((i) => i.mine);
        const others = said(l).filter((i) => !i.mine);
        const otherLeft = others.flatMap((i) => i.lines.map((x) => x.l));
        const mineLeft = mine.flatMap((i) => i.lines.map((x) => x.l));
        const mineRight = mine.flatMap((i) => i.lines.map((x) => x.r));
        check(Math.min(...mineLeft) > Math.max(...otherLeft) && new Set(otherLeft.map(Math.round)).size === 1 && new Set(mineRight.map(Math.round)).size === 1 && l.wide <= 0, `${at} (${v.name}, ${who}): the others' bubbles start at ${Math.round(otherLeft[0] - l.log.l)} px, yours at ${Math.round(Math.min(...mineLeft) - l.log.l)} or further and end together at the right`);
        check(mine.every((i) => i.names.length === 0 && i.faces.length === 0) && !/\bYou\b/.test(l.items.filter((i) => !i.sys).map((i) => i.text).join(" ")), `${at} (${who}): no "You", no name and no face on your own`);
        check(others.every((i) => i.names.length === 1 && i.faces.length === 1 && i.faces[0] === i.names[0][0].toUpperCase() && i.nameColour === i.faceColour), `${at} (${who}): each run of the others has one face (its first letter) and one name in one colour (${others.map((i) => `${i.faces[0]} ${i.names[0]} ×${i.lines.length}`).join(", ")})`);
        const inner = said(l).flatMap((i) => i.lines.slice(1).map((x, n) => x.t - i.lines[n].b));
        const outer = l.items.slice(1).map((i, n) => i.box.t - l.items[n].box.b);
        check(inner.length >= 3 && inner.every((g) => g >= 0 && g <= 4) && outer.every((g) => g >= 12), `${at} (${who}): ${Math.max(...inner)} px inside a run, ${Math.min(...outer)} px or more when the speaker changes`);
      }
      // corners, on a run of three and of two
      const three = said(la).find((i) => i.lines.length === 3);
      const two = said(la).find((i) => i.mine && i.lines.length === 2);
      check(three?.lines.map((x) => x.r).join(" / ") === "14px 14px 14px 4px / 4px 14px 14px 4px / 4px 14px 14px 14px" && two?.lines.map((x) => x.r).join(" / ") === "14px 14px 4px 14px / 14px 4px 14px 14px", `${at}: 14 px corners, 4 px where one person's bubbles meet, on their own side (${three?.lines.map((x) => x.r).join(" / ")} and ${two?.lines.map((x) => x.r).join(" / ")})`);
      const pills = la.items.filter((i) => i.sys);
      check(pills.length >= 1 && pills.every((p) => Math.abs((p.box.l + p.box.r) / 2 - (la.log.l + la.log.r) / 2) < 8 && p.box.w < la.log.w && p.align === "center"), `${at}: events are pills in the middle (${pills.map((p) => p.text.slice(0, 40)).join(" | ")})`);
      if (SHOTS) await a.page.screenshot({ path: `${SHOTS}/${kind}-${width}.png` });

      if (kind === "duet" && width < 600) {
        const g = await a.page.evaluate(() => { const box = (e) => e.getBoundingClientRect(); const bs = [...document.querySelectorAll(".chat-head button")].map(box); const tabs = [...document.querySelectorAll('.side [role="tab"], .sheet-close')].filter((e) => e.getClientRects().length).map(box); const log = box(document.querySelector(".chat-log")); const hit = [...document.querySelectorAll(".chat-head button")].every((b) => { const r = box(b); return b.contains(document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2)); }); return { n: bs.length, hit, free: Math.min(...bs.map((b) => b.left)) - Math.max(...tabs.map((t) => t.right)), right: innerWidth - Math.max(...bs.map((b) => b.right)), h: Math.min(...bs.map((b) => b.height)), above: log.top - Math.max(...bs.map((b) => b.bottom)), log: log.height }; });
        check(g.n === 2 && g.hit && g.free >= 4 && g.right >= 8 && g.h >= 44 && g.above >= 0, `${at}: Block and Report stand beside the tabs, clear of them (${Math.round(g.free)} px), and the messages have ${Math.round(g.log)} px`);
      }

      // runs and minutes: a minute apart is one run, more is two; someone between, or an event, ends it
      const self = ids[0];
      const base = Date.now() + 3600_000;
      const before = said(la).length;
      await a.page.evaluate(([t, self]) => {
        const hear = (from, text, s) => window.__hear({ from, name: "Sam", text, at: t + s * 1000 });
        hear("other-1", "m1", 0); hear("other-1", "m2", 59); hear("other-1", "m3", 119); // each within a minute of the last
        hear("other-1", "m4", 180); // 61 seconds later
        hear("other-2", "m5", 181); // same name, another seat
        hear(self, "m6", 182); hear(self, "m7", 183);
      }, [base, self]);
      await wait(200);
      const l2 = await layout(a.page);
      const runs = said(l2).slice(before).map((i) => `${i.mine ? ">" : "<"}${i.names.length}:${i.lines.map((x) => x.text).join("+")}`).join(" ");
      check(runs === "<1:m1+m2+m3 <1:m4 <1:m5 >0:m6+m7", `${at}: runs end after a minute, and by the seat, not the name (${runs})`);

      // other people's words are only ever text: in a message and in a name
      {
        const evil = '<img src=x onerror="window.__pwned=1">';
        const got = await a.page.evaluate(async ([evil, t]) => {
          window.__hear({ from: "other-4", name: evil, text: evil, at: t });
          await new Promise((r) => setTimeout(r, 300));
          const g = [...document.querySelectorAll(".chat-group")].pop();
          return { name: g.querySelector(".chat-author").textContent, text: g.querySelector(".chat-text").textContent, made: document.querySelectorAll(".chat-log img").length, pwned: window.__pwned };
        }, [evil, base + 184_000]);
        check((kind === "duet" || got.name === evil) && got.text === evil && got.made === 0 && !got.pwned, `${at}: markup in a message or a name stays words`);
      }

      // a song and its pill
      if (kind !== "radio") {
        await a.page.evaluate(() => window.__ws.send(JSON.stringify({ queue_add: { track: { name: "Pill Song", artists: ["Pill Band"], yt_id: "dQw4w9WgXcQ", duration_ms: 200000 } } })));
        check(await until(() => a.page.evaluate(() => [...document.querySelectorAll(".chat-sys")].some((e) => e.textContent === "Now playing: Pill Song by Pill Band")), 8000), `${at}: a new song is a pill too`);
      }

      // times
      {
        const p = a.page;
        const shown = (i) => p.evaluate((i) => { const l = document.querySelectorAll(".chat-line"); const e = l[i < 0 ? l.length + i : i]; const t = e.querySelector(".chat-time"); const r = t.getBoundingClientRect(); const log = document.querySelector(".chat-log").getBoundingClientRect(); return { on: getComputedStyle(t).opacity === "1", text: t.textContent, in: r.left >= log.left && r.right <= log.right, clear: r.right <= e.getBoundingClientRect().left + 1 || r.left >= e.getBoundingClientRect().right - 1 }; }, i);
        await p.mouse.move(2, 2);
        await p.evaluate(() => document.activeElement?.blur());
        const rest = await shown(-1);
        const h = await p.evaluate(() => document.querySelector(".chat-log").scrollHeight);
        await p.locator(".chat-line").last().hover();
        const hovered = await shown(-1);
        await p.mouse.move(2, 2);
        await p.locator(".chat-line").last().focus();
        const focused = await shown(-1);
        await p.keyboard.press("ArrowUp");
        const up = await shown(-2);
        const stops = await p.evaluate(() => document.querySelectorAll('.chat-line[tabindex="0"]').length);
        check(!rest.on && hovered.on && focused.on && up.on && !(await shown(-1)).on && /\d{1,2}.\d\d/.test(hovered.text) && stops === 1 && h === (await p.evaluate(() => document.querySelector(".chat-log").scrollHeight)), `${at}: a time shows on hover and on focus (${hovered.text}), the arrows move between messages, one tab stop, and nothing moves`);
        check(hovered.in && hovered.clear && up.in && up.clear, `${at}: beside the bubble, inside the chat`);
        await p.evaluate(() => document.activeElement?.blur());
      }

      // keeping up
      {
        const p = a.page;
        const st = () => p.evaluate(() => { const l = document.querySelector(".chat-log"); const j = document.querySelector(".chat-jump"); return { off: Math.round(l.scrollHeight - l.scrollTop - l.clientHeight), top: Math.round(l.scrollTop), jump: !j.hidden && j.getClientRects().length > 0, text: j.textContent, h: j.getBoundingClientRect().height }; });
        const hear = (n, from = "other-3") => p.evaluate(([n, from, t]) => { for (let i = 0; i < n; i++) window.__hear({ from, name: "Lee", text: `line ${i} of ${n}`, at: t + i }); }, [n, from, base + 400_000]);
        await hear(24);
        await wait(200);
        const s1 = await st();
        const back = (px) => p.evaluate((px) => { const l = document.querySelector(".chat-log"); l.scrollTop = l.scrollHeight - l.clientHeight - px; }, px);
        await back(40);
        await wait(150);
        await hear(1);
        await wait(150);
        const s2 = await st();
        await back(60);
        await wait(150);
        const s3 = await st();
        await hear(2);
        await wait(150);
        const s4 = await st();
        if (SHOTS) await p.screenshot({ path: `${SHOTS}/${kind}-${width}-jump.png` });
        check(s1.off <= 1 && !s1.jump && s2.off <= 1 && !s2.jump, `${at}: at the end, and 40 px from it, the chat keeps up (${JSON.stringify([s1, s2].map((s) => [s.off, s.jump]))})`);
        check(s4.top === s3.top && s4.jump && s4.text === "New messages" && s4.h >= (width < 600 ? 44 : 32), `${at}: 60 px from it, it stays where it is and offers "New messages"`);
        await p.locator(".chat-jump").click();
        await wait(150);
        const s5 = await st();
        check(s5.off <= 1 && !s5.jump, `${at}: which goes to the end and is gone`);
        // up where the old ones are dropped: what is being read stays put
        await back(300);
        await wait(150);
        const mark = () => p.evaluate(() => { const l = document.querySelector(".chat-log").getBoundingClientRect(); const e = [...document.querySelectorAll(".chat-line")].find((x) => x.getBoundingClientRect().top >= l.top); (window.__mark = window.__mark || e); return [window.__mark.isConnected, Math.round(window.__mark.getBoundingClientRect().top - l.top), document.querySelectorAll(".chat-line, .chat-sys").length]; });
        const m1 = await mark();
        await hear(25);
        await wait(200);
        const m2 = await mark();
        check(m2[0] && Math.abs(m2[1] - m1[1]) <= 1 && m2[2] === 60, `${at}: sixty are kept, and dropping the oldest does not move what is being read (${m1[1]} and ${m2[1]} px)`);
        // the end stays the end when the chat is put away and taken out again
        await p.locator(".chat-jump").click();
        await wait(100);
        if (!a.phone) {
          await p.locator('[role="tab"]:not(#tab-chat)').first().click();
          // (long ones: sixty are kept, so short ones would leave the chat as tall as it was)
          await p.evaluate((t) => { for (let i = 0; i < 3; i++) window.__hear({ from: "other-5", name: "Lee", text: "a long one ".repeat(20), at: t + i }); }, base + 500_000);
          await p.locator("#tab-chat").click();
          await wait(200);
          const s6 = await st();
          check(s6.off <= 1 && !s6.jump, `${at}: back from another tab, the newest message is in view`);
        }
        // and when the chat gets shorter, as the phone's keyboard or a smaller window makes it
        const size = p.viewportSize();
        const tall = () => p.evaluate(() => document.querySelector(".chat-log").clientHeight);
        const h1 = await tall();
        await p.setViewportSize({ width: size.width, height: size.height - 220 });
        await wait(250);
        const s7 = await st();
        const h2 = await tall();
        await p.setViewportSize(size);
        await wait(250);
        const s8 = await st();
        check(h2 < h1 - 40 && s7.off <= 1 && !s7.jump && s8.off <= 1 && !s8.jump, `${at}: the chat made shorter (${h1} to ${h2} px) and tall again is still at the end (${s7.off}, ${s8.off})`);
      }

      // reading it, in every theme
      {
        const p = a.page;
        await p.evaluate(([t, self]) => { for (const [from, name, text] of [["other-9", "Wren", "words on the left"], [self, "Sam", "words on the right"]]) window.__hear({ from, name, text, at: t }); window.__chatLog = document.querySelector(".chat-log"); }, [base + 900_000, self]);
        if (kind === "party") await p.evaluate(() => { for (let i = 0; i < 12; i++) window.__hear({ from: "hue", name: "Hue", text: "x", at: Date.now() + 2e6 + i * 70_000 }); const g = [...document.querySelectorAll(".chat-group:not(.mine)")].slice(-12); g.forEach((e, i) => (e.className = `chat-group who-${i}`)); });
        // the pill in view as well
        await p.evaluate(() => { const l = document.querySelector(".chat-log"); const s = document.createElement("p"); s.className = "chat-sys"; s.textContent = "Skipped by vote."; l.append(s); for (const t of l.querySelectorAll(".chat-time")) t.style.opacity = "1"; });
        const bad = [];
        const seen = [];
        for (const t of THEMES) {
          await p.evaluate((id) => (id === "midnight" ? document.documentElement.removeAttribute("data-theme") : (document.documentElement.dataset.theme = id)), t.id);
          await wait(250);
          let low = 99;
          for (const sel of [".chat-author", ".chat-line .chat-text", ".mine .chat-text", ".chat-sys", ".chat-time", ".chat-group > .av"]) {
            const [n, worst] = await worstContrast(p, sel);
            low = Math.min(low, worst);
            if (!n || worst < 4.5) bad.push(`${t.id} ${sel} ${n ? worst.toFixed(2) : "not seen"}`);
          }
          seen.push(`${t.id} ${low.toFixed(1)}`);
          if (SHOTS && kind !== "radio") await p.screenshot({ path: `${SHOTS}/${kind}-${width}-theme-${t.id}.png` });
        }
        check(bad.length === 0, `${at}: names, words, pills, times and faces are at least 4.5:1 in all ${THEMES.length} themes (worst: ${seen.join(", ")})${bad.length ? " LOW: " + bad.join("; ") : ""}`);
      }
      for (const v of people) await v.ctx.close();
      if (kind === "duet") (await stack.stop(), (stack = await startStack())); // the same two are not matched twice in a row
    }
  }
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join("; ")})`);
} catch (err) {
  failed++;
  console.error("FAIL threw", err);
} finally {
  await browser.close();
  await stack.stop();
}
console.log(`\nlive chat: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
