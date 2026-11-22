// Listens in a noobify test run's room (noobify --offscreen --share <id>), printing
// what it is told:  node test-listen.mjs <relay> <room> <seconds>
const [base, room, secs] = process.argv.slice(2);
const ws = new WebSocket(`${base.replace(/^http/, "ws")}/room/${room}?as=listener`);
const began = Date.now();
ws.onmessage = (e) => {
  const v = JSON.parse(e.data);
  const n = v.now;
  const at = n ? (n.playing ? ((Date.now() - n.start) / 1000).toFixed(1) + " s in" : "paused") : "";
  console.log(((Date.now() - began) / 1000).toFixed(1).padStart(5), n ? `${n.track.uri} ${n.playing ? "playing" : "paused"} ${at} cover:${!!(n.track.art_big || n.track.art)}` : "", v.listeners !== undefined ? `listeners:${v.listeners}` : "", v.host === false ? "host gone" : "");
};
setTimeout(() => process.exit(0), secs * 1000);
