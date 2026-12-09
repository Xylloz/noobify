// The Discord profile widget's routes (src/discord.js), with Discord itself a
// stand-in: nothing here reaches the network. Checks the way on to Discord's sign-in,
// the page Discord comes back to, the trades with the app's secret added, Discord's
// refusals told plainly, and that nothing but what noobify needs is passed on:
//   node test-discord.mjs
import { discord } from "./src/discord.js";
import { DEVICES, visit } from "./fake-browser.mjs";

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};

const site = "https://relay.example";
const env = { DISCORD_CLIENT_ID: "1573427918020026541", DISCORD_CLIENT_SECRET: "fake-client-secret", DISCORD_BOT_TOKEN: "fake-bot-token" };
const STATE = "st4te-made-by-noobify_0123";

// What Discord is asked, and how it answers next (by what it was asked).
let asked = [];
let discordSays = () => new Response("{}", { status: 500 });
globalThis.fetch = async (url, init) => {
  if (!String(url).startsWith("https://discord.com/")) throw new Error(`reached ${url}`);
  const headers = new Headers(init.headers);
  asked.push({ url: String(url), method: init.method || "GET", auth: headers.get("authorization"), body: String(init.body ?? ""), form: new URLSearchParams(String(init.body ?? "")) });
  return discordSays(String(url), init);
};

const get = (path, e = env) => discord(new Request(site + path), e, new URL(site + path));
const post = (path, body, e = env, headers = {}) =>
  discord(new Request(site + path, { method: "POST", body: typeof body === "string" ? body : JSON.stringify(body), headers }), e, new URL(site + path));
const links = (html) => [...html.matchAll(/href="([^"]*)"/g)].map((m) => m[1].replaceAll("&#38;", "&"));

{
  const answer = await get(`/discord/connect?state=${STATE}`);
  check(answer.status === 302, "Connect goes on to Discord");
  const to = new URL(answer.headers.get("location"));
  check(to.origin + to.pathname === "https://discord.com/oauth2/authorize", "to its sign-in");
  check(to.searchParams.get("client_id") === env.DISCORD_CLIENT_ID && to.searchParams.get("response_type") === "code", "for noobify's app, for a code");
  check(to.searchParams.get("scope") === "identify application_identities.write", "asking for the name and the widget only");
  check(to.searchParams.get("redirect_uri") === `${site}/discord/callback` && to.searchParams.get("state") === STATE, "coming back here, with noobify's state");
  check(!answer.headers.get("location").includes("fake-client-secret"), "never with the secret");
}

{
  const answer = await get("/discord/connect");
  const html = await answer.text();
  check(answer.status === 200 && html.includes("Settings → Discord profile widget → Connect"), "a sign-in started from Discord says where to connect");
  check(links(html).includes("noobify://discord?connect"), "with a button that starts it in noobify");
  check(!html.includes("<script"), "which isn't pressed for them");
  check((await get("/discord/connect?state=short")).status === 200, "a state that isn't noobify's is the same page");
}

{
  const answer = await get(`/discord/callback?code=Abc123defGhi&state=${STATE}`);
  const html = await answer.text();
  check(answer.status === 200 && links(html).includes(`noobify://discord?code=Abc123defGhi&state=${STATE}`), "Discord's code goes back to noobify");
  check(html.includes('location.href = "noobify://discord?code=Abc123defGhi'), "at once on a desktop");
  // Every desktop noobify runs on is taken back to it; a phone or tablet is left on the page.
  const link = `noobify://discord?code=Abc123defGhi&state=${STATE}`;
  for (const device of DEVICES) {
    check(visit(html, device).opened === (device.desktop ? link : null), `${device.name}: ${device.desktop ? "noobify is opened with the code" : "nothing is opened"}`);
  }
  check(!html.includes("/Windows/"), "by the same check as every other page, not for Windows alone");
  check(answer.headers.get("cache-control") === "no-store" && answer.headers.get("referrer-policy") === "no-referrer", "kept by no cache, passed on to no one");
  check(/script-src 'nonce-[^']+'/.test(answer.headers.get("content-security-policy")), "and the page runs nothing else");
}

{
  const html = await (await get(`/discord/callback?error=access_denied&error_description=The+resource+owner+denied&state=${STATE}`)).text();
  check(html.includes("You didn&#39;t allow noobify") || html.includes("You didn't allow noobify"), "said no on Discord: told plainly");
  check(links(html).includes(`noobify://discord?error=access_denied&state=${STATE}`), "and noobify is told too");
  check(!html.includes("resource owner"), "never in Discord's words");
  const odd = await (await get(`/discord/callback?code=a%22onload%3D&state=${STATE}`)).text();
  check(odd.includes("noobify://discord?error=failed") && !odd.includes("onload"), "a code that isn't one goes nowhere");
  const stranger = await (await get("/discord/callback?code=Abc123defGhi&state=x")).text();
  check(!stranger.includes("Abc123defGhi") && !stranger.includes("<script"), "nor one for a sign-in noobify didn't start");
}

{
  asked = [];
  discordSays = () => Response.json({ access_token: "fake-access", refresh_token: "fake-refresh", expires_in: 604800, scope: "identify application_identities.write", token_type: "Bearer", id_token: "extra" });
  const answer = await post("/discord/token", { code: "Abc123defGhi" });
  const got = await answer.json();
  check(answer.status === 200 && got.access_token === "fake-access" && got.refresh_token === "fake-refresh" && got.expires_in === 604800, "a code is traded for the tokens");
  check(got.id_token === undefined && got.token_type === undefined, "and only what noobify needs is passed on");
  check(answer.headers.get("cache-control") === "no-store", "never cached");
  const form = asked[0].form;
  check(asked[0].url === "https://discord.com/api/v10/oauth2/token", "asked of Discord's token endpoint");
  check(form.get("grant_type") === "authorization_code" && form.get("code") === "Abc123defGhi" && form.get("redirect_uri") === `${site}/discord/callback`, "for the code, as it was given");
  check(form.get("client_id") === env.DISCORD_CLIENT_ID && form.get("client_secret") === "fake-client-secret", "with the app's secret added here");
}

{
  asked = [];
  discordSays = () => Response.json({ access_token: "fake-access-2", refresh_token: "fake-refresh-2", expires_in: 604800 });
  const got = await (await post("/discord/refresh", { refresh_token: "fake-refresh" })).json();
  check(got.access_token === "fake-access-2" && asked[0].form.get("grant_type") === "refresh_token" && asked[0].form.get("refresh_token") === "fake-refresh", "a refresh works the same way");
  discordSays = () => Response.json({ error: "invalid_grant", error_description: "Invalid refresh token" }, { status: 400 });
  let answer = await post("/discord/refresh", { refresh_token: "fake-refresh" });
  check(answer.status === 400 && (await answer.json()).error === "revoked", "a refresh token taken back says so");
  answer = await post("/discord/token", { code: "Abc123defGhi" });
  check(answer.status === 400 && (await answer.json()).error === "expired", "a code used or run out says so");
  discordSays = () => new Response("<html>oops</html>", { status: 503 });
  answer = await post("/discord/token", { code: "Abc123defGhi" });
  check(answer.status === 502 && JSON.stringify(await answer.json()) === '{"error":"failed"}', "Discord down: failed, in a word");
  discordSays = () => {
    throw new Error("unreachable");
  };
  check((await post("/discord/token", { code: "Abc123defGhi" })).status === 502, "Discord unreachable: the same");
}

{
  asked = [];
  discordSays = () => new Response("", { status: 200 });
  const answer = await post("/discord/revoke", { token: "fake-refresh" });
  check(answer.status === 200 && asked[0].url === "https://discord.com/api/v10/oauth2/token/revoke" && asked[0].form.get("token") === "fake-refresh", "a sign-in is given back");
}

{
  asked = [];
  for (const [path, body] of [
    ["/discord/token", "not json"],
    ["/discord/token", {}],
    ["/discord/token", { code: "a b" }],
    ["/discord/token", { code: "x".repeat(200) }],
    ["/discord/refresh", { refresh_token: 12 }],
    ["/discord/revoke", { token: "" }],
  ]) {
    check((await post(path, body)).status === 400, `a request that isn't one is turned away (${path} ${JSON.stringify(body)})`);
  }
  check(asked.length === 0, "without asking Discord");
  const bare = await post("/discord/token", { code: "Abc123defGhi" }, { DISCORD_CLIENT_ID: env.DISCORD_CLIENT_ID });
  check(bare.status === 503 && asked.length === 0, "without the secret set, nothing is asked");
  const busy = { ...env, TOKENS: { limit: async () => ({ success: false }) } };
  check((await post("/discord/token", { code: "Abc123defGhi" }, busy, { "CF-Connecting-IP": "203.0.113.5" })).status === 429, "too many from one address wait");
  check((await get("/discord/token")).status === 404 && (await post("/discord/connect", {})).status === 404, "each route answers its own method only");
}

// ---- The widget ----

const ID = "noobify-profile-id_0123456";
const profile = {
  username: "Kim",
  data: {
    primary: { playtime_hours: 321.4 },
    dynamic: [
      { type: 1, name: "top_artist", value: "Ana" },
      { type: 2, name: "hours_month", value: 12.5 },
      { type: 3, name: "top_artist_cover", value: { url: "https://i.scdn.co/image/a" } },
    ],
  },
};
// Discord, as the widget asks it: who the token is, then the write.
const widgetSays = (me, write) => (url) => (url.endsWith("/oauth2/@me") ? me() : write());
const authOf = (app, scopes) => () => Response.json({ application: { id: app }, scopes, expires: "2026-12-01T00:00:00Z", user: { id: "80351110224678912", username: "kim_l" } });
const isKim = authOf(env.DISCORD_CLIENT_ID, ["identify", "application_identities.write"]);

{
  asked = [];
  discordSays = widgetSays(isKim, () => new Response(null, { status: 201 }));
  const answer = await post("/discord/widget", { access_token: "fake-access", id: ID, profile });
  check(answer.status === 200, "the figures go on the profile");
  check(asked[0].url === "https://discord.com/api/v10/oauth2/@me" && asked[0].auth === "Bearer fake-access", "of whoever the listener's token says they are");
  check(asked[1].url === `https://discord.com/api/v10/applications/${env.DISCORD_CLIENT_ID}/users/80351110224678912/identities/${ID}/profile`, "to that listener's widget, by noobify's id for it");
  check(asked[1].method === "PATCH" && asked[1].auth === "Bot fake-bot-token", "written with the bot token");
  check(JSON.stringify(JSON.parse(asked[1].body)) === JSON.stringify(profile), "as noobify sent them, nothing else");
  check(!asked[1].body.includes("fake-access"), "never with the listener's token");
  discordSays = widgetSays(isKim, () => new Response(null, { status: 204 }));
  check((await post("/discord/widget", { access_token: "fake-access", id: ID, profile })).status === 200, "and again, as they change");
}

{
  discordSays = widgetSays(() => Response.json({ message: "401: Unauthorized" }, { status: 401 }), () => new Response(null, { status: 204 }));
  asked = [];
  let answer = await post("/discord/widget", { access_token: "fake-access", id: ID, profile });
  check(answer.status === 401 && (await answer.json()).error === "revoked" && asked.length === 1, "a token Discord turns down writes nothing, and says so");
  // A token given to another app, or without the widget's leave, never reaches the bot.
  for (const [what, says] of [["another app's token", authOf("999999999999999999", ["identify", "application_identities.write"])], ["a token without the widget's leave", authOf(env.DISCORD_CLIENT_ID, ["identify"])], ["a token Discord says no scopes of", () => Response.json({ application: { id: env.DISCORD_CLIENT_ID }, user: { id: "80351110224678912" } })]]) {
    discordSays = widgetSays(says, () => new Response(null, { status: 204 }));
    asked = [];
    answer = await post("/discord/widget", { access_token: "fake-access", id: ID, profile });
    check(answer.status === 401 && (await answer.json()).error === "revoked" && asked.length === 1, `${what}: nothing written with the bot token`);
  }
  discordSays = widgetSays(isKim, () => Response.json({ message: "Missing Access", code: 50001 }, { status: 403 }));
  answer = await post("/discord/widget", { access_token: "fake-access", id: ID, profile });
  check(answer.status === 401 && (await answer.json()).error === "revoked", "nor does one without the widget's leave");
  discordSays = widgetSays(isKim, () => Response.json({ message: "401: Unauthorized" }, { status: 401 }));
  answer = await post("/discord/widget", { access_token: "fake-access", id: ID, profile });
  check(answer.status === 502, "a bot token Discord turns down is the relay's failing, not the listener's");
  discordSays = widgetSays(isKim, () => Response.json({ message: "Provider user ID does not match existing identity record" }, { status: 409 }));
  answer = await post("/discord/widget", { access_token: "fake-access", id: ID, profile });
  const said = await answer.json();
  check(answer.status === 409 && said.error === "refused" && !JSON.stringify(said).includes("Provider"), "Discord saying no: refused, in a word");
  discordSays = widgetSays(isKim, () => {
    throw new Error("unreachable");
  });
  check((await post("/discord/widget", { access_token: "fake-access", id: ID, profile })).status === 502, "Discord unreachable: failed");
}

{
  asked = [];
  const long = "x".repeat(101);
  const field = (f) => ({ ...profile, data: { dynamic: [f] } });
  for (const [what, p] of [
    ["no data", { username: "Kim" }],
    ["data that isn't", { data: [] }],
    ["something besides primary and dynamic", { data: { extra: 1 } }],
    ["a word over 100 characters", field({ type: 1, name: "top_song", value: long })],
    ["a name over 100 characters", field({ type: 2, name: long, value: 1 })],
    ["a number that isn't", field({ type: 2, name: "n", value: "12" })],
    ["a cover not on the web", field({ type: 3, name: "c", value: { url: "file:///C:/x.jpg" } })],
    ["a kind Discord doesn't know", field({ type: 9, name: "n", value: 1 })],
    ["over 30 fields", { data: { dynamic: Array.from({ length: 31 }, (_, i) => ({ type: 2, name: `n${i}`, value: i })) } }],
    ["over 10 KB", { data: { dynamic: Array.from({ length: 30 }, (_, i) => ({ type: 3, name: `c${i}`, value: { url: `https://e.com/${"y".repeat(400)}` } })) } }],
  ]) {
    check((await post("/discord/widget", { access_token: "fake-access", id: ID, profile: p })).status === 400, `turned away: ${what}`);
  }
  check((await post("/discord/widget", { access_token: "fake-access", id: "short", profile })).status === 400, "turned away: an id that isn't noobify's");
  check((await post("/discord/widget", { id: ID, profile })).status === 400, "turned away: no token");
  check(asked.length === 0, "all without asking Discord");
  const { DISCORD_BOT_TOKEN, ...bare } = env;
  check((await post("/discord/widget", { access_token: "fake-access", id: ID, profile }, bare)).status === 503 && asked.length === 0, "without the bot token set, nothing is asked");
}

{
  asked = [];
  discordSays = widgetSays(isKim, () => new Response(null, { status: 204 }));
  const answer = await post("/discord/widget/remove", { access_token: "fake-access", id: ID });
  check(answer.status === 200, "the widget is taken off");
  check(asked[1].url === `https://discord.com/api/v10/users/80351110224678912/application-identities/${env.DISCORD_CLIENT_ID}/NONE/${ID}/delete` && asked[1].method === "POST" && asked[1].auth === "Bot fake-bot-token", "that listener's, with the bot token");
  discordSays = widgetSays(isKim, () => Response.json({ message: "Unknown" }, { status: 404 }));
  check((await post("/discord/widget/remove", { access_token: "fake-access", id: ID })).status === 200, "one already gone is gone");
}

console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exit(failed ? 1 : 0);
