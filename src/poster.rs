//! A card as a picture: the Stats Card and the Party Recap, drawn off the screen at twice
//! their size into a PNG 1280 pixels wide, to copy (the system's own clipboard, as an
//! image, on Windows, macOS and Linux alike) or to save as a file. Nothing of it is drawn
//! on the window, and nothing of it leaves this PC but as the listener pastes or sends it.
//!
//! The card is laid out as the window would lay it out, but at twice the pixels to a
//! point: its text is shaped and its glyphs drawn at that size, not stretched, so it is
//! as crisp as the window's own on a screen of twice the density. Its covers are asked
//! for at that size too, and the picture waits (a few seconds at most) for them to come.
//! Around it, a frame of its own colours, so a picture shown on Discord (which shrinks a
//! tall one, and shows a see-through one on its own background) keeps its edges.
//!
//! Also here: what keeps words readable over a card's cover art (WCAG's contrast, 4.5:1
//! at least, see `clamp_backdrop`), figures whose digits line up (`figure`), and the
//! small noobify.xyz at a card's foot (`footer_mark`).

use crate::theme::pal;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Ui, pos2, vec2};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How wide the picture is, in pixels, and how many pixels it has to a point: the card is
/// laid out `WIDTH` points wide, its frame and all.
pub const WIDTH_PX: u32 = 1280;
pub const SCALE: f32 = 2.0;
pub const WIDTH: f32 = WIDTH_PX as f32 / SCALE;
/// The frame around the card, in points.
pub const FRAME: f32 = 20.0;
/// How wide the card itself is, inside its frame.
pub const CARD: f32 = WIDTH - 2.0 * FRAME;

/// The least contrast between words and what is behind them (WCAG 2's AA, for text of
/// a normal size), as the window keeps it too.
pub const MIN_CONTRAST: f32 = crate::theme::TEXT_CONTRAST;

// ---- Contrast ----
// (WCAG's luminance and contrast are the theme's own, as everything else drawn reckons
// them; `readable` is the theme's `reads_on`.)

use crate::theme::contrast;
#[cfg(test)]
use crate::theme::luminance;

/// `ink`, as little changed as it takes to read on `bg` at `min` contrast: its hue kept and
/// its lightness moved towards black or white (whichever stands out more there), all the
/// way if need be (see `theme::reads_on`).
pub fn readable(ink: Color32, bg: Color32, min: f32) -> Color32 {
    crate::theme::reads_on(ink, bg.to_opaque(), min)
}

/// A pixel of cover art behind words in `inks`, drawn towards `base` (the card's own
/// background) as little as it takes for each of them to read on it at `min` contrast,
/// or as well as it reads on `base` itself where that is less. Bright art on a dark
/// card is darkened, dark art on a light one lightened; art that already reads is left
/// as it is.
/// (The wash reckons its inks' wants once for all its pixels, see `held_to`.)
#[cfg(test)]
pub fn clamp_backdrop(px: Color32, base: Color32, inks: &[Color32], min: f32) -> Color32 {
    held_to(px, base.to_opaque(), &wants(base, inks, min))
}

/// Each ink, and the contrast it is held to over a card on `base` (see `clamp_backdrop`).
fn wants(base: Color32, inks: &[Color32], min: f32) -> Vec<(Color32, f32)> {
    inks.iter().map(|ink| (ink.to_opaque(), min.min(contrast(ink.to_opaque(), base.to_opaque())))).collect()
}

/// `clamp_backdrop`, its inks' wants reckoned once (`wants`) for all a picture's pixels.
fn held_to(px: Color32, base: Color32, wants: &[(Color32, f32)]) -> Color32 {
    let reads = |c: Color32| wants.iter().all(|(ink, want)| contrast(*ink, c) >= *want);
    (0..=20).map(|k| px.to_opaque().lerp_to_gamma(base, k as f32 / 20.0)).find(|c| reads(*c)).unwrap_or(base)
}

// ---- The ambient wash ----

/// Up to four covers side by side, blurred into one wash of their colours and pulled
/// towards `bg`, then held where words in `inks` read on every pixel of it (see
/// `clamp_backdrop`); `None` when none can be read.
pub fn ambient(covers: &[String], bg: Color32, light: bool, inks: &[Color32]) -> Option<egui::ColorImage> {
    const SIDE: u32 = 96;
    let pics: Vec<image::RgbImage> = covers
        .iter()
        .filter_map(|url| {
            let bytes = crate::art::picture(url).ok()?;
            let img = crate::decode::cover(&bytes).ok()?.to_rgb8();
            Some(image::imageops::resize(&img, SIDE, SIDE, image::imageops::FilterType::Triangle))
        })
        .take(4)
        .collect();
    if pics.is_empty() {
        return None;
    }
    let mut strip = image::RgbImage::new(SIDE * 4, SIDE);
    for i in 0..4 {
        image::imageops::replace(&mut strip, &pics[i % pics.len()], (i as u32 * SIDE) as i64, 0);
    }
    Some(wash_of(&image::imageops::blur(&strip, 14.0), bg, light, inks))
}

/// A blurred strip of covers as a wash: pulled towards `bg`, and held readable.
fn wash_of(blurred: &image::RgbImage, bg: Color32, light: bool, inks: &[Color32]) -> egui::ColorImage {
    let keep = if light { 0.42 } else { 0.55 };
    let base = bg.to_array();
    let wants = wants(bg, inks, MIN_CONTRAST);
    let mut pixels = blurred.as_raw().clone();
    for px in pixels.chunks_exact_mut(3) {
        let mix = |k: usize| (px[k] as f32 * keep + base[k] as f32 * (1.0 - keep)) as u8;
        let held = held_to(Color32::from_rgb(mix(0), mix(1), mix(2)), bg.to_opaque(), &wants);
        px.copy_from_slice(&[held.r(), held.g(), held.b()]);
    }
    egui::ColorImage::from_rgb([blurred.width() as usize, blurred.height() as usize], &pixels)
}

/// The inks words over a card's wash are drawn in: the theme's text and its quieter text,
/// each made to read on the card's background.
pub fn inks() -> [Color32; 2] {
    let p = pal();
    let bg = p.bg.to_opaque();
    [readable(p.text, bg, MIN_CONTRAST), readable(p.dim, bg, MIN_CONTRAST)]
}

/// The accent as a card draws it over its wash (a span's tag, a figure's icon): made to
/// read on the card's background.
pub fn accent_ink() -> Color32 {
    accent_ink_of(&pal())
}

fn accent_ink_of(p: &crate::theme::Palette) -> Color32 {
    readable(p.accent, p.bg.to_opaque(), MIN_CONTRAST)
}

/// What a card's wash is held readable for on the theme `p` (see `ambient`): its inks,
/// and its accent, which is drawn over it too (at 4.17:1 under a bright cover, short of
/// 4.5, when the wash was held for the inks alone).
fn wash_inks_of(p: &crate::theme::Palette) -> [Color32; 3] {
    let bg = p.bg.to_opaque();
    [readable(p.text, bg, MIN_CONTRAST), readable(p.dim, bg, MIN_CONTRAST), accent_ink_of(p)]
}

/// A wash made off the UI thread for `key` (a card's own, with the theme's background),
/// of `covers`: `None` until made, and for a card with no covers to read. While it is
/// being made, a picture of its card waits for it (see `wait`).
pub fn ambient_texture(ctx: &egui::Context, key: u64, covers: impl FnOnce() -> Vec<String>) -> Option<egui::TextureHandle> {
    enum State {
        Making,
        Made(Option<egui::ColorImage>),
        Shown(Option<egui::TextureHandle>),
    }
    static MADE: Mutex<Vec<((u64, [u8; 4]), State)>> = Mutex::new(Vec::new());
    let p = pal();
    let key = (key, p.bg.to_array());
    let mut made = MADE.lock().unwrap();
    let Some(at) = made.iter().position(|(k, _)| *k == key) else {
        made.truncate(11);
        made.insert(0, (key, State::Making));
        let covers = covers();
        let (ctx, inks) = (ctx.clone(), wash_inks_of(&p));
        crate::pool::spawn(move || {
            let image = ambient(&covers, p.bg.to_opaque(), p.light(), &inks);
            if let Some((_, s)) = MADE.lock().unwrap().iter_mut().find(|(k, _)| *k == key) {
                *s = State::Made(image);
            }
            ctx.request_repaint();
        });
        wait();
        return None;
    };
    let state = &mut made[at].1;
    if let State::Made(image) = state {
        let texture = image.take().map(|i| ctx.load_texture(format!("card-wash-{}", key.0), i, egui::TextureOptions::LINEAR));
        *state = State::Shown(texture);
    }
    match state {
        State::Shown(t) => t.clone(),
        _ => {
            wait();
            None
        }
    }
}

// ---- Figures and the foot ----

/// `text` in one line with its digits on equal widths (tabular figures, which the
/// fonts don't have of their own), so a row of figures lines up and a figure changing
/// doesn't shift what is beside it. Laid at `at` by `align`; where it was drawn.
pub fn figure(ui: &Ui, at: egui::Pos2, align: Align2, text: &str, font: FontId, color: Color32) -> Rect {
    figure_in(ui, at, align, text, font, color, f32::INFINITY)
}

/// `figure`, no wider than `most`: its font made smaller as far as it takes (a count
/// of six figures ran out of its tile), down to two fifths of its size at least.
pub fn figure_in(ui: &Ui, at: egui::Pos2, align: Align2, text: &str, font: FontId, color: Color32, most: f32) -> Rect {
    let painter = ui.painter();
    let parts_at = |font: &FontId| {
        let width_of = |s: String| painter.layout_no_wrap(s, font.clone(), color).size();
        let cell = ('0'..='9').map(|d| width_of(d.to_string()).x).fold(0.0, f32::max);
        let parts: Vec<(char, f32)> = text.chars().map(|c| (c, if c.is_ascii_digit() { cell } else { width_of(c.to_string()).x })).collect();
        parts
    };
    let mut font = font;
    let least = font.size * 0.4;
    let mut parts = parts_at(&font);
    for _ in 0..8 {
        let width: f32 = parts.iter().map(|(_, w)| w).sum();
        if width <= most || font.size <= least {
            break;
        }
        font.size = (font.size * most / width).floor().max(least);
        parts = parts_at(&font);
    }
    let width_of = |s: String| painter.layout_no_wrap(s, font.clone(), color).size();
    let width: f32 = parts.iter().map(|(_, w)| w).sum();
    let height = width_of("0".into()).y;
    let rect = align.anchor_size(at, vec2(width, height));
    let mut x = rect.left();
    for (c, w) in parts {
        let galley = painter.layout_no_wrap(c.to_string(), font.clone(), color);
        // (A digit in the middle of its cell.)
        let left = x + (w - galley.size().x) / 2.0;
        painter.galley(pos2(left, rect.top()), galley, color);
        x += w;
    }
    rect
}

/// The foot of a card's picture: `what` (whose card, and when) on the left, and a small
/// noobify.xyz on the right, each readable on the card.
pub fn footer_mark(ui: &Ui, rect: Rect, what: &str) {
    let p = pal();
    let bg = p.bg.to_opaque();
    let mark = readable(p.accent, bg, MIN_CONTRAST);
    let site = ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, "noobify.xyz", FontId::new(12.0, crate::theme::bold()), mark);
    // A dot of the accent before it, as the app's own mark is.
    ui.painter().circle_filled(pos2(site.left() - 7.0, rect.center().y), 2.5, mark);
    let room = Rect::from_min_max(rect.min, pos2(site.left() - 18.0, rect.max.y));
    crate::views::text_in(ui, room, what, 11.0, inks()[1]);
}

// ---- Waiting for covers ----

/// Covers asked for while a picture is laid out that aren't there yet (see `wait`).
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// Something drawn on a card isn't there yet (a cover still on its way): a picture of it
/// waits for it, a few seconds at most.
pub fn wait() {
    WAITING.fetch_add(1, Ordering::Relaxed);
}

// ---- Making the picture ----

/// What is done with a picture once made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    Copy,
    Save,
}

/// The card drawn into a `Ui` `CARD` points wide (it draws its own background); in a
/// shape of a fixed size (`Format`), into one as wide and as tall as its card is.
pub type Draw = Box<dyn Fn(&mut Ui) + Send>;

// ---- Shapes and skins ----

/// The shape a card's picture is made in: the card as it is (1280 pixels wide, as tall
/// as it is), or one of the sizes the places pictures are passed around in want.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Card,
    /// 4:5, 1080 x 1350: a post on X, Instagram or Discord.
    Portrait,
    /// 16:9, 1920 x 1080: wide, as a link's picture or a desktop's.
    Wide,
    /// 9:16, 1080 x 1920: a story (Instagram, TikTok, Snapchat).
    Story,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Card, Format::Portrait, Format::Wide, Format::Story];

    /// Its size in pixels, for a shape of a fixed size.
    pub fn pixels(self) -> Option<[u32; 2]> {
        match self {
            Format::Card => None,
            Format::Portrait => Some([1080, 1350]),
            Format::Wide => Some([1920, 1080]),
            Format::Story => Some([1080, 1920]),
        }
    }

    /// Its size in points (at `SCALE`), frame and all.
    pub fn points(self) -> Option<egui::Vec2> {
        self.pixels().map(|[w, h]| vec2(w as f32 / SCALE, h as f32 / SCALE))
    }

    /// As its picker says it.
    pub fn label(self) -> &'static str {
        match self {
            Format::Card => "Card",
            Format::Portrait => "Post 4:5",
            Format::Wide => "Wide 16:9",
            Format::Story => "Story 9:16",
        }
    }

    /// The smallest words on it, in points: on a phone 390 points across, shown as wide
    /// as the phone is, none is under 9 points (a story's and a post's 15, a wide one's
    /// 21, 1080 and 1920 pixels across at twice their points).
    pub fn least_text(self) -> f32 {
        match self {
            Format::Card => 11.0,
            Format::Portrait | Format::Story => 15.0,
            Format::Wide => 21.0,
        }
    }
}

/// The themes a card's picture can be made in, whatever the window's: noobify's own
/// six with a look of their own.
pub const SKINS: [&str; 6] = ["Midnight", "Dusk", "Ember", "Sakura", "Moss", "Nord"];

/// The colours a card's picture is made in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Skin {
    /// The window's theme, as it is.
    #[default]
    Now,
    /// One of `SKINS`, by name.
    Theme(&'static str),
    /// The colours of the cover at this address (the card's top album, or its first
    /// cover): its picture's own, as a theme of a picture gives them.
    Album(String),
}

impl Skin {
    /// As its picker says it.
    pub fn label(&self) -> &str {
        match self {
            Skin::Now => "As the app",
            Skin::Theme(name) => name,
            Skin::Album(_) => "Album colours",
        }
    }

    /// Its colours, every word on them read at 4.5:1 at least (see `held`); none for
    /// the window's own, and none while an album's are being worked out (the picture
    /// then waits for them, see `wait`) or can't be.
    pub fn palette(&self) -> Option<crate::theme::Palette> {
        match self {
            Skin::Now => None,
            Skin::Theme(name) => crate::theme::palette_named(name).map(held),
            Skin::Album(url) => album_palette(url).map(held),
        }
    }
}

/// `p`, solid, its words (text, quieter text) and accents made to read on its
/// background at `MIN_CONTRAST` at least: a skin made of a bright cover still reads.
pub fn held(p: crate::theme::Palette) -> crate::theme::Palette {
    let bg = p.bg.to_opaque();
    crate::theme::Palette {
        bg,
        base: bg,
        text: readable(p.text, bg, MIN_CONTRAST),
        dim: readable(p.dim, bg, MIN_CONTRAST),
        accent: readable(p.accent, bg, MIN_CONTRAST),
        accent2: readable(p.accent2, bg, MIN_CONTRAST),
        ..p
    }
}

/// The colours of the cover at `url`, worked out off the UI thread once: `None` while
/// they are (a picture of a card waits for them: see `wait`), or when the cover can't
/// be read.
fn album_palette(url: &str) -> Option<crate::theme::Palette> {
    let mut made = ALBUMS.lock().unwrap();
    match made.iter().find(|(u, _)| u == url) {
        Some((_, Album::Made(p))) => *p,
        Some((_, Album::Making)) => {
            wait();
            None
        }
        None => {
            made.truncate(15);
            made.insert(0, (url.to_owned(), Album::Making));
            let url = url.to_owned();
            crate::pool::spawn(move || {
                let palette = crate::art::picture(&url).ok().and_then(|b| crate::decode::cover(&b).ok()).map(|img| crate::theme::palette_of_picture(&img.to_rgb8()));
                if let Some((_, s)) = ALBUMS.lock().unwrap().iter_mut().find(|(u, _)| *u == url) {
                    *s = Album::Made(palette);
                }
            });
            wait();
            None
        }
    }
}

/// A cover's colours (see `album_palette`): being worked out, or what they came to.
enum Album {
    Making,
    Made(Option<crate::theme::Palette>),
}

/// The covers whose colours were asked for, the last first.
static ALBUMS: Mutex<Vec<(String, Album)>> = Mutex::new(Vec::new());

/// For a test: the cover at `url` read, its colours `palette` (none: it couldn't be).
#[cfg(test)]
pub(crate) fn album_read(url: &str, palette: Option<crate::theme::Palette>) {
    let mut made = ALBUMS.lock().unwrap();
    made.retain(|(u, _)| u != url);
    made.insert(0, (url.to_owned(), Album::Made(palette)));
}

/// What a picture is made as: its shape and its colours.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    pub format: Format,
    pub skin: Skin,
}

/// A picture asked for: of what (`what`, as a toast says it: "Recap", "Stats card"), and
/// its card.
struct Ask {
    what: &'static str,
    draw: Draw,
    made: Made,
    since: Instant,
}

/// The card's shapes, tessellated, for the next painting to draw into a framebuffer of
/// their own, which nobody sees (`take`).
pub(crate) struct Job {
    pub primitives: Vec<egui::ClippedPrimitive>,
    /// In pixels.
    pub size: [u32; 2],
    pub pixels_per_point: f32,
}

/// The picture asked for, until it is laid out.
static ASK: Mutex<Option<Ask>> = Mutex::new(None);
/// Laid out, until a painting takes it; with what it is for.
static JOB: Mutex<Option<Job>> = Mutex::new(None);
/// Made (or why it couldn't be), until handed on.
static TAKEN: Mutex<Option<Result<egui::ColorImage, String>>> = Mutex::new(None);
/// What the picture in the making is of and for, from asking to handing on.
static MAKING: Mutex<Option<(&'static str, Want, String)>> = Mutex::new(None);
/// The last picture copied: of what, and when.
static COPIED: Mutex<Option<(&'static str, Instant)>> = Mutex::new(None);

/// How long a picture waits for its covers at most.
const PATIENCE: Duration = Duration::from_secs(5);

/// Asks for a picture of a card (`what`, offered as `file` when saved): made over the
/// next few paintings, then copied or saved (see `run`). Nothing while another is being
/// made.
pub fn ask(what: &'static str, file: &str, want: Want, draw: Draw) {
    ask_as(what, file, want, Made::default(), draw)
}

/// `ask`, the picture made in a shape and colours of its own (`made`).
pub fn ask_as(what: &'static str, file: &str, want: Want, made: Made, draw: Draw) {
    let mut making = MAKING.lock().unwrap();
    if making.is_some() {
        return;
    }
    *making = Some((what, want, file.to_owned()));
    *TAKEN.lock().unwrap() = None;
    *JOB.lock().unwrap() = None;
    *ASK.lock().unwrap() = Some(Ask { what, draw, made, since: Instant::now() });
}

/// What a picture of `what` being made is for, while it is.
pub fn making(what: &str) -> Option<Want> {
    MAKING.lock().unwrap().as_ref().filter(|(w, ..)| *w == what).map(|(_, want, _)| *want)
}

/// How long ago a picture of `what` was last copied, if one was.
pub fn copied_ago(what: &str) -> Option<Duration> {
    COPIED.lock().unwrap().as_ref().filter(|(w, _)| *w == what).map(|(_, at)| at.elapsed())
}

/// Carries a picture asked for along, each frame (after the windows that ask for one):
/// lays it out, has it painted, and copies or saves it once made. What to say of it,
/// once done.
pub fn run(ctx: &egui::Context, tx: std::sync::mpsc::Sender<crate::Msg>) -> Option<String> {
    let said = run_picture(ctx, tx);
    run_small(ctx);
    golden_step(ctx, said.is_some());
    said
}

fn run_picture(ctx: &egui::Context, tx: std::sync::mpsc::Sender<crate::Msg>) -> Option<String> {
    let asked = ASK.lock().unwrap().take();
    if let Some(ask) = asked {
        let (job, waiting) = lay_out_as(ctx, &ask.draw, &ask.made);
        if waiting > 0 && ask.since.elapsed() < PATIENCE {
            // (Covers on their way: laid out again in a moment.)
            *ASK.lock().unwrap() = Some(ask);
            ctx.request_repaint_after(Duration::from_millis(120));
            return None;
        }
        if waiting > 0 {
            log::info!("the {} picture: {waiting} covers didn't come in time", ask.what);
        }
        *JOB.lock().unwrap() = Some(job);
    }
    let (what, want, file) = MAKING.lock().unwrap().clone()?;
    match TAKEN.lock().unwrap().take() {
        None => {
            // (Asked of every painting until one takes it: a frame can be left
            // unpainted, or its pass discarded.)
            ask_painting(ctx);
            ctx.request_repaint();
            None
        }
        Some(made) => {
            *MAKING.lock().unwrap() = None;
            match made {
                Ok(image) if want == Want::Save => save(image, what, &file, tx, ctx.clone()),
                Ok(image) => {
                    *COPIED.lock().unwrap() = Some((what, Instant::now()));
                    Some(give(ctx, image, what))
                }
                Err(e) => {
                    log::warn!("the {what} picture: {e}");
                    Some(format!("Couldn't make the {} picture", what.to_lowercase()))
                }
            }
        }
    }
}

// ---- The picture, small, before it is made ----

/// The most room a card's small picture takes, in points: a story's, 150 wide.
pub const SMALL: egui::Vec2 = vec2(150.0, 268.0);

/// What a small picture shows: of what (`stamp`: its card, as it is now), in which
/// shape and colours, the colours themselves (the window's own for `Skin::Now`, and
/// for a skin whose colours can't be had: `plain`), and at how many pixels to a point
/// the window shows it (shrunk for another, it would be soft or coarse).
#[derive(Clone, PartialEq)]
struct Shows {
    stamp: u64,
    made: Made,
    colours: crate::theme::Palette,
    plain: bool,
    pixels_per_point: f32,
}

/// How far a small picture is: asked for (to be laid out: since when, and when it was
/// last, its covers not all there yet), laid out (to be painted), painted (being
/// shrunk, off the window's thread), or done.
enum Stage {
    Asked(Draw, Instant, Option<Instant>),
    Painting,
    Shrinking,
    Done,
}

/// How long a small picture whose covers are on their way is left before it is laid
/// out again to see whether they came.
const SMALL_AGAIN: Duration = Duration::from_millis(120);

struct SmallOne {
    shows: Shows,
    /// Which asking this is, of all there were: what is shrunk for an earlier one (the
    /// pick, the span or the card changed since) is let go, not shown (see `shrunk_for`).
    nth: u64,
    stage: Stage,
    /// Laid out, until a painting takes it.
    job: Option<Job>,
    /// Painted, until it is handed on to be shrunk.
    taken: Option<Result<egui::ColorImage, String>>,
    /// Shrunk, until it is made its texture.
    shrunk: Option<egui::ColorImage>,
    /// How large the picture itself is, in pixels, once laid out.
    pixels: Option<[u32; 2]>,
    texture: Option<egui::TextureHandle>,
    failed: bool,
}

/// The one small picture a window keeps (see `small`).
#[derive(Clone, Default)]
struct SmallSlot(Arc<Mutex<Option<SmallOne>>>);

fn small_slot(ctx: &egui::Context) -> SmallSlot {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<SmallSlot>(egui::Id::unique("card-picture-small")).clone())
}

/// A card's small picture, as its menu shows it.
pub struct Small {
    /// The picture, shrunk: none while it is made, and when it couldn't be.
    pub texture: Option<egui::TextureHandle>,
    /// How large the picture itself is, in pixels, once that is known.
    pub pixels: Option<[u32; 2]>,
    /// In the window's own colours though a skin was picked: the skin's couldn't be had
    /// (an album's cover that can't be read), and Copy and Save make it so too.
    pub plain: bool,
    pub failed: bool,
}

/// The picture a card would be made as now (`made`: its shape and colours), small,
/// for its menu to show what Copy and Save give before either is pressed. Made by
/// the same laying out and the same painting as the picture itself (`lay_out_as`,
/// `take`), then shrunk to fit `SMALL`; and made once: again only when `stamp` (what
/// tells its card from any other, and from itself changed), `made` or the colours it
/// is made in change. `draw` is asked for only then.
pub fn small(ctx: &egui::Context, stamp: u64, made: &Made, draw: impl FnOnce() -> Draw) -> Small {
    let lent = made.skin.palette();
    let shows = Shows { stamp, made: made.clone(), colours: lent.unwrap_or_else(pal), plain: lent.is_none() && made.skin != Skin::Now, pixels_per_point: ctx.pixels_per_point() };
    let slot = small_slot(ctx);
    let mut one = slot.0.lock().unwrap();
    if one.as_ref().is_none_or(|o| o.shows != shows) {
        static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let nth = ASKED.fetch_add(1, Ordering::Relaxed);
        *one = Some(SmallOne { shows, nth, stage: Stage::Asked(draw(), Instant::now(), None), job: None, taken: None, shrunk: None, pixels: None, texture: None, failed: false });
        ctx.request_repaint();
    }
    let one = one.as_ref().unwrap();
    Small { texture: one.texture.clone(), pixels: one.pixels, plain: one.shows.plain, failed: one.failed }
}

/// Carries the small picture along, each frame: laid out once (again while its covers
/// are on their way, as the picture itself waits for them), painted, shrunk.
pub(crate) fn run_small(ctx: &egui::Context) {
    let slot = small_slot(ctx);
    let mut guard = slot.0.lock().unwrap();
    let Some(one) = guard.as_mut() else { return };
    if let Stage::Asked(draw, since, tried) = &mut one.stage {
        if tried.is_some_and(|t| t.elapsed() < SMALL_AGAIN) {
            ctx.request_repaint_after(SMALL_AGAIN);
            return;
        }
        let (job, waiting) = lay_out_as(ctx, draw, &one.shows.made);
        if waiting > 0 && since.elapsed() < PATIENCE {
            *tried = Some(Instant::now());
            ctx.request_repaint_after(SMALL_AGAIN);
            return;
        }
        one.pixels = Some(job.size);
        one.job = Some(job);
        one.stage = Stage::Painting;
    }
    if matches!(one.stage, Stage::Painting) {
        match one.taken.take() {
            None => {
                // (Asked of every painting until one takes it, as the picture itself is.)
                let (waker, slot) = (ctx.clone(), slot.clone());
                let callback = eframe::egui_glow::CallbackFn::new(move |_, painter| {
                    let mut one = slot.0.lock().unwrap();
                    if let Some(one) = one.as_mut()
                        && let Some(job) = one.job.take()
                    {
                        one.taken = Some(take(painter, &job));
                        waker.request_repaint();
                    }
                });
                let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("card-picture-small-paint"));
                ctx.layer_painter(layer).add(egui::PaintCallback { rect: Rect::from_min_size(ctx.content_rect().min, vec2(1.0, 1.0)), callback: Arc::new(callback) });
                ctx.request_repaint();
            }
            Some(Ok(image)) => {
                // Shrunk off this thread: a picture is a million pixels or two, and
                // reading and shrinking them here held a frame for as long.
                one.stage = Stage::Shrinking;
                let (nth, room, waker, slot) = (one.nth, SMALL * one.shows.pixels_per_point, ctx.clone(), slot.clone());
                crate::pool::spawn(move || shrink_for(&slot, nth, &waker, || shrunk(&image, room)));
            }
            Some(Err(e)) => {
                log::warn!("a card's small picture: {e}");
                (one.failed, one.stage) = (true, Stage::Done);
            }
        }
    }
    if matches!(one.stage, Stage::Shrinking)
        && let Some(image) = one.shrunk.take()
    {
        one.texture = Some(ctx.load_texture("card-picture-small", image, egui::TextureOptions::LINEAR));
        one.stage = Stage::Done;
    }
}

/// The shrinking for the `nth` asking, done here (off the window's thread): what
/// `work` makes is handed back, and the window woken to show it. If `work` panics,
/// the asking is marked as failed: left as being shrunk, its menu turned its spinner
/// for ever.
fn shrink_for(slot: &SmallSlot, nth: u64, waker: &egui::Context, work: impl FnOnce() -> egui::ColorImage) {
    /// Whatever became of the work, once it is over: the asking isn't left waiting.
    struct Over<'a>(&'a SmallSlot, u64, &'a egui::Context);
    impl Drop for Over<'_> {
        fn drop(&mut self) {
            let mut one = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(one) = one.as_mut()
                && one.nth == self.1
                && matches!(one.stage, Stage::Shrinking)
                && one.shrunk.is_none()
            {
                log::warn!("a card's small picture couldn't be shrunk");
                (one.failed, one.stage) = (true, Stage::Done);
            }
            drop(one);
            self.2.request_repaint();
        }
    }
    let _over = Over(slot, nth, waker);
    let small = work();
    shrunk_for(&mut slot.0.lock().unwrap_or_else(|e| e.into_inner()), nth, small);
}

/// A picture shrunk for the `nth` asking, handed back: kept for the small picture
/// `one` only if it is still that asking's. One asked for since (another pick, span
/// or card) is not shown an older one's picture. Whether it was kept.
fn shrunk_for(one: &mut Option<SmallOne>, nth: u64, image: egui::ColorImage) -> bool {
    match one {
        Some(one) if one.nth == nth && matches!(one.stage, Stage::Shrinking) => {
            one.shrunk = Some(image);
            true
        }
        _ => false,
    }
}

/// `image`, shrunk to fit `room` (in pixels), its shape kept; as it is when it fits.
fn shrunk(image: &egui::ColorImage, room: egui::Vec2) -> egui::ColorImage {
    let [w, h] = image.size;
    let k = (room.x / w as f32).min(room.y / h as f32);
    if k >= 1.0 || w == 0 || h == 0 {
        return image.clone();
    }
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let Some(pic) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) else { return image.clone() };
    let (sw, sh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    let small = image::imageops::resize(&pic, sw, sh, image::imageops::FilterType::CatmullRom);
    egui::ColorImage::from_rgba_unmultiplied([sw as usize, sh as usize], small.as_raw())
}

/// For a test, which has no painting: the small picture laid out and waiting to be
/// painted, as (its size in pixels, every colour it is drawn in), taken as a painting
/// takes it; and `small_painted` hands back what that painting made of it.
#[cfg(test)]
pub(crate) fn small_laid_out(ctx: &egui::Context) -> Option<([u32; 2], std::collections::HashSet<Color32>)> {
    let job = small_slot(ctx).0.lock().unwrap().as_mut()?.job.take()?;
    Some((job.size, colours_of(&job)))
}

#[cfg(test)]
pub(crate) fn small_painted(ctx: &egui::Context, image: egui::ColorImage) {
    if let Some(one) = small_slot(ctx).0.lock().unwrap().as_mut() {
        one.taken = Some(Ok(image));
    }
}

/// For a test: whether the small picture is shown (painted, shrunk, its texture made),
/// and which asking it is of all there were.
#[cfg(test)]
pub(crate) fn small_shown(ctx: &egui::Context) -> bool {
    small_slot(ctx).0.lock().unwrap().as_ref().is_some_and(|one| one.texture.is_some())
}

#[cfg(test)]
pub(crate) fn small_nth(ctx: &egui::Context) -> Option<u64> {
    small_slot(ctx).0.lock().unwrap().as_ref().map(|one| one.nth)
}

/// Every colour a job's shapes are drawn in.
#[cfg(test)]
pub(crate) fn colours_of(job: &Job) -> std::collections::HashSet<Color32> {
    job.primitives.iter().filter_map(|p| match &p.primitive { egui::epaint::Primitive::Mesh(m) => Some(m), _ => None }).flat_map(|m| m.vertices.iter().map(|v| v.color)).collect()
}

/// For a test: the picture asked for with `ask_as` and laid out by `run`, waiting to
/// be painted, as `small_laid_out` gives one; and the asking let go, as once made.
#[cfg(test)]
pub(crate) fn asked_laid_out() -> Option<([u32; 2], std::collections::HashSet<Color32>)> {
    let job = JOB.lock().unwrap().take()?;
    *MAKING.lock().unwrap() = None;
    Some((job.size, colours_of(&job)))
}

/// Tests that ask for a picture share what is asked for (`ASK`, `JOB`, `MAKING`): one
/// at a time.
#[cfg(test)]
pub(crate) fn asking_alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The card laid out whole in its frame, `WIDTH` points wide at `SCALE` pixels to a
/// point, where nothing is drawn of it: on a layer of its own whose shapes are taken
/// out before the frame ends, tessellated for its picture. And how many covers on it
/// weren't there yet.
#[cfg(test)]
pub(crate) fn lay_out(ctx: &egui::Context, draw: &Draw) -> (Job, usize) {
    lay_out_as(ctx, draw, &Made::default())
}

/// `lay_out`, in the shape and colours of `made`: a shape of a fixed size has its card
/// as large as the frame leaves, and its card draws itself to fit it.
pub(crate) fn lay_out_as(ctx: &egui::Context, draw: &Draw, made: &Made) -> (Job, usize) {
    // (Its colours lent to all it draws, the frame too, for as long as it is laid out.)
    WAITING.store(0, Ordering::Relaxed);
    let _lent = made.skin.palette().map(crate::theme::lend);
    let waiting_for_skin = WAITING.load(Ordering::Relaxed);
    let fixed = made.format.points();
    let width = fixed.map_or(WIDTH, |s| s.x);
    let id = egui::Id::unique("card-picture");
    let layer = egui::LayerId::new(egui::Order::Background, id);
    // Laid out at the picture's own pixels to a point: its words shaped, and their
    // glyphs drawn, at that size (see the top). Only for as long as it is laid out.
    // (Given back however this ends, a card's drawing panicking among the ways.)
    struct GiveBack(egui::Context, f32);
    impl Drop for GiveBack {
        fn drop(&mut self) {
            let ppp = self.1;
            self.0.input_mut(|i| i.pixels_per_point = ppp);
        }
    }
    let _give_back = GiveBack(ctx.clone(), ctx.pixels_per_point());
    ctx.input_mut(|i| i.pixels_per_point = SCALE);
    WAITING.store(waiting_for_skin, Ordering::Relaxed);
    let room = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, fixed.map_or(1.0e6, |s| s.y)));
    let mut ui = Ui::new(ctx.clone(), id, egui::UiBuilder::new().layer_id(layer).max_rect(room));
    ui.set_clip_rect(room);
    ui.set_width(width);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let back = ui.painter().add(egui::Shape::Noop);
    let card_rect = {
        let card = Rect::from_min_size(pos2(FRAME, FRAME), vec2(width - 2.0 * FRAME, fixed.map_or(1.0e6, |s| s.y - 2.0 * FRAME)));
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card).layout(egui::Layout::top_down(egui::Align::Min)));
        inner.set_width(card.width());
        if fixed.is_some() {
            inner.set_clip_rect(card);
        }
        inner.spacing_mut().item_spacing = vec2(0.0, 0.0);
        draw(&mut inner);
        if fixed.is_some() { card } else { inner.min_rect() }
    };
    let whole = Rect::from_min_max(egui::Pos2::ZERO, pos2(width, card_rect.bottom() + FRAME));
    ui.painter().set(back, frame_shape(whole, card_rect));
    drop(ui);
    let waiting = WAITING.load(Ordering::Relaxed);
    let shapes: Vec<egui::epaint::ClippedShape> = ctx
        .graphics_mut(|g| std::mem::take(g.entry(layer)))
        .all_entries()
        .map(|s| egui::epaint::ClippedShape { clip_rect: s.clip_rect.intersect(whole), ..s.clone() })
        .collect();
    let size = made.format.pixels().unwrap_or([WIDTH_PX, (whole.bottom() * SCALE).round() as u32]);
    let primitives = ctx.tessellate(shapes, SCALE);
    (Job { primitives, size, pixels_per_point: SCALE }, waiting)
}

/// The frame around a card: the theme's background, lit at the top by the accent and
/// at the bottom by the second accent, faintly, with the card's own shadow. Opaque: a
/// picture shown on any background looks the same.
fn frame_shape(whole: Rect, card: Rect) -> egui::Shape {
    let p = pal();
    let bg = p.bg.to_opaque();
    let top = bg.lerp_to_gamma(p.accent.to_opaque(), if p.light() { 0.14 } else { 0.16 });
    let bottom = bg.lerp_to_gamma(p.accent2.to_opaque(), if p.light() { 0.12 } else { 0.12 });
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(whole.left_top(), top);
    mesh.colored_vertex(whole.right_top(), top);
    mesh.colored_vertex(whole.right_bottom(), bottom);
    mesh.colored_vertex(whole.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    let shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if p.light() { 50 } else { 120 }) };
    egui::Shape::Vec(vec![egui::Shape::mesh(mesh), shadow.as_shape(card, egui::CornerRadius::same(16)).into()])
}

/// Asks this frame's painting to make the picture waiting in `JOB`: a callback a point
/// big on a layer of its own, which draws nothing on the window.
fn ask_painting(ctx: &egui::Context) {
    if JOB.lock().unwrap().is_none() {
        return;
    }
    let waker = ctx.clone();
    let callback = eframe::egui_glow::CallbackFn::new(move |_, painter| {
        let Some(job) = JOB.lock().unwrap().take() else { return };
        *TAKEN.lock().unwrap() = Some(take(painter, &job));
        waker.request_repaint();
    });
    let screen = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("card-picture-paint"));
    ctx.layer_painter(layer).add(egui::PaintCallback { rect: Rect::from_min_size(screen.min, vec2(1.0, 1.0)), callback: Arc::new(callback) });
}

/// Draws a job's card into a framebuffer of its own and reads it back. It is drawn by a
/// painter of its own, lent the window's painter's textures (the fonts, the covers, the
/// faces), so it comes out as the window draws it; the window's framebuffer is bound
/// again after.
fn take(main: &eframe::egui_glow::Painter, job: &Job) -> Result<egui::ColorImage, String> {
    use eframe::glow::{self, HasContext};
    use std::mem::ManuallyDrop;
    thread_local! {
        // (Kept for the run and never destroyed: the textures it is lent are the window's.)
        static OURS: std::cell::RefCell<Option<ManuallyDrop<eframe::egui_glow::Painter>>> = const { std::cell::RefCell::new(None) };
    }
    let [w, h] = job.size;
    if w == 0 || h == 0 || w.max(h) as usize > main.max_texture_side() {
        return Err(format!("a {w}x{h} picture is more than this GPU draws"));
    }
    let gl = main.gl();
    OURS.with_borrow_mut(|ours| {
        if ours.is_none() {
            *ours = Some(ManuallyDrop::new(eframe::egui_glow::Painter::new(gl.clone(), "", None, true).map_err(|e| e.to_string())?));
        }
        let ours = ours.as_mut().unwrap();
        for p in &job.primitives {
            if let egui::epaint::Primitive::Mesh(mesh) = &p.primitive
                && let Some(native) = main.texture(mesh.texture_id)
                && ours.texture(mesh.texture_id) != Some(native)
            {
                ours.replace_native_texture(mesh.texture_id, native);
            }
        }
        unsafe {
            let target = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(target));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            gl.bind_texture(glow::TEXTURE_2D, None);
            let fbo = match gl.create_framebuffer() {
                Ok(f) => f,
                Err(e) => {
                    gl.delete_texture(target);
                    return Err(e);
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(target), 0);
            let made = if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                gl.disable(glow::SCISSOR_TEST);
                gl.viewport(0, 0, w as i32, h as i32);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                ours.paint_primitives(job.size, job.pixels_per_point, &job.primitives);
                Ok(ours.read_screen_rgba(job.size))
            } else {
                Err("its framebuffer couldn't be made".to_owned())
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, main.intermediate_fbo());
            gl.delete_framebuffer(fbo);
            gl.delete_texture(target);
            made
        }
    })
}

/// The picture as PNG bytes.
pub fn png(image: &egui::ColorImage) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let pic = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes).ok_or("the picture's size is off")?;
    let mut out = std::io::Cursor::new(Vec::new());
    pic.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// A test run's picture, which never touches this PC's clipboard nor asks where to
/// save: `<what>-picture.png` beside the settings ("stats-card-picture.png").
fn test_run_path(what: &str) -> std::path::PathBuf {
    crate::config::dir().join(format!("{}-picture.png", what.to_lowercase().replace(' ', "-")))
}

/// The picture saved as a PNG where the listener picks, off the window's thread (the
/// dialog waits on them), said by a toast once done or cancelled. In a test run, no
/// dialog (see `test_run_path`), said at once.
fn save(image: egui::ColorImage, what: &'static str, file: &str, tx: std::sync::mpsc::Sender<crate::Msg>, ctx: egui::Context) -> Option<String> {
    let lower = what.to_lowercase();
    if crate::offscreen() {
        let path = test_run_path(what);
        return Some(match png(&image).and_then(|b| crate::config::save(&path, b).map_err(|e| e.to_string())) {
            Ok(()) => format!("{what} saved as a picture (a test run: beside the settings)"),
            Err(e) => format!("Couldn't save the {lower} picture: {e}"),
        });
    }
    let file = file.to_owned();
    crate::pool::spawn(move || {
        let picked = rfd::FileDialog::new().set_title(format!("Save the {lower} as a picture")).set_file_name(&file).add_filter("PNG picture", &["png"]).save_file();
        let said = match picked {
            None => format!("Saving the {lower} picture cancelled"),
            Some(mut path) => {
                if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                    path.set_extension("png");
                }
                match png(&image).and_then(|b| crate::config::save(&path, b).map_err(|e| e.to_string())) {
                    Ok(()) => format!("{what} saved to {}", path.display()),
                    Err(e) => {
                        log::warn!("saving the {lower} picture: {e}");
                        format!("Couldn't save the {lower} picture")
                    }
                }
            }
        };
        let _ = tx.send(crate::Msg::Toast(said));
        ctx.request_repaint();
    });
    None
}

/// The picture goes on the clipboard, as an image (the system's own: Windows', macOS's,
/// X11's or Wayland's, by way of egui); or, in a test run, to a file (see
/// `test_run_path`). What to say of it.
fn give(ctx: &egui::Context, image: egui::ColorImage, what: &str) -> String {
    if crate::offscreen() {
        return match png(&image).and_then(|b| crate::config::save(test_run_path(what), b).map_err(|e| e.to_string())) {
            Ok(()) => format!("{what} copied as a picture (a test run: saved beside the settings)"),
            Err(_) => format!("Couldn't make the {} picture", what.to_lowercase()),
        };
    }
    ctx.copy_image(image);
    format!("{what} copied as a picture: paste it to your friends")
}

// ---- Golden pictures, for a test run ----

/// `--poster <recap|stats> <variant> [shape] [skin]` (a test run only): a card's
/// picture, made a few seconds in and saved beside the settings (`recap-picture.png`,
/// `stats-card-picture.png`), then the run closes. Recap variants: `rich`, `small`,
/// `old`, `crowd`, `empty`, `unicode`, `bright` and `dark` (covers of the brightest and
/// darkest colours, made for it); stats: `empty`, `sparse`, `full`, `alltime`,
/// `unicode`, `bright`, `dark`, and `weekly` and `year` (with all one's own card tells
/// besides). The shape: `card`, `portrait`, `wide` or `story`; the skin, one of `SKINS`
/// by name (the app's colours without one).
struct Golden {
    since: Instant,
    what: &'static str,
    draw: Option<Draw>,
    made: Made,
}

static GOLDEN: Mutex<Option<Golden>> = Mutex::new(None);

/// Sets up `--poster`, when asked for (see `Golden`).
pub fn golden_start(songs: &[crate::api::Track]) {
    if !crate::offscreen() {
        return;
    }
    let words: Vec<String> = crate::args::all().skip_while(|a| a != "--poster").skip(1).take(4).take_while(|w| !w.starts_with("--")).collect();
    let [card, variant, shape, skin] = [0, 1, 2, 3].map(|i| words.get(i).cloned().unwrap_or_default());
    let format = match shape.as_str() {
        "portrait" => Format::Portrait,
        "wide" => Format::Wide,
        "story" => Format::Story,
        _ => Format::Card,
    };
    let made = Made { format, skin: SKINS.iter().find(|n| n.eq_ignore_ascii_case(&skin)).map_or(Skin::Now, |n| Skin::Theme(n)) };
    let (what, draw): (&'static str, Draw) = match card.as_str() {
        "recap" => ("Recap", crate::recap::golden(songs, &variant)),
        "stats" => ("Stats card", golden_stats(&variant, format)),
        "member" => ("Member card", crate::member_stats::golden()),
        _ => return,
    };
    *GOLDEN.lock().unwrap() = Some(Golden { since: Instant::now(), what, draw: Some(draw), made });
}

/// Carries `--poster` along: asks for its picture once the run has settled, and
/// closes the run once it is saved (`done`).
fn golden_step(ctx: &egui::Context, done: bool) {
    let mut golden = GOLDEN.lock().unwrap();
    let Some(g) = golden.as_mut() else { return };
    if done && g.draw.is_none() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }
    if g.since.elapsed() > Duration::from_secs(3)
        && let Some(draw) = g.draw.take()
    {
        let (what, made) = (g.what, g.made.clone());
        drop(golden);
        ask_as(what, "golden.png", Want::Save, made, draw);
    }
    ctx.request_repaint_after(Duration::from_millis(200));
}

/// Covers made for `--poster`, beside the settings: `kind` "bright" (white, yellow,
/// cyan, pink), "dark" (black, navy, deep red, ink) or else colourful. Their addresses
/// (see `NOOBIFY_GOLDEN_URL` below).
pub fn golden_covers(kind: &str) -> Vec<String> {
    let sets: [[[u8; 3]; 2]; 4] = match kind {
        "bright" => [[[255, 255, 255], [255, 250, 210]], [[255, 240, 0], [255, 255, 160]], [[0, 255, 255], [220, 255, 255]], [[255, 160, 220], [255, 255, 255]]],
        "dark" => [[[0, 0, 0], [12, 12, 20]], [[4, 8, 40], [0, 0, 0]], [[50, 0, 8], [8, 0, 0]], [[10, 20, 16], [0, 0, 0]]],
        _ => [[[240, 90, 40], [120, 20, 90]], [[30, 160, 220], [10, 40, 90]], [[250, 200, 60], [200, 60, 30]], [[60, 200, 120], [20, 60, 80]]],
    };
    let dir = crate::config::dir();
    let _ = std::fs::create_dir_all(&dir);
    sets.iter()
        .enumerate()
        .filter_map(|(i, [a, b])| {
            let img = image::RgbImage::from_fn(300, 300, |x, y| {
                let t = (x + y) as f32 / 598.0;
                image::Rgb([0, 1, 2].map(|k| (a[k] as f32 * (1.0 - t) + b[k] as f32 * t) as u8))
            });
            let path = dir.join(format!("golden-{kind}-{i}.png"));
            img.save(&path).ok()?;
            // (Or from a server of the test's own, `NOOBIFY_GOLDEN_URL`, serving the
            // settings folder: where `file://` covers aren't read, off Windows.)
            Some(match crate::args::var_os("NOOBIFY_GOLDEN_URL") {
                Some(base) => format!("{}/golden-{kind}-{i}.png", base.to_string_lossy().trim_end_matches('/')),
                None => format!("file://{}", path.to_string_lossy().replace('\\', "/")),
            })
        })
        .collect()
}

/// The stats card for `--poster stats <variant>`.
fn golden_stats(variant: &str, format: Format) -> Draw {
    use crate::stats_card::{Card, Pick, Span};
    let covers = golden_covers(match variant {
        "bright" | "dark" => variant,
        _ => "art",
    });
    let art = |i: usize| covers.get(i % covers.len().max(1)).cloned();
    let pick = |name: &str, by: &str, i: usize| Pick { name: name.into(), by: by.into(), art: art(i) };
    let today = crate::stats::day_of(crate::now_secs());
    let full = Card {
        span: Span::Month,
        artists: vec![pick("Frank Ocean", "", 0), pick("Tame Impala", "", 1), pick("SZA", "", 2)],
        songs: vec![pick("Pink + White", "Frank Ocean", 3), pick("The Less I Know the Better", "Tame Impala", 1), pick("Snooze", "SZA", 2)],
        album: Some(pick("Blonde", "Frank Ocean", 0)),
        hours: Some(128.4),
        plays: Some(2345),
        streak: Some(12),
        since: Some(today - 800),
        list: Some(pick("Late night drives", "", 2)),
        ..Default::default()
    };
    let (name, card) = match variant {
        "empty" => ("Kay", Card::default()),
        "sparse" => ("Kay", Card { hours: Some(0.4), plays: Some(3), artists: vec![pick("Frank Ocean", "", 0)], since: Some(today - 2), ..Default::default() }),
        "alltime" => ("Kay", Card { span: Span::AllTime, hours: Some(1874.0), plays: Some(31_208), ..full }),
        "unicode" => (
            "Nguyễn Thị Minh Anh \u{2661} 東京の夜",
            Card {
                artists: vec![pick("Сергей Прокофьев и Симфонический оркестр", "", 0), pick("宇多田ヒカル", "", 1), pick("Beyoncé", "", 2)],
                songs: vec![pick("Ünïcødé — a song title far longer than any card has room for, said in full", "Ólafur Arnalds & Nils Frahm", 3), pick("花に亡霊", "ヨルシカ", 1), pick("Dákiti", "Bad Bunny & Jhay Cortez", 2)],
                album: Some(pick("Ἀγαπητέ — an album with a name of a hundred letters and more, to see how it is cut", "Ελένη Καραΐνδρου", 0)),
                ..full
            },
        ),
        "weekly" => ("Kay", Card { span: Span::Week, hours: Some(14.2), plays: Some(268), today, rich: crate::stats_card::demo_rich(today, art(3)), ..full }),
        "year" => ("Kay", Card { span: Span::Year, hours: Some(612.0), plays: Some(9_870), streak: Some(41), today, rich: crate::stats_card::demo_rich(today, art(3)), ..full }),
        _ => ("Kay", full),
    };
    let pic = crate::profile::picture();
    crate::stats_card::picture_as(name.to_owned(), pic, card, format)
}

/// Layer-2 geometry guards for the cards and pages that are passed around (the Stats
/// page, a stats card, a party's recap): what a `Ui` drew, laid out headless in one
/// `Context::run_ui` (no window, no GPU), its texts found among its shapes and checked
/// for any two written over each other.
#[cfg(test)]
pub(crate) mod guard {
    use eframe::egui::{self, Context, Pos2, Rect, Shape, Ui, epaint::ClippedShape, vec2};

    /// A text as drawn: its words, and where (as laid out, and as cut by its clip).
    #[derive(Clone, Debug)]
    pub struct Text {
        pub text: String,
        pub rect: Rect,
    }

    fn collect(s: &Shape, clip: Rect, out: &mut Vec<Text>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| collect(s, clip, out)),
            Shape::Text(t) => {
                let g = &t.galley;
                let rect = g.rect.translate(t.pos.to_vec2()).intersect(clip);
                if rect.width() > 0.0 && rect.height() > 0.0 && !g.text().trim().is_empty() {
                    out.push(Text { text: g.text().to_owned(), rect });
                }
            }
            _ => {}
        }
    }

    /// Every visible text among `shapes`.
    pub fn texts(shapes: &[ClippedShape]) -> Vec<Text> {
        let mut out = Vec::new();
        for cs in shapes {
            collect(&cs.shape, cs.clip_rect, &mut out);
        }
        out
    }

    /// Every two texts written over each other by 1 x 2 points or more.
    pub fn overlaps(texts: &[Text]) -> Vec<String> {
        let mut found = Vec::new();
        for (i, a) in texts.iter().enumerate() {
            for b in &texts[i + 1..] {
                let x = a.rect.intersect(b.rect);
                if x.width() >= 1.0 && x.height() >= 2.0 {
                    found.push(format!("{:?} {:?} over {:?} {:?}", a.text, a.rect, b.text, b.rect));
                }
            }
        }
        found
    }

    /// What `add` draws in a window `size` points big, at one pixel a point, the theme's
    /// fonts in: its texts, from the third frame (once covers and fonts have settled).
    pub fn drawn(size: egui::Vec2, mut add: impl FnMut(&mut Ui)) -> Vec<Text> {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let mut shapes = Vec::new();
        for frame in 0..3 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(frame as f64 * 0.1), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| add(ui));
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        texts(&shapes)
    }

    /// `drawn`, as wide as `width` and as tall as it needs (nothing left out of sight).
    pub fn drawn_whole(width: f32, add: impl FnMut(&mut Ui)) -> Vec<Text> {
        drawn(vec2(width, 20_000.0), add)
    }

    /// The Clear, Dark and Light themes' colours, by name.
    pub fn palettes() -> Vec<(&'static str, crate::theme::Palette)> {
        crate::theme::THEMES.iter().filter(|t| ["Clear", "Dark", "Light"].contains(&t.name)).map(|t| (t.name, t.palette.expect("a theme of its own colours"))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(r: u8, g: u8, b: u8) -> Color32 {
        Color32::from_rgb(r, g, b)
    }

    /// Every skin a card's picture is made in reads at 4.5:1 at least, words and
    /// accents alike: noobify's six, and an album's colours of the brightest, the
    /// darkest and the most saturated covers.
    #[test]
    fn every_skin_reads_at_4_5_to_1_on_its_own_background() {
        let mut palettes: Vec<(String, crate::theme::Palette)> = SKINS.iter().map(|n| (n.to_string(), Skin::Theme(n).palette().unwrap_or_else(|| panic!("{n} has no colours")))).collect();
        for c in extremes() {
            let img = image::RgbImage::from_fn(64, 64, |x, y| if (x / 8 + y / 8) % 5 == 0 { image::Rgb([255 - c.r(), 255 - c.g(), c.b()]) } else { image::Rgb([c.r(), c.g(), c.b()]) });
            palettes.push((format!("album {c:?}"), held(crate::theme::palette_of_picture(&img))));
        }
        for (name, p) in palettes {
            assert_eq!(p.bg.a(), 255, "{name}");
            for (what, ink) in [("text", p.text), ("dim", p.dim), ("accent", p.accent), ("accent2", p.accent2)] {
                assert!(contrast(ink, p.bg) >= MIN_CONTRAST - 0.01, "{name}: {what} {ink:?} on {:?} reads at {:.2}", p.bg, contrast(ink, p.bg));
            }
        }
    }

    /// A shape of a fixed size is made at exactly its pixels, in its skin's colours, and
    /// the window's are as they were after: a skin is lent to the picture alone.
    #[test]
    fn a_shape_is_made_at_its_size_in_its_skin_and_the_window_keeps_its_own() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let before = pal();
        let card = crate::stats_card::Card { plays: Some(3), ..Default::default() };
        for format in Format::ALL {
            let mut job = None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let made = Made { format, skin: Skin::Theme("Dusk") };
                job = Some(lay_out_as(ui.ctx(), &crate::stats_card::picture_as("Kay".into(), None, card.clone(), format), &made).0);
            });
            // (Nothing is drawn of it here: the font's picture it would hand over is let go.)
            out.textures_delta.clear();
            let job = job.unwrap();
            match format.pixels() {
                Some(px) => assert_eq!(job.size, px, "{format:?}"),
                None => assert_eq!(job.size[0], WIDTH_PX),
            }
            assert_eq!(pal(), before, "{format:?}: the window's colours changed");
            // In its skin's colours: the card's own background is Dusk's, and a picture
            // in another skin has none of it (lending it was all that made it so).
            let colours = |job: &Job| -> std::collections::HashSet<Color32> {
                job.primitives.iter().filter_map(|p| match &p.primitive { egui::epaint::Primitive::Mesh(m) => Some(m), _ => None }).flat_map(|m| m.vertices.iter().map(|v| v.color)).collect()
            };
            let dusk = crate::theme::palette_named("Dusk").unwrap().bg.to_opaque();
            assert!(colours(&job).contains(&dusk), "{format:?}: not in Dusk's colours");
            let mut other = None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let made = Made { format, skin: Skin::Theme("Nord") };
                other = Some(lay_out_as(ui.ctx(), &crate::stats_card::picture_as("Kay".into(), None, card.clone(), format), &made).0);
            });
            out.textures_delta.clear();
            assert!(!colours(&other.unwrap()).contains(&dusk), "{format:?}: Nord's picture in Dusk's colours");
        }
        assert_eq!((Format::Portrait.pixels(), Format::Wide.pixels(), Format::Story.pixels()), (Some([1080, 1350]), Some([1920, 1080]), Some([1080, 1920])));
    }

    /// A shrinking that panics marks its small picture as failed: the menu says so,
    /// and doesn't turn its spinner for ever over a picture that never comes. One
    /// that panics for an older asking leaves the newer one alone.
    #[test]
    fn a_shrinking_that_panics_marks_the_small_picture_as_failed() {
        let ctx = egui::Context::default();
        let draw = || -> Draw { Box::new(|_: &mut Ui| {}) };
        let slot = small_slot(&ctx);
        let shrinking = |slot: &SmallSlot| {
            let mut one = slot.0.lock().unwrap();
            let one = one.as_mut().unwrap();
            one.stage = Stage::Shrinking;
            one.nth
        };
        // (The panic is written out as any is: the hook is the whole process's, and
        // every other test's while this one runs.)
        let panics = |nth: u64| {
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shrink_for(&slot, nth, &ctx, || panic!("a shrinking that panics, as this test has it"))));
            assert!(got.is_err());
        };
        assert!(!small(&ctx, 1, &Made::default(), draw).failed);
        let first = shrinking(&slot);
        panics(first);
        let shown = small(&ctx, 1, &Made::default(), draw);
        assert!(shown.failed && shown.texture.is_none(), "left as being shrunk for ever");
        assert_eq!(small_nth(&ctx), Some(first), "asked for again every frame");
        run_small(&ctx);
        assert!(small(&ctx, 1, &Made::default(), draw).failed);
        // An older asking's: the newer one is still being shrunk, and can be shown.
        small(&ctx, 2, &Made::default(), draw);
        let second = shrinking(&slot);
        panics(first);
        assert!(!small(&ctx, 2, &Made::default(), draw).failed);
        shrink_for(&slot, second, &ctx, || egui::ColorImage::filled([4, 4], Color32::GRAY));
        assert!(slot.0.lock().unwrap().as_ref().unwrap().shrunk.is_some() && !small(&ctx, 2, &Made::default(), draw).failed);
    }

    /// A small picture shrunk for an asking that is no longer the one shown (another
    /// pick, span or card since) is let go: the menu never shows an older pick's
    /// picture under a newer pick. And one is asked for again when the window's pixels
    /// to a point change: shrunk for the old ones it would be soft, or coarse.
    #[test]
    fn a_small_picture_shrunk_for_an_older_asking_is_let_go_and_another_scale_asks_again() {
        let ctx = egui::Context::default();
        let draw = || -> Draw { Box::new(|_: &mut Ui| {}) };
        let grey = || egui::ColorImage::filled([4, 4], Color32::GRAY);
        let slot = small_slot(&ctx);
        let shrinking = |slot: &SmallSlot| {
            let mut one = slot.0.lock().unwrap();
            let one = one.as_mut().unwrap();
            one.stage = Stage::Shrinking;
            one.nth
        };
        small(&ctx, 1, &Made::default(), draw);
        let first = shrinking(&slot);
        // Not yet painted: nothing is taken for it either.
        small(&ctx, 2, &Made::default(), draw);
        assert!(!shrunk_for(&mut slot.0.lock().unwrap(), first, grey()), "kept for an asking not yet painted");
        let second = shrinking(&slot);
        assert_ne!(first, second);
        assert!(!shrunk_for(&mut slot.0.lock().unwrap(), first, grey()), "an older asking's picture was kept");
        assert!(slot.0.lock().unwrap().as_ref().unwrap().shrunk.is_none());
        assert!(shrunk_for(&mut slot.0.lock().unwrap(), second, grey()));
        assert!(slot.0.lock().unwrap().as_ref().unwrap().shrunk.is_some());
        // The same card and pick again: not asked for again.
        small(&ctx, 2, &Made::default(), draw);
        assert_eq!(small_nth(&ctx), Some(second));
        // Another shape; then the same at twice the pixels to a point.
        small(&ctx, 2, &Made { format: Format::Story, ..Default::default() }, draw);
        let third = small_nth(&ctx).unwrap();
        assert_ne!(third, second);
        ctx.set_pixels_per_point(2.0);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        assert_eq!(ctx.pixels_per_point(), 2.0);
        small(&ctx, 2, &Made { format: Format::Story, ..Default::default() }, draw);
        assert_ne!(small_nth(&ctx), Some(third), "not asked for again at another scale");
        // (And shrunk to the room it has at that scale.)
        let big = egui::ColorImage::filled([1080, 1920], Color32::GRAY);
        assert_eq!(shrunk(&big, SMALL * 2.0).size, [300, 533]);
        assert_eq!(shrunk(&big, SMALL).size, [150, 267]);
    }

    #[test]
    fn contrast_is_reckoned_as_wcag_does() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(rgb(118, 118, 118), Color32::WHITE) - 4.54).abs() < 0.02, "#767676 on white is the AA edge");
        assert_eq!(contrast(rgb(10, 200, 30), rgb(10, 200, 30)), 1.0);
        assert_eq!(contrast(rgb(1, 2, 3), rgb(200, 100, 50)), contrast(rgb(200, 100, 50), rgb(1, 2, 3)));
    }

    /// The covers that test a card: bright, dark, and the most saturated of each hue.
    fn extremes() -> Vec<Color32> {
        let mut all = vec![Color32::WHITE, Color32::BLACK, rgb(255, 255, 0), rgb(0, 255, 255), rgb(255, 0, 255), rgb(255, 0, 0), rgb(0, 255, 0), rgb(0, 0, 255), rgb(128, 128, 128), rgb(118, 118, 118), rgb(250, 240, 200), rgb(10, 12, 40)];
        for h in (0..360).step_by(15) {
            for l in [0.2, 0.5, 0.8] {
                let [r, g, b] = crate::theme::hsl(h as f32, 1.0, l);
                all.push(rgb(r, g, b));
            }
        }
        all
    }

    /// The themes' own backgrounds and inks: dark, midnight, light, ember, and a light
    /// and a dark of a colour of the listener's own.
    fn themes() -> Vec<(Color32, Color32, Color32)> {
        vec![
            (rgb(9, 9, 10), rgb(240, 240, 240), rgb(158, 158, 164)),
            (rgb(0, 0, 0), rgb(221, 222, 226), rgb(128, 131, 140)),
            (rgb(240, 236, 228), rgb(30, 26, 22), rgb(102, 94, 84)),
            (rgb(15, 10, 8), rgb(248, 237, 227), rgb(188, 164, 147)),
            (rgb(250, 246, 255), rgb(40, 30, 60), rgb(150, 140, 170)),
            (rgb(20, 30, 60), rgb(230, 235, 255), rgb(90, 110, 160)),
        ]
    }

    #[test]
    fn words_read_at_4_5_to_1_over_any_cover_on_any_theme() {
        for (bg, text, dim) in themes() {
            let inks = [readable(text, bg, MIN_CONTRAST), readable(dim, bg, MIN_CONTRAST)];
            for ink in inks {
                assert!(contrast(ink, bg) >= MIN_CONTRAST, "{ink:?} on {bg:?}");
            }
            for art in extremes() {
                let held = clamp_backdrop(art, bg, &inks, MIN_CONTRAST);
                for ink in inks {
                    assert!(contrast(ink, held) >= MIN_CONTRAST, "{ink:?} over {art:?} held to {held:?}, on {bg:?}: {}", contrast(ink, held));
                }
            }
        }
    }

    #[test]
    fn art_that_reads_already_is_left_as_it_is_and_the_rest_moved_no_more_than_it_takes() {
        let (bg, text) = (rgb(9, 9, 10), rgb(240, 240, 240));
        // Dark art under light words: as it is.
        assert_eq!(clamp_backdrop(rgb(30, 20, 60), bg, &[text], MIN_CONTRAST), rgb(30, 20, 60));
        // Bright art: darkened, towards the card, but not all the way.
        let held = clamp_backdrop(rgb(255, 255, 0), bg, &[text], MIN_CONTRAST);
        assert!(luminance(held) < luminance(rgb(255, 255, 0)) && held != bg, "{held:?}");
        // Light theme: dark art lightened.
        let (light, ink) = (rgb(240, 236, 228), rgb(30, 26, 22));
        let held = clamp_backdrop(rgb(0, 0, 40), light, &[ink], MIN_CONTRAST);
        assert!(luminance(held) > luminance(rgb(0, 0, 40)) && contrast(ink, held) >= MIN_CONTRAST);
        // An ink too faint for the card itself is held to what it reads at there.
        let faint = rgb(40, 40, 44);
        let held = clamp_backdrop(Color32::WHITE, bg, &[faint], MIN_CONTRAST);
        assert!(contrast(faint, held) >= contrast(faint, bg) - 0.01);
    }

    #[test]
    fn a_faint_ink_is_made_readable_and_a_readable_one_kept() {
        let bg = rgb(9, 9, 10);
        assert_eq!(readable(rgb(240, 240, 240), bg, MIN_CONTRAST), rgb(240, 240, 240));
        let lifted = readable(rgb(70, 70, 80), bg, MIN_CONTRAST);
        assert!(contrast(lifted, bg) >= MIN_CONTRAST && luminance(lifted) > luminance(rgb(70, 70, 80)));
        // On a middling grey, the side that stands out more.
        for grey in 100..=140 {
            let bg = rgb(grey, grey, grey);
            assert!(contrast(readable(rgb(grey, grey, grey), bg, MIN_CONTRAST), bg) >= MIN_CONTRAST, "{grey}");
        }
    }

    #[test]
    fn a_wash_of_bright_or_dark_covers_is_held_readable_pixel_by_pixel() {
        for (bg, text, dim) in themes() {
            let inks = [readable(text, bg, MIN_CONTRAST), readable(dim, bg, MIN_CONTRAST)];
            for light in [false, true] {
                // A strip of white, yellow, black and magenta, blurred.
                let mut strip = image::RgbImage::new(64, 16);
                for (x, y, px) in strip.enumerate_pixels_mut() {
                    let _ = y;
                    *px = image::Rgb([[255, 255, 255], [255, 240, 0], [0, 0, 0], [255, 0, 200]][(x / 16) as usize]);
                }
                let wash = wash_of(&image::imageops::blur(&strip, 3.0), bg, light, &inks);
                for px in &wash.pixels {
                    for ink in inks {
                        assert!(contrast(ink, *px) >= MIN_CONTRAST, "{ink:?} over {px:?} on {bg:?}");
                    }
                }
            }
        }
    }

    /// The accent drawn over a card's wash (the stats card's span tag, its figures'
    /// icons) reads on every pixel of it at 4.5:1 at least, as its words do, on Clear,
    /// Dark and Light: the wash is held for it too (`wash_inks_of`). It was held for the
    /// words alone, and the tag read at 4.17:1 under a bright cover.
    #[test]
    fn the_accent_over_a_cards_wash_reads_at_4_5_to_1_on_every_theme() {
        for (name, p) in guard::palettes() {
            let inks = wash_inks_of(&p);
            let accent = accent_ink_of(&p);
            assert!(inks.contains(&accent), "{name}: the wash is held for the accent");
            for light_cover in [[255u8, 255, 255], [255, 240, 0], [120, 200, 255], [255, 120, 200], [0, 0, 0], [40, 0, 90]] {
                let mut strip = image::RgbImage::new(64, 16);
                for px in strip.pixels_mut() {
                    *px = image::Rgb(light_cover);
                }
                let wash = wash_of(&image::imageops::blur(&strip, 3.0), p.bg.to_opaque(), p.light(), &inks);
                for px in &wash.pixels {
                    assert!(contrast(accent, *px) >= MIN_CONTRAST - 0.01, "{name}: the accent {accent:?} over {px:?} at {:.2}:1", contrast(accent, *px));
                }
            }
        }
    }

    /// A figure too wide for its tile is set smaller until it fits (a count of six
    /// figures ran out of the stats card's picture's tiles); one that fits is as it was.
    #[test]
    fn a_figure_too_wide_for_its_room_is_made_smaller_to_fit() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let font = FontId::new(36.0, crate::theme::bold());
            let whole = figure(ui, egui::Pos2::ZERO, Align2::LEFT_TOP, "123,456", font.clone(), Color32::WHITE);
            assert!(whole.width() > 138.0, "six figures at 36 are wider than a tile ({})", whole.width());
            let fitted = figure_in(ui, egui::Pos2::ZERO, Align2::LEFT_TOP, "123,456", font.clone(), Color32::WHITE, 138.0);
            assert!(fitted.width() <= 138.0 && fitted.height() < whole.height(), "{fitted:?}");
            let small = figure_in(ui, egui::Pos2::ZERO, Align2::LEFT_TOP, "12", font, Color32::WHITE, 138.0);
            assert!(small.height() == whole.height(), "a figure that fits keeps its size");
        });
        out.textures_delta.clear();
    }
}
