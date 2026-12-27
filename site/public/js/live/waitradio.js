// The radio for someone waiting to be matched: one button, then a live House Radio station in
// the waiting page. It only plays; the wait itself goes on in duet.js, which ends it.
import { el } from "./safe.js";
import { icon } from "./icons.js";
import { getStations, joinStation, RoomSocket } from "./relay.js";
import { SyncPlayer } from "./player.js";

export function createWaitRadio({ relay, onToggle } = {}) {
  let alive = true;
  let socket = null;
  let player = null;
  let playing = false;

  const offerText = el("span", { text: "Listen to Radio while waiting" });
  const offerBtn = el("button", { type: "button", className: "radio-offer", hidden: true, onClick: () => start() }, icon("play"), offerText);
  const note = el("p", { className: "dim radio-note", role: "status", "aria-live": "polite", hidden: true });
  const stage = el("div", { className: "wait-radio-stage" });
  const title = el("span", { className: "dim ell" });
  const meta = el("div", { className: "wait-radio-meta" }, title);
  const tools = el("div", { className: "wait-radio-tools" });
  const spare = el("div", { hidden: true }); // the seek bar has no place here
  const stopBtn = el("button", { type: "button", className: "qbtn sm", text: "Stop radio", onClick: () => stop() });
  const live = el("section", { className: "wait-radio", "aria-label": "House Radio", hidden: true }, stage, el("div", { className: "wait-radio-row" }, meta, tools));

  const say = (text) => {
    note.textContent = text;
    note.hidden = !text;
  };
  function close() {
    const s = socket;
    socket = null;
    s?.close(1000, "leave");
    player?.destroy();
    player = null;
    stage.replaceChildren();
    meta.replaceChildren(title);
    tools.replaceChildren();
    live.hidden = true;
    if (playing) {
      playing = false;
      onToggle?.(false);
    }
  }
  function stop(text = "") {
    close();
    offerBtn.hidden = false;
    offerBtn.disabled = false;
    offerText.textContent = "Listen to Radio while waiting";
    say(text);
  }

  async function start() {
    if (!alive || playing || offerBtn.disabled) return;
    offerBtn.disabled = true;
    offerText.textContent = "Tuning in…";
    say("");
    const stations = await getStations(relay);
    const pick = stations.ok ? (stations.data?.stations || []).find((s) => s.ready) : null;
    const joined = pick && alive ? await joinStation(relay, pick.id) : null;
    if (!alive) return; // matched, or gone, in the meantime: nothing is opened
    if (!joined?.ok || !joined.data?.door || !joined.data?.ticket) {
      stop("The radio can't be reached right now. You're still in line.");
      return;
    }
    playing = true;
    offerBtn.hidden = true;
    live.hidden = false;
    title.textContent = `House Radio · ${joined.data.station?.title || pick.title || "Live"}`;
    player = new SyncPlayer(
      { stage, tap: tools, meta, progress: spare, controls: tools, status: spare },
      {
        radio: true,
        onEmbedFailed: (code, meta) => socket?.send({
          embed_failed: {
            code,
            ...(meta?.yt_id ? { yt_id: meta.yt_id } : {}),
            ...(Number.isFinite(meta?.start) ? { start: meta.start } : {}),
          },
        }),
      },
    );
    tools.appendChild(stopBtn);
    player.startWithSound(); // the press was for sound
    if (joined.data.now) player.setNow(joined.data.now);
    const sock = new RoomSocket({
      relayOrigin: relay,
      door: joined.data.door,
      ticket: joined.data.ticket,
      onEvent: ({ type, msg }) => {
        if (socket !== sock || type !== "frame") return;
        if (msg.now) player?.setNow(msg.now);
        if (msg.ended) stop("The station closed. You're still in line.");
      },
      onClose: ({ byUser }) => {
        if (!byUser && socket === sock) stop("The radio stopped. You're still in line.");
      },
    });
    socket = sock;
    sock.connect();
    onToggle?.(true);
  }

  return {
    el: el("div", { className: "wait-radio-slot" }, live, offerBtn, note),
    // True from the press on: the place in line must last through the tuning in, too.
    get holding() {
      return alive && offerBtn.disabled;
    },
    offer() {
      if (!playing && offerBtn.hidden && alive) offerBtn.hidden = false;
    },
    destroy() {
      alive = false;
      close();
    },
  };
}
