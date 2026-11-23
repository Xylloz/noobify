// Plays a host with a token for a noobify test run listening along, to check the
// handover between songs and the end of a party:
//   node test-party.mjs <relay> <door> <token>
// The first song is shared 13 s from its end; the host's next song only comes 7 s
// after that (as when the listener's copy runs out first), and at 45 s the host ends
// the party.
const [base, door, token] = process.argv.slice(2);
const ws = new WebSocket(`${base.replace(/^http/, "ws")}/room/${door}?as=host&key=testhostkey0123456789abc&token=${token}`);
const began = Date.now();
const t = () => ((Date.now() - began) / 1000).toFixed(1).padStart(5);
const say = (msg) => { ws.send(JSON.stringify(msg)); console.log(t(), "host:", JSON.stringify(msg).slice(0, 120)); };
ws.onmessage = (e) => console.log(t(), "relay:", e.data);
ws.onopen = () => {
  const one = { uri: "youtube:dQw4w9WgXcQ", name: "Never Gonna Give You Up", artists: "Rick Astley", duration_ms: 213000 };
  const two = { uri: "youtube:9bZkp7q19f0", name: "Gangnam Style", artists: "PSY", duration_ms: 252000 };
  say({ now: { track: one, start: Date.now() - 200000, playing: true, ctl: true } });
  setTimeout(() => say({ now: { track: two, start: Date.now(), playing: true, ctl: true } }), 20000);
  setTimeout(() => say({ end: true }), 45000);
  setTimeout(() => process.exit(0), 50000);
};
