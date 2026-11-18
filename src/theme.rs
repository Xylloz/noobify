//! The "rice": colours pulled from the desktop wallpaper, a blurred copy of it as
//! the window backdrop, and the system's Nerd Font for text and icons.

use eframe::egui::{self, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use std::path::PathBuf;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

pub const GAP: i8 = 8;
pub const RADIUS: u8 = 7;

#[derive(Clone, Copy)]
pub struct Palette {
    /// Solid colour behind everything, visible where there is no wallpaper.
    pub bg: Color32,
    /// Translucent fill of each tile, letting the blurred wallpaper through.
    pub tile: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent2: Color32,
}

static PALETTE: RwLock<Palette> = RwLock::new(Palette::FIRST_FRAME);
static NERD_FONT: AtomicBool = AtomicBool::new(false);

pub fn pal() -> Palette {
    *PALETTE.read().unwrap()
}

pub fn hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r, g, b].map(|v| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8)
}

const fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn rgba(c: [u8; 3], alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha)
}

/// The logo, drawn `size` pixels square as RGBA: a rounded badge shaded from the
/// accent to the second accent, with a bold lower-case "n" cut out of it.
pub fn logo(p: Palette, size: usize) -> Vec<u8> {
    const SUB: usize = 4; // samples per pixel edge, for smooth curves
    const RADIUS: f32 = 0.27;
    let (from, to, ink) = (p.accent.to_array(), p.accent2.to_array(), p.bg.to_array());
    let inside_badge = |x: f32, y: f32| {
        let (dx, dy) = ((x - 0.5).abs() - (0.5 - RADIUS), (y - 0.5).abs() - (0.5 - RADIUS));
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) <= RADIUS
    };
    // The "n": an arch over two round-footed stems, the left one rising to the top.
    let stem = |x: f32, y: f32, cx: f32, top: f32| (x - cx).hypot(y - y.clamp(top, 0.70)) <= 0.065;
    let on_letter = |x: f32, y: f32| {
        let d = (x - 0.5).hypot(y - 0.5);
        (y <= 0.5 && (0.115..=0.245).contains(&d)) || stem(x, y, 0.32, 0.325) || stem(x, y, 0.68, 0.5)
    };
    let mut rgba = Vec::with_capacity(size * size * 4);
    for py in 0..size {
        for px in 0..size {
            let (mut sum, mut hits) = ([0.0f32; 3], 0u32);
            for s in 0..SUB * SUB {
                let x = (px as f32 + ((s % SUB) as f32 + 0.5) / SUB as f32) / size as f32;
                let y = (py as f32 + ((s / SUB) as f32 + 0.5) / SUB as f32) / size as f32;
                if !inside_badge(x, y) {
                    continue;
                }
                // Shade runs corner to corner, with a soft light across the top.
                let (k, lift) = (((x + y) / 2.0 - 0.15) / 0.7, (0.5 - y).max(0.0) * 0.28);
                for c in 0..3 {
                    let badge = from[c] as f32 + (to[c] as f32 - from[c] as f32) * k.clamp(0.0, 1.0);
                    sum[c] += if on_letter(x, y) { ink[c] as f32 } else { badge + (255.0 - badge) * lift };
                }
                hits += 1;
            }
            let n = hits.max(1) as f32;
            rgba.extend([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, (hits * 255 / (SUB * SUB) as u32) as u8]);
        }
    }
    rgba
}

/// The logo as a window/taskbar icon, coloured from the current palette.
pub fn icon(p: Palette) -> egui::IconData {
    egui::IconData { rgba: logo(p, 64), width: 64, height: 64 }
}

/// The colour of an error message: readable on this theme's background.
pub fn danger() -> Color32 {
    if pal().light() { Color32::from_rgb(178, 34, 34) } else { Color32::LIGHT_RED }
}

/// A stable muted colour for `seed`, used for covers that have no artwork.
pub fn tint(seed: &str) -> Color32 {
    let hash = seed.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193));
    // Deep on the dark themes, pastel on the light one, so it sits with its surroundings.
    if pal().light() { rgb(hsl((hash % 360) as f32, 0.38, 0.8)) } else { rgb(hsl((hash % 360) as f32, 0.32, 0.26)) }
}

impl Palette {
    /// Placeholder shown for the first frame, before the wallpaper has been read.
    const FIRST_FRAME: Self = Self {
        bg: Color32::from_rgb(14, 14, 18),
        tile: Color32::from_rgb(22, 22, 28),
        border: Color32::from_rgb(60, 60, 75),
        hover: Color32::from_rgb(42, 42, 52),
        text: Color32::from_rgb(236, 236, 241),
        dim: Color32::from_rgb(154, 154, 168),
        accent: Color32::from_rgb(155, 125, 255),
        accent2: Color32::from_rgb(120, 200, 255),
    };

    /// `base` tints the surfaces, `pop` is the accent, `second` the quieter accent.
    /// Each is a (hue, saturation) pair.
    fn build(base: (f32, f32), pop: (f32, f32), second: (f32, f32)) -> Self {
        let (hue, tint) = (base.0, base.1.min(0.45));
        Self {
            bg: rgb(hsl(hue, tint * 0.6, 0.06)),
            tile: rgba(hsl(hue, tint * 0.6, 0.07), 128),
            border: rgba(hsl(hue, tint, 0.72), 96),
            hover: rgba(hsl(hue, tint * 0.8, 0.7), 44),
            text: rgb(hsl(hue, tint * 0.5, 0.92)),
            dim: rgb(hsl(hue, tint * 0.45, 0.66)),
            accent: rgb(hsl(pop.0, pop.1.clamp(0.6, 0.92), 0.66)),
            accent2: rgb(hsl(second.0, second.1.clamp(0.4, 0.75), 0.74)),
        }
    }
}

/// Where the current desktop wallpaper lives, if we can tell.
pub fn wallpaper_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("NOOBIFY_WALLPAPER") {
        return Some(p.into());
    }
    let mut candidates = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        // Windows keeps a copy of whatever wallpaper is currently set here.
        candidates.push(PathBuf::from(appdata).join("Microsoft/Windows/Themes/TranscodedWallpaper"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        // pywal and friends record the wallpaper path in this file.
        if let Ok(p) = std::fs::read_to_string(home.join(".cache/wal/wal")) {
            candidates.push(p.trim().into());
        }
        candidates.push(home.join(".config/noobify/wallpaper"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub struct Rice {
    pub palette: Palette,
    /// Blurred, darkened wallpaper to paint behind the tiles.
    pub backdrop: Option<ColorImage>,
}

/// Reads the wallpaper and derives the palette and backdrop. Slow-ish; run off the UI thread.
/// The themes, in the order the settings list them. The first follows the wallpaper.
pub const THEMES: [&str; 4] = ["Wallpaper", "Midnight", "Ember", "Paper"];

/// Where a theme saved before the list was cut down to four now lives (the old order
/// was Wallpaper, Midnight, Synthwave, Paper, Frost, Ember, Black).
pub fn migrated(old: u8) -> u8 {
    match old {
        0 => 0,
        3 => 3,
        5 => 2,
        _ => 1,
    }
}

impl Palette {
    /// The fixed themes. They have no wallpaper, but tiles stay see-through so the
    /// playing song's cover and the visualiser glow colour them from behind.
    fn fixed(theme: u8) -> Self {
        let c = Color32::from_rgb;
        match theme {
            // Charcoal warmed by firelight: orange and amber.
            2 => Self { bg: c(15, 10, 8), tile: rgba([36, 25, 20], 150), border: c(88, 58, 42), hover: c(62, 42, 31), text: c(248, 237, 227), dim: c(188, 164, 147), accent: c(255, 138, 64), accent2: c(255, 202, 122) },
            // The light theme: warm off-white paper, tiles a shade brighter and nearly
            // solid so the cover behind only tints them, near-black ink, and accents deep
            // enough to read as text on the paper and to carry pale text as a fill.
            3 => Self { bg: c(240, 236, 228), tile: rgba([252, 250, 246], 218), border: c(206, 198, 186), hover: c(229, 223, 212), text: c(30, 26, 22), dim: c(102, 94, 84), accent: c(194, 60, 26), accent2: c(22, 104, 138) },
            // Near-black and neutral with one green accent.
            _ => Self { bg: c(9, 9, 10), tile: rgba([27, 27, 30], 140), border: c(44, 44, 48), hover: c(40, 40, 44), text: c(240, 240, 240), dim: c(158, 158, 164), accent: c(48, 215, 110), accent2: c(126, 200, 255) },
        }
    }

    /// Whether this is a light theme (dark text on a pale background).
    pub fn light(&self) -> bool {
        self.bg.r() as u32 + self.bg.g() as u32 + self.bg.b() as u32 > 384
    }
}

/// Three colours that stand for a theme in the quick switcher: background and the
/// two accents. The wallpaper theme has no fixed colours, so it gets neutral ones.
pub fn swatch(theme: u8) -> (Color32, Color32, Color32) {
    if theme == 0 {
        return (Color32::from_rgb(52, 56, 66), Color32::from_rgb(214, 218, 226), Color32::from_rgb(128, 150, 190));
    }
    let p = Palette::fixed(theme);
    (p.bg, p.accent, p.accent2)
}

/// A song's cover as a window backdrop: shrunk, properly blurred and pulled towards
/// the theme's background so text on top stays readable. `wide` covers are video
/// stills, cut to the same middle square the app shows as the cover.
pub fn art_backdrop(bytes: &[u8], wide: bool) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgb8();
    let img = if wide {
        let (w, h) = img.dimensions();
        image::imageops::crop_imm(&img, (w as f32 * 0.22) as u32, 0, (w as f32 * 0.56) as u32, h).to_image()
    } else {
        img
    };
    let small = image::imageops::blur(&image::imageops::thumbnail(&img, 144, 144), 7.0);
    let p = pal();
    let keep = if p.light() { 0.4 } else { 0.5 };
    let [br, bg, bb, _] = p.bg.to_array();
    let mut pixels = small.into_raw();
    for px in pixels.chunks_exact_mut(3) {
        for (c, base) in px.iter_mut().zip([br, bg, bb]) {
            *c = (*c as f32 * keep + base as f32 * (1.0 - keep)) as u8;
        }
    }
    Some(ColorImage::from_rgb([144, 144], &pixels))
}

/// Whether the backdrop is the desktop wallpaper (lined up with the desktop) rather
/// than a picture of the theme's own (stretched over the window).
static WALLPAPER: AtomicBool = AtomicBool::new(true);

pub fn wallpapered() -> bool {
    WALLPAPER.load(Ordering::Relaxed)
}

/// A quiet backdrop for the plain dark themes: the background colour with two soft
/// pools of the theme's accents, so the tiles have something to sit on.
fn glow(p: Palette) -> ColorImage {
    const W: usize = 320;
    const H: usize = 200;
    let rgb = |c: Color32| [c.r() as f32, c.g() as f32, c.b() as f32];
    let (bg, a, b) = (rgb(p.bg), rgb(p.accent), rgb(p.accent2));
    let mut pixels = Vec::with_capacity(W * H * 3);
    for y in 0..H {
        for x in 0..W {
            let (fx, fy) = (x as f32 / W as f32, y as f32 / H as f32);
            let pool = |cx: f32, cy: f32, r: f32| (1.0 - ((fx - cx).powi(2) + ((fy - cy) * 0.7).powi(2)).sqrt() / r).clamp(0.0, 1.0).powi(2);
            let (ka, kb) = (pool(0.12, 0.05, 0.75) * 0.17, pool(0.95, 1.0, 0.8) * 0.13);
            for i in 0..3 {
                pixels.push((bg[i] + (a[i] - bg[i]) * ka + (b[i] - bg[i]) * kb).clamp(0.0, 255.0) as u8);
            }
        }
    }
    ColorImage::from_rgb([W, H], &pixels)
}

pub fn compute() -> Rice {
    // `--theme N` picks a theme for one run without changing the saved choice.
    let theme = std::env::args().skip_while(|a| a != "--theme").nth(1).and_then(|n| n.parse().ok()).unwrap_or_else(|| crate::config::load().theme);
    if theme != 0 {
        WALLPAPER.store(false, Ordering::Relaxed);
        return Rice { palette: Palette::fixed(theme), backdrop: Some(glow(Palette::fixed(theme))) };
    }
    WALLPAPER.store(true, Ordering::Relaxed);
    let fallback = Rice { palette: Palette::build((250.0, 0.3), (265.0, 0.7), (200.0, 0.6)), backdrop: None };
    let Some(path) = wallpaper_path() else { return fallback };
    let reader = match image::ImageReader::open(&path).and_then(|r| r.with_guessed_format()) {
        Ok(r) => r,
        Err(_) => return fallback,
    };
    let Ok(img) = reader.decode() else { return fallback };
    let img = img.to_rgb8();

    // Two hue votes over a thumbnail: `area` finds the colour that covers the most of
    // the picture (it tints the surfaces), `vivid` finds the one that pops (the accent).
    let small = image::imageops::thumbnail(&img, 128, 72);
    const BINS: usize = 36;
    let (mut area, mut vivid, mut sat_sum) = ([0f32; BINS], [0f32; BINS], [0f32; BINS]);
    for p in small.pixels() {
        let [r, g, b] = p.0.map(|v| v as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let delta = max - min;
        if delta < 0.05 || max < 0.12 {
            continue;
        }
        let sat = delta / max;
        let hue = 60.0
            * if max == r {
                ((g - b) / delta).rem_euclid(6.0)
            } else if max == g {
                (b - r) / delta + 2.0
            } else {
                (r - g) / delta + 4.0
            };
        let bin = ((hue / 360.0 * BINS as f32) as usize).min(BINS - 1);
        area[bin] += sat.sqrt();
        vivid[bin] += sat.powi(3) * max * max;
        sat_sum[bin] += sat;
    }
    // Smooth across neighbours so a hue split over two bins still wins.
    let smooth = |v: &[f32; BINS]| -> Vec<f32> { (0..BINS).map(|i| v[i] + 0.5 * (v[(i + 1) % BINS] + v[(i + BINS - 1) % BINS])).collect() };
    let (area_s, vivid_s) = (smooth(&area), smooth(&vivid));
    let best = |v: &[f32], ok: &dyn Fn(usize) -> bool| (0..BINS).filter(|&i| ok(i) && v[i] > 0.0).max_by(|&a, &b| v[a].total_cmp(&v[b]));
    let apart = |a: usize, b: usize| {
        let d = a.abs_diff(b);
        d.min(BINS - d) * 360 / BINS
    };
    let colour = |bin: usize| ((bin as f32 + 0.5) * 360.0 / BINS as f32, mean_sat(sat_sum[bin], area[bin]));
    let palette = match (best(&area_s, &|_| true), best(&vivid_s, &|_| true)) {
        (Some(base), Some(pop)) if vivid_s[pop] > 0.5 => {
            // Quieter accent: the surface colour itself if the accent contrasts with it,
            // otherwise the next most vivid hue that does.
            let second = if apart(base, pop) >= 50 { Some(base) } else { best(&vivid_s, &|i| apart(i, pop) >= 50 && vivid_s[i] > vivid_s[pop] * 0.1) };
            let pop_c = colour(pop);
            Palette::build(colour(base), pop_c, second.map_or((pop_c.0 + 35.0, pop_c.1), colour))
        }
        _ => fallback.palette, // greyscale wallpaper: nothing to pick up
    };

    // Backdrop: small, blurred and dimmed so text on top stays readable.
    let (w, h) = (480, (480 * img.height() / img.width().max(1)).max(1));
    let blurred = image::imageops::blur(&image::imageops::thumbnail(&img, w, h), 5.0);
    let [br, bg, bb, _] = palette.bg.to_array();
    let mut pixels = blurred.into_raw();
    for px in pixels.chunks_exact_mut(3) {
        for (c, base) in px.iter_mut().zip([br, bg, bb]) {
            *c = (*c as f32 * 0.74 + base as f32 * 0.26) as u8;
        }
    }
    let backdrop = ColorImage::from_rgb([w as usize, h as usize], &pixels);
    Rice { palette, backdrop: Some(backdrop) }
}

/// Typical saturation of a hue bin. `area` sums sqrt(sat), so this is an estimate that
/// leans slightly high, which suits accent colours.
fn mean_sat(sat_sum: f32, area: f32) -> f32 {
    if area <= 0.0 { 0.5 } else { (sat_sum / area).clamp(0.0, 1.0) }
}

/// Makes `palette` current and restyles egui's widgets to match.
/// The theme as chosen, before any fade or drift is mixed in.
static BASE: RwLock<Palette> = RwLock::new(Palette::FIRST_FRAME);
/// A change of theme in progress: the colours it started from, and when.
static FADE: std::sync::Mutex<Option<(Palette, std::time::Instant)>> = std::sync::Mutex::new(None);
/// How far (degrees of hue) the accents are currently turned by the music.
static TURNED: std::sync::Mutex<f32> = std::sync::Mutex::new(0.0);
static DRIFT: AtomicBool = AtomicBool::new(true);

/// Whether the accent colours wander with the music.
pub fn set_drift(on: bool) {
    DRIFT.store(on, Ordering::Relaxed);
}

/// `c` with its hue turned by `deg`, keeping how bright it looks.
fn turn(c: Color32, deg: f32) -> Color32 {
    let (s, k) = deg.to_radians().sin_cos();
    let [r, g, b] = [c.r() as f32, c.g() as f32, c.b() as f32];
    let mix = |x: f32, y: f32, z: f32| (r * x + g * y + b * z).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(
        mix(0.213 + k * 0.787 - s * 0.213, 0.715 - k * 0.715 - s * 0.715, 0.072 - k * 0.072 + s * 0.928),
        mix(0.213 - k * 0.213 + s * 0.143, 0.715 + k * 0.285 + s * 0.140, 0.072 - k * 0.072 - s * 0.283),
        mix(0.213 - k * 0.213 - s * 0.787, 0.715 - k * 0.715 + s * 0.715, 0.072 + k * 0.928 + s * 0.072),
    )
}

/// Switches to `palette`, fading from the colours on screen now.
pub fn apply(ctx: &egui::Context, palette: Palette) {
    *FADE.lock().unwrap() = Some((pal(), std::time::Instant::now()));
    *BASE.write().unwrap() = palette;
    ctx.request_repaint();
}

/// Call every frame. Carries a theme change through its fade, and lets the two accent
/// colours wander with the music: `mood` is the visualiser's own colour clock (0 to 6,
/// moving faster in loud passages), so the theme and the visualiser drift together.
/// `None` (nothing playing) lets the accents settle back to the theme's own.
pub fn tick(ctx: &egui::Context, mood: Option<f32>) {
    const FADE_SECS: f32 = 0.4;
    let base = *BASE.read().unwrap();
    let mut p = base;
    let mut fading = false;
    {
        let mut fade = FADE.lock().unwrap();
        if let Some((from, began)) = *fade {
            let k = began.elapsed().as_secs_f32() / FADE_SECS;
            if k >= 1.0 {
                *fade = None;
            } else {
                let k = k * k * (3.0 - 2.0 * k); // ease in and out
                let mix = |a: Color32, b: Color32| a.lerp_to_gamma(b, k);
                p = Palette { bg: mix(from.bg, base.bg), tile: mix(from.tile, base.tile), border: mix(from.border, base.border), hover: mix(from.hover, base.hover), text: mix(from.text, base.text), dim: mix(from.dim, base.dim), accent: mix(from.accent, base.accent), accent2: mix(from.accent2, base.accent2) };
                ctx.request_repaint();
            }
            fading = true; // the frame the fade ends on still has to land on the theme
        }
    }
    let mut turned = TURNED.lock().unwrap();
    let want = match mood {
        Some(m) if DRIFT.load(Ordering::Relaxed) => (m / 6.0 * std::f32::consts::TAU).sin() * 26.0,
        _ => 0.0,
    };
    // Styles are only rebuilt when the colour has moved enough to see.
    if fading || (want - *turned).abs() > 0.75 {
        if !fading {
            // Ease towards the wanted hue, so starting and stopping music never jumps.
            *turned += (want - *turned).clamp(-1.5, 1.5);
        }
        (p.accent, p.accent2) = (turn(p.accent, *turned), turn(p.accent2, -*turned * 0.7));
        paint(ctx, p);
        if (want - *turned).abs() > 0.75 {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

fn paint(ctx: &egui::Context, palette: Palette) {
    *PALETTE.write().unwrap() = palette;
    let p = palette;
    let mut v = if p.light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    // How solid the soft edges of letters are drawn. Thin strokes (a monospace face at
    // small sizes above all) fade into a dark background with the stock setting; this
    // gives them more weight without changing the font. Lower is heavier.
    v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(if p.light() { 0.8 } else { 0.4 });
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(RADIUS);
    v.menu_corner_radius = CornerRadius::same(5);
    // The fill of text boxes: a step darker than the tiles either way.
    v.extreme_bg_color = if p.light() { p.hover } else { p.bg.gamma_multiply(0.8) };
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent2;
    v.selection.bg_fill = p.accent.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.slider_trailing_fill = true;
    let radius = CornerRadius::same(4);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = radius;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.bg_fill = p.hover;
    v.widgets.inactive.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_fill = p.accent.gamma_multiply(0.35);
    v.widgets.hovered.weak_bg_fill = p.accent.gamma_multiply(0.25);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.bg_fill = p.accent.gamma_multiply(0.5);
    v.widgets.active.weak_bg_fill = p.accent.gamma_multiply(0.4);
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    ctx.set_visuals(v);
    // Keep scrollbars out of the content: reserve a gutter instead of overlaying it.
    ctx.all_styles_mut(|s| {
        s.spacing.scroll.floating_allocated_width = 12.0;
        // Lists sit on see-through tiles over a picture, so there is no single colour
        // for their ends to fade into; a fade would show as a band.
        s.spacing.scroll.fade.strength = 0.0;
    });
}

/// The heavier cut of the text font, for titles and the line being sung.
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Text is set in Segoe UI, the Windows interface font: proportional, drawn for
/// screens and far easier to read in sentences than a fixed-width face. The system's
/// JetBrainsMono Nerd Font supplies the icons and stays the monospace face. Both are
/// read from the PC, so nothing is bundled; whichever is missing is simply left out.
/// The space between an icon and the words after it: spaces are narrow in Segoe UI
/// and wide in a monospace face, so the count differs.
pub fn gap() -> &'static str {
    if MONO_TEXT.load(Ordering::Relaxed) { "  " } else { "    " }
}
static MONO_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the text font is a monospace one (wider letters, so some sizes differ).
pub fn mono_text() -> bool {
    MONO_TEXT.load(Ordering::Relaxed)
}


pub fn install_fonts(ctx: &egui::Context) {
    // `--font N` on the command line overrides the setting, for trying one out.
    let choice = std::env::args().skip_while(|a| a != "--font").nth(1).and_then(|n| n.parse().ok()).unwrap_or_else(|| crate::config::load().font);
    // The regular and heavier files of the text font. JetBrains Mono is the icon
    // font itself, so it needs no file of its own.
    MONO_TEXT.store(choice != 0, Ordering::Relaxed);
    let (regular, heavier) = match choice {
        1 => ("", ""),
        2 => ("CascadiaCode.ttf", ""),
        3 => ("consola.ttf", "consolab.ttf"),
        _ => ("segoeui.ttf", "seguisb.ttf"),
    };
    const FILE: &str = "JetBrainsMonoNerdFont-Regular.ttf";
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(p).join("Microsoft/Windows/Fonts"));
    }
    if let Some(p) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(p).join("Fonts"));
    }
    if let Some(p) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(&p).join(".local/share/fonts"));
        dirs.push(PathBuf::from(&p).join("Library/Fonts"));
    }
    for d in ["/usr/share/fonts/TTF", "/usr/share/fonts/truetype/jetbrains-mono", "/usr/share/fonts/JetBrainsMonoNerd"] {
        dirs.push(d.into());
    }
    let find = |file: &str| dirs.iter().find_map(|d| std::fs::read(d.join(file)).ok());
    let mut fonts = FontDefinitions::default();
    // Each family lists its fonts in order; a character missing from one is taken
    // from the next, which is how icons reach text set in Segoe UI.
    let mut text = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(bytes) = find(FILE) {
        fonts.font_data.insert("nerd".into(), FontData::from_owned(bytes).into());
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "nerd".into());
        text.insert(0, "nerd".into());
        NERD_FONT.store(true, Ordering::Relaxed);
    }
    let mut heavy = text.clone();
    if let Some(bytes) = (!regular.is_empty()).then(|| find(regular)).flatten() {
        fonts.font_data.insert("ui".into(), FontData::from_owned(bytes).into());
        text.insert(0, "ui".into());
        heavy.insert(0, "ui".into());
        if choice != 0 {
            // A monospace choice is used for everything, times and labels included.
            fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "ui".into());
        }
    }
    if let Some(bytes) = (!heavier.is_empty()).then(|| find(heavier)).flatten() {
        fonts.font_data.insert("ui-bold".into(), FontData::from_owned(bytes).into());
        heavy.insert(0, "ui-bold".into());
    }
    fonts.families.insert(FontFamily::Proportional, text);
    fonts.families.insert(bold(), heavy);
    ctx.set_fonts(fonts);
}

pub struct Icons {
    pub prev: &'static str,
    pub next: &'static str,
    pub shuffle: &'static str,
    pub repeat: &'static str,
    pub heart: &'static str,
    pub album: &'static str,
    pub search: &'static str,
    pub queue: &'static str,
    pub volume: &'static str,
    pub back: &'static str,
    pub playlist: &'static str,
    pub forward: &'static str,
    pub user: &'static str,
    pub volume_off: &'static str,
    pub volume_low: &'static str,
}

/// Nerd Font glyphs when available, plain emoji otherwise.
pub fn icons() -> &'static Icons {
    const NERD: Icons = Icons {
        prev: "\u{f048}",
        next: "\u{f051}",
        shuffle: "\u{f074}",
        repeat: "\u{f01e}",
        heart: "\u{f004}",
        album: "\u{f001}",
        search: "\u{f002}",
        queue: "\u{f03a}",
        volume: "\u{f028}",
        back: "\u{f053}",
        playlist: "\u{f0ca}",
        forward: "\u{f054}",
        user: "\u{f007}",
        volume_off: "\u{f026}",
        volume_low: "\u{f027}",
    };
    const PLAIN: Icons = Icons {
        prev: "⏮",
        next: "⏭",
        shuffle: "🔀",
        repeat: "🔁",
        heart: "♥",
        album: "💿",
        search: "🔍",
        queue: "☰",
        volume: "🔊",
        back: "⬅",
        playlist: "♫",
        forward: "➡",
        user: "👤",
        volume_off: "🔇",
        volume_low: "🔉",
    };
    if NERD_FONT.load(Ordering::Relaxed) { &NERD } else { &PLAIN }
}
