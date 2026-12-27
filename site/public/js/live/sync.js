// Playback clock calculations.
// Pure functions so unit tests and browser pages share the exact same sync math.

export const DRIFT_RESYNC_THRESHOLD_SEC = 2.0;

export function targetPositionSec(nowState, nowMs = Date.now(), clockOffsetMs = 0) {
  if (!nowState || !nowState.track) return 0;
  const durSec = Number(nowState.track.duration_ms) > 0 ? Number(nowState.track.duration_ms) / 1000 : null;
  if (!nowState.playing) {
    if (typeof nowState.position_ms === "number") return Math.max(0, nowState.position_ms / 1000);
    return 0;
  }
  const start = typeof nowState.start === "number" ? nowState.start : nowMs;
  const elapsedSec = Math.max(0, (nowMs + clockOffsetMs - start) / 1000);
  if (durSec !== null) return Math.min(durSec, elapsedSec);
  return elapsedSec;
}

export function computeDriftSec(actualSec, nowState, nowMs = Date.now(), clockOffsetMs = 0) {
  const target = targetPositionSec(nowState, nowMs, clockOffsetMs);
  const actual = Number.isFinite(actualSec) ? actualSec : 0;
  return actual - target;
}

export function needsResync(actualSec, nowState, nowMs = Date.now(), clockOffsetMs = 0, thresholdSec = DRIFT_RESYNC_THRESHOLD_SEC) {
  if (!nowState || !nowState.playing || !nowState.track) return false;
  return Math.abs(computeDriftSec(actualSec, nowState, nowMs, clockOffsetMs)) > thresholdSec;
}

export function trackProgressRatio(nowState, nowMs = Date.now(), clockOffsetMs = 0) {
  const durMs = Number(nowState?.track?.duration_ms) || 0;
  if (durMs <= 0) return 0;
  const posMs = targetPositionSec(nowState, nowMs, clockOffsetMs) * 1000;
  return Math.max(0, Math.min(1, posMs / durMs));
}
