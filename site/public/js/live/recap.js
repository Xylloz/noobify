// The end of a chat: the songs the two of you played, in the order they played, each with who picked it, and a way to
// copy it or open it. A list to take away, not a score: nothing here counts. Titles and artists come from other people,
// so they are only ever put on the page as text, and a link is built from a checked id, never from an address sent to us.

import { el, clear, formatArtists, safeSoundCloudUrl, parseTrackInput } from "./safe.js";
import { cover } from "./frame.js";
import { icon } from "./icons.js";

// One line of text, whatever was sent: no line breaks, control or direction-changing characters, and not endless.
export function plain(text, max = 200) {
  const line = String(text ?? "")
    .replace(/[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u2028-\u202e\u2060-\u2069\ufeff]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return line.length > max ? [...line].slice(0, max).join("") : line;
}

// What was played, once per song. picks: "me" | "them" | "" (the page does not know).
export function createTrades() {
  const list = [];
  return {
    add(track, by = "", name = "") {
      const title = plain(track?.name);
      if (!title) return;
      const artist = plain(formatArtists(track.artists));
      let t = list.find((x) => x.title === title && x.artist === artist);
      if (!t) {
        t = { track, title, artist, me: false, them: false, name: "" };
        list.push(t);
      }
      if (by === "me") t.me = true;
      if (by === "them") {
        t.them = true;
        t.name = plain(name, 40);
      }
    },
    list: () => list.slice(),
  };
}

export function pickedBy(t) {
  const them = t.name || "Stranger";
  if (t.me && t.them) return `Picked by you and ${them}`;
  if (t.me) return "Picked by you";
  if (t.them) return `Picked by ${them}`;
  return "";
}

// "Artist - Title", as a search box or a friend would want it.
export const asText = (t) => (t.artist ? `${t.artist} - ${t.title}` : t.title);

// Where a song can be opened: its own page, from its id. null when the page has none it can vouch for.
export function openUrl(track) {
  const yt = parseTrackInput(typeof track?.yt_id === "string" ? track.yt_id : "");
  if (yt?.yt_id && yt.yt_id === track.yt_id) return { href: `https://www.youtube.com/watch?v=${yt.yt_id}`, on: "YouTube" };
  const sc = safeSoundCloudUrl(track?.sc_url);
  return sc ? { href: sc, on: "SoundCloud" } : null;
}

// The list as a small text file.
export function asFile(trades) {
  return trades.map((t) => [asText(t), pickedBy(t), openUrl(t.track)?.href].filter(Boolean).join("\r\n  ")).join("\r\n\r\n") + "\r\n";
}

async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export function createRecap(trades) {
  const status = el("p", { className: "recap-status dim", role: "status", "aria-live": "polite" });
  const list = el("ul", { className: "traded rows", "aria-label": "Songs you traded" });
  for (const t of trades) {
    const what = asText(t);
    const link = openUrl(t.track);
    const by = pickedBy(t);
    let timer = 0;
    const face = (name, word) => {
      clear(copyBtn);
      copyBtn.append(icon(name), el("span", { text: word }));
    };
    const copyBtn = el("button", {
      type: "button",
      className: "recap-btn copy",
      "aria-label": `Copy ${what}`,
      onClick: async () => {
        const ok = await copy(what);
        clearTimeout(timer);
        if (ok) {
          face("check", "Copied");
          timer = setTimeout(() => face("copy", "Copy"), 1800);
        }
        status.textContent = ok ? `Copied: ${what}` : `Your browser did not allow copying. The song: ${what}`;
      },
    });
    face("copy", "Copy");
    list.appendChild(
      el(
        "li",
        { className: "row" },
        cover(t.track),
        el(
          "span",
          { className: "grow" },
          el("span", { className: "t", text: t.title }),
          el("span", { className: "s", text: t.artist || "Unknown artist" }),
          by ? el("span", { className: "by", text: by }) : null,
        ),
        el(
          "span",
          { className: "recap-acts" },
          copyBtn,
          link ? el("a", { className: "recap-btn open", href: link.href, target: "_blank", rel: "noopener noreferrer", "aria-label": `Open ${what} on ${link.on}` }, icon("open"), el("span", { text: "Open" })) : null,
        ),
      ),
    );
  }
  const save = el("button", {
    type: "button",
    className: "link-btn recap-save",
    text: "Save the list",
    onClick: () => {
      const href = URL.createObjectURL(new Blob([asFile(trades)], { type: "text/plain;charset=utf-8" }));
      const a = el("a", { href, download: "noobify-songs.txt", hidden: true });
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(href), 1000);
      status.textContent = "Saved as noobify-songs.txt";
    },
  });
  return el("section", { className: "recap", "aria-labelledby": "recap-h" }, el("div", { className: "recap-head" }, el("h2", { id: "recap-h", text: "Songs you traded" }), save), list, status);
}
