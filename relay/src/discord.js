// "/discord/…": the Discord profile widget (Discord's game stats widget), for the
// listeners who connect it. The relay only does the parts that need the app's own
// secrets (Worker secrets, never in the repo): DISCORD_CLIENT_SECRET to trade Discord's
// sign-in code for the listener's tokens, refresh and give them back; and
// DISCORD_BOT_TOKEN to write the widget's figures. It keeps nothing and writes nothing
// down: the tokens go straight back to the listener's noobify, which keeps them
// sealed, and the figures straight on to Discord.
//
//   GET  /discord/connect?state=…  on to Discord's sign-in (from noobify's Connect)
//   GET  /discord/connect          the sign-in started from Discord's side: says to
//                                  connect from noobify, with a button that does
//   GET  /discord/callback         where Discord comes back: "Back to noobify" hands
//                                  the code (or the refusal) to noobify
//   POST /discord/token            {code} → {access_token, refresh_token, expires_in}
//   POST /discord/refresh          {refresh_token} → the same
//   POST /discord/revoke           {token} → {}
//   POST /discord/widget           {access_token, id, profile} → {}: the figures, on the
//                                  profile of whoever the token is (and only theirs)
//   POST /discord/widget/remove    {access_token, id} → {}: the widget taken off
//
// Errors are {error: "expired" | "revoked" | "refused" | "failed" | …}, never
// Discord's own words.

import { LOGO, GET } from "./page.js";

const API = "https://discord.com/api/v10";
const AUTHORIZE = "https://discord.com/oauth2/authorize";
const STATE = /^[A-Za-z0-9_-]{16,64}$/;
const CODE = /^[A-Za-z0-9_-]{8,128}$/;
const TOKEN = /^[A-Za-z0-9._~+/=-]{8,512}$/;

const escape = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

// Where Discord sends the browser back: this relay's own, as registered with Discord
// (one for each address the relay answers on).
const callback = (url) => `${url.origin}/discord/callback`;

export async function discord(request, env, url) {
  const route = url.pathname.slice("/discord/".length);
  if (request.method === "GET" && route === "connect") return connect(url, env);
  if (request.method === "GET" && route === "callback") return callbackPage(url);
  if (request.method === "POST" && ["token", "refresh", "revoke"].includes(route)) {
    if (!(await allowed(env, request))) {
      return answer({ error: "busy" }, 429);
    }
    return trade(route, request, env, url);
  }
  if (request.method === "POST" && (route === "widget" || route === "widget/remove")) {
    if (!(await allowed(env, request))) {
      return answer({ error: "busy" }, 429);
    }
    return widget(route === "widget/remove", request, env);
  }
  return new Response("not here\n", { status: 404 });
}

// Discord's limits on a widget's data (see Discord's application identity profile).
const MOST_BYTES = 10240;
const MOST_FIELDS = 30;
const MOST_CHARS = 100;

// Whether `profile` is a widget's figures Discord takes: {username?, data: {primary?,
// dynamic?}}, within its limits. Checked here too, so nothing else goes on with the
// bot token.
function fits(profile) {
  if (!profile || typeof profile !== "object" || Array.isArray(profile)) return false;
  if (profile.username !== undefined && (typeof profile.username !== "string" || profile.username.length > 1024)) return false;
  const data = profile.data;
  if (!data || typeof data !== "object" || Array.isArray(data) || JSON.stringify(data).length > MOST_BYTES) return false;
  if (Object.keys(data).some((k) => k !== "primary" && k !== "dynamic")) return false;
  const primary = data.primary ?? {};
  if (typeof primary !== "object" || Array.isArray(primary)) return false;
  for (const value of Object.values(primary)) {
    if (typeof value === "string" ? value.length > MOST_CHARS : typeof value === "number" ? !Number.isFinite(value) : !(value && typeof value.url === "string")) return false;
  }
  const dynamic = data.dynamic ?? [];
  if (!Array.isArray(dynamic) || dynamic.length > MOST_FIELDS) return false;
  return dynamic.every(
    (f) =>
      f &&
      typeof f.name === "string" &&
      f.name.length > 0 &&
      f.name.length <= MOST_CHARS &&
      ((f.type === 1 && typeof f.value === "string" && f.value.length <= MOST_CHARS) ||
        (f.type === 2 && typeof f.value === "number" && Number.isFinite(f.value)) ||
        (f.type === 3 && f.value && typeof f.value.url === "string" && f.value.url.startsWith("https://") && f.value.url.length <= 2048)),
  );
}

// The figures written to (or the widget taken off) the profile of the listener whose
// token it is: Discord says who that is, so nobody writes to anyone else's.
async function widget(remove, request, env) {
  let body;
  try {
    body = await request.json();
  } catch {
    return answer({ error: "bad request" }, 400);
  }
  if (!body || typeof body.access_token !== "string" || !TOKEN.test(body.access_token) || typeof body.id !== "string" || !STATE.test(body.id) || (!remove && !fits(body.profile))) {
    return answer({ error: "bad request" }, 400);
  }
  if (!env.DISCORD_CLIENT_ID || !env.DISCORD_BOT_TOKEN) {
    return answer({ error: "not set up" }, 503);
  }
  const ask = async (path, init) => {
    try {
      return await fetch(`${API}${path}`, { ...init, headers: { "user-agent": "noobify-relay", ...init.headers }, signal: AbortSignal.timeout(10000) });
    } catch {
      return null;
    }
  };
  // Whose the token is, and for what: Discord's word on this authorization. A token
  // given to another app, or without the leave to write the widget, goes no further
  // (the bot token would otherwise write for it all the same).
  const me = await ask("/oauth2/@me", { headers: { authorization: `Bearer ${body.access_token}` } });
  if (!me) return answer({ error: "failed" }, 502);
  if (me.status === 401) return answer({ error: "revoked" }, 401);
  let auth = {};
  try {
    auth = await me.json();
  } catch {}
  const app = env.DISCORD_CLIENT_ID;
  if (!me.ok || !auth || typeof auth !== "object") return answer({ error: "failed" }, 502);
  if (!auth.application || String(auth.application.id) !== String(app)) return answer({ error: "revoked" }, 401);
  if (!Array.isArray(auth.scopes) || !auth.scopes.includes("application_identities.write")) return answer({ error: "revoked" }, 401);
  const user = auth.user || {};
  if (typeof user.id !== "string" || !/^[0-9]{1,24}$/.test(user.id)) return answer({ error: "failed" }, 502);
  const bot = { authorization: `Bot ${env.DISCORD_BOT_TOKEN}`, "content-type": "application/json" };
  const done = remove
    ? // (A widget written by noobify alone is Discord's identity "NONE": see its docs.)
      await ask(`/users/${user.id}/application-identities/${app}/NONE/${body.id}/delete`, { method: "POST", headers: bot, body: "{}" })
    : await ask(`/applications/${app}/users/${user.id}/identities/${body.id}/profile`, {
        method: "PATCH",
        headers: bot,
        body: JSON.stringify(body.profile.username === undefined ? { data: body.profile.data } : { username: body.profile.username, data: body.profile.data }),
      });
  if (!done) return answer({ error: "failed" }, 502);
  if (done.ok || (remove && done.status === 404)) return answer({}, 200);
  // Without the listener's leave (taken back, or never given): connecting again asks it.
  // (A 401 is the bot token's own: the relay's to mend, not the listener's, so "failed".)
  if (done.status === 403) return answer({ error: "revoked" }, 401);
  if (done.status === 400 || done.status === 404 || done.status === 409) return answer({ error: "refused" }, done.status === 409 ? 409 : 400);
  return answer({ error: "failed" }, 502);
}

// Whether the address this came from may ask again now (Cloudflare's rate limit, by
// address, which it counts and forgets: nothing is kept here). Without it set up (a
// test, `wrangler dev`), it may.
async function allowed(env, request) {
  const from = request.headers.get("CF-Connecting-IP");
  if (!env.TOKENS || !from) return true;
  try {
    return (await env.TOKENS.limit({ key: from })).success;
  } catch {
    return true;
  }
}

function connect(url, env) {
  const state = url.searchParams.get("state") || "";
  if (!STATE.test(state)) {
    // Started from Discord's side: noobify starts it, with a state of its own.
    return page({
      title: "Connect noobify",
      text: "Open noobify on your PC, then go to <b>Settings → Discord profile widget → Connect</b>. Or press the button: noobify opens and starts it.",
      button: ["Connect in noobify", "noobify://discord?connect"],
      open: false,
    });
  }
  const to = new URL(AUTHORIZE);
  to.search = new URLSearchParams({
    client_id: env.DISCORD_CLIENT_ID,
    response_type: "code",
    scope: "identify application_identities.write",
    redirect_uri: callback(url),
    state,
    prompt: "consent",
  }).toString();
  return Response.redirect(to.href, 302);
}

function callbackPage(url) {
  const state = url.searchParams.get("state") || "";
  const code = url.searchParams.get("code") || "";
  const error = url.searchParams.get("error") || "";
  if (!STATE.test(state)) {
    return page({ title: "Something went wrong", text: "This Discord sign-in didn't start in noobify. Open noobify, then go to <b>Settings → Discord profile widget → Connect</b>.", open: false });
  }
  if (error || !CODE.test(code)) {
    const denied = error === "access_denied";
    return page({
      title: denied ? "Not connected" : "Something went wrong",
      text: denied ? "You didn't allow noobify, so nothing was connected." : "Discord couldn't finish the sign-in. Try Connect again in noobify.",
      button: ["Back to noobify", `noobify://discord?error=${denied ? "access_denied" : "failed"}&state=${state}`],
      open: true,
    });
  }
  return page({
    title: "Almost there",
    text: "Go back to noobify to finish connecting. Your listening stats then show on your Discord profile.",
    button: ["Back to noobify", `noobify://discord?code=${code}&state=${state}`],
    open: true,
  });
}

// The code (or refresh token) traded with Discord, the app's secret added here.
async function trade(route, request, env, url) {
  let body;
  try {
    body = await request.json();
  } catch {
    return answer({ error: "bad request" }, 400);
  }
  const given = route === "token" ? body.code : route === "refresh" ? body.refresh_token : body.token;
  if (typeof given !== "string" || !(route === "token" ? CODE : TOKEN).test(given)) {
    return answer({ error: "bad request" }, 400);
  }
  if (!env.DISCORD_CLIENT_ID || !env.DISCORD_CLIENT_SECRET) {
    return answer({ error: "not set up" }, 503);
  }
  const form = new URLSearchParams({ client_id: env.DISCORD_CLIENT_ID, client_secret: env.DISCORD_CLIENT_SECRET });
  if (route === "token") {
    form.set("grant_type", "authorization_code");
    form.set("code", given);
    form.set("redirect_uri", callback(url));
  } else if (route === "refresh") {
    form.set("grant_type", "refresh_token");
    form.set("refresh_token", given);
  } else {
    form.set("token", given);
    form.set("token_type_hint", "refresh_token");
  }
  let reply;
  try {
    reply = await fetch(`${API}/oauth2/token${route === "revoke" ? "/revoke" : ""}`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded", "user-agent": "noobify-relay" },
      body: form,
      signal: AbortSignal.timeout(10000),
    });
  } catch {
    return answer({ error: "failed" }, 502);
  }
  if (route === "revoke") {
    return answer({}, reply.ok ? 200 : 502);
  }
  let got = {};
  try {
    got = await reply.json();
  } catch {}
  if (reply.ok && typeof got.access_token === "string" && typeof got.refresh_token === "string") {
    // Only what noobify needs, passed on and forgotten.
    return answer({ access_token: got.access_token, refresh_token: got.refresh_token, expires_in: Number(got.expires_in) || 3600, scope: String(got.scope || "") }, 200);
  }
  if (reply.status === 400 && got.error === "invalid_grant") {
    return answer({ error: route === "token" ? "expired" : "revoked" }, 400);
  }
  if (reply.status === 400 || reply.status === 401) {
    return answer({ error: "refused" }, 400);
  }
  return answer({ error: "failed" }, 502);
}

const answer = (v, status) =>
  new Response(JSON.stringify(v), { status, headers: { "content-type": "application/json", "cache-control": "no-store", "referrer-policy": "no-referrer" } });

// A page in the look of the song pages: a card with what happened and one button.
// `open`: noobify is opened at once (as the song pages do), the button there for when
// it doesn't.
function page({ title, text, button, open }) {
  const nonce = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  const link = button ? button[1] : "";
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${escape(title)} · noobify</title>
<meta name="theme-color" content="#0d0c12">
<meta name="robots" content="noindex">
<link rel="icon" href="${LOGO}">
<style>
:root{--bg:#0d0c12;--card:rgba(22,20,30,.78);--line:rgba(255,255,255,.08);--text:#f4f3f8;--dim:#a19fb2;--faint:#6f6d80;--a1:#b48cff;--a2:#6fc8ff}
*{box-sizing:border-box}
html,body{margin:0;min-height:100%}
body{background:var(--bg);color:var(--text);font:15px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;-webkit-font-smoothing:antialiased;overflow-x:hidden}
.glow{position:fixed;inset:-20%;background:radial-gradient(40% 35% at 30% 30%,rgba(180,140,255,.5),transparent),radial-gradient(40% 35% at 70% 60%,rgba(111,200,255,.4),transparent);filter:blur(60px);opacity:.5;z-index:0}
.wrap{position:relative;z-index:1;min-height:100vh;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:32px 16px 24px;gap:14px}
.card{width:100%;max-width:440px;background:var(--card);backdrop-filter:blur(24px);-webkit-backdrop-filter:blur(24px);border:1px solid var(--line);border-radius:22px;padding:26px 24px 22px;box-shadow:0 30px 80px rgba(0,0,0,.45)}
.brand{display:flex;align-items:center;gap:9px;font-weight:700;font-size:14px;letter-spacing:.01em;color:var(--text);text-decoration:none}
.brand img{width:24px;height:24px;border-radius:7px}
.eyebrow{margin-top:20px;font-size:12px;font-weight:600;letter-spacing:.06em;text-transform:uppercase;color:var(--a1)}
h1{font-size:21px;line-height:1.25;margin:6px 0 8px}
p{color:var(--dim);margin:0 0 18px}
p b{color:var(--text);font-weight:600}
.btn{display:flex;align-items:center;justify-content:center;gap:9px;width:100%;padding:13px 16px;border-radius:999px;text-decoration:none;font-weight:650;font-size:15px;border:0;cursor:pointer;transition:transform .12s,filter .12s;background:linear-gradient(135deg,var(--a1),var(--a2));color:#14121c}
.btn:hover{filter:brightness(1.08)}.btn:active{transform:scale(.98)}
.small{margin-top:14px;font-size:13px;text-align:center}
.small a{color:var(--dim)}
footer{color:var(--faint);font-size:12px;text-align:center;max-width:440px}
</style></head><body>
<div class="glow"></div>
<div class="wrap">
<main class="card">
<a class="brand" href="${GET}"><img src="${LOGO}" alt="">noobify</a>
<div class="eyebrow">Discord connection</div>
<h1>${escape(title)}</h1>
<p>${text}</p>
${button ? `<a class="btn" href="${escape(link)}">${escape(button[0])}</a>` : ""}
<div class="small"><a href="${GET}">What is noobify?</a></div>
</main>
<footer>noobify keeps your stats on your PC. This page keeps nothing.</footer>
</div>
${open && link ? `<script nonce="${nonce}">if (/Windows/.test(navigator.userAgent)) location.href = ${JSON.stringify(link)};</script>` : ""}
</body></html>`;
  return new Response(html, {
    headers: {
      "content-type": "text/html; charset=utf-8",
      // The code is the listener's alone: never kept by a cache, never passed on.
      "cache-control": "no-store",
      "content-security-policy": `default-src 'none'; img-src https://raw.githubusercontent.com; style-src 'unsafe-inline'; script-src 'nonce-${nonce}'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`,
      "x-content-type-options": "nosniff",
      "x-frame-options": "DENY",
      "referrer-policy": "no-referrer",
    },
  });
}
