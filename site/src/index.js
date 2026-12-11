// noobify.xyz: the site's own files, and the relay's pages and rooms under the same name.
// The relay (../relay, worker "noobify-relay") answers the listen-along rooms, the "Play
// on noobify" pages friends open from a Discord status or a shared link, the newest
// installer, the page of every version, the feedback form, and Discord's sign-in. Those paths go to it
// through a service binding, as they come (a room's WebSocket too), so a link reads
// noobify.xyz and not the relay's workers.dev name. Everything else is a file of the
// site's (see wrangler.toml).
export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    if (RELAY_PATHS.some((p) => (p.endsWith("/*") ? pathname.startsWith(p.slice(0, -1)) : pathname === p))) {
      return env.RELAY.fetch(request);
    }
    return env.ASSETS.fetch(request);
  },
};

// The relay's own paths (relay/src/index.js): kept in step with `run_worker_first` in
// wrangler.toml, the same list written the same way. A path ending in "/*" takes
// everything under it; any other is that path alone ("/releases/" is the page of every
// version typed with a slash after it, and nothing under it).
// Intentionally NOT forwarded on noobify.xyz: /api/stats and /api/stats/sync (owner-only
// on the relay's workers.dev host), and /latest.json and /latest-experimental.json
// (routed directly to the relay on downloads.noobify.xyz; see relay/wrangler.toml).
const RELAY_PATHS = ["/play", "/p/*", "/song", "/download", "/get", "/releases", "/releases/", "/discord/*", "/room/*", "/api/lists", "/api/lists/*", "/api/sync/*", "/api/feedback", "/l/*", "/api/cards", "/api/cards/*", "/c/*", "/r/*"];
