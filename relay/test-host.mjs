// Plays a friend sharing on Discord (an older host: all in the address, with a token of
// the room's, the room id itself), for a noobify test run to listen along with
// (noobify --offscreen --along <room> <room>):
//   node test-host.mjs <relay> <room> <youtube id> <name> <artist> [<id> <name> <artist>]
// It shares the first song from 30 s in, pauses it at 15 s, plays on at 22 s, jumps
// to 60 s at 30 s, and moves to the second song at 40 s, saying when listeners come
// and go.
const [base, room, ...songs] = process.argv.slice(2);
const key = "testhostkey" + Math.random().toString(36).slice(2) + "0123456789";
const ws = new WebSocket(`${base.replace(/^http/, "ws")}/room/${room}?as=host&key=${key}&token=${room}`);
const began = Date.now();
const t = () => ((Date.now() - began) / 1000).toFixed(1).padStart(5);
const song = (i) => ({ uri: `youtube:${songs[i * 3]}`, name: songs[i * 3 + 1], artists: songs[i * 3 + 2] });
const say = (now) => { ws.send(JSON.stringify({ now })); console.log(t(), "host:", now.track.name, now.playing ? "playing" : "paused", "from", ((Date.now() - now.start) / 1000).toFixed(1), "s"); };
ws.onmessage = (e) => console.log(t(), "relay:", e.data);
ws.onopen = () => {
  let start = Date.now() - 30_000;
  say({ track: song(0), start, playing: true });
  setTimeout(() => say({ track: song(0), start: (start = Date.now() - 45_000), playing: false }), 15_000);
  setTimeout(() => say({ track: song(0), start: (start = Date.now() - 45_000), playing: true }), 22_000);
  setTimeout(() => say({ track: song(0), start: (start = Date.now() - 60_000), playing: true }), 30_000);
  if (songs.length >= 6) setTimeout(() => say({ track: song(1), start: Date.now(), playing: true }), 40_000);
  setTimeout(() => { ws.close(); console.log(t(), "host: gone"); setTimeout(() => process.exit(0), 3000); }, 60_000);
};
