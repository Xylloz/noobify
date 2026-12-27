// 2D canvas visualizer for /live/: Midnight Bars, Radial Halo, Waveform, Ambient Glow.
// Motion is driven by the synced playback clock, song tempo (or a calm internal default,
// never shown as a measured BPM), and a deterministic per-song energy curve — so two
// listeners at the same second of the same song see the exact same picture.
// A small SignalSource interface lets a real AnalyserNode plug in later for direct sound.

export const PRESETS = Object.freeze([
  { id: "bars", label: "Midnight Bars" },
  { id: "halo", label: "Radial Halo" },
  { id: "waveform", label: "Waveform" },
  { id: "ambient", label: "Ambient Glow" },
]);

export const BAND_COUNT = 32;
export const WAVE_COUNT = 64;
const DEFAULT_BPM = 96;
// Strictly under WCAG 2.3.1's 3 flashes/second ceiling.
const MAX_PULSE_HZ = 2.4;

function clamp(v, lo, hi) {
  return v < lo ? lo : v > hi ? hi : v;
}

function hashString(str) {
  let h = 0x811c9dc5;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

function prng(seed) {
  let s = (seed || 0x9e3779b9) >>> 0;
  return () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

export function songSeed(song) {
  if (!song) return 0x4e6f6f62;
  const key = String(
    song.id ||
      song.ytId ||
      song.yt_id ||
      `${song.title || song.name || ""}|${Array.isArray(song.artists) ? song.artists.join(",") : song.artist || song.artists || ""}`,
  ).trim();
  return hashString(key || "noobify");
}

function resolvePulseHz(song) {
  const rawBpm = Number(song?.bpm);
  let bpm = Number.isFinite(rawBpm) && rawBpm >= 50 && rawBpm <= 220 ? rawBpm : DEFAULT_BPM;
  let hz = bpm / 60;
  // Half-time fast tempos so visual pulses never approach 3 Hz.
  while (hz > MAX_PULSE_HZ) hz *= 0.5;
  return hz;
}

function songDurationSec(song) {
  const ms = Number(song?.durationMs ?? song?.duration_ms);
  if (Number.isFinite(ms) && ms >= 10000) return ms / 1000;
  return 210;
}

// Pure deterministic frame target for (song, timeSec).
// Same song + same second always produces identical values on every listener's screen.
export function evaluateSongFrame(song, timeSec) {
  const t = Math.max(0, Number.isFinite(timeSec) ? timeSec : 0);
  const seed = songSeed(song);
  const next = prng(seed);
  const phaseA = next() * Math.PI * 2;
  const phaseB = next() * Math.PI * 2;
  const bassTilt = 0.72 + next() * 0.28;
  const midLift = 0.35 + next() * 0.35;
  const highSparkle = 0.25 + next() * 0.35;
  const pulseHz = resolvePulseHz(song);
  const dur = songDurationSec(song);
  const progress = clamp(t / dur, 0, 1);

  // Song macro energy arc: gentle intro, rising verse/chorus swells, calm outro.
  const intro = clamp(t / 12, 0.28, 1);
  const outro = clamp((dur - t) / 14, 0.25, 1);
  const phrase = 0.5 + 0.5 * Math.sin(progress * Math.PI * 5.0 + phaseA * 0.4);
  const section = 0.5 + 0.5 * Math.sin(t * (pulseHz * Math.PI / 8) + phaseB);
  const energy = clamp((0.46 + 0.32 * phrase + 0.22 * section) * intro * outro, 0.14, 1);

  // Beat pulse (strictly <= MAX_PULSE_HZ).
  const beatPos = (t * pulseHz) % 1;
  const beat = Math.exp(-beatPos * 7.5) * (0.55 + 0.45 * energy);
  const offBeat = Math.exp(-Math.abs(beatPos - 0.5) * 14) * (0.35 + 0.45 * energy);

  const bands = new Float32Array(BAND_COUNT);
  for (let i = 0; i < BAND_COUNT; i++) {
    const x = i / (BAND_COUNT - 1);
    const body = bassTilt * Math.exp(-x * 2.1) + midLift * Math.exp(-((x - 0.38) ** 2) / 0.055) + 0.08;
    const harmonic =
      0.16 * Math.sin(t * (0.85 + x * 1.9) + i * 0.85 + phaseA) +
      0.11 * Math.cos(t * (1.7 - x * 0.9) + i * 1.45 + phaseB);
    const kick = beat * 0.38 * Math.exp(-x * 4.2);
    const hat = offBeat * highSparkle * Math.exp(-((1 - x) * 2.8));
    bands[i] = clamp((body + harmonic + kick + hat) * (0.48 + 0.56 * energy), 0.03, 0.98);
  }

  const waveform = new Float32Array(WAVE_COUNT);
  for (let i = 0; i < WAVE_COUNT; i++) {
    const u = i / (WAVE_COUNT - 1);
    const env = Math.sin(u * Math.PI);
    const w1 = Math.sin(u * Math.PI * 4 + t * pulseHz * Math.PI * 1.5 + phaseA) * 0.5;
    const w2 = Math.sin(u * Math.PI * 9 - t * pulseHz * Math.PI * 2.5 + phaseB) * 0.28;
    const w3 = Math.cos(u * Math.PI * 15 + t * 3.1 + phaseA * 0.7) * 0.14;
    waveform[i] = clamp((w1 + w2 + w3) * env * (0.38 + 0.62 * energy + 0.22 * beat), -1, 1);
  }

  return { bands, waveform, energy, beat };
}

// Default SignalSource: playback clock + tempo + deterministic energy curve,
// with quick rise, slow fall, peak hold, and deterministic resync on time jumps.
export function createClockSignalSource() {
  const bands = new Float32Array(BAND_COUNT);
  const peaks = new Float32Array(BAND_COUNT);
  const peakHold = new Float32Array(BAND_COUNT);
  const fall = new Float32Array(BAND_COUNT);
  const waveform = new Float32Array(WAVE_COUNT);
  let energy = 0;
  let beat = 0;
  let lastSeed = 0;
  let lastTime = -1;

  function stepEnvelope(target, dt, playing) {
    const safeDt = clamp(dt, 1 / 120, 0.08);
    const riseK = 1 - Math.exp(-safeDt * 42);
    const waveK = 1 - Math.exp(-safeDt * 24);
    let maxVal = 0;

    for (let i = 0; i < BAND_COUNT; i++) {
      const want = playing ? target.bands[i] : 0;
      if (want >= bands[i]) {
        bands[i] += (want - bands[i]) * riseK;
        fall[i] = 0;
      } else {
        fall[i] += safeDt * 4.6;
        bands[i] = Math.max(want, bands[i] - fall[i] * safeDt);
      }
      if (bands[i] >= peaks[i]) {
        peaks[i] = bands[i];
        peakHold[i] = 0.26;
      } else if (peakHold[i] > 0) {
        peakHold[i] -= safeDt;
      } else {
        peakHold[i] -= safeDt;
        peaks[i] = Math.max(bands[i], peaks[i] - safeDt * Math.min(2.0, 0.45 - peakHold[i] * 2.2));
      }
      if (bands[i] > maxVal) maxVal = bands[i];
      if (peaks[i] > maxVal) maxVal = peaks[i];
    }

    for (let i = 0; i < WAVE_COUNT; i++) {
      const want = playing ? target.waveform[i] : 0;
      waveform[i] += (want - waveform[i]) * waveK;
    }

    const wantEnergy = playing ? target.energy : 0;
    const wantBeat = playing ? target.beat : 0;
    energy += (wantEnergy - energy) * (1 - Math.exp(-safeDt * 12));
    beat = wantBeat > beat ? beat + (wantBeat - beat) * riseK : beat * Math.exp(-safeDt * 7.5);
    return maxVal < 0.004 && energy < 0.004 && beat < 0.004;
  }

  function primeDeterministic(song, timeSec) {
    bands.fill(0);
    peaks.fill(0);
    peakHold.fill(0);
    fall.fill(0);
    waveform.fill(0);
    energy = 0;
    beat = 0;
    const steps = 12;
    const stepSec = 0.03;
    const start = Math.max(0, timeSec - steps * stepSec);
    for (let s = 1; s <= steps; s++) {
      const ts = start + s * stepSec;
      stepEnvelope(evaluateSongFrame(song, ts), stepSec, true);
    }
  }

  return {
    reset() {
      bands.fill(0);
      peaks.fill(0);
      peakHold.fill(0);
      fall.fill(0);
      waveform.fill(0);
      energy = 0;
      beat = 0;
      lastSeed = 0;
      lastTime = -1;
    },
    sample({ timeSec = 0, song = null, playing = false, dt = 1 / 60 } = {}) {
      const seed = songSeed(song);
      const t = Math.max(0, Number.isFinite(timeSec) ? timeSec : 0);
      const jumped = lastTime < 0 || seed !== lastSeed || Math.abs(t - lastTime) > 0.35;
      lastSeed = seed;
      lastTime = t;

      if (playing && jumped) {
        primeDeterministic(song, t);
        return { bands, peaks, waveform, energy, beat, settled: false };
      }

      const target = playing ? evaluateSongFrame(song, t) : null;
      const settled = stepEnvelope(target, dt, playing);
      return { bands, peaks, waveform, energy, beat, settled };
    },
  };
}

// Pluggable direct-sound adapter for a Web Audio AnalyserNode when direct audio is available.
export function createWebAudioSignalSource(analyserNode) {
  const bands = new Float32Array(BAND_COUNT);
  const peaks = new Float32Array(BAND_COUNT);
  const waveform = new Float32Array(WAVE_COUNT);
  const freqBuf = analyserNode ? new Uint8Array(analyserNode.frequencyBinCount || 128) : new Uint8Array(128);
  const timeBuf = analyserNode ? new Uint8Array(analyserNode.fftSize || 256) : new Uint8Array(256);

  return {
    reset() {
      bands.fill(0);
      peaks.fill(0);
      waveform.fill(0);
    },
    sample({ playing = false, dt = 1 / 60 } = {}) {
      if (!analyserNode || !playing) {
        const decay = Math.exp(-clamp(dt, 1 / 120, 0.08) * 10);
        let maxV = 0;
        for (let i = 0; i < BAND_COUNT; i++) {
          bands[i] *= decay;
          peaks[i] *= decay;
          if (bands[i] > maxV) maxV = bands[i];
        }
        for (let i = 0; i < WAVE_COUNT; i++) waveform[i] *= decay;
        return { bands, peaks, waveform, energy: maxV, beat: 0, settled: maxV < 0.004 };
      }
      analyserNode.getByteFrequencyData(freqBuf);
      analyserNode.getByteTimeDomainData(timeBuf);
      let energySum = 0;
      let bassSum = 0;
      for (let i = 0; i < BAND_COUNT; i++) {
        const start = Math.floor((i * freqBuf.length * 0.72) / BAND_COUNT);
        const end = Math.max(start + 1, Math.floor(((i + 1) * freqBuf.length * 0.72) / BAND_COUNT));
        let peak = 0;
        for (let k = start; k < end && k < freqBuf.length; k++) {
          if (freqBuf[k] > peak) peak = freqBuf[k];
        }
        const v = peak / 255;
        bands[i] = v >= bands[i] ? v : bands[i] * 0.86 + v * 0.14;
        peaks[i] = Math.max(bands[i], peaks[i] - dt * 0.55);
        energySum += bands[i];
        if (i < 5) bassSum += bands[i];
      }
      for (let i = 0; i < WAVE_COUNT; i++) {
        const idx = Math.floor((i * timeBuf.length) / WAVE_COUNT);
        waveform[i] = (timeBuf[idx] - 128) / 128;
      }
      return {
        bands,
        peaks,
        waveform,
        energy: clamp(energySum / BAND_COUNT, 0, 1),
        beat: clamp(bassSum / 5, 0, 1),
        settled: false,
      };
    },
  };
}

function parseColor(raw, fallback) {
  if (!raw) return fallback;
  const s = raw.trim();
  const hex = /^#([0-9a-f]{6})$/i.exec(s);
  if (hex) {
    return [parseInt(hex[1].slice(0, 2), 16), parseInt(hex[1].slice(2, 4), 16), parseInt(hex[1].slice(4, 6), 16)];
  }
  const rgb = /rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)/i.exec(s);
  if (rgb) return [Math.round(+rgb[1]), Math.round(+rgb[2]), Math.round(+rgb[3])];
  return fallback;
}

function mixRgb(a, b, t) {
  const k = clamp(t, 0, 1);
  return [
    Math.round(a[0] + (b[0] - a[0]) * k),
    Math.round(a[1] + (b[1] - a[1]) * k),
    Math.round(a[2] + (b[2] - a[2]) * k),
  ];
}

function rgba(c, a) {
  return `rgba(${c[0]},${c[1]},${c[2]},${clamp(a, 0, 1).toFixed(3)})`;
}

function readThemePalette() {
  if (typeof document === "undefined" || typeof getComputedStyle !== "function") {
    return {
      v1: [96, 110, 245],
      v2: [122, 162, 255],
      v3: [109, 136, 250],
      bg: [0, 0, 0],
      text: [221, 222, 226],
      ink: false,
    };
  }
  const css = getComputedStyle(document.documentElement);
  return {
    v1: parseColor(css.getPropertyValue("--viz-1") || css.getPropertyValue("--accent"), [96, 110, 245]),
    v2: parseColor(css.getPropertyValue("--viz-2") || css.getPropertyValue("--accent-2"), [122, 162, 255]),
    v3: parseColor(css.getPropertyValue("--viz-3"), [109, 136, 250]),
    bg: parseColor(css.getPropertyValue("--bg"), [0, 0, 0]),
    text: parseColor(css.getPropertyValue("--text"), [221, 222, 226]),
    ink: css.getPropertyValue("--viz-ink").trim() === "1",
  };
}

function detectWeakPhone() {
  if (typeof navigator === "undefined" || typeof matchMedia !== "function") return false;
  const narrowTouch = matchMedia("(max-width: 767px) and (pointer: coarse)").matches;
  const lowCores = typeof navigator.hardwareConcurrency === "number" && navigator.hardwareConcurrency <= 4;
  const lowMem = typeof navigator.deviceMemory === "number" && navigator.deviceMemory <= 4;
  return narrowTouch || (lowCores && lowMem);
}

// Finds the largest open focus center inside (w, h) that avoids an excluded YouTube dock rect.
function openCenter(w, h, ex) {
  if (!ex || ex.width <= 0 || ex.height <= 0) {
    return { cx: w * 0.5, cy: h * 0.5, radius: Math.min(w, h) * 0.34 };
  }
  const rightSpace = w - (ex.x + ex.width);
  const leftSpace = ex.x;
  if (rightSpace >= leftSpace && rightSpace > w * 0.35) {
    const cx = ex.x + ex.width + rightSpace * 0.5;
    const cy = h * 0.5;
    return { cx, cy, radius: Math.min(rightSpace * 0.42, h * 0.38) };
  }
  if (leftSpace > w * 0.35) {
    const cx = leftSpace * 0.5;
    const cy = h * 0.5;
    return { cx, cy, radius: Math.min(leftSpace * 0.42, h * 0.38) };
  }
  const topSpace = ex.y;
  const botSpace = h - (ex.y + ex.height);
  if (topSpace >= botSpace) {
    return { cx: w * 0.5, cy: topSpace * 0.5, radius: Math.min(w * 0.34, topSpace * 0.42) };
  }
  return { cx: w * 0.5, cy: ex.y + ex.height + botSpace * 0.5, radius: Math.min(w * 0.34, botSpace * 0.42) };
}

export function mountVisualizer(canvas, options = {}) {
  const ctx = canvas?.getContext?.("2d");
  if (!canvas || !ctx) {
    return {
      setPreset() {},
      getPreset: () => "bars",
      setSong() {},
      setPlaying() {},
      setSignalSource() {},
      setReducedMotion() {},
      resize() {},
      renderOnce() {},
      getMetrics: () => ({ frames: 0, avgMs: 0, p50Ms: 0, p95Ms: 0, maxMs: 0, targetFps: 60, active: false, preset: "bars" }),
      dispose() {},
    };
  }

  let preset = PRESETS.some((p) => p.id === options.preset) ? options.preset : "bars";
  let song = options.getSong ? options.getSong() : options.song || null;
  let playing = typeof options.isPlaying === "function" ? Boolean(options.isPlaying()) : Boolean(options.playing);
  let signalSource = options.signalSource || createClockSignalSource();
  const getTime = typeof options.getTime === "function" ? options.getTime : () => 0;
  const getExcludeRect = typeof options.getExcludeRect === "function" ? options.getExcludeRect : () => null;
  const reducedQuery = typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : { matches: false };
  let forcedReduced = typeof options.reducedMotion === "boolean" ? options.reducedMotion : null;
  const isReduced = () => (forcedReduced !== null ? forcedReduced : Boolean(reducedQuery.matches));

  const weakPhone = typeof options.weakPhone === "boolean" ? options.weakPhone : detectWeakPhone();
  const targetFps = Number(options.targetFps) > 0 ? Number(options.targetFps) : weakPhone ? 30 : 60;
  const minStepMs = 1000 / targetFps;
  const maxDpr = weakPhone ? 1.5 : 2;

  let palette = readThemePalette();
  let width = 0;
  let height = 0;
  let dpr = 1;
  let rafId = 0;
  let lastDrawAt = 0;
  let visible = true;
  let disposed = false;

  // Rolling frame render time metrics (last 180 frames).
  const frameDurations = [];
  let totalFrames = 0;

  function resize() {
    if (disposed) return;
    dpr = Math.min(typeof devicePixelRatio === "number" ? devicePixelRatio : 1, maxDpr);
    const rect = canvas.getBoundingClientRect();
    const cssW = Math.max(1, Math.round(rect.width || canvas.clientWidth || 640));
    const cssH = Math.max(1, Math.round(rect.height || canvas.clientHeight || 360));
    const pw = Math.round(cssW * dpr);
    const ph = Math.round(cssH * dpr);
    if (canvas.width !== pw || canvas.height !== ph) {
      canvas.width = pw;
      canvas.height = ph;
    }
    width = pw;
    height = ph;
  }

  function applyExcludeClip() {
    const ex = getExcludeRect();
    if (!ex || ex.width <= 0 || ex.height <= 0) return null;
    const pad = 4 * dpr;
    const x = Math.max(0, ex.x * dpr - pad);
    const y = Math.max(0, ex.y * dpr - pad);
    const w = ex.width * dpr + pad * 2;
    const h = ex.height * dpr + pad * 2;
    ctx.beginPath();
    ctx.rect(0, 0, width, height);
    ctx.rect(x, y, w, h);
    ctx.clip("evenodd");
    return { x, y, width: w, height: h };
  }

  function alphaFor(a) {
    const c = clamp(a, 0, 1);
    return palette.ink ? 1 - Math.pow(1 - c, 2.2) : c;
  }

  function drawBars(sig, ex) {
    const usedBands = 24;
    const all = usedBands * 2;
    // If YouTube dock sits on the left, shift bars into the open right region if wide enough;
    // otherwise draw full-width and let the even-odd clip draw cleanly around the dock.
    let areaX = 0;
    let areaW = width;
    if (ex && ex.x < width * 0.2 && width - (ex.x + ex.width) > width * 0.45) {
      areaX = ex.x + ex.width + 14 * dpr;
      areaW = width - areaX - 16 * dpr;
    } else {
      areaX = 16 * dpr;
      areaW = width - 32 * dpr;
    }
    const gap = Math.max(2 * dpr, Math.round(areaW * 0.0045));
    const colW = Math.max(2 * dpr, (areaW - gap * (all - 1)) / all);
    const floor = Math.round(height * 0.84);
    const wall = height * 0.72;
    const rowH = Math.max(6 * dpr, Math.round(height * 0.022));
    const rule = Math.max(1.5 * dpr, Math.round(rowH * 0.28));
    const glint = palette.ink ? palette.text : [255, 255, 255];
    const hot = mixRgb(palette.v2, glint, palette.ink ? 0.3 : 0.55);
    const bright = 0.76 + 0.24 * sig.beat;

    // Subtle atmospheric floor glow.
    const fg = ctx.createRadialGradient(
      areaX + areaW * 0.5,
      floor,
      wall * 0.05,
      areaX + areaW * 0.5,
      floor,
      areaW * 0.55,
    );
    fg.addColorStop(0, rgba(palette.v1, alphaFor(0.16 + 0.12 * sig.beat)));
    fg.addColorStop(1, rgba(palette.v1, 0));
    ctx.fillStyle = fg;
    ctx.fillRect(areaX, floor - wall * 0.65, areaW, wall * 0.65 + (height - floor));

    const rows = Math.ceil(wall / rowH) + 1;
    const rowFills = new Array(rows);
    for (let k = 0; k < rows; k++) {
      const up = clamp((k * rowH + rowH * 0.5) / wall, 0, 1);
      const col = up < 0.48 ? mixRgb(palette.v1, palette.v3, up / 0.48) : mixRgb(palette.v3, hot, (up - 0.48) / 0.52);
      const a = (0.34 + 0.58 * up) * bright;
      rowFills[k] = rgba(col, alphaFor(a));
    }

    const mirrorH = Math.max(4 * dpr, height - floor - 6 * dpr);
    for (let n = 0; n < all; n++) {
      const bi = n < usedBands ? usedBands - 1 - n : n - usedBands;
      const val = sig.bands[bi] || 0;
      const pk = sig.peaks[bi] || val;
      const x = areaX + n * (colW + gap);
      const lit = Math.max(2 * dpr, val * wall);

      let y = floor;
      for (let k = 0; y > floor - lit && k < rows; k++) {
        const top = Math.max(y - rowH + rule, floor - lit);
        ctx.fillStyle = rowFills[k];
        ctx.fillRect(x, top, colW, Math.max(1, y - top));
        y -= rowH;
      }

      // Peak cap.
      const capY = floor - pk * wall - 4 * dpr;
      ctx.fillStyle = rgba(hot, alphaFor(0.92));
      ctx.fillRect(x, capY, colW, 2.2 * dpr);

      // Floor reflection.
      const ref = Math.min(mirrorH, val * mirrorH * 1.35);
      if (ref > 1) {
        const g = ctx.createLinearGradient(0, floor + 2 * dpr, 0, floor + 2 * dpr + ref);
        g.addColorStop(0, rgba(palette.v1, alphaFor(0.28)));
        g.addColorStop(1, rgba(palette.v1, 0));
        ctx.fillStyle = g;
        ctx.fillRect(x, floor + 2 * dpr, colW, ref);
      }
    }
  }

  function drawHalo(sig, ex, tSec) {
    const { cx, cy, radius } = openCenter(width, height, ex);
    const innerR = Math.max(24 * dpr, radius * 0.52);
    const maxRay = Math.max(24 * dpr, radius * 0.72);
    const glint = palette.ink ? palette.text : [255, 255, 255];

    // Outer ambient bloom.
    const bloomR = innerR + maxRay * (1.05 + 0.16 * sig.beat);
    const bgGlow = ctx.createRadialGradient(cx, cy, innerR * 0.3, cx, cy, bloomR);
    bgGlow.addColorStop(0, rgba(palette.v1, alphaFor(0.24 + 0.14 * sig.beat)));
    bgGlow.addColorStop(0.55, rgba(palette.v2, alphaFor(0.11 + 0.08 * sig.energy)));
    bgGlow.addColorStop(1, rgba(palette.v2, 0));
    ctx.fillStyle = bgGlow;
    ctx.beginPath();
    ctx.arc(cx, cy, bloomR, 0, Math.PI * 2);
    ctx.fill();

    // Inner breathing ring.
    ctx.beginPath();
    ctx.arc(cx, cy, innerR * (0.96 + 0.06 * sig.beat), 0, Math.PI * 2);
    ctx.strokeStyle = rgba(palette.v2, alphaFor(0.45 + 0.3 * sig.beat));
    ctx.lineWidth = 1.8 * dpr;
    ctx.stroke();

    // Mirrored radial frequency rays (64 rays around the ring).
    const rays = BAND_COUNT * 2;
    const rot = tSec * 0.16;
    ctx.lineCap = "round";
    for (let i = 0; i < rays; i++) {
      const bi = i < BAND_COUNT ? i : rays - 1 - i;
      const val = sig.bands[bi] || 0;
      const pk = sig.peaks[bi] || val;
      const angle = (i / rays) * Math.PI * 2 - Math.PI * 0.5 + rot;
      const cos = Math.cos(angle);
      const sin = Math.sin(angle);
      const len = 4 * dpr + val * maxRay;
      const r0 = innerR + 3 * dpr;
      const r1 = r0 + len;
      const col = mixRgb(palette.v1, palette.v2, bi / (BAND_COUNT - 1));

      ctx.beginPath();
      ctx.moveTo(cx + cos * r0, cy + sin * r0);
      ctx.lineTo(cx + cos * r1, cy + sin * r1);
      ctx.strokeStyle = rgba(col, alphaFor(0.45 + 0.5 * val));
      ctx.lineWidth = Math.max(2 * dpr, (innerR * 0.095));
      ctx.stroke();

      // Peak dot.
      const rp = r0 + 5 * dpr + pk * maxRay;
      ctx.fillStyle = rgba(mixRgb(col, glint, 0.45), alphaFor(0.85));
      ctx.beginPath();
      ctx.arc(cx + cos * rp, cy + sin * rp, 1.8 * dpr, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  function drawWaveform(sig, ex, tSec) {
    const midY = height * 0.52;
    const amp = height * 0.28;
    const startX = ex && ex.x < width * 0.2 && width - (ex.x + ex.width) > width * 0.45 ? ex.x + ex.width + 12 * dpr : 0;
    const spanW = width - startX;

    // Three layered ribbons (Aurora-inspired).
    const layers = [
      { color: palette.v2, scale: 1.0, phase: 0, width: 2.2 * dpr, fillA: 0.14, strokeA: 0.58 },
      { color: palette.v3, scale: 0.78, phase: 1.4, width: 2.5 * dpr, fillA: 0.16, strokeA: 0.72 },
      { color: palette.v1, scale: 1.12, phase: 2.7, width: 3.0 * dpr, fillA: 0.22, strokeA: 0.92 },
    ];

    for (const layer of layers) {
      const pts = [];
      for (let i = 0; i < WAVE_COUNT; i++) {
        const u = i / (WAVE_COUNT - 1);
        const bi = Math.min(BAND_COUNT - 1, Math.floor(Math.abs(u - 0.5) * 2 * (BAND_COUNT - 1)));
        const bandPush = (sig.bands[bi] || 0) * 0.35;
        const drift = Math.sin(u * Math.PI * 3 + tSec * 0.9 + layer.phase) * 0.18 * (0.35 + sig.energy);
        const sample = (sig.waveform[i] || 0) * layer.scale + drift;
        const y = midY - (sample + bandPush * (layer.phase === 2.7 ? 0.55 : -0.35)) * amp;
        pts.push([startX + u * spanW, y]);
      }

      // Soft ribbon fill below curve.
      ctx.beginPath();
      ctx.moveTo(pts[0][0], midY + amp * 0.85);
      ctx.lineTo(pts[0][0], pts[0][1]);
      for (let i = 1; i < pts.length - 1; i++) {
        const mx = (pts[i][0] + pts[i + 1][0]) * 0.5;
        const my = (pts[i][1] + pts[i + 1][1]) * 0.5;
        ctx.quadraticCurveTo(pts[i][0], pts[i][1], mx, my);
      }
      ctx.lineTo(pts[pts.length - 1][0], pts[pts.length - 1][1]);
      ctx.lineTo(pts[pts.length - 1][0], midY + amp * 0.85);
      ctx.closePath();
      const grad = ctx.createLinearGradient(0, midY - amp, 0, midY + amp * 0.85);
      grad.addColorStop(0, rgba(layer.color, alphaFor(layer.fillA * (0.7 + 0.5 * sig.energy))));
      grad.addColorStop(1, rgba(layer.color, 0));
      ctx.fillStyle = grad;
      ctx.fill();

      // Soft outer halo stroke + crisp core stroke.
      ctx.beginPath();
      ctx.moveTo(pts[0][0], pts[0][1]);
      for (let i = 1; i < pts.length - 1; i++) {
        const mx = (pts[i][0] + pts[i + 1][0]) * 0.5;
        const my = (pts[i][1] + pts[i + 1][1]) * 0.5;
        ctx.quadraticCurveTo(pts[i][0], pts[i][1], mx, my);
      }
      ctx.lineTo(pts[pts.length - 1][0], pts[pts.length - 1][1]);
      ctx.strokeStyle = rgba(layer.color, alphaFor(layer.strokeA * 0.25));
      ctx.lineWidth = layer.width + 6 * dpr;
      ctx.stroke();
      ctx.strokeStyle = rgba(layer.color, alphaFor(layer.strokeA));
      ctx.lineWidth = layer.width;
      ctx.stroke();
    }
  }

  function drawAmbient(sig, ex, tSec) {
    const { cx, cy } = openCenter(width, height, ex);
    const orbit = Math.min(width, height) * 0.22;
    const baseR = Math.max(width, height) * (0.34 + 0.08 * sig.energy + 0.04 * sig.beat);

    const orbs = [
      {
        x: cx + Math.cos(tSec * 0.24) * orbit,
        y: cy + Math.sin(tSec * 0.19) * orbit * 0.7,
        r: baseR,
        col: palette.v1,
        a: 0.34 + 0.18 * sig.beat,
      },
      {
        x: cx - Math.cos(tSec * 0.17 + 1.1) * orbit * 1.15,
        y: cy - Math.sin(tSec * 0.22 + 0.8) * orbit * 0.8,
        r: baseR * 0.88,
        col: palette.v2,
        a: 0.28 + 0.15 * sig.energy,
      },
      {
        x: cx + Math.sin(tSec * 0.13 + 2.4) * orbit * 0.85,
        y: cy + Math.cos(tSec * 0.15 + 1.9) * orbit * 0.9,
        r: baseR * 0.72,
        col: palette.v3,
        a: 0.22 + 0.12 * sig.energy,
      },
    ];

    for (const o of orbs) {
      const g = ctx.createRadialGradient(o.x, o.y, 0, o.x, o.y, o.r);
      g.addColorStop(0, rgba(o.col, alphaFor(o.a)));
      g.addColorStop(0.55, rgba(o.col, alphaFor(o.a * 0.35)));
      g.addColorStop(1, rgba(o.col, 0));
      ctx.fillStyle = g;
      ctx.fillRect(0, 0, width, height);
    }

    // Subtle horizon shimmer line synced to low-frequency energy.
    const lineY = height * 0.82;
    const lg = ctx.createLinearGradient(0, lineY, width, lineY);
    lg.addColorStop(0, rgba(palette.v1, 0));
    lg.addColorStop(0.5, rgba(palette.v2, alphaFor(0.24 + 0.22 * sig.beat)));
    lg.addColorStop(1, rgba(palette.v1, 0));
    ctx.strokeStyle = lg;
    ctx.lineWidth = 1.5 * dpr;
    ctx.beginPath();
    ctx.moveTo(0, lineY);
    ctx.lineTo(width, lineY);
    ctx.stroke();
  }

  function renderFrame(dtSec, { staticFrame = false } = {}) {
    if (disposed) return true;
    const t0 = performance.now();
    if (!width || !height) resize();
    if (!width || !height) return true;

    const currentSong = options.getSong ? options.getSong() : song;
    const currentPlaying = typeof options.isPlaying === "function" ? Boolean(options.isPlaying()) : playing;
    const timeSec = Number(getTime()) || 0;

    let sig;
    if (staticFrame) {
      const snap = evaluateSongFrame(currentSong, timeSec > 0 ? timeSec : 34.2);
      sig = { bands: snap.bands, peaks: snap.bands, waveform: snap.waveform, energy: snap.energy, beat: snap.beat * 0.5, settled: true };
    } else {
      sig = signalSource.sample({ timeSec, song: currentSong, playing: currentPlaying, dt: dtSec });
    }

    ctx.clearRect(0, 0, width, height);
    ctx.save();
    const ex = applyExcludeClip();
    if (preset === "halo") drawHalo(sig, ex, timeSec);
    else if (preset === "waveform") drawWaveform(sig, ex, timeSec);
    else if (preset === "ambient") drawAmbient(sig, ex, timeSec);
    else drawBars(sig, ex);
    ctx.restore();

    const elapsed = performance.now() - t0;
    totalFrames++;
    frameDurations.push(elapsed);
    if (frameDurations.length > 180) frameDurations.shift();
    return Boolean(sig.settled);
  }

  function shouldRun() {
    if (disposed || !visible) return false;
    if (typeof document !== "undefined" && document.hidden) return false;
    if (isReduced()) return false;
    return true;
  }

  function stopLoop() {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
  }

  function tick(now) {
    rafId = 0;
    if (!shouldRun()) return;
    if (lastDrawAt && now - lastDrawAt < minStepMs * 0.88) {
      rafId = requestAnimationFrame(tick);
      return;
    }
    const dtSec = lastDrawAt ? (now - lastDrawAt) / 1000 : minStepMs / 1000;
    lastDrawAt = now;
    const settled = renderFrame(dtSec);
    const currentPlaying = typeof options.isPlaying === "function" ? Boolean(options.isPlaying()) : playing;
    if (currentPlaying || !settled) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function kick() {
    if (disposed) return;
    if (isReduced()) {
      stopLoop();
      renderFrame(0, { staticFrame: true });
      return;
    }
    if (!shouldRun()) {
      stopLoop();
      return;
    }
    if (!rafId) {
      lastDrawAt = 0;
      rafId = requestAnimationFrame(tick);
    }
  }

  // Listeners: visibility, intersection, resize, reduced-motion, theme changes.
  const onVis = () => {
    if (document.hidden) stopLoop();
    else kick();
  };
  const onTheme = () => {
    palette = readThemePalette();
    if (!rafId) renderFrame(0, { staticFrame: isReduced() });
  };
  const onReduced = () => kick();
  const onResize = () => {
    resize();
    if (!rafId) renderFrame(0, { staticFrame: isReduced() });
  };

  if (typeof document !== "undefined") document.addEventListener("visibilitychange", onVis);
  if (typeof window !== "undefined") {
    window.addEventListener("noobify-theme", onTheme);
    window.addEventListener("resize", onResize, { passive: true });
  }
  reducedQuery.addEventListener?.("change", onReduced);

  let io = null;
  if (typeof IntersectionObserver === "function") {
    io = new IntersectionObserver((entries) => {
      const e = entries[0];
      if (!e) return;
      visible = e.isIntersecting;
      if (!visible) stopLoop();
      else kick();
    });
    io.observe(canvas);
  }

  let ro = null;
  if (typeof ResizeObserver === "function") {
    ro = new ResizeObserver(onResize);
    ro.observe(canvas);
  }

  let mo = null;
  if (typeof MutationObserver === "function" && typeof document !== "undefined") {
    mo = new MutationObserver(onTheme);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  }

  resize();
  if (isReduced()) renderFrame(0, { staticFrame: true });
  else kick();

  return {
    setPreset(nextPreset) {
      if (!PRESETS.some((p) => p.id === nextPreset)) return;
      preset = nextPreset;
      if (isReduced()) renderFrame(0, { staticFrame: true });
      else {
        renderFrame(1 / targetFps);
        kick();
      }
    },
    getPreset() {
      return preset;
    },
    setSong(nextSong) {
      song = nextSong || null;
      if (isReduced()) renderFrame(0, { staticFrame: true });
      else kick();
    },
    setPlaying(nextPlaying) {
      playing = Boolean(nextPlaying);
      if (isReduced()) renderFrame(0, { staticFrame: true });
      else kick();
    },
    setSignalSource(src) {
      if (src && typeof src.sample === "function") {
        signalSource = src;
        kick();
      }
    },
    setReducedMotion(val) {
      forcedReduced = typeof val === "boolean" ? val : null;
      kick();
    },
    resize,
    renderOnce(opts) {
      return renderFrame(1 / targetFps, opts);
    },
    getMetrics() {
      const sorted = [...frameDurations].sort((a, b) => a - b);
      const n = sorted.length;
      const sum = sorted.reduce((acc, v) => acc + v, 0);
      return {
        frames: totalFrames,
        avgMs: n ? +(sum / n).toFixed(3) : 0,
        p50Ms: n ? +sorted[Math.floor(n * 0.5)].toFixed(3) : 0,
        p95Ms: n ? +sorted[Math.min(n - 1, Math.floor(n * 0.95))].toFixed(3) : 0,
        maxMs: n ? +sorted[n - 1].toFixed(3) : 0,
        targetFps,
        active: Boolean(rafId),
        preset,
      };
    },
    dispose() {
      disposed = true;
      stopLoop();
      if (typeof document !== "undefined") document.removeEventListener("visibilitychange", onVis);
      if (typeof window !== "undefined") {
        window.removeEventListener("noobify-theme", onTheme);
        window.removeEventListener("resize", onResize);
      }
      reducedQuery.removeEventListener?.("change", onReduced);
      io?.disconnect();
      ro?.disconnect();
      mo?.disconnect();
    },
  };
}
