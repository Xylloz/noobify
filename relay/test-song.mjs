// The pages a song link opens, made with no network at all (the covers Spotify and
// Deezer are asked for are answered here): "/song", a song shared from noobify's song
// menu, and "/play" beside it. Checks a song shown and played, a link missing what it
// needs, a link made to run something or lead somewhere else, a very long one, and a
// song from somewhere the page doesn't know; and a party's own page ("/p/<door>"), its
// invite link, showing what the party plays now, and "/play" at a party's door doing so
// too:
//   node test-song.mjs
import { playPage, sharedPage, partyPage, GET, LOGO } from "./src/page.js";
import worker from "./src/index.js";
import { DEVICES, visit } from "./fake-browser.mjs";

globalThis.fetch = async (url) => new Response(JSON.stringify({ thumbnail_url: "https://i.scdn.co/image/abc", album: { cover_xl: "https://cdn-images.dzcdn.net/x.jpg" } }), { status: String(url).includes("nothing") ? 404 : 200 });

let failed = 0;
const check = (ok, what) => {
  console.log(ok ? "ok  " : "FAIL", what);
  if (!ok) failed++;
};
const site = "https://relay.example";
const song = async (q) => sharedPage(new URL(`${site}/song?${q}`));
const body = async (q) => {
  const answer = await song(q);
  return { answer, html: answer.status === 200 ? await answer.text() : "" };
};
// Every link on the page, as the browser reads them.
const links = (html) => [...html.matchAll(/href="([^"]*)"/g)].map((m) => m[1].replaceAll("&#38;", "&").replaceAll("&#39;", "'"));

{
  const { answer, html } = await body(`u=spotify:track:4uLU6hMCjMI75M1A2tKUQC&t=${encodeURIComponent("Let's Groove")}&a=${encodeURIComponent("Earth, Wind & Fire")}`);
  check(answer.status === 200, "a shared song is a page");
  check(html.includes("<h1>Let&#39;s Groove</h1>") && html.includes("Earth, Wind &#38; Fire"), "with its title and artist");
  check(html.includes('src="https://i.scdn.co/image/abc"'), "and its cover");
  const all = links(html);
  check(all.includes("noobify://play?u=spotify%3Atrack%3A4uLU6hMCjMI75M1A2tKUQC&t=Let's%20Groove&a=Earth%2C%20Wind%20%26%20Fire"), "it plays in noobify");
  check(html.includes('location.href = "noobify://play?u=spotify%3Atrack%3A4uLU6hMCjMI75M1A2tKUQC'), "which is opened at once on a desktop");
  check(all.includes("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"), "it is itself on Spotify");
  check(all.includes("https://www.youtube.com/results?search_query=Earth%2C%20Wind%20%26%20Fire%20Let's%20Groove"), "and searched for on YouTube");
  for (const where of ["https://soundcloud.com/search/sounds?q=", "https://www.deezer.com/search/", "https://music.apple.com/search?term="]) {
    check(all.some((l) => l.startsWith(where)), `and on ${where.split("/")[2]}`);
  }
  check(all.includes(`${site}/`) && !all.some((l) => l.includes("#download") || l.startsWith(`${site}/download`)), "noobify can be had from it: by the landing page, never the setup straight away");
  check(!all.some((l) => l.startsWith("noobify://along")), "and nobody's party is offered");
  const csp = answer.headers.get("content-security-policy");
  const nonce = csp.match(/'nonce-([^']+)'/)?.[1];
  check(nonce && html.includes(`<script nonce="${nonce}">`) && (html.match(/<script/g) || []).length === 1, "its one script runs by the page's nonce");
  check(csp.includes("default-src 'none'") && csp.includes("frame-ancestors 'none'") && answer.headers.get("referrer-policy") === "strict-origin-when-cross-origin" && answer.headers.get("x-frame-options") === "DENY" && answer.headers.get("x-content-type-options") === "nosniff", "with the page's headers");
}
{
  const { html } = await body("u=youtube:dQw4w9WgXcQ&t=Never&a=Rick");
  check(links(html).includes("https://www.youtube.com/watch?v=dQw4w9WgXcQ") && html.includes("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"), "a YouTube song is its video, with its picture");
  const { html: deezer } = await body("u=deezer:487484152&t=X&a=Y");
  check(links(deezer).includes("https://www.deezer.com/track/487484152") && deezer.includes("https://cdn-images.dzcdn.net/x.jpg"), "a Deezer song is its page there, with its cover");
}

// Missing what it needs: to what noobify is.
for (const q of ["", "u=youtube:dQw4w9WgXcQ", "u=youtube:dQw4w9WgXcQ&t=", "u=youtube:dQw4w9WgXcQ&t=%E2%80%AE%E2%80%8B&a=A", "a=Artist"]) {
  const answer = await song(q);
  check(answer.status === 302 && answer.headers.get("location") === GET, `"${q}" goes to what noobify is`);
}

// Known only by its name, or from somewhere unknown: shown by its name, searched for,
// and noobify not opened (there is nothing it could play).
for (const u of ["", "discogs:9", "local:abc", "file:C:/Users/me/x.mp3", "javascript:alert(1)", "youtube:short", "spotify:album:4uLU6hMCjMI75M1A2tKUQC"]) {
  const { answer, html } = await body(`u=${encodeURIComponent(u)}&t=Song&a=Artist`);
  check(answer.status === 200 && html.includes("<h1>Song</h1>") && html.includes(`src="${LOGO}"`), `"${u}" is shown by its name`);
  check(!html.includes("noobify://") && !html.includes("location.href") && !links(html).some((l) => l.includes("watch?v=") || l.includes("/track/")), `  and not played, nor its uri used`);
  check(!html.includes(u) || u === "", "  nor shown");
  check(links(html).filter((l) => l.includes("search")).length === 5, "  but searched for on each service");
}

// Made to run something, break out of the page, or lead elsewhere.
{
  const evil = `"><script>alert(1)</script><img src=x onerror=alert(2)>'`;
  const { answer, html } = await body(`u=youtube:dQw4w9WgXcQ&t=${encodeURIComponent(evil)}&a=${encodeURIComponent("</title><svg onload=alert(3)>")}`);
  check(answer.status === 200, "a title made to run something is still a page");
  check((html.match(/<script/g) || []).length === 1 && !html.includes("<img src=x") && !html.includes("<svg"), "  and none of it runs");
  check(html.includes("&#60;script&#62;alert(1)&#60;/script&#62;"), "  it is shown as written");
  const inScript = html.slice(html.indexOf("<script nonce"));
  check(!inScript.slice(8).includes("<script") && !inScript.includes("</title>") && inScript.indexOf("</script>") === inScript.lastIndexOf("</script>"), "  and can't close the page's script");
  const sneaky = await body(`u=${encodeURIComponent("youtube:dQw4w9WgXcQ\"onclick=alert(1)")}&t=A`);
  check(!sneaky.html.includes("onclick") && !sneaky.html.includes("noobify://"), "a uri with more in it is not used");
  const rtl = await body(`u=youtube:dQw4w9WgXcQ&t=${encodeURIComponent("One\u202eowT\u200b")}&a=${encodeURIComponent("A\u0000B")}`);
  check(rtl.html.includes("<h1>OneowT</h1>") && rtl.html.includes(">AB<"), "nothing invisible is kept in the title or artist");
}

// Very long: kept to 200 characters each, and nothing breaks.
{
  const long = "x".repeat(5000);
  const { answer, html } = await body(`u=youtube:dQw4w9WgXcQ&t=${long}&a=${long}`);
  check(answer.status === 200 && html.includes(`<h1>${"x".repeat(200)}</h1>`) && !html.includes("x".repeat(201)), "a very long title and artist are cut to 200 characters");
  const uri = await body(`u=youtube:${"a".repeat(5000)}&t=A`);
  check(uri.answer.status === 200 && !uri.html.includes("aaaaaaaaaaaaaaaaaaaaaaaaa"), "and a very long uri is not used");
}

// "/play" is as it was: a song it can't play is no page.
{
  const play = await playPage(new URL(`${site}/play?t=Song&a=Artist`));
  check(play.status === 302 && play.headers.get("location") === GET, "/play still wants a song it can play");
  const door = "abcdefghij0123456789";
  const along = await (await playPage(new URL(`${site}/play?u=youtube:dQw4w9WgXcQ&t=One&a=A&d=${door}`))).text();
  check(along.includes(`noobify://along?d=${door}`) && along.includes("Listening now") && !along.includes('class="where"'), "and still asks to listen along");
  const shared = await (await song(`u=youtube:dQw4w9WgXcQ&t=One&a=A&d=${door}`)).text();
  check(!shared.includes("noobify://along"), "a shared song never opens anyone's party");
  // The door alone: a party between songs, to ask to join.
  const party = await playPage(new URL(`${site}/play?d=${door}`));
  const html = await party.text();
  check(party.status === 200 && html.includes(`href="noobify://along?d=${door}"`) && html.includes("Ask to join the party"), "a party with no song asks to join it");
  check(!html.includes("noobify://play") && !html.includes("Listen on") && html.includes('class="rest"') && html.includes("Between songs") && !html.includes(`class="pill pill-live"`), "with nothing to play: a meter at rest, said so, and nothing called live");
  const bad = await playPage(new URL(`${site}/play?d=short`));
  check(bad.status === 302 && bad.headers.get("location") === GET, "but not a door that isn't one");
  const shared2 = await song(`d=${door}`);
  check(shared2.status === 302, "and \"/song\" never is one");
}

// ---- A party's own page: its invite link ----
{
  const door = "partydoor0123456789ab";
  const pass = "pass0123456789abcdefghij";
  const on = { party: true, here: true, size: 3, host: "Kay", playing: true, song: { uri: "youtube:abc_-1", name: "Redbone", artists: "Childish Gambino", art: "https://i.ytimg.com/vi/abc_-1/hq.jpg" } };
  const page = async (path, live) => {
    const url = new URL(`${site}${path}`);
    const answer = await partyPage(url, url.pathname.split("/")[2], live);
    return { answer, html: answer.status === 200 ? await answer.text() : "" };
  };
  const { answer, html } = await page(`/p/${door}?k=${pass}`, on);
  check(answer.status === 200 && html.includes("<b>Redbone</b>") && html.includes("Childish Gambino") && html.includes("Playing now") && html.includes('class="pill pill-live"'), "party: its page shows the song it plays now, live");
  check(html.includes("<h1>Kay&#39;s listening party</h1>") && html.includes('class="pill pill-count">3 of 10 in it<') && (html.match(/A listening party/g) || []).length === 0, "party: its host's name and how many are in it");
  {
    const named = await page(`/p/${door}?k=${pass}`, { ...on, title: "Friday\u202e mix \u{1f319}" });
    check(named.html.includes("<h1>\u201cFriday mix \u{1f319}\u201d</h1><p class=\"by\">Kay&#39;s listening party</p>"), "party: its own name, cleaned, with its host's");
    check(named.html.includes("\u201cFriday mix \u{1f319}\u201d, Kay&#39;s listening party on noobify (3/10)"), "party: and so in the link unfurled");
    const idle = await page(`/p/${door}`, { party: true, here: true, size: 2, host: "Kay", playing: false, title: "<b>Late</b>" });
    check(idle.html.includes("<h1>\u201c&#60;b&#62;Late&#60;/b&#62;\u201d</h1>") && !idle.html.includes("<b>Late"), "party: between songs it heads the page, escaped");
    const away = await page(`/p/${door}`, { party: true, here: false, title: "Late" });
    check(!away.html.includes("Late"), "party: never while its host is away");
  }
  check(html.includes('property="og:title" content="Redbone · Childish Gambino"') && html.includes('property="og:description" content="Kay&#39;s listening party on noobify (3/10). Open the link to join and hear it now."'), "party: and so does the link unfurled in a chat");
  const all = links(html);
  check(all.includes(`noobify://along?d=${door}&k=${pass}`) && html.includes(">Open in noobify</a>"), "party: a button opens noobify there, with the pass");
  check(html.includes('location.href = href') && html.includes('history.replaceState(null, "", "#opened")') && html.includes('location.hash !== "#opened"'), "party: which is opened at once, once (a reload or Back doesn't again)");
  const script = html.match(/<script nonce="[^"]+">([\s\S]*?)<\/script>/)[1];
  let parses = true;
  try { new Function(script); } catch { parses = false; }
  check(parses, "party: its script is one the browser can run");
  check(html.includes("/^noobify:\\/\\/along\\?d=[A-Za-z0-9_-]{16,40}(&k=[A-Za-z0-9_-]{16,64})?$/.test(href)"), "party: only ever noobify's own link to a party");
  check(all.includes(`${site}/`) && !all.some((l) => l.includes("#download") || l.startsWith(`${site}/download`)) && !html.includes("New to noobify?") && html.includes("New here?") && all.includes(GET) && all.includes("https://noobify.xyz/#verify") && html.includes("Listen in your browser") && !/<a[^>]*>[^<]*Listen in your browser/.test(html), "party: and noobify for anyone without it, in one line; the web player only said to be coming");
  const csp = answer.headers.get("content-security-policy");
  const nonce = csp.match(/'nonce-([^']+)'/)?.[1];
  check(nonce && html.includes(`<script nonce="${nonce}">`) && (html.match(/<script/g) || []).length === 1 && !/\son[a-z]+=/i.test(html), "party: one script, by its nonce, and no handlers in the page");
  check(csp.includes("default-src 'none'") && csp.includes("frame-ancestors 'none'") && !csp.includes("unsafe-eval") && answer.headers.get("referrer-policy") === "strict-origin-when-cross-origin", "party: kept to itself, and never tells where it leads where it came from");
  check(answer.headers.get("cache-control") === "no-store", "party: never kept (what it plays is now)");
  check(html.includes("--bg: #000000;") && !html.includes("prefers-color-scheme") && html.includes('name="viewport"'), "party: in noobify.xyz's Midnight, and fits a phone");
  // A pass that isn't one is left off; a door that isn't one is no page.
  const odd = await page(`/p/${door}?k=${encodeURIComponent('x"><script>alert(1)</script>')}`, on);
  check(links(odd.html).includes(`noobify://along?d=${door}`) && !odd.html.includes("alert(1)"), "party: a pass that isn't one is left off");
  const long = await page(`/p/${door}?k=${"p".repeat(65)}`, on);
  check(links(long.html).includes(`noobify://along?d=${door}`), "party: nor one too long");
  for (const bad of ["short", "has%20space0123456789", "x".repeat(41), "javascript:alert(1)"]) {
    const { answer } = await page(`/p/${bad}`, on);
    check(answer.status === 302 && answer.headers.get("location") === GET, `party: no page for a door that isn't one (${bad.slice(0, 12)})`);
  }
  // What the room says can't make the page run anything.
  const evil = await page(`/p/${door}`, { ...on, host: "<img src=x onerror=alert(1)>", song: { uri: "javascript:alert(1)", name: "<script>alert(2)</script>", artists: '"><b>', art: "javascript:alert(3)" } });
  check(!evil.html.includes("<script>alert") && !evil.html.includes("<img src=x") && !evil.html.includes("javascript:") && !evil.html.replace(/<header class="bar">[\s\S]*?<\/header>/, "").includes('"><b>'), "party: nothing the room says runs on the page");
  // Without a pass (a listener's invite): noobify asks the host.
  const ask = await page(`/p/${door}`, on);
  check(links(ask.html).includes(`noobify://along?d=${door}`) && ask.html.includes("asks the host to let you in"), "party: without a pass, the host is asked");
  // Paused, between songs, away, ended, none; and the room not answering.
  check((await page(`/p/${door}?k=${pass}`, { ...on, playing: false })).html.includes(">Paused<"), "party: paused, says so");
  const between = await page(`/p/${door}?k=${pass}`, { party: true, here: true, size: 1, host: "Kay", playing: false });
  check(between.html.includes("<h1>Kay&#39;s listening party</h1>") && between.html.includes('<p class="rest-say">Picking the next song</p>') && !between.html.includes(`class="pill pill-live"`) && links(between.html).includes(`noobify://along?d=${door}&k=${pass}`) && between.html.includes("const on = true") === false && between.html.includes("if (true &&"), "party: between songs, still opens noobify to join");
  const away = await page(`/p/${door}?k=${pass}`, { party: true, here: false });
  check(away.html.includes("Its host is away for a moment") && away.html.includes("if (false &&") && links(away.html).includes(`noobify://along?d=${door}&k=${pass}`), "party: its host away: noobify not opened at once, but can be");
  const ended = await page(`/p/${door}?k=${pass}`, { party: false, ended: true });
  check(ended.html.includes("This listening party has ended") && !ended.html.includes("noobify://along") && ended.html.includes("og:description\" content=\"This listening party on noobify has ended."), "party: ended, says so and opens nothing");
  const none = await page(`/p/${door}?k=${pass}`, { party: false });
  check(none.html.includes("No listening party here right now") && !none.html.includes("noobify://along"), "party: none here, says so and opens nothing");
  const unknown = await page(`/p/${door}?k=${pass}`, null);
  check(unknown.answer.status === 200 && unknown.html.includes("if (true &&") && links(unknown.html).includes(`noobify://along?d=${door}&k=${pass}`), "party: the room not answering, noobify is opened all the same");

  // "/play" at a party's door: the song it plays now, not the one in the link.
  const played = await playPage(new URL(`${site}/play?u=youtube:old00000000&t=Old&a=Gone&d=${door}`), on);
  const ph = await played.text();
  check(ph.includes("<h1>Redbone</h1>") && !ph.includes("<h1>Old</h1>") && links(ph).some((l) => l.startsWith(`noobify://along?d=${door}&t=Redbone`)) && played.headers.get("cache-control") === "no-store", "/play: at a party's door, the song it plays now");
  const door2 = await playPage(new URL(`${site}/play?d=${door}`), on);
  check((await door2.text()).includes("<h1>Redbone</h1>"), "/play: and so for its door alone");
  const offline = await playPage(new URL(`${site}/play?u=youtube:old00000000&t=Old&a=Gone&d=${door}`), { party: true, here: false });
  check((await offline.text()).includes("<h1>Old</h1>"), "/play: the link's own song while the party's host is away");

  // The worker: "/p/<door>" is the party's page, read from its room; "/play?d=" too.
  const asked = [];
  const env = { ROOMS: { idFromName: (n) => n, get: (id) => ({ fetch: async (u) => (asked.push([id, String(u)]), Response.json(on)) }) } };
  const viaWorker = await worker.fetch(new Request(`${site}/p/${door}?k=${pass}`), env);
  check(viaWorker.status === 200 && (await viaWorker.text()).includes("<b>Redbone</b>") && asked.at(-1)[0] === door && asked.at(-1)[1] === "https://room/look", "worker: /p/<door> asks its room what it plays");
  await worker.fetch(new Request(`${site}/play?d=${door}`), env);
  check(asked.length === 2 && asked.at(-1)[0] === door, "worker: and /play at a door");
  const n = asked.length;
  check((await worker.fetch(new Request(`${site}/p/short`), env)).status === 302 && asked.length === n, "worker: a door that isn't one asks no room");
  check((await worker.fetch(new Request(`${site}/look`), env)).status === 404 && (await worker.fetch(new Request(`${site}/room/${door}/look`), env)).status === 404 && asked.length === n, "worker: a room's look is never reached from outside");
  const broken = { ROOMS: { idFromName: (n) => n, get: () => ({ fetch: async () => { throw new Error("down"); } }) } };
  check((await worker.fetch(new Request(`${site}/p/${door}?k=${pass}`), broken)).status === 200, "worker: a room that can't be asked still gives the page");
}

// ---- Who gets noobify's buttons: every desktop it runs on, and no phone or tablet ----
{
  const door = "partydoor0123456789ab";
  const pass = "pass0123456789abcdefghij";
  const on = { party: true, here: true, size: 3, host: "Kay", playing: true, song: { uri: "youtube:abc_-1", name: "Redbone", artists: "Childish Gambino", art: "https://i.ytimg.com/vi/abc_-1/hq.jpg" } };
  const shared = await (await song("u=youtube:dQw4w9WgXcQ&t=One&a=A")).text();
  const play = await (await playPage(new URL(`${site}/play?u=youtube:dQw4w9WgXcQ&t=One&a=A`))).text();
  const along = await (await playPage(new URL(`${site}/play?u=youtube:dQw4w9WgXcQ&t=One&a=A&d=${door}`))).text();
  const between = await (await playPage(new URL(`${site}/play?d=${door}`))).text();
  const url = new URL(`${site}/p/${door}?k=${pass}`);
  const party = await (await partyPage(url, door, on)).text();
  const playing = "noobify://play?u=youtube%3AdQw4w9WgXcQ&t=One&a=A";
  for (const device of DEVICES) {
    const yes = device.desktop;
    for (const [what, html, opens] of [["/song", shared, playing], ["/play", play, playing]]) {
      const got = visit(html, device);
      check(got.blocked === !yes && got.opened === (yes ? opens : null), `${device.name}: ${what} ${yes ? "shows its buttons and plays in noobify at once" : "hides noobify and opens nothing"}`);
    }
    // (Listening along and a party between songs are asked for by a press, never at once.)
    for (const [what, html] of [["/play to listen along", along], ["/play at a party's door", between]]) {
      const got = visit(html, device);
      check(got.blocked === !yes && got.opened === null, `${device.name}: ${what} ${yes ? "shows its button" : "hides noobify"}, pressed for no one`);
    }
    const got = visit(party, device);
    check(got.blocked === !yes && got.opened === (yes ? `noobify://along?d=${door}&k=${pass}` : null) && got.hash === (yes ? "#opened" : ""), `${device.name}: a party's page ${yes ? "shows its button and joins at once" : "hides noobify and joins nothing"}`);
    check(visit(party, device, "#opened").opened === null, `${device.name}: a party's page opened before opens nothing again`);
  }
  for (const html of [shared, play, along, between, party]) {
    check(!html.includes("/Windows/") && !html.includes("Windows PCs") && (!html.includes('class="other"') || html.includes("desktop computers (Windows, macOS and Linux)")), "the page says noobify is for desktops, not for Windows alone");
  }
}

// ---- P1-1: track.art allowlist (COVER_DOMAINS), tightened img-src, and noobify.xyz logo ----
{
  const { COVER_DOMAINS } = await import("./src/cards.js");
  check(LOGO === "https://noobify.xyz/icon-512.png", "P1-1: logo comes from noobify.xyz");
  const door = "partydoor0123456789ab";
  const goodHosts = [
    ["Spotify i.scdn.co", "https://i.scdn.co/image/ab67616d0000b273abc"],
    ["Spotify mosaic.scdn.co", "https://mosaic.scdn.co/640/abc"],
    ["Spotify spotifycdn.com", "https://image-cdn-ak.spotifycdn.com/image/abc"],
    ["YouTube i.ytimg.com", "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"],
    ["YouTube yt3.ggpht.com", "https://yt3.ggpht.com/own-cover-1"],
    ["Google lh3", "https://lh3.googleusercontent.com/cover1"],
    ["Google lh4", "https://lh4.googleusercontent.com/cover2"],
    ["Google lh5", "https://lh5.googleusercontent.com/cover3"],
    ["Google lh6", "https://lh6.googleusercontent.com/cover4"],
    ["Google yt3", "https://yt3.googleusercontent.com/cover5"],
    ["SoundCloud i1.sndcdn.com", "https://i1.sndcdn.com/artworks-abc-t500x500.jpg"],
    ["Deezer e-cdns-images.dzcdn.net", "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500.jpg"],
    ["Deezer cdn-images.dzcdn.net", "https://cdn-images.dzcdn.net/images/artist/abc/500x500.jpg"],
  ];
  for (const [label, art] of goodHosts) {
    const uri = label.startsWith("YouTube i.ytimg") ? "youtube:dQw4w9WgXcQ" : "soundcloud:12345";
    const live = { party: true, here: true, size: 2, host: "Kay", playing: true, song: { uri, name: "Track", artists: "Artist", art } };
    const pRes = await partyPage(new URL(`${site}/p/${door}`), door, live);
    const pHtml = await pRes.text();
    const plRes = await playPage(new URL(`${site}/play?d=${door}`), live);
    const plHtml = await plRes.text();
    check(pHtml.includes(`src="${art}"`) && plHtml.includes(`src="${art}"`), `P1-1: real cover passes on /p and /play (${label})`);
  }
  const badCovers = [
    "https://evil.example/pixel.png",
    "https://i.scdn.co.evil.example/x.jpg",
    "https://i.scdn.co:x@evil.example/x.jpg",
    "https://storage.googleapis.com/bucket/x.jpg",
    "http://i.scdn.co/image/abc",
    "https://i.scdn.co:8443/image/abc",
  ];
  for (const bad of badCovers) {
    const live = { party: true, here: true, size: 2, host: "Kay", playing: true, song: { uri: "soundcloud:12345", name: "Track", artists: "Artist", art: bad } };
    const pRes = await partyPage(new URL(`${site}/p/${door}`), door, live);
    const pHtml = await pRes.text();
    const plRes = await playPage(new URL(`${site}/play?d=${door}`), live);
    const plHtml = await plRes.text();
    check(!pHtml.includes(bad) && pHtml.includes(`src="${LOGO}"`), `P1-1: refused cover falls back to logo on /p (${bad})`);
    check(!plHtml.includes(bad) && plHtml.includes(`src="${LOGO}"`), `P1-1: refused cover falls back to logo on /play (${bad})`);
  }
  // Check tightened img-src CSP (never wildcard https:, allows noobify.xyz + COVER_DOMAINS).
  for (const res of [
    await partyPage(new URL(`${site}/p/${door}`), door, { party: true, here: true, size: 1, playing: true, song: { uri: "soundcloud:1", name: "X", artists: "Y", art: "https://i.scdn.co/image/1" } }),
    await playPage(new URL(`${site}/play?d=${door}`), { party: true, here: true, size: 1, playing: true, song: { uri: "soundcloud:1", name: "X", artists: "Y", art: "https://i.scdn.co/image/1" } }),
  ]) {
    const csp = res.headers.get("content-security-policy") || "";
    const img = (csp.match(/img-src ([^;]*)/) || [])[1] || "";
    check(!/\bhttps:\b/.test(img) && img.includes("https://noobify.xyz") && !img.includes("githubusercontent") && COVER_DOMAINS.every((d) => img.includes(`https://${d}`) && img.includes(`https://*.${d}`)), "P1-1: img-src tightened to noobify.xyz + COVER_DOMAINS");
  }
  // Room.look() also strips untrusted track.art before page.js even sees it.
  const { Room } = await import("./src/index.js");
  const mem = new Map([["key", "h"], ["now", { playing: true, track: { uri: "soundcloud:1", name: "Track", artists: "Art", art: "https://evil.example/track.png" } }]]);
  const r = new Room({ storage: { get: async (k) => mem.get(k) }, getWebSockets: (tag) => (tag === "host" ? [{ readyState: 1, deserializeAttachment: () => ({}) }] : []) }, {});
  const looked = await r.look();
  check(looked.song && !looked.song.art, "P1-1: Room.look() drops untrusted track.art");
  mem.set("now", { playing: true, track: { uri: "soundcloud:1", name: "Track", artists: "Art", art: "https://i1.sndcdn.com/artworks-1.jpg" } });
  r.now = null;
  const lookedOk = await r.look();
  check(lookedOk.song && lookedOk.song.art === "https://i1.sndcdn.com/artworks-1.jpg", "P1-1: Room.look() keeps trusted track.art");
}

if (failed) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("all ok");
