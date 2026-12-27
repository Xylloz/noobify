// The pages' small line icons, drawn as inline SVG with DOM calls only (built node by node).
const NS = "http://www.w3.org/2000/svg";
const PATHS = {
  chat: "M4 5h16v11H10l-5 4v-4H4z",
  queue: "M4 6h16M4 12h16M4 18h9",
  people: "M3 20c0-3.5 2.7-6 6-6s6 2.5 6 6M16.5 14.2c2.8.2 4.5 2.3 4.5 5.3",
  user: "M4.5 20c0-3.6 3.4-6.2 7.5-6.2s7.5 2.6 7.5 6.2",
  smile: "M8 14c1 1.6 2.4 2.4 4 2.4s3-.8 4-2.4M9 9.5v1M15 9.5v1",
  next: "M6 5v14l10-7zM18 5v14",
  vol: "M4 9v6h4l5 4V5L8 9zM16.5 9a4 4 0 0 1 0 6",
  volOff: "M4 9v6h4l5 4V5L8 9zM16.5 9.5l5 5M21.5 9.5l-5 5",
  down: "M6 9l6 6 6-6",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  x: "M6 6l12 12M18 6 6 18",
  lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
  link: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
  desktop: "M3 5.5h18v10.5H3zM9 20h6M12 16v4",
  plus: "M12 5v14M5 12h14",
  leave: "M9 4H5v16h4M15 8l4 4-4 4M19 12H9",
  flag: "M6 21V4h11l-2 4 2 4H6",
  ban: "m6.5 6.5 11 11",
  note: "M9 18V6l10-2v12",
  sync: "M20 11a8 8 0 0 0-14-4M4 5v4h4M4 13a8 8 0 0 0 14 4M20 19v-4h-4",
  fold: "M9 5v14M14 9l3 3-3 3",
  unfold: "M15 5v14M10 9l-3 3 3 3",
  play: "M8 5v14l11-7z",
  list: "M4 6h16M4 12h16M4 18h16",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l4.5 4.5",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  open: "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6",
  check: "M5 12.5l4.5 4.5L19 7",
  video: "M3 6h18v12H3zM10 9.5v5l4.5-2.5z",
  viz: "M5 18V10M9 18V5M13 18V8M17 18V12M21 18v-4",
  lyrics: "M4 7h16M4 12h10M4 17h13",
  heart: "M12 20s-7-4.4-7-10a4 4 0 0 1 7-2.5A4 4 0 0 1 19 10c0 5.6-7 10-7 10z",
  fire: "M12 3c1 3.5 5 5.5 5 10a5 5 0 0 1-10 0c0-2 1-3 2-4 .3 1.5 1 2 2 2-.5-3-.5-5 1-8z",
  crown: "M4 18h16M5 18l-1-9 5 4 3-6 3 6 5-4-1 9",
};
// Shapes that need more than a path (circles).
const EXTRA = {
  people: [["circle", { cx: 9, cy: 8, r: 3.2 }], ["circle", { cx: 17, cy: 9, r: 2.4 }]],
  user: [["circle", { cx: 12, cy: 8.2, r: 3.6 }]],
  smile: [["circle", { cx: 12, cy: 12, r: 9 }]],
  ban: [["circle", { cx: 12, cy: 12, r: 8 }]],
  note: [["circle", { cx: 6.5, cy: 18, r: 2.5 }], ["circle", { cx: 16.5, cy: 16, r: 2.5 }]],
};

export function icon(name) {
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("class", "i");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("focusable", "false");
  for (const [tag, attrs] of EXTRA[name] || []) {
    const n = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, String(v));
    svg.appendChild(n);
  }
  const p = document.createElementNS(NS, "path");
  p.setAttribute("d", PATHS[name] || "");
  if (name === "more") p.setAttribute("stroke-width", "3");
  svg.appendChild(p);
  return svg;
}
