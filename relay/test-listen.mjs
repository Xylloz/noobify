// Listens in a noobify test run's room (noobify --offscreen --share <id>, which lets
// any knock in), printing what it is told:  node test-listen.mjs <relay> <room> <seconds>
// It knocks first, as a newer noobify does (its name in a header), and comes in on the
// token it is handed.
const [base, room, secs] = process.argv.slice(2);
const ws0 = base.replace(/^http/, "ws");
const began = Date.now();
const t = () => ((Date.now() - began) / 1000).toFixed(1).padStart(5);
const knock = new WebSocket(`${ws0}/room/${room}?as=knock`, { headers: { "X-Noobify-Name": "test-listen" } });
knock.onmessage = (e) => {
  const v = JSON.parse(e.data);
  if (!v.token) return console.log(t(), "knock:", e.data);
  console.log(t(), "let in");
  const ws = new WebSocket(`${ws0}/room/${room}?as=listener`, { headers: { "X-Noobify-Token": v.token, "X-Noobify-By": "testlisten01" } });
  ws.onmessage = (e) => {
    const v = JSON.parse(e.data);
    const n = v.now;
    const at = n ? (n.playing ? ((Date.now() - n.start) / 1000).toFixed(1) + " s in" : "paused") : "";
    console.log(t(), n ? `${n.track.uri} ${n.playing ? "playing" : "paused"} ${at} cover:${!!(n.track.art_big || n.track.art)}` : "", v.listeners !== undefined ? `listeners:${v.listeners}` : "", v.host === false ? "host gone" : "", v.faces ? "faces" : "");
  };
};
knock.onerror = () => console.log(t(), "couldn't knock");
setTimeout(() => process.exit(0), secs * 1000);
