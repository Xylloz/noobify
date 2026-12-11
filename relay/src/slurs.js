// Dedicated slur and ordinary-profanity root lists (base64-encoded so source stays clean).
// - SLUR_ROOTS: filtered in names, chat, room titles, AND track titles/artists (exact or suffix only).
// - PROFANITY_ROOTS: filtered in names and chat (NOT track titles or track artists, since real music
//   routinely contains ordinary profanity like "Bitches Brew" or artist names like "Dick Dale").

export const SLUR_ROOTS = [
  "ZmFn", "ZmFnZ290", "bmlnZ2Vy", "bmlnZ2E=", "cmV0YXJk",
  "d2V0YmFjaw==", "a2lrZQ==", "Y2hpbms=", "dHJhbm55", "c3BpYw==",
  "Y29vbg==", "Z29vaw==", "ZHlrZQ==", "Y3JpcHBsZQ==",
  "amFw", "cGFraQ==", "YmVhbmVy", "cmFnaGVhZA==", "dG93ZWxoZWFk",
  "ZGFya3k=", "amlnYWJvbw==", "c2xhbnRleWU=", "aGVlYg==",
  "d29w", "ZGFnbw==", "c2FuZG5pZ2dlcg==", "ZGFya2ll", "c3BpY2s=",
].map((b) => atob(b));

export const PROFANITY_ROOTS = [
  "ZnVjaw==", "bW90aGVyZnVja2Vy", "c2hpdA==", "YnVsbHNoaXQ=",
  "Yml0Y2g=", "Y3VudA==", "YXNzaG9sZQ==", "YmFzdGFyZA==",
  "c2x1dA==", "d2hvcmU=", "ZGljaw==", "Y29jaw==", "cHVzc3k=",
].map((b) => atob(b));
