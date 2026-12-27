// A stand-in for YouTube's player script, for page tests with no network: it keeps a clock like a real
// player does (position moves while playing), answers the calls the page makes, and tells the page it is ready.
//   await context.route(/youtube\.com\/iframe_api/, (r) => r.fulfill({ status: 200, contentType: "text/javascript", body: MOCK_YT }));
export const MOCK_YT = `
window.YT = { Player: function (target, opts) {
  (window.__ytPlayerHosts = window.__ytPlayerHosts || []).push(opts.host || null);
  const f = document.createElement("iframe");
  f.title = "Mock player";
  f.src = "about:blank";
  target.replaceWith(f);
  const st = { pos0: Number(opts.playerVars?.start) || 0, t0: Date.now(), state: opts.playerVars?.autoplay ? 1 : 2, muted: false, id: opts.videoId };
  const now = () => (st.state === 1 ? st.pos0 + (Date.now() - st.t0) / 1000 : st.pos0);
  const emit = (s) => { st.state = s; opts.events?.onStateChange?.({ data: s }); };
  const api = {
    setVolume() {}, mute() { st.muted = true; }, unMute() { st.muted = false; }, isMuted() { return st.muted; },
    seekTo(s) { st.pos0 = s; st.t0 = Date.now(); },
    playVideo() { st.pos0 = now(); st.t0 = Date.now(); emit(1); },
    pauseVideo() { st.pos0 = now(); emit(2); },
    loadVideoById(o) { st.id = o.videoId; st.pos0 = o.startSeconds || 0; st.t0 = Date.now(); emit(1); },
    cueVideoById(o) { st.id = o.videoId; st.pos0 = o.startSeconds || 0; emit(2); },
    getPlayerState() { return st.state; }, getCurrentTime() { return now(); }, getDuration() { return 200; },
    getVideoData() { return { title: "Mock title", author: "Mock channel", video_id: st.id }; },
    setSize() {}, destroy() { f.remove(); },
  };
  setTimeout(() => { opts.events?.onReady?.(); if (opts.playerVars?.autoplay) emit(1); }, 60);
  return api;
} };
window.onYouTubeIframeAPIReady?.();
`;
