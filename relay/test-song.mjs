// The pages a song link opens, made with no network at all (the covers Spotify and
// Deezer are asked for are answered here): "/song", a song shared from noobify's song
// menu, and "/play" beside it. Checks a song shown and played, a link missing what it
// needs, a link made to run something or lead somewhere else, a very long one, and a
// song from somewhere the page doesn't know:
//   node test-song.mjs
import { playPage, sharedPage, GET, LOGO } from "./src/page.js";

globalThis.fetch = async (url) => new Response(JSON.stringify({ thumbnail_url: "https://i.scdn.co/image/abc", album: { cover_xl: "https://cdn.deezer.com/x.jpg" } }), { status: String(url).includes("nothing") ? 404 : 200 });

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
  check(html.includes('location.href = "noobify://play?u=spotify%3Atrack%3A4uLU6hMCjMI75M1A2tKUQC'), "which is opened at once on Windows");
  check(all.includes("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"), "it is itself on Spotify");
  check(all.includes("https://www.youtube.com/results?search_query=Earth%2C%20Wind%20%26%20Fire%20Let's%20Groove"), "and searched for on YouTube");
  for (const where of ["https://soundcloud.com/search/sounds?q=", "https://www.deezer.com/search/", "https://music.apple.com/search?term="]) {
    check(all.some((l) => l.startsWith(where)), `and on ${where.split("/")[2]}`);
  }
  check(all.includes(`${site}/download`), "noobify can be had from it");
  check(!all.some((l) => l.startsWith("noobify://along")), "and nobody's party is offered");
  const csp = answer.headers.get("content-security-policy");
  const nonce = csp.match(/'nonce-([^']+)'/)?.[1];
  check(nonce && html.includes(`<script nonce="${nonce}">`) && (html.match(/<script/g) || []).length === 1, "its one script runs by the page's nonce");
  check(csp.includes("default-src 'none'") && csp.includes("frame-ancestors 'none'") && answer.headers.get("referrer-policy") === "no-referrer" && answer.headers.get("x-frame-options") === "DENY" && answer.headers.get("x-content-type-options") === "nosniff", "with the page's headers");
}
{
  const { html } = await body("u=youtube:dQw4w9WgXcQ&t=Never&a=Rick");
  check(links(html).includes("https://www.youtube.com/watch?v=dQw4w9WgXcQ") && html.includes("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"), "a YouTube song is its video, with its picture");
  const { html: deezer } = await body("u=deezer:487484152&t=X&a=Y");
  check(links(deezer).includes("https://www.deezer.com/track/487484152") && deezer.includes("https://cdn.deezer.com/x.jpg"), "a Deezer song is its page there, with its cover");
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
  check(!html.includes("noobify://play") && !html.includes("Listen on") && html.includes(`src="${LOGO}"`), "with nothing to play and the logo for a cover");
  const bad = await playPage(new URL(`${site}/play?d=short`));
  check(bad.status === 302 && bad.headers.get("location") === GET, "but not a door that isn't one");
  const shared2 = await song(`d=${door}`);
  check(shared2.status === 302, "and \"/song\" never is one");
}

if (failed) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("all ok");
