//! The "rice": colours pulled from the desktop wallpaper, copies of it as
//! the window backdrop, and the system's Nerd Font for text and icons.

use crate::Locked;
use crate::surface::{self, Glass, Surface, Tones};
use eframe::egui::{self, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};
use std::path::PathBuf;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::SystemTime;

pub const GAP: i8 = 8;
pub const RADIUS: u8 = 7;

/// A theme's colours: the one list of tokens every theme fills in, whether written
/// out (`DARK` and the rest) or worked out from a picture (`Palette::build`). Each is
/// the one colour everything of its kind is drawn in; the rest is shaded from these.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    /// The theme's background: solid, it fills popups and text boxes, and the logo
    /// is drawn on it.
    pub bg: Color32,
    /// Laid over the whole window first, under any backdrop picture: `bg` itself,
    /// except where the theme lets what is behind the window show through it.
    pub base: Color32,
    /// Translucent fill of each tile, letting the blurred wallpaper through.
    pub tile: Color32,
    /// Each tile's fill while the visualiser across the app is drawn behind it (see
    /// `lit_tiles`): `tile` itself, except where the tiles are too solid to show it.
    pub lit_tile: Color32,
    /// Edges of the tiles and lines between things.
    pub border: Color32,
    /// Under a row or button that is pointed at, and the fill of buttons.
    pub hover: Color32,
    pub text: Color32,
    /// Quieter text: second lines, times, hints.
    pub dim: Color32,
    /// What is chosen, playing or lit.
    pub accent: Color32,
    /// The quieter accent: links, and the logo's second colour.
    pub accent2: Color32,
}

static PALETTE: RwLock<Palette> = RwLock::new(Palette::FIRST_FRAME);
/// The same without the accents' motion (see `hue`): what they move round.
static STEADY: RwLock<Palette> = RwLock::new(Palette::FIRST_FRAME);

/// `p` with its accents where they rest, when it is the palette on screen with them in
/// motion. A turned accent is never harder to read than its own (see `hue::turned`), so what
/// is worked out for these holds for it, and need not be worked out again at every frame.
pub fn at_rest(p: &Palette) -> Palette {
    let steady = *STEADY.read().unwrap();
    if *p == (Palette { accent: p.accent, accent2: p.accent2, ..steady }) && *p == *PALETTE.read().unwrap() { steady } else { *p }
}

pub fn pal() -> Palette {
    if let Some(lent) = LENT.with(|l| l.get()) {
        return lent;
    }
    *PALETTE.read().unwrap()
}

thread_local! {
    /// The colours lent to what this thread draws (see `lend`), over the theme's own.
    static LENT: std::cell::Cell<Option<Palette>> = const { std::cell::Cell::new(None) };
}

/// How far the visualiser across the app is in behind the tiles this frame, 0 to 1
/// (as `f32` bits).
static LIT: AtomicU32 = AtomicU32::new(0);

/// Says how far the visualiser across the app is shown behind the tiles this frame
/// (0 to 1, as it fades), before they are drawn.
pub fn lit_tiles(k: f32) {
    LIT.store(k.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

/// The fill of a tile now: `tile`, turning to the lit tile (see `Palette::wide_tile`)
/// as the visualiser across the app comes in behind it. Exactly `tile` while it is
/// not shown.
pub fn tile_fill(p: &Palette) -> Color32 {
    let lit = f32::from_bits(LIT.load(Ordering::Relaxed));
    match crate::feel::solid_here() {
        // (A part's own ground is as solid as asked, or as its words need: see `feel`.)
        Some(a) => tile_fill_at(&as_solid(p, a), lit),
        None => tile_fill_at(p, lit),
    }
}

/// `p` with its tiles `a` solid, lit or not.
fn as_solid(p: &Palette, a: u8) -> Palette {
    let [r, g, b, _] = p.tile.to_srgba_unmultiplied();
    let tile = Color32::from_rgba_unmultiplied(r, g, b, a);
    Palette { tile, lit_tile: tile, ..*p }
}

/// What was worked out last for each of a few: the parts of the window can each have a ground
/// of their own, and are all drawn every frame.
struct Kept<K, V>(RwLock<Vec<(K, V)>>);

impl<K: PartialEq, V: Copy> Kept<K, V> {
    const fn new() -> Self {
        Self(RwLock::new(Vec::new()))
    }

    fn of(&self, key: K, make: impl FnOnce() -> V) -> V {
        if let Some((_, v)) = self.0.read().unwrap().iter().find(|(k, _)| *k == key) {
            return *v;
        }
        let v = make();
        let mut all = self.0.write().unwrap();
        if all.len() >= 6 {
            all.remove(0);
        }
        all.push((key, v));
        v
    }
}

fn tile_fill_at(p: &Palette, k: f32) -> Color32 {
    let own = floor_tile_now(p);
    if k <= 0.0 { own } else { own.lerp_to_gamma(lit_tile_now(p), k) }
}

/// The theme's tile over what is behind it now, as solid as its words need there
/// (see `Palette::floor_tile`): `tile` itself wherever they read on it already, which
/// is every theme over a dark picture or none. Worked out once per palette and ground.
fn floor_tile_now(p: &Palette) -> Color32 {
    floor_tile_with(p, pane().guarded)
}

/// `floor_tile_now` with the Readability Guard on or off: off, as solid as picked, and
/// no more.
fn floor_tile_with(p: &Palette, guarded: bool) -> Color32 {
    if !guarded {
        return p.tile;
    }
    let p = &at_rest(p);
    static KEPT: Kept<(Palette, [Color32; 3]), Color32> = Kept::new();
    let grounds = floor_grounds(p);
    KEPT.of((*p, grounds), || p.floor_tile(&grounds))
}

/// What the tiles of `p` lie over now, at its plainest, darkest and brightest: its
/// background, or its picture and the darkest and brightest parts of that (words can
/// lie over any part); for a theme seen through (Clear), its tint over a black and
/// over a white window, since what is behind the window can be anything.
fn floor_grounds(p: &Palette) -> [Color32; 3] {
    if p.base.a() < 255 {
        let (dark, bright) = (over(p.base, Color32::BLACK), over(p.base, Color32::WHITE));
        return [dark, dark, bright];
    }
    let plain = behind_tiles(p);
    let (dark, bright) = behind().picture.map_or((plain, plain), |t| (t.dark, t.bright));
    [plain, dark, bright]
}

/// How strongly the visualiser across the app is drawn behind the pages, as an
/// opacity (Now Playing's own is 1). The tiles over it are made as solid as their
/// words need (see `Palette::wide_tile`).
pub const WIDE_STRENGTH: f32 = 0.65;

/// Whether what is behind the tiles can be anything: a wallpaper, a picture with
/// bright and dark parts its average hides, or (Clear) whatever is behind the window.
static ANY_GROUND: AtomicBool = AtomicBool::new(true);

/// The lit tile for `p` now, over what is behind its tiles (any ground, where that
/// can be anything): worked out once per palette and ground.
fn lit_tile_now(p: &Palette) -> Color32 {
    lit_tile_with(p, pane().guarded)
}

/// `lit_tile_now` with the Readability Guard on or off, as `floor_tile_with`.
fn lit_tile_with(p: &Palette, guarded: bool) -> Color32 {
    if !guarded {
        return p.lit_tile;
    }
    let p = &at_rest(p);
    static KEPT: Kept<(Palette, bool, u8, Color32, [Color32; 3]), Color32> = Kept::new();
    let any = ANY_GROUND.load(Ordering::Relaxed);
    let ground = behind_tiles(p);
    let floor = floor_grounds(p);
    // (Any ground is seen through the tint, whatever these two are: see `any_grounds`.)
    KEPT.of((*p, any, pane().tint, ground, floor), || {
        let mut grounds = vec![ground];
        if any {
            grounds.extend(any_grounds(p));
        }
        // Over the tile as it is drawn without the visualiser (see `floor_tile_now`): a
        // theme whose lit tile is its tile is never less solid lit than not.
        let own = floor_tile_with(p, guarded);
        let floored = Palette { tile: own, lit_tile: if p.lit_tile == p.tile { own } else { p.lit_tile }, ..*p };
        floored.wide_tile(&grounds, WIDE_STRENGTH)
    })
}

/// Theater's glow from the bottom edge at its strongest, as an opacity (see
/// `views::paint_ambient`: 0.1, and up to 0.3 more with the bass).
pub const AMBIENT_GLOW_MOST: f32 = 0.4;

/// The most Theater's wash behind the lyrics may cover what is behind it, as an
/// opacity: the visualiser always shows through it.
pub const WASH_MOST: f32 = 0.75;

/// Theater's wash behind its lyrics for `p` now (see `Palette::lyric_wash`): over
/// what is behind its tiles (any ground, where that can be anything), the song's cover
/// laid over that at `cover`, under its lit tile. Worked out once per palette, ground,
/// cover and colours.
pub fn theater_wash(p: &Palette, cover: f32, inks: &[Color32]) -> Color32 {
    type Kept = (Palette, bool, u8, Color32, Color32, u32, Vec<Color32>, Color32);
    static KEPT: RwLock<Option<Kept>> = RwLock::new(None);
    let any = ANY_GROUND.load(Ordering::Relaxed);
    let ground = behind_tiles(p);
    // (The tile itself: with the guard switched, it is another over the same grounds.)
    let tile = lit_tile_now(p);
    let tint = pane().tint;
    if let Some((kp, ka, kt, kg, kl, kc, ki, wash)) = &*KEPT.read().unwrap()
        && *kp == *p
        && *ka == any
        && *kt == tint
        && *kg == ground
        && *kl == tile
        && *kc == cover.to_bits()
        && ki.as_slice() == inks
    {
        return *wash;
    }
    let mut grounds = vec![ground];
    if any {
        grounds.extend(any_grounds(p));
    }
    let wash = p.lyric_wash(&grounds, cover, WIDE_STRENGTH, tile, inks);
    *KEPT.write().unwrap() = Some((*p, any, tint, ground, tile, cover.to_bits(), inks.to_vec(), wash));
    wash
}

/// What the tiles of `p` can lie over when it could be anything: every grey and a
/// spread of colours dark to light, as the theme lays them behind its tiles (a
/// picture under Desktop's own tint, or a lighter one picked; Clear's tint over whatever
/// is behind the window).
fn any_grounds(p: &Palette) -> Vec<Color32> {
    let mut pictures: Vec<Color32> = (0..=255).step_by(15).map(|v| Color32::from_gray(v as u8)).collect();
    pictures.push(Color32::WHITE);
    for h in (0..360).step_by(30) {
        for l in [0.2, 0.45, 0.7, 0.9] {
            pictures.push(rgb(hsl(h as f32, 0.7, l)));
        }
    }
    let solid = |c: Color32| Color32::from_rgb(c.r(), c.g(), c.b());
    let shows = 1.0 - pane().tint.min(crate::surface::DESKTOP.tint) as f32 / 100.0;
    pictures.into_iter().map(|c| solid(if p.base.a() < 255 { over(p.base, c) } else { over(c.gamma_multiply(shows), p.bg) })).collect()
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

const fn rgba(c: [u8; 3], alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(c[0], c[1], c[2], alpha)
}

/// The logo in this palette's colours, `size` pixels square as RGBA.
pub fn logo(p: Palette, size: usize) -> Vec<u8> {
    let c = |c: Color32| [c.r(), c.g(), c.b()];
    crate::logo::draw(c(p.accent), c(p.accent2), c(p.bg), size)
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
        bg: rgb(crate::logo::INK),
        base: rgb(crate::logo::INK),
        tile: Color32::from_rgb(22, 22, 28),
        lit_tile: Color32::from_rgb(22, 22, 28),
        border: Color32::from_rgb(60, 60, 75),
        hover: Color32::from_rgb(42, 42, 52),
        text: Color32::from_rgb(236, 236, 241),
        dim: Color32::from_rgb(154, 154, 168),
        accent: rgb(crate::logo::ACCENT),
        accent2: rgb(crate::logo::ACCENT2),
    };

    /// `base` tints the surfaces, `pop` is the accent, `second` the quieter accent.
    /// Each is a (hue, saturation) pair.
    fn build(base: (f32, f32), pop: (f32, f32), second: (f32, f32)) -> Self {
        let (hue, tint) = (base.0, base.1.min(0.45));
        let p = Self {
            bg: rgb(hsl(hue, tint * 0.6, 0.06)),
            base: rgb(hsl(hue, tint * 0.6, 0.06)),
            tile: rgba(hsl(hue, tint * 0.6, 0.07), 128),
            lit_tile: rgba(hsl(hue, tint * 0.6, 0.07), 128),
            border: rgba(hsl(hue, tint, 0.72), 96),
            hover: rgba(hsl(hue, tint * 0.8, 0.7), 44),
            text: rgb(hsl(hue, tint * 0.5, 0.92)),
            dim: rgb(hsl(hue, tint * 0.45, 0.66)),
            accent: rgb(hsl(pop.0, pop.1.clamp(0.6, 0.92), 0.66)),
            accent2: rgb(hsl(second.0, second.1.clamp(0.4, 0.75), 0.74)),
        };
        // The accent is words too (the playing song's name, the chapter being read):
        // a blue or a violet at that lightness is too deep to read on a pointed-at
        // row, so it is made as light as that takes (its hue kept).
        Self { accent: p.reads(p.accent, &[p.bg], TEXT_CONTRAST), ..p }
    }

    /// The colours of a picture with no colour in it to pick up (or none read at all).
    fn neutral() -> Self {
        Self::build((250.0, 0.3), (265.0, 0.7), (200.0, 0.6))
    }

    /// Part way from `self` to `to`, every token alike.
    pub(crate) fn lerp(&self, to: &Self, k: f32) -> Self {
        let mix = |a: Color32, b: Color32| a.lerp_to_gamma(b, k);
        Self { bg: mix(self.bg, to.bg), base: mix(self.base, to.base), tile: mix(self.tile, to.tile), lit_tile: mix(self.lit_tile, to.lit_tile), border: mix(self.border, to.border), hover: mix(self.hover, to.hover), text: mix(self.text, to.text), dim: mix(self.dim, to.dim), accent: mix(self.accent, to.accent), accent2: mix(self.accent2, to.accent2) }
    }
}

/// The file behind the tiles now, for noticing that it is another.
pub fn picture_path() -> Option<PathBuf> {
    match picked().1 {
        Behind::Media => crate::own_wallpaper::live().path(),
        behind if behind.ground(1) == Ground::Wallpaper => wallpaper_path(),
        // (Not drawn there, but its colours are followed.)
        Behind::Glass if picked().2 => wallpaper_path(),
        _ => None,
    }
}

/// Where the current desktop wallpaper lives, if we can tell: Wallpaper Engine's
/// wallpaper while it runs (its preview picture), else the Windows one.
pub fn wallpaper_path() -> Option<PathBuf> {
    if let Some(p) = crate::args::var_os("NOOBIFY_WALLPAPER") {
        return Some(p.into());
    }
    if let Some(engine) = crate::wallpaper::engine() {
        return Some(engine.still);
    }
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        // What Windows says is set now. Empty means a plain colour: then there is no
        // picture, though the copy below still holds the last one there was (which is
        // how a dark plain desktop came to show some old wallpaper).
        let set = desktop_wallpaper()?;
        candidates.push(PathBuf::from(set));
        if let Some(appdata) = std::env::var_os("APPDATA") {
            // Windows' own copy of it, for a picture since moved or deleted.
            candidates.push(PathBuf::from(appdata).join("Microsoft/Windows/Themes/TranscodedWallpaper"));
        }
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

/// The desktop's wallpaper as Windows has it set: its file, or None for a plain colour.
#[cfg(windows)]
fn desktop_wallpaper() -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
    let mut buf = [0u16; 1024];
    // SAFETY: the buffer is as long as the length given, in characters.
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr().cast(), 0) };
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let path = String::from_utf16_lossy(&buf[..len]);
    (ok != 0 && !path.trim().is_empty()).then_some(path)
}

pub fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub struct Rice {
    pub palette: Palette,
    /// What is painted behind the tiles.
    pub backdrop: Option<Backdrop>,
    /// The glass the tiles are drawn as.
    pub glass: Glass,
    /// Its colours are the listener's own (`ColorMode::Custom`).
    pub custom: bool,
}

/// What is painted behind a theme's tiles.
#[derive(Clone)]
pub enum Backdrop {
    /// Two soft pools of the accents (see `glow`).
    Glow(Glow),
    /// The desktop's wallpaper, or the listener's own.
    Picture(Picture),
}

/// A picture behind the tiles, and how it measures.
#[derive(Clone)]
pub struct Picture {
    /// Its own number: another for every file read.
    pub id: u64,
    /// The listener's own, not the desktop's.
    pub own: bool,
    /// Its copies (see `surface::Copies`), sharpest first; none when the window has this
    /// very picture already (see `ON_SCREEN`), so a slider dragged reads no file again.
    pub levels: Vec<ColorImage>,
    tones: [Tones; 4],
}

/// All a theme's glow is made of (see `glow_at`): its background, its two accents, and how
/// strong it is (as `f32` bits). Nothing else of a theme makes it another.
pub type GlowKey = (Color32, Color32, Color32, u32);

#[derive(Clone)]
pub struct Glow {
    pub key: GlowKey,
    pub img: std::sync::Arc<ColorImage>,
    /// How it measures, taken once with it.
    tones: Option<Tones>,
}

impl Backdrop {
    /// How it measures under `glass` in `bg`: what words over it are checked against.
    fn tones(&self, glass: &Glass, bg: Color32) -> Option<Tones> {
        match self {
            Backdrop::Glow(glow) => glow.tones,
            Backdrop::Picture(p) => Some(crate::surface::tones(&p.tones, glass, bg)),
        }
    }
}

/// The Backdrop row: what the listener has behind the tiles, on whichever theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Behind {
    /// The theme's own background, plain or with its glow.
    #[default]
    Theme,
    /// The desktop's wallpaper (Wallpaper Engine's while it runs).
    Desktop,
    /// Whatever is behind the window, through Windows' frosted glass.
    Glass,
    /// Their own picture or loop (see `own_wallpaper`).
    Media,
}

impl Behind {
    pub const ALL: [Behind; 4] = [Behind::Theme, Behind::Desktop, Behind::Glass, Behind::Media];
    pub const NAMES: [&'static str; 4] = ["Theme", "Desktop", "Clear Glass", "Custom Media"];

    pub(crate) fn key(self) -> &'static str {
        ["theme", "desktop", "glass", "media"][self as usize]
    }

    /// What `n`'s tiles are then over.
    pub fn ground(self, n: u8) -> Ground {
        match self {
            Behind::Theme if theme(n).ground == Ground::Glass => Ground::Colour,
            Behind::Theme => theme(n).ground,
            Behind::Glass if glass::possible() => Ground::Glass,
            Behind::Desktop | Behind::Glass => Ground::Wallpaper,
            Behind::Media => Ground::Media,
        }
    }
}

impl serde::Serialize for Behind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.key().serialize(s)
    }
}

/// Read leniently: one this noobify doesn't know is the theme's own.
impl<'de> serde::Deserialize<'de> for Behind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let read = <serde_json::Value as serde::Deserialize>::deserialize(d)?;
        Ok(Self::ALL.into_iter().find(|b| read.as_str() == Some(b.key())).unwrap_or_default())
    }
}

/// What shows behind a theme's tiles.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ground {
    /// The desktop's wallpaper (Wallpaper Engine's while it runs, else Windows'),
    /// blurred and lined up with the desktop; the colours are picked up from it.
    Wallpaper,
    /// The background colour alone.
    Colour,
    /// The background colour with two soft pools of the accents (see `glow`).
    Gradient,
    /// Whatever is behind the window, blurred by Windows (see `glass`).
    Glass,
    /// The listener's own picture or loop (see `own_wallpaper`).
    Media,
}

impl Ground {
    /// Whether the tiles are panes of glass over it: it is a picture, or the window's behind.
    pub fn glazed(self) -> bool {
        matches!(self, Ground::Wallpaper | Ground::Glass | Ground::Media)
    }

    /// Whether noobify draws a picture there itself.
    pub fn pictured(self) -> bool {
        matches!(self, Ground::Wallpaper | Ground::Media)
    }
}

/// One theme: its name, what is behind its tiles, and its colours.
pub struct Theme {
    /// The number the settings (and a theme code) know it by, always its own.
    pub n: u8,
    pub name: &'static str,
    pub ground: Ground,
    /// Its colours, or None for Desktop, which picks them up from the wallpaper.
    pub palette: Option<Palette>,
    /// Background and the two accents, standing for it in the quick switcher.
    pub swatch: [Color32; 3],
}

/// The number of a theme there was, Skyline: never given to another. Settings saved in
/// it start again from the default theme (see `config::settle_theme`).
pub const RETIRED: u8 = 5;

/// The themes, in the order of the numbers the settings save (the pickers' order is
/// `LISTED`). Desktop takes its colours from the desktop's wallpaper.
pub static THEMES: [Theme; 11] = [
    Theme { n: 0, name: "Desktop", ground: Ground::Wallpaper, palette: None, swatch: [c(52, 56, 66), c(214, 218, 226), c(128, 150, 190)] },
    Theme { n: 1, name: "Dark", ground: Ground::Colour, palette: Some(DARK), swatch: [DARK.bg, DARK.accent, DARK.accent2] },
    Theme { n: 2, name: "Midnight", ground: Ground::Colour, palette: Some(MIDNIGHT), swatch: [MIDNIGHT.bg, MIDNIGHT.accent, MIDNIGHT.accent2] },
    Theme { n: 3, name: "Light", ground: Ground::Gradient, palette: Some(LIGHT), swatch: [LIGHT.bg, LIGHT.accent, LIGHT.accent2] },
    Theme { n: 4, name: "Ember", ground: Ground::Gradient, palette: Some(EMBER), swatch: [EMBER.bg, EMBER.accent, EMBER.accent2] },
    // Frost ringing ice blue and lilac.
    Theme { n: 6, name: "Clear", ground: Ground::Glass, palette: Some(CLEAR), swatch: [c(206, 220, 234), CLEAR.accent, CLEAR.accent2] },
    // The moods: each its own ten colours and a glow of its two accents, as Ember's.
    Theme { n: 7, name: "Dusk", ground: Ground::Gradient, palette: Some(DUSK), swatch: [DUSK.bg, DUSK.accent, DUSK.accent2] },
    Theme { n: 8, name: "Sakura", ground: Ground::Gradient, palette: Some(SAKURA), swatch: [SAKURA.bg, SAKURA.accent, SAKURA.accent2] },
    Theme { n: 9, name: "Moss", ground: Ground::Gradient, palette: Some(MOSS), swatch: [MOSS.bg, MOSS.accent, MOSS.accent2] },
    Theme { n: 10, name: "Nord", ground: Ground::Gradient, palette: Some(NORD), swatch: [NORD.bg, NORD.accent, NORD.accent2] },
    Theme { n: 11, name: "Abyss", ground: Ground::Gradient, palette: Some(ABYSS), swatch: [ABYSS.bg, ABYSS.accent, ABYSS.accent2] },
];

/// The themes in the order the pickers list them. (Desktop, Dusk, Moss and Nord are no
/// longer offered, and are here for the settings, theme codes and saved themes that name
/// them: see `now`.)
pub const LISTED: [u8; 7] = [6, 2, 1, 3, 8, 4, 11];

/// The theme after `n` in the pickers (Ctrl+T), round to the first again.
pub fn next(n: u8) -> u8 {
    let at = LISTED.iter().position(|t| *t == n).unwrap_or(LISTED.len() - 1);
    LISTED[(at + 1) % LISTED.len()]
}

/// How a theme of any list is said now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Now {
    pub theme: u8,
    /// What it always had behind its tiles; None where that is the listener's to say.
    pub backdrop: Option<Behind>,
    pub picture_colors: bool,
    /// The theme no longer offered whose colours these are (see `ThemeOverrides::kept`).
    pub kept: Option<u8>,
}

/// Theme `n` as it is said now: Desktop is Dark over the desktop, in the colours picked up
/// from it, and Dusk, Moss and Nord are their own colours laid over Ember, whose glow is
/// made as theirs is.
pub fn now(n: u8) -> Now {
    let as_is = Now { theme: n, backdrop: None, picture_colors: false, kept: None };
    match n {
        0 => Now { theme: 1, backdrop: Some(Behind::Desktop), picture_colors: true, ..as_is },
        6 => Now { backdrop: Some(Behind::Glass), ..as_is },
        7 | 9 | 10 => Now { theme: 4, kept: Some(n), ..as_is },
        _ => as_is,
    }
}

/// The theme a code names for `theme` over `behind`: Dark over the desktop in its colours is
/// said as Desktop, which is what it was and what every noobify reads.
pub fn code_number(theme: u8, behind: Behind, picture_colors: bool) -> u8 {
    if (theme, behind, picture_colors) == (1, Behind::Desktop, true) { 0 } else { theme }
}

/// Why there is no glass here, if there isn't (Clear Glass is then the desktop's wallpaper).
pub fn no_glass() -> Option<&'static str> {
    (!glass::possible()).then_some(NO_GLASS)
}

/// Windows 10 is told what the glass would take; a Mac or Linux, which no version of Windows
/// is the answer for, only that it isn't here.
const NO_GLASS: &str = if cfg!(windows) { "Clear Glass needs Windows 11: here it shows your wallpaper, frosted." } else { concat!("Clear Glass isn't available on ", crate::os::this_pc!(), ": here it shows your wallpaper, frosted.") };

/// The theme saved as `n`, if this noobify has it.
pub fn numbered(n: u8) -> Option<&'static Theme> {
    THEMES.iter().find(|t| t.n == n)
}

/// The theme saved as `n`; one this noobify doesn't know is Dark.
pub fn theme(n: u8) -> &'static Theme {
    numbered(n).unwrap_or(&THEMES[1])
}

/// Where a theme saved in an earlier list now lives. List 0 was Wallpaper, Midnight,
/// Synthwave, Paper, Frost, Ember, Black; list 1 was Wallpaper, Dark, Ember, Paper,
/// Midnight. Anything else falls back to Dark.
pub fn migrated(old: u8, list: u8) -> u8 {
    match (list, old) {
        (_, 0) => 0,
        (0, 3) | (1, 3) => 3,
        (0, 5) | (1, 2) => 4,
        (0, 6) | (1, 4) => 2,
        _ => 1,
    }
}

// ---- The listener's own colours over a theme (Settings, Theme colors).

/// How much of a theme's colours the listener has made their own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ColorMode {
    /// The theme as it comes.
    #[default]
    Theme,
    /// The two accents picked, on whichever theme: kept when the theme is changed.
    Accent,
    /// Any of its colours picked, over this theme: a change of theme starts again
    /// from the new one.
    Custom,
}

impl ColorMode {
    pub const ALL: [ColorMode; 3] = [ColorMode::Theme, ColorMode::Accent, ColorMode::Custom];

    /// As it is written in config.json and (its first letter) in a theme code.
    pub(crate) fn key(self) -> &'static str {
        match self {
            ColorMode::Theme => "theme",
            ColorMode::Accent => "accent",
            ColorMode::Custom => "custom",
        }
    }

    /// Read back; anything this noobify doesn't know is the theme as it comes.
    pub(crate) fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|m| m.key() == key).unwrap_or_default()
    }
}

/// A colour as the listener picks it: red, green and blue, solid.
pub type Rgb = [u8; 3];

/// The colours of a theme the listener can set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Accent,
    Secondary,
    Text,
    Muted,
    Background,
    Tiles,
    Border,
}

impl Slot {
    pub const ALL: [Slot; 7] = [Slot::Accent, Slot::Secondary, Slot::Text, Slot::Muted, Slot::Background, Slot::Tiles, Slot::Border];

    /// As Settings names it.
    pub fn name(self) -> &'static str {
        ["Accent", "Secondary", "Text", "Muted text", "Background", "Tiles", "Border"][self as usize]
    }

    /// As it is written in config.json: the palette's own name for it.
    pub(crate) fn key(self) -> &'static str {
        ["accent", "accent2", "text", "dim", "bg", "tile", "border"][self as usize]
    }

    /// As it is written in a theme code: one letter.
    fn letter(self) -> &'static str {
        ["a", "s", "t", "m", "g", "p", "e"][self as usize]
    }

    /// This colour of `p`, solid.
    pub fn of(self, p: &Palette) -> Rgb {
        let c = [p.accent, p.accent2, p.text, p.dim, p.bg, p.tile, p.border][self as usize];
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        [r, g, b]
    }
}

/// How see-through the listener can make the tiles, as an alpha out of 255: never
/// so thin that there is no tile. Drawn as picked, over whatever is behind (but with the
/// Readability Guard switched on by hand, see `ThemeOverrides::own_glass`).
pub const TILE_ALPHA: std::ops::RangeInclusive<u8> = 60..=255;
/// How strong the listener can make the glow behind the tiles, as a percentage of
/// the theme's own (0: none).
pub const GLOW_MOST: u8 = 200;

/// What the listener changed of a theme's colours: only what was changed is here
/// (and written to config.json), the rest is the theme's. Read leniently: a colour
/// that makes no sense is one not set, so settings are never refused for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ThemeOverrides {
    pub mode: ColorMode,
    /// By `Slot`. With `mode` Accent only the two accents count.
    colors: [Option<Rgb>; 7],
    /// How solid the tiles are (see `TILE_ALPHA`).
    pub tile_alpha: Option<u8>,
    /// The glow behind the tiles, as a percentage of the theme's own (see
    /// `GLOW_MOST`): 0 for none, and on a theme without one (Dark, Midnight) it adds
    /// one. Not for a theme with a picture or glass behind it.
    pub glow: Option<u8>,
    /// The glass of Desktop and Clear (see `surface`), whatever the mode: it is of the
    /// panes, not the colours, so it stays through a change of theme.
    pub surface: Surface,
    /// The theme no longer offered (Dusk, Moss or Nord) whose own colours these lie over, in
    /// place of the theme's: what a listener had is what they have (see `now`). Goes with a
    /// change of theme.
    pub kept: Option<u8>,
}

/// `#rrggbb`.
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A colour typed as `#rrggbb` or `rrggbb`: six hex digits exactly, nothing else.
pub fn parse_hex(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let at = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

/// The quieter accent that goes with an accent picked alone: its neighbour round
/// the wheel, paler and softer, as the themes' own second accents are to their first.
pub fn second_of(accent: Rgb) -> Rgb {
    let (h, s, l) = to_hsl(Color32::from_rgb(accent[0], accent[1], accent[2]));
    hsl(h + 32.0, s * 0.8, (l + 0.12).clamp(0.3, 0.86))
}

/// The accents offered in Settings by name, each with the quieter one that goes
/// with it.
pub const ACCENTS: [(&str, Rgb, Rgb); 10] = [
    ("Crimson", [229, 72, 77], [255, 150, 138]),
    ("Ember", [255, 138, 64], [255, 202, 122]),
    ("Amber", [255, 176, 46], [255, 214, 140]),
    ("Gold", [240, 200, 80], [250, 228, 160]),
    ("Emerald", [62, 207, 142], [150, 230, 190]),
    ("Cyan", [64, 200, 224], [160, 226, 240]),
    ("Indigo", [110, 124, 248], [168, 180, 255]),
    ("Violet", [168, 120, 255], [212, 180, 255]),
    ("Rose", [255, 128, 170], [255, 190, 200]),
    ("Bone", [226, 220, 204], [180, 176, 166]),
];

/// What a theme code starts with.
pub const CODE_PREFIX: &str = "noobify-theme:";
/// The longest a theme code can be (a full one is under 130 characters).
const CODE_MOST: usize = 160;
/// The keys of a theme code that say its glass: frost, tint, gloss and the guard.
const CODE_GLASS: [&str; 4] = ["f", "i", "l", "r"];

impl ThemeOverrides {
    /// Nothing picked, in `mode`.
    pub fn none(mode: ColorMode) -> Self {
        Self { mode, ..Self::default() }
    }

    pub fn get(&self, slot: Slot) -> Option<Rgb> {
        self.colors[slot as usize]
    }

    pub fn set(&mut self, slot: Slot, colour: Option<Rgb>) {
        self.colors[slot as usize] = colour;
    }

    /// Nothing set at all: as settings from before there were any, and not written.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Only what counts in its mode: nothing for the theme as it comes, the two
    /// accents for Accent, everything for Custom.
    fn counted(&self) -> Self {
        match self.mode {
            ColorMode::Theme => Self { surface: self.surface, kept: self.kept, ..Self::default() },
            ColorMode::Accent => {
                let mut only = Self { mode: ColorMode::Accent, surface: self.surface, kept: self.kept, ..Self::default() };
                only.set(Slot::Accent, self.get(Slot::Accent));
                only.set(Slot::Secondary, self.get(Slot::Secondary));
                only
            }
            ColorMode::Custom => *self,
        }
    }

    /// Whether it changes any colour of the theme it is laid on.
    pub fn changes(&self) -> bool {
        self.counted() != self.uncoloured()
    }

    /// The theme's own colours again, the mode and the glass as they are.
    pub fn uncoloured(&self) -> Self {
        Self { surface: self.surface, kept: self.kept, ..Self::none(self.mode) }
    }

    /// As the theme is changed for another: the accents picked in Accent stay, on
    /// whichever theme; Custom starts again from the new theme's own colours.
    pub fn on_new_theme(&self) -> Self {
        let this = Self { kept: None, ..*self };
        match self.mode {
            ColorMode::Custom => this.uncoloured(),
            _ => {
                let mut kept = this.uncoloured();
                kept.set(Slot::Accent, self.get(Slot::Accent));
                kept.set(Slot::Secondary, self.get(Slot::Secondary));
                kept
            }
        }
    }

    /// `own` (a theme's colours) with what was picked laid over it, as picked: see
    /// `dressed` for it made readable.
    pub fn laid_on(&self, own: Palette) -> Palette {
        let o = self.counted();
        let solid = |c: Rgb| Color32::from_rgb(c[0], c[1], c[2]);
        let mut p = own;
        if let Some(c) = o.get(Slot::Accent) {
            p.accent = solid(c);
        }
        if let Some(c) = o.get(Slot::Secondary) {
            p.accent2 = solid(c);
        }
        if let Some(c) = o.get(Slot::Text) {
            p.text = solid(c);
        }
        if let Some(c) = o.get(Slot::Muted) {
            p.dim = solid(c);
        }
        if let Some(c) = o.get(Slot::Background) {
            p.bg = solid(c);
            // (A theme seen through keeps its tint over the window.)
            if own.base.a() == 255 {
                p.base = p.bg;
            }
        }
        if o.get(Slot::Tiles).is_some() || o.tile_alpha.is_some() {
            let [r, g, b] = o.get(Slot::Tiles).unwrap_or(Slot::Tiles.of(&own));
            let alpha = o.tile_alpha.map_or(own.tile.a(), |a| a.clamp(*TILE_ALPHA.start(), *TILE_ALPHA.end()));
            p.tile = Color32::from_rgba_unmultiplied(r, g, b, alpha);
            // Lit, the same tile: as see-through as it was asked to be. With no more than its
            // colour picked, Midnight's stays as see-through as the theme's lit one.
            p.lit_tile = if o.tile_alpha.is_some() || own.lit_tile == own.tile { p.tile } else { Color32::from_rgba_unmultiplied(r, g, b, own.lit_tile.a()) };
        }
        if let Some([r, g, b]) = o.get(Slot::Border) {
            p.border = Color32::from_rgba_unmultiplied(r, g, b, own.border.a());
        }
        // A pointed-at row goes with the ground it is on: with that changed it is
        // the tile, a step towards the words on it.
        if o.get(Slot::Background).is_some() || o.get(Slot::Tiles).is_some() {
            let [r, g, b] = Slot::Tiles.of(&p);
            p.hover = Color32::from_rgb(r, g, b).lerp_to_gamma(Color32::from_rgb(p.text.r(), p.text.g(), p.text.b()), 0.14);
        }
        p
    }

    /// How strong the glow behind the tiles of a theme on `ground` is, 1 being the
    /// theme's own; None for no glow (and for a theme with something else behind it).
    fn glow_on(&self, ground: Ground) -> Option<f32> {
        let asked = self.counted().glow.map(|g| g.min(GLOW_MOST) as f32 / 100.0);
        match ground {
            Ground::Gradient => Some(asked.unwrap_or(1.0)).filter(|k| *k > 0.0),
            Ground::Colour => asked.filter(|k| *k > 0.0),
            _ => None,
        }
    }

    /// A theme (its colours and backdrop as `rice`, over `ground`) as the listener's
    /// own colours leave it: laid over it, its glow in them and as strong as asked.
    /// Nothing picked, it is `rice` itself, untouched.
    ///
    /// An accent picked in Accent goes on any theme, so it is made to read as words on this
    /// one (see `Palette::settled`). Custom's colours are drawn exactly as picked: what is
    /// hard to read is only said (see `Palette::faint`).
    pub fn dressed(&self, rice: Rice, ground: Ground) -> Rice {
        let own = self.own_glass(ground);
        // (Without glass there is no switch for the guard to be seen on, so none is heard.)
        let glass = if ground.glazed() { Glass::of(own, &self.surface) } else { own };
        let mut rice = Rice { glass, custom: self.mode == ColorMode::Custom, ..rice };
        // (The tint is the colour laid over the window, all but as solid as asked.)
        if ground == Ground::Glass && self.surface.tint.is_some() {
            let [r, g, b] = rice.palette.window_tint();
            rice.palette.base = Color32::from_rgba_unmultiplied(r, g, b, (glass.tint as f32 * 2.55).round() as u8);
        }
        if !self.changes() {
            return rice;
        }
        let glows = matches!(ground, Ground::Gradient | Ground::Colour);
        let glow = |palette: Palette| self.glow_on(ground).map(|k| Backdrop::Glow(glow_at(palette, k)));
        let mut palette = self.laid_on(rice.palette);
        let mut backdrop = if glows { glow(palette) } else { rice.backdrop };
        if !rice.custom && rice.glass.guarded {
            // (Twice: the glow is of the accents, and they are settled over the glow.)
            for _ in 0..2 {
                palette = palette.settled(&grounds_under(&palette, backdrop.as_ref(), &rice.glass));
                if glows {
                    backdrop = glow(palette);
                }
            }
        }
        Rice { palette, backdrop, ..rice }
    }

    /// The glass a theme on `ground` has of its own under these: over the listener's own
    /// colours (Custom) the Readability Guard is off until they switch it on.
    pub(crate) fn own_glass(&self, ground: Ground) -> Glass {
        Glass { guarded: self.mode != ColorMode::Custom, ..own_glass(ground) }
    }



    /// These over the theme no longer offered `kept`, or over none.
    pub fn over_kept(self, kept: Option<u8>) -> Self {
        Self { kept, ..self }
    }

    /// As config.json holds it: only what is set.
    fn to_json(self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        if self.mode != ColorMode::Theme {
            map.insert("mode".into(), self.mode.key().into());
        }
        for slot in Slot::ALL {
            if let Some(c) = self.get(slot) {
                map.insert(slot.key().into(), hex(c).into());
            }
        }
        if let Some(a) = self.tile_alpha {
            map.insert("tile_alpha".into(), a.into());
        }
        if let Some(g) = self.glow {
            map.insert("glow".into(), g.into());
        }
        self.surface.write(&mut map);
        if let Some(t) = self.kept.and_then(numbered) {
            map.insert("kept".into(), t.name.into());
        }
        serde_json::Value::Object(map)
    }

    /// Read back from config.json, whatever is there: what makes no sense is not set.
    fn from_json(value: &serde_json::Value) -> Self {
        let mut o = Self::default();
        let Some(map) = value.as_object() else { return o };
        o.mode = map.get("mode").and_then(|m| m.as_str()).map(ColorMode::from_key).unwrap_or_default();
        for slot in Slot::ALL {
            o.set(slot, map.get(slot.key()).and_then(|c| c.as_str()).and_then(parse_hex));
        }
        let number = |key: &str| map.get(key).and_then(|n| n.as_u64()).map(|n| n.min(255) as u8);
        o.tile_alpha = number("tile_alpha").map(|a| a.clamp(*TILE_ALPHA.start(), *TILE_ALPHA.end()));
        o.glow = number("glow").map(|g| g.min(GLOW_MOST));
        o.surface = Surface::read(map);
        o.kept = map.get("kept").and_then(|k| k.as_str()).and_then(|k| THEMES.iter().find(|t| t.name == k)).map(|t| t.n).filter(|n| now(*n).kept.is_some());
        o
    }

    /// The look as a line of text to pass on: `noobify-theme:1;b=4;k=c;a=ff8a40;…`.
    /// The theme it is over by its number (`b`), its mode (`k`: t, a or c), then
    /// what counts of what is set: the colours by `Slot::letter`, six hex digits each,
    /// the tiles' alpha (`o`), the glow (`w`), and the glass: its frost (`f`), tint (`i`),
    /// gloss (`l`) and guard (`r`: 1 on, 0 off, d as it comes). A theme with glass always
    /// says its guard, so its code says the whole of its glass even with none of it set.
    pub fn code(&self, theme: u8) -> String {
        let o = self.counted();
        // (Over a theme no longer offered it says that one, as it always did.)
        let theme = o.kept.unwrap_or(theme);
        let mut out = format!("{CODE_PREFIX}1;b={theme};k={}", &self.mode.key()[..1]);
        for slot in Slot::ALL {
            if let Some(c) = o.get(slot) {
                out.push_str(&format!(";{}={}", slot.letter(), &hex(c)[1..]));
            }
        }
        if let Some(a) = o.tile_alpha {
            out.push_str(&format!(";o={a}"));
        }
        if let Some(g) = o.glow {
            out.push_str(&format!(";w={g}"));
        }
        for (key, value) in CODE_GLASS.iter().zip([o.surface.frost, o.surface.tint, o.surface.gloss]) {
            if let Some(v) = value {
                out.push_str(&format!(";{key}={v}"));
            }
        }
        match o.surface.guard {
            Some(on) => out.push_str(if on { ";r=1" } else { ";r=0" }),
            None if self::theme(theme).ground.glazed() => out.push_str(";r=d"),
            None => {}
        }
        out
    }

    /// A theme code pasted over `glass`, which stays as it is where the code says nothing
    /// of glass (one from before it did, or of a theme without any).
    pub fn pasted(text: &str, glass: Surface) -> Result<(u8, Self), &'static str> {
        let (theme, mut o) = Self::from_code(text)?;
        if !text.split(';').any(|part| part.split_once('=').is_some_and(|(key, _)| CODE_GLASS.contains(&key))) {
            o.surface = glass;
        }
        Ok((theme, o))
    }

    /// A theme code read back: the theme it is over and the colours. Strictly: the
    /// prefix, version 1, known keys once each, colours as six hex digits, numbers
    /// as up to three digits (brought into range), and a theme this noobify has.
    /// Anything else is refused whole, with why.
    pub fn from_code(text: &str) -> Result<(u8, Self), &'static str> {
        const NOT_ONE: &str = "That isn't a noobify theme code";
        const DAMAGED: &str = "That theme code is damaged";
        let text = text.trim();
        if text.len() > CODE_MOST || !text.is_ascii() {
            return Err(NOT_ONE);
        }
        let mut parts = text.strip_prefix(CODE_PREFIX).ok_or(NOT_ONE)?.split(';');
        if parts.next() != Some("1") {
            return Err("That theme code is from a newer noobify");
        }
        let number = |v: &str| (!v.is_empty() && v.len() <= 3 && v.bytes().all(|b| b.is_ascii_digit())).then(|| v.parse::<u16>().ok()).flatten().map(|n| n.min(255) as u8);
        let (mut theme, mut mode, mut guard, mut o) = (None, None, None, Self::default());
        for part in parts {
            let (key, value) = part.split_once('=').ok_or(DAMAGED)?;
            if let Some(slot) = Slot::ALL.into_iter().find(|s| s.letter() == key) {
                // (Without the `#`, and never anything but the six digits.)
                let colour = Some(value).filter(|v| !v.starts_with('#')).and_then(parse_hex).ok_or(DAMAGED)?;
                if o.get(slot).is_some() {
                    return Err(DAMAGED);
                }
                o.set(slot, Some(colour));
                continue;
            }
            let fresh = match key {
                "b" => theme.replace(number(value).ok_or(DAMAGED)?).is_none(),
                "k" => mode.replace(ColorMode::ALL.into_iter().find(|m| &m.key()[..1] == value).ok_or(DAMAGED)?).is_none(),
                "o" => o.tile_alpha.replace(number(value).ok_or(DAMAGED)?.clamp(*TILE_ALPHA.start(), *TILE_ALPHA.end())).is_none(),
                "w" => o.glow.replace(number(value).ok_or(DAMAGED)?.min(GLOW_MOST)).is_none(),
                "f" => o.surface.frost.replace(number(value).ok_or(DAMAGED)?.min(surface::MOST)).is_none(),
                "i" => o.surface.tint.replace(number(value).ok_or(DAMAGED)?.min(surface::TINT_MOST)).is_none(),
                "l" => o.surface.gloss.replace(number(value).ok_or(DAMAGED)?.min(surface::MOST)).is_none(),
                "r" => guard.replace([("1", Some(true)), ("0", Some(false)), ("d", None)].into_iter().find(|g| g.0 == value).ok_or(DAMAGED)?.1).is_none(),
                _ => return Err(DAMAGED),
            };
            if !fresh {
                return Err(DAMAGED);
            }
        }
        let theme = theme.ok_or(DAMAGED)?;
        if numbered(theme).is_none() {
            return Err("That theme code is for a theme this noobify doesn't have");
        }
        o.mode = mode.ok_or(DAMAGED)?;
        o.surface.guard = guard.flatten();
        Ok((theme, o.counted()))
    }
}

impl serde::Serialize for ThemeOverrides {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for ThemeOverrides {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::from_json(&<serde_json::Value as serde::Deserialize>::deserialize(d)?))
    }
}

/// What the tiles of `p` lie over, with `backdrop` behind them: what stands for it
/// (its average, or the background colour), then its darkest and brightest parts;
/// for a theme seen through, its solid background and its tint over a black and a
/// white window (see `floor_grounds`).
fn grounds_under(p: &Palette, backdrop: Option<&Backdrop>, glass: &Glass) -> Vec<Color32> {
    if p.base.a() < 255 {
        return vec![p.bg, over(p.base, Color32::BLACK), over(p.base, Color32::WHITE)];
    }
    match backdrop.and_then(|b| b.tones(glass, p.bg)) {
        Some(t) => vec![t.all, t.dark, t.bright],
        None => vec![p.bg],
    }
}

/// The glass a theme on `ground` has of its own.
pub fn own_glass(ground: Ground) -> Glass {
    match ground {
        Ground::Wallpaper | Ground::Media => surface::DESKTOP,
        Ground::Glass => surface::CLEAR,
        _ => surface::NONE,
    }
}

/// A little more than `TEXT_CONTRAST`, for an accent picked by the listener: it is
/// settled over a glow that is then drawn in it, which moves the glow a hair.
const PICKED_CONTRAST: f32 = TEXT_CONTRAST + 0.1;

impl Palette {
    /// With accents picked by the listener: each made to read as words (the playing
    /// song's name, a link) on this theme's tiles, pointed-at rows and popups over
    /// `grounds` (what stands for the ground first, then its extremes, as
    /// `grounds_under` gives them): its hue kept, its lightness moved as little as
    /// will do (see `reads`). One that reads already is left as picked.
    pub fn settled(self, grounds: &[Color32]) -> Self {
        let mut p = self;
        let plain = &grounds[..grounds.len().min(1)];
        // (The tile is as solid as its words need, the accent among them: see
        // `floor_tile`. Round again until neither moves the other.)
        for _ in 0..3 {
            let on = Palette { tile: p.floor_tile(grounds), ..p };
            let (accent, accent2) = (on.reads(p.accent, plain, PICKED_CONTRAST), on.reads(p.accent2, plain, PICKED_CONTRAST));
            if (accent, accent2) == (p.accent, p.accent2) {
                break;
            }
            (p.accent, p.accent2) = (accent, accent2);
        }
        p
    }

    /// The words that are hard to read in this theme, its tiles over `grounds`: each of the
    /// text and the quiet text that keeps less than `text` and `quiet` where it reads worst.
    /// For a word beside colours the listener picked, which are theirs to pick.
    fn faint(&self, grounds: &[Color32], text: f32, quiet: f32) -> Vec<Faint> {
        let on: Vec<(&str, Color32)> = grounds.iter().map(|g| ("tiles", self.surfaces(*g)[0])).chain([("background", self.bg)]).collect();
        let worst = |words, ink: Color32, least: f32| {
            let ink = Color32::from_rgb(ink.r(), ink.g(), ink.b());
            let (on, ratio) = on.iter().map(|(name, s)| (*name, contrast(ink, *s))).min_by(|a, b| a.1.total_cmp(&b.1))?;
            (ratio < least).then_some(Faint { words, on, ratio })
        };
        [worst("Text", self.text, text), worst("Muted text", self.dim, quiet)].into_iter().flatten().collect()
    }

    /// The first of them, at 4.5:1 for both.
    pub fn faint_words(&self, grounds: &[Color32]) -> Option<(&'static str, f32)> {
        self.faint(grounds, TEXT_CONTRAST, TEXT_CONTRAST).first().map(|f| (f.words, f.ratio))
    }
}

/// Words that are hard to read (see `Palette::faint`), on what, and their contrast there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Faint {
    pub words: &'static str,
    pub on: &'static str,
    pub ratio: f32,
}

/// The words that are hard to read in the listener's own colours now: the text under 4.5:1
/// or the quiet text under 3:1, on the tiles as they are drawn or on the background. With
/// the visualiser across the app (`wide`, playing or not) also on the tiles lit by it, in
/// the theme's own accents: whatever song plays, the same is said.
pub fn faint_custom(wide: bool) -> Vec<Faint> {
    let p = pal();
    faint_over(&p, &grounds_beneath(&p), pane().guarded, wide)
}

fn faint_over(p: &Palette, grounds: &[Color32], guarded: bool, wide: bool) -> Vec<Faint> {
    let own = Palette { tile: floor_tile_with(p, guarded), ..*p };
    let mut found = own.faint(grounds, TEXT_CONTRAST, MARK_CONTRAST);
    if wide {
        let lit = Palette { tile: lit_tile_with(p, guarded), ..*p };
        let marked = |g: &Color32| {
            let ink = VizInk::on(*g);
            [p.accent, p.accent2].map(|c| over(ink.color(c).gamma_multiply(WIDE_STRENGTH), ink.ground))
        };
        for f in lit.faint(&grounds.iter().flat_map(marked).collect::<Vec<_>>(), TEXT_CONTRAST, MARK_CONTRAST) {
            match found.iter_mut().find(|had| had.words == f.words) {
                Some(had) if had.ratio <= f.ratio => {}
                Some(had) => *had = f,
                None => found.push(f),
            }
        }
    }
    found
}

/// The words that are hard to read in the theme on screen now, if any (see
/// `Palette::faint_words`).
pub fn faint_words() -> Option<(&'static str, f32)> {
    #[cfg(test)]
    if LENT_GROUND.with(|g| g.get()).is_some() {
        let (p, grounds) = pal_now();
        return p.faint_words(&grounds);
    }
    // (Over every part of what is behind the tiles, not what it comes to on average: a
    // word can lie over the one bright patch, or Clear over a white window.)
    let p = pal();
    Palette { tile: floor_tile_now(&p), ..p }.faint_words(&grounds_beneath(&p))
}

/// How strong theme `n`'s own glow is, as `ThemeOverrides::glow` counts it: 100
/// for one that glows, 0 for a plain one (which can be given one); None for a
/// theme with a picture or glass behind it, which has no glow to set.
pub fn own_glow(n: u8, behind: Behind) -> Option<u8> {
    match behind.ground(n) {
        Ground::Gradient => Some(100),
        Ground::Colour => Some(0),
        _ => None,
    }
}

/// The theme's own colours, before anything the listener picked is laid over them
/// (see `compute`): what Settings shows for a colour not picked.
static OWN: RwLock<Palette> = RwLock::new(Palette::FIRST_FRAME);

pub fn own() -> Palette {
    *OWN.read().unwrap()
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// The written-out themes. They have no wallpaper, but tiles stay see-through so the
// playing song's cover and the visualiser glow colour them from behind.

/// Dark: near-black and neutral with one green accent.
const DARK: Palette = Palette { bg: c(9, 9, 10), base: c(9, 9, 10), tile: rgba([27, 27, 30], 140), lit_tile: rgba([27, 27, 30], 140), border: c(44, 44, 48), hover: c(40, 40, 44), text: c(240, 240, 240), dim: c(158, 158, 164), accent: c(48, 215, 110), accent2: c(126, 200, 255) };
/// How solid Midnight's tiles stay over the visualiser across the app (out of 255):
/// less shows off the look, more keeps the black and the words on it crisp.
const MIDNIGHT_LIT_TILE: u8 = 206;
/// Midnight, all black like Discord's darkest look: solid black tiles told apart by
/// a barely-there edge, soft white text, and one deep blue for what is chosen. With
/// the visualiser across the app its tiles turn a little see-through, still black,
/// so the look glows dimly through them as it does on Now Playing.
const MIDNIGHT: Palette = Palette { bg: c(0, 0, 0), base: c(0, 0, 0), tile: c(0, 0, 0), lit_tile: rgba([0, 0, 0], MIDNIGHT_LIT_TILE), border: c(24, 24, 28), hover: c(15, 15, 18), text: c(221, 222, 226), dim: c(128, 131, 140), accent: c(96, 110, 245), accent2: c(122, 162, 255) };
/// The light theme: warm off-white paper, tiles a shade brighter and nearly solid so
/// the cover behind only tints them, near-black ink, and accents deep enough to read
/// as text on the paper (on a pointed-at row of it, too: 4.5:1) and to carry pale
/// text as a fill.
const LIGHT: Palette = Palette { bg: c(240, 236, 228), base: c(240, 236, 228), tile: rgba([252, 250, 246], 218), lit_tile: rgba([252, 250, 246], 218), border: c(206, 198, 186), hover: c(229, 223, 212), text: c(30, 26, 22), dim: c(102, 94, 84), accent: c(179, 56, 24), accent2: c(22, 104, 138) };
/// Ember: charcoal warmed by firelight, orange and amber.
const EMBER: Palette = Palette { bg: c(15, 10, 8), base: c(15, 10, 8), tile: rgba([36, 25, 20], 150), lit_tile: rgba([36, 25, 20], 150), border: c(88, 58, 42), hover: c(62, 42, 31), text: c(248, 237, 227), dim: c(188, 164, 147), accent: c(255, 138, 64), accent2: c(255, 202, 122) };
/// Dusk: an indigo-slate night after the sun has gone, smoked edges and cool mist
/// for ink, the last terracotta of the sky and a soft cyan.
const DUSK: Palette = Palette { bg: c(13, 14, 24), base: c(13, 14, 24), tile: rgba([28, 30, 48], 150), lit_tile: rgba([28, 30, 48], 150), border: c(68, 68, 92), hover: c(44, 46, 70), text: c(228, 233, 244), dim: c(164, 172, 194), accent: c(236, 138, 102), accent2: c(124, 210, 226) };
/// Sakura: plum and espresso, muted rose edges, blush-ivory ink, cherry-blossom
/// pink and a soft peach.
const SAKURA: Palette = Palette { bg: c(19, 12, 16), base: c(19, 12, 16), tile: rgba([41, 27, 34], 150), lit_tile: rgba([41, 27, 34], 150), border: c(104, 66, 80), hover: c(66, 43, 53), text: c(250, 237, 232), dim: c(198, 170, 174), accent: c(255, 143, 176), accent2: c(255, 198, 162) };
/// Moss: a forest floor's charcoal, sage edges, warm cream ink, soft jade and a
/// muted gold.
const MOSS: Palette = Palette { bg: c(10, 14, 11), base: c(10, 14, 11), tile: rgba([24, 33, 27], 150), lit_tile: rgba([24, 33, 27], 150), border: c(72, 92, 74), hover: c(40, 54, 44), text: c(241, 236, 220), dim: c(170, 180, 160), accent: c(112, 208, 162), accent2: c(216, 188, 112) };
/// Nord: cool arctic slate, steel edges, crisp snow ink, frost cyan and a muted
/// periwinkle. Its slate is lighter than the other moods' grounds, so its tiles are
/// a little more solid.
const NORD: Palette = Palette { bg: c(24, 28, 36), base: c(24, 28, 36), tile: rgba([40, 46, 58], 165), lit_tile: rgba([40, 46, 58], 165), border: c(82, 92, 112), hover: c(56, 63, 79), text: c(236, 239, 244), dim: c(178, 188, 204), accent: c(136, 198, 214), accent2: c(166, 178, 238) };

/// Abyss: deep water with the last light far above. A navy that leans to indigo rather than
/// to steel, edges a shade of violet, ink warmed a little off white so it never glares, and
/// a clear lagoon blue beside a soft lilac.
const ABYSS: Palette = Palette { bg: c(9, 10, 26), base: c(9, 10, 26), tile: rgba([22, 23, 50], 158), lit_tile: rgba([22, 23, 50], 158), border: c(64, 62, 108), hover: c(38, 39, 78), text: c(238, 235, 244), dim: c(170, 168, 198), accent: c(106, 178, 255), accent2: c(190, 164, 255) };

/// How frosted Clear's glass is, over the blur Windows gives it: how much dark tint
/// (out of 255) lies over the whole window, and then over each tile on top of that.
/// More reads more easily over a bright window behind; less is clearer. The tile's
/// is the least that keeps its words, quiet words and accent at 4.5:1 over a white
/// window (see `Palette::floor_tile`; at 120 the quiet words were 3.17:1 there and
/// the accent 2.67:1), since what is behind the window can't be known.
const CLEAR_WINDOW_TINT: u8 = 64;
const CLEAR_TINT: Rgb = [10, 12, 18];
const CLEAR_TILE_TINT: u8 = 169;
/// Clear: Windows' frosted glass under a light dark tint, so what is behind noobify
/// shows through. Its text is brighter than the other dark themes' to stay readable
/// over whatever that is; its edges and pointed-at rows are light laid on the glass.
/// Popups and text boxes are solid, in `bg`.
const CLEAR: Palette = Palette {
    bg: c(18, 20, 26),
    base: rgba(CLEAR_TINT, CLEAR_WINDOW_TINT),
    tile: rgba([12, 14, 20], CLEAR_TILE_TINT),
    lit_tile: rgba([12, 14, 20], CLEAR_TILE_TINT),
    border: rgba([255, 255, 255], 44),
    hover: rgba([255, 255, 255], 28),
    text: c(246, 247, 250),
    dim: c(200, 204, 214),
    accent: c(110, 196, 255),
    accent2: c(196, 172, 255),
};

/// The most solid a theme's tiles come over a picture or the glass: any more and there would
/// be little of it to see (Midnight's are solid black over its own). The Readability Guard
/// makes them more so where their words need it.
const GLAZED_TILE: u8 = 150;
/// The least and the most of its quiet colour washed over a pointed-at row there.
const HOVER_WASH: (u8, u8) = (16, 44);

impl Palette {
    /// The theme over `ground` in place of its own background: its tiles see-through, and
    /// over the glass its background only a tint. As it is over its own.
    fn over_ground(self, ground: Ground) -> Self {
        let mut p = self;
        let solid = |c: Color32| Color32::from_rgb(c.r(), c.g(), c.b());
        if ground != Ground::Glass {
            p.base = solid(p.bg);
        } else if p.base.a() == 255 {
            let [r, g, b] = p.window_tint();
            p.base = Color32::from_rgba_unmultiplied(r, g, b, CLEAR_WINDOW_TINT);
        }
        if ground.glazed() && self.bg != CLEAR.bg {
            let thin = |c: Color32| {
                let [r, g, b, a] = c.to_srgba_unmultiplied();
                if a > GLAZED_TILE { Color32::from_rgba_unmultiplied(r, g, b, GLAZED_TILE) } else { c }
            };
            p.tile = thin(p.tile);
            p.lit_tile = p.tile;
            // (A wash over whatever the tile comes to there: one flat colour is, over some
            // picture or other, the very one the tile has.)
            // As strong as leaves the words in a popup's row readable.
            let wash = |a: u8| Color32::from_rgba_unmultiplied(self.dim.r(), self.dim.g(), self.dim.b(), a);
            let reads = |a: &u8| [p.text, p.dim, p.accent].iter().all(|c| contrast(*c, over(wash(*a), solid(p.bg))) >= TEXT_CONTRAST);
            p.hover = wash((HOVER_WASH.0..=HOVER_WASH.1).rev().find(reads).unwrap_or(HOVER_WASH.0));
        }
        p
    }

    /// The colour its tint over the glass is of.
    fn window_tint(&self) -> Rgb {
        if self.bg == CLEAR.bg { CLEAR_TINT } else { [self.bg.r(), self.bg.g(), self.bg.b()] }
    }

    /// Whether the background is pure black (Midnight), which no cover tints.
    pub fn black(&self) -> bool {
        self.bg == Color32::BLACK
    }

    /// Whether this is a light theme (dark text on pale tiles): by the tile as it comes out
    /// over the background, which is what words and marks are drawn on, whatever either is
    /// alone.
    pub fn light(&self) -> bool {
        darker_on(over(self.tile, Color32::from_rgb(self.bg.r(), self.bg.g(), self.bg.b())))
    }

    /// Each tile's fill while the visualiser across the app is drawn behind it at
    /// `strength` over any of `grounds` (what is behind the tiles, see `viz_ground`):
    /// `lit_tile`, made more solid where it must be, as little as keeps its words
    /// readable (see `reads_over`). The same tile, its colour kept, only less see-through.
    ///
    /// Words that barely read on the tile alone have nothing to give up, and would have it
    /// solid, with no visualiser left to see: past `LIT_MOST` they give up a little
    /// (`LIT_KEEPS`) instead.
    pub fn wide_tile(&self, grounds: &[Color32], strength: f32) -> Color32 {
        let least = self.lit_as_reads(grounds, strength, 1.0);
        if least.a() <= LIT_MOST || self.lit_tile.a() >= LIT_MOST {
            return if self.lit_tile.a() >= LIT_MOST { self.lit_tile } else { least };
        }
        let eased = self.lit_as_reads(grounds, strength, LIT_KEEPS);
        if eased.a() > LIT_MOST {
            return eased;
        }
        let [r, g, b, _] = self.lit_tile.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, LIT_MOST)
    }

    /// `lit_tile`, as much more solid as its words need to keep `keeps` of what they must.
    fn lit_as_reads(&self, grounds: &[Color32], strength: f32, keeps: f32) -> Color32 {
        let [r, g, b, a] = self.lit_tile.to_srgba_unmultiplied();
        let fill = |alpha: u8| Color32::from_rgba_unmultiplied(r, g, b, alpha);
        let reads = |tile: Color32| grounds.iter().all(|&ground| self.keeps_over(tile, ground, strength, keeps));
        if reads(self.lit_tile) {
            return self.lit_tile;
        }
        let (mut low, mut high) = (a, 255u8);
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if reads(fill(mid)) { high = mid } else { low = mid }
        }
        fill(high)
    }

    /// The theme's tile over any of `grounds` (what is behind the tiles), with no
    /// visualiser behind it: `tile`, made more solid where it must be for the words,
    /// the quiet words and both accents on it to keep 4.5:1, and by no more than that.
    /// The same tile, its colour kept, only less see-through: over a dark ground
    /// (where they read already) it is `tile` exactly. A colour that could not read
    /// even on a solid tile asks nothing of it.
    ///
    /// (Half see-through over a bright wallpaper, a tile was mid grey: the quiet
    /// words 2.11:1 and the accent 1.52:1 on it.)
    pub fn floor_tile(&self, grounds: &[Color32]) -> Color32 {
        let [r, g, b, a] = self.tile.to_srgba_unmultiplied();
        if a == 255 {
            return self.tile;
        }
        let fill = |alpha: u8| Color32::from_rgba_unmultiplied(r, g, b, alpha);
        let solid = Color32::from_rgb(r, g, b);
        let inks = [self.text, self.dim, self.accent, self.accent2].map(|c| (contrast(c, solid) >= TEXT_CONTRAST).then_some(c));
        let reads = |tile: Color32| {
            grounds.iter().all(|ground| {
                let under = over(tile, Color32::from_rgb(ground.r(), ground.g(), ground.b()));
                inks.iter().flatten().all(|c| contrast(*c, under) >= TEXT_CONTRAST)
            })
        };
        if reads(self.tile) {
            return self.tile;
        }
        let (mut low, mut high) = (a, 255u8);
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if reads(fill(mid)) { high = mid } else { low = mid }
        }
        fill(high)
    }

    /// Theater's soft wash behind its lyrics: the background (dark in a dark theme,
    /// pale in a light one) at the least opacity, `WASH_MOST` at most, that keeps each
    /// of `inks` 4.5:1 over all that can be behind the lyrics there: any of `grounds`
    /// (what is behind the tiles), the song's cover laid over it at `cover`, the glow
    /// from the bottom at up to `AMBIENT_GLOW_MOST`, the visualiser at `strength` (each of
    /// these anything from black to white, or not there), and `tile` over them.
    pub fn lyric_wash(&self, grounds: &[Color32], cover: f32, strength: f32, tile: Color32, inks: &[Color32]) -> Color32 {
        const GREYS: [u8; 6] = [0, 51, 102, 153, 204, 255];
        let layer = |under: Color32, alpha: f32, grey: Option<u8>| match grey {
            Some(v) if alpha > 0.0 => over(Color32::from_gray(v).gamma_multiply(alpha), under),
            _ => under,
        };
        let some = || GREYS.iter().map(|v| Some(*v)).chain([None]);
        let mut unders = std::collections::HashSet::new();
        for &ground in grounds {
            let ground = Color32::from_rgb(ground.r(), ground.g(), ground.b());
            for c in some() {
                let covered = layer(ground, cover, c);
                for g in some() {
                    let glowing = layer(covered, AMBIENT_GLOW_MOST, g);
                    for v in some() {
                        unders.insert(over(tile, layer(glowing, strength, v)));
                    }
                }
            }
        }
        let [r, g, b] = [self.bg.r(), self.bg.g(), self.bg.b()];
        let fill = |alpha: u8| Color32::from_rgba_unmultiplied(r, g, b, alpha);
        let reads = |wash: Color32| unders.iter().all(|&u| {
            let under = over(wash, u);
            inks.iter().all(|&ink| contrast(over(ink, under), under) >= TEXT_CONTRAST)
        });
        let most = (WASH_MOST * 255.0).round() as u8;
        if reads(fill(0)) {
            return fill(0);
        }
        let (mut low, mut high) = (0u8, most);
        if !reads(fill(most)) {
            return fill(most);
        }
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if reads(fill(mid)) { high = mid } else { low = mid }
        }
        fill(high)
    }

    /// Whether the words on a `tile` over `ground` stay readable with the visualiser
    /// across the app behind it at `strength`: the words `WIDE_WORDS` and the quiet words
    /// `WIDE_QUIET` (or, where the theme's own tile over `ground` keeps less, as much
    /// as it does). Measured at its worst: a solid mark in white or black, the
    /// brightest and darkest a look can draw (a pale or a dark cover's colours, its
    /// highlights), lit up behind every word, so it holds whatever the song is.
    #[cfg(test)]
    pub fn reads_over(&self, tile: Color32, ground: Color32, strength: f32) -> bool {
        self.keeps_over(tile, ground, strength, 1.0)
    }

    /// `reads_over`, at `keeps` of that contrast.
    fn keeps_over(&self, tile: Color32, ground: Color32, strength: f32, keeps: f32) -> bool {
        let ground = Color32::from_rgb(ground.r(), ground.g(), ground.b());
        let alone = over(self.tile, ground);
        let mut least = [(self.text, WIDE_WORDS), (self.dim, WIDE_QUIET)].map(|(ink, most)| (ink, contrast(ink, alone).min(most)));
        if keeps < 1.0 {
            // (Words that only read for what shows through the tile can't ask for it solid.)
            let [r, g, b, _] = tile.to_srgba_unmultiplied();
            least = least.map(|(ink, least)| (ink, least.min(contrast(ink, Color32::from_rgb(r, g, b))) * keeps));
        }
        [Color32::WHITE, Color32::BLACK].into_iter().all(|c| {
            let under = over(tile, over(c.gamma_multiply(strength), ground));
            least.iter().all(|(ink, least)| contrast(*ink, under) >= *least)
        })
    }
}

/// The least contrast words keep with what they are on, and the least a mark keeps
/// (a dot, an icon, the edge of a control), as WCAG counts it.
pub const TEXT_CONTRAST: f32 = 4.5;
pub const MARK_CONTRAST: f32 = 3.0;

impl Palette {
    /// What is drawn on a fill of the accent (a primary button's words, a tick, a
    /// play triangle): the background colour, as a lit chip has it; where that would
    /// not read on this accent, whichever of the text colour, white and black does,
    /// or reads best.
    pub fn on_accent(&self) -> Color32 {
        self.on(self.accent)
    }

    /// The same on a fill of any colour (a button lit in a colour of its own). By
    /// relative luminance, so there is always one that reads: white or black keeps
    /// at least 4.58:1 on any colour there is.
    pub fn on(&self, fill: Color32) -> Color32 {
        let fill = Color32::from_rgb(fill.r(), fill.g(), fill.b());
        let inks = [self.bg, self.text, Color32::WHITE, Color32::BLACK];
        let best = inks.into_iter().max_by(|a, b| contrast(*a, fill).total_cmp(&contrast(*b, fill))).unwrap_or(self.bg);
        inks.into_iter().find(|c| contrast(*c, fill) >= TEXT_CONTRAST).unwrap_or(best)
    }

    /// A faint wash over a picture or a fill that is pointed at: a touch lighter on a
    /// dark theme, a touch darker on a light one (white alone showed on neither Light's
    /// paper nor its pale covers).
    pub fn lift(&self) -> Color32 {
        self.text.gamma_multiply(0.07)
    }

    /// The edge of something drawn on a card filled as a pointed-at row is (a search's
    /// top result: its outline, the ring round its picture, its pill), the tiles over
    /// `ground`: the theme's edge colour, or where that sinks into the card (Dark's
    /// and Midnight's are as dark as it), a wash of the text colour, whichever stands
    /// further off it.
    pub fn card_edge(&self, ground: Color32) -> Color32 {
        let card = self.surfaces(ground)[1];
        let wash = self.text.gamma_multiply(0.12);
        if contrast(over(self.border, card), card) >= contrast(over(wash, card), card) { self.border } else { wash }
    }

    /// The solid colours words sit on in this theme, its tiles over `ground`: a tile,
    /// a pointed-at row on it, a popup (the background colour) and a pointed-at row
    /// in one.
    pub fn surfaces(&self, ground: Color32) -> [Color32; 4] {
        let tile = over(self.tile, Color32::from_rgb(ground.r(), ground.g(), ground.b()));
        [tile, over(self.hover, tile), self.bg, over(self.hover, self.bg)]
    }

    /// The surface over any of `grounds` that is hardest to read on: the lightest
    /// of a dark theme's, the darkest of a light one's.
    pub fn hardest(&self, grounds: &[Color32]) -> Color32 {
        // (Pale tiles over a dark background, or the other way: no colour reads on both, and
        // the tiles are where the words are. Popups count while they are of a kind.)
        let count = if darker_on(self.bg) == self.light() { 4 } else { 2 };
        let all = grounds.iter().flat_map(|g| self.surfaces(*g).into_iter().take(count));
        let by = |a: &Color32, b: &Color32| luminance(*a).total_cmp(&luminance(*b));
        if self.light() { all.min_by(by) } else { all.max_by(by) }.unwrap_or(self.bg)
    }

    /// `colour` as this theme draws it for it to read: its hue kept and its lightness
    /// moved, as little as will do, until it stands `least` off every surface over
    /// `grounds` (see `surfaces`). A colour that reads already is left as it is.
    pub fn reads(&self, colour: Color32, grounds: &[Color32], least: f32) -> Color32 {
        apart(colour, self.hardest(grounds), least, 0.0, 1.0)
    }

    /// Quieter than the quiet words: `dim` faded to `k` of itself into the tile over
    /// `grounds`, but never so far that it stops being readable (see `reads`).
    /// (`dim.gamma_multiply(0.6)` was 2.56:1 on Midnight.)
    pub fn quiet(&self, k: f32, grounds: &[Color32]) -> Color32 {
        let on = self.surfaces(grounds.first().copied().unwrap_or(self.bg))[0];
        let dim = Color32::from_rgb(self.dim.r(), self.dim.g(), self.dim.b());
        self.reads(on.lerp_to_gamma(dim, k.clamp(0.0, 1.0)), grounds, TEXT_CONTRAST)
    }

    /// The edge of a control (a text box, an empty tick box), the tiles over
    /// `grounds`: the theme's edge colour, moved until it stands 3:1 off what the
    /// control lies on, as the edge of something to click or type in must. (The
    /// edges of tiles and the lines between things stay the theme's own, faint.)
    /// A control's edge pointed at, in `tone` (see the free `lit_edge`).
    pub fn lit_edge(&self, tone: Color32, grounds: &[Color32]) -> Color32 {
        let edge = self.control_edge(grounds);
        if contrast(tone, edge) >= 1.5 { tone } else { edge.lerp_to_gamma(self.text, 0.6) }
    }

    pub fn control_edge(&self, grounds: &[Color32]) -> Color32 {
        let on = self.surfaces(grounds.first().copied().unwrap_or(self.bg))[0];
        self.reads(over(self.border, on), grounds, MARK_CONTRAST)
    }

    /// How a chip of Settings is drawn (see `views::control_chip`), lit (`on`, the
    /// one picked) or not, pointed at (`hover`) and pressed (`down`), the tiles over
    /// `grounds`. Off: the pointed-at fill, its edge standing 3:1 off what it lies on
    /// (`control_edge`), a step toward its words pointed at and another pressed. Lit:
    /// the accent, a step away from its words pointed at (see `step_off`), its words on it.
    pub fn control_look(&self, grounds: &[Color32], on: bool, hover: bool, down: bool) -> ControlLook {
        let step = if down { 2.0 } else if hover { 1.0 } else { 0.0 };
        if on {
            let ink = self.on_accent();
            let fill = if step > 0.0 { self.step_off(self.accent, ink, step) } else { self.accent };
            return ControlLook { fill, edge: fill, ink };
        }
        // (Over a bright wallpaper the fill has little room to lighten and keep its
        // words: the edge says it too, going toward the words.)
        let text = Color32::from_rgb(self.text.r(), self.text.g(), self.text.b());
        let fill = self.wash(self.hover, text, 0.08 * step, self.text, grounds);
        let edge = self.control_edge(grounds);
        ControlLook { fill, edge: if step > 0.0 { edge.lerp_to_gamma(text, 0.75) } else { edge }, ink: self.text }
    }

    /// `fill` pointed at (`steps` 1) or pressed (2), with `ink` on it: moved away from
    /// the ink, so its words read better than at rest, never worse, far enough to be
    /// seen (1.1:1 off itself a step); where it can go no further that way (white on
    /// white), toward the ink as far as keeps the words at 4.5:1.
    pub fn step_off(&self, fill: Color32, ink: Color32, steps: f32) -> Color32 {
        let solid = |c: Color32| Color32::from_rgb(c.r(), c.g(), c.b());
        let (fill, ink) = (solid(fill), solid(ink));
        let away = if luminance(ink) > luminance(fill) { Color32::BLACK } else { Color32::WHITE };
        let want = 1.1f32.powf(steps);
        let mut k = 0.0;
        while k < 0.6 && contrast(fill.lerp_to_gamma(away, k), fill) < want {
            k += 0.02;
        }
        let moved = fill.lerp_to_gamma(away, k);
        if contrast(moved, fill) >= want - 0.005 {
            return moved;
        }
        let mut k = 0.0;
        while k < 0.6 && contrast(fill.lerp_to_gamma(ink, k + 0.02), ink) >= TEXT_CONTRAST && contrast(fill.lerp_to_gamma(ink, k), fill) < want {
            k += 0.02;
        }
        fill.lerp_to_gamma(ink, k)
    }

    /// `base` washed `k` of the way to `tone` (an unlit control pointed at), or as
    /// much less as keeps `ink` on it readable over every surface the tiles over
    /// `grounds` give (the secondary pill's words were 3.74:1 over a white wallpaper).
    pub fn wash(&self, base: Color32, tone: Color32, k: f32, ink: Color32, grounds: &[Color32]) -> Color32 {
        let all: Vec<Color32> = grounds.iter().flat_map(|g| self.surfaces(*g)).collect();
        let reads = |k: f32| all.iter().all(|on| contrast(ink, over(base.lerp_to_gamma(tone, k), *on)) >= TEXT_CONTRAST);
        let mut k = k;
        while k > 0.0 && !reads(k) {
            k = (k - 0.01).max(0.0);
        }
        base.lerp_to_gamma(tone, k)
    }

    /// The fill of text boxes: a step darker than the tiles either way.
    pub fn field(&self) -> Color32 {
        if self.light() { self.hover } else { self.bg.gamma_multiply(0.8) }
    }

    /// The words in an empty text box that say what goes in it: the text colour at
    /// `alpha` over the box's fill, as egui fades them, but never so faint that
    /// they stop being readable (they were 4.10:1 in Light's text boxes).
    pub fn placeholder(&self, alpha: f32, grounds: &[Color32]) -> Color32 {
        let on = over(self.field(), self.surfaces(grounds.first().copied().unwrap_or(self.bg))[0]);
        self.reads(over(self.text.gamma_multiply(alpha), on), grounds, TEXT_CONTRAST)
    }

    /// The accent as a fill under the text colour (selected words, a pressed
    /// button), the tiles over `grounds`: at `k` of itself, or as much less as keeps
    /// the text on it readable.
    pub fn under_text(&self, k: f32, grounds: &[Color32]) -> Color32 {
        let on = self.hardest(grounds);
        let reads = |k: f32| contrast(self.text, over(self.accent.gamma_multiply(k), on)) >= TEXT_CONTRAST;
        // (No fainter than a twelfth: under that it is no fill at all.)
        let mut k = k;
        while k - 0.01 >= 0.08 && !reads(k) {
            k -= 0.01;
        }
        self.accent.gamma_multiply(k)
    }

    /// The colour a place songs come from goes by, as its name is written in this
    /// theme: the place's own (Spotify green, YouTube red, SoundCloud orange; violet
    /// for noobify's own catalogue, never the accent, which is the playing song's;
    /// the theme's text for a file on this PC, being no service's, so it doesn't
    /// look switched off), made to read on this theme (see `reads`).
    pub fn place_colour(&self, place: &str, grounds: &[Color32]) -> Color32 {
        let own = match place {
            "Spotify" => SPOTIFY,
            "YouTube" => YOUTUBE,
            "SoundCloud" => SOUNDCLOUD,
            "Release" | "Catalogue" => RELEASE,
            _ => self.text,
        };
        self.reads(own, grounds, TEXT_CONTRAST)
    }
}

/// The colours the places songs come from go by, before a theme makes them read.
pub const SPOTIFY: Color32 = Color32::from_rgb(30, 215, 96);
pub const YOUTUBE: Color32 = Color32::from_rgb(240, 84, 84);
pub const SOUNDCLOUD: Color32 = Color32::from_rgb(255, 119, 51);
pub const RELEASE: Color32 = Color32::from_rgb(155, 125, 255);

/// Colours with a meaning of their own, before a theme makes them read (see `mark`
/// and `ink`): a setting that costs a lot or something to run, the host's crown, and
/// the heading of what a version fixed.
pub const COST_HIGH: Color32 = Color32::from_rgb(222, 128, 110);
pub const COST_MEDIUM: Color32 = Color32::from_rgb(232, 160, 48);
pub const GOLD: Color32 = Color32::from_rgb(246, 190, 60);
pub const FIXED: Color32 = Color32::from_rgb(110, 200, 140);

/// What the tiles lie over now, for what is drawn on them to be checked against:
/// the theme's background or its picture (see `behind_tiles`).
fn grounds_now(p: &Palette) -> Vec<Color32> {
    vec![behind_tiles(p)]
}

/// The current theme as its tiles are filled now.
fn pal_now() -> (Palette, Vec<Color32>) {
    #[cfg(test)]
    if let Some(ground) = LENT_GROUND.with(|g| g.get()) {
        return (pal(), vec![ground]);
    }
    let mut p = pal();
    let grounds = grounds_now(&p);
    p.tile = tile_fill(&p);
    (p, grounds)
}

/// `colour` as words in it are drawn now: made to read on this theme's tiles,
/// pointed-at rows and popups (see `Palette::reads`).
pub fn ink(colour: Color32) -> Color32 {
    let (p, grounds) = pal_now();
    p.reads(colour, &grounds, TEXT_CONTRAST)
}

/// `colour` as a mark in it (a dot, a small shape) is drawn now: made to stand out
/// on this theme's tiles, pointed-at rows and popups.
pub fn mark(colour: Color32) -> Color32 {
    let (p, grounds) = pal_now();
    p.reads(colour, &grounds, MARK_CONTRAST)
}

/// Words quieter than the quiet ones, now: `dim` faded to `k` of itself, as far as
/// stays readable (see `Palette::quiet`).
pub fn quiet(k: f32) -> Color32 {
    let (p, grounds) = pal_now();
    p.quiet(k, &grounds)
}

/// How a control is drawn in one state: its fill, its edge and its words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlLook {
    pub fill: Color32,
    pub edge: Color32,
    pub ink: Color32,
}

/// How a chip of Settings is drawn now (see `Palette::control_look`).
pub fn control_look(on: bool, hover: bool, down: bool) -> ControlLook {
    let (p, grounds) = pal_now();
    p.control_look(&grounds, on, hover, down)
}

/// `base` washed toward `tone` under `ink`, now (see `Palette::wash`).
pub fn wash(base: Color32, tone: Color32, k: f32, ink: Color32) -> Color32 {
    let (p, grounds) = pal_now();
    p.wash(base, tone, k, ink, &grounds)
}

/// The edge of a control, now (see `Palette::control_edge`).
pub fn control_edge() -> Color32 {
    let (p, grounds) = pal_now();
    p.control_edge(&grounds)
}

/// A control's edge pointed at, in `tone`: the tone, or where it is too close to the
/// edge it rests with to show (under 1.5:1), toward the words' colour instead.
pub fn lit_edge(tone: Color32) -> Color32 {
    let (p, grounds) = pal_now();
    p.lit_edge(tone, &grounds)
}

/// The edge of what is drawn on a card, now (see `Palette::card_edge`).
pub fn card_edge() -> Color32 {
    let (p, grounds) = pal_now();
    p.card_edge(grounds[0])
}

/// The colour of a place songs come from, as drawn now (see `Palette::place_colour`).
pub fn place_colour(place: &str) -> Color32 {
    let (p, grounds) = pal_now();
    p.place_colour(place, &grounds)
}

/// The least contrast the words on a tile keep over the visualiser across the app
/// behind it (see `Palette::reads_over`): crisp for the words, and the usual floor
/// for small text for the quiet ones.
pub const WIDE_WORDS: f32 = 10.0;
pub const WIDE_QUIET: f32 = 4.5;
/// How solid (out of 255) a see-through tile is made for that, unless its words would then
/// keep less than `LIT_KEEPS` of it: any more and there is no visualiser to see.
const LIT_MOST: u8 = 234;
const LIT_KEEPS: f32 = 0.8;

// The visualisers' colours against what they are drawn on. Every look takes its
// colours through a `VizInk` made for the ground under it, so a song's colours (or a
// theme's accents) that would sink into that ground are moved until they read:
// lightness only, the hue kept; on a light ground they are drawn as ink, deep and
// fairly solid, rather than as faint light; and where a colour still can't stand
// far enough off its ground, marks get a fine edge.

/// The least contrast (as WCAG counts it, 1 to 21) a visualiser's colour keeps with
/// its ground: the usual floor for a mark to be told from what is behind it.
pub const VIZ_CONTRAST: f32 = 3.0;
/// On a light ground the look is ink and drawn deeper.
pub const INK_CONTRAST: f32 = 4.5;
/// How dark and how light (HSL lightness) a colour may be moved for it, and still be
/// that colour rather than black or white.
const DARKEST: f32 = 0.12;
const LIGHTEST: f32 = 0.9;
/// A mark half drawn standing less than this off its ground gets an edge.
const EDGE_BELOW: f32 = 1.3;
/// What the edge stands off the ground at least: every ground has a colour this far
/// from it (the hardest, mid grey, still has 4.58:1 to black).
pub const EDGE_CONTRAST: f32 = 4.5;
/// How light a ground is (luminance) for the look to be drawn as ink on it.
const INK_GROUND: f32 = 0.4;
fn linear(v: u8) -> f32 {
    // (Worked out once for each there is: some looks ask thousands of times a frame.)
    static ALL: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|v| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        })
    });
    ALL[usize::from(v)]
}

/// Relative luminance of a colour's own red, green and blue (its alpha left out).
pub fn luminance(c: Color32) -> f32 {
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}

/// The contrast ratio between two colours, 1 (the same) to 21 (black and white).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What a letter or label on a solid `fill` is drawn in: near-black or white, whichever
/// stands further off it by WCAG 2.1's contrast ratio (white when they tie).
pub fn on_fill(fill: Color32) -> Color32 {
    const DARK: Color32 = Color32::from_gray(24);
    if contrast(DARK, fill) > contrast(Color32::WHITE, fill) { DARK } else { Color32::WHITE }
}

/// `colour` made to read on the one solid `ground` at `least` contrast: its hue kept and
/// its lightness moved, as little as will do (as `Palette::reads` does over the window's
/// surfaces). For what is drawn on a ground of its own, such as a card's picture.
pub fn reads_on(colour: Color32, ground: Color32, least: f32) -> Color32 {
    apart(colour, ground, least, 0.0, 1.0)
}

/// `top` (premultiplied, as egui keeps it) laid over the solid `under`, as egui draws it.
pub fn over(top: Color32, under: Color32) -> Color32 {
    let k = 1.0 - top.a() as f32 / 255.0;
    let f = |t: u8, u: u8| (t as f32 + u as f32 * k).round().min(255.0) as u8;
    Color32::from_rgb(f(top.r(), under.r()), f(top.g(), under.g()), f(top.b(), under.b()))
}

/// Hue (degrees), saturation and lightness, as `hsl` takes them.
fn to_hsl(c: Color32) -> (f32, f32, f32) {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = 60.0
        * if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
    (h, s.min(1.0), l)
}

/// Whether a mark stands out more on `ground` darker than it (else lighter).
fn darker_on(ground: Color32) -> bool {
    contrast(Color32::BLACK, ground) >= contrast(Color32::WHITE, ground)
}

/// `color` with its hue and saturation kept and its lightness moved away from
/// `ground`, as little as will do, until the two stand `least` apart; no darker than
/// `dark` nor lighter than `light`, so where that is not enough it stops there.
fn apart(color: Color32, ground: Color32, least: f32, dark: f32, light: f32) -> Color32 {
    let color = Color32::from_rgb(color.r(), color.g(), color.b());
    if contrast(color, ground) >= least {
        return color;
    }
    let (h, s, l) = to_hsl(color);
    let at = |l: f32| rgb(hsl(h, s, l));
    let end = if darker_on(ground) { dark.min(l) } else { light.max(l) };
    if contrast(at(end), ground) < least {
        return at(end);
    }
    let (mut near, mut far) = (l, end);
    for _ in 0..20 {
        let mid = (near + far) / 2.0;
        if contrast(at(mid), ground) >= least { far = mid } else { near = mid }
    }
    at(far)
}

/// A colour darkened by itself, as a multiply blend darkens: its strong channels keep
/// most of their strength and its weak ones lose more, so it comes out deeper and
/// richer rather than greyer, as ink on paper does. Its hue is kept: the blend alone
/// tips it towards its strongest channel (a rust towards crimson), and that, drawn
/// faint on paper, reads as pink.
fn deepen(c: Color32) -> Color32 {
    let f = |v: u8| (v as f32 * (0.35 + 0.65 * v as f32 / 255.0)).round() as u8;
    let (h, s, _) = to_hsl(c);
    let (_, richer, l) = to_hsl(Color32::from_rgb(f(c.r()), f(c.g()), f(c.b())));
    rgb(hsl(h, s.max(richer), l))
}

/// How the visualisers draw on one ground (see above).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VizInk {
    /// What the look is drawn on, as one solid colour.
    pub ground: Color32,
}

impl VizInk {
    pub fn on(ground: Color32) -> Self {
        Self { ground: Color32::from_rgb(ground.r(), ground.g(), ground.b()) }
    }

    /// Whether the ground is light enough for the look to be drawn as ink.
    pub fn ink(&self) -> bool {
        luminance(self.ground) > INK_GROUND
    }

    /// `color` as the look draws it here: moved until it reads on the ground, and on
    /// a light one deepened as ink.
    pub fn color(&self, color: Color32) -> Color32 {
        if self.ink() { apart(deepen(color), self.ground, INK_CONTRAST, DARKEST, LIGHTEST) } else { apart(color, self.ground, VIZ_CONTRAST, DARKEST, LIGHTEST) }
    }

    /// How solid a mark the look draws at strength `a` is drawn here: on a light ground
    /// more solid, since a faint dark colour on paper only greys it.
    pub fn alpha(&self, a: f32) -> f32 {
        let a = a.clamp(0.0, 1.0);
        if self.ink() { 1.0 - (1.0 - a).powf(2.6) } else { a }
    }

    /// What the look's highlights lean towards: away from the ground, white on a dark
    /// one and deep ink on a light one.
    pub fn glint(&self) -> Color32 {
        if darker_on(self.ground) { Color32::from_rgb(34, 30, 28) } else { Color32::WHITE }
    }

    /// `color` part way (`k`) to the highlight (as `flow::Tint` does it, for the tests of words over it).
    #[cfg(test)]
    pub fn toward_glint(&self, color: Color32, k: f32) -> Color32 {
        let g = self.glint();
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k.clamp(0.0, 1.0)).round() as u8;
        Color32::from_rgb(f(color.r(), g.r()), f(color.g(), g.g()), f(color.b(), g.b()))
    }

    /// The fine edge for marks in `color` (as `color` gave it), when they need one: when
    /// it could not be moved far enough off the ground and stay its colour, or drawn
    /// half strength it would barely stand off it. In the same hue, as far off the
    /// ground as it takes.
    pub fn edge(&self, color: Color32) -> Option<Color32> {
        let least = if self.ink() { INK_CONTRAST } else { VIZ_CONTRAST };
        let half = over(color.gamma_multiply(self.alpha(0.5)), self.ground);
        let close = contrast(color, self.ground) < least - 0.01 || contrast(half, self.ground) < EDGE_BELOW;
        close.then(|| apart(color, self.ground, EDGE_CONTRAST, 0.0, 1.0))
    }
}

/// What is behind the tiles now (see `note_backdrop`).
#[derive(Clone, Copy)]
struct Under {
    /// The tones of the theme's backdrop picture as it is drawn, while it has one.
    picture: Option<surface::Tones>,
    /// The glass the tiles are drawn as.
    pane: Glass,
    /// The colours are the listener's own (see `Rice::custom`).
    custom: bool,
}

impl Under {
    const NOTHING: Self = Self { picture: None, pane: surface::NONE, custom: false };
}

#[cfg(not(test))]
static BEHIND: RwLock<Under> = RwLock::new(Under::NOTHING);
// (Each test its own: they run side by side.)
#[cfg(test)]
thread_local! {
    static BEHIND: RwLock<Under> = const { RwLock::new(Under::NOTHING) };
}

fn behind() -> Under {
    #[cfg(not(test))]
    return *BEHIND.read().unwrap();
    #[cfg(test)]
    BEHIND.with(|b| *b.read().unwrap())
}

/// The average colour of the playing song's cover backdrop, while there is one.
static COVER: RwLock<Option<Color32>> = RwLock::new(None);

/// A picture's average colour (averaged as light is, then back to sRGB).
pub fn average(img: &ColorImage) -> Option<Color32> {
    let n = img.pixels.len();
    if n == 0 {
        return None;
    }
    let mut sum = [0.0f32; 3];
    for p in &img.pixels {
        for (s, v) in sum.iter_mut().zip([p.r(), p.g(), p.b()]) {
            *s += linear(v);
        }
    }
    let back = |v: f32| {
        let v = v / n as f32;
        let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (s.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Some(Color32::from_rgb(back(sum[0]), back(sum[1]), back(sum[2])))
}

/// The darkest and the brightest part of a picture (it is blurred already, so each
/// pixel stands for the patch around it).
pub fn extremes(img: &ColorImage) -> Option<(Color32, Color32)> {
    let solid = |c: &Color32| Color32::from_rgb(c.r(), c.g(), c.b());
    let dark = img.pixels.iter().min_by(|a, b| luminance(**a).total_cmp(&luminance(**b)))?;
    let bright = img.pixels.iter().max_by(|a, b| luminance(**a).total_cmp(&luminance(**b)))?;
    Some((solid(dark), solid(bright)))
}

/// The glass the tiles are drawn as now.
pub fn pane() -> Glass {
    behind().pane
}

/// Notes the theme's backdrop (None for a theme without one) and its glass, for
/// `viz_ground` and for how solid the tiles over it must be (see `floor_tile_now`).
pub fn note_backdrop(rice: &Rice) {
    let now = Under { picture: rice.backdrop.as_ref().and_then(|b| b.tones(&rice.glass, rice.palette.bg)), pane: rice.glass, custom: rice.custom };
    #[cfg(not(test))]
    {
        *BEHIND.write().unwrap() = now;
    }
    #[cfg(test)]
    BEHIND.with(|b| *b.write().unwrap() = now);
}

/// Notes the playing song's cover backdrop (None once there is none).
pub fn note_cover(img: Option<&ColorImage>) {
    *COVER.write().unwrap() = img.and_then(average);
}

/// What a visualiser is drawn on, as one colour: the theme's background or picture,
/// the song's cover over it at `cover` strength (0 where it is not shown), and, for
/// a look drawn inside a tile, the tile's fill over that.
pub fn viz_ground(cover: f32, in_tile: bool) -> Color32 {
    let p = pal();
    let mut ground = behind_tiles(&p);
    if let Some(art) = *COVER.read().unwrap()
        && cover > 0.0
    {
        ground = over(art.gamma_multiply(cover), ground);
    }
    if in_tile { over(tile_fill(&p), ground) } else { ground }
}

/// All that a look drawn inside a tile may lie on, for what must read over it wherever it
/// is: what `viz_ground` stands for it all with, then the tile over the darkest and the
/// brightest parts of what is behind it.
pub fn viz_grounds(cover: f32) -> [Color32; 4] {
    let p = pal();
    let (tile, art) = (tile_fill(&p), *COVER.read().unwrap());
    let [plain, dark, bright] = floor_grounds(&p).map(|ground| {
        let ground = Color32::from_rgb(ground.r(), ground.g(), ground.b());
        over(tile, art.filter(|_| cover > 0.0).map_or(ground, |art| over(art.gamma_multiply(cover), ground)))
    });
    [viz_ground(cover, true), plain, dark, bright]
}

/// What the visualiser across the app is drawn on, with the cover at `cover`: the tile over
/// it all, as on Now Playing; but behind the pages' tiles (`pages`), where those are pale
/// over a dark ground or dark over a pale one, that ground: in the tile's own ink it would
/// sink into what it is painted on.
pub fn wide_ground(cover: f32, pages: bool) -> Color32 {
    let on = viz_ground(cover, true);
    let bare = viz_ground(0.0, false);
    if pages && darker_on(bare) != darker_on(on) { bare } else { on }
}

/// What is behind the tiles of `p` on the pages, as one colour: its background or its
/// picture. (Clear's window is see-through: what is behind it can't be known, so its
/// solid background stands for it.)
fn behind_tiles(p: &Palette) -> Color32 {
    let ground = if p.base.a() == 255 { p.base } else { p.bg };
    behind().picture.map_or(ground, |t| t.all)
}

/// A song's cover as a window backdrop: shrunk, properly blurred and pulled towards
/// the theme's background so text on top stays readable. `wide` covers are video
/// stills, cut to the same middle square the app shows as the cover.
///
/// With it, what the cover says of its colours: to the visualisers, and its accents (see
/// `song_accents`).
pub fn art_backdrop(bytes: &[u8], wide: bool) -> Option<(ColorImage, crate::vibe::Cover, Option<Accents>)> {
    let img = crate::decode::cover(bytes).ok()?.to_rgb8();
    let img = if wide {
        let (w, h) = img.dimensions();
        image::imageops::crop_imm(&img, (w as f32 * 0.22) as u32, 0, (w as f32 * 0.56) as u32, h).to_image()
    } else {
        img
    };
    let thumb = image::imageops::thumbnail(&img, 144, 144);
    let cover = crate::vibe::read_cover(thumb.as_raw());
    let accents = hues_of(&thumb).map(|[_, pop, second]| Accents { pop, second });
    let small = image::imageops::blur(&thumb, 7.0);
    // (The theme itself, not what is on screen halfway through a fade to it.)
    let p = *BASE.read().unwrap();
    let keep = if p.light() { 0.4 } else { 0.5 };
    let [br, bg, bb, _] = p.bg.to_array();
    let mut pixels = small.into_raw();
    for px in pixels.chunks_exact_mut(3) {
        for (c, base) in px.iter_mut().zip([br, bg, bb]) {
            *c = (*c as f32 * keep + base as f32 * (1.0 - keep)) as u8;
        }
    }
    Some((ColorImage::from_rgb([144, 144], &pixels), cover, accents))
}

/// How light the overlay's cover (`art_vivid`) is, from its darkest to its brightest, on a dark
/// theme and on a light one: dark enough, or light enough, for the theme's words whatever
/// the cover is.
pub const VIVID: [[f32; 2]; 2] = [[0.34, 0.70], [0.84, 0.95]];

/// The cover of `art_backdrop` for the overlay: its own colors again, fuller, and as light as
/// `VIVID` says, so nothing gray has to be laid over it to be read on. Laid out for what is
/// far wider than it is high: the cover's top at the left, its foot at the right. The colors
/// are mixed as the eye does (OKLab), wide enough that nothing of the picture is left but
/// they, and one goes into the next with no patch between.
pub fn art_vivid(mixed: &ColorImage) -> ColorImage {
    const SIDE: usize = 48;
    const FROM: usize = 24;
    let p = *BASE.read().unwrap();
    let keep = if p.light() { 0.4 } else { 0.5 };
    let [w, h] = mixed.size;
    if w == 0 || h == 0 || w.checked_mul(h).is_none_or(|n| mixed.pixels.len() < n) {
        return ColorImage::filled([SIDE, SIDE], Color32::from_rgb(p.bg.r(), p.bg.g(), p.bg.b()));
    }
    let own = |c: u8, bg: u8| ((f32::from(c) - f32::from(bg) * (1.0 - keep)) / keep).clamp(0.0, 255.0) as u8;
    let seen: Vec<[f32; 3]> = (0..FROM * FROM).map(|i| {
        let c = mixed.pixels[((i / FROM) * h / FROM) * w + (i % FROM) * w / FROM];
        let [l, c, h] = crate::hue::to_oklch(vivid(Color32::from_rgb(own(c.r(), p.bg.r()), own(c.g(), p.bg.g()), own(c.b(), p.bg.b())), p.light()));
        [l, c * h.to_radians().cos(), c * h.to_radians().sin()]
    }).collect();
    // Each place is what lies round it, near more than far.
    let near: Vec<f32> = (0..2 * FROM * FROM).map(|d| (-(d as f32) / (2.0 * 3.0 * 3.0)).exp()).collect();
    let at = |x: usize, y: usize| {
        let (u, v) = (x as f32 / (SIDE - 1) as f32, y as f32 / (SIDE - 1) as f32);
        // (A little aslant: what is over is not only what is before.)
        let (cx, cy) = (egui::lerp(0.75..=0.25, v) * FROM as f32, (0.04 + 0.80 * u + 0.12 * v) * FROM as f32);
        let (mut sum, mut all) = ([0.0f32; 3], 0.0);
        for (i, c) in seen.iter().enumerate() {
            let (dx, dy) = ((i % FROM) as f32 + 0.5 - cx, (i / FROM) as f32 + 0.5 - cy);
            let k = near[((dx * dx + dy * dy) as usize).min(near.len() - 1)];
            (0..3).for_each(|n| sum[n] += k * c[n]);
            all += k;
        }
        let [l, a, b] = sum.map(|v| v / all);
        crate::hue::from_oklch([l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)])
    };
    ColorImage::new([SIDE, SIDE], (0..SIDE * SIDE).map(|i| at(i % SIDE, i / SIDE)).collect())
}

/// `c` as the overlay's cover has it. (A yellow this dark is olive and an orange brown, so on a
/// dark theme both go toward red, and the green next to them stays green.)
pub fn vivid(c: Color32, light: bool) -> Color32 {
    let ([l, c, h], [from, to]) = (crate::hue::to_oklch(c), VIVID[usize::from(light)]);
    let l = from + (to - from) * l.clamp(0.0, 1.0);
    if light {
        return crate::hue::from_oklch([l, c, h]);
    }
    let warm = match h {
        20.0..100.0 => 20.0 + (h - 20.0) * 0.35,
        100.0..145.0 => 48.0 + (h - 100.0) * (97.0 / 45.0),
        _ => h,
    };
    crate::hue::from_oklch([l, (c * 1.65).min(0.23), warm])
}

/// Whether noobify draws a picture behind the tiles (the desktop's wallpaper, or the
/// listener's own) rather than the theme's background, and whether it is the desktop's.
static PICTURED: AtomicBool = AtomicBool::new(true);
static DESKTOP: AtomicBool = AtomicBool::new(true);

pub fn pictured() -> bool {
    PICTURED.load(Ordering::Relaxed)
}

pub fn wallpapered() -> bool {
    DESKTOP.load(Ordering::Relaxed)
}

/// A quiet backdrop for the plain dark themes: the background colour with two soft
/// pools of the theme's accents, so the tiles have something to sit on.
fn glow(p: Palette) -> Glow {
    glow_at(p, 1.0)
}

/// The last few glows made, newest last. A colour dragged asks for its theme again at every
/// step; the glow is painted again only when it is of other colours.
#[cfg(not(test))]
static GLOWN: std::sync::Mutex<Vec<Glow>> = std::sync::Mutex::new(Vec::new());
// (Each test its own, as `BEHIND`, and how many it has painted.)
#[cfg(test)]
thread_local! {
    static GLOWN: std::sync::Mutex<Vec<Glow>> = const { std::sync::Mutex::new(Vec::new()) };
    static GLOWS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn glown<T>(f: impl FnOnce(&mut Vec<Glow>) -> T) -> T {
    #[cfg(not(test))]
    return f(&mut GLOWN.locked());
    #[cfg(test)]
    GLOWN.with(|g| f(&mut g.locked()))
}

/// `glow`, its pools `k` times as strong as the themes' own (never so strong that
/// a pool is the accent itself).
pub(crate) fn glow_at(p: Palette, k: f32) -> Glow {
    let key = (p.bg, p.accent, p.accent2, k.to_bits());
    if let Some(had) = glown(|kept| kept.iter().find(|g| g.key == key).cloned()) {
        return had;
    }
    let img = paint_glow(p, k);
    let made = Glow { key, tones: Tones::of(&img), img: std::sync::Arc::new(img) };
    glown(|kept| {
        // (Room for the theme's own, and the listener's on its way to settling.)
        if kept.len() >= 4 {
            kept.remove(0);
        }
        kept.push(made.clone());
    });
    made
}

fn paint_glow(p: Palette, k: f32) -> ColorImage {
    #[cfg(test)]
    GLOWS.with(|n| n.set(n.get() + 1));
    const W: usize = 320;
    const H: usize = 200;
    let of = [p.bg, p.accent, p.accent2];
    let mut pixels = Vec::with_capacity(W * H * 3);
    for y in 0..H {
        for x in 0..W {
            pixels.extend(glow_in(of, k, x as f32 / W as f32, y as f32 / H as f32));
        }
    }
    ColorImage::from_rgb([W, H], &pixels)
}

/// The glow of a background and two accents at a point of the window, each way from 0 to 1.
fn glow_in([bg, a, b]: [Color32; 3], k: f32, fx: f32, fy: f32) -> Rgb {
    let rgb = |c: Color32| [c.r() as f32, c.g() as f32, c.b() as f32];
    let (bg, a, b) = (rgb(bg), rgb(a), rgb(b));
    let pool = |cx: f32, cy: f32, r: f32| (1.0 - ((fx - cx).powi(2) + ((fy - cy) * 0.7).powi(2)).sqrt() / r).clamp(0.0, 1.0).powi(2);
    let (ka, kb) = ((pool(0.12, 0.05, 0.75) * 0.17 * k).min(0.6), (pool(0.95, 1.0, 0.8) * 0.13 * k).min(0.6));
    [0, 1, 2].map(|i| (bg[i] + (a[i] - bg[i]) * ka + (b[i] - bg[i]) * kb).clamp(0.0, 255.0) as u8)
}

/// The glow that `was` was painted for, in the accents on screen while they move (see
/// `hue`): the same pools, over `area` as a net of points a graphics card fills in.
pub fn moving_glow(was: &GlowKey, area: eframe::egui::Rect) -> eframe::egui::Mesh {
    const ACROSS: u32 = 32;
    const DOWN: u32 = 20;
    let p = pal();
    let mut mesh = eframe::egui::Mesh::default();
    for y in 0..=DOWN {
        for x in 0..=ACROSS {
            let (fx, fy) = (x as f32 / ACROSS as f32, y as f32 / DOWN as f32);
            let [r, g, b] = glow_in([was.0, p.accent, p.accent2], f32::from_bits(was.3), fx, fy);
            mesh.colored_vertex(area.lerp_inside(eframe::egui::vec2(fx, fy)), Color32::from_rgb(r, g, b));
        }
    }
    for y in 0..DOWN {
        for x in 0..ACROSS {
            let at = y * (ACROSS + 1) + x;
            mesh.add_triangle(at, at + 1, at + ACROSS + 1);
            mesh.add_triangle(at + 1, at + ACROSS + 2, at + ACROSS + 1);
        }
    }
    mesh
}

/// `c` turned as the accents on screen are, on a light theme or a dark one.
pub fn turned_now(c: Color32, light: bool) -> Color32 {
    let turn = *TURN.locked();
    if turn == crate::hue::Turn::NONE { c } else { turn.of(c, light) }
}

/// Whether the accents on screen are turned from where they rest now.
pub fn turning() -> bool {
    let (p, steady) = (*PALETTE.read().unwrap(), *STEADY.read().unwrap());
    (p.accent, p.accent2) != (steady.accent, steady.accent2)
}

/// Theme `n` over `behind` with `colors` laid over it, for a picture of it elsewhere than
/// on screen: nothing of the window's own is touched.
pub fn shown_in(n: u8, behind: Behind, colors: &ThemeOverrides) -> Palette {
    let n = colors.kept.unwrap_or(n);
    colors.laid_on(theme(n).palette.unwrap_or(DARK).over_ground(behind.ground(n)))
}

/// `shown_in`, its accents in the colours of the picture `img` behind it.
pub(crate) fn shown_over(n: u8, behind: Behind, colors: &ThemeOverrides, img: &image::RgbImage) -> Palette {
    let own = theme(colors.kept.unwrap_or(n)).palette.unwrap_or(DARK).over_ground(behind.ground(n));
    let grounds = surface::Copies::of(img).map_or_else(|| vec![own.bg], |c| {
        let t = surface::tones(&c.tones, &Glass::of(own_glass(behind.ground(n)), &colors.surface), own.bg);
        vec![t.all, t.dark, t.bright]
    });
    let p = colors.laid_on(own);
    hues_of(img).map_or(p, |hues| colors.in_hues(p, hues, &grounds))
}

/// `a` with `k` of `b` in it.
pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    a.lerp_to_gamma(b, k)
}

/// Reads the theme's picture, if it has one, and derives the palette and backdrop.
/// Slow-ish; run off the UI thread.
pub fn compute() -> Rice {
    compute_with(&crate::config::load().theme_colors)
}

/// The theme and what is behind it as saved, or as a developer's command line has them for
/// one run: `--theme N` (of any list, see `now`) and `--backdrop theme|desktop|glass|media`.
fn picked() -> (u8, Behind, bool, Option<u8>) {
    let cfg = crate::config::load();
    let said = |what: &str| crate::args::all().skip_while(|a| a != what).nth(1);
    let (mut theme, mut behind, mut follow, mut kept) = (cfg.theme, cfg.backdrop, cfg.picture_colors, cfg.theme_colors.kept);
    if let Some(now) = said("--theme").and_then(|n| n.parse().ok()).map(now) {
        (theme, behind, follow, kept) = (now.theme, now.backdrop.unwrap_or(behind), now.picture_colors, now.kept);
    }
    if let Some(b) = said("--backdrop").and_then(|b| Behind::ALL.into_iter().find(|k| k.key() == b)) {
        behind = b;
    }
    (theme, behind, follow, kept)
}

/// `compute` with `colors` for the listener's own (see `ThemeOverrides::dressed`):
/// the saved ones, or what Settings shows while a colour is being picked.
pub fn compute_with(colors: &ThemeOverrides) -> Rice {
    let (theme, behind, follow, kept) = picked();
    compute_as(theme, behind, follow, &ThemeOverrides { kept: colors.kept.or(kept), ..*colors })
}

/// Theme `theme` over `behind` with `colors` laid over it; `follow`: its accents in the
/// colours of the picture there (see `Palette::in_hues`).
fn compute_as(theme: u8, behind: Behind, follow: bool, colors: &ThemeOverrides) -> Rice {
    let (rice, ground, hues) = plain(colors.kept.unwrap_or(theme), behind, follow);
    let own = ThemeOverrides { surface: colors.surface, ..Default::default() };
    *OWN.write().unwrap() = match hues {
        Some(hues) => own.followed(own.dressed(Rice { backdrop: rice.backdrop.clone(), ..rice }, ground), hues).palette,
        None => rice.palette,
    };
    let rice = colors.dressed(rice, ground);
    match hues {
        Some(hues) => colors.followed(rice, hues),
        None => rice,
    }
}

/// Theme `theme` as it comes, over `behind`: its colours and its backdrop, what that came to
/// (its own background again, for a picture that isn't there), and with `follow` the colours
/// of the picture there. Behind Clear Glass that is the desktop's wallpaper, though it is
/// Windows that shows it.
fn plain(theme: u8, behind: Behind, follow: bool) -> (Rice, Ground, Option<Hues>) {
    let rice = |palette, backdrop| Rice { palette, backdrop, glass: surface::NONE, custom: false };
    let mut ground = behind.ground(theme);
    let own = self::theme(theme).palette.unwrap_or(DARK);
    let found = ground.pictured().then(|| if ground == Ground::Media { own_picture() } else { desktop_picture() }).flatten();
    if !matches!(found, Some((.., Some(_)))) {
        crate::wallpaper::set_source(None);
    }
    if ground == Ground::Media && found.is_none() {
        ground = Behind::Theme.ground(theme);
    }
    PICTURED.store(ground.pictured(), Ordering::Relaxed);
    DESKTOP.store(ground == Ground::Wallpaper, Ordering::Relaxed);
    ANY_GROUND.store(ground.glazed(), Ordering::Relaxed);
    let palette = own.over_ground(ground);
    let hues = follow.then(|| if ground == Ground::Glass { desktop_hues() } else { found.as_ref().and_then(|f| f.0) }).flatten();
    let made = match ground {
        // (The glass is Windows' own, put up by `apply` once these colours are on.)
        Ground::Colour | Ground::Glass => rice(palette, None),
        // Light, Ember and the moods glow softly from two corners, like paper in the sun and a fire.
        Ground::Gradient => rice(palette, Some(Backdrop::Glow(glow(palette)))),
        Ground::Wallpaper | Ground::Media => {
            let picture = found.map(|(_, picture, moving)| {
                if moving.is_some() {
                    crate::wallpaper::set_source(moving);
                }
                Backdrop::Picture(picture)
            });
            rice(palette, picture)
        }
    };
    (made, ground, hues)
}

/// The three colours of a picture (see `hues_of`), each a (hue, saturation).
type Hues = [(f32, f32); 3];

/// The least chroma a tile tinted by a picture has: enough to be seen, on a tile that has a
/// colour at all.
const TINT_LEAST: f32 = 0.012;

impl ThemeOverrides {
    /// `rice`, which these are laid over already, in the colours of the picture behind it:
    /// the accents, and the faintest tint of its tiles. What the listener picked stays as it
    /// is drawn without them, and nothing else of it is another: its glass, how solid
    /// anything is and what is behind it.
    fn followed(&self, rice: Rice, hues: Hues) -> Rice {
        let palette = self.in_hues(rice.palette, hues, &grounds_under(&rice.palette, rice.backdrop.as_ref(), &rice.glass));
        Rice { palette, ..rice }
    }

    /// `p`, with these laid over it, in the hues of a picture (see `followed`).
    fn in_hues(&self, p: Palette, hues: Hues, grounds: &[Color32]) -> Palette {
        let o = self.counted();
        let mut out = p.in_hues(hues, grounds);
        if o.get(Slot::Accent).is_some() {
            out.accent = p.accent;
        }
        if o.get(Slot::Secondary).is_some() {
            out.accent2 = p.accent2;
        }
        if o.get(Slot::Tiles).is_some() || o.get(Slot::Background).is_some() { out } else { out.tinted(hues[0], grounds) }
    }
}

/// The OKLCH hue of a (hue, saturation) of a picture.
fn hue_of((h, s): (f32, f32)) -> f32 {
    crate::hue::to_oklch(rgb(hsl(h, s.max(0.5), 0.55)))[2]
}

impl Palette {
    /// The theme with its accents turned to a picture's: the hue of each, as light and as
    /// strong as the theme's own, and from there only as far as it takes to read at 4.5:1 on
    /// every surface over `grounds`.
    fn in_hues(self, [_, pop, second]: Hues, grounds: &[Color32]) -> Self {
        // (The tile as it is drawn there now: another accent is no reason for another.)
        let tile = self.floor_tile(grounds);
        let on = Palette { tile, ..self };
        let plain = &grounds[..grounds.len().min(1)];
        let under: Vec<Color32> = grounds.iter().map(|g| over(tile, g.to_opaque())).chain([on.hardest(plain)]).collect();
        let reads = |c: Color32| under.iter().all(|u| contrast(c, *u) >= PICKED_CONTRAST);
        let accent = |own: Color32, to: (f32, f32)| {
            let [l, c, _] = crate::hue::to_oklch(own);
            let at = |l: f32| crate::hue::from_oklch([l, c, hue_of(to)]);
            let steps = |end: f32| (0..=200).map(move |n| l + (end - l) * n as f32 / 200.0);
            // (Tiles picked dark over a light theme's page: nothing reads on both, and it is
            // as light as the theme has it.)
            let (first, then) = if self.light() { (0.0, 1.0) } else { (1.0, 0.0) };
            steps(first).chain(steps(then)).map(at).find(|c| reads(*c)).unwrap_or_else(|| at(l))
        };
        Self { accent: accent(self.accent, pop), accent2: accent(self.accent2, second), ..self }
    }

    /// With the faintest of a picture's main colour in its tiles, no lighter or darker and no
    /// more or less solid than they were; black ones as they are.
    fn tinted(self, base: (f32, f32), grounds: &[Color32]) -> Self {
        let tint = |own: Color32| {
            let [r, g, b, a] = own.to_srgba_unmultiplied();
            let [l, c, _] = crate::hue::to_oklch(Color32::from_rgb(r, g, b));
            if a == 0 || l < 0.02 || l > 0.995 {
                return own;
            }
            let c = crate::hue::from_oklch([l, c.max(TINT_LEAST), hue_of(base)]);
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
        };
        let p = Self { tile: tint(self.tile), lit_tile: tint(self.lit_tile), ..self };
        // (A tint that would have them drawn more solid for their words is not worth it.)
        if p.floor_tile(grounds).a() > self.floor_tile(grounds).a() { self } else { p }
    }
}

/// A picture for the backdrop: the colours it gives, itself, and what moves in its place.
type Found = (Option<Hues>, Picture, Option<crate::wallpaper::Source>);

/// Wallpaper Engine's, where the desktop's picture `path` is its own. (One given for a test
/// is not.)
fn engine_of(path: &std::path::Path) -> Option<crate::wallpaper::Engine> {
    crate::wallpaper::engine().filter(|e| path == e.still)
}

/// What moves on the desktop: a video wallpaper's video.
fn moving_of(engine: crate::wallpaper::Engine) -> Option<crate::wallpaper::Source> {
    Some(crate::wallpaper::Source { video: engine.video?, since: engine.since, own: None })
}

/// The desktop's wallpaper.
fn desktop_picture() -> Option<Found> {
    let path = wallpaper_path()?;
    let (hues, picture) = read_picture(&path, 0.0, false, || crate::decode::wallpaper(&path).map(|i| i.into_rgb8()))?;
    // A video wallpaper: its colours from across the whole loop, so they hold still
    // while it plays, and the video for the moving backdrop.
    let moving = engine_of(&path).and_then(moving_of);
    let hues = moving.as_ref().and_then(crate::wallpaper::sampled).map_or(hues, |frames| hues_of(&frames));
    Some((hues, picture, moving))
}

/// The colours of the desktop's wallpaper alone, for a window it is seen through and not
/// drawn in. Kept for the last one: a picker being dragged asks at every step.
fn desktop_hues() -> Option<Hues> {
    type Kept = (PathBuf, Option<SystemTime>, Option<Hues>);
    static LAST: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    let path = wallpaper_path()?;
    let when = modified(&path);
    if let Some((p, w, hues)) = &*LAST.locked()
        && (p, *w) == (&path, when)
    {
        return *hues;
    }
    let frames = engine_of(&path).and_then(moving_of).as_ref().and_then(crate::wallpaper::sampled);
    let hues = frames.or_else(|| crate::decode::wallpaper(&path).map(|i| i.into_rgb8())).as_ref().and_then(hues_of);
    *LAST.locked() = Some((path, when, hues));
    hues
}

/// The listener's own picture or loop.
fn own_picture() -> Option<Found> {
    let own = crate::own_wallpaper::live();
    let path = own.path()?;
    let Some(own_loop) = own.plays() else {
        let (hues, picture) = read_picture(&path, 0.0, true, || crate::decode::wallpaper(&path).map(|i| i.into_rgb8()))?;
        return Some((hues, picture, None));
    };
    let source = crate::wallpaper::Source { video: path.clone(), since: SystemTime::UNIX_EPOCH, own: Some(own_loop) };
    let (hues, mut picture) = read_picture(&path, own_loop.start, true, || crate::wallpaper::still(&source))?;
    // (Its colours and what words must read over, from the whole loop and not its first picture.)
    let Some(frames) = crate::wallpaper::sampled(&source) else { return Some((hues, picture, Some(source))) };
    if let Some(copies) = surface::Copies::of(&frames) {
        picture.tones = copies.tones;
    }
    Some((hues_of(&frames), picture, Some(source)))
}

/// The picture the window holds now (its `Picture::id`), 0 for none: what need not be
/// read again to be drawn with other glass.
pub static ON_SCREEN: AtomicU64 = AtomicU64::new(0);

/// The picture at `path` (for a loop, `from` there) with its colours, read unless it is the one on screen. How the
/// last one measured is kept, and never its copies: they are tens of megabytes, and the
/// graphics card has them.
fn read_picture(path: &std::path::Path, from: f32, own: bool, read: impl FnOnce() -> Option<image::RgbImage>) -> Option<(Option<Hues>, Picture)> {
    type Kept = ((PathBuf, u32, bool), Option<SystemTime>, Option<Hues>, Picture);
    static LAST: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let when = modified(path);
    let mut last = LAST.locked();
    if let Some((p, w, hues, picture)) = &*last
        && (p.0.as_path(), p.1, p.2, *w) == (path, from.to_bits(), own, when)
        && picture.id == ON_SCREEN.load(Ordering::Relaxed)
    {
        return Some((*hues, picture.clone()));
    }
    let img = read()?;
    let copies = surface::Copies::of(&img)?;
    let hues = hues_of(&img);
    let picture = Picture { id: COUNT.fetch_add(1, Ordering::Relaxed) + 1, own, levels: Vec::new(), tones: copies.tones };
    *last = Some(((path.to_owned(), from.to_bits(), own), when, hues, picture.clone()));
    Some((hues, Picture { levels: copies.levels, ..picture }))
}

// ---- A card's picture in a theme of its own ----

/// A theme's own colours, by its name. For a card's picture made in a skin of its own,
/// whatever the window's theme (see `poster::Skin`).
pub(crate) fn palette_named(name: &str) -> Option<Palette> {
    THEMES.iter().find(|t| t.name == name)?.palette
}

/// The colours a picture (an album's cover) gives, as a theme of a picture has them.
pub(crate) fn palette_of_picture(img: &image::RgbImage) -> Palette {
    palette_of(img)
}

/// The colours lent to everything this thread draws while it is kept: a card's picture
/// laid out in a skin of its own (see `poster::lay_out_as`). Nothing else sees them (the
/// theme itself is left as it is), and what was lent before is back once it is
/// dropped, however the drawing ended.
pub(crate) struct Lent(Option<Palette>);

pub(crate) fn lend(palette: Palette) -> Lent {
    Lent(LENT.with(|l| l.replace(Some(palette))))
}

impl Drop for Lent {
    fn drop(&mut self) {
        LENT.with(|l| l.set(self.0));
    }
}

#[cfg(test)]
thread_local! {
    /// What the tiles lie over, lent with the colours (see `lend_on`).
    static LENT_GROUND: std::cell::Cell<Option<Color32>> = const { std::cell::Cell::new(None) };
}

/// `lend` for a test: the colours as a theme is on screen (its tile as solid as it is
/// over `ground`), and `ground` as what its tiles lie over, so what is drawn works out
/// its edges and inks as it would over that wallpaper or picture.
#[cfg(test)]
pub(crate) struct LentOn(#[allow(dead_code)] Lent, Option<Color32>);

#[cfg(test)]
pub(crate) fn lend_on(palette: Palette, ground: Color32) -> LentOn {
    LentOn(lend(palette), LENT_GROUND.with(|g| g.replace(Some(ground))))
}

#[cfg(test)]
impl Drop for LentOn {
    fn drop(&mut self) {
        LENT_GROUND.with(|g| g.set(self.1));
    }
}

/// The colours a picture gives.
pub(crate) fn palette_of(img: &image::RgbImage) -> Palette {
    // (A greyscale one: nothing to pick up.)
    hues_of(img).map_or_else(Palette::neutral, |[base, pop, second]| Palette::build(base, pop, second))
}

/// The three colours of a picture, each a (hue, saturation): what covers the most of it,
/// what pops, and a quieter one to go with that. None for a picture without colour.
fn hues_of(img: &image::RgbImage) -> Option<Hues> {
    // Two hue votes over a thumbnail: `area` finds the colour that covers the most of
    // the picture (it tints the surfaces), `vivid` finds the one that pops (the accent).
    let small = image::imageops::thumbnail(img, 128, 72);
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
    match (best(&area_s, &|_| true), best(&vivid_s, &|_| true)) {
        (Some(base), Some(pop)) if vivid_s[pop] > 0.5 => {
            // Quieter accent: the surface colour itself if the accent contrasts with it,
            // otherwise the next most vivid hue that does.
            let second = if apart(base, pop) >= 50 { Some(base) } else { best(&vivid_s, &|i| apart(i, pop) >= 50 && vivid_s[i] > vivid_s[pop] * 0.1) };
            let pop_c = colour(pop);
            Some([colour(base), pop_c, second.map_or((pop_c.0 + 35.0, pop_c.1), colour)])
        }
        _ => None,
    }
}

/// Typical saturation of a hue bin. `area` sums sqrt(sat), so this is an estimate that
/// leans slightly high, which suits accent colours.
fn mean_sat(sat_sum: f32, area: f32) -> f32 {
    if area <= 0.0 { 0.5 } else { (sat_sum / area).clamp(0.0, 1.0) }
}

/// The theme as chosen, before the song's accents or any fade are mixed in.
static BASE: RwLock<Palette> = RwLock::new(Palette::FIRST_FRAME);
/// Whether motion is reduced (Reduce motion in Settings; until that is set, Windows'
/// own "Animation effects"): no fades, slides or eased scrolling anywhere.
static STILL: AtomicBool = AtomicBool::new(false);

/// Whether motion is reduced now.
pub fn still() -> bool {
    #[cfg(test)]
    if let Some(still) = tests::STILL_HERE.get() {
        return still;
    }
    STILL.load(Ordering::Relaxed)
}

/// Reduces motion or lets it be, and draws egui's own widgets so (see `style`).
pub fn set_still(ctx: &egui::Context, on: bool) {
    STILL.store(on, Ordering::Relaxed);
    style(ctx, pal());
    ctx.request_repaint();
}

/// How long a fade or slide of `secs` takes: none with motion reduced.
pub fn secs(secs: f32) -> f32 {
    if still() { 0.0 } else { secs * crate::record::slow() }
}

/// Whether the system asks for no animations: Windows' "Animation effects"
/// (Accessibility, Visual effects). Elsewhere it is not known, and is no. (Nor do the
/// tests ask: how things move is tried the same on a computer with them off.)
pub fn system_still() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
        let mut on: i32 = 1;
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
        ok != 0 && on == 0
    }
    #[cfg(any(test, not(windows)))]
    false
}

// ---- The accent of the song playing (Settings, "Tint accent from current song").

/// A cover's accents, each a (hue, saturation): how light they are is the theme's to say.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Accents {
    pop: (f32, f32),
    second: (f32, f32),
}

/// The setting.
static TINTED: AtomicBool = AtomicBool::new(false);
/// The accents of the song playing now: None for no song, or a cover without colour.
static SONG: RwLock<Option<Accents>> = RwLock::new(None);

/// Turns the setting on or off, the accents easing over.
pub fn tint_from_song(ctx: &egui::Context, on: bool) {
    if TINTED.swap(on, Ordering::Relaxed) != on {
        ease_accents(ctx);
    }
}

/// Whether a song's accents are kept to tint with.
#[cfg(test)]
pub fn has_song_accents() -> bool {
    SONG.read().unwrap().is_some()
}

/// The song playing changed, or there is none.
pub fn song_accents(ctx: &egui::Context, accents: Option<Accents>) {
    let was = std::mem::replace(&mut *SONG.write().unwrap(), accents);
    if was != accents && TINTED.load(Ordering::Relaxed) {
        ease_accents(ctx);
    }
}

impl Palette {
    /// With a song's accents for its own: their hues, at a lightness that suits the theme,
    /// and with `guarded` moved from there until they read as words over `grounds` (see
    /// `settled`).
    fn sung(self, song: Accents, grounds: &[Color32], guarded: bool) -> Self {
        let (deep, soft) = if self.light() { (0.36, 0.34) } else { (0.66, 0.74) };
        let p = Self { accent: rgb(hsl(song.pop.0, song.pop.1.clamp(0.55, 0.92), deep)), accent2: rgb(hsl(song.second.0, song.second.1.clamp(0.4, 0.75), soft)), ..self };
        if guarded { p.settled(grounds) } else { p }
    }
}

impl Palette {
    /// The accents alone made to read as words on the tiles over `grounds` exactly as they
    /// are, and on the background. (Nothing goes by the text: that picked anew moves no
    /// accent.)
    fn accents_apart(self, grounds: &[Color32]) -> Self {
        let on = Palette { hover: Color32::TRANSPARENT, ..self };
        let plain = &grounds[..grounds.len().min(1)];
        let reads = |c| on.reads(c, plain, PICKED_CONTRAST);
        Palette { accent: reads(self.accent), accent2: reads(self.accent2), ..self }
    }
}

/// What the tiles of `p` lie over now, as `grounds_under` has it.
fn grounds_beneath(p: &Palette) -> Vec<Color32> {
    if p.base.a() < 255 {
        return grounds_under(p, None, &pane());
    }
    behind().picture.map_or_else(|| vec![p.bg], |t| vec![t.all, t.dark, t.bright])
}

/// The theme `base` as it is shown: with the song's accents, while they are asked for.
fn with_song(base: Palette) -> Palette {
    match *SONG.read().unwrap() {
        Some(song) if TINTED.load(Ordering::Relaxed) => {
            let behind = behind();
            let sung = base.sung(song, &grounds_beneath(&base), behind.pane.guarded);
            // (Over the listener's own colours the guard is off, but a song's accents are
            // nobody's pick.)
            if behind.custom && !behind.pane.guarded { sung.accents_apart(&grounds_beneath(&base)) } else { sung }
        }
        _ => base,
    }
}

/// A change of colours in progress.
#[derive(Clone, Copy)]
struct Fade {
    from: Palette,
    to: Palette,
    began: std::time::Instant,
    secs: f32,
    /// The accents are kept readable on the way too: halfway between two that read, a
    /// colour can be darker than both. (Said as it begins: easing back to the theme's
    /// own, the setting is off already.)
    guarded: bool,
}

impl Fade {
    /// The colours `k` of the way through, eased in and out.
    fn at(&self, k: f32) -> Palette {
        let p = self.from.lerp(&self.to, k * k * (3.0 - 2.0 * k));
        if self.guarded { p.settled(&grounds_beneath(&p)) } else { p }
    }
}

static FADE: std::sync::Mutex<Option<Fade>> = std::sync::Mutex::new(None);

/// Switches to `palette`, fading from the colours on screen now. (Its backdrop noted
/// first, see `note_backdrop`: the song's accents are made to read on it.)
///
/// Whether a song's cover mixed into the last one (see `art_backdrop`) is out of date.
pub fn apply(ctx: &egui::Context, palette: Palette) -> bool {
    let was = std::mem::replace(&mut *BASE.write().unwrap(), palette);
    fade_to(ctx, with_song(palette), 0.4, TINTED.load(Ordering::Relaxed) && pane().guarded);
    (was.bg, was.light()) != (palette.bg, palette.light())
}

/// The accents over to the song's, or back to the theme's: slowly, as a song comes in.
fn ease_accents(ctx: &egui::Context) {
    let base = *BASE.read().unwrap();
    fade_to(ctx, with_song(base), 1.2, pane().guarded);
}

fn fade_to(ctx: &egui::Context, to: Palette, secs: f32, guarded: bool) {
    *FADE.locked() = Some(Fade { from: *STEADY.read().unwrap(), to, began: std::time::Instant::now(), secs, guarded });
    // A theme to be seen through needs the glass up before it fades in (and keeps it
    // until it has faded out, see `tick`).
    if to.base.a() < 255 {
        glass::show(true);
    }
    ctx.request_repaint();
}

/// How the accents are turned at this frame.
static TURN: std::sync::Mutex<crate::hue::Turn> = std::sync::Mutex::new(crate::hue::Turn::NONE);

/// Call every frame. Carries a change of theme or of the song's accents through its fade,
/// and the accents' own motion over that (see `hue`).
pub fn tick(ctx: &egui::Context) {
    let steady = fade_on(ctx);
    let turn = crate::hue::step();
    let was = std::mem::replace(&mut *TURN.locked(), turn);
    if steady.is_none() && turn == was {
        return;
    }
    if turn != crate::hue::Turn::NONE && crate::in_view(ctx) {
        // (Thirty times a second: a hue on its way has no need of more.)
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
    let steady = steady.unwrap_or_else(|| *STEADY.read().unwrap());
    let light = steady.light();
    paint(ctx, Palette { accent: turn.of(steady.accent, light), accent2: turn.of(steady.accent2, light), ..steady });
    *STEADY.write().unwrap() = steady;
}

/// The colours at this point of a change of them, if one is under way.
fn fade_on(ctx: &egui::Context) -> Option<Palette> {
    let mut fading = FADE.locked();
    let fade = (*fading)?;
    let k = if still() { 1.0 } else { fade.began.elapsed().as_secs_f32() / fade.secs };
    if k >= 1.0 {
        *fading = None;
        glass::show(fade.to.base.a() < 255);
        return Some(fade.to);
    }
    ctx.request_repaint();
    Some(fade.at(k))
}

fn paint(ctx: &egui::Context, palette: Palette) {
    *PALETTE.write().unwrap() = palette;
    style(ctx, palette);
}

/// The room a list that scrolls keeps for its scrollbar, beside what it lists.
pub(crate) const SCROLL_GUTTER: f32 = 12.0;

/// egui's own widgets and lists as `palette` has them (see `paint`).
pub(crate) fn style(ctx: &egui::Context, palette: Palette) {
    // (Over the tile as it is filled without the visualiser, see `floor_tile_now`.)
    let v = visuals(Palette { tile: floor_tile_now(&palette), ..palette }, &grounds_now(&palette));
    ctx.set_visuals(v);
    // Keep scrollbars out of the content: reserve a gutter instead of overlaying it.
    ctx.all_styles_mut(|s| {
        // Words here are for clicking, not for selecting: left selectable, every
        // clickable title showed the text cursor instead of a hand.
        s.interaction.selectable_labels = false;
        s.spacing.scroll.floating_allocated_width = SCROLL_GUTTER;
        // Lists sit on see-through tiles over a picture, so there is no single colour
        // for their ends to fade into; a fade would show as a band.
        s.spacing.scroll.fade.strength = 0.0;
        // A list's bar is there only while the list is pointed at (its room beside the list
        // is kept, so nothing moves): that a list goes on is told by its foot fading out.
        // Pointed at itself it widens to be grabbed, its handle never too short to.
        s.spacing.scroll.dormant_handle_opacity = 0.0;
        s.spacing.scroll.dormant_background_opacity = 0.0;
        s.spacing.scroll.floating_width = 3.0;
        s.spacing.scroll.handle_min_length = 24.0;
        // Motion reduced: egui's own fades and eased scrolling too.
        let still = still();
        s.animation_time = if still { 0.0 } else { 0.2 };
        s.scroll_animation = if still { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::default() };
    });
}

/// egui's own widgets in the colours of `p`, its tiles over `grounds`.
fn visuals(p: Palette, grounds: &[Color32]) -> egui::Visuals {
    let mut v = if p.light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    // (egui's own wheel redraws as fast as it can: see `spinner`.)
    v.image_loading_spinners = false;
    // How solid the soft edges of letters are drawn. Thin strokes (a monospace face at
    // small sizes above all) fade into a dark background with the stock setting; this
    // gives them more weight without changing the font. Lower is heavier.
    v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(if p.light() { 0.7 } else { 0.4 } * crate::fonts::heft_now());
    // Dark letters on a light background show every pixel they were snapped to: the
    // hinted outlines read as jagged and stiff there. Unhinted, they keep their shape.
    // (On dark backgrounds the heavier edges hide it, and hinting keeps them crisp.)
    v.text_options.font_hinting = !p.light();
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.window_stroke = Stroke::new(1.0, p.border);
    let round = |r: f32, high: f32| CornerRadius::same(crate::feel::rounded(r, high).round() as u8);
    v.window_corner_radius = CornerRadius::same(crate::feel::radius());
    v.menu_corner_radius = round(5.0, 24.0);
    // The fill of text boxes: a step darker than the tiles either way.
    v.extreme_bg_color = p.field();
    v.override_text_color = Some(p.text);
    // (What an empty text box says goes in it, kept readable.)
    v.weak_text_color = Some(p.placeholder(v.weak_text_alpha, grounds));
    v.hyperlink_color = p.accent2;
    v.selection.bg_fill = p.under_text(0.55, grounds);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.slider_trailing_fill = true;
    let radius = round(4.0, 20.0);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = radius;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    // An edge as wide at rest as in every other state, only clear: egui keeps a
    // control's size whatever its edge is by taking the edge's width from its padding,
    // so with none at rest and one pointed at, a button that drew an edge of its own
    // came out 2 px narrower pointed at, pressed or with the keys on it, and every
    // chip beside it in a row of Settings jumped 2 px sideways. And an edge a control's
    // (3:1 off what it lies on): a plain button, a chip of the pages and a drop-down box
    // were told from the page by their words alone.
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.control_edge(grounds));
    v.widgets.inactive.bg_fill = p.hover;
    v.widgets.inactive.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_fill = p.accent.gamma_multiply(0.35);
    // (As much less than a quarter as keeps a button's words readable on it: 4.13:1
    // over a white wallpaper.)
    v.widgets.hovered.weak_bg_fill = p.under_text(0.25, grounds);
    // (Pointed at, an edge that shows against the one it rests with.)
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.lit_edge(p.accent, grounds));
    v.widgets.active.bg_fill = p.under_text(0.5, grounds);
    v.widgets.active.weak_bg_fill = p.under_text(0.4, grounds);
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    // (Headings are egui's strong text, its own white or black: beside a text colour picked,
    // that is one of the page's words left out of it.)
    if behind().custom {
        v.widgets.active.fg_stroke.color = p.text;
    }
    v
}

/// Clear's frosted glass: Windows blurs what is behind the window and shows it
/// wherever the window is see-through. A window can only be see-through if it was
/// made so when it opened, so on Windows 11 it always is (`main` asks `possible`);
/// every other theme covers it all in solid colour, and the blur is only put up while
/// Clear is on, so it can be switched to and from at once.
///
/// The blur is the one Windows 10 brought in for its own see-through panels (asked
/// for with SetWindowCompositionAttribute, which Microsoft never wrote up but which
/// has stayed put since), not Windows 11's acrylic or mica "backdrops": those go flat
/// grey whenever the window is not the one in use, which for a music player is most
/// of the time, need the window's frame spread over all of it (which drew Windows'
/// own close and minimise buttons over noobify's), and frost more heavily than Clear
/// is meant to. This blur is a plain one, the same in use or not; how frosted Clear
/// looks over it is the tint in its colours (`CLEAR_WINDOW_TINT`).
pub mod glass {
    use std::sync::Mutex;

    /// Whether the glass is offered here: on Windows 11 (build 22000 on). Windows 10
    /// has the same blur, but noobify has not been tried with it there, so it gets
    /// Desktop's look instead. `NOOBIFY_NO_GLASS` says no, to see that.
    pub fn possible() -> bool {
        // (A copy of the tests that is to have it, wherever it runs.)
        #[cfg(test)]
        if std::env::var_os("NOOBIFY_TEST_GLASS").is_some() {
            return true;
        }
        static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *CAN.get_or_init(|| crate::args::var_os("NOOBIFY_NO_GLASS").is_none() && build().is_some_and(|b| b >= 22000))
    }

    /// Windows' build number (26100, 22631…), for a bug report's details.
    pub fn windows_build() -> Option<u32> {
        build()
    }

    #[cfg(windows)]
    fn build() -> Option<u32> {
        use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, name) = (wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), wide("CurrentBuildNumber"));
        let mut buf = [0u16; 16];
        let mut size = std::mem::size_of_val(&buf) as u32;
        // SAFETY: the buffer and its size in bytes go together; the strings end in 0.
        let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) } == 0;
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        ok.then(|| String::from_utf16_lossy(&buf[..len]).trim().parse().ok()).flatten()
    }

    #[cfg(not(windows))]
    fn build() -> Option<u32> {
        None
    }

    /// noobify's window, and whether the glass is up on it.
    static WINDOW: Mutex<Option<(isize, bool)>> = std::sync::Mutex::new(None);

    /// The window the glass goes on, once it is open.
    pub fn attach(window: &impl raw_window_handle::HasWindowHandle) {
        if !possible() {
            return;
        }
        if let Ok(raw_window_handle::RawWindowHandle::Win32(h)) = window.window_handle().map(|h| h.as_raw()) {
            *WINDOW.lock().unwrap() = Some((h.hwnd.get(), false));
        }
    }

    /// Puts the glass up behind the window, or takes it down again.
    pub fn show(on: bool) {
        let mut window = WINDOW.lock().unwrap();
        let Some((hwnd, up)) = window.as_mut() else { return };
        if *up != on {
            *up = on;
            set(*hwnd, on);
        }
    }

    #[cfg(windows)]
    fn set(hwnd: isize, on: bool) {
        /// What SetWindowCompositionAttribute is given for the window's "accent": how
        /// its see-through parts are drawn.
        #[repr(C)]
        struct Accent {
            state: u32,
            flags: u32,
            tint: u32,
            animation: u32,
        }
        #[repr(C)]
        struct Attribute {
            which: u32,
            data: *mut Accent,
            size: usize,
        }
        // Not in Windows' import libraries, so linked by name from user32.dll itself.
        #[link(name = "user32", kind = "raw-dylib")]
        unsafe extern "system" {
            fn SetWindowCompositionAttribute(hwnd: isize, data: *mut Attribute) -> i32;
        }
        const ACCENT_POLICY: u32 = 19;
        const DISABLED: u32 = 0;
        const BLUR_BEHIND: u32 = 3;
        let mut accent = Accent { state: if on { BLUR_BEHIND } else { DISABLED }, flags: 0, tint: 0, animation: 0 };
        let mut attribute = Attribute { which: ACCENT_POLICY, data: &mut accent, size: std::mem::size_of::<Accent>() };
        // SAFETY: the window is noobify's own, open for as long as noobify runs, and
        // the accent is passed with its size and outlives the call.
        unsafe { SetWindowCompositionAttribute(hwnd, &mut attribute) };
    }

    #[cfg(not(windows))]
    fn set(_hwnd: isize, _on: bool) {}
}

/// The heavier cut of the text font, for titles and the line being sung.
pub fn bold() -> FontFamily {
    family(1).unwrap_or(FontFamily::Name("bold".into()))
}

/// Text is set in Segoe UI, the Windows interface font: proportional, drawn for
/// screens and far easier to read in sentences than a fixed-width face. JetBrainsMono
/// Nerd Font supplies the icons and stays the monospace face; it is built into
/// noobify, because few PCs have it and without it the icons are empty boxes. The
/// other text fonts are read from the PC, and one that is missing is simply left out.
/// The space between an icon and the words after it: spaces are narrow in Segoe UI
/// and wide in a monospace face, so the count differs.
pub fn gap() -> &'static str {
    if MONO_TEXT.load(Ordering::Relaxed) { "  " } else { "    " }
}
static MONO_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How wide the text font's letters are on average, in ems, measured on a line of
/// ordinary words (JetBrains Mono's are 0.6). Measured once for each font installed.
pub fn text_advance_em(ctx: &egui::Context) -> f32 {
    const LINE: &str = "The quick brown fox jumps over the lazy dog while we all sing along";
    static MEASURED: std::sync::Mutex<Option<((String, usize), f32)>> = std::sync::Mutex::new(None);
    // The font in use now (its name and the size of its file): `set_fonts` takes
    // effect a frame later, so the setting alone could pair a new font with the old
    // one's measure.
    let font = ctx.fonts(|f| {
        let d = f.definitions();
        let name = d.families.get(&FontFamily::Proportional).and_then(|names| names.first()).cloned().unwrap_or_default();
        let bytes = d.font_data.get(&name).map_or(0, |data| AsRef::<[u8]>::as_ref(&*data.font).len());
        (name, bytes)
    });
    let mut measured = MEASURED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((was, em)) = measured.as_ref()
        && *was == font
    {
        return *em;
    }
    let wide = ctx.fonts_mut(|f| f.layout_no_wrap(LINE.to_owned(), egui::FontId::proportional(100.0), Color32::WHITE).size().x);
    // (To a thousandth: a monospace face comes out at exactly its advance.)
    let em = (wide / 100.0 / LINE.chars().count() as f32 * 1000.0).round() / 1000.0;
    let em = if em.is_finite() && em > 0.0 { em } else { 0.6 };
    *measured = Some((font, em));
    em
}


/// The PC's own fonts for what the text fonts cannot draw in a song title or a
/// name: plain text, symbols (two groups: Linux has them as two files), then
/// Japanese, Chinese, Korean, Thai and the Indian scripts. Of each group the first
/// file found is used, and a group with none on this PC is left out.
///
/// Each group names Windows' file first (in its Fonts folder), then where the
/// common Linux distributions keep theirs under /usr/share/fonts (Debian and Ubuntu,
/// Arch, Fedora), then macOS's in /System/Library/Fonts: a PC has only its own.
/// Without the Linux ones a heart or a Japanese title in a party's recap was an
/// empty box there. Outline fonts only: the colour emoji fonts are pictures, which
/// are not drawn.
const FALLBACKS: [&[&str]; 8] = [
    &[
        "segoeui.ttf",
        "truetype/dejavu/DejaVuSans.ttf",
        "TTF/DejaVuSans.ttf",
        "dejavu/DejaVuSans.ttf",
        "dejavu-sans-fonts/DejaVuSans.ttf",
        "truetype/noto/NotoSans-Regular.ttf",
        "noto/NotoSans-Regular.ttf",
        "google-noto/NotoSans-Regular.ttf",
        "truetype/liberation/LiberationSans-Regular.ttf",
        "liberation/LiberationSans-Regular.ttf",
        "Helvetica.ttc",
    ],
    &[
        "seguisym.ttf",
        "truetype/noto/NotoSansSymbols2-Regular.ttf",
        "noto/NotoSansSymbols2-Regular.ttf",
        "google-noto/NotoSansSymbols2-Regular.ttf",
        "google-noto-sans-symbols-2-fonts/NotoSansSymbols2-Regular.ttf",
        "truetype/ancient-scripts/Symbola_hint.ttf",
        "TTF/Symbola.ttf",
        "gdouros-symbola/Symbola.ttf",
        "Apple Symbols.ttf",
    ],
    &["truetype/noto/NotoSansSymbols-Regular.ttf", "noto/NotoSansSymbols-Regular.ttf", "google-noto/NotoSansSymbols-Regular.ttf"],
    &[
        "YuGothR.ttc",
        "msgothic.ttc",
        "opentype/noto/NotoSansCJK-Regular.ttc",
        "truetype/noto/NotoSansCJK-Regular.ttc",
        "noto-cjk/NotoSansCJK-Regular.ttc",
        "google-noto-cjk/NotoSansCJK-Regular.ttc",
        "google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
        "opentype/ipafont-gothic/ipag.ttf",
        "truetype/fonts-japanese-gothic.ttf",
        "\u{30d2}\u{30e9}\u{30ae}\u{30ce}\u{89d2}\u{30b4}\u{30b7}\u{30c3}\u{30af} W3.ttc",
        "Hiragino Sans GB.ttc",
    ],
    &["msyh.ttc", "truetype/wqy/wqy-microhei.ttc", "wqy-microhei/wqy-microhei.ttc", "truetype/arphic/uming.ttc", "PingFang.ttc", "STHeiti Light.ttc"],
    &["malgun.ttf", "truetype/nanum/NanumGothic.ttf", "nanum/NanumGothic.ttf", "truetype/unfonts-core/UnDotum.ttf", "AppleSDGothicNeo.ttc"],
    &["LeelawUI.ttf", "truetype/noto/NotoSansThai-Regular.ttf", "noto/NotoSansThai-Regular.ttf", "google-noto/NotoSansThai-Regular.ttf", "truetype/tlwg/Loma.ttf", "Thonburi.ttc", "Supplemental/Thonburi.ttc"],
    &[
        "Nirmala.ttc",
        "Nirmala.ttf",
        "truetype/noto/NotoSansDevanagari-Regular.ttf",
        "noto/NotoSansDevanagari-Regular.ttf",
        "google-noto/NotoSansDevanagari-Regular.ttf",
        "truetype/lohit-devanagari/Lohit-Devanagari.ttf",
        "Kohinoor.ttc",
        "Supplemental/Devanagari Sangam MN.ttc",
    ],
];

/// Where fonts are looked for on this PC: Windows' two folders, the user's own on
/// Linux and macOS (under `home`, `config::home_dir`), then the system's there.
pub(crate) fn font_dirs(home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(p).join("Microsoft/Windows/Fonts"));
        }
        if let Some(p) = std::env::var_os("WINDIR") {
            dirs.push(PathBuf::from(p).join("Fonts"));
        }
    }
    if let Some(home) = home {
        dirs.push(home.join(".local/share/fonts"));
        dirs.push(home.join("Library/Fonts"));
    }
    for d in ["/usr/share/fonts/TTF", "/usr/share/fonts/truetype/jetbrains-mono", "/usr/share/fonts/JetBrainsMonoNerd", "/usr/share/fonts", "/usr/local/share/fonts", "/System/Library/Fonts", "/Library/Fonts"] {
        dirs.push(d.into());
    }
    dirs
}

/// The fallback fonts this PC has: for each group of `FALLBACKS` its first file that
/// `load` reads, with the name it is installed under and what was read. A file that
/// is missing, unreadable or damaged is passed over for the next of its group (the
/// first on disk alone, a damaged one left its whole group out); a group with none
/// that reads is left out.
fn fallbacks<T>(load: impl Fn(&str) -> Option<T>) -> Vec<(String, &'static str, T)> {
    FALLBACKS.iter().filter_map(|files| files.iter().find_map(|file| Some((format!("fallback-{file}"), *file, load(file)?)))).collect()
}

/// A font file, mapped from disk rather than read: the pages are the system's own,
/// shared with every other program using the font, and only the parts drawn from
/// are brought into memory. (Read whole, the fallbacks alone took some 56 MB.)
fn mapped(dirs: &[PathBuf], file: &str) -> Option<FontData> {
    dirs.iter().find_map(|d| {
        let f = std::fs::File::open(d.join(file)).ok()?;
        // Safe enough: font files are not rewritten while in use (Windows holds
        // them open itself), and the map is only ever read.
        let map = unsafe { memmap2::Mmap::map(&f) }.ok()?;
        // (A file that is no font, or a damaged one, is passed over like a missing
        // one: handed on, it would stop the app as it opens.)
        skrifa::FontRef::from_index(&map, 0).ok()?;
        let tweak = centred(&map);
        Some(FontData::from_blob(std::sync::Arc::new(map), 0).tweak(tweak))
    })
}

/// How far up to draw a font's letters for capitals to sit in the middle of their
/// line, as a share of the font size. Every font puts its letters at its own height
/// within the line it asks for: JetBrains Mono, which the layout was drawn around,
/// centres its capitals; Segoe UI sits them some 6% of the size lower, so a name or a
/// label set beside a picture or an icon read as a pixel or two low (more at a larger
/// interface size). Taken from the font's own measurements, so any font lines up.
fn centred(data: &[u8]) -> egui::epaint::text::FontTweak {
    use skrifa::MetadataProvider;
    let mut tweak = egui::epaint::text::FontTweak::default();
    // (The first face, as `mapped` installs: a collection, .ttc, has no single font
    // to read, so `FontRef::new` refused it and Helvetica Neue was left uncentred.)
    let Ok(font) = skrifa::FontRef::from_index(data, 0) else { return tweak };
    let m = font.metrics(skrifa::instance::Size::unscaled(), skrifa::instance::LocationRef::default());
    if let Some(cap) = m.cap_height.filter(|c| *c > 0.0) {
        tweak.y_offset_factor = cap_offset(m.ascent, m.descent, m.leading, cap, m.units_per_em as f32);
    }
    tweak
}

/// `centred`'s sum: the baseline sits `ascent` below the line's top and the line is
/// `ascent - descent + leading` tall (as egui lays it out), so the capitals' middle is
/// `ascent - cap / 2` down and the line's middle half its height. Negative is up.
fn cap_offset(ascent: f32, descent: f32, leading: f32, cap: f32, em: f32) -> f32 {
    let low = (ascent - cap / 2.0) - (ascent - descent + leading) / 2.0;
    (-low / em).clamp(-0.15, 0.15)
}

/// The files of the first text font (the Font row's "Segoe UI" on Windows, "System"
/// elsewhere), each with its heavier cut ("" where it has none in a file of its own),
/// best first: `os` is `std::env::consts::OS`. Windows has Segoe UI and nothing else is
/// asked for there. macOS has its own interface font (San Francisco), then Helvetica
/// Neue, then Arial; Linux has DejaVu Sans, Liberation Sans, Noto Sans or Ubuntu,
/// under whichever folder its distribution keeps them in (Debian and Ubuntu, Arch,
/// Fedora). Only "segoeui.ttf" was asked for, so off Windows "System" came out as
/// JetBrains Mono. The names are looked for under `font_dirs`.
///
/// A collection (.ttc) is read at its first face alone (`mapped`), which is the
/// regular one in Helvetica Neue's; its bold is a later face of the same file, so it
/// has no heavier cut here, like San Francisco, which is one file for every weight.
fn system_fonts(os: &str) -> &'static [(&'static str, &'static str)] {
    match os {
        "windows" => &[("segoeui.ttf", "seguisb.ttf")],
        "macos" => &[
            ("SFNS.ttf", ""),
            ("SFNSText.ttf", ""),
            ("HelveticaNeue.ttc", ""),
            ("Supplemental/Arial.ttf", "Supplemental/Arial Bold.ttf"),
            ("Arial.ttf", "Arial Bold.ttf"),
        ],
        _ => &[
            ("truetype/dejavu/DejaVuSans.ttf", "truetype/dejavu/DejaVuSans-Bold.ttf"),
            ("TTF/DejaVuSans.ttf", "TTF/DejaVuSans-Bold.ttf"),
            ("dejavu/DejaVuSans.ttf", "dejavu/DejaVuSans-Bold.ttf"),
            ("dejavu-sans-fonts/DejaVuSans.ttf", "dejavu-sans-fonts/DejaVuSans-Bold.ttf"),
            ("truetype/liberation/LiberationSans-Regular.ttf", "truetype/liberation/LiberationSans-Bold.ttf"),
            ("truetype/liberation2/LiberationSans-Regular.ttf", "truetype/liberation2/LiberationSans-Bold.ttf"),
            ("liberation/LiberationSans-Regular.ttf", "liberation/LiberationSans-Bold.ttf"),
            ("liberation-sans/LiberationSans-Regular.ttf", "liberation-sans/LiberationSans-Bold.ttf"),
            ("liberation-sans-fonts/LiberationSans-Regular.ttf", "liberation-sans-fonts/LiberationSans-Bold.ttf"),
            ("truetype/noto/NotoSans-Regular.ttf", "truetype/noto/NotoSans-Bold.ttf"),
            ("noto/NotoSans-Regular.ttf", "noto/NotoSans-Bold.ttf"),
            ("google-noto/NotoSans-Regular.ttf", "google-noto/NotoSans-Bold.ttf"),
            ("truetype/ubuntu/Ubuntu-R.ttf", "truetype/ubuntu/Ubuntu-B.ttf"),
            ("truetype/ubuntu/Ubuntu[wdth,wght].ttf", ""),
            ("ubuntu/Ubuntu-R.ttf", "ubuntu/Ubuntu-B.ttf"),
            ("ubuntu-font-family/Ubuntu-R.ttf", "ubuntu-font-family/Ubuntu-B.ttf"),
        ],
    }
}

/// Which of `fonts` (`system_fonts`) to install: the first whose regular file `has`
/// finds. With one to choose from (Windows) it is that one unasked, and with none
/// found the first, which then is not there to install either.
fn system_font(fonts: &'static [(&'static str, &'static str)], has: impl Fn(&str) -> bool) -> (&'static str, &'static str) {
    match fonts {
        [] => ("", ""),
        [only] => *only,
        _ => *fonts.iter().find(|(regular, _)| has(regular)).unwrap_or(&fonts[0]),
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    crate::fonts::install(ctx);
}

/// `text` without the emoji no font here can draw, which were empty boxes: only Windows
/// has them as outlines (see `FALLBACKS`). A letter no font has stays a box, as a name
/// with letters missing would be another name; so does text that is nothing but such emoji.
pub(crate) fn drawable<'a>(ctx: &egui::Context, text: &'a str, font: &egui::FontId) -> std::borrow::Cow<'a, str> {
    let emoji = |c: char| matches!(c, '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' | '\u{1f000}'..='\u{1fbff}');
    if !text.chars().any(emoji) {
        return text.into();
    }
    let mut kept = String::with_capacity(text.len());
    let (mut cut, mut any) = (false, false);
    for c in text.chars() {
        // (What joins or varies an emoji goes with it.)
        cut = if emoji(c) { !ctx.fonts_mut(|f| f.has_glyph(font, c)) } else { cut && matches!(c, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}') };
        any |= cut;
        // (Nor is the space before it left standing: two in a row, or one before a comma.)
        if any && kept.ends_with(' ') && matches!(c, ' ' | ',' | '.' | ':' | ';' | '!' | '?' | ')') {
            kept.pop();
        }
        if !cut {
            kept.push(c);
        }
    }
    if !any || kept.trim().is_empty() { text.into() } else { kept.trim().to_owned().into() }
}

/// The fonts of the text font saved as `choice` (the Font row's first chips, in order), as
/// this PC has them.
#[cfg(test)]
pub(crate) fn fonts_for(choice: u8) -> FontDefinitions {
    fonts_with(choice, None).0
}

/// `fonts_for`, or with `other` (a text font by name, regular and heavier, see `fonts`) in its
/// place; and how heavy its letters are to be drawn (see `fonts::heft_now`).
pub(crate) fn fonts_with(choice: u8, other: Option<[Option<crate::fonts::Fitted>; 2]>) -> (FontDefinitions, f32) {
    // The regular and heavier files of the text font. JetBrains Mono is the icon
    // font itself, so it needs no file of its own.
    const NERD: &[u8] = JETBRAINS;
    let named = other.is_some();
    MONO_TEXT.store(!named && matches!(choice, 1 | 2), Ordering::Relaxed);
    let dirs = font_dirs(crate::config::home_dir());
    let find = |file: &str| mapped(&dirs, file);
    let (regular, heavier) = match choice {
        1 => ("", ""),
        2 => ("CascadiaCode.ttf", ""),
        // Every Windows from 10 on has it. Like Segoe UI it keeps times and small
        // labels in JetBrains Mono.
        3 => ("bahnschrift.ttf", ""),
        // Segoe UI on Windows; elsewhere the system's own font (`system_fonts`).
        _ => system_font(system_fonts(std::env::consts::OS), |file| find(file).is_some()),
    };
    let own = |file: &str| (!file.is_empty()).then(|| find(file)).flatten();
    let mut heft = 1.0;
    let [regular, heavier] = match other {
        Some(other) => other.map(|f| f.map(|f| (f.data, f.heft))),
        None => [regular, heavier].map(|file| own(file).map(|data| (data, 1.0))),
    };
    let mut fonts = FontDefinitions::default();
    // Each family lists its fonts in order; a character missing from one is taken
    // from the next, which is how icons reach text set in Segoe UI.
    let mut text = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.font_data.insert("nerd".into(), FontData::from_static(NERD).tweak(centred(NERD)).into());
    fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "nerd".into());
    text.insert(0, "nerd".into());
    let mut heavy = text.clone();
    let mut trust = text.clone();
    if let Some((font, own)) = regular {
        heft = own;
        // (The system's own font elsewhere can be any: some have signs where the icons are.)
        let font = if named || cfg!(windows) { font } else { crate::fonts::iconless(font) };
        fonts.font_data.insert("ui".into(), font.into());
        text.insert(0, "ui".into());
        heavy.insert(0, "ui".into());
        if !named && matches!(choice, 1 | 2) {
            // A monospace choice is used for everything, times and labels included.
            fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "ui".into());
        }
    }
    if let Some((font, _)) = heavier {
        let font = if named || cfg!(windows) { font } else { crate::fonts::iconless(font) };
        fonts.font_data.insert("ui-bold".into(), font.into());
        heavy.insert(0, "ui-bold".into());
    }
    for (name, _, font) in fallbacks(find) {
        fonts.font_data.insert(name.clone(), font.into());
        for list in [&mut text, &mut heavy, &mut trust] {
            list.push(name.clone());
        }
        fonts.families.entry(FontFamily::Monospace).or_default().push(name);
    }
    fonts.families.insert(FontFamily::Proportional, text);
    fonts.families.insert(FontFamily::Name("bold".into()), heavy);
    fonts.families.insert(FontFamily::Name(TRUSTED.into()), trust);
    (fonts, heft)
}

/// The font built into noobify, its icons too.
pub(crate) const JETBRAINS: &[u8] = include_bytes!("../assets/JetBrainsMonoNerdFont-Regular.ttf");

/// The family of what asks for trust: only ever the font built into noobify.
pub(crate) const TRUSTED: &str = "trusted";

thread_local! {
    /// The text and heavier families drawn with instead of the window's own.
    static FAMILIES: std::cell::Cell<Option<[&'static str; 2]>> = const { std::cell::Cell::new(None) };
}

/// Draws `add` in the font built into noobify, whatever font is picked: an update, what a crash
/// report sends, a theme from a file. A font's letters are its maker's to draw, and there
/// they decide what is said yes to.
pub(crate) fn trusted<T>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> T) -> T {
    in_font(ui, [TRUSTED; 2], add)
}

/// Draws `add` in `families`: the one for text, and its heavier cut.
pub(crate) fn in_font<T>(ui: &mut egui::Ui, families: [&'static str; 2], add: impl FnOnce(&mut egui::Ui) -> T) -> T {
    struct Back(Option<[&'static str; 2]>);
    impl Drop for Back {
        fn drop(&mut self) {
            FAMILIES.set(self.0);
        }
    }
    let _back = Back(FAMILIES.replace(Some(families)));
    ui.scope(|ui| {
        for font in ui.style_mut().text_styles.values_mut() {
            font.family = FontFamily::Name(families[0].into());
        }
        add(ui)
    })
    .inner
}

/// The font of `trusted` at `size`, for the one line that asks outside it.
pub fn trusted_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name(TRUSTED.into()))
}

fn family(cut: usize) -> Option<FontFamily> {
    FAMILIES.get().map(|f| FontFamily::Name(f[cut].into()))
}

/// The text font at `size`.
pub fn font(size: f32) -> egui::FontId {
    egui::FontId::new(size, family(0).unwrap_or(FontFamily::Proportional))
}

/// The one times and small labels are in, at `size`.
pub fn mono(size: f32) -> egui::FontId {
    egui::FontId::new(size, family(0).unwrap_or(FontFamily::Monospace))
}

pub struct Icons {
    pub prev: &'static str,
    pub next: &'static str,
    pub shuffle: &'static str,
    pub repeat: &'static str,
    pub album: &'static str,
    pub search: &'static str,
    pub queue: &'static str,
    pub volume: &'static str,
    pub back: &'static str,
    /// Folds and opens Your Library, beside its title.
    pub playlist: &'static str,
    /// Shows and hides Your Library altogether, in the top bar.
    pub library: &'static str,
    pub forward: &'static str,
    pub user: &'static str,
    pub volume_off: &'static str,
    pub volume_low: &'static str,
}

/// The icons, as glyphs of the built-in Nerd Font.
pub fn icons() -> &'static Icons {
    const NERD: Icons = Icons {
        prev: "\u{f048}",
        next: "\u{f051}",
        shuffle: "\u{f074}",
        repeat: "\u{f01e}",
        album: "\u{f001}",
        search: "\u{f002}",
        queue: "\u{f03a}",
        volume: "\u{f028}",
        back: "\u{f053}",
        playlist: "\u{f0ca}",
        library: "\u{f0333}",
        forward: "\u{f054}",
        user: "\u{f007}",
        volume_off: "\u{f026}",
        volume_low: "\u{f027}",
    };
    &NERD
}

#[cfg(test)]
#[path = "theme_contrast_tests.rs"]
pub(crate) mod contrast_tests;

#[cfg(test)]
#[path = "theme_colors_tests.rs"]
mod colors_tests;

#[cfg(test)]
#[path = "theme_glass_tests.rs"]
mod glass_tests;

#[cfg(test)]
#[path = "theme_orthogonal_tests.rs"]
mod orthogonal_tests;

#[cfg(test)]
#[path = "theme_follow_tests.rs"]
mod follow_tests;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    thread_local! {
        /// Whether motion is reduced as far as this test goes: the others run beside it.
        pub(crate) static STILL_HERE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    #[test]
    fn capitals_sit_in_the_middle_of_their_line() {
        // Segoe UI (2048 units: ascent 2210, descent 514, capitals 1434): drawn 6% up.
        assert!((cap_offset(2210.0, -514.0, 0.0, 1434.0, 2048.0) + 0.064).abs() < 0.001);
        // JetBrains Mono, which the layout was drawn around, is all but centred already.
        assert!(cap_offset(1020.0, -300.0, 0.0, 730.0, 1000.0).abs() < 0.01);
        // The icon font, built in, is read the same way and barely moves.
        let nerd = centred(include_bytes!("../assets/JetBrainsMonoNerdFont-Regular.ttf"));
        assert!(nerd.y_offset_factor.abs() < 0.02, "{}", nerd.y_offset_factor);
    }

    #[test]
    fn a_collections_first_font_is_centred_like_the_font_alone() {
        // A font with capitals well off the middle: the icon font, its capitals'
        // height (OS/2's sCapHeight, 88 bytes in) rewritten to 300 units.
        const NERD: &[u8] = include_bytes!("../assets/JetBrainsMonoNerdFont-Regular.ttf");
        let be = |d: &[u8], at: usize| u32::from_be_bytes(d[at..at + 4].try_into().unwrap()) as usize;
        let tables = u16::from_be_bytes([NERD[4], NERD[5]]) as usize;
        let mut font = NERD.to_vec();
        let os2 = (0..tables).map(|i| 12 + 16 * i).find(|r| &NERD[*r..*r + 4] == b"OS/2").expect("the font has an OS/2 table");
        let cap = be(NERD, os2 + 8) + 88;
        font[cap..cap + 2].copy_from_slice(&300i16.to_be_bytes());
        let alone = centred(&font).y_offset_factor;
        assert!(alone.abs() > 0.05, "{alone}");
        // The same font as a collection of one (.ttc): a 16 byte heading naming where
        // its font starts, then the font, each table 16 bytes further on.
        let mut collection = Vec::from(*b"ttcf");
        collection.extend([0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 16]);
        collection.extend(&font);
        for record in (0..tables).map(|i| 16 + 12 + 16 * i) {
            let moved = (be(&collection, record + 8) + 16) as u32;
            collection[record + 8..record + 12].copy_from_slice(&moved.to_be_bytes());
        }
        // No single font, so read as one it is refused (and was left where it was).
        assert!(skrifa::FontRef::new(&collection).is_err());
        assert!(skrifa::FontRef::from_index(&collection, 0).is_ok());
        assert_eq!(centred(&collection).y_offset_factor, alone);
        // And what is no font at all still moves nothing.
        assert_eq!(centred(b"not a font").y_offset_factor, 0.0);
    }

    #[test]
    fn ink_on_a_fill_is_whichever_reads_better() {
        for fill in [Color32::BLACK, Color32::from_rgb(29, 185, 84), Color32::from_rgb(88, 101, 242), Color32::from_rgb(200, 30, 60), Color32::from_gray(90), Color32::from_gray(200), Color32::WHITE, Color32::from_rgb(255, 200, 0)] {
            let ink = on_fill(fill);
            let other = if ink == Color32::WHITE { Color32::from_gray(24) } else { Color32::WHITE };
            assert!(contrast(ink, fill) >= contrast(other, fill), "{fill:?}");
        }
        assert_eq!(on_fill(Color32::WHITE), Color32::from_gray(24));
        assert_eq!(on_fill(Color32::BLACK), Color32::WHITE);
        // Spotify's green, where the older luma rules said white: dark reads better (6.9:1 to 2.6:1).
        assert_eq!(on_fill(Color32::from_rgb(29, 185, 84)), Color32::from_gray(24));
    }

    #[test]
    fn fallback_fonts_are_found_on_linux_and_macos_too_and_only_where_they_are() {
        let root = std::env::temp_dir().join(format!("noobify-test-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |dir: &str, file: &str| {
            let at = root.join(dir).join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, b"not a font").unwrap();
        };
        // Nothing on disk, nothing asked for (only Windows' names were known, so a
        // Linux PC always got none: a heart or a Japanese title was an empty box).
        // (Which files there are, as `fallbacks` asks: here by being on disk alone.)
        let there = |dirs: Vec<PathBuf>| -> Vec<(String, &'static str)> { fallbacks(|file| dirs.iter().any(|d| d.join(file).is_file()).then_some(())).into_iter().map(|f| (f.0, f.1)).collect() };
        assert!(there(vec![root.join("linux")]).is_empty());
        // Ubuntu as it comes, with its CJK and symbol fonts added.
        for file in ["truetype/dejavu/DejaVuSans.ttf", "truetype/noto/NotoSansSymbols2-Regular.ttf", "truetype/noto/NotoSansSymbols-Regular.ttf", "opentype/noto/NotoSansCJK-Regular.ttc"] {
            put("linux", file);
        }
        let found: Vec<&str> = there(vec![root.join("empty"), root.join("linux")]).into_iter().map(|f| f.1).collect();
        assert_eq!(found, ["truetype/dejavu/DejaVuSans.ttf", "truetype/noto/NotoSansSymbols2-Regular.ttf", "truetype/noto/NotoSansSymbols-Regular.ttf", "opentype/noto/NotoSansCJK-Regular.ttc"]);
        // macOS.
        for file in ["Helvetica.ttc", "Apple Symbols.ttf", "Hiragino Sans GB.ttc", "PingFang.ttc", "AppleSDGothicNeo.ttc", "Thonburi.ttc", "Kohinoor.ttc"] {
            put("mac", file);
        }
        assert_eq!(there(vec![root.join("mac")]).len(), 7);
        // Windows, as before: its own names, the first of each group.
        for file in ["segoeui.ttf", "seguisym.ttf", "YuGothR.ttc", "msgothic.ttc", "msyh.ttc", "malgun.ttf", "LeelawUI.ttf", "Nirmala.ttc"] {
            put("windows", file);
        }
        let found: Vec<(String, &str)> = there(vec![root.join("windows"), root.join("linux")]);
        assert_eq!(found.iter().map(|f| f.1).collect::<Vec<_>>(), ["segoeui.ttf", "seguisym.ttf", "truetype/noto/NotoSansSymbols-Regular.ttf", "YuGothR.ttc", "msyh.ttc", "malgun.ttf", "LeelawUI.ttf", "Nirmala.ttc"]);
        assert_eq!(found[0].0, "fallback-segoeui.ttf");
        // A file that is there but is no font is passed over, not handed to egui.
        assert!(mapped(&[root.join("linux")], "truetype/dejavu/DejaVuSans.ttf").is_none());
        assert!(mapped(&[root.join("linux")], "truetype/nothing.ttf").is_none());
        // And the next of its group is tried: a damaged DejaVu (the first on disk)
        // does not leave the group without a font when a good Noto Sans is beside it.
        let good = root.join("linux/truetype/noto/NotoSans-Regular.ttf");
        std::fs::write(&good, include_bytes!("../assets/JetBrainsMonoNerdFont-Regular.ttf")).unwrap();
        let dirs = [root.join("linux")];
        let read = fallbacks(|file| mapped(&dirs, file));
        assert_eq!(read.iter().map(|f| f.1).collect::<Vec<_>>(), ["truetype/noto/NotoSans-Regular.ttf"], "the damaged files are passed over, the good one taken");
        assert_eq!(read[0].0, "fallback-truetype/noto/NotoSans-Regular.ttf");
        drop(read);
        let _ = std::fs::remove_dir_all(&root);
        // Every group but the second symbol set has a Windows, a Linux and a macOS
        // name, so none of the three is left without it.
        for (i, files) in FALLBACKS.iter().enumerate().filter(|(i, _)| *i != 2) {
            assert!(files.iter().any(|f| f.contains('/') && !f.starts_with("Supplemental/")), "group {i} has no Linux font");
            assert!(!files[0].contains('/'), "group {i} leads with Windows' own");
        }
        // A real one, where this PC has it: read, and with the heart the built-in
        // fonts lack.
        if let Some(dejavu) = mapped(&font_dirs(crate::config::home_dir()), "truetype/dejavu/DejaVuSans.ttf") {
            use skrifa::MetadataProvider;
            let font = skrifa::FontRef::new(AsRef::<[u8]>::as_ref(&*dejavu.font)).unwrap();
            assert!(font.charmap().map('\u{2661}').is_some());
            let nerd = skrifa::FontRef::new(include_bytes!("../assets/JetBrainsMonoNerdFont-Regular.ttf")).unwrap();
            assert!(nerd.charmap().map('\u{2661}').is_none());
        }
    }

    #[test]
    fn the_system_font_is_the_systems_own_before_the_monospace_one() {
        // Windows: Segoe UI and its semibold, as ever, and nothing else.
        assert_eq!(system_fonts("windows"), [("segoeui.ttf", "seguisb.ttf")]);
        // It is not looked for before it is installed: the one there is, is it.
        assert_eq!(system_font(system_fonts("windows"), |_| panic!("Windows' one font is not asked after")), ("segoeui.ttf", "seguisb.ttf"));
        // macOS: San Francisco (under both names it has had), Helvetica Neue, Arial,
        // in that order. Only "segoeui.ttf" was asked for, so "System" was JetBrains Mono.
        assert_eq!(
            system_fonts("macos"),
            [("SFNS.ttf", ""), ("SFNSText.ttf", ""), ("HelveticaNeue.ttc", ""), ("Supplemental/Arial.ttf", "Supplemental/Arial Bold.ttf"), ("Arial.ttf", "Arial Bold.ttf")]
        );
        // Linux (and anything else): DejaVu Sans, Liberation Sans, Noto Sans, Ubuntu.
        let family = |file: &str| -> &'static str {
            let name = file.rsplit('/').next().unwrap();
            ["DejaVuSans", "LiberationSans", "NotoSans", "Ubuntu"].into_iter().find(|f| name.starts_with(f)).unwrap_or_else(|| panic!("{file} is none of the four"))
        };
        for os in ["linux", "freebsd"] {
            let mut families: Vec<&str> = system_fonts(os).iter().map(|f| family(f.0)).collect();
            families.dedup();
            assert_eq!(families, ["DejaVuSans", "LiberationSans", "NotoSans", "Ubuntu"], "{os}");
            assert_eq!(system_fonts(os)[0], ("truetype/dejavu/DejaVuSans.ttf", "truetype/dejavu/DejaVuSans-Bold.ttf"));
        }
        for os in ["macos", "linux"] {
            for (regular, heavier) in system_fonts(os) {
                // None is a monospace face or Windows' own, and a heavier cut is of
                // the same font, from the same folder.
                assert!(!regular.contains("Mono") && !regular.starts_with("segoe"), "{regular}");
                assert!(heavier.is_empty() || std::path::Path::new(heavier).parent() == std::path::Path::new(regular).parent(), "{heavier}");
                // Linux's are under a folder of /usr/share/fonts; macOS's are not
                // (but for the ones in Supplemental).
                assert_eq!(regular.contains('/') && !regular.starts_with("Supplemental/"), os == "linux", "{regular}");
            }
        }
        // The first that is there is taken, with its own heavier cut.
        let pick = |os: &str, there: &[&str]| system_font(system_fonts(os), |file| there.contains(&file));
        assert_eq!(pick("macos", &["Arial.ttf", "HelveticaNeue.ttc", "SFNS.ttf"]), ("SFNS.ttf", ""));
        assert_eq!(pick("macos", &["Arial.ttf", "HelveticaNeue.ttc"]), ("HelveticaNeue.ttc", ""));
        assert_eq!(pick("macos", &["Supplemental/Arial.ttf"]), ("Supplemental/Arial.ttf", "Supplemental/Arial Bold.ttf"));
        assert_eq!(pick("linux", &["truetype/ubuntu/Ubuntu-R.ttf", "truetype/noto/NotoSans-Regular.ttf"]), ("truetype/noto/NotoSans-Regular.ttf", "truetype/noto/NotoSans-Bold.ttf"));
        assert_eq!(pick("linux", &["truetype/liberation/LiberationSans-Regular.ttf", "truetype/dejavu/DejaVuSans.ttf"]).0, "truetype/dejavu/DejaVuSans.ttf");
        // A heavier cut alone on disk picks nothing.
        assert_eq!(pick("linux", &["truetype/ubuntu/Ubuntu-B.ttf"]).0, "truetype/dejavu/DejaVuSans.ttf");
        // None there: the first is named, is not found, and JetBrains Mono it is.
        assert_eq!(pick("macos", &[]), ("SFNS.ttf", ""));
        assert_eq!(system_font(&[], |_| true), ("", ""));
    }

    #[test]
    fn saved_theme_numbers_keep_their_theme() {
        // One whose number moved would change everyone's theme.
        let saved: Vec<_> = THEMES.iter().map(|t| (t.n, t.name)).collect();
        assert_eq!(saved, [(0, "Desktop"), (1, "Dark"), (2, "Midnight"), (3, "Light"), (4, "Ember"), (6, "Clear"), (7, "Dusk"), (8, "Sakura"), (9, "Moss"), (10, "Nord"), (11, "Abyss")]);
        assert_eq!((numbered(RETIRED).map(|t| t.name), theme(RETIRED).name, theme(200).name), (None, "Dark", "Dark"));
        assert_eq!(theme(6).name, "Clear");
    }

    #[test]
    fn the_moods_are_whole_palettes_of_their_own_with_a_glow() {
        let hue_apart = |a: Color32, b: Color32| {
            let d = (to_hsl(a).0 - to_hsl(b).0).rem_euclid(360.0);
            d.min(360.0 - d)
        };
        let tokens = |p: &Palette| [p.bg, p.base, p.tile, p.lit_tile, p.border, p.hover, p.text, p.dim, p.accent, p.accent2];
        let moods: Vec<&Theme> = THEMES[6..].iter().collect();
        assert_eq!(moods.len(), 5);
        for t in &moods {
            let p = t.palette.unwrap_or_else(|| panic!("{} has no colours of its own", t.name));
            // A glow of its two accents behind the tiles, as Ember has.
            assert_eq!(t.ground, Ground::Gradient, "{}", t.name);
            assert_ne!(glow(p).img.pixels.first(), glow(p).img.pixels.last(), "{}", t.name);
            // No token is Dark's or Ember's: not either with another accent.
            for other in [DARK, EMBER] {
                for (mine, theirs) in tokens(&p).into_iter().zip(tokens(&other)) {
                    assert_ne!(mine, theirs, "{}", t.name);
                }
            }
            // Tinted all the way down: its ground, tiles, edges and quiet words have a
            // hue (Dark's are greys), and two accents well apart.
            for (name, c) in [("bg", p.bg), ("tile", Color32::from_rgb(p.tile.r(), p.tile.g(), p.tile.b())), ("border", p.border), ("hover", p.hover), ("dim", p.dim)] {
                assert!(to_hsl(c).1 >= 0.08, "{}: {name} {c:?} is a grey", t.name);
            }
            assert!(hue_apart(p.accent, p.accent2) >= 25.0, "{}", t.name);
            // Dark, see-through tiles, and the ground laid in order under them.
            assert!(!p.light() && !p.black() && p.tile.a() < 255, "{}", t.name);
            assert!(luminance(p.bg) < luminance(p.hover) && luminance(p.hover) < luminance(p.border), "{}", t.name);
            assert!(luminance(p.border) < luminance(p.dim) && luminance(p.dim) < luminance(p.text), "{}", t.name);
            // Its words read on its tiles over the brightest of its glow as they are
            // (the tile is not made more solid for them), and on a pointed-at row.
            let (dark, bright) = extremes(&glow(p).img).unwrap();
            assert_eq!(p.floor_tile(&[dark, bright]), p.tile, "{}", t.name);
            for on in p.surfaces(bright) {
                for (name, c) in [("text", p.text), ("dim", p.dim), ("accent", p.accent)] {
                    assert!(contrast(c, on) >= TEXT_CONTRAST, "{}: {name} on {on:?} is {:.2}:1", t.name, contrast(c, on));
                }
            }
            assert_eq!(p.on_accent(), p.bg, "{}", t.name);
        }
        // Each its own: no two share a colour.
        for (i, a) in moods.iter().enumerate() {
            for b in &moods[i + 1..] {
                for (x, y) in tokens(&a.palette.unwrap()).into_iter().zip(tokens(&b.palette.unwrap())) {
                    assert_ne!(x, y, "{} and {}", a.name, b.name);
                }
            }
        }
    }

    #[test]
    fn the_pickers_list_every_theme_once_and_ctrl_t_visits_them_all() {
        assert_eq!(LISTED.map(|t| theme(t).name), ["Clear", "Midnight", "Dark", "Light", "Sakura", "Ember", "Abyss"]);
        // The ones no longer listed are there still, said as something listed.
        for t in &THEMES {
            assert!(LISTED.contains(&now(t.n).theme), "{}", t.name);
            assert_eq!(now(t.n).theme == t.n, LISTED.contains(&t.n), "{}", t.name);
        }
        let mut seen = vec![LISTED[0]];
        while seen.len() <= LISTED.len() {
            seen.push(next(*seen.last().unwrap()));
        }
        assert_eq!(seen[..LISTED.len()], LISTED);
        assert_eq!(*seen.last().unwrap(), LISTED[0]);
    }

    #[test]
    fn only_a_theme_to_be_seen_through_has_a_see_through_base() {
        for t in &THEMES {
            let Some(p) = t.palette else { continue };
            assert_eq!(p.base.a() < 255, t.ground == Ground::Glass, "{}", t.name);
            if t.ground != Ground::Glass {
                assert_eq!(p.base, p.bg, "{}", t.name);
            }
            assert_eq!(p.bg.a(), 255, "{}: popups are filled with it", t.name);
        }
        assert_eq!(Palette::neutral().base, Palette::neutral().bg);
    }

    #[test]
    fn only_midnight_lets_the_visualiser_through_its_tiles_differently() {
        for t in &THEMES {
            let Some(p) = t.palette else { continue };
            if t.name == "Midnight" {
                // Still black, only see-through, and the words over it stay clear.
                assert_eq!(p.lit_tile.to_array()[..3], [0, 0, 0]);
                assert!(p.lit_tile.a() > 160 && p.lit_tile.a() < 255);
            } else {
                assert_eq!(p.lit_tile, p.tile, "{}", t.name);
            }
        }
        let n = Palette::neutral();
        assert_eq!(n.lit_tile, n.tile);
        // Off, a tile is exactly the theme's; fully in, the lit one, the same colour
        // and as solid as its words need.
        lit_tiles(0.0);
        assert_eq!(tile_fill(&MIDNIGHT), MIDNIGHT.tile);
        assert_eq!(tile_fill(&DARK), DARK.tile);
        lit_tiles(1.0);
        for p in [MIDNIGHT, DARK, LIGHT] {
            let lit = tile_fill(&p);
            assert_eq!(lit, lit_tile_now(&p));
            assert!(lit.a() >= p.lit_tile.a());
        }
        lit_tiles(0.0);
    }

    /// What the visualisers can be drawn on in each theme: its background, its tiles
    /// (lit or not) over it, its glow's average; for the themes that take their
    /// colours from a picture, the neutral palette's and a spread of picture averages,
    /// greys and colours, dark to light.
    fn grounds() -> Vec<(String, Color32)> {
        let mut out = Vec::new();
        for t in &THEMES {
            let p = t.palette.unwrap_or_else(Palette::neutral);
            out.push((format!("{} bg", t.name), p.bg));
            out.push((format!("{} tile", t.name), over(p.tile, p.bg)));
            out.push((format!("{} lit tile", t.name), over(p.lit_tile, p.bg)));
            if t.ground == Ground::Gradient {
                out.push((format!("{} glow", t.name), average(&glow(p).img).unwrap()));
            }
        }
        for v in (0..=255).step_by(15) {
            out.push((format!("grey {v}"), Color32::from_gray(v as u8)));
        }
        for h in (0..360).step_by(30) {
            for l in [0.2, 0.45, 0.7] {
                out.push((format!("picture {h}/{l}"), rgb(hsl(h as f32, 0.6, l))));
            }
        }
        out
    }

    /// Song colours at their worst: the theme's own colours (a cover that matches the
    /// accent), black, white, greys, and every hue from deep to pale, the ground's
    /// own colour among them.
    fn worst_colours(ground: Color32) -> Vec<Color32> {
        let mut out = vec![ground, Color32::BLACK, Color32::WHITE, Color32::from_gray(119), Color32::from_gray(60), Color32::from_gray(200)];
        for t in &THEMES {
            let p = t.palette.unwrap_or_else(Palette::neutral);
            out.extend([p.bg, p.accent, p.accent2, p.text, p.dim]);
        }
        for h in (0..360).step_by(20) {
            for (s, l) in [(1.0, 0.5), (0.7, 0.15), (0.7, 0.3), (0.6, 0.7), (0.5, 0.88), (0.25, 0.5)] {
                out.push(rgb(hsl(h as f32, s, l)));
            }
        }
        out
    }

    #[test]
    fn the_visualiser_reads_on_every_ground_of_every_theme() {
        for (name, ground) in grounds() {
            let ink = VizInk::on(ground);
            let least = if ink.ink() { INK_CONTRAST } else { VIZ_CONTRAST };
            for c in worst_colours(ground) {
                let drawn = ink.color(c);
                let edge = ink.edge(drawn);
                // It reads on its own, or the edge it gets does.
                if contrast(drawn, ground) < least - 0.01 {
                    let edge = edge.unwrap_or_else(|| panic!("{name}: {c:?} became {drawn:?} at {:.2}:1 with no edge", contrast(drawn, ground)));
                    assert!(contrast(edge, ground) >= EDGE_CONTRAST - 0.02, "{name}: edge {edge:?} for {c:?} at {:.2}:1", contrast(edge, ground));
                }
                if let Some(edge) = edge {
                    assert!(contrast(edge, ground) >= EDGE_CONTRAST - 0.02, "{name}: edge {edge:?} for {c:?}");
                }
            }
        }
    }

    #[test]
    fn the_visualiser_keeps_its_colours_hue() {
        let hue_apart = |a: f32, b: f32| {
            let d = (a - b).rem_euclid(360.0);
            d.min(360.0 - d)
        };
        for (name, ground) in grounds() {
            let ink = VizInk::on(ground);
            for h in (0..360).step_by(20) {
                let c = rgb(hsl(h as f32, 0.8, 0.5));
                let (got, s, _) = to_hsl(ink.color(c));
                assert!(s > 0.3, "{name}: hue {h} lost its colour");
                assert!(hue_apart(got, h as f32) < 15.0, "{name}: hue {h} became {got}");
            }
        }
    }

    #[test]
    fn colours_that_read_already_are_left_as_they_are() {
        for p in [DARK, EMBER, MIDNIGHT] {
            let ink = VizInk::on(p.bg);
            assert!(!ink.ink());
            for c in [p.accent, p.accent2] {
                assert_eq!(ink.color(c), c);
                assert_eq!(ink.edge(c), None, "{c:?}");
            }
            assert_eq!(ink.alpha(0.3), 0.3);
            assert_eq!(ink.glint(), Color32::WHITE);
        }
    }

    #[test]
    fn on_light_the_visualiser_is_ink_not_a_faint_glow() {
        // Light's accents on its paper and its glow: deeper than they are, more solid
        // than asked, and its highlights go dark rather than to white.
        let paper = average(&glow(LIGHT).img).unwrap();
        for ground in [LIGHT.bg, paper, over(LIGHT.tile, LIGHT.bg)] {
            let ink = VizInk::on(ground);
            assert!(ink.ink());
            for c in [LIGHT.accent, LIGHT.accent2, mix_for_test(LIGHT.accent, LIGHT.accent2)] {
                let drawn = ink.color(c);
                assert!(luminance(drawn) < luminance(c), "{c:?} became {drawn:?}");
                // The same hue, not tipped towards its strongest channel (the rust
                // towards a crimson that reads pink drawn faint on the paper).
                assert!((to_hsl(drawn).0 - to_hsl(c).0).abs() < 2.0, "{c:?} became {drawn:?}");
                assert!(contrast(drawn, ground) >= INK_CONTRAST - 0.01);
                assert_eq!(ink.edge(drawn), None);
            }
            assert!(ink.alpha(0.3) > 0.45 && ink.alpha(1.0) == 1.0 && ink.alpha(0.0) == 0.0);
            assert!(luminance(ink.glint()) < 0.05);
        }
    }

    fn mix_for_test(a: Color32, b: Color32) -> Color32 {
        a.lerp_to_gamma(b, 0.5)
    }

    #[test]
    fn only_a_colour_too_close_to_its_ground_gets_an_edge() {
        // An olive yellow as light as mid grey can't be made dark enough to stand off
        // it and stay yellow.
        let ink = VizInk::on(Color32::from_gray(119));
        let yellow = ink.color(rgb(hsl(60.0, 1.0, 0.3)));
        assert!(ink.edge(yellow).is_some(), "{yellow:?} at {:.2}:1", contrast(yellow, ink.ground));
        // Blue can.
        let blue = ink.color(rgb(hsl(230.0, 1.0, 0.5)));
        assert_eq!(ink.edge(blue), None);
    }

    /// Each theme as its tiles are lit behind the pages: its palette, what can be
    /// behind its tiles, and its lit tile over those (as `lit_tile_now` works it out).
    /// For the themes whose ground can be anything, every ground (see `any_grounds`)
    /// and, for Desktop, palettes picked up from a spread of wallpapers.
    fn lit_themes() -> Vec<(String, Palette, Vec<Color32>, Color32)> {
        let mut out = Vec::new();
        for t in &THEMES {
            let any = matches!(t.ground, Ground::Wallpaper | Ground::Glass);
            let mut palettes = vec![(t.name.to_string(), t.palette.unwrap_or_else(Palette::neutral), None)];
            match t.ground {
                Ground::Gradient => palettes[0].2 = Some(average(&glow(palettes[0].1).img).unwrap()),
                Ground::Wallpaper => {
                    for h in (0..360).step_by(60) {
                        for tint in [0.1, 0.45] {
                            palettes.push((format!("{} {h}/{tint}", t.name), Palette::build((h as f32, tint), ((h + 150) as f32, 0.8), ((h + 200) as f32, 0.6)), None));
                        }
                    }
                }
                Ground::Colour | Ground::Glass | Ground::Media => {}
            }
            for (name, p, picture) in palettes {
                let mut grounds = vec![picture.unwrap_or(if p.base.a() == 255 { p.base } else { p.bg })];
                if any {
                    grounds.extend(any_grounds(&p));
                }
                let tile = p.wide_tile(&grounds, WIDE_STRENGTH);
                out.push((name, p, grounds, tile));
            }
        }
        out
    }

    #[test]
    fn every_themes_words_stay_clear_over_the_visualiser_across_the_app() {
        // Every colour a look can draw (any song's, the theme's own, their highlights
        // and edges), as a solid mark at the full strength it is drawn behind the
        // pages, under a lit tile: the words on it keep 10:1 and the quiet words
        // 4.5:1, or where the theme's own tile keeps less, all it does.
        for (name, p, grounds, tile) in lit_themes() {
            for ground in grounds {
                let alone = over(p.tile, ground);
                let (words, quiet) = (contrast(p.text, alone).min(WIDE_WORDS), contrast(p.dim, alone).min(WIDE_QUIET));
                let ink = VizInk::on(over(tile, ground));
                let mut drawn = vec![ink.glint(), Color32::WHITE, Color32::BLACK];
                for c in worst_colours(ground) {
                    let c = ink.color(c);
                    drawn.extend([c, ink.toward_glint(c, 0.55), ink.toward_glint(c, 1.0)]);
                    drawn.extend(ink.edge(c));
                }
                for c in drawn {
                    let under = over(tile, over(c.gamma_multiply(WIDE_STRENGTH), ground));
                    assert!(contrast(p.text, under) >= words - 0.01, "{name} on {ground:?}: words {:.2}:1 over {c:?}", contrast(p.text, under));
                    assert!(contrast(p.dim, under) >= quiet - 0.01, "{name} on {ground:?}: quiet words {:.2}:1 over {c:?}", contrast(p.dim, under));
                }
            }
        }
    }

    #[test]
    fn lit_tiles_are_the_same_tiles_only_as_solid_as_their_words_need() {
        for (name, p, grounds, tile) in lit_themes() {
            eprintln!("{name}: tile {} of 255, lit {}", p.tile.a(), tile.a());
            // The same colour, only less see-through, and never more see-through than
            // the theme's lit tile (Midnight's lets the look through its black).
            let [r, g, b, _] = tile.to_srgba_unmultiplied();
            let [lr, lg, lb, _] = p.lit_tile.to_srgba_unmultiplied();
            assert!([r.abs_diff(lr), g.abs_diff(lg), b.abs_diff(lb)].iter().all(|d| *d <= 2), "{name}: {tile:?}");
            assert!(tile.a() >= p.lit_tile.a(), "{name}");
            // One step less solid and some word would read less well than it must.
            if tile.a() > p.lit_tile.a() {
                let less = Color32::from_rgba_unmultiplied(r, g, b, tile.a() - 1);
                assert!(grounds.iter().any(|&gr| !p.reads_over(less, gr, WIDE_STRENGTH)), "{name}: {} would do", tile.a() - 1);
            }
        }
        // Light's nearly solid paper tiles need no more; Midnight's lit black still
        // lets the look through.
        let light = lit_themes().into_iter().find(|t| t.0 == "Light").unwrap();
        assert_eq!(light.3, LIGHT.lit_tile);
        let midnight = lit_themes().into_iter().find(|t| t.0 == "Midnight").unwrap();
        assert!(midnight.3.a() < 255);
    }

    #[test]
    fn theater_lyrics_stay_clear_over_everything_behind_them() {
        // In Theater the lyrics lie on Now Playing's lit tile, over the visualiser at
        // the strength it has behind the pages, the glow from the bottom, the song's
        // cover laid faintly over the backdrop, and the backdrop; their wash goes
        // between. Every colour they are drawn in (the line being sung, its words not
        // sung yet, each line away down to the faintest) keeps 4.5:1 there in every
        // theme, with the wash no stronger than `WASH_MOST`.
        //
        // At their worst, not as they are: the visualiser as a solid mark of any colour
        // a look draws (as the pages' tests have it), the cover as one flat colour over
        // the whole window (black, white, mid grey, or the ground's own: a real cover
        // is a picture, any part of it any of these), and the glow at its strongest
        // all the way up (it only reaches the lower part of the window). A line cut
        // off by the column's edge fades on purpose as it leaves: not counted.
        let mut weakest = (String::new(), f32::MAX);
        for (name, p, grounds, tile) in lit_themes() {
            let cover = crate::views::cover_strength(&p);
            let inks = crate::views::theater_lyric_inks(&p);
            let wash = p.lyric_wash(&grounds, cover, WIDE_STRENGTH, tile, &inks);
            assert!(wash.a() as f32 <= WASH_MOST * 255.0 + 0.5, "{name}: wash {}", wash.a());
            // (The themes whose ground can be anything: a spread of those grounds.)
            let step = if grounds.len() > 4 { 5 } else { 1 };
            let mut least = f32::MAX;
            for &ground in grounds.iter().step_by(step) {
                let ground = Color32::from_rgb(ground.r(), ground.g(), ground.b());
                let mut covers = vec![ground];
                if cover > 0.0 {
                    covers = [ground, Color32::BLACK, Color32::WHITE, Color32::from_gray(119)].iter().map(|&c| over(c.gamma_multiply(cover), ground)).collect();
                }
                for covered in covers {
                    for glowing in [covered, over(Color32::WHITE.gamma_multiply(AMBIENT_GLOW_MOST), covered), over(Color32::BLACK.gamma_multiply(AMBIENT_GLOW_MOST), covered)] {
                        let ink = VizInk::on(over(tile, glowing));
                        let mut drawn = vec![ink.glint(), Color32::WHITE, Color32::BLACK];
                        for c in worst_colours(glowing) {
                            let c = ink.color(c);
                            drawn.extend([c, ink.toward_glint(c, 0.55), ink.toward_glint(c, 1.0)]);
                        }
                        for c in drawn.into_iter().map(Some).chain([None]) {
                            let behind = c.map_or(glowing, |c| over(c.gamma_multiply(WIDE_STRENGTH), glowing));
                            let under = over(wash, over(tile, behind));
                            for &line in &inks {
                                let k = contrast(over(line, under), under);
                                least = least.min(k);
                                assert!(k >= 4.5, "{name} on {ground:?} over {c:?}: {line:?} at {k:.2}:1 (wash {})", wash.a());
                            }
                        }
                    }
                }
            }
            eprintln!("{name}: wash {} of 255, Theater lyrics at least {least:.2}:1", wash.a());
            if least < weakest.1 {
                weakest = (name, least);
            }
        }
        eprintln!("weakest: {} at {:.2}:1", weakest.0, weakest.1);
    }

    #[test]
    fn theater_lyrics_cover_every_line_drawn() {
        // The colours the test above checks are every one Theater draws: the sung line,
        // its unsung words, and each line further away, down to the least, which is
        // the unsung words' strength in Theater (no line fainter than that).
        let p = MIDNIGHT;
        let inks = crate::views::theater_lyric_inks(&p);
        assert_eq!(inks[0], p.accent);
        assert_eq!(inks[1], crate::views::lyric_unsung(&p, crate::views::THEATER_LYRIC_LEAST));
        for away in 1..40 {
            let drawn = crate::views::lyric_ink(&p, false, away as f32, crate::views::THEATER_LYRIC_LEAST);
            assert!(inks.contains(&drawn), "{away}");
        }
        assert_eq!(crate::views::lyric_unsung(&p, crate::views::THEATER_LYRIC_LEAST), p.text.gamma_multiply(crate::views::THEATER_LYRIC_LEAST));
        // Elsewhere the unsung words are as they were.
        assert_eq!(crate::views::lyric_unsung(&p, crate::views::LYRIC_LEAST), p.text.gamma_multiply(0.62));
        // Away from Theater, as faint as they always were.
        assert_eq!(crate::views::lyric_ink(&p, false, 30.0, crate::views::LYRIC_LEAST), p.text.gamma_multiply(0.38));
    }

    #[test]
    fn the_lit_tiles_are_as_they_were() {
        // Theater's lyrics get their own wash; the tiles everywhere are as they were:
        // Midnight's lit tile 213 of 255 over its black, as before Theater lit them.
        let midnight = lit_themes().into_iter().find(|t| t.0 == "Midnight").unwrap();
        assert_eq!(midnight.3.a(), 213);
    }

    #[test]
    fn midnight_words_stay_clear_over_the_songs_colours_too() {
        // A white cover's colours at full strength behind Midnight's lit tiles would
        // wash out its quiet words; its lit tile is just more solid, and they keep 4.5:1.
        let p = MIDNIGHT;
        assert!(contrast(p.dim, over(p.lit_tile, over(Color32::WHITE.gamma_multiply(WIDE_STRENGTH), p.bg))) < WIDE_QUIET);
        let tile = p.wide_tile(&[p.bg], WIDE_STRENGTH);
        for c in worst_colours(p.bg) {
            let under = over(tile, over(c.gamma_multiply(WIDE_STRENGTH), p.bg));
            assert!(contrast(p.dim, under) >= 4.5, "{c:?}: {:.2}:1", contrast(p.dim, under));
            assert!(contrast(p.text, under) >= 10.0);
        }
    }

    #[test]
    fn behind_the_pages_the_visualiser_is_drawn_at_full_strength_in_every_theme() {
        // 0.65 everywhere, weaker than Now Playing's own (drawn whole), so opening Now
        // Playing it grows into it; with the toggle off the tiles are the theme's own.
        assert_eq!(WIDE_STRENGTH, 0.65);
        lit_tiles(0.0);
        for (name, p, _, _) in lit_themes() {
            assert_eq!(tile_fill(&p), p.tile, "{name}");
        }
    }

    #[test]
    fn the_ground_is_what_is_painted_under_the_visualiser() {
        let img = ColorImage::from_rgb([2, 1], &[0, 0, 0, 255, 255, 255]);
        // Averaged as light: half white is far lighter than grey 128.
        assert_eq!(average(&img), Some(Color32::from_gray(188)));
        let half = over(Color32::BLACK.gamma_multiply(0.5), Color32::WHITE);
        assert!((127..=128).contains(&half.r()) && half.r() == half.g() && half.g() == half.b(), "{half:?}");
    }

    #[test]
    fn every_theme_has_its_colours_or_a_picture_to_take_them_from() {
        for t in &THEMES {
            let picture = t.ground == Ground::Wallpaper;
            assert_eq!(t.palette.is_none(), picture, "{}", t.name);
            // (Clear's ring is the frost, not the solid colour of its popups.)
            if let Some(p) = t.palette.filter(|_| t.ground != Ground::Glass) {
                assert_eq!(t.swatch, [p.bg, p.accent, p.accent2], "{}", t.name);
            }
        }
    }
}
